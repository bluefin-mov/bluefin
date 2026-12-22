// Public, user-initiated HLS only. Native playback and authenticated library
// leases have their own transport. Never load a player from an outside CDN.
const players = new WeakMap()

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
      enableWorker: false, maxBufferLength: 18, maxMaxBufferLength: 32, backBufferLength: 8,
      maxBufferSize: 24 * 1024 * 1024, capLevelToPlayerSize: true,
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
      video.__bluefinQuality = {videoCodec:level?.videoCodec, audioCodec:level?.audioCodec, bitrate}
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
