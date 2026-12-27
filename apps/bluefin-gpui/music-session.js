// Imported by the WebAssembly player in both the packaged WebKit view and
// the static site. Keep the queue, library identity and stream in their owner.
const sessions = new WeakMap()

function label(value) {
  // Tags can be arbitrary strings. Don't turn paths, URLs, credentials or
  // identifiers into lock-screen text, even for a file the viewer picked.
  if (typeof value !== 'string' || /[\\/\x00-\x1f\x7f]/.test(value) ||
      /(?:blob|file|data|mailto|bluefin[^: ]*):|[?&]\w+=|\bbearer\s|\b(?:token|authorization|api_key)\s*[=:]/i.test(value) ||
      /\b[0-9a-f]{32,}\b|\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b/i.test(value)) return ''
  return Array.from(value.trim().slice(0, 512)).slice(0, 256).join('')
}

export function openMusic(media, library, offset, multiple, command, browser = globalThis) {
  const transport = media.__bluefinSong
  const decoder = media.__bluefinOutputOwner
  // On the static site, dismissal/lock removes the admission slot. A late
  // library plan must not displace the next selection or re-open the session.
  if (browser.bluefinPlaying && !transport || !media.isConnected || media.videoWidth > 0 ||
      media.error || library && !decoder || !Number.isFinite(offset) || offset < 0) return
  sessions.get(browser)?.close()
  const session = browser.navigator.mediaSession
  const events = new AbortController()
  const {signal} = events
  const actions = []
  let artwork, lastSecond

  function close() {
    if (signal.aborted) return
    events.abort()
    sessions.delete(browser)
    if (transport) transport.title = ''
    if (session) {
      for (const name of actions) {
        try { session.setActionHandler(name, null) } catch {}
      }
      try { session.metadata = null } catch {}
      try { session.playbackState = 'none' } catch {}
      try { session.setPositionState?.() } catch {}
    }
    if (artwork) browser.URL.revokeObjectURL(artwork)
  }
  function current() {
    if (signal.aborted) return false
    if (!media.isConnected || media.videoWidth > 0 || media.error ||
        media.__bluefinOutputOwner !== decoder || media.__bluefinSong !== transport ||
        transport?.signal.aborted) {
      close()
      return false
    }
    return true
  }
  function publish(title, artist, album, png) {
    if (!current()) return
    const text = label(title)
    if (transport) transport.title = text
    if (!session || !browser.MediaMetadata) return
    const tags = {title:text || 'Bluefin', artist:label(artist), album:label(album)}
    // Only freshly encoded pixels are accepted. A provider URL, a private
    // object URL or embedded file metadata must never reach MediaMetadata.
    const old = artwork
    artwork = undefined
    if (png instanceof Uint8Array && png.length > 0 && png.length <= 2 * 1024 * 1024) {
      try {
        artwork = browser.URL.createObjectURL(new Blob([png], {type:'image/png'}))
        session.metadata = new browser.MediaMetadata({...tags, artwork:[{src:artwork, type:'image/png'}]})
      } catch {
        if (artwork) browser.URL.revokeObjectURL(artwork)
        artwork = undefined
      }
    }
    if (!artwork) {
      try { session.metadata = new browser.MediaMetadata(tags) } catch {}
    }
    if (old) browser.URL.revokeObjectURL(old)
  }
  const owner = {close, publish}
  sessions.set(browser, owner)
  if (!current()) return
  transport?.signal.addEventListener('abort', close, {signal})
  browser.addEventListener('pagehide', close, {signal})
  browser.addEventListener('bluefin-retire-media', close, {signal})
  if (!session) return owner

  const timed = () => Number.isFinite(media.duration) && media.duration > 0 &&
    Number.isFinite(media.currentTime) && Number.isFinite(media.duration + offset)
  function sync(event) {
    if (!current()) return
    const second = Math.floor(media.currentTime)
    if (event?.type === 'timeupdate' && second === lastSecond) return
    lastSecond = second
    try { session.playbackState = media.paused || media.ended ? 'paused' : 'playing' } catch {}
    const playbackRate = media.playbackRate
    try {
      if (timed() && Number.isFinite(playbackRate) && playbackRate > 0) {
        const position = Math.min(media.duration, Math.max(0, media.currentTime)) + offset
        session.setPositionState?.({duration:media.duration + offset, position, playbackRate})
      } else session.setPositionState?.()
    } catch {}
  }
  // All mutations go back to the selected GPUI player. In particular a
  // transcoded seek is on the song clock, not the decoder-relative clock.
  function seek(time) {
    if (timed() && Number.isFinite(time) && !media.ended)
      command('seek', Math.max(offset, Math.min(offset + media.duration, time)))
  }
  function jump(direction, {seekOffset = 15}) {
    if (Number.isFinite(seekOffset) && seekOffset > 0)
      seek(offset + media.currentTime + direction * seekOffset)
  }
  function action(name, run = () => command(name, 0)) {
    try {
      session.setActionHandler(name, details => { if (current()) run(details ?? {}) })
      actions.push(name)
    } catch {} // Engines support different subsets of the actions.
  }
  for (const name of ['play','pause','stop']) action(name)
  if (multiple) {
    action('previoustrack')
    action('nexttrack')
  }
  action('seekto', e => seek(e.seekTime))
  action('seekbackward', e => jump(-1, e))
  action('seekforward', e => jump(1, e))
  for (const type of ['loadedmetadata','durationchange','ratechange','timeupdate','seeking',
    'seeked','playing','pause','ended','emptied','error','bluefin-playback-state'])
    media.addEventListener(type, sync, {signal})
  sync()
  return owner
}
