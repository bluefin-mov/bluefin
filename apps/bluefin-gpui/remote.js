// Linked media and input use only the authenticated Connect channel.
/**
 * @typedef {['applied' | 'declined', number] | ['media', Uint8Array] | ['ready', '' | 'preview', () => void, (frame: Uint8Array) => boolean] | ['poll' | 'ended' | 'denied', '']} RemoteEvent
 * @typedef {(...event: RemoteEvent) => Uint8Array | boolean | null | void} RemoteCallback
 * @typedef {(event: RemoteCallback) => () => void} RemoteStart
 * @typedef {(value: string, ticket: number) => [number, string] | string | null} GatewayReview
 */
/** @typedef {{active:boolean, prove:(context:Uint8Array)=>Promise<Uint8Array|undefined>}} PersonalRemote */
function authority() {
  return /** @type {typeof globalThis & {bluefinRemote?: PersonalRemote}} */ (globalThis).bluefinRemote
}
/**
 * @typedef {{MediaStreamTrackProcessor:new (options:{track:MediaStreamTrack, maxBufferSize:number})=>{readable:ReadableStream<VideoFrame|AudioData>},
 *   MediaStreamTrackGenerator:new (options:{kind:string})=>MediaStreamTrack & {writable:WritableStream<VideoFrame|AudioData>}}} Processors
 */
