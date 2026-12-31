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

const gameProfiles = new Map([
  ['ch8', ['chip', 3584]], ['sc8', ['schip', 3584]], ['sch8', ['schip', 3584]],
  ['nes', ['nes', 2097168]], ['gb', ['handheld', 8388608]], ['gbc', ['handheld', 8388608]],
  ['sms', ['sms', 4194304]], ['gg', ['gamegear', 4194304]],
  ['sg', ['sg1000', 4194304]], ['sg1000', ['sg1000', 4194304]], ['pce', ['pce', 4194304]],
  ['bluefin-level', ['level', 4096]], ['bluefin-games', ['source', 65536]],
])
function gameProfile(name) { return name.includes('.') ? gameProfiles.get(name.slice(name.lastIndexOf('.') + 1).toLowerCase()) : undefined }
function cartridgeKind(kind) { return ['nes', 'handheld', 'sms', 'gamegear', 'sg1000', 'pce'].includes(kind) }

// Chosen files stay on this device. Folder access lasts for this selection.
export function pickChips() { return chooseChips(false) }
export function pickChipFolder() { return chooseChips(true) }
function chooseChips(folder) {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.multiple = true
    const desktop = gamePlatform() === 3
    input.accept = '.ch8,.sc8,.sch8,.nes,.gb,.gbc,.sms,.gg,.sg,.sg1000,.pce,.bluefin-level' + (nativeGames() ? '' : ',.bluefin-games') + (desktop ? ',.acf' : '')
    if (folder) input.webkitdirectory = true
    input.oncancel = () => reject(new Error('Cancelled'))
    input.onchange = async () => {
      const games = []
      let cartridgeBytes = 0, inspected = 0, accepted = 0
      const files = input.files ?? []
      while (inspected < Math.min(files.length, 200000) && games.length < 5000) {
        const file = files[inspected++]
        const steam = desktop && /^appmanifest_[0-9]+\.acf$/i.test(file.name)
        const [type, profileLimit] = gameProfile(file.name) || ['', 0]
        if ((!steam && !type) || /[\/\\]/.test(file.name) || file.size < 2) continue
        const limit = steam ? 65536 : profileLimit
        if (file.size > limit) continue
        if (cartridgeKind(type) && cartridgeBytes + file.size > 64 * 1024 * 1024) {
          games.overBudget = true
          continue
        }
        const relative = folder ? file.webkitRelativePath || file.name : file.name
        const parts = relative.split('/')
        if (parts.length > 14 || parts.some(p => p === '..' || p === '.' || !p) || relative.includes('\\') || relative.length > 4096) continue
        try {
          if (steam) {
            const game = steamGame(file.name, await file.text())
            if (game) {
              games.push(game)
              accepted++
            }
            continue
          }
          if (type === 'source') {
            if (nativeGames()) continue
            const selected = await importGameSource(await file.text(), 64 * 1024 * 1024 - cartridgeBytes)
            games.sourceAddress = selected.sourceAddress
            cartridgeBytes += selected.reduce((n, g) => n + g[1].byteLength, 0)
            if (selected.length > 5000 - games.length) games.truncated = true
            games.push(...selected.slice(0, 5000 - games.length))
            accepted++
            continue
          }
          const bytes = new Uint8Array(await file.arrayBuffer())
          if (bytes.length !== file.size) continue
          if (cartridgeKind(type)) cartridgeBytes += bytes.length
          const name = file.name.slice(0, file.name.lastIndexOf('.'))
          games.push(type === 'chip' ? [name, bytes] : [name, bytes, type])
          accepted++
        } catch {}
      }
      // Only counts cross the bridge for entries we could not import.
      games.skipped = inspected - accepted
      if (inspected < files.length) games.truncated = true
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
    const bridge = nativeGames()
    if (bridge) {
      Promise.resolve(bridge.postMessage({op:'export', data})).catch(() => {})
      return true
    }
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

// A source supplies data-only games. Manual reads are confirmed every time. Sync uses a separate, device-local grant.
let gameSourceController
function nativeGames() {
  const bridge = window.webkit?.messageHandlers?.bluefinGames ?? window.bluefinGames
  return typeof bridge?.postMessage === 'function' ? bridge : null
}
export function cancelGameImports() {
  gameSourceController?.abort()
  gameSourceController = undefined
}
// The packaged applications prompt and verify files natively. The bridge
// belongs only to their bundled main frame. Never give it a generic fetch op.
async function nativeSource(bridge, address, automatic=false, revision="") {
  cancelGameImports()
  const controller = new AbortController()
  gameSourceController = controller
  const cancel = () => {
    try { Promise.resolve(bridge.postMessage({op:'cancel'})).catch(() => {}) } catch {}
  }
  const hidden = () => { if (document.hidden) controller.abort() }
  controller.signal.addEventListener('abort', cancel, {once:true})
  document.addEventListener?.('visibilitychange', hidden)
  try {
    const request = address ? {op:'source', address:gameSourceURL(address).href} : {op:'source'}
    if (automatic) {
      request.op = 'sync'
      if (revision) request.revision = revision
    }
    const result = await bridge.postMessage(request)
    if (controller.signal.aborted || !result || result.cancelled) return []
    if (!Array.isArray(result.games) || result.games.length > 128) throw Error('Invalid game batch')
    const source = gameSourceURL(result.sourceAddress).href
    if (address && source !== request.address) throw Error('Source changed')
    let remaining = 64 * 1024 * 1024
    const games = result.games.map(([name, encoded, kind]) => {
      const limit = new Map(Array.from(gameProfiles.values()).filter(([type]) => type !== 'source')).get(kind)
      if (!limit || typeof name !== 'string' || !name.trim() || name.length > 144 ||
          typeof encoded !== 'string' || encoded.length > 4 * Math.ceil(Math.min(limit, remaining) / 3))
        throw Error('Invalid game')
      const raw = atob(encoded)
      if (raw.length < 2 || raw.length > limit || raw.length > remaining) throw Error('Invalid game size')
      remaining -= raw.length
      const bytes = new Uint8Array(raw.length)
      for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i)
      return kind === 'chip' ? [name, bytes] : [name, bytes, kind]
    })
    games.sourceAddress = source
    games.sourceRevision = result.sourceRevision
    if (result.unchanged) {
      if (!revision || result.sourceRevision!==revision || games.length) throw Error('Invalid source revision')
      games.unchanged = true
    }
    return games
  } finally {
    controller.signal.removeEventListener('abort', cancel)
    document.removeEventListener?.('visibilitychange', hidden)
    if (gameSourceController === controller) gameSourceController = undefined
  }
}
function gameSourceURL(raw, base) {
  if(typeof raw!=='string'||raw.length>2048||/[\s\\]/.test(raw))throw Error('Invalid source address')
  const url=new URL(raw,base)
  if(url.protocol!=='https:'||url.username||url.password||url.hash||url.search)throw Error('Use an HTTPS source without credentials')
  if(base&&url.origin!==new URL(base).origin)throw Error('Game must use the source host')
  return url
}
async function boundedGameRead(url,limit,signal) {
  const response=await fetch(url,{credentials:'omit',referrerPolicy:'no-referrer',redirect:'error',cache:'no-store',signal})
  if(!response.ok||!response.body)throw Error('Source unavailable')
  if(Number(response.headers.get('content-length')||0)>limit)throw Error('File too large')
  const reader=response.body.getReader(),parts=[]
  let length=0
  try {
    for(;;){const {done,value}=await reader.read();if(done)break;length+=value.byteLength;if(length>limit)throw Error('File too large');parts.push(value)}
  } finally {await reader.cancel().catch(()=>{});reader.releaseLock()}
  const bytes=new Uint8Array(length);let offset=0
  for(const part of parts){bytes.set(part,offset);offset+=part.length}
  return bytes
}
export async function allowGameSync(address) {
  const url = gameSourceURL(address)
  cancelGameImports()
  const bridge = nativeGames()
  if (bridge) return (await bridge.postMessage({op:'allowSync',address:url.href}))?.approved === true
  return window.confirm('Sync this library automatically?\n\n'+url.href+'\n\nCheck when you open Games and every five minutes while browsing. Download up to 64 MiB per changed library. Files you add yourself stay on this device.')
}
export function stopGameSync(address) {
  cancelGameImports()
  const bridge = nativeGames()
  if (bridge) {
    try { Promise.resolve(bridge.postMessage({op:'stopSync',address:gameSourceURL(address).href})).catch(()=>{}) } catch {}
  }
}
// The Rust caller checks the device preference before dispatch and again on completion.
// Native hosts additionally require their own grant for this exact canonical URL.
export function syncGameSource(address, revision) {
  const target=gameSourceURL(address).href
  if (document.hidden || !target || (revision && !/^[a-f0-9]{64}$/.test(revision))) throw Error('Sync unavailable')
  const bridge=nativeGames()
  return bridge ? nativeSource(bridge,target,true,revision) : loadGameSource(target,undefined,undefined,true,revision)
}
export function reloadGameSource(address) {
  const bridge = nativeGames()
  return bridge ? nativeSource(bridge, address) : loadGameSource(address)
}
export function pickGameSource() {
  const bridge = nativeGames()
  if (bridge) return nativeSource(bridge)
  const address=window.prompt('Game source address (HTTPS .bluefin-games file)')
  if(address===null)return Promise.resolve([])
  return loadGameSource(address)
}
export async function importGameSource(text,budget=64*1024*1024) { return loadGameSource(null,text,budget) }
async function loadGameSource(address,text,budget=64*1024*1024,automatic=false,revision="") {
  if(!Number.isSafeInteger(budget)||budget<0||budget>64*1024*1024)throw Error('Import size limit')
  cancelGameImports()
  const controller=new AbortController(),deadline=setTimeout(()=>controller.abort(),45000)
  gameSourceController=controller
  const onHidden=()=>{if(document.hidden)controller.abort()}
  document.addEventListener?.('visibilitychange',onHidden)
  try {
    let base
    let sourceRevision
    if (address) {
      base=gameSourceURL(address).href
      if (!automatic && !window.confirm('Import games from '+new URL(base).host+'? Only add games you have permission to use.')) return []
      const manifest=await boundedGameRead(base,65536,controller.signal)
      sourceRevision=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',manifest)),b=>b.toString(16).padStart(2,'0')).join('')
      if (automatic && sourceRevision===revision) return Object.assign([],{sourceAddress:base,sourceRevision,unchanged:true})
      text=new TextDecoder().decode(manifest)
    }
    if(typeof text!=='string'||text.length>65536)throw Error('Source too large')
    const source=JSON.parse(text)
    if(source.version!==1||!Array.isArray(source.games)||source.games.length>128||Object.keys(source).some(k=>!['version','games'].includes(k)))throw Error('Unsupported game source')
    if(!base){if(!source.games.length)return [];base=gameSourceURL(source.games[0].url).href;if(!window.confirm('Import '+source.games.length+' games from '+new URL(base).host+'? Only add games you have permission to use.'))return []}
    const plan=source.games.map(game=>{
      if(!game||typeof game.title!=='string'||!game.title.trim()||game.title.length>72||/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/.test(game.title)||!/^([a-f0-9]{64})$/.test(game.sha256)||Object.keys(game).some(k=>!['title','url','sha256'].includes(k)))throw Error('Invalid game record')
      const url=gameSourceURL(game.url,base),path=url.pathname.toLowerCase()
      const [kind,limit]=gameProfile(path)||[]
      if(!kind||kind==='source')throw Error('Unsupported game format')
      return {...game,url:url.href,kind,limit}
    })
    const games=[],seen=new Set();let total=0
    for(const game of plan){
      if(seen.has(game.kind+':'+game.sha256))continue
      const bytes=await boundedGameRead(game.url,Math.min(game.limit,budget-total),controller.signal)
      if(bytes.length<2)throw Error('Empty game')
      const digest=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)),b=>b.toString(16).padStart(2,'0')).join('')
      if(digest!==game.sha256)throw Error('Game checksum changed')
      seen.add(game.kind+':'+digest);total+=bytes.length;games.push(game.kind==='chip'?[game.title,bytes]:[game.title,bytes,game.kind])
    }
    games.sourceAddress=address?base:undefined
    games.sourceRevision=sourceRevision
    return games
  }finally{clearTimeout(deadline);controller.abort();document.removeEventListener?.('visibilitychange',onHidden);if(gameSourceController===controller)gameSourceController=undefined}
}
