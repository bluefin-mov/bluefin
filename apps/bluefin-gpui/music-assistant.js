// Music Assistant sends command results over an authenticated WSS channel. The only
// value passed back to Bluefin is a user-selected collection's song metadata.
const pageSize = 25
const maxBytes = 8 * 1024 * 1024
const bytes = value => new TextEncoder().encode(value).length
const sections = {track:'Tracks', artist:'Artists', album:'Albums', playlist:'Playlists'}
const favoritesLabel = 'Favorite songs'
const changed = 'Your Music Assistant library changed during the import. Wait for syncing to finish and try again.'
const transport = {previous:'Previous', play:'Resume', pause:'Pause', next:'Next', stop:'Stop'}
const invalid = 'Music Assistant returned an unexpected response. Check the server version.'
const network = 'Check the HTTPS certificate, local network access and WSS support at /ws. Allow this site’s origin for /info (CORS) or open Full Music Assistant.'
const denied = 'Music Assistant denied access. Check this profile’s player and music source permissions.'
const uncertain = 'Playback may have changed. Refresh the queue before trying again.'
const incompatible = 'This server needs a compatible Music Assistant API. Try Full Music Assistant.'
class Problem extends Error {}
class Reconnect extends Problem {}
function check(ok, message = invalid) {
  if (!ok) throw new Problem(message)
}

