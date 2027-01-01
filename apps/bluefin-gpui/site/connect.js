// Browser controls for the static GPUI Connect screen. No network, logging,
// camera stream, persistence or automatic clipboard reads. Only Rust can issue,
// validate and consume an invitation. A file or paste alone grants no access.
let qrFile, shareFile, send, dialog, state, url, review, timer, sequence = 0, edit = 0, lastPeers, justLinked, linked = false
const get = id => dialog.querySelector('#pair-' + id)
const visible = (id, show) => { get(id).hidden = !show }
const text = (id, value) => { if (get(id).textContent !== value) get(id).textContent = value }
function note(message = '') { text('note', message) }
const sprite = {
  copy: '<rect x="8" y="8" width="12" height="13" rx="3"/><path d="M15 5a2 2 0 0 0-2-2H6a3 3 0 0 0-3 3v7a2 2 0 0 0 2 2"/>',
  file: '<rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="8" cy="9" r="1.5"/><path d="m4 18 5-5 3 3 4-5 5 5"/>',
  close: '<path d="m6 6 12 12M6 18 18 6"/>',
  save: '<path d="M12 3v12m-5-5 5 5 5-5M4 16v2q0 3 3 3h10q3 0 3-3v-2"/>',
  link: '<path d="m9 15 6-6M8 10l-3 3a4 4 0 0 0 6 6l3-3m2-2 3-3a4 4 0 0 0-6-6l-3 3"/>',
  share: '<path d="M8 10H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7a2 2 0 0 0-2-2h-2M12 15V3m-4 4 4-4 4 4"/>'
}
const icon = name => '<svg aria-hidden="true" viewBox="0 0 24 24">' + sprite[name] + '</svg>'
const codeField = () => get('entry')
let checking, checkTimer, pastedLocator, invitation
let inspectingLinks = false
// A copied device invitation is a private capability. Keep it out of the
// visible field and forget it as soon as the user changes the displayed code.
function clearEntry() {
  invitation = undefined
  codeField().value = ''
  get('submit').disabled = true
}
function finishCheck(message = '') {
  clearTimeout(checkTimer)
  checking = undefined
  get('refresh').disabled = false
  text('refresh','Check connection')
  text('check-result',message)
}
function checkConnection() {
  if (checking !== undefined) return
  checking = state.checks
  get('refresh').disabled = true
  text('refresh','Checking…')
  text('check-result', navigator.onLine === false ? 'Offline. Waiting for a network connection.' :
    state.pending ? 'Checking the other device…' : 'Checking the library…')
  send('refresh')
  checkTimer = setTimeout(() => finishCheck(navigator.onLine === false ?
    'Offline. Reconnect to continue.' : 'Still waiting for a reply. Bluefin will keep trying.'), 12000)
}
function groupedCode(value) {
  const n = value.length === 8 ? 4 : 3
  return value.length > n ? value.slice(0,n) + '-' + value.slice(n) : value
}
// New codes are three digits. Six-symbol codes are also accepted. Whole private links and legacy codes
// may still be pasted. Never truncate a longer credential into a short code.
function setEntry(raw, pasted = false) {
  const field = codeField()
  const trimmed = raw.trim()
  invitation = undefined
  const compact = trimmed.replace(/[\s-]/g,'')
  if (pasted && /^(?:https:\/\/bluefin\.mov\/#bluefin-connect=|bluefin:\/\/connect\/|MC1-)/i.test(trimmed)) {
    const locator = trimmed.length <= 8192 && pastedLocator?.(trimmed)
    if (locator) {
      field.value = groupedCode(locator)
      invitation = {label: field.value, value: trimmed}
    } else {
      // Let Rust identify the invitation without displaying or claiming it.
      clearEntry()
      fieldChanged()
      if (trimmed.length <= 8192) send('review', trimmed)
      else note('Choose a complete Bluefin invitation.')
      return
    }
  } else if (pasted && /^[a-z0-9]{26}$/i.test(compact)) {
    field.value = trimmed
  } else if (pasted && !/^[a-z0-9]{1,6}$|^[a-z0-9]{8}$/i.test(compact)) {
    field.value = ''
    fieldChanged()
    note('Paste a three-digit code or a complete Bluefin link.')
    return
  } else {
    field.value = groupedCode(compact.replace(/[^a-z0-9]/gi,'').toUpperCase().slice(0,pasted ? 8 : 6))
  }
  fieldChanged()
  if (invitation) note('Private invitation ready. Tap Connect if you trust the sender.')
}
function select(field) { field.focus(); field.select(); field.setSelectionRange(0, field.value.length) }
async function copy(field) {
  const version = sequence
  if (!navigator.clipboard?.writeText) select(field)
  try {
    if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(field.value)
    else if (!document.execCommand('copy')) throw new Error()
    if (version === sequence) note(field === get('link') ? 'Invitation link copied.' : 'Code copied.')
  } catch {
    if (version !== sequence) return
    if (field === get('link')) get('advanced').open = true
    select(field)
    note('Selected. Use Copy in the selection menu.')
  }
}
// Same read-only GATT service as the Apple hosts. The browser only
// discovers a public locator. The user must still compare both screens.
const service = '3f651383-d533-4de7-9fe2-8047ea85866f'
const characteristic = '7fbbbbbd-957e-4136-950c-cd3fea359972'
let nearbyDevice
async function findNearby() {
  const version = ++edit
  get('nearby').disabled = true
  let device
  try {
    device = await navigator.bluetooth.requestDevice({filters:[{services:[service]}]})
    if (version !== edit || !dialog.open || get('receive').hidden) return
    nearbyDevice = device
    note('Reading the nearby code…')
    const server = await device.gatt.connect()
    if (version !== edit) return
    const channel = await server.getPrimaryService(service)
    const field = await channel.getCharacteristic(characteristic)
    const bytes = await field.readValue()
    if (version !== edit || !dialog.open || get('receive').hidden) return
    const code = new TextDecoder().decode(bytes)
    if ((!/^[0-9]{3}$/.test(code) && ![6,8].includes(bytes.byteLength)) || !/^[0-9A-HJKMNP-TV-Z]+$/.test(code)) throw Error()
    invitation = undefined
    codeField().value = groupedCode(code)
    fieldChanged()
    note('Choose Connect to compare both screens.')
  } catch (error) {
    if (version === edit && error.name !== 'NotFoundError') {
      note('Couldn’t read the nearby code. Choose Share nearby on the other device or type its code.')
    }
  } finally {
    device?.gatt?.disconnect()
    if (nearbyDevice === device) nearbyDevice = undefined
    get('nearby').disabled = false
  }
}

// Keep ordinary QR screenshots lossless. Phone cameras commonly produce
// 12–48 MP HEIC/JPEGs. Orient and fit these locally before crossing into
// Wasm, where the same 8 MiB and 8 MP limits apply to every decoder.
async function qrBytes(file) {
  const max = 8 * 1024 * 1024
  const original = file.size <= max && ['image/png','image/jpeg'].includes(file.type)
  if (!original && !/^image\/(?:png|jpeg|heic|heif|webp)$/i.test(file.type)) throw Error()
  const source = new Image()
  const url = URL.createObjectURL(file)
  try {
    source.src = url
    try { await source.decode() } catch {
      if (original) return new Uint8Array(await file.arrayBuffer())
      throw Error()
    }
    const w = source.naturalWidth, h = source.naturalHeight
    if (!w || !h || w*h > 64*1024*1024) throw Error()
    if (original && w*h <= max && Math.max(w,h) <= 4096) {
      return new Uint8Array(await file.arrayBuffer())
    }
    const scale = Math.min(1, 2560/Math.max(w,h))
    const canvas = document.createElement('canvas')
    canvas.width = Math.max(1,Math.round(w*scale))
    canvas.height = Math.max(1,Math.round(h*scale))
    const ctx = canvas.getContext('2d',{alpha:false})
    ctx.fillStyle = 'white'
    ctx.fillRect(0,0,canvas.width,canvas.height)
    ctx.drawImage(source,0,0,canvas.width,canvas.height)
    const photo = await new Promise(resolve=>canvas.toBlob(resolve,'image/jpeg',0.95))
    canvas.width = canvas.height = 0
    if (!photo || photo.size > max) throw Error()
    return new Uint8Array(await photo.arrayBuffer())
  } finally { URL.revokeObjectURL(url) }
}

async function importFile(file) {
  const version = ++edit
  if (!file) return
  if (file.type === 'text/plain' || /[.]txt$/i.test(file.name)) {
    try {
      if (!file.size || file.size > 8192) throw Error()
      const value = (await file.text()).trim()
      if (version !== edit || !dialog.open || get('receive').hidden) return
      if (!/^https:\/\/bluefin[.]mov\/#bluefin-connect=[^\s]+$/.test(value)) throw Error()
      setEntry(value,true)
      note('Check the invitation and choose Connect if you trust the sender.')
    } catch { note('Choose a Bluefin invitation text file.') }
    return
  }
  if (!file.size || file.size > 32 * 1024 * 1024) return note('Choose an image under 32 MB.')
  note('Reading QR on this device…')
  try {
    const data = await qrBytes(file)
    if (version !== edit || !dialog.open || get('receive').hidden) return
    clearEntry()
    note()
    send('image', data)
  } catch { if (version === edit) note('Couldn’t open the image. Select a PNG or JPEG.') }
}
function fieldChanged() {
  edit++
  note()
  get('submit').disabled = !codeField().value.trim()
  requestAnimationFrame(revealField)
  if (state?.error) send('reset')
}
async function paste() {
  const version = ++edit
  try {
    const value = await navigator.clipboard.readText()
    if (!dialog.open || version !== edit) return
    if (!value || value.length > 8192) throw new Error()
    setEntry(value, true)
  } catch {
    if (version === edit) note('Touch and hold the text field and choose Paste, or use your keyboard.')
  }
}

// Safari can move and shrink the visible viewport without resizing the
// layout viewport. Keep the header in view and scroll only the form.
function fitPanel() {
  const view = window.visualViewport
  if (!dialog.open || !view) return
  document.body.style.setProperty('--pair-tile', (768 / window.devicePixelRatio) + 'px')
  dialog.style.setProperty('--pair-height', view.height + 'px')
  dialog.style.setProperty('--pair-offset', view.offsetTop + 'px')
}
function revealField() {
  const field = document.activeElement
  const body = get('body')
  if (!dialog.open || !body.contains(field) || !field.matches('input,select')) return
  const frame = body.getBoundingClientRect()
  const rect = field.getBoundingClientRect()
  const submit = get('submit')
  const bottom = field === codeField() && !submit.hidden &&
    submit.getBoundingClientRect().bottom - rect.top < frame.height - 18
    ? submit.getBoundingClientRect().bottom : rect.bottom
  if (rect.top < frame.top + 8) body.scrollTop += rect.top - frame.top - 8
  else if (bottom > frame.bottom - 8) body.scrollTop += bottom - frame.bottom + 8
}
function resizePanel() {
  fitPanel()
  requestAnimationFrame(revealField)
}
function resetPanel() {
  get('body').scrollTop = 0
}

let manageOnOpen = false
let settingsPanel
export function manageConnect() { manageOnOpen = true }

function browserLinks(count) {
  return count+(count === 1 ? ' link' : ' links')+' on this browser'
}
function rememberedBrowser() {
  const profile = globalThis.bluefinConnectStorage
  return profile?.restricted === true && !profile.temporary && !profile.passkeyProfile
}
function approvalStatus(next) {
  if (!rememberedBrowser() || !next.browserLabel || !next.devices?.some(d=>d.browserRequest)) return ''
  const peer = next.browserApproval && next.devices.find(d=>d.browserRequest === next.browserApproval)
  if (peer && !next.error) return next.busy ?
    'Waiting for approval on '+peer.label+'. Check that the browser fingerprint matches '+next.browserLabel+'. Keep both screens open.' :
    'Browser approved by '+peer.label+'. Libraries still require separate sharing. Remote and administrator access stay off.'
  return 'On your trusted computer, choose Review browser for '+next.browserLabel+'. Then request approval below. Share each library separately.'
}
function changingLinks(next) {
  return !!(next?.pending || next?.issuing || next?.busy || next?.preparing || next?.lookup || next?.received)
}
function sharingNote(next) {
  if (!next.selectedLibrary) return ''
  return next.devices?.some(d => d.access?.some(a => a.grant)) ?
    'Choose Share on the right device. Remote and computer control stay off.' :
    'Only the owner can grant friend access. A read-only link cannot be shared again.'
}

function updateNetworkPanel(next) {
  if (!settingsPanel?.isConnected || !next) return
  const list = settingsPanel.querySelector('.network-list')
  const peers = next.devices || []
  const links = settingsPanel.querySelector('.network-links')
  const linking = changingLinks(next)
  settingsPanel.querySelector('.add-device').textContent = next.issuing ? 'Return to invitation' :
    next.pending ? 'Check connection' : 'Link a device'
  links.hidden = !peers.length && !next.selectedLibrary && !next.error && !next.retrying
  links.querySelector('summary').textContent = peers.length ? browserLinks(peers.length) : 'Sharing on this browser'
  links.querySelector('p').textContent = next.error || next.message?.startsWith('Confirm request ') ? next.message : approvalStatus(next) || (next.retrying ? 'Reconnecting to your library…' :
    [next.recent ? next.recent+' contacted recently' : peers.length ? 'No recent contact' : '',
      next.reachable ? next.reachable+' reachable through other devices' : ''].filter(Boolean).join(' · '))
  links.querySelector('small').textContent = linking ?
    'Finish linking before changing access. Existing links are shown below.' : sharingNote(next)
  if (linking !== changingLinks(state) ||
      JSON.stringify([peers,next.share]) !== JSON.stringify([state?.devices,state?.share]) || !list.childNodes.length) {
    if (peers.length === 1 && !list.querySelector('article')) links.open = true
    list.replaceChildren(...peers.map(device => deviceRow(device,next.share,linking)))
    if (!peers.length) list.textContent = 'No devices linked here yet.'
  }

}

export function installConnect(action, format) {
  pastedLocator = format
  send = action
  dialog = document.createElement('dialog')
  dialog.id = 'connect-dialog'
  dialog.setAttribute('aria-labelledby', 'pair-title')
  // Constant markup only. Peer data is written via textContent or value.
  dialog.innerHTML = `
    <header><h2 id="pair-title" tabindex="-1" autofocus>Bluefin Connect</h2><button id="pair-close" aria-label="Close Connect">${icon('close')}</button></header>
    <div id="pair-body">
    <div id="pair-status">
      <p role="status" id="pair-message"></p>
      <button id="pair-inspect" aria-controls="pair-devices" aria-expanded="false" hidden></button>
      <p class="small" id="pair-network" hidden></p>
      <p class="small" id="pair-passkey" role="status" hidden></p>
      <button id="pair-find" hidden>Check for shared libraries</button>
      <button id="pair-storage" hidden>Connect settings</button>
    </div>
    <div id="pair-main">
      <p id="pair-linked-info" role="status" hidden></p>

      <div id="pair-start">
        <details id="pair-guest" hidden>
          <summary id="pair-purpose">Another person</summary>
          <div id="pair-resources">
            <strong>Share access</strong>
            <p class="small">Movie libraries · Music libraries<br>Choose one library for a read-only viewer.</p>
            <p class="small">Computers · Private files<br>Excluded from this link. Remote requires separate approval on the computer.</p>
          </div>
          <p class="small" id="pair-need-library">Open a library you can share to invite a viewer.</p>
          <div id="pair-viewer" hidden></div>
        </details>
        <h3 id="pair-personal">My device</h3>
        <p class="small" id="pair-link-only">Link devices without sharing a library, files or computer control.</p>
        <input id="pair-scope" type="hidden" value="device">
        <button id="pair-show"><span id="pair-fin"></span><span id="pair-create">Create a code</span></button>
        <details id="pair-duration"><summary>Expiration · <span id="pair-duration-label">30 minutes</span></summary>
        <label class="expiry" for="pair-expiry">Expires in
          <span class="choice"><select id="pair-expiry">
            <option value="30">30 seconds</option><option value="300">5 minutes</option>
            <option value="1800" selected>30 minutes</option><option value="3600">1 hour</option>
            <option value="86400">24 hours</option><option value="custom">Custom</option>
          </select></span>
        </label>
        <div class="edit" id="pair-custom" hidden>
          <input id="pair-length" type="number" inputmode="numeric" min="1" max="86400" step="1" value="15" aria-label="Duration">
          <span class="choice"><select aria-label="Time unit" id="pair-unit"><option value="1">Seconds</option><option value="60" selected>Minutes</option><option value="3600">Hours</option></select></span>
        </div>
        </details>
        <div class="split">or</div>
      </div>
      <div id="pair-receive">
        <h3>Join with a code</h3>
        <div class="join-label"><label for="pair-entry">Code or invitation link</label><button id="pair-paste">Paste</button></div>
        <div class="edit"><input id="pair-entry" type="text" maxlength="8192" placeholder="000" autocomplete="off" autocapitalize="characters" autocorrect="off" spellcheck="false" enterkeyhint="go"><button id="pair-submit" class="primary" disabled>Connect</button></div>
        <details id="pair-other"><summary>Scan or open an invitation</summary>
        <input id="pair-image" type="file" accept="image/png,image/jpeg,image/heic,image/heif,image/webp,text/plain,.txt" hidden>
        <button id="pair-nearby" hidden>Find a nearby Bluefin app</button>
        <input id="pair-photo" type="file" accept="image/*" capture="environment" hidden>
        <button id="pair-camera" hidden>Take a QR photo</button>
        <button id="pair-import">${icon('file')}Open QR image or invitation file</button>
        <p class="small">QR images and files are read on this device.</p></details>
      </div>
      <section id="pair-devices" aria-label="Linked devices" hidden></section>
      <div id="pair-libraries"></div>
      <div id="pair-success" hidden>
        <button id="pair-done">Done</button>
        <button id="pair-install" hidden>Install Bluefin</button>
        <button id="pair-another">Link another device</button>
      </div>
      <div id="pair-ready" hidden>
        <p id="pair-review"></p>
        <button class="primary" id="pair-accept">Connect</button>
        <button id="pair-reset">Use a different code</button>
      </div>
      <div id="pair-share" hidden>
        <div id="pair-short">
          <label for="pair-code">Connection code</label>
          <input id="pair-code" readonly spellcheck="false">
        </div>
        <button id="pair-system" class="primary" hidden>${icon('share')}Share link</button>
        <p id="pair-time"></p>
        <p id="pair-manual-note" class="small">Using the code? Compare both screens before approving.</p>
        <details id="pair-advanced"><summary>QR code and other options</summary>
          <div class="tools">
            <button id="pair-copy">${icon('link')}Copy private link</button>
            <button id="pair-copy-code">${icon('copy')}Copy code</button>
            <button id="pair-send-code" hidden>${icon('share')}Share code</button>
          </div>
          <p class="small" id="pair-scan">Scan with the other device.</p>
          <img id="pair-qr" alt="Private, single-use Bluefin invitation" draggable="true">
          <div class="tools">
            <a id="pair-save" download="bluefin-connect.png">${icon('save')}Save QR</a>
            <button id="pair-send-qr" hidden>Share QR</button>
          </div>
          <a id="pair-save-link" download="bluefin-invitation.txt">Save invitation file</a>
          <label for="pair-link">Private invitation link</label><input readonly id="pair-link" spellcheck="false">
        <div id="pair-long-wrap">
          <label for="pair-long">Legacy private code</label>
          <input readonly id="pair-long" spellcheck="false">
          <button id="pair-long-copy">Copy private code</button>
          <p class="small">Paste it in Bluefin on your other device. Pairing resumes automatically when both devices are reachable.</p>
        </div>
        </details>
      </div>
      <p id="pair-progress" role="status"></p>
      <button id="pair-cancel" hidden>Cancel lookup</button>
      <button id="pair-stop" hidden>Revoke invitation</button>
      <button id="pair-clear" hidden>Clear expired request</button>
      <button id="pair-refresh" hidden>Check connection</button>
      <p id="pair-check-result" role="status"></p>

      <div id="pair-policy" hidden>
        <h3>Library sharing</h3>
        <p class="small" id="pair-audience"></p>
        <details><summary>How sharing works</summary>
          <p>Choose a library to invite one viewer. A device-only code shares no library.</p>
          <p>Friends can invite read-only viewers to the same library. Those viewers can play compatible files directly. They cannot invite others or use requests, server conversion or storage.</p>
        </details>
      </div>
      <details id="pair-recovery" hidden>
        <summary>Profile recovery</summary>
        <p class="small">Save settings, progress and linked device identity. Keep the latest file private. Use it with the original passkey after losing this profile. To add another device, send an invitation instead.</p>
        <p class="small">If you lose every copy of your original passkey, you may permanently lose access to this browser profile. The backup alone can’t unlock it.</p>
        <button id="pair-backup">Save encrypted backup</button>
        <button id="pair-persist" hidden>Protect against automatic cleanup</button>
        <p id="pair-backup-note" role="status" class="small"></p>
      </details>
    </div>
    <div id="pair-match" hidden>
      <p>Check that these characters match on both devices before you approve.</p>
      <strong id="pair-digits"></strong>
      <button id="pair-yes" class="primary">They match · Connect</button>
      <button id="pair-no">Decline</button>
    </div>
    <p role="status" id="pair-note"></p>
    </div>`
  document.body.append(dialog)
  dialog.addEventListener('focusin', () => requestAnimationFrame(revealField))
  get('advanced').addEventListener('toggle', event => {
    if (!event.target.open) return
    const body = get('body')
    const summary = event.target.querySelector('summary')
    body.scrollTop += summary.getBoundingClientRect().top - body.getBoundingClientRect().top
  })
  get('fin').append(document.querySelector('#arrival .fin').cloneNode(true))
  const on = (id, fn) => { get(id).onclick = fn }
  on('close', () => { finishReview(false); send('close') })
  dialog.oncancel = event => { event.preventDefault(); review ? finishReview(false) : send('close') }
  on('done', () => send('close'))
  on('inspect', () => {
    if (!state?.issuing || !get('link').value) return
    inspectingLinks = !inspectingLinks
    renderConnect(state)
    resetPanel()
  })
  on('another', () => {
    linked = false
    visible('success',false)
    visible('linked-info',false)
    visible('start',true)
    visible('receive',true)
    text('message','')
    resetPanel()
    const share = get('viewer').querySelector('button.primary')
    ;(share || get('show')).focus({preventScroll:true})
  })
  on('storage', () => send('storage'))
  dialog.addEventListener('bluefin-connect-panel', event => {
    settingsPanel = event.detail
    settingsPanel.querySelector('.add-device').onclick = () => {
      manageOnOpen = false
      settingsPanel.closest('dialog').close()
      if (!get('success').hidden) get('another').click()
      else get('show').focus()
    }
    settingsPanel.closest('dialog').addEventListener('close',() => {
      settingsPanel = undefined
      if (manageOnOpen && dialog.open) send('close')
      manageOnOpen = false
    },{once:true})
    updateNetworkPanel(state)
  })
  get('find').onclick = () => {
    send('findLibrary')
    text('find','Checking for shared libraries…')
    get('find').disabled = true
    setTimeout(() => { text('find','Check for shared libraries'); get('find').disabled = false }, 3000)
  }
  get('expiry').onchange = () => {
    visible('custom',get('expiry').value === 'custom')
    text('duration-label', get('expiry').selectedOptions[0].textContent)
    note()
  }
  // Ask for eviction protection only when the user chooses to link.
  const retain = () => {
    if (globalThis.bluefinConnectStorage?.temporary) return
    try { navigator.storage?.persist?.().catch(() => {}) } catch {}
  }
  on('show', () => {
    retain()
    note()
    const seconds = get('expiry').value === 'custom'
      ? get('length').valueAsNumber * Number(get('unit').value)
      : Number(get('expiry').value)
    if (state?.viewer) {
      if (receiveOnly() || !get('guest').open) return
      const picker = get('folder')
      if (!picker || picker.selectedIndex < 1 || !state.viewer.folders.length) return
      if (!Number.isInteger(seconds) || seconds < 30 || seconds > 86400) return note('Choose 30 seconds to 24 hours.')
      send('showViewer', JSON.stringify([state.viewer.id, picker.selectedIndex - 1, seconds]))
    } else send('show', seconds)
  })
  get('guest').ontoggle = () => {
    if (!get('guest').open && state?.viewer && !changingLinks(state)) send('viewer', null)
  }
  on('install', () => window.dispatchEvent(new Event('bluefin-install')))
  on('stop', () => { finishReview(false); send('stop') })
  on('clear', () => {
    finishCheck()
    clearEntry()
    note()
    send('clear')
  })
  on('refresh', checkConnection)
  // A focus change on pointer-down can move the form as Safari dismisses
  // its keyboard. Keep the field in place until the click has been handled.
  for (const id of ['submit','paste']) get(id).addEventListener('pointerdown', event => {
    if (document.activeElement === codeField()) event.preventDefault()
  })
  function submit() {
    const label = codeField().value.trim()
    if (!label || get('receive').hidden || get('submit').disabled) return
    const value = invitation?.label === label ? invitation.value : label
    get('submit').disabled = true
    retain()
    note('Checking the invitation…')
    send('claim', value)
    codeField().blur()
  }
  on('submit', submit)
  // Don't wait for a synthetic click after WebKit has dismissed the
  // keyboard and moved the button. A scroll or a multi-touch never submits.
  const button = get('submit')
  let start
  button.addEventListener('touchstart', event => {
    start = event.touches.length === 1 ? event.touches[0] : undefined
  }, {passive:true})
  button.addEventListener('touchcancel', () => { start = undefined })
  button.addEventListener('touchend', event => {
    const first = start, last = event.changedTouches[0]
    start = undefined
    if (!first || !last || event.touches.length || first.identifier !== last.identifier ||
        Math.hypot(first.clientX-last.clientX, first.clientY-last.clientY) > 10) return
    event.preventDefault()
    submit()
  }, {passive:false})
  on('accept', () => {
    if (get('ready').hidden || get('accept').hidden) return
    retain()
    send(state.received === 'account' ? 'acceptAccount' : 'claim')
  })
  on('cancel', () => { finishReview(false); send('cancelLookup') })
  on('reset', () => { clearEntry(); note(); send('reset') })
  on('copy-code', () => copy(get('code')))
  on('long-copy', () => copy(get('long')))
  on('copy', () => {
    if (!expires || Date.now() >= expires) return
    if (!navigator.clipboard?.writeText) get('advanced').open = true
    copy(get('link'))
  })
  on('paste', paste)
  visible('nearby', typeof navigator.bluetooth?.requestDevice === 'function')
  on('nearby', findNearby)
  visible('camera', 'capture' in get('photo') && navigator.maxTouchPoints > 0)
  on('camera', () => { get('photo').value = ''; get('photo').click() })
  get('photo').onchange = () => importFile(get('photo').files[0])
  on('import', () => { get('image').value = ''; get('image').click() })
  get('image').onchange = () => importFile(get('image').files[0])
  for (const id of ['code','link','long']) on(id, () => select(get(id)))
  codeField().onbeforeinput = event => {
    if (event.inputType === 'insertText' && !event.isComposing && event.data?.length === 1) {
      const field = codeField()
      const rest = field.value.slice(0,field.selectionStart) + field.value.slice(field.selectionEnd)
      if (!/^[a-z0-9]$/i.test(event.data) || rest.replace('-','').length >= 6) event.preventDefault()
    }
  }
  // Android keyboards can finish a composition without a final input event.
  // Invalidate the old private payload as soon as the visible text changes.
  const entryChanged = event => {
    const field = codeField()
    if (event.isComposing) {
      invitation = undefined
      edit++
      return
    }
    const at = field.selectionStart
    const before = field.value.slice(0,at).replace(/[^a-z0-9]/gi,'').length
    const whole = event.data?.length > 1 || event.inputType === 'insertFromPaste' ||
      event.inputType === 'insertReplacementText'
    setEntry(field.value,whole)
    if (!whole) {
      const pos = before + (before > 3 ? 1 : 0)
      field.setSelectionRange(pos,pos)
    }
  }
  codeField().oninput = entryChanged
  codeField().addEventListener('compositionend', event => {
    if (dialog.open && !get('receive').hidden && !review) entryChanged(event)
  })
  dialog.addEventListener('keydown', event => {
    event.stopPropagation()
    if (event.key !== 'Enter' || event.isComposing || event.repeat || review) return
    if (event.target === codeField() || event.target === dialog || event.target === get('title')) {
      event.preventDefault()
      // Only a focused action can accept an invitation or issue a new one.
      if (codeField().value.trim() && !get('receive').hidden) get('submit').click()
    }
  })
  dialog.addEventListener('paste', event => {
    event.stopPropagation()
    if (get('receive').hidden || review) return
    const file = event.clipboardData?.files[0]
    if (file) {event.preventDefault(); importFile(file)}
    else {
      const value = event.clipboardData?.getData('text/plain')?.trim()
      if (!value || value.length > 8192) return
      event.preventDefault()
      setEntry(value,true)
    }
  })
  dialog.ondragover = event => event.preventDefault()
  dialog.ondrop = event => {
    event.preventDefault()
    if (!get('receive').hidden && !review) importFile(event.dataTransfer.files[0])
  }
  on('yes', () => finishReview(true))
  on('no', () => finishReview(false))
  visible('persist',typeof navigator.storage?.persist === 'function')
  on('persist',async () => {
    const granted = await navigator.storage.persist().catch(() => false)
    text('backup-note',granted ? 'Protected against automatic cleanup. Clearing site data still removes this profile.' :
      'The browser didn’t grant persistent storage. Keep your encrypted backup up to date.')
  })
  on('backup', async () => {
    get('backup').disabled = true
    text('backup-note','Verify with your original passkey to save this backup.')
    const generation = sequence
    try {
      const blob = await globalThis.bluefinSaveProfile()
      if (!dialog.open || generation !== sequence) return
      const anchor = document.createElement('a')
      anchor.href = URL.createObjectURL(blob)
      anchor.download = 'Bluefin-' + new Date().toISOString().slice(0,10) + '.bf'
      anchor.click()
      setTimeout(() => URL.revokeObjectURL(anchor.href), 60000)
      text('backup-note','Keep this .bf profile private. It contains links and settings. Back up media separately.')
    } catch {
      text('backup-note','Couldn’t save a backup. Verify with the original passkey, finish any connection changes and check browser storage.')
    } finally { get('backup').disabled = false }
  })
  for (const action of ['system','send-qr','send-code']) on(action, async () => {
    try {
      const url = get('link').value
      if (!url || get('share').hidden || !state?.issuing || Date.now() >= expires) return
      if (action === 'system' && typeof navigator.share !== 'function') {
        get('copy').click()
        return
      }
      const payload = action === 'send-qr' ? {files:[qrFile]} : action === 'send-code' ?
        {text:get('code').value} : {url}
      await navigator.share({title:'Bluefin Connect', ...payload})
    } catch (e) {
      if (e.name !== 'AbortError' && state?.issuing) {
        get('advanced').open = true
        note('Sharing is unavailable. Choose Copy private link.')
      }
    }
  })
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) finishReview(false)
  })
  window.addEventListener('pagehide', closeConnect)
  window.addEventListener('bluefin-lock', closeConnect)
}

