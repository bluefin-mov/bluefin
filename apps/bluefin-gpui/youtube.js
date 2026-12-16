// Packaged WebViews hand off to their OS presenter. Only a regular HTTPS
// document may host a player identified by its own origin.
export function openYouTube(url, video) {
    if (typeof globalThis.bluefinOpenYouTube === 'function') {
        if (globalThis.bluefinOpenYouTube(url) === false) throw Error('YouTube unavailable')
        return true
    }
    if (video && location.protocol === 'https:' && !document.documentElement.hasAttribute('data-bluefin-android')
        && typeof HTMLDialogElement !== 'undefined') return false
    window.open(url, '_blank', 'noopener,noreferrer')
    return true
}

export async function readYouTube(path, limit, signal) {
    if (signal.aborted) throw Error('Cancelled')
    if ((!path || path.endsWith('/Bluefin/Public/YouTube/Highlights'))
        && typeof globalThis.bluefinYouTubeHighlights === 'function') {
        const body = await globalThis.bluefinYouTubeHighlights()
        if (signal.aborted || typeof body !== 'string' || body.length > limit
            || new TextEncoder().encode(body).length > limit) throw Error('Invalid uploads')
        return body
    }
    if (!path || new URL(path).origin !== location.origin) throw Error('Missing public service')
    const controller = new AbortController()
    const abort = () => controller.abort()
    signal.addEventListener('abort', abort, {once: true})
    const timer = setTimeout(abort, 15000)
    try {
        const response = await fetch(path, {
            mode: 'same-origin', credentials: 'omit', redirect: 'error', cache: 'no-store',
            referrerPolicy: 'no-referrer', signal: controller.signal
        })
        if (!response.ok || !/^application\/json(?:\s*;|$)/i.test(response.headers.get('content-type') || '')
            || Number(response.headers.get('content-length')) > limit) throw Error('Invalid metadata')
        const reader = response.body.getReader()
        const decoder = new TextDecoder('utf-8', {fatal: true})
        let length = 0, text = ''
        for (;;) {
            const {value, done} = await reader.read()
            if (done) break
            length += value.byteLength
            if (length > limit) throw Error('Oversized metadata')
            text += decoder.decode(value, {stream: true})
        }
        return text + decoder.decode()
    } finally {
        clearTimeout(timer)
        signal.removeEventListener('abort', abort)
        abort()
    }
}

function el(tag, text, style) {
    const node = document.createElement(tag)
    if (text) node.textContent = text
    if (style) node.style.cssText = style
    return node
}

function link(text, href) {
    const node = el('a', text, 'color:#bddeff;padding:10px 0')
    node.href = href
    node.target = '_blank'
    node.rel = 'noopener noreferrer'
    return node
}

export function youtubeDialog(url, title) {
    const box = el('dialog', '', 'border:0;border-radius:16px;padding:16px;width:min(92vw,1000px);max-height:90vh;box-sizing:border-box;background:#071828;color:white;font:16px/1.45 system-ui')
    box.setAttribute('aria-label', 'YouTube player')
    const bar = el('div', '', 'display:flex;align-items:center;flex-wrap:wrap;gap:8px 18px')
    const button = 'border:0;border-radius:20px;background:#c3deff;color:#071828;padding:12px 18px;font:inherit;cursor:pointer'
    const back = el('button', 'Close', button)
    const outside = link('Watch on YouTube ↗', url)
    bar.append(back, outside, el('strong', title, 'overflow-wrap:anywhere;flex:1 1 190px'))
    const notice = el('section')
    const agree = el('button', 'Agree and continue', button)
    const status = el('p')
    status.setAttribute('role', 'status')
    notice.append(el('h3', 'YouTube playback and privacy'),
        el('p', 'Bluefin uses YouTube API Services. Your library or the public catalog sends the selected video ID to Google to check embedded playback and Made for Kids status. The player connects to YouTube, which may receive your IP address, browser information, site origin and cookies. Bluefin does not track YouTube playback or save a watch history.'),
        link('YouTube Terms of Service', 'https://www.youtube.com/t/terms'), ' · ',
        link('Google Privacy Policy', 'https://policies.google.com/privacy'),
        el('p', 'Continue to accept YouTube’s Terms of Service and the Bluefin privacy notice above.'), agree)
    box.append(bar, notice, status)
    let frame, accept, finish, disposed = false
    const consent = new Promise(resolve => { accept = resolve })
    const closed = new Promise(resolve => { finish = resolve })
    const fits = () => box.clientWidth - 32 >= 200 && innerHeight - bar.offsetHeight - 84 >= 200
    const close = () => {
        if (disposed) return
        disposed = true
        frame?.remove()
        window.removeEventListener('pagehide', close)
        window.removeEventListener('resize', resize)
        document.removeEventListener('visibilitychange', hidden)
        if (box.open) box.close()
        box.remove()
        accept(false)
        finish()
    }
    const hidden = () => { if (document.hidden) close() }
    const resize = () => { if (frame && !fits()) close() }
    back.onclick = outside.onclick = box.onclose = box.oncancel = close
    agree.onclick = () => {
        notice.remove()
        status.textContent = 'Checking video availability…'
        accept(true)
    }
    // Keep keyboard events in the modal out of GPUI's global shortcuts.
    box.addEventListener('keydown', event => event.stopPropagation())
    document.body.append(box)
    try { box.showModal() } catch (error) { close(); throw error }
    window.addEventListener('pagehide', close)
    document.addEventListener('visibilitychange', hidden)
    window.addEventListener('resize', resize)
    return {
        consent: () => consent,
        close,
        show(id, start, allowed) {
            if (disposed || !box.open || document.hidden) { close(); return closed }
            if (!allowed || !/^[A-Za-z0-9_-]{11}$/.test(id) || !fits()) {
                status.textContent = 'Embedded playback is unavailable here. Choose Watch on YouTube to open the original video.'
                return closed
            }
            status.remove()
            const src = new URL('https://www.youtube.com/embed/' + id)
            src.searchParams.set('origin', location.origin)
            src.searchParams.set('playsinline', '1')
            if (start) src.searchParams.set('start', String(start))
            frame = el('iframe', '', 'display:block;width:100%;aspect-ratio:16/9;min-width:200px;min-height:200px;max-height:68vh;margin-top:12px;border:0')
            frame.title = title
            frame.referrerPolicy = 'strict-origin-when-cross-origin'
            frame.allow = 'encrypted-media; fullscreen'
            frame.allowFullscreen = true
            frame.src = src.href
            box.append(frame)
            return closed
        }
    }
}
