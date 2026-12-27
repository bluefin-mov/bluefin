// Device capabilities determine which external client a person can open.
// WKWebView uses the native scheme. The NAS and public site both use HTTP(S).
export function gamePlatform() {
  const ua = navigator.userAgent || ''
  if (window.bluefinNativeButtons || /Android/i.test(ua)) return 2
  if (/iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return 1
  if (/^https?:$/.test(window.location?.protocol)) return 3
  return 0
}

function steamGame(fileName, manifest) {
  const id = /^appmanifest_([1-9][0-9]{0,9})\.acf$/i.exec(fileName)?.[1]
  if (!id || Number(id)>4294967295 || manifest.length>65536) return
  const app = /^\s*"appid"\s+"([0-9]+)"\s*$/im.exec(manifest)?.[1]
  const title = /^\s*"name"\s+"([^"\r\n]{1,256})"\s*$/im.exec(manifest)?.[1]
  if (app===id && title?.trim()) return [title,Number(id)]
}

// Chosen files stay on this device. Folder access lasts for this selection.
export function pickChips() { return chooseChips(false) }
export function pickChipFolder() { return chooseChips(true) }
function chooseChips(folder) {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.multiple = true
    const desktop = gamePlatform() === 3
    input.accept = '.ch8,.nes,.bluefin-level' + (desktop ? ',.acf' : '')
    if (folder) input.webkitdirectory = true
    input.oncancel = () => reject(new Error('Cancelled'))
    input.onchange = async () => {
      const games = []
      let cartridgeBytes = 0
      const files = input.files ?? []
      for (let i = 0; i < Math.min(files.length, 200000) && games.length < 5000; i++) {
        const file = files[i]
        const steam = desktop && /^appmanifest_[0-9]+\.acf$/i.test(file.name)
        const type = /\.bluefin-level$/i.test(file.name) ? 'level' : /\.nes$/i.test(file.name) ? 'nes' : /\.ch8$/i.test(file.name) ? 'chip' : ''
        if ((!steam && !type) || /[\/\\]/.test(file.name) || file.size < 2) continue
        const limit = steam ? 65536 : type === 'level' ? 4096 : type === 'nes' ? 2097168 : 3584
        if (file.size > limit || (type === 'nes' && cartridgeBytes + file.size > 64 * 1024 * 1024)) continue
        const relative = folder ? file.webkitRelativePath || file.name : file.name
        const parts = relative.split('/')
        if (parts.length > 14 || parts.some(p => p === '..' || p === '.' || !p) || relative.includes('\\') || relative.length > 4096) continue
        try {
          if (steam) {
            const game = steamGame(file.name, await file.text())
            if (game) games.push(game)
            continue
          }
          const bytes = new Uint8Array(await file.arrayBuffer())
          if (bytes.length !== file.size) continue
          if (type === 'nes') cartridgeBytes += bytes.length
          const name = file.name.slice(0, file.name.lastIndexOf('.'))
          games.push(type === 'chip' ? [name, bytes] : [name, bytes, type])
        } catch {}
      }
      resolve(games)
    }
    input.click()
  })
}

// The address comes directly from the person opening their streaming client.
// Run synchronously during the click so browser popup protection remains intact.
export function openMoonlightWeb() {
  const raw = window.prompt('Enter the HTTPS address of your Moonlight Web client. Your gaming PC needs Sunshine running. Example: https://games.example.org/')
  if (raw == null) return false
  const invalid = () => {
    window.alert?.('Enter an HTTPS address without a username, password, query or invitation fragment.')
    return false
  }
  let url
  try {
    if (!raw.trim() || /[\u0000-\u0020\u007f\\?#]/.test(raw)) return invalid()
    url = new URL(raw)
    if (url.protocol !== 'https:' || !url.hostname || url.username || url.password || url.hash || url.search) return invalid()
  } catch { return invalid() }
  if (!window.confirm('Open Moonlight Web at ' + url.host + url.pathname + '? Pair with your own Sunshine computer there. Bluefin has not checked its connection or game availability.')) return false
  const opened = window.open(url.href, '_blank', 'noopener,noreferrer')
  // noopener may cause the browser to return null even when it opened the tab.
  if (opened) opened.opener = null
  return true
}

export function controllers() {
  let flags = window.bluefinScreenShared ? 256 : 0
  // A visible tab can still be unfocused, including an external app handoff.
  if (document.hidden || document.hasFocus?.() === false) return flags | 512
  try {
    for (const pad of navigator.getGamepads?.() ?? []) {
      if (!pad?.connected || pad.mapping !== 'standard') continue
      flags |= 128
      const pressed = i => pad.buttons[i]?.pressed
      const [x, y] = pad.axes
      // Android sends digital buttons as real key events, while analog sticks
      // still need sampling. Suppressing every input also disabled the sticks.
      const digital = !window.bluefinNativeButtons
      if (digital && pressed(12) || y < -0.6) flags |= 1
      if (digital && pressed(13) || y > 0.6) flags |= 2
      if (digital && pressed(14) || x < -0.6) flags |= 4
      if (digital && pressed(15) || x > 0.6) flags |= 8
      if (digital && pressed(0)) flags |= 16
      if (digital && (pressed(1) || pressed(9))) flags |= 32
      if (digital && pressed(9)) flags |= 1024
      if (digital && pressed(8)) flags |= 2048
      if (digital && pressed(1)) flags |= 4096
      if (digital && pressed(3)) flags |= 8192
    }
  } catch {} // A browser policy can disable Gamepad access.
  return flags
}

export function playing(active) {
  window.bluefinPlayingGame = active
}

// One user-initiated download. No server, file path, or embedded program.
export function exportMaze(data) {
  if (typeof data !== 'string' || data.length > 4096) return false
  try {
    const file = new File([data], 'maze.bluefin-level', {type:'application/octet-stream'})
    if (navigator.canShare?.({files:[file]})) {
      navigator.share({files:[file]}).catch(() => {})
      return true
    }
    if (!/^https?:$/.test(window.location.protocol)) return false
    const url = URL.createObjectURL(file)
    const link = document.createElement('a')
    link.download = file.name
    link.href = url
    link.click()
    setTimeout(() => URL.revokeObjectURL(url), 30000)
    return true
  } catch { return false }
}

// Keep at most a few video frames queued. Silence immediately on pause or exit.
let context, nextSample = 0
const voices = new Set()
export function consoleAudio() {
  try {
    context ??= new AudioContext({latencyHint:'interactive'})
    if (context.state !== 'running') context.resume().catch(() => {})
    return true
  } catch { return false }
}
export function consoleSamples(samples) {
  if (context?.state !== 'running' || !samples.length || nextSample > context.currentTime + 0.080) return
  const buffer = context.createBuffer(1, samples.length, 48000)
  buffer.copyToChannel(samples, 0)
  const source = context.createBufferSource()
  source.buffer = buffer
  source.connect(context.destination)
  voices.add(source)
  source.onended = () => voices.delete(source)
  nextSample = Math.max(nextSample, context.currentTime + 0.004)
  source.start(nextSample)
  nextSample += buffer.duration
}
export function silenceConsole() {
  for (const voice of voices) voice.stop()
  voices.clear()
  nextSample = 0
}
