// Called only when the viewer selects Twitch. A successful open means the
// channel player was mounted. Twitch controls availability and playback.
export function openPrimeFootball() {
  const host = globalThis.window
  const doc = host?.document
  // Of the hosts accepted by boot.js, only the public site can send its
  // hostname to Twitch. Never send a local server name or the page URL.
  if (!host?.isSecureContext || host.top !== host || host.location.origin !== 'https://bluefin.mov' ||
      !doc?.body || doc.hidden) return false
  if (doc.getElementById('prime-football')?.open) return true

  const dialog = doc.createElement('dialog')
  if (typeof dialog.showModal !== 'function') return false
  dialog.id = 'prime-football'
  dialog.setAttribute('aria-label', 'Prime Video on Twitch')
  dialog.style.cssText = `
    display:flex;flex-direction:column;animation:none;border:0;border-radius:0;
    padding:env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left);
    width:min(100vw,1440px);height:min(100dvh,max(356px,56.25vw + 56px),866px);
    max-width:100%;max-height:100%;overflow:hidden`

  const bar = doc.createElement('div')
  bar.style.cssText = 'display:flex;align-items:center;justify-content:space-between;gap:12px;padding:6px 16px'
  const link = doc.createElement('a')
  link.textContent = 'Open on Twitch'
  link.href = 'https://www.twitch.tv/primevideo'
  link.target = '_blank'
  link.rel = 'noopener noreferrer'
  const close = doc.createElement('button')
  close.type = 'button'
  close.textContent = 'Close'
  close.autofocus = true
  bar.append(link, close)

  const frame = doc.createElement('iframe')
  frame.title = 'Prime Video channel on Twitch'
  frame.referrerPolicy = 'no-referrer'
  frame.allowFullscreen = true
  frame.style.cssText = 'display:block;flex:1 1 0;width:100%;min-height:0;border:0'
  dialog.append(bar, frame)

  const events = new AbortController()
  const options = {signal:events.signal}
  let observer
  function dismiss() {
    events.abort()
    observer?.disconnect()
    frame.remove()
    if (dialog.open) dialog.close()
    dialog.remove()
  }
  // Measure the actual space left below the controls, including safe areas.
  function fits() {
    const {width,height} = frame.getBoundingClientRect()
    return width >= 400 && height >= 300
  }
  try {
    doc.body.append(dialog)
    dialog.showModal()
    if (!fits()) {
      dismiss()
      return false
    }
    close.addEventListener('click', dismiss, options)
    dialog.addEventListener('close', dismiss, options)
    dialog.addEventListener('cancel', dismiss, options)
    link.addEventListener('click', () => host.setTimeout(dismiss, 0), options)
    host.addEventListener('pagehide', dismiss, options)
    host.addEventListener('bluefin-lock', dismiss, options)
    const checkSize = () => { if (!fits()) dismiss() }
    if (host.ResizeObserver) {
      observer = new host.ResizeObserver(checkSize)
      observer.observe(frame)
    } else {
      host.addEventListener('resize', checkSize, options)
    }
    const player = new URL('https://player.twitch.tv/')
    player.searchParams.set('channel', 'primevideo')
    player.searchParams.set('parent', host.location.hostname)
    player.searchParams.set('autoplay', 'false')
    frame.src = player.href
    return true
  } catch {
    dismiss()
    return false
  }
}