let expires = 0
export function showInvitation(locator, link, side, pixels, deadline, manual) {
  const version = ++sequence
  get('code').value = groupedCode(locator)
  get('code').toggleAttribute('data-numeric', /^[0-9]{3}$/.test(locator))
  get('link').value = link
  expires = deadline
  get('system').innerHTML = typeof navigator.share === 'function' ?
    icon('share')+'Share link' : icon('copy')+'Copy link'
  visible('system',true)
  visible('copy-code', !!locator)
  visible('send-code', !!locator && typeof navigator.share === 'function')
  visible('send-qr',false)
  if (shareFile) URL.revokeObjectURL(shareFile)
  shareFile = URL.createObjectURL(new Blob([link], {type:'text/plain'}))
  get('save-link').href = shareFile
  get('long').value = manual
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = side
  const ctx = canvas.getContext('2d')
  const rgba = ctx.createImageData(side,side)
  for (let i=0,j=0;i<pixels.length;i+=3,j+=4) {
    rgba.data[j]=pixels[i]; rgba.data[j+1]=pixels[i+1]; rgba.data[j+2]=pixels[i+2]; rgba.data[j+3]=255
  }
  ctx.putImageData(rgba,0,0)
  canvas.toBlob(blob => {
    if (version !== sequence) return
    if (!blob) {note('Couldn’t create the image. Use the code or link.');return}
    url = URL.createObjectURL(blob)
    get('qr').src = get('save').href = url
    if (navigator.share && navigator.canShare) {
      qrFile = new File([blob],'bluefin-connect.png',{type:'image/png'})
      visible('send-qr',navigator.canShare({files:[qrFile]}))
    }
  },'image/png')
  function countdown() {
    const seconds = Math.ceil((deadline-Date.now())/1000)
    if (seconds <= 0) { clearInvitation(); send('refresh'); return }
    const time = seconds < 60 ? seconds+' sec' : seconds > 3600 ?
      Math.floor(seconds/3600)+' hr '+Math.floor(seconds%3600/60)+' min' : Math.ceil(seconds/60)+' min'
    text('time','One use · '+time+' left · Share privately')
  }
  timer = setInterval(countdown,1000)
  countdown()
  resetPanel()
}

