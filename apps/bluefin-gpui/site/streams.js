// Public, user-initiated HLS only. Native playback and authenticated library
// leases have their own transport. Never load a player from an outside CDN.
const players = new WeakMap()

// The projected room is an SDR texture. Prefer HDR renditions only on the
// direct video plane, after checking both the display and the MSE decoder.
export function streamOptions(video, host = globalThis) {
  const connection = host.navigator?.connection
  const saving = connection?.saveData === true
  const slow = saving || ['slow-2g','2g','3g'].includes(connection?.effectiveType)
  const downlink = Number(connection?.downlink)
  let hdr = false
  try {
    hdr = !slow && video.hasAttribute('data-bluefin-direct') &&
      (host.matchMedia?.('(video-dynamic-range: high)')?.matches ||
       host.matchMedia?.('(dynamic-range: high)')?.matches) &&
      ['hvc1.2.4.L153.B0','av01.0.12M.10','vp09.02.51.10'].some(codec =>
        host.MediaSource?.isTypeSupported('video/mp4; codecs="' + codec + '"'))
  } catch {}
  const options = {
    // Room projections and PiP deliberately shrink the element. Its CSS
    // box isn't a ceiling on the physical screen's resolution.
    capLevelToPlayerSize: saving, preserveManualLevelOnError: true,
    useMediaCapabilities: true, videoPreference: {preferHDR: !!hdr},
    abrMaxWithRealBitrate: true,
    abrBandWidthFactor: slow ? 0.75 : 0.9, abrBandWidthUpFactor: slow ? 0.55 : 0.75,
    maxStarvationDelay: slow ? 1 : 2
  }
  // This is a startup hint, never a permanent cap. Once fragments arrive,
  // hls.js measures this actual connection, including service-worker relays.
  if (slow || (Number.isFinite(downlink) && downlink > 0)) {
    const estimate = downlink > 0 ? downlink * 600000 : 350000
    options.abrEwmaDefaultEstimate = Math.round(Math.max(120000, Math.min(
      estimate, saving ? 500000 : slow ? 900000 : 12000000)))
  }
  // By default hls.js starts with the playlist's first rendition even if
  // its bitrate exceeds our estimate. Pick the lowest initial rendition on
  // a constrained link. Subsequent segments stay in automatic mode.
  if (slow) options.startLevel = 0
  return options
}

// ABR alone sees fast downloads even when the decoder cannot keep up.
// Back off after sustained dropped frames, then let ABR probe higher again.
// Own only our temporary cap. Never set a rendition, audio or subtitle track.
export function watchDecoder(video, hls, events) {
  // The library player and public streams expose the same current
  // rendition menu. An old decoder must never detach its successor.
  if (events.DESTROYING && hls.once) {
    video.__bluefinHls = hls
    hls.once(events.DESTROYING, () => {
      if (video.__bluefinHls === hls) delete video.__bluefinHls
    })
  }
  if (!video.getVideoPlaybackQuality || hls.config?.capLevelToPlayerSize) return
  let baseline, misses = 0, healthy = 0, cap = -1
  hls.on(events.FRAG_CHANGED, (_, {frag}) => {
    if (frag.type !== 'main') return
    if (!hls.autoLevelEnabled || hls.autoLevelCapping !== cap || video.seeking || video.paused) {
      baseline = undefined
      misses = healthy = 0
      if (hls.autoLevelCapping !== cap) cap = -1
      if (!hls.autoLevelEnabled && cap >= 0) hls.autoLevelCapping = cap = -1
      return
    }
    let q
    try { q = video.getVideoPlaybackQuality() } catch { return }
    const prior = baseline
    if (!prior || q.totalVideoFrames < prior.totalVideoFrames) { baseline = q; return }
    const frames = q.totalVideoFrames - prior.totalVideoFrames
    if (frames < 48) return
    baseline = q
    const loss = (q.droppedVideoFrames - prior.droppedVideoFrames) / frames
    misses = loss > 0.12 ? misses + 1 : 0
    healthy = loss >= 0 && loss < 0.02 ? healthy + frames : 0
    if (misses >= 2 && frag.level > 0 && (cap < 0 || frag.level <= cap)) {
      hls.autoLevelCapping = cap = frag.level - 1
      misses = 0
    } else if (cap >= 0 && healthy >= 480) {
      hls.autoLevelCapping = cap = -1
      healthy = 0
    }
  })
}