function endpoint(input) {
  const value = input.trim()
  const hint = 'Enter your Music Assistant HTTPS address without credentials, query or fragment.'
  check(value.length <= 2048 && /^https:\/\/[^/]/i.test(value) &&
    !/[\s@?#%\\]/u.test(value) && !/(^|\/)\.{1,2}(\/|$)/.test(value), hint)
  let url
  try { url = new URL(value) } catch { throw new Problem(hint) }
  const host = url.hostname.replace(/\.+$/, '')
  check(host && !url.username && !url.password && /^\/[a-z0-9_./~-]*$/i.test(url.pathname), hint)
  check(host !== location.hostname.replace(/\.+$/, '') && !/(^|\.)bluefin\.mov$/i.test(host),
    'Use a separate Music Assistant host, different from the Bluefin site.')
  return url.href.replace(/\/*$/, '/')
}

function id(value) {
  check(typeof value === 'string' && /^[a-z0-9_.:-]{1,512}$/i.test(value) && !/^(all|\.{1,2})$/i.test(value))
  return value
}

function list(value, limit) {
  check(Array.isArray(value) && value.length <= limit)
  return value
}

// Never put a locator into a library query or a server-supplied URL in the DOM.
function metadata(value, limit = 1024) {
  if (typeof value !== 'string' || value.length > limit) return ''
  const s = value.trim()
  if (/[\p{Cc}\p{Cs}\u202a-\u202e\u2066-\u2069\\]|:\/\/|^(?:[~/]|\.{1,2}\/|(?:file|data|https?|spotify|javascript):)/iu.test(s)) return ''
  return bytes(s) <= limit ? s : ''
}

function song(item) {
  if (item?.media_type !== 'track' || !Array.isArray(item.artists) ||
      !item.artists.length || item.artists.length > 16) return
  const title = metadata(item.name)
  const artists = item.artists.map(artist => metadata(artist?.name, 512))
  const unique = new Set(artists.map(name => name.toLowerCase().replace(/\s+/gu, ' ')))
  if (!title || artists.includes('') || unique.size !== artists.length) return
  const track = {title, artists}
  for (const [key, value] of [['album', item.album?.name], ['version', item.version]]) {
    if (value == null || value === '') continue
    track[key] = metadata(value)
    if (!track[key]) return
  }
  if (item.duration != null && item.duration !== 0) {
    if (!Number.isFinite(item.duration) || item.duration < .001 || item.duration > 86400) return
    track.durationMs = Math.round(item.duration * 1000)
  }
  // A single recording code can disambiguate editions. No provider IDs.
  if (item.external_ids != null) {
    if (!Array.isArray(item.external_ids) || item.external_ids.length > 64) return
    for (const pair of item.external_ids) {
      if (!Array.isArray(pair) || pair[0] !== 'isrc') continue
      if (track.isrc || typeof pair[1] !== 'string' || pair[1].length > 15) return
      const code = pair[1].replaceAll('-', '').toUpperCase()
      if (!/^[A-Z]{2}[A-Z0-9]{3}\d{7}$/.test(code)) return
      track.isrc = code
    }
  }
  if (typeof item.metadata?.explicit === 'boolean') track.explicit = item.metadata.explicit
  return track
}

function playlistText(name, rows) {
  check(Array.isArray(rows) && rows.length <= 3000, 'Choose a playlist with up to 3,000 entries.')
  check(metadata(name, 256) && [...name].length <= 200, 'Use a name up to 200 characters and 256 bytes.')
  // The strict decoder allocates an occurrence ID for every row, including repeats.
  const tracks = rows.map(song).filter(Boolean)
  check(tracks.length, 'This playlist has no songs with usable titles and artists.')
  const text = JSON.stringify({name, tracks, skipped:rows.length - tracks.length})
  check(bytes(text) <= 1_000_000, 'This playlist has too much metadata. Choose a smaller playlist.')
  return text
}

// /api-docs and /auth/me have no browser CORS grant on MA 2.10.8. Pin
// the API vocabulary to the advertised wire versions instead. Schema 65
// streams playlist tracks, while 2.11 has paged track listing commands.
function capabilities(schema, scopes) {
  const allowed = new Map()
  function offer(key, command, params, scope = 'library.read') {
    if (scopes.includes('*') || scopes.includes(scope)) allowed.set(key, {command, params, scope})
  }
  const page = ['limit','offset']
  const detail = ['item_id','provider_instance_id_or_domain']
  if (schema >= 126) detail.push(...page)
  for (const kind of Object.keys(sections)) {
    offer(kind, 'music/' + kind + 's/library_items', page)
    if (kind !== 'track') offer(kind + 'Tracks', 'music/' + kind + 's/' + kind + '_tracks',
      kind === 'album' ? [...detail, 'in_library_only'] : detail)
  }
  // Supported by the 2.10 and 2.11 library API. Do not pass a user override:
  // favorites and provider visibility belong to the authenticated profile.
  offer('favorites', 'music/tracks/library_items', ['favorite', ...page, 'order_by'])
  offer('search', 'music/search', ['search_query','media_types','limit','providers'])
  offer('players', 'players/all', ['return_unavailable','return_disabled'], 'players.read')
  offer('active', 'player_queues/get_active_queue', ['player_id'], 'queues.read')
  offer('items', 'player_queues/items', ['queue_id', ...page], 'queues.read')
  offer('enqueue', 'player_queues/play_media', ['queue_id','media','option'], 'queues.control')
  for (const key of Object.keys(transport)) offer(key, 'player_queues/' + key, ['queue_id'], 'queues.control')
  return allowed
}

function serverInfo(info) {
  const schema = info?.schema_version, min = info?.min_supported_schema_version
  check(Number.isSafeInteger(schema) && (schema === 65 || schema >= 126) &&
    Number.isSafeInteger(min) && min > 0 && min <= Math.min(schema, 133) &&
    metadata(info.server_version, 80), incompatible)
  check(info.onboard_done !== false, 'Finish setting up your server in Full Music Assistant before connecting.')
  return {server:id(info.server_id), schema}
}

async function publicInfo(base, controller) {
  const timer = setTimeout(() => controller.abort(), 15000)
  try {
    const response = await fetch(base + 'info', {
      credentials:'omit', cache:'no-store', mode:'cors', redirect:'error',
      referrerPolicy:'no-referrer', signal:controller.signal
    })
    check(response.ok && !response.redirected && response.body &&
      /^application\/json(?:\s*;|$)/i.test(response.headers.get('content-type')), network)
    const reader = response.body.getReader()
    const decoder = new TextDecoder('utf-8', {fatal:true})
    let size = 0, text = ''
    while (true) {
      const {done, value} = await reader.read()
      if (done) break
      size += value.byteLength
      check(size <= 65536)
      text += decoder.decode(value, {stream:true})
    }
    check(!controller.signal.aborted, network)
    return serverInfo(JSON.parse(text + decoder.decode()))
  } catch (error) {
    controller.abort()
    throw error instanceof Problem ? error : new Problem(network)
  } finally { clearTimeout(timer) }
}

// Only one in-flight command per socket. MA automatically pushes events after
// auth. They never satisfy commands, change the selection or trigger playback.
class Connection {
  constructor(base, token, disconnected, username = '') {
    this.username = username
    if (username) {
      check(bytes(username) <= 256 && token && bytes(token) <= 2048, 'Enter your Music Assistant username and password.')
    } else check(/^[a-z0-9._~+/=-]{1,4096}$/i.test(token), 'Paste a valid access token from your Music Assistant profile.')
    this.base = base
    this.token = token
    this.disconnected = disconnected
    this.controller = new AbortController()
    this.sequence = 0
    this.received = 0
    this.libraryRevision = 0
  }

  close(reason) {
    if (this.closed) return
    this.closed = true
    this.username = this.token = ''
    this.controller.abort()
    const socket = this.socket
    if (socket) {
      socket.onmessage = socket.onerror = socket.onclose = null
      socket.close()
    }
    if (this.pending) this.complete(null, reason || new Reconnect(network))
    else if (reason) this.disconnected?.(reason.message)
  }

  complete(result, error) {
    const pending = this.pending
    this.pending = undefined
    clearTimeout(pending.timer)
    if (error) pending.reject(error)
    else pending.resolve(result)
  }

  receive(data) {
    if (this.controller.signal.aborted) return
    try {
      check(typeof data === 'string' && data.length <= maxBytes)
      const length = bytes(data)
      check(length <= maxBytes)
      const message = JSON.parse(data)
      check(message && typeof message === 'object' && !Array.isArray(message))
      const pending = this.pending
      if (typeof message.event === 'string') {
        if (/^(media_item_(added|updated|deleted)|favorite_updated|music_sync_completed|providers_updated)$/.test(message.event))
          this.libraryRevision++
        return
      }
      if (!pending) return
      if (!pending.command) {
        check(!('message_id' in message))
        this.complete(serverInfo(message))
        return
      }
      if (message.message_id !== pending.id) return
      if ('error_code' in message) {
        const code = message.error_code
        if (pending.command === 'auth' || [20,21,23].includes(code))
          throw new Reconnect('Check your profile token and reconnect.')
        const hint = code === 22 ? denied : code === 12 ? incompatible : 'Music Assistant refused this request. Check the selected item or player.'
        this.complete(null, new Problem(hint))
        return
      }
      check('result' in message && (message.partial === undefined || typeof message.partial === 'boolean'))
      if (pending.parts) check(typeof message.partial === 'boolean')
      pending.size += length
      this.received += length
      check(pending.size <= maxBytes, 'Music Assistant returned more than 8 MiB. Choose a smaller list.')
      if (pending.parts || message.partial) {
        check(pending.command === 'music/playlists/playlist_tracks' && Array.isArray(message.result))
        pending.parts ??= []
        check(!message.partial || message.result.length > 0)
        check(pending.parts.length + message.result.length <= 3000, 'Choose a playlist with up to 3,000 entries.')
        pending.parts.push(...message.result)
        if (message.partial) return
      }
      this.complete(pending.parts || message.result)
    } catch (error) {
      this.close(new Reconnect(error instanceof Problem ? error.message : invalid))
    }
  }

  exchange(command, args = {}) {
    if (this.controller.signal.aborted) throw new Reconnect(network)
    check(!this.pending)
    return new Promise((resolve,reject) => {
      const id = 'bluefin-' + ++this.sequence
      const timer = setTimeout(() => this.close(new Reconnect(network)), 15000)
      this.pending = {id, command, resolve, reject, timer, size:0}
      if (!command) return // Wait for the server greeting before authentication.
      try {
        const body = JSON.stringify({message_id:id, command, args})
        check(bytes(body) <= 8192)
        this.socket.send(body)
      } catch { this.close(new Reconnect(network)) }
    })
  }

  async connect() {
    const expected = await publicInfo(this.base, this.controller)
    if (this.controller.signal.aborted) throw new Reconnect(network)
    // Derive the socket from the user's exact HTTPS origin and prefix. Ignore
    // every server-advertised URL. WebSocket handshakes do not follow redirects.
    const url = new URL('ws', this.base)
    url.protocol = 'wss:'
    let socket
    try { socket = this.socket = new WebSocket(url.href) } catch { throw new Reconnect(network) }
    socket.onmessage = event => this.receive(event.data)
    socket.onerror = socket.onclose = () => this.close(new Reconnect(network))
    const hello = await this.exchange()
    check(hello.server === expected.server && hello.schema === expected.schema,
      'The secure socket identifies a different Music Assistant server. Check the server address.')
    this.server = hello.server
    this.schema = hello.schema
    // Use the server's short-lived account session. Neither Music Assistant
    // credentials nor its session go through Bluefin Connect or a callback URL.
    let userId
    if (this.username) {
      const pending = this.exchange('auth/login', {provider_id:'builtin', device_name:'Bluefin',
        username:this.username, password:this.token})
      this.username = this.token = ''
      const reply = await pending
      check(reply?.success === true && typeof reply.access_token === 'string' &&
        /^[a-z0-9._~+/=-]{1,4096}$/i.test(reply.access_token),
        'Music Assistant could not sign you in. Check your account or use a profile token.')
      userId = id(reply.user?.user_id)
      this.token = reply.access_token
    }
    const login = this.exchange('auth', {token:this.token})
    this.token = ''
    const result = await login
    check(result?.authenticated === true && result.user?.enabled === true, denied)
    this.subject = id(result.user.user_id)
    check(!userId || userId === this.subject, denied)
    this.role = id(result.user.role)
    await this.verify()
    check(this.has('players') || this.has('track'), denied)
  }

  async verify() {
    const info = serverInfo(await this.exchange('info'))
    if (info.server !== this.server || info.schema !== this.schema)
      throw new Reconnect('Music Assistant changed servers or versions. Reconnect.')
    const user = await this.exchange('auth/me')
    if (user?.enabled !== true || user.user_id !== this.subject || user.role !== this.role)
      throw new Reconnect('This profile has changed or is disabled. Reconnect.')
    this.label = metadata(user.display_name, 200) || metadata(user.username, 200) || 'Music Assistant profile'
    const roles = await this.exchange('auth/scopes')
    if (!roles || !Object.hasOwn(roles,this.role)) throw new Reconnect(denied)
    const allowed = capabilities(this.schema, list(roles[this.role],128))
    if (this.allowed && [...this.allowed.keys()].some(key => !allowed.has(key)))
      throw new Reconnect('This profile’s permissions changed. Reconnect.')
    this.allowed = allowed
  }

  has(key) { return this.allowed.has(key) }

  async call(key, args) {
    const rule = this.allowed.get(key)
    check(rule && rule.params.length === Object.keys(args).length &&
      rule.params.every(name => Object.hasOwn(args, name)), incompatible)
    return this.exchange(rule.command, args)
  }

  async browse(kind, offset, parent, query) {
    check(Number.isSafeInteger(offset) && offset >= 0 && offset <= 100000)
    const page = {limit:pageSize, offset}
    if (kind === 'favorites') return this.favoritePage(page)
    if (parent) return this.details(parent, page)
    if (!query) return this.call(kind, page)
    check(metadata(query, 512), 'Enter a library search up to 512 bytes without links.')
    const result = await this.call('search', {search_query:query, media_types:[kind], limit:pageSize, providers:['library']})
    return list(result?.[kind + 's'], 200).slice(0, pageSize)
  }

  favoritePage(page) {
    return this.call('favorites', {favorite:true, ...page, order_by:'sort_name'})
  }

  async importRows(parent) {
    const favorites = parent.kind === 'favorites', library = parent.kind === 'saved'
    check(favorites || library || (parent.kind === 'playlist' && !parent.dynamic))
    // 2.10 streams one result, ending with partial:false even when the last
    // chunk is empty. A short 2.11 page may reflect a server-side cap.
    const start = this.received, rows = []
    const revision = this.libraryRevision, seen = new Set()
    const timer = setTimeout(() => this.close(new Reconnect('Collection read timed out. Reconnect.')), 45000)
    try {
      if (!favorites && !library && this.schema === 65) {
        const result = await this.details(parent, {limit:3000, offset:0})
        check(revision === this.libraryRevision, changed)
        return result
      }
      while (true) {
        const limit = Math.min(500, 3001 - rows.length)
        const params = {limit, offset:rows.length}
        const page = list(await (library ? this.call('track', params)
          : favorites ? this.favoritePage(params) : this.details(parent, params)), limit)
        check(revision === this.libraryRevision, changed)
        check(this.received - start <= maxBytes, 'Collection metadata exceeds 8 MiB. Choose a smaller list.')
        if (!page.length) return rows
        check(rows.length + page.length <= 3000, 'Choose a collection with up to 3,000 entries.')
        if (favorites || library) for (const item of page) {
          const source = libraryItem(item, 'track')
          check(source && (library || item.favorite === true), invalid)
          check(!seen.has(source.itemId), changed)
          seen.add(source.itemId)
        }
        rows.push(...page)
      }
    } finally { clearTimeout(timer) }
  }

  async details(parent, page) {
    const args = {item_id:parent.itemId, provider_instance_id_or_domain:'library'}
    if (parent.kind === 'album') args.in_library_only = true
    const key = parent.kind + 'Tracks'
    if (this.schema >= 126) return this.call(key, {...args, ...page})
    const rows = await this.call(key, args)
    check(Array.isArray(rows) && rows.length <= 3000, 'Choose a collection with up to 3,000 entries.')
    return rows.slice(page.offset, page.offset + page.limit)
  }
}

// The user opts in before sign-in. Read stable personal library snapshots;
// provider credentials and playback URLs never cross into the import result.
async function importCollections(client, {playlists=true, saved=false}={}) {
  await client.verify()
  const revision=client.libraryRevision
  const snapshot=async()=>{
    const collections=[], seen=new Set()
    if (playlists && client.has('playlist')) for (let offset=0;;) {
      const page=list(await client.browse('playlist',offset,undefined,''),pageSize)
      check(revision===client.libraryRevision,changed)
      if (!page.length) break
      check(offset+page.length<=200,'Import up to 200 playlists at once. Choose collections individually for a larger library.')
      for(const item of page){
        const value=libraryItem(item,'playlist')
        check(value && !seen.has(value.itemId),changed)
        seen.add(value.itemId)
        if(!value.dynamic) collections.push(value)
      }
      offset+=page.length
    }
    if(playlists && client.has('favorites')) collections.push({kind:'favorites',title:favoritesLabel})
    if (saved) {
      check(client.has('track'), denied)
      collections.push({kind:'saved',title:'Saved songs'})
    }
    check(collections.length<=200,'Import up to 200 collections at once.')
    return collections
  }
  const collections=await snapshot()
  check(JSON.stringify(collections)===JSON.stringify(await snapshot()),changed)
  const imports=[]
  let size=0
  for (const parent of collections) {
    const first=await client.importRows(parent)
    check(revision===client.libraryRevision,changed)
    const second=await client.importRows(parent)
    check(revision===client.libraryRevision,changed)
    // Empty collections are skipped, never converted into fabricated tracks.
    if(!first.length && !second.length) continue
    const raw=playlistText(parent.title,first)
    check(raw===playlistText(parent.title,second),changed)
    size+=bytes(raw)
    check(size<=maxBytes,'Collection metadata exceeds 8 MiB. Import fewer playlists at once.')
    imports.push(raw)
  }
  await client.verify()
  check(revision===client.libraryRevision,changed)
  check(imports.length,'No songs were found in the selected collections. Finish syncing your sources and try again.')
  return JSON.stringify({imports})
}

function libraryItem(item, kind) {
  if (item?.media_type !== kind || item.provider !== 'library' ||
      typeof item.item_id !== 'string' || !/^[1-9]\d{0,18}$/.test(item.item_id)) return
  if (BigInt(item.item_id) > 9223372036854775807n) return
  const uri = 'library://' + kind + '/' + item.item_id
  const title = metadata(item.name)
  if (item.uri !== uri || !title) return
  const available = item.available ?? (!Array.isArray(item.provider_mappings) ||
    item.provider_mappings.some(p => p?.available === true))
  return {kind, uri, itemId:item.item_id, title, dynamic:item.is_dynamic === true,
    playable:available === true && (item.is_playable ?? true) === true}
}

function players(rows) {
  const seen = new Set()
  return list(rows, 200).filter(p => p?.available === true && (p.enabled ?? true) === true &&
    !(p.private || p.hide_in_ui || p.synced_to || p.active_group || p.plays_audio === false)).map(p => {
    const key = id(p.player_id)
    check(!seen.has(key))
    seen.add(key)
    const group = p.type === 'group' || p.group_members?.length > 1
    return {key, name:(metadata(p.name, 200) || 'Player') + (group ? ' · Group' : '')}
  })
}

const template = `<style>
#bf-ma{color-scheme:dark;box-sizing:border-box;width:min(95vw,520px);max-width:100vw;max-height:94dvh;overflow:auto;overscroll-behavior:contain;
  padding:clamp(14px,3vw,26px);border:1px solid #cbdcff4a;border-radius:26px;text-align:left;
  background:var(--bf-glass-face,linear-gradient(150deg,#ffffff10,transparent)),#0c1d32f7;color:#f4f7ff;
  box-shadow:0 20px 80px #0008,inset 0 1px #ffffff26;font:16px/1.4 system-ui,sans-serif;overflow-wrap:anywhere}
#bf-ma::backdrop{background:#020d1fab;backdrop-filter:blur(12px)}
#bf-ma [hidden]{display:none!important}
#bf-ma *{box-sizing:border-box;min-width:0}
#bf-ma.wide{width:min(96vw,1050px)}
#bf-ma.import-mode{width:min(95vw,700px)}
#bf-ma.import-mode .columns{grid-template-columns:1fr}
#bf-ma.import-mode :is(.playback,.enqueue){display:none}
#bf-ma.full{width:98vw;max-height:98dvh;padding:12px}
#bf-ma :is(h2,h3,p,fieldset){margin:0;padding:0;border:0}
#bf-ma h2{font-size:clamp(20px,4vw,26px);letter-spacing:-.035em}
#bf-ma h3{font-size:17px}
#bf-ma p,#bf-ma small{display:block;color:#c5d3e9;font-size:14px}
#bf-ma label{display:block;font-size:14px;font-weight:630}
#bf-ma a{color:#ccdaff;text-underline-offset:3px}
#bf-ma :is(input,select,button){font:inherit;font-size:16px;min-height:44px;padding:9px 12px;
  color:inherit;background:#a6bcff11;border:1px solid #c7dbff3d;border-radius:14px}
#bf-ma :is(input,select){width:100%;font-weight:400;user-select:text;-webkit-user-select:text}
#bf-ma label :is(input,select){display:block;margin-top:5px}
#bf-ma option{background:#112337}
#bf-ma input::placeholder{color:#b2c2d7}
#bf-ma :is(#ma-auto-label,#ma-saved-label){display:flex;align-items:center;gap:10px;min-height:44px}
#bf-ma :is(#ma-auto-import,#ma-saved){display:inline-block;width:22px;min-height:22px;height:22px;flex:none;margin:0;padding:0;accent-color:#c4cdff}
#bf-ma button{cursor:pointer;line-height:1.2;font-size:14px;font-weight:650;touch-action:manipulation}
#bf-ma button:is(:hover,:focus-visible):enabled{border-color:#c4d1ff;background-color:#ffffff24}
#bf-ma button:is(.primary,[aria-pressed=true]):enabled{color:#0b1730;background:linear-gradient(#d2ddff,#acbdfa)}
#bf-ma button:disabled{cursor:default;opacity:.55}
#bf-ma :focus-visible{outline:3px solid #c4d1ff;outline-offset:2px}
#bf-ma .line{display:flex;align-items:center;flex-wrap:wrap;gap:8px}
#bf-ma .grow{flex:1 1 110px}
#bf-ma .stack{display:grid;gap:12px}
#bf-ma .pane{width:100%;background:#07182c7a;border-radius:20px;border:1px solid #bed4ff24;padding:14px;align-content:start}
#bf-ma .columns{display:grid;align-items:start;gap:12px;grid-template-columns:minmax(270px,2fr) minmax(0,3fr);margin-top:12px}
#bf-ma .tabs button{flex:1 1 80px;white-space:nowrap;padding-inline:8px}
#bf-ma>.line{margin-bottom:10px}
#bf-ma .rows{max-height:46dvh;overflow:auto;overscroll-behavior:contain;padding:3px;scrollbar-width:thin}
#bf-ma .row{padding:10px 0;border-top:1px solid #bed4ff24;gap:6px}
#bf-ma .row button{padding:8px 10px}
#bf-ma .row[aria-current]{color:#adf6de}
#bf-ma .signal{margin:10px 0;color:#c6e6ff}
#bf-ma .signal:empty{display:none}
#bf-ma .signal.warn{color:#ffd5b7}
#bf-ma .links{margin-top:12px;font-size:14px;justify-content:space-between}
#bf-ma summary{cursor:pointer;font-size:14px;min-height:44px;display:flex;align-items:center}
#bf-ma details p{margin-top:8px}
#bf-ma iframe{display:block;border:0;border-radius:12px;background:#fff;width:100%;height:calc(98dvh - 175px);min-height:260px}
@media(max-width:780px){
  #bf-ma .columns{grid-template-columns:1fr}
  #bf-ma .pane{padding:10px}
  #bf-ma .tabs{display:grid;grid-template-columns:repeat(2,1fr)}
  #bf-ma .rows{max-height:none;overflow:visible}
  #bf-ma .queue{max-height:30dvh;overflow:auto}
  #bf-ma .row .grow{flex-basis:100%}
}
@media(prefers-reduced-motion:reduce){#bf-ma *,#bf-ma button:active:enabled{transform:none;animation:none;transition:none}}
@media(prefers-reduced-transparency:reduce){#bf-ma{background:#102137}#bf-ma::backdrop{background:#071423;backdrop-filter:none}}
</style>
<div class="line"><h2 class="grow" id="bf-ma-title">Music Assistant</h2><button id="ma-close">Close</button></div>
<p class="signal" role="status" aria-live="polite"></p>
<fieldset>
  <div class="stack" id="ma-start">
    <p id="ma-intro">Use your Music Assistant server to browse music, control a player or import playlists and favorite songs into Bluefin.</p>
    <div class="line"><button id="ma-mode" class="grow">Control speakers</button><button id="ma-home" class="grow">Home Assistant</button></div>
    <label>Server address<input type="url" placeholder="https://music.example.org" maxlength="2048" autocomplete="off" autocapitalize="off" spellcheck="false" autofocus></label>
    <div class="pane stack">
      <label id="ma-account">Music Assistant username<input id="ma-username" autocomplete="off" autocapitalize="off" spellcheck="false" maxlength="256"></label>
      <label><span id="ma-secret">Music Assistant password</span><input type="password" autocomplete="off" spellcheck="false" maxlength="4096"></label>
      <p id="ma-method">Use your Music Assistant account only. Your streaming services sign in separately on your server.</p>
      <button id="ma-switch">Use a profile token</button>
      <label id="ma-auto-label" hidden><input type="checkbox" id="ma-auto-import"> Import personal playlists and favorite songs</label>
      <label id="ma-saved-label" hidden><input type="checkbox" id="ma-saved"> Import all library songs as a Saved songs playlist (up to 3,000)</label>
      <p id="ma-auto-hint" hidden>Bluefin matches these collections to your library, saves private playlists and preserves existing playlists. Dynamic and empty collections are skipped. No music is copied.</p>
      <button id="ma-connect" class="primary">Connect</button>
    </div>
    <details class="pane">
      <summary>Set up music services and speakers</summary>
      <p>Already using Music Assistant? Reuse that server. Open Full Music Assistant below, add a music source in Settings and finish sign-in there. After it syncs, return to Bluefin.</p>
      <p>Available services, subscription requirements and approved access vary by provider. Bluefin reads only the collections exposed by your server.</p>
      <p><a href="https://www.music-assistant.io/installation/" target="_blank" rel="noopener noreferrer">Install Music Assistant ↗</a> · <a href="https://www.music-assistant.io/music-providers/jellyfin/" target="_blank" rel="noopener noreferrer">Add Bluefin using Jellyfin ↗</a></p>
    </details>
  </div>
  <div id="ma-direct" hidden>
    <div class="line"><p class="grow" id="ma-user"></p><button id="ma-disconnect">Disconnect</button></div>
    <div class="columns">
      <section class="stack pane playback" aria-label="Playback">
        <div class="line"><h3 class="grow">Player</h3><button id="ma-reload">Refresh players</button></div>
        <select aria-label="Player"></select>
        <p id="ma-playing"></p>
        <div class="line" id="ma-controls"></div>
        <div class="line"><h3 class="grow" id="ma-queue">Queue</h3><button id="ma-refresh">Refresh queue</button></div>
        <div class="rows queue" aria-labelledby="ma-queue" role="list"></div>
      </section>
      <section class="stack pane" aria-label="Library">
        <div class="line tabs" role="group" aria-label="Library type"></div>
        <form class="line" autocomplete="off">
          <input type="search" class="grow" aria-label="Search library" placeholder="Search library" maxlength="512">
          <button type="submit">Search</button>
        </form>
        <div class="line"><h3 class="grow" id="ma-list" tabindex="-1"></h3><button id="ma-back">Back to library</button><button id="ma-refresh-library">Refresh</button></div>
        <p id="ma-collection-hint" hidden>Favorites from services synced to this Music Assistant profile become a Bluefin playlist. Up to 3,000 songs; review matches before saving.</p>
        <div id="ma-import" class="stack" hidden>
          <label>Save as<input type="text" maxlength="200" autocomplete="off"></label>
          <p>Bluefin matches song titles and artists to your own library. Review matches before saving a playlist. Only song metadata is imported; no audio is copied.</p>
          <button class="primary">Match in Bluefin</button>
        </div>
        <div class="rows library" aria-labelledby="ma-list" role="list"></div>
        <div class="line"><button id="ma-prev">Previous page</button><button id="ma-next">Next page</button></div>
      </section>
    </div>
  </div>
  <div id="ma-app" hidden class="stack">
    <div class="line"><strong class="grow" dir="ltr"></strong><button>Back to Bluefin controls</button></div>
    <p>Sign in directly with Music Assistant. If the panel stays blank or sign-in is blocked, check HTTPS and frame permissions or open your server separately.</p>
    <div id="ma-frame"></div>
  </div>
  <div class="line links">
    <a href="https://www.music-assistant.io/settings/profile/" target="_blank" rel="noopener noreferrer">Token guide ↗</a>
    <a href="https://www.music-assistant.io/music-providers/" target="_blank" rel="noopener noreferrer">Source setup ↗</a>
    <a id="ma-link" target="_blank" rel="noopener noreferrer" hidden>Open server separately ↗</a>
  </div>
  <div id="ma-full" class="stack" style="margin-top:12px">
    <button>Full Music Assistant</button>
    <p>Open the server’s own app here to set up providers. It manages its own sign-in and browser storage.</p>
  </div>
</fieldset>`

function element(tag, text, className) {
  const node = document.createElement(tag)
  if (text) node.textContent = text
  if (className) node.className = className
  return node
}

function button(label, click, item) {
  const node = element('button', label)
  node.type = 'button'
  node.onclick = click
  if (item) node.setAttribute('aria-label', label + ' · ' + item)
  return node
}

function row(title, detail) {
  const entry = element('div', '', 'row line')
  entry.setAttribute('role', 'listitem')
  const name = element('div', title, 'grow')
  if (detail) name.append(element('small', detail))
  entry.append(name)
  return entry
}

let dismiss
export function closeMusicAssistant() { dismiss?.() }

export async function openMusicAssistant(mode = 'browse') {
  if (dismiss) return
  let importing = mode === 'import'
  const box = element('dialog')
  box.id = 'bf-ma'
  box.setAttribute('aria-labelledby', 'bf-ma-title')
  box.innerHTML = template
  const get = selector => box.querySelector(selector)
  const address = get('[type=url]'), password = get('[type=password]'), status = get('[role=status]')
  const username = get('#ma-username')
  let home, tokenMode = false
  const resetLogin = () => { username.value = password.value = '' }
  get('#ma-switch').onclick = () => {
    resetLogin()
    tokenMode = !tokenMode
    get('#ma-account').hidden = tokenMode
    get('#ma-secret').textContent = tokenMode ? 'Profile token' : 'Music Assistant password'
    get('#ma-switch').textContent = tokenMode ? 'Use username and password' : 'Use a profile token'
    get('#ma-method').textContent = tokenMode ? 'Create a token in Music Assistant → Settings → Profile. It stays in this panel.'
      : 'Use your Music Assistant account only. Your streaming services sign in separately on your server.'
    ;(tokenMode ? password : username).focus()
  }
  get('#ma-home').onclick = () => run('Opening Home Assistant…', async () => {
    resetLogin()
    home = await import('./home-assistant.js')
    if (!done && box.open) await home.openHomeAssistant()
  })
  const select = get('select'), search = get('[type=search]'), library = get('.library')
  const queue = get('.queue'), controls = get('#ma-controls'), link = get('#ma-link')
  const app = get('#ma-app'), direct = get('#ma-direct'), start = get('#ma-start')
  const fieldset = get('fieldset'), saveAs = get('[type=text]')
  const panelClass = connected => importing ? 'import-mode' : connected ? 'wide' : ''
  get('#ma-auto-import').checked = true
  function update() {
    box.className = panelClass(false)
    get('#ma-auto-label').hidden = get('#ma-saved-label').hidden = get('#ma-auto-hint').hidden = !importing
    get('#bf-ma-title').textContent = importing ? 'Import from Music Assistant' : 'Music Assistant'
    get('#ma-intro').textContent = importing
      ? 'Use the Music Assistant server you already have. Home Assistant can check for an existing connection.'
      : 'Browse music and control your speakers. Music Assistant works on its own or with Home Assistant.'
    get('#ma-mode').textContent = importing ? 'Control speakers' : 'Import music'
    get('#ma-connect').textContent = importing && (get('#ma-auto-import').checked || get('#ma-saved').checked)
      ? 'Connect and import' : 'Connect'
  }
  get('#ma-auto-import').onchange = get('#ma-saved').onchange = update
  get('#ma-mode').onclick = () => { importing = !importing; update() }
  update()
  let client, player, active, view, busy = false, done = false
  let finish
  const result = new Promise(resolve => { finish = resolve })

  function clear() {
    client?.close()
    client = player = active = view = undefined
    select.onchange = null
    resetLogin()
    search.value = saveAs.value = ''
    for (const node of [select, library, controls, queue, get('.tabs'), get('#ma-frame'),
      get('#ma-list'), get('#ma-user'), get('#ma-playing')]) node.replaceChildren()
    direct.hidden = app.hidden = get('#ma-import').hidden = true
    start.hidden = get('#ma-full').hidden = false
    box.className = panelClass(false)
  }
  function close(text) {
    if (done) return
    done = true
    home?.closeHomeAssistant()
    clear()
    window.removeEventListener('pagehide', cancel)
    if (box.open) box.close()
    box.remove()
    dismiss = undefined
    finish(text)
  }
  function cancel() { close() }
  dismiss = cancel
  window.addEventListener('pagehide', cancel)
  box.onclose = box.oncancel = get('#ma-close').onclick = cancel
  for (const type of ['keydown','keyup','keypress','pointerdown','pointerup','click','wheel','input','paste'])
    box.addEventListener(type, e => e.stopPropagation())

  function message(text, warning = false) {
    status.textContent = text
    status.classList.toggle('warn', warning)
    if (warning) status.scrollIntoView({block:'nearest'})
  }

  // One task at a time. Close stays enabled, aborts the active fetch and
  // invalidates every continuation, including a late import or frame action.
  async function run(label, action) {
    if (busy || done || !box.open) return
    const focused = document.activeElement, previous = view
    busy = fieldset.disabled = true
    fieldset.setAttribute('aria-busy','true')
    message(label)
    try {
      const notice = await action()
      if (!done) message(notice || '')
    } catch (error) {
      if (done) return
      if (error instanceof Reconnect || direct.hidden) clear()
      message(error instanceof Problem ? error.message : invalid, true)
    } finally {
      busy = fieldset.disabled = false
      fieldset.removeAttribute('aria-busy')
      if (!done && document.activeElement !== get('#ma-close')) {
        if (!app.hidden) get('#ma-app button').focus()
        else if (!direct.hidden && !previous) get(importing ? '#ma-list' : '#ma-reload').focus()
        else if (!direct.hidden && view !== previous) get('#ma-list').focus()
        else if (!start.hidden && previous) password.focus()
        else focused?.focus({preventScroll:true})
      }
    }
  }

  function destination() {
    let base
    try { base = endpoint(address.value) } catch {}
    link.hidden = !base
    if (base) link.href = base
    else link.removeAttribute('href')
    get('#ma-full button').textContent = base ? 'Full Music Assistant · ' + new URL(base).host : 'Full Music Assistant'
  }
  address.oninput = () => { resetLogin(); destination() }
  get('#ma-full button').onclick = () => run('', () => {
    const base = client?.base || endpoint(address.value)
    resetLogin()
    const frame = document.createElement('iframe')
    frame.title = 'Full Music Assistant'
    frame.referrerPolicy = 'no-referrer'
    // The cross-origin app needs its own origin for storage and API calls.
    // No Bluefin tokens, postMessage bridge, popups, device grants or top navigation.
    frame.setAttribute('sandbox', 'allow-scripts allow-forms allow-same-origin')
    frame.src = base
    get('#ma-app strong').textContent = new URL(base).origin
    start.hidden = direct.hidden = get('#ma-full').hidden = true
    app.hidden = false
    box.className = 'full'
    get('#ma-frame').replaceChildren(frame)
  })
  get('#ma-app button').onclick = () => {
    get('#ma-frame').replaceChildren()
    if (client?.closed) {
      clear()
      message('The player connection ended. Reconnect to continue.', true)
      return
    }
    app.hidden = true
    get('#ma-full').hidden = false
    direct.hidden = !client
    start.hidden = !!client
    box.className = panelClass(!!client)
    get('#ma-full button').focus()
  }
  get('#ma-disconnect').onclick = () => { clear(); message('Disconnected.'); address.focus() }

  function resetQueue(hint) {
    active = undefined
    controls.replaceChildren()
    queue.replaceChildren()
    get('#ma-playing').textContent = hint
    get('#ma-queue').textContent = 'Queue'
    get('#ma-refresh').disabled = !player
    for (const action of library.querySelectorAll('.enqueue')) action.disabled = true
  }

  async function loadPlayers() {
    player = undefined
    select.disabled = true
    select.replaceChildren(new Option('Choose a player', ''))
    resetQueue('Choose a player to control playback.')
    get('#ma-reload').hidden = !client.has('players')
    if (!['players','active','items'].every(key => client.has(key))) {
      resetQueue('Player or queue access is unavailable for this connection.')
      return
    }
    const available = players(await client.call('players', {return_unavailable:false, return_disabled:false}))
    if (done) return
    for (const [index, entry] of available.entries()) select.add(new Option(entry.name, String(index)))
    select.disabled = !available.length
    if (!available.length) resetQueue('No available players. Check your player settings in Music Assistant.')
    select.onchange = () => run('Reading queue…', async () => {
      player = available[select.selectedIndex - 1]
      if (player) await refreshQueue()
      else resetQueue('Choose a player to control playback.')
    })
  }

  async function currentQueue() {
    const state = await client.call('active', {player_id:player.key})
    if (state === null) return {key:null}
    check(state?.available !== false, 'This queue is unavailable. Refresh players.')
    return {key:id(state?.queue_id), name:metadata(state.display_name, 200),
      current:state.current_item && id(state.current_item.queue_item_id),
      title:metadata(state.current_item?.name), state:metadata(state.state, 40), count:state.items}
  }

  async function refreshQueue() {
    resetQueue('Refresh the queue to enable playback.')
    const state = await currentQueue()
    if (done) return
    const entries = state.key
      ? list(await client.call('items', {queue_id:state.key, limit:50, offset:0}), 50) : []
    if (done) return
    const seen = new Set()
    const rows = entries.map(item => {
      const key = id(item?.queue_item_id)
      check(!seen.has(key) && (item.queue_id == null || item.queue_id === state.key))
      seen.add(key)
      const entry = row(metadata(item.name) || 'Queued item', key === state.current ? 'Current' : '')
      if (key === state.current) entry.setAttribute('aria-current','true')
      return entry
    })
    queue.replaceChildren(...rows)
    get('#ma-playing').textContent = [state.name || player.name, state.state || 'Idle',
      state.title || (!rows.length ? 'Queue empty' : '')].filter(Boolean).join(' · ')
    get('#ma-queue').textContent = state.count > 50 ? 'Queue · first 50' : 'Queue · ' + rows.length
    active = state
    for (const [key, label] of Object.entries(transport)) {
      if (active.key && client.has(key))
        controls.append(button(label, () => mutate(key)))
    }
    for (const action of library.querySelectorAll('.enqueue')) action.disabled = false
  }

  function mutate(key, media, option) {
    if (!player || !active) return
    const target = active.key
    run('Checking player…', async () => {
      resetQueue('Refresh the queue to enable playback.')
      await client.verify()
      const latest = await currentQueue()
      if (done) return
      check(latest.key === target, 'The player changed queues. Refresh the queue to continue.')
      const args = media ? {queue_id:player.key, media, option} : {queue_id:target}
      try {
        // A lost socket response does not mean the command was lost. Never retry.
        check(await client.call(key, args) === null)
      } catch (error) {
        if (error instanceof Reconnect) throw new Reconnect('Reconnect to Music Assistant. ' + uncertain)
        if (error.message === denied) throw error
        throw new Problem(uncertain)
      }
      if (done) return
      try { await refreshQueue() } catch (error) {
        if (error instanceof Reconnect) throw error
        throw new Problem('Command sent. Refresh the queue to check playback.')
      }
      return option === 'add' ? 'Added to queue.' : 'Playback command sent.'
    })
  }
  get('#ma-refresh').onclick = () => run('Reading queue…', refreshQueue)
  get('#ma-reload').onclick = () => run('Finding players…', loadPlayers)

  function renderEntry(item, kind, detail) {
    const source = libraryItem(item, kind)
    // Playlist details can include metadata from a provider, or non-song
    // entries. Only canonical library URIs ever become playback actions.
    if (!source && !detail) return
    const title = source?.title || metadata(item?.name) || 'Unavailable entry'
    const artists = Array.isArray(item?.artists)
      ? item.artists.slice(0, 8).map(a => metadata(a?.name, 200)).filter(Boolean).join(', ') : ''
    const info = [artists, metadata(item?.version, 200), metadata(item?.album?.name, 300)]
    if (source && !source.playable) info.push('Unavailable')
    const entry = row(title, info.filter(Boolean).join(' · '))
    if (!source) return entry
    if (client.has(kind + 'Tracks')) {
      entry.append(button('View tracks', () => show({kind, offset:0, parent:source, previous:view}), title))
    }
    if (!importing && source.playable && client.has('enqueue') && ['players','active','items'].every(k => client.has(k))) {
      for (const [label, mode] of [['Play','play'], ['Add','add']]) {
        const action = button(label, () => mutate('enqueue', source.uri, mode), title)
        action.disabled = !active
        action.className = 'enqueue'
        entry.append(action)
      }
    }
    return entry
  }

  async function browse(next) {
    const {kind, offset, parent, query} = next
    const rows = list(await client.browse(kind, offset, parent, query), pageSize)
    if (done) return
    const favorites = kind === 'favorites'
    const entries = rows.map(item => renderEntry(item, parent || favorites ? 'track' : kind, !!parent)).filter(Boolean)
    view = next
    const heading = get('#ma-list')
    heading.textContent = parent?.title || (query ? 'Results for “' + query + '”' : favorites ? favoritesLabel : sections[kind])
    for (const tab of get('.tabs').children) tab.setAttribute('aria-pressed', String(tab.dataset.kind === kind))
    get('form').hidden = favorites || !client.has('search')
    get('#ma-collection-hint').hidden = !favorites
    get('#ma-back').hidden = !(parent || query)
    get('#ma-prev').hidden = !offset
    get('#ma-next').hidden = !!query || rows.length < pageSize || offset >= 100000
    get('#ma-import').hidden = !favorites && (parent?.kind !== 'playlist' || parent.dynamic)
    if (!get('#ma-import').hidden && offset === 0) saveAs.value = favorites ? favoritesLabel : parent.title
    search.value = query || ''
    library.replaceChildren(...entries)
    if (!entries.length) library.append(row(favorites ? 'No favorite songs yet.' : 'No matching library items.',
      favorites ? 'Finish syncing your music sources in Music Assistant, then Refresh.' : ''))
    get('#ma-import button').disabled = favorites && !rows.length && !offset
    library.scrollTop = 0
    if (parent?.dynamic) return 'Dynamic playlists change continuously. Choose a fixed playlist to import.'
  }
  function show(next) {
    run('Reading library…', () => browse(next))
  }
  get('#ma-prev').onclick = () => show({...view, offset:view.offset - pageSize})
  get('#ma-next').onclick = () => show({...view, offset:view.offset + pageSize})
  get('#ma-back').onclick = () => show(view.previous || {kind:view.kind, offset:0})
  get('#ma-refresh-library').onclick = () => show({...view, offset:0})
  get('form').onsubmit = event => {
    event.preventDefault()
    show({kind:view.kind, offset:0, query:search.value.trim()})
  }
  get('#ma-import button').onclick = () => run('Reading complete collection…', async () => {
    const parent = view.kind === 'favorites' ? {kind:'favorites'} : view.parent
    check(parent?.kind === 'favorites' || (parent?.kind === 'playlist' && !parent.dynamic))
    const name = saveAs.value.trim()
    await client.verify()
    if (done) return
    const revision = client.libraryRevision
    const rows = await client.importRows(parent)
    if (done) return
    await client.verify()
    check(revision === client.libraryRevision, changed)
    if (!done && box.open) close(playlistText(name, rows))
  })

  get('#ma-connect').onclick = () => run('Verifying server and profile…', async () => {
    const account = tokenMode ? '' : username.value.trim()
    check(tokenMode || account, 'Enter your Music Assistant username.')
    client = new Connection(endpoint(address.value), tokenMode ? password.value.trim() : password.value, reason => {
      if (done || !app.hidden) return
      clear()
      message(reason, true)
    }, account)
    resetLogin()
    await client.connect()
    if (done) return
    const playlists=get('#ma-auto-import').checked, saved=get('#ma-saved').checked
    if (importing && (playlists || saved)) {
      message('Reading and verifying your selected collections…')
      const imports=await importCollections(client,{playlists,saved})
      if(!done && box.open) close(imports)
      return
    }
    start.hidden = true
    direct.hidden = false
    box.className = panelClass(true)
    get('#ma-user').textContent = client.label + ' · ' + new URL(client.base).host
    const kinds = (importing ? ['playlist','favorites'] : [...Object.keys(sections),'favorites']).filter(kind => client.has(kind))
    get('.tabs').replaceChildren(...kinds.map(kind => {
      const tab = button(kind === 'favorites' ? favoritesLabel : sections[kind], () => show({kind, offset:0}))
      tab.dataset.kind = kind
      return tab
    }))
    get('form').hidden = !client.has('search')
    get('#ma-back').hidden = get('#ma-next').hidden = get('#ma-prev').hidden = true
    view = {kind:kinds[0] || 'track', offset:0}
    get('#ma-list').textContent = kinds.length ? 'Choose a library section' : 'Library unavailable'
    let warning
    try { if (!importing) await loadPlayers() } catch (error) {
      if (error instanceof Reconnect || done) throw error
      warning = error
    }
    if (done) return
    if (kinds.length) await browse(view)
    if (warning) throw warning
  })
  password.onkeydown = event => {
    if (event.key === 'Enter' && !event.isComposing && !event.repeat) get('#ma-connect').click()
  }
  document.body.append(box)
  try { box.showModal() } catch (error) { cancel(); throw error }
  return result
}