export function clearInvitation() {
  if (!dialog) return
  expires = 0
  inspectingLinks = false
  visible('inspect',false)
  sequence++
  clearInterval(timer)
  if (url) URL.revokeObjectURL(url)
  if (shareFile) URL.revokeObjectURL(shareFile)
  get('save-link').removeAttribute('href')
  shareFile = qrFile = url = null
  get('qr').removeAttribute('src')
  get('save').removeAttribute('href')
  for (const id of ['link','code','long']) get(id).value = ''
  get('advanced').open = false
  visible('share', false)
  if (review?.issuer) finishReview(false)
  note()
}

function finishReview(approved) {
  if (!review) return
  const current = review
  review = undefined
  clearTimeout(current.timer)
  text('digits','')
  visible('match',false)
  visible('main',true)
  visible('status',true)
  const accepted = approved && dialog.open && !document.hidden && Date.now() < current.until &&
    (!current.issuer || (current.sequence === sequence && Date.now() < expires))
  current.resolve(accepted)
  note(accepted ? 'Match confirmed here. Keep both screens open until the link is saved.' : 'Request declined.')
}

export function confirmMatch(digits,issuer) {
  if (review || !dialog.open || document.hidden ||
      (issuer && (!get('code').value || Date.now() >= expires))) return Promise.resolve(false)
  return new Promise(resolve => {
    review = {resolve,issuer,sequence,until:Date.now()+21000,timer:setTimeout(()=>finishReview(false),21000)}
    visible('main',false)
    visible('status',false)
    visible('match',true)
    note()
    text('digits',digits)
    get('no').focus({preventScroll:true})
    resetPanel()
  })
}

