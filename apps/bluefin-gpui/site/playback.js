// Scope both the listeners and delayed feedback to one transport. Media
// errors can be followed synchronously by a source retry or an MSE reattach.
function playbackNotice(video, notice, listen, signal) {
  if (!notice) return
  const message = notice.querySelector('[role=status]')
  const close = notice.querySelector('button')
  const details = notice.querySelector('#buffer-details')
  const progress = notice.querySelector('progress')
  const stats = notice.querySelector('#buffer-stats')
  const transfer = video.__bluefinTransfer = {bytes:0}
  let docked = false, terminal = false, blocked = false
  let timer, sample, failure = false, waitingAt = 0, since, last, received, buffered
  function ahead() {
    const t = video.currentTime
    // Only data contiguous with the playhead is useful after a seek.
    try {
      const ranges = video.buffered
      for (let i = 0; i < ranges.length; i++) {
        if (ranges.start(i) <= t && ranges.end(i) >= t) return ranges.end(i) - t
      }
    } catch {}
    return 0
  }
  function report() {
    if (docked || notice.hidden || failure || signal.aborted || !video.isConnected || video.ended ||
        video.readyState >= 3 || failed()) return clear()
    const now = performance.now(), seconds = Math.max(0.1,(now-last)/1000)
    const ready = ahead()
    const remaining = video.duration - video.currentTime
    // A fixed, labelled window of upcoming video. The decoder alone
    // decides when to resume. A live stream need not have a duration.
    const window = Number.isFinite(remaining) && remaining > 0 ? Math.min(3,remaining) : 3
    progress.max = window
    if (ready > 0) progress.value = Math.min(window,ready)
    else progress.removeAttribute('value')
    const amount = ready > 0 && ready < window
      ? ready.toFixed(1) + ' of ' + Number(window.toFixed(1)) + ' s buffered'
      : ready.toFixed(1) + ' s buffered'
    const line = [amount,Math.floor((now-since)/1000) + 's elapsed']
    if (transfer.measured && seconds > 0) {
      const rate = Math.max(0,transfer.bytes-received)/seconds
      line.push(rate >= 1e6 ? (rate/1e6).toFixed(1)+' MB/s' :
        rate >= 1000 ? (rate/1000).toFixed(1)+' KB/s' : Math.round(rate)+' B/s')
    } else if (seconds > 0 && ready > buffered && video.currentTime === waitingAt) {
      // Native media can expose playable seconds without reporting bytes.
      line.push(((ready-buffered)/seconds).toFixed(1)+' s/s')
    }
    last = now
    received = transfer.bytes
    buffered = ready
    stats.textContent = line.join(' · ')
    details.hidden = false
    sample = setTimeout(report,1000)
  }
  const failed = () => terminal || video.hasAttribute('data-stream-failed') ||
    (!video.hasAttribute('data-hls-managed') && video.error && video.error.code !== 1)
  function clear() {
    clearTimeout(timer)
    clearTimeout(sample)
    details.hidden = true
    stats.textContent = ''
    timer = undefined
    failure = false
    notice.hidden = true
    message.textContent = ''
  }
  function waiting() {
    if (signal.aborted || docked || blocked || failed() || failure || timer !== undefined || !notice.hidden || video.readyState >= 3) return
    waitingAt = video.currentTime
    since = last = performance.now()
    received = transfer.bytes
    buffered = ahead()
    timer = setTimeout(() => {
      timer = undefined
      if (!video.isConnected || video.ended || video.readyState >= 3 ||
          (video.paused && !video.autoplay && video.id !== "media") || failed()) return
      message.textContent = video.currentTime > 0 ? 'Buffering…' : 'Loading…'
      close.hidden = true
      notice.hidden = false
      report()
    }, 800)
  }
  function error() {
    if (signal.aborted || docked || !failed()) return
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
  // This transport survives a trip to the mini player. Suppress delayed
  // events as well as the visible notice until the player is expanded.
  transfer.dock = value => {
    docked = value
    clear()
    if (!docked) {
      if (failed()) error()
      else if (blocked) transfer.feedback('blocked')
      else if (!video.paused || video.id === 'media' && !video.currentSrc) waiting()
    }
    return !!failed()
  }
  transfer.feedback = kind => {
    if (signal.aborted) return
    terminal = kind === 'failed'
    blocked = kind === 'blocked'
    clear()
    if (docked) return
    if (terminal) error()
    else if (blocked) {
      message.textContent = 'Press Play to begin.'
      close.hidden = false
      notice.hidden = false
    } else if (kind === 'starting') waiting()
  }
  signal.addEventListener('abort', () => {
    clear()
    if (video.__bluefinTransfer === transfer) delete video.__bluefinTransfer
  }, {once:true})
  close.addEventListener('click', clear, {signal})
  listen('error', error)
  listen('emptied', () => { if (!failed()) clear() })
  listen('loadstart', () => { if (!terminal && !blocked) { clear(); waiting() } })
  for (const type of ['waiting','stalled','play','seeking']) listen(type, waiting)
  listen('pause', () => { if (!failure && !blocked) clear() })
  listen('playing', () => transfer.feedback('playing'))
  for (const type of ['canplay','ended']) listen(type, () => { if (!terminal && !blocked) clear() })
  listen('timeupdate', () => {
    if (!notice.hidden && !video.paused && video.readyState >= 2 &&
        video.currentTime !== waitingAt && !failed()) clear()
  })
  if (failed()) error()
  else if (video.autoplay || !video.paused || video.id === "media") waiting()
}

// One active element owns OS controls. No Cast script or background device scan.
export function controls(browser, localQuality) {
  const files = new Map()
  function fileOpened(url, file) { if (url.startsWith('blob:')) files.set(url,file) }
  function fileClosed(url) { files.delete(url) }
  let active, handlers = [], audioOwner
  const session = browser.navigator.mediaSession
  const document = browser.document
  // A hidden page can stop painting its room canvas before WebKit reports
  // the presentation change. Only an explicit decoder PiP ticket survives.
  function inline(video) {
    if (!video) return
    video.removeAttribute?.('autopictureinpicture')
    if ('autoPictureInPicture' in video) video.autoPictureInPicture = false
    if (video === active?.video && video.hasAttribute('data-bluefin-pip')) return
    video.setAttribute?.('disablepictureinpicture', '')
    if ('disablePictureInPicture' in video) video.disablePictureInPicture = true
    try {
      if (video.webkitPresentationMode === 'picture-in-picture')
        video.webkitSetPresentationMode('inline')
      else if (document?.pictureInPictureElement === video)
        document.exitPictureInPicture()?.catch(() => {})
    } catch {} // WebKit may have already retired the presentation.
  }
  function releaseAudioSession() {
    const owned = audioOwner
    audioOwner = undefined
    if (!owned) return
    try {
      if (owned.session.type === 'playback') owned.session.type = owned.previous
    } catch {} // The optional API must never interfere with the decoder.
  }
  function syncAudioSession(video) {
    const intentional = video?.hasAttribute?.('data-bluefin-pip') &&
      (video.webkitPresentationMode === 'picture-in-picture' ||
       document?.pictureInPictureElement === video ||
       video.getAttribute?.('data-native-player') === 'pip')
    if (!intentional) return releaseAudioSession()
    if (audioOwner) return
    try {
      const audio = browser.navigator.audioSession
      // Preserve another feature's capture/communication session choice.
      if (!audio || audio.type !== 'auto') return
      const previous = audio.type
      audio.type = 'playback'
      audioOwner = {session:audio, previous}
    } catch {} // Older Safari and other engines do not expose AudioSession.
  }
  // WebKit can start an auxiliary video on backgrounding and cancel
  // even a running manual PiP. Retire the old room capture at its source.
  // Only Bluefin's legacy room element owns those canvas tracks. Never
  // stop a track belonging to the decoder, Remote or a microphone.
  function retireProjection() {
    const output = document?.getElementById('bf-room-output')
    if (!output || output === active?.video) return
    inline(output)
    const stream = output.srcObject
    if (!stream || stream === active?.video.srcObject ||
        output.tagName !== 'VIDEO' || !output.muted || output.getAttribute('aria-hidden') !== 'true') return
    const tracks = stream.getTracks?.()
    if (!tracks?.length || !tracks.every(track => track.kind === 'video')) return
    output.pause()
    output.srcObject = null
    for (const track of tracks) if (track.canvas) track.stop()
    output.remove()
  }
  function checkPresentation() {
    if (active) inline(active.video)
    retireProjection()
    syncAudioSession(active?.video)
  }
  // Capture play before non-bubbling events reach the element. Do not
  // wait for visibilitychange, which can follow the OS handoff decision.
  document?.addEventListener?.('play', event => {
    if (active && event.target?.tagName === 'VIDEO' && event.target !== active.video) {
      if (event.target.id === 'bf-room-output') retireProjection()
      else inline(event.target)
    }
  }, true)
  document?.addEventListener?.('visibilitychange', checkPresentation)
  browser.addEventListener?.('pagehide', checkPresentation)
  browser.addEventListener?.('pageshow', checkPresentation)
  browser.addEventListener?.('bluefin-retire-media', () => {
    if (active) clear(active.video)
  })
  function dock(value) {
    if (!active) return false
    active.docked = value
    document?.body?.toggleAttribute('data-player-docked', value)
    const status = browser.document?.getElementById('media-status')
    if (status) status.textContent = ''
    return active.video.__bluefinTransfer?.dock?.(value) ?? false
  }
  function clear(video) {
    if (!active || active.video !== video) return
    dock(true)
    document?.body?.removeAttribute('data-player-docked')
    active.events.abort()
    releaseAudioSession()
    delete video.__bluefinQuality
    delete video.__bluefinSong
    active = undefined
    if (session) {
      for (const action of handlers) {
        try { session.setActionHandler(action, null) } catch {}
      }
      try { session.metadata = null } catch {}
      try { session.playbackState = 'none' } catch {}
      try { session.setPositionState?.() } catch {}
    }
    handlers = []
  }
  function attach(video, title, artist, shareable) {
    if (active) clear(active.video)
    const events = new AbortController()
    const owner = active = {video, events, shareable, title}
    browser.bluefinWatchVideo?.(video,events.signal)
    if (video.setAttribute) inline(video)
    retireProjection()
    for (const other of document?.querySelectorAll?.('video') ?? []) {
      if (other !== video) inline(other)
    }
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
    for (const type of ['enterpictureinpicture','leavepictureinpicture','webkitpresentationmodechanged'])
      listen(type, checkPresentation)
    // WebKit can announce inline mode while the page is still hidden.
    // The foreground PiP exit check clears the ticket later and emits
    // resize on this decoder, sometimes without another mode event.
    listen('resize', () => { if (audioOwner) syncAudioSession(video) })
    syncAudioSession(video)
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
    // Music may reuse #media across tracks. Leave the clock and actions to
    // the queue, including cleanup when this transport is superseded.
    if (video.hasAttribute?.('data-bluefin-song')) {
      owner.song = video.__bluefinSong = {signal:events.signal, title:''}
      return
    }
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
      try {
        session.setActionHandler(action, event => { if (owner === active) run(event) })
        handlers.push(action)
      } catch {}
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
      if (video !== active?.video || active.docked || error?.name === 'NotAllowedError' || error?.name === 'AbortError') return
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
  const displayTitle = () => active?.song?.title ?? active?.title
  function canShare() {
    const nav = browser.navigator
    const title = displayTitle()
    return Boolean(active?.video.isConnected && title && !/[:][/][/]|[\\/]|[\x00-\x1f]/.test(title)
      && (typeof nav.share === 'function' || typeof nav.clipboard?.writeText === 'function'))
  }
  async function share() {
    if (!canShare()) return
    const {navigator:nav} = browser
    const owner = active
    function flash(message) {
      const status = browser.document?.getElementById('media-status')
      if (owner !== active || owner.docked || !status || status.textContent) return
      status.textContent = message
      browser.setTimeout(() => { if (status.textContent === message) status.textContent = '' }, 2800)
    }
    try {
      const text = displayTitle()
      if (typeof nav.share === 'function') await nav.share({text})
      else { await nav.clipboard.writeText(text); flash('Title copied') }
    } catch (error) {
      if (error.name !== 'AbortError') flash('Could not share this title.')
    }
  }
  return {attach, clear, dock, canRoute, route, canShare, share, fileOpened, fileClosed}
}