const processors = /** @type {typeof globalThis & Processors} */ (globalThis)
// A display label is never sent to a peer or looked up as an address.
// Cache it under BOTH the installation id and certificate in the unlocked vault.
const families = ['Linked device', 'iPhone', 'iPad', 'Mac', 'Windows PC', 'Android', 'Linux PC', 'Apple TV', 'Chromebook', 'Web browser']
export function deviceKind() {
  const agent = navigator.userAgent
  if (/AppleTV|tvOS/i.test(agent)) return 7
  if (/iPhone|iPod/i.test(agent)) return 1
  if (/iPad/i.test(agent) || (/Macintosh/i.test(agent) && navigator.maxTouchPoints > 1)) return 2
  if (/Android/i.test(agent)) return 5
  if (/CrOS/i.test(agent)) return 8
  if (/Macintosh|Mac OS X/i.test(agent)) return 3
  if (/Windows/i.test(agent)) return 4
  if (/Linux|X11/i.test(agent)) return 6
  return 9
}
function preferences() {
  return /** @type {typeof globalThis & {bluefinPreferences?:Pick<Storage,'getItem'|'setItem'>}} */ (globalThis).bluefinPreferences
}
/** @param {string} key */
function validKey(key) { return /^[a-f0-9]{128}$/.test(key) }
/** @param {string} text */
function validName(text) { return /^[\p{L}\p{N}][\p{L}\p{N}\p{M} ._’'()\-]{0,31}$/u.test(text) }
const names = 'bluefin.gpui.remote.'
/** @param {string} key @param {number} kind */
export function rememberDevice(key, kind) {
  if (!validKey(key) || !personalRemoteAvailable() || !Number.isInteger(kind) || kind < 1 || !families[kind]) return
  try { preferences()?.setItem(names + key, String(kind)) } catch { /* Labels are optional. */ }
}
/** @param {string} key */
export function deviceName(key) {
  if (validKey(key) && personalRemoteAvailable()) {
    try {
      const alias = preferences()?.getItem(names + 'alias.' + key)
      if (alias && validName(alias)) return alias
      const name = families[Number(preferences()?.getItem(names + key))]
      if (name) return name
    } catch { /* A missing label confers no access. */ }
  }
  return 'Linked device'
}
export function personalRemoteAvailable() {
  return remoteAvailable() && authority()?.active === true
}
// Some browsers expose WebCodecs without a VP8 decoder. Negotiate controls
// only before the host offers any capture, including a desktop stream.
export async function canPreview() {
  if (!canViewScreen()) return false
  try {
    const result = await VideoDecoder.isConfigSupported({codec:'vp8', optimizeForLatency:true})
    return result.supported === true
  } catch { return false }
}
function canViewScreen() {
  return typeof VideoDecoder !== 'undefined' && (canGenerateTrack() || typeof HTMLCanvasElement !== 'undefined')
}
function canGenerateTrack() {
  return typeof processors.MediaStreamTrackGenerator === 'function' &&
    typeof HTMLVideoElement.prototype.requestVideoFrameCallback === 'function'
}
export function canShareScreen() {
  return typeof navigator.mediaDevices?.getDisplayMedia === 'function' &&
    typeof VideoEncoder !== 'undefined' && typeof processors.MediaStreamTrackProcessor === 'function'
}
// Called before and after the inbound handshake. No surface is selected
// until the local user chooses one in the system picker.
export function canReceiveRequest() {
  return personalRemoteAvailable() && !active && !document.hidden && !document.querySelector('#gate, dialog[open]')
}
export function canApplyRemoteCommand() {
  return active && personalRemoteAvailable() && !document.hidden &&
    !!document.querySelector('#bf-remote.app-host[open]') && !document.querySelector('dialog[open]:not(#bf-remote)')
}
export function gatewayAvailable() { return !!gatewayUrl() }
/** @param {Uint8Array} context */
export async function remoteProof(context) {
  const receiving = !active
  if (receiving ? !canReceiveRequest() : !personalRemoteAvailable()) return
  const proof = await authority()?.prove(context)
  if (receiving ? canReceiveRequest() : active && personalRemoteAvailable()) return proof
  proof?.fill(0)
}
const stops = ['pagehide', 'bluefin-retire-media', 'bluefin-lock']
let active = false

export function remoteAvailable() {
  return window.isSecureContext && window.top === window &&
    (location.protocol === 'https:' || ['localhost', '127.0.0.1'].includes(location.hostname)) &&
    !document.documentElement.hasAttribute('data-bluefin-android') &&
    location.hostname !== 'appassets.androidplatform.net' &&
    typeof HTMLDialogElement !== 'undefined' && typeof HTMLDialogElement.prototype.showModal === 'function'
}

// The operator pins a single stream on a separate sibling origin. Never take
// gateway URLs from links, library metadata, query strings or other peers.
function gatewayUrl() {
  const meta = document.head.querySelector('meta[name="bluefin-moonlight"]')
  if (!(meta instanceof HTMLMetaElement)) return
  const value = meta.content
  if (!value || location.protocol !== 'https:') return
  const match = /^https:\/\/([a-z0-9-]+(?:\.[a-z0-9-]+){2,})(?::[1-9]\d{0,4})?\/stream\.html\?hostId=(0|[1-9]\d{0,9})&appId=(0|[1-9]\d{0,9})$/.exec(value)
  if (!match) return
  const [, host, hostId, appId] = match
  if (!host || !hostId || !appId || +hostId > 4294967295 || +appId > 4294967295) return
  if (host === location.hostname || host.slice(host.indexOf('.')) !== location.hostname.slice(location.hostname.indexOf('.'))) return
  try {
    const url = new URL(value)
    if (url.hostname === host && url.href === value && !/^\d+$/.test(host.slice(host.lastIndexOf('.') + 1))) return url
  } catch { /* Invalid operator settings disable the gateway. */ }
}

/**
 * @template {keyof HTMLElementTagNameMap} Tag
 * @param {Tag} tag
 * @param {string} text
 * @param {HTMLElement} parent
 * @returns {HTMLElementTagNameMap[Tag]}
 */
function element(tag, text, parent) {
  const node = document.createElement(tag)
  node.textContent = text
  parent.append(node)
  return node
}

// Same-origin, top-level Chrome Native Messaging. No local HTTP service,
// page token, passkey export or browser extension on the viewing device.
/**
 * @typedef {{postMessage:(frame:number[])=>void, disconnect:()=>void,
 *   onDisconnect:{addListener:(callback:()=>void)=>void},
 *   onMessage:{addListener:(callback:(value:unknown)=>void)=>void}}} DesktopPort
 * @typedef {{connect:(id:string, options:{name:string})=>DesktopPort,
 *   sendMessage:(id:string, message:string)=>Promise<unknown>,lastError?:unknown}} DesktopRuntime
 */
const hostExtension = 'jdchbbamjeagdfobblpbcnpfapoicmbg'
const inputLabel = 'bluefin-desktop/1'
function desktopRuntime() {
  if (location.origin !== 'https://bluefin.mov' || location.pathname !== '/' || window.top !== window) return
  return /** @type {typeof globalThis & {chrome?:{runtime?:DesktopRuntime}}} */ (globalThis).chrome?.runtime
}
/** @param {MediaStreamTrack} screen */
function wholeMonitor(screen) {
  return screen.readyState === 'live' && !screen.muted && screen.enabled &&
    screen.getSettings().displaySurface === 'monitor'
}

// The installed app can keep one explicitly selected monitor open across
// calls. The helper, its approval and its lease never leave this document.
/**
 * @typedef {{track:MediaStreamTrack, port:DesktopPort, valid:()=>boolean}} DisplayLoan
 * @typedef {{includes:(key:string)=>boolean, stop:()=>void,
 *   borrow:(key:string, end:()=>void)=>DisplayLoan|undefined}} HostSession
 */
/** @type {HostSession | undefined} */
let hostSession
// Probe the installed bridge once. Its response only makes the action
// visible. The OS picker and native helper authorize the actual display.
/** @type {DesktopRuntime | undefined} */
let probedRuntime
let bridgeAvailable = false
export function hostAvailable() {
  const runtime = desktopRuntime()
  if (!runtime?.sendMessage || !canShareScreen() || !personalRemoteAvailable()) return false
  if (runtime !== probedRuntime) {
    probedRuntime = runtime
    bridgeAvailable = false
    runtime.sendMessage(hostExtension, inputLabel).then(value => {
      if (runtime !== probedRuntime || value !== true) return
      bridgeAvailable = true
      window.dispatchEvent(new Event('resize'))
    }).catch(() => {})
  }
  return bridgeAvailable
}
/** @param {(key:string)=>boolean} includes */
export function stopHost(includes) {
  if (hostSession?.includes === includes) hostSession.stop()
}
/** @param {(key:string)=>boolean} includes */
export function beginHost(includes) {
  const runtime = desktopRuntime()
  if (!runtime || !hostAvailable() || !canReceiveRequest() || hostSession) throw Error('Desktop unavailable')
  return new Promise(resolve => {
    const prompt = element('dialog', '', document.body)
    prompt.id = 'bf-remote'
    element('style', styles, prompt)
    const panel = element('section', '', prompt)
    element('strong', 'Host this desktop', panel)
    const text = element('p', 'Your linked devices with this personal passkey can reconnect and control apps on the selected display without asking again. Hosting continues until you stop it, lock or quit Bluefin. Audio stays off.', panel)
    const cancel = element('button', 'Cancel', panel)
    const start = element('button', 'Choose display and allow control', panel)
    start.className = 'primary'
    const banner = document.createElement('aside')
    banner.id = 'bf-hosting'
    banner.style.cssText = 'position:fixed;inset:8px auto auto 8px;z-index:2147483647;background:#112c45;color:white;padding:10px 14px;border-radius:12px;font:14px system-ui'
    const info = element('span', '', banner)
    const revoke = element('button', 'Stop hosting', banner)
    revoke.style.cssText = 'margin-left:12px;font:inherit;padding:6px 10px;border-radius:8px'
    let closed = false, armed = false, borrowed = false, receiving = false
    /** @type {MediaStream | undefined} */
    let stream
    /** @type {DesktopPort | undefined} */
    let port
    /** @type {(() => void) | undefined} */
    let endCall
    const live = () => !closed && personalRemoteAvailable()
    const pulse = window.setInterval(() => {
      if (!live()) return stop()
      if (!armed) return
      const display = stream?.getVideoTracks()[0]
      if (!display || !wholeMonitor(display) || !port) return stop()
      if (!receiving) {
        try { port.postMessage([0]) } catch { return stop() }
      }
    }, 1000)
    function notice() {
      info.textContent = borrowed ? 'Desktop connected' : 'Desktop ready'
    }
    function stop() {
      if (closed) return
      closed = true
      clearInterval(pulse)
      for (const name of stops) window.removeEventListener(name, stop)
      if (hostSession?.includes === includes) hostSession = undefined
      endCall?.()
      port?.disconnect()
      stream?.getTracks().forEach(t => t.stop())
      prompt.close()
      prompt.remove()
      banner.remove()
      resolve(undefined)
    }
    hostSession = {includes, stop, borrow(key, end) {
      const display = stream?.getVideoTracks()[0]
      const helper = port
      if (!live() || !armed || borrowed || !helper || !display || !wholeMonitor(display) ||
          !validKey(key) || !includes(key)) return
      const track = display.clone()
      const valid = () => live() && endCall === end && includes(key) && wholeMonitor(display) && wholeMonitor(track)
      borrowed = true
      endCall = end
      notice()
      // A returned loan cannot operate a later connection. Release held
      // input before another borrower can receive the same approved monitor.
      return {track, valid, port:{
        onMessage:{addListener() {}}, onDisconnect:{addListener() {}},
        postMessage(frame) {
          if (!valid()) return stop()
          receiving = true
          helper.postMessage(frame)
        },
        disconnect() {
          if (endCall !== end) return
          endCall = undefined
          track.stop()
          receiving = borrowed = false
          if (closed) return
          try { helper.postMessage([1]) } catch { return stop() }
          notice()
        },
      }}
    }}
    for (const name of stops) window.addEventListener(name, stop)
    prompt.oncancel = stop
    cancel.onclick = stop
    revoke.onclick = stop
    const failed = () => {
      if (armed || closed) return stop()
      stream?.getTracks().forEach(t => t.stop())
      text.textContent = 'Hosting did not start. Check display and input permissions.'
      cancel.textContent = 'Close'
      start.remove()
      port?.disconnect()
    }
    start.onclick = async event => {
      if (!event.isTrusted || start.disabled || document.hidden || !live()) return
      start.disabled = true
      try {
        const selected = await navigator.mediaDevices.getDisplayMedia({video:{frameRate:{ideal:120}},audio:false})
        if (!live()) { selected.getTracks().forEach(t => t.stop()); return stop() }
        stream = selected
        const display = selected.getVideoTracks()[0]
        if (!display || !wholeMonitor(display) || selected.getTracks().length !== 1) return failed()
        display.onended = display.onmute = stop
        text.textContent = 'Approve keyboard and mouse control on this computer to start hosting.'
        port = runtime.connect(hostExtension, {name:inputLabel})
        port.onDisconnect.addListener(failed)
        port.onMessage.addListener(value => {
          if (value !== 'approved' || armed || !live() || !wholeMonitor(display)) return stop()
          armed = true
          prompt.close()
          prompt.remove()
          notice()
          document.body.append(banner)
        })
      } catch { failed() }
    }
    try { prompt.showModal() } catch { stop() }
  })
}

// Physical keyboard usages, independent of the text or layout on the viewer.
// System shortcuts reserved by the browser or OS never reach this handler.
const usages = new Map([
  ...Array.from('ABCDEFGHIJKLMNOPQRSTUVWXYZ', (letter, i) => /** @type {[string,number]} */ (['Key' + letter, i + 4])),
  ...Array.from('1234567890', (digit, i) => /** @type {[string,number]} */ (['Digit' + digit, i + 30])),
  ...('Enter Escape Backspace Tab Space Minus Equal BracketLeft BracketRight Backslash IntlBackslash Semicolon Quote Backquote Comma Period Slash CapsLock ' +
    'F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12').split(' ').map((key,i) => /** @type {[string,number]} */ ([key,i+40])),
  ...'Insert Home PageUp Delete End PageDown ArrowRight ArrowLeft ArrowDown ArrowUp'.split(' ').map((key,i) => /** @type {[string,number]} */ ([key,i+73])),
  ...'ControlLeft ShiftLeft AltLeft MetaLeft ControlRight ShiftRight AltRight MetaRight'.split(' ').map((key,i) => /** @type {[string,number]} */ ([key,i+224])),
])
/**
 * @param {HTMLVideoElement | HTMLCanvasElement} player
 * @param {HTMLButtonElement} toggle
 * @param {HTMLButtonElement} escape
 * @param {HTMLElement} status
 * @param {(frame:number[])=>void} send
 */
function bindDesktop(player, toggle, escape, status, send) {
  const events = new AbortController()
  const {signal} = events
  const keys = new Set(), buttons = new Set()
  let focused = false
  /** @type {HTMLElement} */
  const target = player
  player.tabIndex = 0
  // A touch viewer has no hardware keyboard or wheel. Keep focus on the
  // picture and emit the same bounded physical usages as a hardware key.
  const footer = status.parentElement
  if (!footer) throw Error('Missing control bar')
  const show = element('button', 'Keys', footer)
  show.hidden = true
  const pad = element('div', '', footer)
  pad.className = 'keypad'
  pad.hidden = true
  const shift = element('button', 'Shift', pad)
  function resetPad() {
    shift.setAttribute('aria-pressed', 'false')
    show.setAttribute('aria-expanded', 'false')
    pad.hidden = true
  }
  resetPad()
  /** @param {HTMLButtonElement} b @param {()=>void} action */
  function tool(b, action) {
    b.onpointerdown = e => e.preventDefault()
    b.onmousedown = e => e.preventDefault()
    b.onclick = e => {
      if (!focused || signal.aborted || !e.isTrusted || document.hidden ||
          document.activeElement !== player || !personalRemoteAvailable()) return
      action()
    }
  }
  tool(show, () => {
    if (!pad.hidden) return resetPad()
    pad.hidden = false
    show.setAttribute('aria-expanded', 'true')
  })
  tool(shift, () => shift.setAttribute('aria-pressed', String(shift.getAttribute('aria-pressed') !== 'true')))
  /** @param {string} name @param {string} code */
  function softKey(name, code) {
    const usage = usages.get(code)
    if (!usage) throw Error('Unknown keyboard usage')
    tool(element('button', name, pad), () => {
      if (keys.has(usage)) return
      const shifted = shift.getAttribute('aria-pressed') === 'true' && !keys.has(225) && !keys.has(229)
      if (shifted) send([2,225,1])
      send([2,usage,1])
      send([2,usage,0])
      if (shifted) send([2,225,0])
      shift.setAttribute('aria-pressed', 'false')
    })
  }
  for (const digit of '1234567890') softKey(digit, 'Digit' + digit)
  for (const letter of 'QWERTYUIOPASDFGHJKL') softKey(letter, 'Key' + letter)
  softKey('⌫', 'Backspace')
  pad.append(shift)
  for (const letter of 'ZXCVBNM') softKey(letter, 'Key' + letter)
  softKey(',', 'Comma')
  softKey('.', 'Period')
  for (const key of ['Tab', 'Space', 'Enter']) softKey(key, key)
  softKey('←', 'ArrowLeft')
  softKey('↑', 'ArrowUp')
  softKey('↓', 'ArrowDown')
  softKey('→', 'ArrowRight')
  tool(element('button', 'Right click', pad), () => {
    if (buttons.size) return
    send([3,2,1])
    send([3,2,0])
  })
  tool(element('button', 'Scroll up', pad), () => send([5,5]))
  tool(element('button', 'Scroll down', pad), () => send([5,11]))
  function release() {
    if (!focused) return
    focused = false
    keys.clear()
    buttons.clear()
    toggle.textContent = 'Take control'
    escape.hidden = show.hidden = true
    resetPad()
    status.textContent = 'View only • Control available'
    player.style.touchAction = ''
    send([1])
  }
  toggle.onclick = e => {
    if (!e.isTrusted || document.hidden || signal.aborted || !personalRemoteAvailable()) return
    if (focused) return release()
    player.focus({preventScroll:true})
    if (document.activeElement !== player) return
    focused = true
    player.style.touchAction = 'none'
    toggle.textContent = 'Release control'
    escape.hidden = show.hidden = false
    status.textContent = 'Controlling desktop • Esc releases control'
  }
  escape.hidden = true
  tool(escape, () => {
    send([2,41,1])
    send([2,41,0])
  })
  // Keep the picture focused until the release action itself runs.
  toggle.onpointerdown = toggle.onmousedown = e => e.preventDefault()
  window.addEventListener('blur', release, {signal})
  target.addEventListener('blur', release, {signal})
  target.addEventListener('pointercancel', release, {signal})
  target.addEventListener('contextmenu', e => { if (focused) e.preventDefault() }, {signal})
  /** @param {KeyboardEvent} e */
  function key(e) {
    if (!focused || !e.isTrusted || document.activeElement !== player) return
    e.preventDefault()
    if (e.code === 'Escape') return release()
    const usage = usages.get(e.code), down = e.type === 'keydown'
    if (!usage || keys.has(usage) === down || e.repeat) return
    if (down) keys.add(usage)
    else keys.delete(usage)
    send([2,usage,+down])
  }
  target.addEventListener('keydown', key, {signal})
  target.addEventListener('keyup', key, {signal})

  // Map through object-fit:contain, excluding the letterbox bars. Browsers
  // coalesce pointermove at display cadence. Send the final position before
  // each button edge, including the end of a drag outside the picture.
  /** @param {MouseEvent} e */
  function move(e) {
    const box = player.getBoundingClientRect()
    const width = player instanceof HTMLVideoElement ? player.videoWidth : player.width
    const height = player instanceof HTMLVideoElement ? player.videoHeight : player.height
    const scale = Math.min(box.width / width, box.height / height)
    const w = width * scale, h = height * scale
    if (!w || !h) return false
    const x = (e.clientX - box.left - (box.width - w) / 2) / w
    const y = (e.clientY - box.top - (box.height - h) / 2) / h
    if (!buttons.size && (x < 0 || y < 0 || x > 1 || y > 1)) return false
    const left = Math.round(Math.max(0, Math.min(1,x)) * 65535)
    const top = Math.round(Math.max(0, Math.min(1,y)) * 65535)
    send([4,left >> 8,left & 255,top >> 8,top & 255])
    return true
  }
  /** @param {PointerEvent} e */
  function pointer(e) {
    if (!focused || !e.isTrusted || !e.isPrimary) return
    e.preventDefault()
    const down = e.type === 'pointerdown'
    if (!move(e)) {
      if (e.type === 'pointerup' && buttons.size) release()
      return
    }
    if (e.type === 'pointermove' || e.button < 0 || e.button > 2 || buttons.has(e.button) === down) return
    if (down) {
      player.setPointerCapture(e.pointerId)
      buttons.add(e.button)
    } else buttons.delete(e.button)
    send([3,e.button,+down])
  }
  target.addEventListener('pointermove', pointer, {signal})
  target.addEventListener('pointerdown', pointer, {signal})
  target.addEventListener('pointerup', pointer, {signal})
  target.addEventListener('wheel', e => {
    if (!focused || !e.isTrusted || !e.deltaY || !move(e)) return
    e.preventDefault()
    const count = Math.min(7, Math.max(1, Math.round(Math.abs(e.deltaY) / (e.deltaMode === 0 ? 100 : 1))))
    send([5,8 + Math.sign(e.deltaY) * count])
  }, {signal,passive:false})
  return () => events.abort()
}

const styles = [
  '#bf-remote{color-scheme:dark;width:min(32rem,92vw);padding:0;background:#0b2034;color:#f2f6ff;border:1px solid #38506a;border-radius:20px;box-shadow:0 18px 80px #0008;font:16px/1.45 system-ui;text-align:left;max-height:94dvh}',
  '#bf-remote.app-host[open]{position:fixed;inset:auto 12px 12px auto;margin:0;max-height:70dvh;z-index:2147483647}',
  '#bf-remote.app-host section{padding:12px 16px;gap:7px;font-size:14px}',
  '#bf-remote.app-host header,#bf-remote.app-host footer{padding:8px 16px;font-size:14px}',
  '#bf-remote.app-view figure{margin:0;min-width:0;display:grid;gap:4px;font-size:14px;color:#c3d2e4}',
  '#bf-remote.app-view header{flex-wrap:nowrap}#bf-remote.app-view strong{min-width:0}',
  '#bf-remote .app-buttons{display:grid;grid-template-columns:1fr 1fr;gap:10px}',
  '#bf-remote .app-buttons button:disabled{background:#10283e;color:#9bafc3;cursor:default}',
  '#bf-remote .app-buttons button:enabled:last-child{background:#b8dbff;color:#092643}',
  '#bf-remote .device-name{display:flex;gap:8px;align-items:center;justify-content:flex-end}',
  '#bf-remote .device-name input{flex:1;font:inherit}#bf-remote .device-name button{background:transparent;border:none;padding:4px 6px;color:#b6d7ff}',
  '#bf-remote .app-buttons button:last-child{grid-column:1/-1}',
  '#bf-remote .feed{display:block;width:100%;max-height:45dvh;object-fit:contain;border-radius:12px;background:#061220}',
  '#bf-remote::backdrop{background:#02111fd9}',
  '#bf-remote header,#bf-remote footer{display:flex;align-items:center;justify-content:space-between;gap:12px;padding:14px 20px;background:#112c45;flex-wrap:wrap}',
  '#bf-remote strong{font-size:18px;overflow-wrap:anywhere}#bf-remote section{padding:20px;display:grid;gap:14px}',
  '#bf-remote p{margin:0;color:#c3d2e4;overflow-wrap:anywhere}',
  '#bf-remote button,#bf-remote input:not([type=checkbox]){border:1px solid #496481;border-radius:12px;padding:11px 15px;color:inherit;background:#163754;font:inherit;min-width:0}',
  '#bf-remote input:not([type=checkbox]){font:14px monospace;user-select:text;-webkit-user-select:text}',
  '#bf-remote button{font-weight:600;cursor:pointer}#bf-remote button:hover{background:#245074}',
  '#bf-remote button.primary{background:#bacdff;color:#071828;border-color:transparent}#bf-remote button.primary:hover{background:#d9e4ff}',
  '#bf-remote a{color:#bdd4ff}#bf-remote :focus-visible{outline:3px solid #7de9ec;outline-offset:2px}',
  '@media(max-height:680px){',
  '#bf-remote.app-view header,#bf-remote.app-view footer{padding:6px 12px;font-size:14px}',
  '#bf-remote.app-view section{padding:8px 12px;gap:6px}',
  '#bf-remote.app-view .app-buttons{gap:6px}',
  '#bf-remote.app-view .app-buttons button,#bf-remote.app-view header button{min-height:44px;padding:7px 10px}',
  '#bf-remote.app-view .feed{max-height:clamp(8rem,94dvh - 22rem,45dvh)}',
  '}',
  '@media(min-width:540px) and (max-height:480px){',
  '#bf-remote.app-view{width:min(52rem,94vw)}',
  '#bf-remote.app-view section:has(figure){grid-template-columns:1fr 1fr;align-items:center;column-gap:14px}',
  '#bf-remote.app-view figure{grid-column:1;grid-row:1/3}',
  '#bf-remote.app-view .feed{max-height:45dvh}',
  '}',
  '#bf-remote.wide[open]{display:flex;flex-direction:column;width:100vw;max-width:100vw;height:100dvh;max-height:100dvh;box-sizing:border-box;border:0;border-radius:0}',
  '#bf-remote.wide section{display:flex;flex:1;min-height:0;padding:0;background:#000}',
  '#bf-remote.wide header,#bf-remote.wide footer{padding:6px 16px;font-size:14px}',
  '#bf-remote.wide strong{min-width:0;overflow-wrap:anywhere;flex:1}',
  '#bf-remote.wide button{padding:8px 12px}',
  '#bf-remote.wide footer:has(.keypad){padding:6px 8px;gap:6px}',
  '#bf-remote .keypad:not([hidden]){display:grid;width:100%;max-width:40rem;margin:auto;grid-template-columns:repeat(10,1fr);gap:3px;max-height:42dvh;overflow:auto}',
  '#bf-remote .keypad button{padding:0;font-size:14px;border-radius:7px;min-height:38px;touch-action:manipulation}',
  '#bf-remote .keypad button[aria-pressed=true]{background:#bacdff;color:#071828}',
  '#bf-remote .keypad button:nth-child(41),#bf-remote .keypad button:nth-child(43){grid-column:span 2}',
  '#bf-remote .keypad button:nth-child(42),#bf-remote .keypad button:nth-last-child(-n+3){grid-column:span 3}',
  '@media(max-width:500px){#bf-remote.wide footer p{font-size:12px}#bf-remote.wide footer:has(.keypad) button{font-size:12px}}',
  '@media(max-height:480px){#bf-remote.wide footer p{display:none}#bf-remote.wide footer:not(:has(button)){display:none}}',
  '#bf-remote iframe,#bf-remote video,#bf-remote.wide canvas{display:block;width:100%;height:100%;border:0;object-fit:contain}',
].join('\n')

/**
 * @param {RemoteStart | null} start
 * @param {boolean} hosted
 * @param {GatewayReview | null} review
 * @param {'view' | 'share' | 'gateway'} mode
 * @param {string} key
 * @param {(() => void) | null} repaint
 * @returns {boolean}
 */
export function openRemote(start, hosted, review, mode, key, repaint) {
  if (!remoteAvailable() || active || document.hidden || document.querySelector('dialog[open]')) return false
  let label = deviceName(key)
  const gateway = mode === 'gateway'
  const pinned = gateway && hosted && gatewayUrl()
  const manual = gateway && !hosted && typeof review === 'function'
  if (gateway) {
    if (!pinned && !manual) return false
  } else if (!personalRemoteAvailable() || !start || !validKey(key) ||
             !(mode === 'view' || mode === 'share')) return false
  if (manual) review('', 0)
  const dialog = document.createElement('dialog')
  dialog.id = 'bf-remote'
  dialog.setAttribute('aria-label', 'Remote desktop')
  element('style', styles, dialog)
  const header = element('header', '', dialog)
  const title = element('strong', 'Remote desktop', header)
  const close = button('Close', dismiss, header)
  const body = element('section', '', dialog)
  const footer = element('footer', '', dialog)
  const status = element('p', 'Use only devices and content you have permission to access and share. Protected video may be blank.', footer)
  status.setAttribute('role', 'status')

  let done = false, sending = false, viewing = false, linked = false
  let picture = false, expires = 0
  let appControl = false, appPreview = false, acceptsVideo = false
  /** @type {HTMLButtonElement[]} */
  const appActions = []
  /** @type {HTMLButtonElement | undefined} */
  let sound
  /** @type {(() => void) | undefined} */
  let cancel
  /** @type {(() => void) | undefined} */
  let wake
  /** @type {MediaStream | undefined} */
  let capture
  /** @type {HTMLVideoElement | HTMLCanvasElement | undefined} */
  let video
  /** @type {number | undefined} */
  let timer

  /**
   * @param {string} text
   * @param {(event: MouseEvent) => void} action
   * @param {HTMLElement} [parent]
   */
  function button(text, action, parent = body) {
    const b = element('button', text, parent)
    b.type = 'button'
    b.onclick = action
    return b
  }
  /** @param {string} label */
  function field(label) {
    const input = element('input', '', body)
    input.autocomplete = 'off'
    input.autocapitalize = 'none'
    input.spellcheck = false
    input.setAttribute('aria-label', label)
    input.placeholder = label
    return input
  }
  /** @param {string} text */
  function reset(text) {
    body.replaceChildren()
    status.textContent = text
    close.focus()
  }
  /**
   * @param {number} ms
   * @param {string} message
   */
  function deadline(ms, message) {
    clearTimeout(timer)
    expires = Date.now() + ms
    timer = setTimeout(() => sending && dialog.classList.contains('app-host') ? dismiss() : finish(message), ms)
  }
  /** @param {string} message */
  function finish(message) {
    if (done) return
    done = true
    stopPreview()
    endControl()
    if (manual && review) review('', 0)
    clearTimeout(timer)
    capture?.getTracks().forEach(track => track.stop())
    for (const closeResource of dispose.splice(0)) {
      try { closeResource() } catch { /* Retire every remaining device. */ }
    }
    queue.length = backlog = 0
    if (video instanceof HTMLCanvasElement) video.width = video.height = 0
    if (video instanceof HTMLVideoElement) {
      if (video.srcObject instanceof MediaStream) video.srcObject.getTracks().forEach(track => track.stop())
      video.srcObject = null
    }
    wake = undefined
    footer.replaceChildren(status)
    cancel?.()
    // Removing a gateway frame destroys its browsing context and input handlers.
    dialog.classList.remove('wide', 'app-host', 'app-view')
    close.textContent = 'Close'
    reset(message)
    title.textContent = 'Remote desktop'
    button('Return to Bluefin', dismiss).className = 'primary'
  }
  function dismiss() {
    for (const name of stops) window.removeEventListener(name, dismiss)
    document.removeEventListener('visibilitychange', visibility)
    document.removeEventListener('play', playback, true)
    finish('')
    dialog.close()
    dialog.remove()
    active = false
  }
  function visibility() {
    // A sender normally switches to the window they just selected.
    if (document.hidden && (viewing || dialog.classList.contains('app-host'))) dismiss()
  }
  /** @param {Event} event */
  function playback(event) {
    if (event.target instanceof HTMLMediaElement && event.target !== video && !dialog.classList.contains('app-host')) dismiss()
  }
  /** @type {DesktopPort | undefined} */
  let native
  /** @type {(() => void) | undefined} */
  let unbind
  /** @type {number | undefined} */
  let pulse
  /** @type {DisplayLoan | undefined} */
  let loan
  let approved = false
  /** @type {((frame: Uint8Array) => boolean) | undefined} */
  let permit
  /** @param {Uint8Array} frame */
  function authorized(frame) {
    if (done || !linked || !personalRemoteAvailable() || !permit) return false
    if (loan && !loan.valid()) return false
    try { return permit(frame) === true } catch { return false }
  }

  function endControl() {
    clearInterval(pulse)
    permit = undefined
    unbind?.()
    native?.disconnect()
    native = undefined
    loan = undefined
  }
  function useHostedDisplay() {
    if (!sending || !hostSession || !authorized(Uint8Array.of(0))) return false
    loan = hostSession.borrow(key, dismiss)
    if (!loan) return false
    const screen = loan.track
    native = loan.port
    approved = true
    capture = new MediaStream([screen])
    screen.onended = screen.onmute = dismiss
    clearTimeout(timer)
    expires = 0
    close.textContent = 'Disconnect'
    title.textContent = 'Sharing your desktop'
    reset(label + ' can use this desktop. Stop hosting to prevent reconnection.')
    enqueue(Uint8Array.of(1, 1))
    if (!done) void encodeVideo(screen).catch(unavailable)
    return true
  }
  function controlEnded() {
    finish('Desktop control ended. Check the Bluefin Remote host and permissions, then reconnect.')
  }
  /** @param {MediaStreamTrack} screen */
  function allowDesktop(screen) {
    return new Promise(resolve => {
      const runtime = desktopRuntime()
      if (!runtime || !sending || !authorized(Uint8Array.of(0))) return resolve(false)
      const port = runtime.connect(hostExtension, {name:inputLabel})
      native = port
      port.onDisconnect.addListener(() => {
        void runtime.lastError
        resolve(false)
        controlEnded()
      })
      port.onMessage.addListener(value => {
        if (value !== 'approved' || approved || done || !wholeMonitor(screen) ||
            !personalRemoteAvailable() || (expires && Date.now() >= expires)) return controlEnded()
        approved = true
        // Keep the locally approved helper alive only during negotiation.
        // Once connected only the viewer can supply the input heartbeat.
        pulse = window.setInterval(() => {
          if (!wholeMonitor(screen) || !authorized(Uint8Array.of(0))) return controlEnded()
          try { port.postMessage([0]) } catch { controlEnded() }
        }, 1000)
        resolve(true)
      })
    })
  }
  /** @type {Uint8Array[]} */
  const queue = []
  /** @type {Array<() => void>} */
  const dispose = []
  let backlog = 0
  // Count encoded chunks until the peer decodes them. A congested browser
  // drops raw frames before encoding rather than buffering old desktop video.
  // Estimate the pipeline from the shortest observed round trip and the
  // rate the receiver is actually consuming. Counting only the capture rate
  // here lets eight stale frames pile up on slow relay paths.
  /** @type {number[]} */
  const sent = []
  let minReceipt = Infinity, lastReceipt = 0, interval = 0, captureHz = 60
  let flightAudio = 0, flightPreview = 0
  function windowSize() {
    if (!Number.isFinite(minReceipt)) return 3
    const period = Math.max(1000 / captureHz, interval)
    return Math.min(8, Math.max(2, Math.ceil(minReceipt / period) + 1))
  }
  // A single capture is active at a time. Wait with the track processor's
  // one-frame buffer so a static desktop's final change survives congestion.
  /** @type {(() => void) | undefined} */
  let resumeVideo
  function videoReady() {
    resumeVideo?.()
    resumeVideo = undefined
  }
  let pendingWrites = 0
  let controlOffered = false
  let audioOffered = false
  /** @param {Uint8Array} frame */
  function enqueue(frame) {
    if (done) return
    if (!linked || !personalRemoteAvailable()) return unavailable()
    // Collapse only adjacent, unsent absolute motion. Never skip a button
    // edge, key, scroll, heartbeat or release, even during a long drag.
    const last = queue[queue.length - 1]
    if (frame[0] === 4 && frame[1] === 4 && last?.[0] === 4 && last[1] === 4 &&
        last.length === frame.length) {
      queue[queue.length - 1] = frame
      return
    }
    if (queue.length >= 32 || frame.byteLength > 2097152 ||
        backlog + frame.byteLength > 3145728) return unavailable()
    backlog += frame.byteLength
    // Application acknowledgments don't depend on preview pixels. Keep
    // acknowledgments FIFO and leave all video dependencies in order.
    const preview = frame[0] === 7 || frame[0] === 8 ? queue.findIndex(item => item[0] === 9) : -1
    if (preview < 0) queue.push(frame)
    else queue.splice(preview, 0, frame)
    wake?.()
  }
  /** @param {number[]} frame */
  function sendInput(frame) {
    if (done) return
    const bytes = Uint8Array.from(frame)
    if (document.hidden || !controlOffered || !authorized(bytes)) return controlEnded()
    enqueue(Uint8Array.of(4, ...frame))
  }
  function enableViewer() {
    if (sending || done || unbind || !picture || !video || !controlOffered) return
    const toggle = button('Take control', () => {}, footer)
    const escape = button('Send Esc', () => {}, footer)
    unbind = bindDesktop(video, toggle, escape, status, sendInput)
    status.textContent = 'View only • Control available'
    sendInput([0])
    pulse = window.setInterval(() => sendInput([0]), 1000)
  }
  /** @param {Uint8Array} data */
  function applyInput(data) {
    const screen = capture?.getVideoTracks()[0]
    if (!sending || !approved || !native || !screen || !wholeMonitor(screen) ||
        data[0] !== 4 || !authorized(data.subarray(1))) return false
    clearInterval(pulse)
    native.postMessage(Array.from(data.subarray(1)))
    return true
  }
  function desktopEntry() {
    if (!manual || !review) return
    reset('Use the Desktop stream link from a Moonlight Web gateway you trust. Leave out passwords and tokens.')
    const input = field('HTTPS Desktop stream link')
    input.maxLength = 512
    input.inputMode = 'url'
    element('p', 'Pair Sunshine with Moonlight Web first. Choose Desktop there and copy its stream address.', body)
    button('Review connection', e => {
      if (!e.isTrusted || !input.isConnected || done || document.hidden) return
      const reviewed = review(input.value.trim(), 0)
      if (!Array.isArray(reviewed)) {
        status.textContent = 'Use HTTPS and a separate DNS name, followed by /stream.html?hostId=1&appId=2 with your own IDs.'
        input.focus()
        return
      }
      const ids = new URL(input.value.trim()).searchParams
      input.value = ''
      const [ticket, origin] = reviewed
      gatewayPrompt(origin, ticket, ids)
    }).className = 'primary'
    input.focus()
  }
  /**
   * @param {string} origin
   * @param {number} [ticket]
   * @param {URLSearchParams} [ids]
   */
  function gatewayPrompt(origin, ticket, ids) {
    reset('Check the entire address. Only continue if you recognize this gateway and have permission to use the computer.')
    element('strong', origin, body).style.overflowWrap = 'anywhere'
    if (ids) element('p', 'Host ' + ids.get('hostId') + ' · App ' + ids.get('appId'), body)
    element('p', 'This independent site can see your network address and receives your keyboard, pointer and supported gamepad input. Never enter a Bluefin passkey or library password here.', body)
    element('p', 'Closing the viewer leaves the computer signed in. Some browsers or gateways block embedded sessions.', body)
    if (manual) element('p', 'Moonlight Web normally keeps sign-in on its own site. If the viewer cannot sign in, open the desktop in a new tab. You must close that tab separately.', body)
    const login = element('a', 'Open gateway sign-in in a new tab', body)
    login.href = origin + '/'
    login.target = '_blank'
    login.rel = 'noopener noreferrer'
    /**
     * @param {MouseEvent} e
     * @param {boolean} separate
     */
    function launch(e, separate) {
      if (!(e.currentTarget instanceof HTMLButtonElement)) return
      if (!e.isTrusted || done || viewing || !e.currentTarget.isConnected || document.hidden || !dialog.open) return
      const approved = manual && ticket ? review(origin, ticket) : pinned && pinned.href
      if (typeof approved !== 'string' || !approved) return finish('Connection review expired. Open Remote and review the address again.')
      const gateway = new URL(approved)
      if (gateway.origin !== origin || gateway.hostname === location.hostname || gateway.protocol !== 'https:') {
        return finish('This desktop address is unavailable.')
      }
      if (separate) {
        window.open(gateway.href, '_blank', 'noopener,noreferrer')
        return finish('Desktop requested in a new tab. If the browser blocked it, review the address and try again. Close the tab and sign out of the gateway when finished.')
      }
      viewing = true
      reset('If the stream cannot open, check gateway sign-in, pairing and frame permissions. Disconnect when finished.')
      title.textContent = gateway.host
      close.textContent = 'Disconnect'
      dialog.classList.add('wide')
      const frame = document.createElement('iframe')
      frame.title = 'Moonlight Web desktop'
      frame.referrerPolicy = 'no-referrer'
      frame.sandbox.value = 'allow-scripts allow-same-origin allow-pointer-lock'
      frame.allow = "autoplay 'src'; gamepad 'src'; camera 'none'; microphone 'none'; display-capture 'none'; clipboard-read 'none'; clipboard-write 'none'; fullscreen 'none'; publickey-credentials-get 'none'; publickey-credentials-create 'none'"
      frame.src = gateway.href
      body.append(frame)
    }
    button('Connect to desktop', e => launch(e, false)).className = 'primary'
    if (manual) button('Open desktop in a new tab', e => launch(e, true))
    if (manual) button('Change address', () => {
      review('', 0)
      desktopEntry()
    })
  }
  function renameDevice() {
    const row = element('div', '', body)
    row.className = 'device-name'
    const edit = button('Rename', () => {
      if (!linked || done || !personalRemoteAvailable() || !edit.isConnected) return
      const input = field('Name on this device')
      input.maxLength = 32
      input.value = label
      row.replaceChildren(input)
      const save = button('Save', () => {
        const text = input.value.trim()
        if (done || !linked || !personalRemoteAvailable() || !input.isConnected) return
        if (text && !validName(text)) {
          status.textContent = 'Start with a letter or number. Use up to 32 characters.'
          return
        }
        try {
          const store = preferences()
          if (!store) throw Error()
          store.setItem(names + 'alias.' + key, text)
          label = deviceName(key)
          title.textContent = 'View ' + label
          status.textContent = 'Saved on this device'
          row.replaceChildren(edit)
        } catch { status.textContent = 'Could not save this name.' }
      }, row)
      button('Cancel', () => row.replaceChildren(edit), row)
      input.onkeydown = event => { if (event.key === 'Enter') save.click() }
      input.select()
    }, row)
  }
  function unavailable() {
    finish('Could not maintain a protected Bluefin Connect screen session. Check that both devices have a compatible version and media codecs.')
  }
  // A browser codec never owns a socket. The Rust channel authenticates the two
  // endpoints, validates frame direction and budget, and retires both streams.
  /** @param {EncodedVideoChunk | EncodedAudioChunk} chunk @param {number} channels */
  function packet(chunk, channels, app = false) {
    if (done) return
    if (loan && !loan.valid()) return dismiss()
    if (!Number.isSafeInteger(chunk.timestamp) || chunk.byteLength > 2097142) return unavailable()
    const frame = new Uint8Array(10 + chunk.byteLength)
    if (channels) flightAudio++
    else if (app) {
      flightPreview++
      awaitPreview()
    } else sent.push(performance.now())
    frame[0] = channels ? 3 : app ? 9 : 2
    frame[1] = channels || +(chunk.type === 'key')
    new DataView(frame.buffer).setBigInt64(2, BigInt(chunk.timestamp))
    chunk.copyTo(frame.subarray(10))
    enqueue(frame)
  }
  // Only the existing GPUI surface is eligible. Never use a display picker,
  // desktop helper, microphone, HTML player or gateway to implement this flow.
  /** @type {(() => void) | undefined} */
  let retirePreview
  /** @type {HTMLElement | undefined} */
  let previewNote
  let previewFailed = false
  let previewTimer = 0
  // A missing first picture or a stalled decoder must not hang the controls.
  // No timer is needed while showing an idle, acknowledged picture.
  function awaitPreview() {
    if (!previewTimer) previewTimer = window.setTimeout(previewUnavailable, 15000)
  }
  function previewReceived() {
    clearTimeout(previewTimer)
    previewTimer = 0
  }
  function previewUnavailable() {
    if (done || !previewNote?.isConnected) return
    previewFailed = true
    stopPreview()
    previewNote.textContent = 'Bluefin preview unavailable'
  }
  function stopPreview() {
    previewReceived()
    const retire = retirePreview
    retirePreview = undefined
    retire?.()
    // Retire unsent preview pixels on the switch to desktop. Keep control
    // messages in order and account separately for receipts already in flight.
    for (let i = queue.length - 1; i >= 0; --i) {
      const frame = queue[i]
      if (frame?.[0] !== 9) continue
      queue.splice(i, 1)
      backlog -= frame.byteLength
      flightPreview--
    }
  }
  function previewSurface() {
    const canvas = document.querySelector('body > canvas')
    if (!canApplyRemoteCommand() || !(canvas instanceof HTMLCanvasElement) ||
        typeof canvas.captureStream !== 'function' || typeof VideoEncoder === 'undefined' ||
        !processors.MediaStreamTrackProcessor || !canvas.width || !canvas.height ||
        canvas.width > 4096 || canvas.height > 4096 || canvas.width * canvas.height > 4096 * 2304) return
    return canvas
  }
  /** @param {boolean} saveData */
  function startPreview(saveData) {
    const canvas = previewSurface()
    if (!canvas) return previewUnavailable()
    try {
      // Capture changed paints. The encoder and receipt windows below
      // already bound work when the receiver cannot keep up.
      const stream = canvas.captureStream()
      retirePreview = () => stream.getTracks().forEach(t => t.stop())
      const track = stream.getVideoTracks()[0]
      if (!track) return previewUnavailable()
      awaitPreview()
      void encodeVideo(track, canvas, saveData).catch(previewUnavailable)
      // captureStream observes new paints. An idle GPUI window has parked
      // its frame loop, so request one paint after the reader is attached.
      repaint?.()
    } catch { previewUnavailable() }
  }
  /** @param {MediaStreamTrack} screen @param {HTMLCanvasElement} [surface] */
  async function encodeVideo(screen, surface, saveData = false) {
    const input = new processors.MediaStreamTrackProcessor({track:screen, maxBufferSize:1}).readable.getReader()
    let live = true, encoding = 0
    const fail = surface ? previewUnavailable : unavailable
    let width = 0, height = 0, refresh = 0
    let hardware = false, fallback = false
    function createEncoder() {
      return new VideoEncoder({
        output: chunk => {
          if (!live || done) return
          encoding--
          if (surface && (!surface.isConnected || !canApplyRemoteCommand())) return previewUnavailable()
          packet(chunk, 0, !!surface)
        },
        error: () => {
          if (!live || done) return
          // An advertised hardware encoder may be busy or disappear. Start
          // the browser's default implementation with a fresh key frame.
          if (!hardware) return fail()
          fallback = true
          hardware = false
          encoding = width = 0
          encoder = createEncoder()
        },
      })
    }
    let encoder = createEncoder()
    const release = () => {
      live = false
      videoReady()
      void input.cancel().catch(() => {})
      if (encoder.state !== 'closed') encoder.close()
    }
    if (surface) {
      const close = retirePreview
      retirePreview = () => { release(); close?.() }
    } else dispose.push(release)
    const hz = screen.getSettings().frameRate
    const framerate = hz && Number.isFinite(hz) && hz > 0 ? hz : 60
    if (!surface) captureHz = framerate
    while (live && !done) {
      // encodeQueueSize excludes frames already accepted by the native
      // codec. Bound those too. A realtime encoder may silently skip a
      // frame, so drain at the limit instead of waiting for a missing output.
      const full = surface ? flightPreview + encoding >= 3 : sent.length + encoding >= windowSize()
      if (encoding >= 2 || full || backlog > 131072 || queue.length > 3) {
        if (encoding) {
          const draining = encoder
          try { await draining.flush() } catch (error) {
            if (!live || done) return
            if (draining !== encoder) continue
            throw error
          }
          encoding = 0
        } else {
          await new Promise(resolve => { resumeVideo = () => resolve(undefined) })
        }
        continue
      }
      const {value:frame} = await input.read()
      if (!frame) return live ? fail() : undefined
      try {
        if (!live || done) return
        if (!personalRemoteAvailable() || !(frame instanceof VideoFrame)) return fail()
        if (surface && (!surface.isConnected || !canApplyRemoteCommand())) return previewUnavailable()
        const {displayWidth, displayHeight} = frame
        if (displayWidth > 4096 || displayHeight > 4096 || displayWidth * displayHeight > 4096 * 2304) return fail()
        // The preview lives in a 32rem dialog. Let WebCodecs scale it at
        // encode time, without a second canvas or a readback of GPUI pixels.
        // Desktop sharing keeps the original resolution for precise input.
        const scale = surface && saveData ? Math.min(1, 1024 / Math.max(displayWidth, displayHeight)) : 1
        const nextWidth = Math.max(1, Math.round(displayWidth * scale))
        const nextHeight = Math.max(1, Math.round(displayHeight * scale))
        if (width !== nextWidth || height !== nextHeight) {
          /** @type {VideoEncoderConfig} */
          const config = {codec:'vp8', width:nextWidth, height:nextHeight, latencyMode:'realtime',
            framerate, bitrate:Math.min(12000000, Math.max(250000, nextWidth * nextHeight * 4))}
          if (!surface && !fallback) {
            try {
              const result = await VideoEncoder.isConfigSupported({...config, hardwareAcceleration:'prefer-hardware'})
              hardware = !fallback && !!result.supported
            } catch { hardware = false }
            if (!live || done) return
            if (!personalRemoteAvailable() || (loan && !loan.valid())) return fail()
            if (hardware) config.hardwareAcceleration = 'prefer-hardware'
          }
          encoder.configure(config)
          width = nextWidth
          height = nextHeight
          refresh = 0
        }
        encoding++
        encoder.encode(frame, {keyFrame:refresh++ % 120 === 0})
      } finally { frame.close() }
    }
  }
  /** @param {MediaStreamTrack} track */
  async function encodeAudio(track) {
    const input = new processors.MediaStreamTrackProcessor({track, maxBufferSize:4}).readable.getReader()
    let channels = 0
    const encoder = new AudioEncoder({output: chunk => packet(chunk, channels), error:unavailable})
    dispose.push(() => {
      void input.cancel().catch(() => {})
      if (encoder.state !== 'closed') encoder.close()
    })
    while (!done) {
      const {value:frame} = await input.read()
      if (!frame) return unavailable()
      try {
        if (done || !personalRemoteAvailable() || !(frame instanceof AudioData) ||
            frame.sampleRate !== 48000 || ![1,2].includes(frame.numberOfChannels)) return unavailable()
        if (flightAudio + encoder.encodeQueueSize >= 10 || encoder.encodeQueueSize >= 8) continue
        if (!channels) {
          channels = frame.numberOfChannels
          encoder.configure({codec:'opus', sampleRate:48000, numberOfChannels:channels, bitrate:96000})
        }
        if (frame.numberOfChannels !== channels) return unavailable()
        encoder.encode(frame)
      } finally { frame.close() }
    }
  }
  /** @param {'video'|'audio'} kind @param {MediaStream} stream */
  function outputTrack(kind, stream) {
    const generator = new processors.MediaStreamTrackGenerator({kind})
    const writer = generator.writable.getWriter()
    stream.addTrack(generator)
    dispose.push(() => {
      void writer.abort().catch(() => {})
      generator.stop()
    })
    /** @param {VideoFrame | AudioData} frame */
    return frame => {
      if (done || !personalRemoteAvailable()) {
        frame.close()
        return unavailable()
      }
      if (++pendingWrites > 16) {
        frame.close()
        return unavailable()
      }
      // Acknowledge after the consumer takes the decoded frame. Notify
      // carries no permission and cannot reset the host input watchdog.
      void writer.write(frame).then(() => {
        if (!done) enqueue(Uint8Array.of(5, kind === 'video' ? 2 : 3))
      }).catch(unavailable).finally(() => { pendingWrites--; frame.close() })
    }
  }
  /** @type {VideoDecoder | undefined} */
  let decoder
  /** @type {AudioDecoder | undefined} */
  let audioDecoder
  let audioChannels = 0
  /** @type {VideoDecoder | undefined} */
  let previewDecoder
  /** @param {Uint8Array} frame @param {number} timestamp */
  function paintPreview(frame, timestamp) {
    if (video || !viewing || !linked || !appPreview || document.hidden) return false
    // Consume any already-in-flight frames without returning more credit.
    if (previewFailed) return true
    try {
      if (!previewDecoder) {
        if (!frame[1]) return false
        const canvas = document.createElement('canvas')
        canvas.className = 'feed'
        canvas.setAttribute('aria-label', 'Live Bluefin view')
        const ctx = canvas.getContext('2d', {alpha:false, desynchronized:true})
        if (!ctx) throw Error()
        const preview = new VideoDecoder({
          output: picture => {
            try {
              if (done || video || previewFailed || document.hidden || !personalRemoteAvailable()) return
              if (canvas.width !== picture.displayWidth || canvas.height !== picture.displayHeight) {
                canvas.width = picture.displayWidth
                canvas.height = picture.displayHeight
              }
              ctx.drawImage(picture, 0, 0)
              if (!canvas.isConnected) {
                previewReceived()
                previewNote?.before(canvas)
                if (previewNote) previewNote.textContent = 'Live Bluefin preview'
              }
              enqueue(Uint8Array.of(5, 9))
            } catch { previewUnavailable() } finally { picture.close() }
          },
          error: previewUnavailable,
        })
        retirePreview = () => {
          if (preview.state !== 'closed') preview.close()
          canvas.width = canvas.height = 0
          canvas.remove()
          previewDecoder = undefined
        }
        previewDecoder = preview
        preview.configure({codec:'vp8', optimizeForLatency:true})
      }
      if (previewDecoder.decodeQueueSize >= 4) return false
      previewDecoder.decode(new EncodedVideoChunk({type:frame[1] ? 'key' : 'delta', timestamp, data:frame.subarray(10)}))
    } catch { previewUnavailable() }
    return true
  }
  /** @param {number} flags */
  function receiveScreen(flags) {
    if (!acceptsVideo || !canViewScreen() || video || document.hidden || flags > 3) return false
    stopPreview()
    controlOffered = !!(flags & 1)
    audioOffered = !!(flags & 2)
    deadline(30000, 'Screen connection timed out.')
    reset('Waiting for the first protected frame…')
    dialog.classList.remove('app-view')
    dialog.classList.add('wide')
    function firstPicture() {
      if (done) return
      if (document.hidden || !personalRemoteAvailable() || (expires && Date.now() >= expires)) return unavailable()
      clearTimeout(timer)
      expires = 0
      picture = true
      if (sound) sound.disabled = false
      status.textContent = 'View only • Bluefin Connect'
      enableViewer()
    }
    // WebKit can decode frames without providing a writable media track.
    // Draw straight from VideoFrame and return credit only after the draw.
    const player = canGenerateTrack() ? element('video', '', body) : element('canvas', '', body)
    video = player
    player.setAttribute('aria-label', 'Shared screen')
    if (typeof player.requestFullscreen === 'function' && document.fullscreenEnabled) button('Full screen', () => player.requestFullscreen().catch(() => {}), footer)
    /** @type {VideoFrameOutputCallback} */
    let output
    if (player instanceof HTMLCanvasElement) {
      const ctx = player.getContext('2d', {alpha:false, desynchronized:true})
      if (!ctx) return false
      player.oncontextlost = unavailable
      dispose.push(() => { player.oncontextlost = null })
      output = frame => {
        try {
          if (done || document.hidden || !personalRemoteAvailable()) return unavailable()
          if (player.width !== frame.displayWidth || player.height !== frame.displayHeight) {
            player.width = frame.displayWidth
            player.height = frame.displayHeight
          }
          ctx.drawImage(frame, 0, 0)
          if (!picture) firstPicture()
          enqueue(Uint8Array.of(5, 2))
        } catch { unavailable() } finally { frame.close() }
      }
    } else {
      const stream = new MediaStream()
      player.autoplay = player.muted = player.playsInline = true
      player.disablePictureInPicture = true
      player.disableRemotePlayback = true
      player.onerror = unavailable
      output = outputTrack('video', stream)
      if (audioOffered && typeof AudioDecoder !== 'undefined') {
        const soundDecoder = new AudioDecoder({output:outputTrack('audio', stream), error:unavailable})
        dispose.push(() => { if (soundDecoder.state !== 'closed') soundDecoder.close() })
        audioDecoder = soundDecoder
        const toggle = button('Enable sound', () => {
          player.muted = !player.muted
          toggle.textContent = player.muted ? 'Enable sound' : 'Mute'
        }, footer)
        sound = toggle
        toggle.disabled = true
      }
      player.requestVideoFrameCallback(firstPicture)
      player.srcObject = stream
    }
    if (audioOffered && !audioDecoder) element('span', 'Sound unavailable', footer)
    const videoDecoder = new VideoDecoder({output, error:unavailable})
    dispose.push(() => { if (videoDecoder.state !== 'closed') videoDecoder.close() })
    decoder = videoDecoder
    decoder.configure({codec:'vp8', optimizeForLatency:true})
    return true
  }
  /** @param {Uint8Array} frame */
  function receive(frame) {
    if (!personalRemoteAvailable()) return false
    if (viewing && frame[0] === 10) {
      if (video || document.hidden || frame.length !== 2) return false
      if (frame[1] === 2) {
        if (appPreview || !acceptsVideo) return false
        appPreview = true
        const feed = element('figure', '', body)
        previewNote = element('figcaption', 'Starting Bluefin preview…', feed)
        previewNote.setAttribute('aria-live', 'polite')
        body.prepend(feed)
        awaitPreview()
        return true
      }
      if (frame[1] !== 1 || appControl) return false
      appControl = true
      for (const action of appActions) action.disabled = false
      status.textContent = 'Bluefin controls allowed'
      return true
    }
    if (viewing && (frame[0] === 7 || frame[0] === 8)) {
      const code = frame[1]
      if (video || document.hidden || frame.length !== 2 || !code || code > appButtons.length) return false
      status.textContent = (frame[0] === 7 ? 'Sent to Bluefin • ' : 'Unavailable right now • ') + appButtons[code - 1]
      return true
    }
    if (sending && frame[0] === 5) {
      if (frame[1] === 2 && sent.length) {
        const time = sent.shift()
        const now = performance.now()
        if (time !== undefined) {
          minReceipt = Math.min(minReceipt, now - time)
          // Exclude idle screens. A pause between changes is not congestion.
          if (lastReceipt && (sent.length || time < lastReceipt)) {
            const gap = now - lastReceipt
            interval = interval ? (interval * 7 + gap) / 8 : gap
          }
          lastReceipt = now
          videoReady()
        }
        return true
      }
      if (frame[1] === 9 && flightPreview > 0) {
        flightPreview--
        previewReceived()
        if (retirePreview && flightPreview) awaitPreview()
        if (retirePreview && previewNote && !appPreview) {
          appPreview = true
          previewNote.textContent = 'Bluefin preview on'
        }
        videoReady()
        return true
      }
      if (frame[1] === 3 && flightAudio > 0) { flightAudio--; return true }
      return false
    }
    if (sending) return applyInput(frame)
    if (document.hidden || frame[1] === undefined) return false
    if (frame[0] === 1) return frame.length === 2 && receiveScreen(frame[1])
    if (frame.length <= 10) return false
    const timestamp = Number(new DataView(frame.buffer, frame.byteOffset, frame.byteLength).getBigInt64(2))
    if (!Number.isSafeInteger(timestamp)) return false
    if (frame[0] === 9) return paintPreview(frame, timestamp)
    if (frame[0] === 2 && decoder && decoder.decodeQueueSize < 8) {
      decoder.decode(new EncodedVideoChunk({type:frame[1] ? 'key' : 'delta', timestamp, data:frame.subarray(10)}))
      return true
    }
    if (frame[0] === 3 && (frame[1] === 1 || frame[1] === 2) && audioOffered) {
      if (!audioDecoder) {
        if (audioChannels && audioChannels !== frame[1]) return false
        audioChannels = frame[1]
        enqueue(Uint8Array.of(5, 3))
        return true
      }
      if (audioDecoder.decodeQueueSize >= 16) return false
      if (!audioChannels) {
        audioChannels = frame[1]
        audioDecoder.configure({codec:'opus', numberOfChannels:audioChannels, sampleRate:48000})
      }
      if (frame[1] !== audioChannels) return false
      audioDecoder.decode(new EncodedAudioChunk({type:'key', timestamp, data:frame.subarray(10)}))
      return true
    }
    return false
  }
  /** @param {boolean} audio @param {boolean} control */
  async function share(audio, control) {
    if (expires && Date.now() >= expires) return finish('Screen selection expired.')
    stopPreview()
    dialog.classList.remove('app-host')
    reset('Choose a screen or window in your browser. Close this panel to cancel.')
    try {
      /** @type {DisplayMediaStreamOptions & {selfBrowserSurface: 'exclude'}} */
      const options = {
        video: {frameRate: {ideal: 120}}, audio, selfBrowserSurface: 'exclude',
      }
      const stream = await navigator.mediaDevices.getDisplayMedia(options)
      if (expires && Date.now() >= expires) finish('Screen selection expired.')
      if (done) return stream.getTracks().forEach(t => t.stop())
      capture = stream
      const screen = stream.getVideoTracks()[0]
      if (!screen || screen.readyState !== 'live') return finish('No screen selected.')
      screen.onended = () => finish('Screen sharing ended.')
      if (control) {
        if (!wholeMonitor(screen)) return finish('Control requires your entire single display. Choose a screen or share view only.')
        screen.onmute = controlEnded
        status.textContent = 'Approve control on this computer to continue. Cancel if you did not request it.'
        if (!await allowDesktop(screen) || done || !wholeMonitor(screen) || !personalRemoteAvailable()) return controlEnded()
      }
      clearTimeout(timer)
      expires = 0
      close.textContent = 'Stop sharing'
      title.textContent = 'Sharing your screen'
      status.textContent = approved ? 'Keyboard and mouse allowed • Stop sharing to revoke' : 'Sharing over Bluefin Connect. Stop here or in the browser.'
      element('p', 'The viewer can see the selected surface. Keep passwords and private notifications out of view.', body)
      if (control) element('strong', label + ' can use your keyboard and mouse across this desktop. Stop sharing to end control.', body)
      const soundTrack = audio ? stream.getAudioTracks()[0] : undefined
      for (const track of stream.getAudioTracks()) if (track !== soundTrack) track.stop()
      if (audio) element('p', soundTrack ? 'Audio is included.' : 'No audio was provided by the browser.', body)
      if ('contentHint' in screen) screen.contentHint = 'detail'
      enqueue(Uint8Array.of(1, +approved | (soundTrack ? 2 : 0)))
      if (done) return
      void encodeVideo(screen).catch(unavailable)
      if (soundTrack) void encodeAudio(soundTrack).catch(unavailable)
    } catch {
      finish('No screen shared. Check browser and system permissions before trying again.')
    }
  }
  const appButtons = ['Home', 'Movies', 'Series', 'Music', 'Play / Pause']
  /** @type {RemoteCallback} */
  function event(...args) {
    const [type, data, notify, allow] = args
    if (done) return null
    // Suspended tabs can resume before their expired timers are dispatched.
    if (expires && Date.now() >= expires) {
      finish('Screen connection timed out.')
      return null
    }
    if (type === 'poll') {
      if (!personalRemoteAvailable()) return null
      const message = queue.shift()
      if (!message) return new Uint8Array(0)
      backlog -= message.byteLength
      videoReady()
      return message
    }
    if ((type === 'applied' || type === 'declined') && sending && linked && canApplyRemoteCommand()) {
      if (!Number.isInteger(data) || data < 1 || data > appButtons.length) return null
      status.textContent = (type === 'applied' ? 'Bluefin Remote • ' : 'Unavailable right now • ') + appButtons[data - 1]
      enqueue(Uint8Array.of(type === 'applied' ? 7 : 8, data))
      return
    }
    if (type === 'ready') {
      if (viewing && document.hidden) return dismiss()
      clearTimeout(timer)
      expires = 0
      linked = true
      label = deviceName(key)
      title.textContent = (sending ? 'Share with ' : 'View ') + label
      wake = notify
      permit = allow
      acceptsVideo = data === 'preview'
      reset(viewing ? 'Choose “Allow Bluefin controls” on the other device.' : 'Choose what to allow for this connection.')
      if (viewing) {
        dialog.classList.add('app-view')
        const buttons = element('div', '', body)
        buttons.className = 'app-buttons'
        appButtons.forEach((name, i) => appActions.push(button(name, e => {
          if (!e.isTrusted || !appControl || done || !linked || video || document.hidden || !personalRemoteAvailable()) return
          status.textContent = 'Sending…'
          enqueue(Uint8Array.of(6, i + 1))
        }, buttons)))
        for (const action of appActions) action.disabled = true
        if (preferences()) renameDevice()
        if (!acceptsVideo) element('p', 'This browser supports Bluefin controls only.', body)
      }
      if (sending) {
        dialog.classList.add('app-host')
        element('p', label + ' is connected. Disconnect to withdraw access.', body)
        const controls = button('Allow Bluefin controls', e => {
          if (!e.isTrusted || done || controls.disabled || !canApplyRemoteCommand()) return
          controls.disabled = true
          controls.textContent = 'Bluefin controls on'
          enqueue(Uint8Array.of(10, 1))
          status.textContent = 'Bluefin navigation and playback controls allowed'
        })
        if (data === 'preview') {
          const quality = element('label', '', body)
          const saveData = element('input', '', quality)
          saveData.type = 'checkbox'
          quality.append(' Use less data for the preview')
          const preview = button('Show Bluefin preview', e => {
            if (!e.isTrusted || done || preview.disabled || !canApplyRemoteCommand()) return
            preview.disabled = true
            previewNote = preview
            if (!previewSurface()) return previewUnavailable()
            preview.textContent = 'Starting Bluefin preview…'
            saveData.disabled = true
            enqueue(Uint8Array.of(10, 2))
            startPreview(saveData.checked)
          })
          element('p', 'Preview shares what’s visible in Bluefin. Desktop and audio stay off.', body)
          if (hostSession?.includes(key)) {
            button('Share approved display and allow input', e => {
              if (!e.isTrusted || done || !canApplyRemoteCommand()) return
              stopPreview()
              if (!useHostedDisplay()) return finish('Display approval expired. Start hosting again.')
              dialog.classList.remove('app-host')
            })
          }
        }
        if (!acceptsVideo) {
          element('p', 'The other device supports Bluefin controls only.', body)
          return
        }
        if (!canShareScreen()) return
        element('p', 'Share the whole desktop only if you need other apps.', body)
        const audioLabel = element('label', '', body)
        const audio = element('input', '', audioLabel)
        audio.type = 'checkbox'
        audio.disabled = typeof AudioEncoder === 'undefined'
        audioLabel.append(' Include audio if available')
        const runtime = desktopRuntime()
        const control = document.createElement('input')
        control.type = 'checkbox'
        control.disabled = true
        const guide = element('details', '', body)
        element('summary', 'How to enable keyboard and mouse', guide)
        element('p', 'Use the Bluefin Rust host and browser bridge on the sharing computer. Choose one supported display and approve control locally.', guide)
        const download = document.querySelector('#desktop-file')
        if (download instanceof HTMLAnchorElement && /^\/assets\/[a-f0-9]{24}\/desktop\.bin$/.test(download.pathname) && download.origin === 'https://bluefin.mov') {
          const link = element('a', 'Download Bluefin with Remote host source', guide)
          link.href = download.href
          link.download = 'Bluefin-Desktop.zip'
        }
        if (runtime?.sendMessage) {
          // Discovery never starts the native host. Missing or outdated hosts
          // leave the ordinary video-only flow available.
          runtime.sendMessage(hostExtension, inputLabel).then(available => {
            if (available !== true || !audio.isConnected || done) return
            guide.remove()
            const row = document.createElement('label')
            control.disabled = false
            row.append(control, ' Allow keyboard and mouse')
            audioLabel.after(row)
            const warning = element('p', 'Requires one entire display. This gives the viewer control of all applications on this computer.', body)
            row.after(warning)
          }).catch(() => {})
        }
        button('Choose a screen', e => {
          if (e.isTrusted && !done && !document.hidden && personalRemoteAvailable() && audio.isConnected) {
            void share(audio.checked, !control.disabled && control.checked)
          }
        }).className = 'primary'
      }
    } else if (type === 'media' && linked) return receive(data)
    else if (type === 'denied') finish('Could not verify this device. Keep Bluefin open and unlocked with the same personal passkey on both devices.')
    // A remote hangup retires the local notice too. Otherwise the next
    // owner request would require pressing a button on the host.
    else if (type === 'ended' && sending) dismiss()
    else if (type === 'ended') finish(linked ? 'Screen connection ended.' : 'Could not reach this device. Check Bluefin Connect and try again.')
    else unavailable()
  }
  dialog.oncancel = e => { e.preventDefault(); dismiss() }
  // A non-modal receiver has no implicit cancel action. Keep Escape an
  // immediate local stop, including while the system picker is pending.
  if (mode === 'share') dialog.addEventListener('keydown', e => {
    if (e.key === 'Escape') { e.preventDefault(); dismiss() }
  })
  dialog.onclose = () => { if (dialog.isConnected) dismiss() }
  for (const type of ['keydown', 'keyup', 'keypress', 'paste', 'input', 'wheel']) {
    dialog.addEventListener(type, e => e.stopPropagation())
  }
  document.body.append(dialog)
  try { if (mode === 'share') dialog.show(); else dialog.showModal() } catch { dialog.remove(); return false }
  active = true
  for (const name of stops) window.addEventListener(name, dismiss)
  document.addEventListener('visibilitychange', visibility)
  document.addEventListener('play', playback, true)
  if (pinned) gatewayPrompt(pinned.origin)
  else if (manual) desktopEntry()
  else if (start) {
    sending = mode === 'share'
    viewing = !sending
    reset('Checking your personal passkey over Bluefin Connect…')
    title.textContent = (sending ? 'Share with ' : 'View ') + label
    close.textContent = 'Disconnect'
    element('p', sending
      ? 'Your other device is requesting this screen.'
      : 'Keep Bluefin open on the other device. The screen request will appear there automatically.', body)
    element('p', 'Bluefin Connect protects the screen and input between your devices.', body)
    deadline(120000, 'The other device did not connect in time.')
    try { cancel = start(event) } catch { unavailable() }
  }
  return true
}