export async function startStream(video, source) {
  stopStream(video)
  video.setAttribute('data-hls-managed', '')
  const owner = {}
  players.set(video, owner)
  function failed() {
    if (players.get(video) !== owner) return
    players.delete(video)
    delete video.__bluefinHls
    owner.hls?.destroy()
    video.removeAttribute('data-hls-managed')
    video.setAttribute("data-stream-failed", "")
    video.dispatchEvent(new Event("error"))
  }
  try {
    const root = new URL(source)
    if (root.protocol !== 'https:' || root.username || root.password || root.origin === location.origin) return failed()
    await import('./hls.min.js')
    if (players.get(video) !== owner) return
    const Hls = globalThis.Hls
    if (!Hls?.isSupported()) return failed()
    const hls = owner.hls = new Hls({
      renderTextTracksNatively: true, enableWebVTT: true, enableCEA708Captions: true,
      // Demux and transmux on the decoder worker so room rendering and touch
      // controls do not compete with media packets on the main thread. The
      // bundled decoder falls back when the browser cannot start its worker.
      enableWorker: true, maxBufferLength: 18, maxMaxBufferLength: 32, backBufferLength: 8,
      maxBufferSize: 24 * 1024 * 1024, ...streamOptions(video),
      xhrSetup(xhr, url) {
        const target = new URL(url)
        if (target.origin !== root.origin || target.username || target.password) throw Error('Unexpected playlist destination')
        xhr.withCredentials = false
        const meter = video.__bluefinTransfer
        if (meter && xhr.addEventListener) {
          meter.measured = true
          let loaded = 0
          xhr.addEventListener('progress', event => {
            if (players.get(video) !== owner || event.loaded <= loaded) return
            meter.bytes += event.loaded - loaded
            loaded = event.loaded
          })
        }
      }
    })
    watchDecoder(video, hls, Hls.Events)
    let recovered = false
    hls.on(Hls.Events.ERROR, (_, data) => {
      if (!data.fatal || players.get(video) !== owner) return
      if (!recovered && data.type === Hls.ErrorTypes.MEDIA_ERROR) {
        recovered = true
        try { hls.recoverMediaError() } catch { failed() }
      } else failed()
    })
    video.__bluefinHls = hls
    hls.on(Hls.Events.MANIFEST_PARSED, () => {
      if (players.get(video) === owner) video.dispatchEvent(new Event('bluefin-audio-ready'))
      if (players.get(video) === owner) video.play().catch(() => {}) // Native controls stay available.
    })
    hls.on(Hls.Events.FRAG_CHANGED, (_, {frag}) => {
      if (players.get(video) !== owner || frag.type !== 'main') return
      const level = hls.levels[frag.level]
      const bytes = frag.stats?.loaded
      const bitrate = bytes > 0 && frag.duration > 0 && level?.audioCodec && !level.audioGroupIds?.length
        ? Math.round(8 * bytes / frag.duration) : undefined
      video.__bluefinQuality = {videoCodec:level?.videoCodec,
        audioCodec:level?.audioGroupIds?.length ? undefined : level?.audioCodec, bitrate}
    })
    hls.loadSource(source)
    hls.attachMedia(video)
  } catch { failed() }
}

export function stopStream(video) {
  const owner = players.get(video)
  players.delete(video)
  delete video.__bluefinHls
  owner?.hls?.destroy()
  video.removeAttribute('data-hls-managed')
  video.removeAttribute('data-stream-failed')
}