export function closeConnect() {
  manageOnOpen = false
  settingsPanel?.closest('dialog')?.close()
  nearbyDevice?.gatt?.disconnect()
  if (!dialog) return
  edit++
  finishCheck()
  finishReview(false)
  clearInvitation()
  window.visualViewport?.removeEventListener('resize', resizePanel)
  window.visualViewport?.removeEventListener('scroll', fitPanel)
  document.body.style.removeProperty('--pair-tile')
  dialog.close()
  clearEntry()
  get('image').value = get('photo').value = ''
  get('libraries').replaceChildren()
  get('devices').replaceChildren()
  text('message','')
  text('review','')
  get('recovery').open = false
  text('backup-note','')
  shareDraft = undefined
  state = lastPeers = justLinked = undefined
  linked = false
}

// No endpoint IDs, credentials or share codes are included in this view.
function receiveOnly() {
  const profile = globalThis.bluefinConnectStorage
  return profile?.restricted || profile?.temporary
}

function element(tag, value) {
  const node = document.createElement(tag)
  node.textContent = value
  return node
}

// Connect and its settings sheet can both show the same review. Peer activity
// redraws both lists. Only keep choices for this exact menu, never a new one.
let shareDraft
function deviceRow(device, share, statusOnly = false) {
  const row = document.createElement('article')
  row.className = 'peer'
  const actions = document.createElement('div')
  const button = (title, click) => {
    const b = element('button', title)
    b.onclick = click
    if (/^(Remove|Confirm withdrawal|Confirm removal)/.test(title)) b.className = 'danger'
    return b
  }
  const change = (kind, title) => {
    const info = kind === 'forget'
      ? 'Remove this link and withdraw libraries shared through it? Separately authorized accounts stay signed in.'
      : 'Withdraw access for this device and its read-only viewers? The device will stay linked.'
    const cancel = button('Cancel', () => { reset(); actions.firstChild.focus() })
    actions.replaceChildren(element('p', info), cancel, button(title, () => send(kind, device.label)))
    cancel.focus({preventScroll:true})
  }
  const reset = () => {
    actions.replaceChildren()
    if (rememberedBrowser() && device.browserRequest) {
      const request = button('Request browser approval', () => {
        if (request.disabled || !request.isConnected || !dialog.open || document.hidden ||
            !rememberedBrowser() || changingLinks(state) ||
            !state?.devices?.some(d=>d.browserRequest === device.browserRequest)) return
        request.disabled = true
        send('joinBrowser',device.browserRequest)
      })
      actions.append(request)
    }
    for (const access of device.access || []) {
      if (access.grant && receiveOnly()) continue
      if (!access.grant && device.access.length === 1 && device.canStop) continue
      if (access.grant) {
        if (share?.key !== access.key) {
          const choose = button('Share ' + access.label, () => send('choose', access.key))
          choose.className = 'primary'
          actions.append(choose)
          continue
        }
        const cancel = button('Cancel', () => send('cancelShare'))
        if (share.loading || share.error) {
          const status = element('p',share.error || 'Checking which libraries you can share…')
          status.setAttribute('role','status')
          actions.append(status,cancel)
          if (share.error) actions.append(button('Try again', () => send('choose', access.key)))
          return
        }
        const select = (title, options) => {
          const label = element('label',title)
          const field = document.createElement('select')
          field.setAttribute('aria-label',title)
          for (const [value,name] of options) field.add(new Option(name,value))
          label.append(field)
          actions.append(label)
          return field
        }
        const folders = share.folders.map((name,i) => [String(i),name])
        if (folders.length > 1) folders.unshift(['','Choose a library'])
        const folder = select('Library',folders)
        const mode = select('Access',share.allowFriend ?
          [['friend','Friend'],['read','Read only']] : [['read','Read only']])
        const info = element('p','')
        const draft = shareDraft ??= {
          folder: folder.value, mode: mode.value, submitted: false, controls: new Map()
        }
        const current = () => draft === shareDraft && confirm.isConnected &&
          !draft.submitted && !receiveOnly() && !changingLinks(state)
        const sync = () => {
          for (const [button,render] of draft.controls) {
            if (button.isConnected) render()
            else draft.controls.delete(button)
          }
        }
        const confirm = button('Confirm sharing', () => {
          if (!current() || confirm.disabled || !draft.folder ||
              folder.value !== draft.folder || mode.value !== draft.mode) return
          draft.submitted = true
          sync()
          send('grant', JSON.stringify([access.key, Number(draft.folder), draft.mode === 'friend', share.id]))
        })
        confirm.className = 'primary'
        const explain = () => {
          folder.value = draft.folder
          mode.value = draft.mode
          confirm.disabled = draft.submitted || !folder.value
          folder.disabled = mode.disabled = draft.submitted
          info.textContent = mode.value === 'friend' ?
            'Browse, stream with server conversion and invite read-only viewers. Requests and private storage depend on server settings. The library owner can see requests. No Remote or machine access.' :
            'Browse and play compatible files directly. No requests, server conversion, storage, further sharing or Remote.'
        }
        folder.onchange = mode.onchange = () => {
          if (!current()) return
          draft.folder = folder.value
          draft.mode = mode.value
          sync()
        }
        sync()
        draft.controls.set(confirm,explain)
        explain()
        actions.append(info, cancel, confirm)
        return
      }
      actions.append(button('Stop sharing ' + access.label, () => {
        const cancel = button('Cancel', () => { reset(); actions.firstChild.focus() })
        actions.replaceChildren(element('p','Withdraw access to ' + access.label + ' for this device and its read-only viewers?'),
          cancel, button('Confirm withdrawal', () => send('access', access.key)))
        cancel.focus({preventScroll:true})
      }))
    }
    if (device.canStop) actions.append(button('Stop sharing', () => change('unshare','Confirm withdrawal')))
    actions.append(button('Remove device', () => change('forget','Confirm removal')))
  }
  row.append(element('strong', device.label))
  row.append(element('p', 'You share · ' + (device.outgoing.join(', ') || 'No libraries')))
  row.append(element('p', 'Shared with you · ' + (device.incoming.join(', ') || 'No libraries')))
  if (device.files || device.groups) row.append(element('p', 'File shares · ' + device.files + '   Groups · ' + device.groups))
  if (statusOnly) return row
  reset()
  row.append(actions)
  return row
}

