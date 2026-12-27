// Screen media stays on the browser's WebRTC path. Only SDP and keepalives
// travel over the short-lived Connect channel. No data channel or remote input.
// Keep these tuples in sync with the calls from src/settings/remote.rs.
// Only ready supplies a wake callback. The Wasm task polls for SDP.
/**
 * @typedef {['invite' | 'signal', string] | ['ready', '', () => void] | ['poll' | 'ended', '']} RemoteEvent
 * @typedef {(...event: RemoteEvent) => string | null | void} RemoteCallback
 * @typedef {(code: string, event: RemoteCallback) => () => void} RemoteStart
 * @typedef {(value: string, ticket: number) => [number, string] | string | null} GatewayReview
 */
const invitePattern = /^bfs1-[A-Za-z0-9_-]{128}$/
const stops = ['pagehide', 'bluefin-retire-media', 'bluefin-lock']
let active = false

export function remoteAvailable() {
  return window.isSecureContext && window.top === window &&
    (location.protocol === 'https:' || ['localhost', '127.0.0.1'].includes(location.hostname)) &&
    !document.documentElement.hasAttribute('data-bluefin-android') &&
    location.hostname !== 'appassets.androidplatform.net' &&
    typeof HTMLDialogElement !== 'undefined' && typeof HTMLDialogElement.prototype.showModal === 'function' && typeof RTCPeerConnection !== 'undefined'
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

const styles = [
  '#bf-remote{color-scheme:dark;width:min(32rem,92vw);padding:0;background:#0b2034;color:#f2f6ff;border:1px solid #38506a;border-radius:20px;box-shadow:0 18px 80px #0008;font:16px/1.45 system-ui;text-align:left;max-height:94dvh}',
  '#bf-remote::backdrop{background:#02111fd9}',
  '#bf-remote header,#bf-remote footer{display:flex;align-items:center;justify-content:space-between;gap:12px;padding:14px 20px;background:#112c45;flex-wrap:wrap}',
  '#bf-remote strong{font-size:18px}#bf-remote section{padding:20px;display:grid;gap:14px}',
  '#bf-remote p{margin:0;color:#c3d2e4;overflow-wrap:anywhere}',
  '#bf-remote button,#bf-remote input:not([type=checkbox]){border:1px solid #496481;border-radius:12px;padding:11px 15px;color:inherit;background:#163754;font:inherit;min-width:0}',
  '#bf-remote input:not([type=checkbox]){font:14px monospace;user-select:text;-webkit-user-select:text}',
  '#bf-remote button{font-weight:600;cursor:pointer}#bf-remote button:hover{background:#245074}',
  '#bf-remote button.primary{background:#bacdff;color:#071828;border-color:transparent}#bf-remote button.primary:hover{background:#d9e4ff}',
  '#bf-remote a{color:#bdd4ff}#bf-remote :focus-visible{outline:3px solid #7de9ec;outline-offset:2px}',
  '#bf-remote.wide[open]{display:flex;flex-direction:column;width:100vw;max-width:100vw;height:100dvh;max-height:100dvh;box-sizing:border-box;border:0;border-radius:0}',
  '#bf-remote.wide section{display:flex;flex:1;min-height:0;padding:0;background:#000}',
  '#bf-remote.wide header,#bf-remote.wide footer{padding:6px 16px;font-size:14px}',
  '#bf-remote.wide strong{min-width:0;overflow-wrap:anywhere;flex:1}',
  '#bf-remote.wide button{padding:8px 12px}',
  '@media(max-height:480px){#bf-remote.wide footer p{display:none}#bf-remote.wide footer:not(:has(button)){display:none}}',
  '#bf-remote iframe,#bf-remote video{display:block;width:100%;height:100%;border:0;object-fit:contain}',
].join('\n')

/**
 * @param {RemoteStart} start
 * @param {boolean} hosted
 * @param {GatewayReview} [review]
 * @returns {boolean}
 */
export function openRemote(start, hosted, review) {
  if (!remoteAvailable() || active || document.hidden || document.querySelector('dialog[open]')) return false
  const receiver = location.pathname === '/remote.html' || location.pathname === '/remote'
  const pinned = !receiver && hosted && gatewayUrl()
  // Only manual entry on the static site. Never read a target from a URL,
  // a message, a saved preference or the operator meta tag on this path.
  const manual = !receiver && !hosted && typeof review === 'function'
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
  let picture = false, expires = 0, pending = '', signaled = false
  /** @type {HTMLButtonElement | undefined} */
  let sound
  /** @type {(() => void) | undefined} */
  let cancel
  /** @type {(() => void) | undefined} */
  let wake
  /** @type {RTCPeerConnection | undefined} */
  let pc
  /** @type {MediaStream | undefined} */
  let capture
  /** @type {HTMLVideoElement | undefined} */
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
    timer = setTimeout(() => finish(message), ms)
  }
  /** @param {string} message */
  function finish(message) {
    if (done) return
    done = true
    if (manual) review('', 0)
    clearTimeout(timer)
    capture?.getTracks().forEach(track => track.stop())
    pc?.close()
    if (video) {
      if (video.srcObject instanceof MediaStream) video.srcObject.getTracks().forEach(track => track.stop())
      video.srcObject = null
    }
    pending = ''
    wake = undefined
    footer.replaceChildren(status)
    cancel?.()
    // Removing a gateway frame destroys its browsing context and input handlers.
    dialog.classList.remove('wide')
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
    if (document.hidden && viewing && (linked || dialog.querySelector('iframe'))) dismiss()
  }
  /** @param {Event} event */
  function playback(event) {
    if (event.target instanceof HTMLMediaElement && event.target !== video) dismiss()
  }
  function desktopEntry() {
    if (!manual) return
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
  function unavailable() {
    finish('Could not establish a direct screen connection. Use a fresh code and check that the devices can reach each other on the network.')
  }
  function updateConnection() {
    if (done || !pc) return
    if (['failed', 'disconnected', 'closed'].includes(pc.connectionState)) return unavailable()
    if (pc.connectionState !== 'connected') return
    // The transport (and even audio) can start without a usable video frame.
    // Keep the original connection deadline until the viewer has a picture.
    if (!sending && !picture) {
      status.textContent = 'Waiting for the first video frame…'
      return
    }
    if (expires && Date.now() >= expires) return finish('Screen connection timed out.')
    clearTimeout(timer)
    expires = 0
    if (sound) sound.disabled = false
    status.textContent = sending ? 'Sharing with one viewer. Stop here or in the browser.' : 'View only • Direct connection'
  }
  function createPeer() {
    const peer = new RTCPeerConnection({iceServers: []})
    pc = peer
    peer.ondatachannel = unavailable
    peer.onconnectionstatechange = updateConnection
    peer.ontrack = event => {
      if (sending || done) return
      // Ask the WebRTC implementation for its minimum viable delay on a LAN.
      // The browser can still enlarge the buffer to handle packet jitter.
      try {
        if ('jitterBufferTarget' in event.receiver) event.receiver.jitterBufferTarget = 0
      } catch { /* Older implementations choose their own delay. */ }
      const track = event.track
      if (!video) {
        reset('Connecting to screen…')
        dialog.classList.add('wide')
        const player = element('video', '', body)
        video = player
        player.autoplay = player.muted = player.playsInline = true
        player.srcObject = new MediaStream()
        player.disablePictureInPicture = true
        player.disableRemotePlayback = true
        player.setAttribute('aria-label', 'Shared screen')
        player.onerror = unavailable
        const firstFrame = () => {
          picture = true
          updateConnection()
        }
        if (typeof player.requestVideoFrameCallback === 'function') player.requestVideoFrameCallback(firstFrame)
        else player.onplaying = () => { if (player.videoWidth) firstFrame() }
        if (typeof player.requestFullscreen === 'function' && document.fullscreenEnabled) button('Full screen', () => player.requestFullscreen().catch(() => {}), footer)
      }
      const player = video
      if (!(player.srcObject instanceof MediaStream)) return unavailable()
      player.srcObject.addTrack(track)
      if (track.kind === 'video') track.onended = () => finish('Screen sharing ended.')
      else {
        const toggle = button('Enable sound', () => {
          player.muted = !player.muted
          toggle.textContent = player.muted ? 'Enable sound' : 'Mute'
        }, footer)
        sound = toggle
        toggle.disabled = !picture || peer.connectionState !== 'connected'
      }
    }
    peer.onicegatheringstatechange = publish
    return peer
  }
  function publish() {
    if (done || signaled || pc?.iceGatheringState !== 'complete' || !pc.localDescription) return
    const sdp = pc.localDescription.sdp
    if (new TextEncoder().encode(sdp).length > 16384) return unavailable()
    pending = sdp
    signaled = true
    // The Connect task can send this description without waiting for a keepalive.
    wake?.()
  }
  /** @param {string} sdp */
  async function signal(sdp) {
    // One video track and optionally one audio track, with no SCTP or renegotiation.
    const kinds = Array.from(sdp.matchAll(/^m=(\S+)/gm), m => m[1]).sort().join(',')
    if (!['video', 'audio,video'].includes(kinds) || /^(a=sendrecv|a=inactive)/m.test(sdp)) return unavailable()
    if (sending) {
      if (!pc || !signaled || /^a=sendonly/m.test(sdp)) return unavailable()
      await pc.setRemoteDescription({type:'answer', sdp})
    } else {
      if (pc || document.hidden || /^a=recvonly/m.test(sdp)) return unavailable()
      deadline(30000, 'Screen connection timed out.')
      const peer = createPeer()
      await peer.setRemoteDescription({type:'offer', sdp})
      if (done) return
      for (const t of peer.getTransceivers()) t.direction = 'recvonly'
      await peer.setLocalDescription(await peer.createAnswer())
      publish()
    }
  }
  /** @param {boolean} audio */
  async function share(audio) {
    if (Date.now() >= expires) return finish('Screen selection expired.')
    reset('Choose a screen or window in your browser. Close this panel to cancel.')
    try {
      /** @type {DisplayMediaStreamOptions & {selfBrowserSurface: 'exclude'}} */
      const options = {
        video: {frameRate: {ideal: 60, max: 60}}, audio, selfBrowserSurface: 'exclude',
      }
      const stream = await navigator.mediaDevices.getDisplayMedia(options)
      if (expires && Date.now() >= expires) finish('Screen selection expired.')
      if (done) return stream.getTracks().forEach(t => t.stop())
      capture = stream
      const screen = stream.getVideoTracks()[0]
      if (!screen || screen.readyState !== 'live') return finish('No screen selected.')
      screen.onended = () => finish('Screen sharing ended.')
      deadline(30000, 'Screen connection timed out.')
      const peer = createPeer()
      close.textContent = 'Stop sharing'
      title.textContent = 'Sharing your screen'
      status.textContent = 'Connecting to viewer…'
      element('p', 'The viewer can see the selected surface. Keep passwords and private notifications out of view.', body)
      if (audio) element('p', stream.getAudioTracks().length ? 'Audio is included.' : 'No audio was provided by the browser.', body)
      // Preserve legible text when the encoder is busy. Both hints are optional.
      if ('contentHint' in screen) screen.contentHint = 'detail'
      const { sender } = peer.addTransceiver(screen, {direction: 'sendonly', streams: [stream]})
      for (const track of stream.getAudioTracks()) {
        if (audio) peer.addTransceiver(track, {direction: 'sendonly', streams: [stream]})
        else track.stop()
      }
      if (typeof sender.getParameters === 'function' && typeof sender.setParameters === 'function') {
        const params = sender.getParameters()
        params.degradationPreference = 'maintain-resolution'
        await sender.setParameters(params).catch(() => {})
      }
      if (done) return
      await peer.setLocalDescription(await peer.createOffer())
      publish()
    } catch {
      if (pc) unavailable()
      else finish('No screen shared. Check browser and system permissions before trying again.')
    }
  }
  /** @type {RemoteCallback} */
  function event(...args) {
    const [type, data, notify] = args
    if (done) return null
    // Suspended tabs can resume before their expired timers are dispatched.
    if (expires && Date.now() >= expires) {
      finish('Screen connection timed out.')
      return null
    }
    if (type === 'poll') {
      const message = pending
      pending = ''
      return message
    }
    if (type === 'invite' && viewing) {
      reset('Enter this single-use code on your computer within two minutes. Keep this tab visible when pairing.')
      const input = field('Viewer code')
      input.readOnly = true
      input.value = data
      button('Copy code', async () => {
        try {
          await navigator.clipboard.writeText(data)
          if (!linked && !done) status.textContent = 'Copied. Waiting for your other computer…'
        } catch { input.select() }
      }).className = 'primary'
    } else if (type === 'ready') {
      if (viewing && document.hidden) return dismiss()
      linked = true
      wake = notify
      deadline(120000, 'Screen selection expired.')
      reset('Waiting for the other computer to choose a screen…')
      if (sending) {
        status.textContent = 'Only share with a viewer you trust. Never use a code from unsolicited support.'
        element('p', 'The selected screen may include private information. Only share material you have permission to transmit.', body)
        const label = element('label', '', body)
        const audio = element('input', '', label)
        audio.type = 'checkbox'
        label.append(' Include audio if available')
        button('Choose a screen', () => share(audio.checked)).className = 'primary'
      }
    } else if (type === 'signal' && linked) signal(data).catch(unavailable)
    else if (type === 'ended') finish(linked ? 'Screen connection ended.' : 'Could not pair. Check Connect and try a fresh viewer code.')
    else unavailable()
  }
  /** @param {string} code */
  function connect(code) {
    sending = !!code
    viewing = !sending
    reset('Opening a private Bluefin Connect session…')
    title.textContent = sending ? 'Share this screen' : 'View a screen'
    close.textContent = 'Disconnect'
    deadline(120000, 'Viewer code expired. Create a new one to try again.')
    try { cancel = start(code, event) } catch { unavailable() }
  }
  function senderPrompt() {
    reset('Create a viewer code on your other device. You will choose what to share after pairing.')
    const input = field('Paste viewer code')
    input.maxLength = 160
    button('Pair with viewer', () => {
      const code = input.value.trim()
      if (!invitePattern.test(code)) {
        status.textContent = 'Enter a screen code beginning with bfs1-. Game, watch and device codes cannot be used.'
        return
      }
      input.value = ''
      connect(code)
    }).className = 'primary'
    input.focus()
  }
  if (!receiver) {
    if (pinned) button('Open my computer with Moonlight', () => gatewayPrompt(pinned.origin)).className = 'primary'
    if (manual) button('Control my computer', desktopEntry)
    element('p', 'For view-only sharing, open Bluefin on both devices on the same network. The computers will exchange network addresses.', body)
    button('View a screen', () => connect('')).className = pinned ? '' : 'primary'
    if (typeof navigator.mediaDevices?.getDisplayMedia === 'function') button('Share this screen', senderPrompt)
    else element('p', 'This browser can only receive a screen.', body)
  }

  dialog.oncancel = e => { e.preventDefault(); dismiss() }
  dialog.onclose = () => { if (dialog.isConnected) dismiss() }
  for (const type of ['keydown', 'keyup', 'keypress', 'paste', 'input', 'wheel']) {
    dialog.addEventListener(type, e => e.stopPropagation())
  }
  document.body.append(dialog)
  try { dialog.showModal() } catch { dialog.remove(); return false }
  active = true
  for (const name of stops) window.addEventListener(name, dismiss)
  document.addEventListener('visibilitychange', visibility)
  document.addEventListener('play', playback, true)
  if (receiver) connect('')
  return true
}
