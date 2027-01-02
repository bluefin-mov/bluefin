// Only the address entered in this dialog can receive Home Assistant credentials.
// All discovery and control stays on a single authenticated socket.
const network = 'Connection lost. Check HTTPS, local network access and WebSocket support at /api/websocket.'
const invalid = 'Unexpected Home Assistant response. Check the server address and version.'
const uncertain = 'The action may have run. Check Home Assistant before trying again.'
const domains = ['media_player', 'scene', 'script']
const registry = 'config/entity_registry/list_for_display'
const music = 'music_assistant'
// Home Assistant MediaPlayerEntityFeature flags
const controls = [
  ['Previous', 'media_previous_track', 16], ['Play', 'media_play', 16384],
  ['Pause', 'media_pause', 1], ['Next', 'media_next_track', 32], ['Stop', 'media_stop', 4096]
]

class Problem extends Error {}
function check(ok, message = invalid) {
  if (!ok) throw new Problem(message)
}

function endpoint(input) {
  const value = input.trim()
  const hint = 'Enter a separate Home Assistant HTTPS address without credentials, query or fragment.'
  check(value.length <= 2048 && /^https:\/\/[^/]/i.test(value) &&
    !/[\s@?#%\\]/u.test(value) && !/(^|\/)\.{1,2}(\/|$)/.test(value), hint)
  let url
  try { url = new URL(value) } catch { throw new Problem(hint) }
  const host = url.hostname.replace(/\.+$/, '')
  check(host && host !== location.hostname.replace(/\.+$/, '') && !/(^|\.)bluefin\.mov$/i.test(host) &&
    !url.username && !url.password && /^\/[a-z0-9_./~-]*$/i.test(url.pathname), hint)
  url.protocol = 'wss:'
  url.pathname = url.pathname.replace(/\/*$/, '/api/websocket')
  return url
}

function validId(id) {
  return typeof id === 'string' && id.length <= 255 &&
    /^(media_player|scene|script)\.(?!all$|none$)[a-z0-9]+(?:_[a-z0-9]+)*$/.test(id)
}

function label(value) {
  return typeof value === 'string' && value.length <= 200 &&
    !/[\p{Cc}\p{Cs}\u202a-\u202e\u2066-\u2069]|:\/\//u.test(value) ? value.trim() : ''
}

// Keep only the display fields we use. Compressed updates replace individual
// attributes under "+" and remove attributes under "-".
function update(items, entries, event) {
  function apply(id, patch, removed, previous) {
    if (!validId(id) || entries.get(id)?.hidden) return
    const item = previous || {id, music:entries.get(id)?.music === true}
    if (Object.hasOwn(patch, 's')) item.state = label(patch.s)
    for (const key of ['friendly_name','media_title','media_artist','supported_features']) {
      if (removed?.a?.includes(key)) delete item[key]
      if (!Object.hasOwn(patch.a || {}, key)) continue
      const value = patch.a[key]
      item[key] = key === 'supported_features' ?
        (Number.isSafeInteger(value) && value >= 0 && value <= 0xffffffff ? value : 0) : label(value)
    }
    items.set(id, item)
    check(items.size <= 2000)
  }
  for (const id of event.r || []) items.delete(id)
  for (const [id, state] of Object.entries(event.a || {})) apply(id, state)
  for (const [id, diff] of Object.entries(event.c || {})) {
    if (items.has(id)) apply(id, diff['+'] || {}, diff['-'], items.get(id))
  }
}

class Connection {
  constructor(url, token, render, disconnected) {
    check(/^[a-z0-9._~-]{1,4096}$/i.test(token), 'Paste a valid Home Assistant access token.')
    this.token = token
    this.render = render
    this.disconnected = disconnected
    this.items = new Map()
    this.entries = new Map()
    this.sequence = 0
    this.socket = new WebSocket(url.href)
    this.socket.onmessage = event => this.receive(event.data)
    this.socket.onerror = this.socket.onclose = () => this.close(network)
  }

  close(reason) {
    if (this.closed) return
    this.closed = true
    this.token = ''
    this.socket.onmessage = this.socket.onerror = this.socket.onclose = null
    this.socket.close()
    this.items.clear()
    this.entries.clear()
    clearTimeout(this.timer)
    this.pending?.reject(new Problem(reason || network))
    if (reason) this.disconnected(this.pending?.type === 'call_service' ? uncertain : reason)
  }

  receive(data) {
    if (this.closed) return
    try {
      check(typeof data === 'string' && data.length <= 8 * 1024 * 1024)
      const msg = JSON.parse(data)
      check(msg && typeof msg.type === 'string')
      if (msg.type === 'event') {
        if (this.subscription && this.subscription === msg.id) {
          update(this.items, this.entries, msg.event)
          this.render()
        }
        return
      }
      const pending = this.pending
      if (!pending) return
      if (pending.type === 'login') {
        if (msg.type === 'auth_invalid') throw new Problem('Home Assistant rejected this token. Check your profile and reconnect.')
        check(typeof msg.ha_version === 'string' && msg.ha_version.length > 0)
        if (this.token) {
          check(msg.type === 'auth_required')
          this.socket.send(JSON.stringify({type:'auth', access_token:this.token}))
          this.token = ''
          return
        }
        check(msg.type === 'auth_ok')
      } else {
        if (msg.id !== pending.id) return
        check(msg.type === 'result' && typeof msg.success === 'boolean')
        if (msg.success && pending.type === 'subscribe_entities') this.subscription = msg.id
      }
      clearTimeout(this.timer)
      this.pending = null
      pending.resolve(msg)
    } catch (error) { this.close(error instanceof Problem ? error.message : invalid) }
  }

  request(type, args = {}) {
    check(!this.closed && !this.pending)
    return new Promise((resolve, reject) => {
      const id = ++this.sequence
      this.pending = {type, id, resolve, reject}
      this.timer = setTimeout(() => this.close(network), 15000)
      if (type === 'login') return
      try { this.socket.send(JSON.stringify({type, id, ...args})) }
      catch { this.close(network) }
    })
  }

  async connect() {
    await this.request('login')
    const include = {domains}
    let response = await this.request(registry, {include})
    // Before 2026.12 the compact registry does not accept domain filters.
    const legacy = !response.success && response.error?.code === 'invalid_format'
    if (legacy) response = await this.request(registry)
    check(response.success && Array.isArray(response.result?.entities),
      'Cannot read the Home Assistant entity registry. Check your account access and server version.')
    for (const entry of response.result.entities) {
      if (!validId(entry?.ei)) continue
      check(!this.entries.has(entry.ei) && this.entries.size < 2000)
      this.entries.set(entry.ei, {hidden:!!entry.hb, music:entry.pl === music})
      if (entry.pl === music) this.linked = true
    }
    // An existing integration can have no enabled players yet.
    if (!this.linked) {
      const config = await this.request('config_entries/get', {domain:music})
      this.linked = config.success && Array.isArray(config.result) &&
        config.result.some(entry => entry?.domain === music && entry.source !== 'ignore')
    }
    const ids = [...this.entries.keys()].filter(id => !this.entries.get(id).hidden)
    // An empty list would subscribe to the whole home.
    if (legacy && !ids.length) return
    const states = await this.request('subscribe_entities', legacy ? {entity_ids:ids} : {include})
    check(states.success, 'Cannot read player, scene or script states. Check your account access and version.')
  }

  async send(item, service) {
    check(item && this.items.get(item.id) === item && validId(item.id) && available(item))
    const domain = item.id.split('.')[0]
    check(domain === 'media_player' ?
      controls.some(([, name, flag]) => name === service && (item.supported_features & flag)) :
      service === 'turn_on')
    const reply = await this.request('call_service', {domain, service, target:{entity_id:item.id}})
    check(reply.success, 'Home Assistant declined this action. Check the selected item and account permissions.')
  }
}

function available(item) {
  return item?.state && item.state !== 'unavailable' && (item.state !== 'unknown' || item.id.startsWith('scene.'))
}

const template = `<style>
#bf-ha{color-scheme:dark;width:min(95vw,530px);max-height:94dvh;overflow:auto;overscroll-behavior:contain;
  padding:clamp(14px,3vw,26px);border:1px solid #cbdcff4a;border-radius:26px;text-align:left;
  background:var(--bf-glass-face,linear-gradient(150deg,#ffffff10,transparent)),#0c1d32f7;color:#f4f7ff;
  box-shadow:0 20px 80px #0008,inset 0 1px #ffffff26;font:16px/1.4 system-ui,sans-serif;overflow-wrap:anywhere}
#bf-ha::backdrop{background:#020d1fab;backdrop-filter:blur(12px)}
#bf-ha [hidden]{display:none!important}
#bf-ha,#bf-ha *{box-sizing:border-box;min-width:0}
#bf-ha .stack{display:grid;gap:12px}
#bf-ha .line{display:flex;align-items:center;flex-wrap:wrap;gap:8px}
#bf-ha .grow{flex:1 1 110px}
#bf-ha :is(h2,p,fieldset){margin:0;padding:0;border:0}
#bf-ha h2{font-size:clamp(20px,4vw,26px);letter-spacing:-.035em}
#bf-ha :is(p,label,button){font-size:14px}
#bf-ha p{color:#c5d3e9}
#bf-ha [role=status]{color:#adf6de}
#bf-ha [role=status].warn{color:#ffd5b7}
#bf-ha [role=status]:empty{display:none}
#bf-ha .pane{background:#07182c7a;border-radius:20px;border:1px solid #bed4ff24;padding:14px}
#bf-ha :is(input,select,button){font-family:inherit;font-weight:650;min-height:44px;padding:9px 12px;
  color:inherit;background:#a6bcff11;border:1px solid #c7dbff3d;border-radius:14px}
#bf-ha :is(input,select){width:100%;font-size:16px;font-weight:400;user-select:text;-webkit-user-select:text;display:block;margin-top:5px}
#bf-ha option{background:#112337}
#bf-ha input::placeholder{color:#b2c2d7}
#bf-ha button{cursor:pointer;touch-action:manipulation}
#bf-ha button:is(:hover,:focus-visible):enabled{border-color:#c4d1ff;background-color:#ffffff24}
#bf-ha button.primary:enabled{color:#0b1730;background:linear-gradient(#d2ddff,#acbdfa)}
#bf-ha button:disabled{cursor:default;opacity:.55}
#bf-ha :focus-visible{outline:3px solid #c4d1ff;outline-offset:2px}
@media(prefers-reduced-motion:reduce){#bf-ha *{transform:none!important;animation:none!important;transition:none!important}}
@media(prefers-reduced-transparency:reduce){#bf-ha{background:#102137}#bf-ha::backdrop{background:#071423;backdrop-filter:none}}
</style>
<div class="stack">
  <div class="line"><h2 class="grow" id="ha-title">Home Assistant</h2><button id="ha-close">Close</button></div>
  <p role="status" aria-live="polite"></p>
  <fieldset>
    <div class="stack" id="ha-start">
      <p>Control your players, scenes and scripts. Bluefin checks for Music Assistant so you can use your existing setup.</p>
      <label>Home Assistant address<input type="url" placeholder="https://home.example.org" maxlength="2048" autocomplete="off" autocapitalize="off" spellcheck="false" autofocus></label>
      <div class="pane stack">
        <label>Home Assistant access token<input type="password" maxlength="4096" autocomplete="off" autocapitalize="off" spellcheck="false"></label>
        <p>In Home Assistant, open your profile → Security → Long-lived access tokens. Use a dedicated non-admin account. The token grants that account’s access.</p>
        <p>Check the address before connecting. Bluefin sends the token directly to that server and never saves it. Closing this panel disconnects you.</p>
        <button id="ha-connect" class="primary">Connect</button>
      </div>
    </div>
    <div class="stack" id="ha-home" hidden>
      <div class="line"><p id="ha-host" class="grow" dir="ltr"></p><button id="ha-disconnect">Disconnect</button></div>
      <p id="ha-link"></p>
      <div class="pane stack">
        <label>Player<select id="ha-player"></select></label>
        <p id="ha-track"></p>
        <div class="line" id="ha-controls"></div>
      </div>
      <div class="pane stack">
        <label>Scene or script<select id="ha-action"></select></label>
        <button id="ha-review">Review action</button>
      </div>
    </div>
    <div class="stack pane" id="ha-confirm" hidden>
      <strong id="ha-name"></strong>
      <p id="ha-target" dir="ltr"></p>
      <p>This runs the action as configured in Home Assistant. It may affect several devices. Only continue if you know what it does.</p>
      <div class="line"><button class="grow" id="ha-cancel">Cancel</button><button class="grow" id="ha-run">Run now</button></div>
    </div>
  </fieldset>
</div>`

function options(select, items, placeholder) {
  const previous = select.value
  const rows = items.map(item => {
    const prefix = item.music ? 'Music Assistant · ' : item.id.startsWith('scene.') ? 'Scene · ' :
      item.id.startsWith('script.') ? 'Script · ' : ''
    return new Option(prefix + (item.friendly_name || item.id), item.id)
  })
  if (placeholder || !rows.length) rows.unshift(new Option(placeholder || 'No players available', ''))
  // Preserve a native picker while unrelated state changes arrive.
  if (rows.length !== select.length || rows.some((row, i) =>
    row.value !== select.options[i].value || row.text !== select.options[i].text)) {
    select.replaceChildren(...rows)
    if (rows.some(row => row.value === previous)) select.value = previous
  }
  select.disabled = !items.length
}

let dismiss
export function closeHomeAssistant() { dismiss?.() }

export async function openHomeAssistant() {
  if (dismiss) return
  const box = document.createElement('dialog')
  box.id = 'bf-ha'
  box.setAttribute('aria-labelledby', 'ha-title')
  box.innerHTML = template
  const get = selector => box.querySelector(selector)
  const address = get('[type=url]'), password = get('[type=password]'), status = get('[role=status]')
  const fieldset = get('fieldset'), start = get('#ha-start'), home = get('#ha-home')
  const player = get('#ha-player'), action = get('#ha-action'), confirm = get('#ha-confirm')
  let client, review, finish, done = false, choosePlayer = false
  const result = new Promise(resolve => { finish = resolve })

  function message(value, warning = false) {
    status.textContent = value
    status.classList.toggle('warn', warning)
    if (warning) status.scrollIntoView({block:'nearest'})
  }

  function clear(reason = '') {
    client?.close()
    client = review = undefined
    choosePlayer = false
    password.value = ''
    for (const node of [player, action, get('#ha-host'), get('#ha-track'), get('#ha-target'), get('#ha-name'), get('#ha-link')])
      node.replaceChildren()
    home.hidden = confirm.hidden = true
    start.hidden = fieldset.disabled = false
    message(reason, !!reason)
    if (!done) address.focus()
  }

  function close() {
    if (done) return
    done = true
    clear()
    address.value = ''
    window.removeEventListener('pagehide', close)
    if (box.open) box.close()
    box.remove()
    dismiss = undefined
    finish()
  }

  function render() {
    if (!client || done) return
    const items = [...client.items.values()].filter(available)
    const players = items.filter(item => item.id.startsWith('media_player.')).sort((a,b) => Number(b.music) - Number(a.music))
    const actions = items.filter(item => !item.id.startsWith('media_player.'))
    // Losing a player must never redirect the next click to a different room.
    if (player.value && !players.some(item => item.id === player.value)) choosePlayer = true
    options(player, players, choosePlayer && players.length ? 'Choose a player' : '')
    options(action, actions, actions.length ? 'Choose an action' : 'No actions available')
    const selected = client.items.get(player.value)
    get('#ha-track').textContent = selected ?
      [selected.state, selected.media_title, selected.media_artist].filter(Boolean).join(' · ') : ''
    controls.forEach(([, , flag], i) => {
      get('#ha-controls').children[i].disabled = !(selected?.supported_features & flag)
    })
    get('#ha-review').disabled = !action.value
    if (review && (review.item !== client.items.get(action.value) || review.name !== review.item.friendly_name)) {
      cancel()
      message('The selected action changed. Review it again.', true)
    }
  }

  async function send(item, service) {
    if (!client || fieldset.disabled || done || !box.open) return
    const current = client
    fieldset.disabled = true
    message('Sending action…')
    try {
      await current.send(item, service)
      if (current === client) message('Home Assistant accepted the action.')
    } catch (error) {
      if (current === client) message(error instanceof Problem ? error.message : uncertain, true)
    } finally {
      if (current === client) fieldset.disabled = false
    }
  }

  for (const [title, service] of controls) {
    const button = document.createElement('button')
    button.textContent = title
    button.onclick = () => send(client?.items.get(player.value), service)
    get('#ha-controls').append(button)
  }
  player.onchange = action.onchange = render
  get('#ha-review').onclick = () => {
    const item = client?.items.get(action.value)
    if (!available(item) || fieldset.disabled) return
    review = {item, name:item.friendly_name}
    message('')
    get('#ha-name').textContent = 'Run ' + (review.name || item.id) + '?'
    get('#ha-target').textContent = item.id
    home.hidden = true
    confirm.hidden = false
    get('#ha-cancel').focus()
  }
  function cancel() {
    review = undefined
    confirm.hidden = true
    home.hidden = false
    get('#ha-review').focus()
  }
  get('#ha-cancel').onclick = cancel
  get('#ha-run').onclick = () => {
    if (!review || confirm.hidden) return
    const {item} = review
    cancel()
    send(item, 'turn_on')
  }
  get('#ha-connect').onclick = async () => {
    if (client || fieldset.disabled || done) return
    fieldset.disabled = true
    message('Connecting to Home Assistant…')
    let current
    try {
      const url = endpoint(address.value)
      current = client = new Connection(url, password.value.trim(), render, clear)
      password.value = ''
      await current.connect()
      if (current !== client) return
      get('#ha-host').textContent = url.host
      get('#ha-link').textContent = current.linked ?
        'Music Assistant is already linked. Use its players here. To import playlists or favorites, connect directly to that same Music Assistant server.' :
        'No Music Assistant link detected. Check Devices & services in Home Assistant before adding another server.'
      start.hidden = true
      home.hidden = fieldset.disabled = false
      message('')
      render()
      get('#ha-disconnect').focus()
    } catch (error) {
      if (!done && current === client) clear(error instanceof Problem ? error.message : network)
    }
  }
  password.onkeydown = event => {
    if (event.key === 'Enter' && !event.isComposing && !event.repeat) get('#ha-connect').click()
  }
  get('#ha-disconnect').onclick = () => clear()
  dismiss = close
  window.addEventListener('pagehide', close)
  box.onclose = box.oncancel = get('#ha-close').onclick = close
  for (const type of ['keydown','keyup','keypress','pointerdown','pointerup','click','wheel','input','paste'])
    box.addEventListener(type, event => event.stopPropagation())
  document.body.append(box)
  try { box.showModal() } catch (error) { close(); throw error }
  return result
}