export function updateConnect(raw) {
  renderConnect(JSON.parse(raw))
}

// Only indices and display labels cross this picker. The Rust owner keeps
// the original route, account generation, collection IDs and authorization.
function renderViewer(next) {
  const box = get('viewer')
  const routes = receiveOnly() ? [] : next.shareable || []
  const choice = next.viewer
  const create = get('show')
  create.disabled = !!choice
  visible('guest', !receiveOnly())
  get('guest').open = routes.length > 0
  visible('need-library', !routes.length)
  visible('personal', !choice)
  visible('link-only', !choice)
  create.classList.toggle('device-only', !!routes.length && !choice)
  text('create', choice ? 'Create library link' : routes.length ? 'Link device only' : 'Create a code')
  box.replaceChildren()
  box.hidden = !routes.length
  if (box.hidden) return
  if (!choice) {
    for (const index of routes) {
      const btn = element('button', routes.length === 1 ? 'Share library' : 'Share from ' + next.libraries[index])
      btn.className = 'primary'
      btn.onclick = () => {
        send('viewer', index)
        note()
      }
      box.append(btn)
    }
    return
  }
  const cancel = element('button','Cancel')
  cancel.onclick = () => send('viewer', null)
  if (choice.loading || choice.error) {
    const status = element('p',choice.error || 'Finding libraries…')
    status.setAttribute('role','status')
    box.append(status,cancel)
    return
  }
  const picker = document.createElement('select')
  picker.id = 'pair-folder'
  picker.add(new Option('Choose a library',''))
  choice.folders.forEach((name,index) => picker.add(new Option(name,String(index))))
  // A single authorized collection needs no extra picker interaction.
  // Never guess among multiple libraries or grant a friend role here.
  if (choice.folders.length === 1) picker.selectedIndex = 1
  create.disabled = picker.selectedIndex < 1
  picker.onchange = () => { create.disabled = picker.selectedIndex < 1 }
  const label = element('label',next.libraries[choice.library] || 'Library')
  label.htmlFor = picker.id
  box.append(label,picker,element('p','One person can watch or listen after host approval. No Remote, storage, requests, server conversion or resharing.'),cancel)
}

