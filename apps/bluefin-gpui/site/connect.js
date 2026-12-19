// Browser controls for the static GPUI Connect screen. No network, logging,
// camera use, persistence or automatic clipboard reads. Only Rust can issue,
// validate and consume an invitation. A file or paste alone grants no access.
let qrFile, shareFile, send, dialog, state, url, review, timer, sequence = 0, edit = 0, lastPeers, linked = false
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
function select(field) { field.focus(); field.select(); field.setSelectionRange(0, field.value.length) }
async function copy(field) {
  const version = sequence
  select(field)
  try {
    if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(field.value)
    else if (!document.execCommand('copy')) throw new Error()
    if (version === sequence) note(field === get('link') ? 'Invitation link copied.' : 'Code copied.')
  } catch {
    if (version !== sequence) return
    if (field === get('link')) dialog.querySelector('details').open = true
    select(field)
    note('Selected. Use Copy in the selection menu.')
  }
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
      codeField().value = value
      fieldChanged()
      note('Check the invitation and choose Connect if you trust the sender.')
    } catch { note('Choose a Bluefin invitation text file.') }
    return
  }
  if (!file.size || file.size > 8 * 1024 * 1024) return note('Choose a PNG or JPEG under 8 MB.')
  note('Reading QR on this device…')
  try {
    const data = new Uint8Array(await file.arrayBuffer())
    if (version !== edit || !dialog.open || get('receive').hidden) return
    codeField().value = ''
    note()
    send('image', data)
  } catch { if (version === edit) note('Couldn’t open the image. Select a PNG or JPEG.') }
}
function fieldChanged() {
  edit++
  note()
  visible('submit', !!codeField().value.trim())
  requestAnimationFrame(revealField)
  if (state?.error) send('reset')
}
async function paste() {
  codeField().focus()
  const version = ++edit
  try {
    const value = await navigator.clipboard.readText()
    if (!dialog.open || version !== edit) return
    if (!value || value.length > 8192) throw new Error()
    codeField().value = value.trim()
    fieldChanged()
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

export function installConnect(action) {
  send = action
  dialog = document.createElement('dialog')
  dialog.id = 'connect-dialog'
  dialog.setAttribute('aria-labelledby', 'pair-title')
  // Constant markup only. Peer data is written via textContent or value.
  dialog.innerHTML = `
    <header><h2 id="pair-title" tabindex="-1">bluefin Connect</h2><button id="pair-close" aria-label="Close Connect">${icon('close')}</button></header>
    <div id="pair-body">
    <p role="status" id="pair-message"></p>
    <div id="pair-main">
      <div id="pair-success" hidden>
        <p>These devices are connected. Each library controls its own access.</p>
        <button class="primary" id="pair-done">Done</button>
        <button id="pair-install" hidden>Install Bluefin</button>
        <button id="pair-another">Link another device</button>
      </div>
      <section id="pair-devices" aria-label="Linked devices" hidden></section>
      <label class="expiry" for="pair-scope" id="pair-scope-row">Access
        <span class="choice"><select id="pair-scope">
          <option value="libraries">Share libraries</option>
          <option value="device">Device only</option>
        </select></span>
      </label>
      <div id="pair-start">
        <button id="pair-show"><span id="pair-fin"></span>Invite a device</button>
        <p class="small">Share a private, single-use link or code.</p>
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
        <div class="split">or</div>
      </div>
      <div id="pair-receive">
        <label for="pair-entry">Code or invitation link</label>
        <div class="edit"><input id="pair-entry" type="text" maxlength="8192" placeholder="XXXX-XXXX" autocomplete="off" autocapitalize="characters" autocorrect="off" spellcheck="false" enterkeyhint="go"><button id="pair-paste">Paste</button></div>
        <button id="pair-submit" class="primary" hidden>Connect</button>
        <input id="pair-image" type="file" accept="image/png,image/jpeg,text/plain,.txt" hidden>
        <button id="pair-import">${icon('file')}Open QR image or invitation file</button>
        <p class="small">Choose or drop a file. It stays on this device.</p>
      </div>
      <div id="pair-ready" hidden>
        <p id="pair-review"></p>
        <button class="primary" id="pair-accept">Connect</button>
        <button id="pair-reset">Use a different code</button>
      </div>
      <div id="pair-share" hidden>
        <p id="pair-time"></p>
        <button id="pair-system" class="primary" hidden>${icon('share')}Share private link</button>
        <p id="pair-nearby" class="small" hidden>Nearby? Use AirDrop or Quick Share in the share sheet, or scan the QR code.</p>
        <img id="pair-qr" alt="One-time bluefin pairing QR code" draggable="true">
        <div id="pair-short">
          <label for="pair-code">Short code</label>
          <div class="edit"><input id="pair-code" readonly spellcheck="false"><button id="pair-copy" aria-label="Copy short code">${icon('copy')}Copy</button></div>
          <p class="small">Enter this on bluefin.mov, then compare the characters on both screens.</p>
        </div>
        <div class="tools">
          <a id="pair-save" download="bluefin-connect.png">${icon('save')}Save QR</a>
          <button id="pair-copy-link">${icon('link')}Copy link</button>
        </div>
        <div class="tools">
          <button id="pair-send-code" hidden>Share code</button>
          <button id="pair-send-qr" hidden>Share QR</button>
        </div>
        <details><summary>Invitation link and longer code</summary>
          <a id="pair-save-link" download="bluefin-invitation.txt">Save invitation file</a>
          <label for="pair-link">Private invitation link</label><input readonly id="pair-link" spellcheck="false">
          <div id="pair-long-wrap"><label for="pair-long">26-character pairing code</label>
            <input readonly id="pair-long" spellcheck="false"><button id="pair-long-copy">Copy longer code</button></div>
        </details>
      </div>
      <p id="pair-progress" role="status"></p>
      <button id="pair-cancel" hidden>Cancel lookup</button>
      <button id="pair-stop" hidden>Stop sharing</button>
      <button id="pair-clear" hidden>Clear expired request</button>
      <button id="pair-refresh" hidden>Check connection</button>
      <div id="pair-libraries"></div>
      <details id="pair-recovery" hidden>
        <summary>Profile recovery</summary>
        <p class="small">Save settings, progress and linked device identity. Keep the latest file private. Use it with the original passkey after losing this profile. To add another device, send an invitation instead.</p>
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
  dialog.querySelector('details').addEventListener('toggle', event => {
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
  on('another', () => {
    linked = false
    visible('success',false)
    visible('start',true)
    visible('receive',true)
    text('message','')
    resetPanel()
    get('show').focus({preventScroll:true})
  })
  get('scope').onchange = () => send('scope',get('scope').value === 'device')
  get('expiry').onchange = () => {
    visible('custom',get('expiry').value === 'custom')
    note()
  }
  // Ask for eviction protection only when the user chooses to link.
  const retain = () => {
    try { navigator.storage?.persist?.().catch(() => {}) } catch {}
  }
  on('show', () => {
    retain()
    note()
    const seconds = get('expiry').value === 'custom'
      ? get('length').valueAsNumber * Number(get('unit').value)
      : Number(get('expiry').value)
    send('show', seconds)
  })
  on('install', () => window.dispatchEvent(new Event('bluefin-install')))
  on('stop', () => { finishReview(false); send('stop') })
  on('clear', () => send('clear'))
  on('refresh', () => send('refresh'))
  on('submit', () => { retain(); note(); send('claim', codeField().value) })
  on('accept', () => { retain(); send('claim') })
  on('cancel', () => { finishReview(false); send('cancelLookup') })
  on('reset', () => { codeField().value = ''; note(); send('reset') })
  on('copy', () => copy(get('code')))
  on('long-copy', () => copy(get('long')))
  on('copy-link', () => {
    if (!navigator.clipboard?.writeText) dialog.querySelector('details').open = true
    copy(get('link'))
  })
  on('paste', paste)
  on('import', () => { get('image').value = ''; get('image').click() })
  get('image').onchange = () => importFile(get('image').files[0])
  for (const id of ['code','link','long']) on(id, () => select(get(id)))
  codeField().oninput = fieldChanged
  dialog.addEventListener('keydown', event => {
    event.stopPropagation()
    if (event.key !== 'Enter' || event.isComposing || event.repeat || review) return
    if (event.target === codeField() || event.target === dialog || event.target === get('title')) {
      event.preventDefault()
      if (!get('ready').hidden) get('accept').click()
      else if (codeField().value.trim() && !get('receive').hidden) get('submit').click()
      else if (!get('start').hidden) get('show').click()
    }
  })
  dialog.addEventListener('paste', event => {
    event.stopPropagation()
    if (get('receive').hidden || review) return
    const file = event.clipboardData?.files[0]
    if (file) {event.preventDefault(); importFile(file)}
    else if (event.target !== codeField()) {
      const value = event.clipboardData?.getData('text/plain')?.trim()
      if (!value || value.length > 8192) return
      event.preventDefault()
      codeField().value = value
      fieldChanged()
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
    text('backup-note','Preparing encrypted backup…')
    const generation = sequence
    try {
      const blob = await globalThis.bluefinSaveProfile()
      if (!dialog.open || generation !== sequence) return
      const anchor = document.createElement('a')
      anchor.href = URL.createObjectURL(blob)
      anchor.download = 'Bluefin-' + new Date().toISOString().slice(0,10) + '.bluefin'
      anchor.click()
      setTimeout(() => URL.revokeObjectURL(anchor.href), 60000)
      text('backup-note','Keep the downloaded file somewhere private outside this browser. Save a new copy after changes.')
    } catch {
      text('backup-note','Couldn’t save a backup. Finish any connection changes and check browser storage, then retry.')
    } finally { get('backup').disabled = false }
  })
  for (const action of ['system','send-qr','send-code']) on(action, async () => {
    try {
      const url = get('link').value
      if (!url || get('share').hidden) return
      const payload = action === 'send-qr' ? {files:[qrFile]} : action === 'send-code' ?
        {text:(!state?.inactive && get('code').value) || get('long').value} : {url}
      await navigator.share({title:'Bluefin Connect', ...payload})
    } catch (e) { if (e.name !== 'AbortError') note('Use Save QR or Copy link instead.') }
  })
  window.addEventListener('pagehide', closeConnect)
  window.addEventListener('bluefin-lock', closeConnect)
}

export function showInvitation(locator, link, side, pixels, deadline, manual) {
  const version = ++sequence
  get('code').value = locator ? locator.slice(0,4)+'-'+locator.slice(4) : ''
  get('link').value = link
  visible('system', typeof navigator.share === 'function')
  visible('nearby', typeof navigator.share === 'function')
  visible('send-code', !!(locator || manual) && typeof navigator.share === 'function')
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
  sequence++
  clearInterval(timer)
  if (url) URL.revokeObjectURL(url)
  if (shareFile) URL.revokeObjectURL(shareFile)
  get('save-link').removeAttribute('href')
  shareFile = qrFile = url = null
  get('qr').removeAttribute('src')
  get('save').removeAttribute('href')
  for (const id of ['link','code','long']) get(id).value = ''
  dialog.querySelector('details').open = false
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
  current.resolve(approved && dialog.open && !document.hidden && Date.now() < current.until)
  note(approved ? 'Waiting for the other device…' : 'Request declined.')
}

export function confirmMatch(digits,issuer) {
  if (review || !dialog.open || document.hidden || (issuer && !get('code').value)) return Promise.resolve(false)
  return new Promise(resolve => {
    review = {resolve,issuer,until:Date.now()+21000,timer:setTimeout(()=>finishReview(false),21000)}
    visible('main',false)
    visible('match',true)
    note()
    text('digits',digits)
    get('no').focus({preventScroll:true})
    resetPanel()
  })
}

export function closeConnect() {
  if (!dialog) return
  edit++
  finishReview(false)
  clearInvitation()
  window.visualViewport?.removeEventListener('resize', resizePanel)
  window.visualViewport?.removeEventListener('scroll', fitPanel)
  document.body.style.removeProperty('--pair-tile')
  dialog.close()
  codeField().value = get('image').value = ''
  get('libraries').replaceChildren()
  get('devices').replaceChildren()
  text('message','')
  text('review','')
  get('recovery').open = false
  text('backup-note','')
  get('scope').value = 'libraries'
  state = lastPeers = undefined
  linked = false
}

// No endpoint IDs, credentials or share codes are included in this view.
function deviceRow(device) {
  const row = document.createElement('article')
  const actions = document.createElement('div')
  const element = (tag, value) => {
    const node = document.createElement(tag)
    node.textContent = value
    return node
  }
  const button = (title, click) => {
    const b = element('button', title)
    b.onclick = click
    return b
  }
  const change = (kind, title) => {
    const info = kind === 'forget'
      ? 'Remove this link and withdraw libraries shared through it? Separately authorized accounts stay signed in.'
      : 'Withdraw your library grants to this device? The device will stay linked.'
    const cancel = button('Cancel', () => { reset(); actions.firstChild.focus() })
    actions.replaceChildren(element('p', info), cancel, button(title, () => send(kind, device.label)))
    cancel.focus({preventScroll:true})
  }
  const reset = () => {
    actions.replaceChildren()
    for (const access of device.access || []) {
      if (!access.grant && device.access.length === 1 && device.canStop) continue
      const title = (access.grant ? 'Share ' : 'Stop sharing ') + access.label
      actions.append(button(title, () => {
        const cancel = button('Cancel', () => { reset(); actions.firstChild.focus() })
        const prompt = access.grant ? 'Allow this device to request access to ' + access.label + '?' :
          'Withdraw this device’s access to ' + access.label + '?'
        actions.replaceChildren(element('p',prompt),cancel,
          button(access.grant ? 'Confirm sharing' : 'Confirm withdrawal', () => send('access', access.key)))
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
  reset()
  row.append(actions)
  return row
}

export function updateConnect(raw) {
  const next = JSON.parse(raw)
  const opening = !dialog.open
  const hasQR = !!get('link').value && next.issuing
  const pending = next.pending || next.issuing
  const busy = next.lookup || next.busy || next.preparing
  const idle = !busy && !pending
  if (lastPeers !== undefined && next.peers > lastPeers && (state?.pending || state?.issuing || state?.busy)) {
    linked = true
    codeField().value = ''
    note()
  }
  if (!next.peers || next.received) linked = false
  if (next.error || pending && !hasQR) note()
  const success = linked && idle && !next.received && !next.error
  if (pending) codeField().value = ''
  lastPeers = next.peers
  // Preserve a user's scroll position during status and countdown updates.
  const changedStep = (success && get('success').hidden) ||
    (hasQR && get('share').hidden) || (idle && next.received && get('ready').hidden) ||
    (idle && !next.received && !success && get('start').hidden) ||
    (next.error && next.message !== state?.message)
  visible('success',success)
  visible('install',success && document.documentElement.hasAttribute('data-installable'))
  visible('scope-row', idle && !success && !!next.libraries?.length)
  if (state?.deviceOnly !== next.deviceOnly) get('scope').value = next.deviceOnly ? 'device' : 'libraries'
  visible('start', idle && !next.received && !success)
  visible('recovery',idle && !next.received && typeof globalThis.bluefinSaveProfile === 'function')
  visible('devices', idle && !next.received && !!next.devices?.length)
  if (JSON.stringify(state?.devices) !== JSON.stringify(next.devices)) {
    get('devices').replaceChildren(...(next.devices || []).map(deviceRow))
  }
  visible('receive', idle && !next.received && !success)
  visible('submit', !!codeField().value.trim())
  visible('ready', idle && next.received)
  if (next.received) text('review','Invitation ready. Connect only if you trust the sender.')
  visible('share',hasQR)
  visible('short',!!get('code').value && !next.inactive)
  visible('send-code',typeof navigator.share === 'function' && (!!get('long').value || (!!get('code').value && !next.inactive)))
  visible('stop',next.issuing || next.preparing)
  visible('cancel',next.lookup)
  visible('clear',next.expired)
  visible('refresh',(next.retrying || next.pending) && !next.expired)
  visible('long-wrap', !!get('long').value)
  text('progress',next.verifying ? (next.enrolling ? 'Resuming the saved device request…' : 'Verifying saved library access…') :
    next.retrying ? (navigator.onLine === false ? 'Offline. Reconnecting when the network returns.' : 'Waiting for the library. Retrying automatically.') :
    next.preparing ? 'Creating your code…' : next.lookup ? 'Finding the other screen…' :
    next.expired ? 'This request expired.' : busy ? 'Connecting…' :
    pending && next.phase ? next.phase : pending && !hasQR ? 'Request saved. Pairing resumes when both devices are online.' : '')
  text('message',success ? 'Device linked.' : next.message || (next.inactive ? 'Short code unavailable. Use the QR or link.' :
    next.peers && !pending ? next.peers+' linked '+(next.peers===1?'device':'devices') : ''))
  get('message').classList.toggle('problem', next.error)
  if (JSON.stringify(state?.libraries) !== JSON.stringify(next.libraries)) {
    get('libraries').replaceChildren(...next.libraries.map((name,index)=>{
      const button = document.createElement('button')
      button.textContent = 'Open '+name
      button.onclick = () => send('library',index)
      return button
    }))
  }
  state = next
  if (changedStep && !review) resetPanel()
  if (opening) {
    get('expiry').value='1800'
    visible('custom', false)
    dialog.showModal()
    fitPanel()
    window.visualViewport?.addEventListener('resize', resizePanel)
    window.visualViewport?.addEventListener('scroll', fitPanel)
    resetPanel()
    if (idle) get(next.received ? 'accept' : 'title').focus({preventScroll:true})
  }
}
