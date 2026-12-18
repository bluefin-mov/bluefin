// Scope both the listeners and delayed feedback to one transport. Media
// errors can be followed synchronously by a source retry or an MSE reattach.
function playbackNotice(video, notice, listen, signal) {
  if (!notice) return
  const message = notice.querySelector('[role=status]')
  const close = notice.querySelector('button')
  let timer, failure = false, waitingAt = 0
  const failed = () => video.hasAttribute('data-stream-failed') ||
    (!video.hasAttribute('data-hls-managed') && video.error && video.error.code !== 1)
  function clear() {
    clearTimeout(timer)
    timer = undefined
    failure = false
    notice.hidden = true
    message.textContent = ''
  }
  function waiting() {
    if (failure || timer !== undefined || !notice.hidden || video.readyState >= 3) return
    waitingAt = video.currentTime
    timer = setTimeout(() => {
      timer = undefined
      if (!video.isConnected || video.ended || video.readyState >= 3 ||
          (video.paused && !video.autoplay) || failed()) return
      message.textContent = video.currentTime > 0 ? 'Buffering…' : 'Loading…'
      close.hidden = true
      notice.hidden = false
    }, 800)
  }
  function error() {
    if (!failed()) return
    clear()
    failure = true
    // Let all the native error handlers finish before reporting a failure.
    timer = setTimeout(() => {
      if (!video.isConnected || !failed()) return clear()
      message.textContent = 'Playback failed. Try again or choose another title.'
      close.hidden = false
      notice.hidden = false
    }, 0)
  }
  signal.addEventListener('abort', clear, {once:true})
  close.addEventListener('click', clear, {signal})
  listen('error', error)
  listen('emptied', () => { if (!failed()) clear() })
  listen('loadstart', () => { clear(); waiting() })
  for (const type of ['waiting','stalled','play']) listen(type, waiting)
  listen('pause', () => { if (!failure) clear() })
  for (const type of ['playing','canplay','ended']) listen(type, clear)
  listen('timeupdate', () => {
    if (!notice.hidden && !video.paused && video.readyState >= 2 &&
        video.currentTime !== waitingAt && !failed()) clear()
  })
  if (failed()) error()
  else if (video.autoplay || !video.paused) waiting()
}

// One active element owns OS controls. No Cast script or background device scan.
export function controls(browser, localQuality) {
  const files = new Map()
  function fileOpened(url, file) { if (url.startsWith('blob:')) files.set(url,file) }
  function fileClosed(url) { files.delete(url) }
  let active, handlers = []
  const session = browser.navigator.mediaSession
  function clear(video) {
    if (!active || active.video !== video) return
    active.events.abort()
    delete video.__bluefinQuality
    active = undefined
    if (session) {
      for (const action of handlers) session.setActionHandler(action, null)
      session.metadata = null
      session.playbackState = 'none'
      try { session.setPositionState?.() } catch {}
    }
    handlers = []
  }
  function attach(video, title, artist, shareable) {
    if (active) clear(active.video)
    const events = new AbortController()
    const owner = active = {video, events, shareable, title}
    async function inspect() {
      const src = video.currentSrc
      const file = files.get(src)
      if (!file || owner !== active) return
      video.__bluefinQuality = {byteCount:file.size}
      try {
        const format = await localQuality(file)
        if (owner === active && src === video.currentSrc && files.get(src) === file)
          video.__bluefinQuality = {byteCount:file.size, ...format}
      } catch {} // A removed file must not break system controls.
    }
    const listen = (type, fn) => video.addEventListener(type, fn, {signal:events.signal})
    playbackNotice(video, browser.document?.getElementById('playback-notice'), listen, events.signal)
    const sync = () => {
      if (!session) return
      session.playbackState = video.paused || video.ended ? 'paused' : 'playing'
      const duration = video.duration
      if (Number.isFinite(duration) && duration > 0 && video.playbackRate > 0) {
        try { session.setPositionState?.({duration, playbackRate: video.playbackRate,
          position: Math.min(duration, Math.max(0, video.currentTime))}) } catch {}
      }
    }
    listen('loadedmetadata', inspect)
    if (video.readyState >= 1) inspect()
    if (!session) return
    if (browser.MediaMetadata) {
      try { session.metadata = new browser.MediaMetadata({title, artist}) } catch {}
    }
    const seek = time => {
      if (Number.isFinite(time) && Number.isFinite(video.duration) && video.duration > 0)
        video.currentTime = Math.max(0, Math.min(video.duration, time))
    }
    for (const [action, run] of Object.entries({
      play: () => video.play().catch(() => {}),
      pause: () => video.pause(),
      seekto: e => seek(e.seekTime),
      seekforward: e => seek(video.currentTime + (e.seekOffset ?? 15)),
      seekbackward: e => seek(video.currentTime - (e.seekOffset ?? 15))
    })) {
      try { session.setActionHandler(action, run); handlers.push(action) } catch {}
    }
    for (const type of ['playing','pause','seeked','ended','ratechange','durationchange']) listen(type,sync)
    sync()
  }
  function canRoute() {
    if (!active?.shareable || !active.video.isConnected) return false
    const video = active.video
    return !video.disableRemotePlayback && (typeof video.webkitShowPlaybackTargetPicker === 'function'
      || typeof video.remote?.prompt === 'function')
  }
  function route() {
    if (!canRoute()) return
    const video = active.video
    const showError = error => {
      if (video !== active?.video || error?.name === 'NotAllowedError' || error?.name === 'AbortError') return
      const status = browser.document.getElementById('media-status')
      status.textContent = 'No compatible playback device is available.'
      browser.setTimeout(() => {
        if (status.textContent === 'No compatible playback device is available.') status.textContent = ''
      }, 3500)
    }
    try {
      if (video.webkitShowPlaybackTargetPicker) video.webkitShowPlaybackTargetPicker()
      else video.remote.prompt().catch(showError)
    } catch (error) { showError(error) }
  }
  // Only the displayed title may leave this document on an explicit share.
  // Never send currentSrc, session URLs, library routes or file handles.
  function canShare() {
    const nav = browser.navigator
    return Boolean(active?.video.isConnected && active.title && !/[:][/][/]|[\\/]|[\x00-\x1f]/.test(active.title)
      && (typeof nav.share === 'function' || typeof nav.clipboard?.writeText === 'function'))
  }
  async function share() {
    if (!canShare()) return
    const {navigator:nav} = browser
    const owner = active
    function flash(message) {
      const status = browser.document?.getElementById('media-status')
      if (owner !== active || !status || status.textContent) return
      status.textContent = message
      browser.setTimeout(() => { if (status.textContent === message) status.textContent = '' }, 2800)
    }
    try {
      const text = owner.title
      if (typeof nav.share === 'function') await nav.share({text})
      else { await nav.clipboard.writeText(text); flash('Title copied') }
    } catch (error) {
      if (error.name !== 'AbortError') flash('Could not share this title.')
    }
  }
  return {attach, clear, canRoute, route, canShare, share, fileOpened, fileClosed}
}