function renderConnect(next) {
  const opening = !dialog.open
  if (opening || !next.share || JSON.stringify(next.share) !== JSON.stringify(state?.share)) {
    shareDraft = undefined
  }
  const view = s => JSON.stringify([s?.viewer,s?.shareable,s?.libraries])
  if (opening || view(next) !== view(state)) renderViewer(next)
  const hasQR = !!get('link').value && next.issuing
  // Checking saved links must not cancel an invitation or expose its private
  // contents alongside the device list. The host keeps listening in both views.
  const inspectable = hasQR && !!next.devices?.length
  if (!inspectable) inspectingLinks = false
  visible('inspect',inspectable)
  get('inspect').setAttribute('aria-expanded', String(inspectingLinks))
  text('inspect', inspectingLinks ? 'Show invitation' : 'View linked devices (' + (next.devices?.length || 0) + ')')
  const pending = next.pending || next.issuing
  const busy = next.lookup || next.busy || next.preparing
  const idle = !busy && !pending
  if (lastPeers !== undefined && next.peers > lastPeers && (state?.pending || state?.issuing || state?.busy)) {
    linked = true
    const added = (next.devices || []).filter(d => !state.devices?.some(old => old.label === d.label))
    justLinked = added.length === 1 && state.devices?.length === lastPeers ? added[0].label : undefined
    clearEntry()
    note()
  }
  if (!next.peers || next.received) linked = false
  if (next.error || pending && !hasQR) note()
  const success = linked && idle && !next.received && !next.error
  if (pending || next.received) clearEntry()
  lastPeers = next.peers
  // Preserve a user's scroll position during status and countdown updates.
  const changedStep = (success && get('success').hidden) ||
    (hasQR && !inspectingLinks && get('share').hidden) || (idle && next.received && get('ready').hidden) ||
    (idle && !next.received && !success && get('start').hidden) ||
    ((next.error || next.message?.startsWith('Confirm request ')) && next.message !== state?.message)
  const selected = next.selectedLibrary
  const missing = next.peers && !next.libraries?.length
  const latest = linked ? next.devices?.find(d => d.label === justLinked) : undefined
  const relevant = latest ? [latest] : next.devices
  const canShare = !receiveOnly() && relevant?.some(d => d.access?.some(a => a.grant))
  const incoming = relevant?.some(d => d.incoming?.length)
  const instructions = latest?.outgoing.some(s => s.endsWith('approved)')) ?
    'Library access approved. The recipient can open their library in Connect.' :
    latest?.outgoing.length ? 'See sharing status below. Keep both screens open until approval finishes.' :
    missing ? incoming ? 'Waiting for library approval. Keep Bluefin open on both screens.' :
    'Waiting for library access. If you received a library link, the host can approve it now.' :
    canShare ? 'Device linked. Choose Share below, then confirm the library and access level.' :
    'Review your library access below.'
  text('linked-info', instructions)
  visible('linked-info',success)
  text('done',canShare && !latest?.outgoing.length && !incoming ? 'Finish without sharing' : 'Done')
  visible('policy',idle && !receiveOnly() && !next.received && !!selected)
  text('audience',sharingNote(next))
  visible('network',idle && !next.received && !!next.peers && !success)
  const route = next.libraryPath === 'peer' ? 'Library connected through a linked device' :
    next.libraryPath === 'library' ? 'Library connected' : ''
  text('network',browserLinks(next.peers)+(missing && !route && !success ? ' · '+instructions : ''))
  const recovery = ({finding:'Looking for your library with this passkey…',saved:'Library saved with your passkey.',
    unsaved:'This library is available here. Passkey recovery is unavailable.',unreachable:'No library found with this passkey yet. Linked devices will keep checking.'})[next.passkey]
  const temporary = globalThis.bluefinConnectStorage?.temporary
  const restricted = globalThis.bluefinConnectStorage?.restricted
  visible('passkey',(restricted || temporary || !!recovery) && !pending && !next.received)
  text('passkey',restricted ? (approvalStatus(next) || 'Link a trusted computer to request browser approval. Share each library separately.') +
    ' Anyone using this browser profile can reopen approved libraries.' : temporary ? 'For this tab only. Locking or reloading clears these links. Ask the owner to share a library separately.' : recovery || '')
  visible('storage',idle && !next.received)
  visible('find',!restricted && !temporary && idle && !next.received && (missing || next.passkey === 'unreachable'))
  visible('success',success)
  visible('install',success && document.documentElement.hasAttribute('data-installable'))
  visible('start', idle && !next.received && !success)
  visible('recovery',idle && !next.received && typeof globalThis.bluefinSaveProfile === 'function')
  visible('devices', inspectingLinks || (idle && !next.received && !!next.devices?.length))
  if (changingLinks(state) !== changingLinks(next) ||
      JSON.stringify([state?.devices,state?.share]) !== JSON.stringify([next.devices,next.share])) {
    const title = document.createElement('h3')
    title.textContent = 'Linked devices'
    const devices = latest ? [latest, ...next.devices.filter(d => d !== latest)] : next.devices || []
    const rows = devices.map(device => deviceRow(device,next.share,changingLinks(next)))
    if (latest) rows[0].querySelector('strong').append(' · Just linked')
    get('devices').replaceChildren(title,...rows)
    if (next.share && !next.share.loading && state?.share?.loading) {
      const field = get('devices').querySelector('select')
      if (field && !settingsPanel?.isConnected) field.focus()
    }
  }
  visible('receive', idle && !next.received && !success)
  get('submit').disabled = !codeField().value.trim()
  visible('ready', idle && next.received)
  if (next.received) {
    note()
    const account = next.received === 'account'
    const device = next.received === 'device'
    visible('accept',account || device)
    text('accept',account ? 'Enroll this browser' : 'Link device')
    text('review',account ? 'Library account invitation. Enroll only if you trust the sender.' :
      device ? 'Link only to a device you trust. This does not share your libraries or desktop.' :
      'This account invitation requires a saved passkey profile. Ask for a device link instead.')
  }
  visible('share',hasQR && !inspectingLinks)
  const numeric = !!get('code').value && !next.inactive
  visible('short',numeric)
  visible('manual-note',numeric)
  visible('copy-code',numeric)
  visible('send-code',typeof navigator.share === 'function' && !!get('code').value && !next.inactive)
  visible('stop',!inspectingLinks && (hasQR || next.preparing))
  visible('cancel',next.lookup)
  visible('clear',next.expired || next.canCancel || next.resolving)
  get('clear').disabled = !!busy
  text('clear',next.expired ? 'Clear expired request' : next.resolving ? 'Cancel saved code' : 'Cancel request')
  const canCheck = (next.retrying || next.pending || (next.issuing && !hasQR)) && !next.expired && !busy
  visible('refresh',canCheck)
  if (!canCheck) finishCheck()
  else if (checking !== undefined && (next.checks !== checking || next.error)) {
    finishCheck(next.error ? next.message : next.resolving ? 'No reply yet. Check the code or use a fresh private link.' : 'Checked. Waiting for the other device to finish pairing.')
  }
  visible('long-wrap', !!get('long').value)
  text('progress', next.expired ? 'This request expired.' :
    next.preparing ? 'Creating your code…' : next.lookup ? 'Finding the other screen…' :
    next.browserApproval && busy ? '' :
    pending && next.phase ? next.phase :
    pending && !hasQR ? 'Saving the link. Keep both screens open, or reopen Connect to resume.' :
    next.verifying ? (next.enrolling ? 'Resuming the saved device request…' : 'Verifying saved library access…') :
    next.retrying ? (navigator.onLine === false ? 'Offline. Reconnecting when the network returns.' : 'Waiting for the library. Retrying automatically.') :
    busy ? 'Saving your connection…' : '')
  // A saved grant and a verified reply from the active library are independent.
  const saved = next.message === 'Library ready.'
  const showRoute = !!route && idle && !next.error && !next.retrying && !next.verifying &&
    !next.received && (saved || !next.message)
  const fallback = next.inactive ? 'Short code unavailable. Use the QR or link.' :
    next.retrying ? 'Reconnecting to your library…' : ''
  const invitationStatus = inspectingLinks ? 'Your invitation is still open. Finish linking before changing access.' :
    next.inactive ? 'Short code unavailable. Use the QR or link.' :
    'Invitation open. Send the link privately.'
  const message = hasQR && !next.error && !next.message?.startsWith('Confirm request ') ? invitationStatus :
    saved && !next.error ? (fallback || 'Library access saved') : next.message || fallback
  text('message',success && !message ? 'Device linked.' : showRoute ? route : message)
  get('message').classList.toggle('problem', !!next.error)
  get('message').classList.toggle('connected', !!showRoute)
  visible('status', !review && (!!get('message').textContent || !get('storage').hidden || !get('passkey').hidden))
  visible('libraries', idle && !next.received && !!next.libraries?.length)
  if (JSON.stringify(state?.libraries) !== JSON.stringify(next.libraries)) {
    const title = document.createElement('h3')
    title.textContent = next.libraries.length === 1 ? 'Library' : 'Libraries'
    get('libraries').replaceChildren(title,...next.libraries.map((name,index)=>{
      const button = document.createElement('button')
      button.textContent = 'Open '+name
      button.onclick = () => send('library',index)
      return button
    }))
  }
  updateNetworkPanel(next)
  state = next
  if (changedStep && !review) resetPanel()
  if (opening) {
    get('expiry').value='1800'
    text('duration-label','30 minutes')
    get('duration').open = get('other').open = false
    visible('custom', false)
    dialog.showModal()
    fitPanel()
    window.visualViewport?.addEventListener('resize', resizePanel)
    window.visualViewport?.addEventListener('scroll', fitPanel)
    resetPanel()
    if (idle) get(next.received && !get('accept').hidden ? 'accept' : 'title').focus({preventScroll:true})
    if (manageOnOpen && !next.received) send('storage')
    else manageOnOpen = false
  }
}
