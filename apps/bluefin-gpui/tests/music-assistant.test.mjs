import {test} from 'node:test'
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'

const source = readFileSync(new URL('../music-assistant.js', import.meta.url), 'utf8')
// Exercise the private wire helpers without adding API surface to the wasm module.
const internals = source + '\nexport {Connection, endpoint, players, libraryItem, playlistText, importCollections}'
const {Connection, endpoint, players, libraryItem, playlistText, importCollections} =
  await import('data:text/javascript;base64,' + Buffer.from(internals).toString('base64'))
const base = 'https://music.example.test/prefix/'
const fixture = 'fixture-profile'
const wsURL = 'wss://music.example.test/prefix/ws'
const info = {server_id:'server-one', server_version:'2.10.8', schema_version:65,
  min_supported_schema_version:28, onboard_done:true, internal_url:'https://omit.invalid'}
const modern = {...info, server_version:'2.11.2', schema_version:133}
const scopes = ['library.read','players.read','queues.read','queues.control']
const user = {user_id:'listener', username:'Listener', enabled:true, role:'user', preferences:{secret:'omit'}}
const track = {item_id:'17', provider:'library', uri:'library://track/17', media_type:'track',
  name:'First fixture', artists:[{name:'Test artist'}], album:{name:'Studio'}, duration:120.125,
  metadata:{explicit:false, images:[{path:'https://omit.invalid/image'}]}, provider_mappings:[{available:true, url:'omit'}]}
const playlist = {item_id:'42', provider:'library', uri:'library://playlist/42', media_type:'playlist',
  name:'Ordered fixtures', is_dynamic:false, available:true}
const second = {...track, name:'Second fixture', version:'Alternate', provider:'synthetic', uri:'synthetic://track/1'}
const songs = [track, second, {media_type:'podcast_episode', name:'Omitted'}, track]
const speaker = {player_id:'speaker-one', name:'Studio', enabled:true, available:true}
const privatePlayers = ['private','hide_in_ui','synced_to','active_group'].map(flag => ({...speaker, [flag]:true}))
test('only user-entered, separate HTTPS hosts and plain prefixes qualify', async t => {
  t.after(() => { delete globalThis.location })
  globalThis.location = new URL('https://bluefin.example.test')
  assert.equal(endpoint(' ' + base.slice(0,-1) + ' '), base)
  for (const bad of ['http://music.example.test','//music.example.test','javascript:alert(1)',
    'https://user:password@music.example.test','https://music.example.test/?secret','https://music.example.test/#',
    'https://music.example.test/%2e%2e/', 'https://music.example.test/../','https://music.example.test\\suffix',
    'https://bluefin.example.test.:3000/', 'https://bluefin.mov', 'https://app.bluefin.mov']) {
    assert.throws(() => endpoint(bad))
  }
  assert.doesNotMatch(source, /\b(localStorage|sessionStorage|indexedDB|sendBeacon|XMLHttpRequest|console|window\.open)\b/)
  assert.deepEqual(Object.keys(await import('data:text/javascript;base64,' + Buffer.from(source).toString('base64'))),
    ['closeMusicAssistant','openMusicAssistant'])
})

function socketFixture(t, options = {}) {
  const requests = [], sent = [], sockets = []
  const original = globalThis.WebSocket
  t.after(() => { globalThis.WebSocket = original })
  t.mock.method(globalThis, 'fetch', async (url, init) => {
    requests.push({url,init})
    return Response.json(options.info || info)
  })
  globalThis.WebSocket = class {
    constructor(url) {
      this.url = url
      sockets.push(this)
      queueMicrotask(() => this.deliver(options.hello || options.info || info))
    }
    close() { this.closed = true }
    deliver(packet) { this.onmessage?.({data:JSON.stringify(packet)}) }
    send(text) {
      const frame = JSON.parse(text)
      sent.push(frame)
      const {command,message_id} = frame
      const reply = result => this.deliver({message_id,result,partial:false})
      queueMicrotask(() => {
        this.deliver({event:'queue_updated',object_id:'other',data:{token:'omit'}})
        this.deliver({message_id:'obsolete',result:{token:'omit'}})
        if (options.respond?.(frame,this,reply)) return
        if (command === 'auth') reply({authenticated:true,user})
        else if (command === 'info') reply(options.info || info)
        else if (command === 'auth/me') reply(options.me || user)
        else if (command === 'auth/scopes') reply({user:options.scopes || scopes})
        else if (command === 'music/search') reply({tracks:[track]})
        else reply([])
      })
    }
  }
  return {requests,sent,sockets,client:new Connection(base,fixture)}
}

test('HTTPS identity and WSS greeting must agree before one profile token is sent', async t => {
  const options = {hello:{...info,server_id:'other'}}
  const {requests,sent,sockets,client} = socketFixture(t,options)
  await assert.rejects(client.connect(), /different/)
  client.close()
  assert.equal(sent.length,0)
  assert(sockets[0].closed)
  options.info = {...info,schema_version:1}
  await assert.rejects(new Connection(base,fixture).connect(), /compatible/)
  options.info = {...info,min_supported_schema_version:500}
  await assert.rejects(new Connection(base,fixture).connect(), /compatible/)
  assert.equal(sockets.length,1)
  assert.equal(requests.length,3)
  assert.throws(() => new Connection(base,'bad\ntoken'))
})

test('all account commands stay on one authenticated connection with role-limited capabilities', async t => {
  const options = {}
  const {requests,sent,sockets,client} = socketFixture(t,options)
  await client.connect()
  assert.equal(client.token,'')
  assert.equal(sockets[0].url,wsURL)
  assert.equal(requests.length,1)
  const {url,init} = requests[0]
  assert.equal(url,base + 'info')
  assert.equal(init.credentials,'omit')
  assert.equal(init.redirect,'error')
  assert.equal(init.mode,'cors')
  assert.equal(init.cache,'no-store')
  assert.equal(init.referrerPolicy,'no-referrer')
  assert.equal(init.headers,undefined)
  assert.deepEqual(sent.map(frame => frame.command),['auth','info','auth/me','auth/scopes'])
  assert.deepEqual(sent[0].args,{token:fixture})
  assert.deepEqual(await client.browse('track',0,null,'First'),[track])
  assert.deepEqual(sent.at(-1).args,{search_query:'First',media_types:['track'],limit:25,providers:['library']})
  await client.browse('album',0,{kind:'album',itemId:'9'})
  assert.deepEqual(sent.at(-1).args,{item_id:'9',provider_instance_id_or_domain:'library',in_library_only:true})
  await assert.rejects(client.call('players',{user:'other'}))
  await assert.rejects(client.call('auth/logout',{}))
  assert.equal(new Set(sent.map(f => f.message_id)).size,sent.length)
  assert(!sent.slice(1).some(f => 'user' in f.args || JSON.stringify(f).includes(fixture)))
  options.scopes = ['library.read']
  await assert.rejects(client.verify(), /permissions changed/)
  client.close()
  const restricted = new Connection(base,fixture)
  await restricted.connect()
  assert(restricted.has('track'))
  assert(!restricted.has('players'))
  assert(!restricted.has('enqueue'))
  await assert.rejects(restricted.call('pause',{queue_id:'other'}))
  restricted.close()
})

test('disabled or changed subjects, failed auth and permissions cannot expose diagnostics', async t => {
  const options = {me:{...user, enabled:false}}
  socketFixture(t, options)
  for (const me of [{...user, enabled:false},{...user,user_id:'different'}]) {
    options.me = me
    const client = new Connection(base,fixture)
    await assert.rejects(client.connect(), /profile/)
    client.close()
  }
  options.me = user
  let failure = 'auth'
  options.respond = ({command,message_id},socket) => {
    if (command !== failure) return
    socket.deliver({message_id,error_code:command === 'auth' ? 23 : 22,details:'private diagnostics'})
    return true
  }
  await assert.rejects(new Connection(base,fixture).connect(), /profile token/)
  failure = 'players/all'
  const client = new Connection(base,fixture)
  await client.connect()
  await assert.rejects(client.call('players',{return_unavailable:false,return_disabled:false}),
    error => /denied/.test(error.message) && !error.message.includes('private'))
  client.close()
})

test('schema 65 streams 500-item chunks, ignores unrelated events, and requires a final result', async t => {
  const parent = {kind:'playlist', itemId:'42'}
  const first = Array(500).fill(track)
  const options = {respond({command,message_id},socket,reply) {
    if (command !== 'music/playlists/playlist_tracks') return
    socket.deliver({message_id,result:first,partial:true})
    socket.deliver({event:'queue_updated',data:[]})
    reply([second,track])
    return true
  }}
  const {client,sent,sockets} = socketFixture(t,options)
  await client.connect()
  assert.deepEqual(await client.importRows(parent),[...first,second,track])
  assert.deepEqual(sent.at(-1).args,{item_id:'42',provider_instance_id_or_domain:'library'})
  const started = Promise.withResolvers()
  options.respond = ({message_id},socket) => {
    socket.deliver({message_id,result:first,partial:true})
    started.resolve()
    return true
  }
  const delayed = client.importRows(parent)
  await started.promise
  const old = sockets[0].onmessage
  client.close()
  old({data:JSON.stringify({message_id:sent.at(-1).message_id,result:[second]})})
  await assert.rejects(delayed)
  assert(sockets[0].closed)
  await assert.rejects(client.verify())
})

test('schema 133 sends bounded detail pages and rejects oversized or malformed socket replies', async t => {
  const options = {info:modern}
  const {client,sent} = socketFixture(t,options)
  await client.connect()
  const parent = {kind:'playlist',itemId:'42'}
  options.respond = ({args},socket,reply) => {
    reply(songs.slice(args.offset,args.offset+2))
    return true
  }
  assert.deepEqual(await client.importRows(parent), songs)
  assert.deepEqual(sent.slice(-3).map(f => f.args),[0,2,4].map(offset =>
    ({item_id:'42',provider_instance_id_or_domain:'library',limit:500,offset})))
  let count = 3000
  options.respond = ({args},socket,reply) => {
    reply(Array(Math.min(args.limit,count - args.offset)).fill(track))
    return true
  }
  assert.equal((await client.importRows(parent)).length,3000)
  assert.equal(sent.at(-1).args.offset,3000)
  assert.equal(sent.at(-1).args.limit,1)
  count++
  await assert.rejects(client.importRows(parent),/3,000/)
  client.close()
  for (const part of [{result:Array(3001).fill(track),partial:true},{result:'x',partial:true},
    {result:'x'.repeat(8*1024*1024)}]) {
    options.respond = ({command,message_id},socket) => {
      if (command !== 'music/playlists/playlist_tracks') return
      socket.deliver({message_id,...part})
      return true
    }
    const next = new Connection(base,fixture)
    await next.connect()
    await assert.rejects(next.importRows(parent))
    assert.equal(next.socket.closed,true)
  }
})

test('stalled WS command expires after 15 seconds without replay', async t => {
  const {client,sent,sockets} = socketFixture(t)
  await client.connect()
  let timeout, delay
  t.mock.method(globalThis,'setTimeout',(callback,ms) => { timeout = callback; delay = ms })
  const request = client.call('pause',{queue_id:'selected'})
  assert.equal(delay,15000)
  timeout()
  await assert.rejects(request,/network/)
  assert(sockets[0].closed)
  assert.equal(sent.filter(f => f.command === 'player_queues/pause').length,1)
})

for (const server of [info, modern]) test('complete favorite snapshot with short pages on schema ' + server.schema_version, async t => {
  const favorites = Array.from({length:5}, (_, i) => ({...track, favorite:true,
    item_id:String(i + 1), uri:'library://track/' + (i + 1), name:'Favorite ' + (i + 1)}))
  const options = {info:server, respond({command,args},socket,reply) {
    if (command !== 'music/tracks/library_items') return
    assert.equal(args.favorite,true)
    assert.equal(args.order_by,'sort_name')
    assert(!('user' in args))
    reply(favorites.slice(args.offset,args.offset + Math.min(args.limit,2)))
    return true
  }}
  const {client,sent} = socketFixture(t,options)
  await client.connect()
  assert.deepEqual(await client.importRows({kind:'favorites'}), favorites)
  assert.deepEqual(sent.filter(f => f.command === 'music/tracks/library_items').map(f => f.args.offset),[0,2,4,5])
  assert.deepEqual(await client.browse('favorites',0),favorites.slice(0,2))
  const text = playlistText('Favorites',favorites)
  assert.doesNotMatch(text,/favorite|provider|uri|item_id|omit|token/)
  assert.equal(JSON.parse(text).tracks.length,5)
  client.close()
})

test('favorites reject incomplete, changed and over-limit snapshots without returning partial data', async t => {
  let behavior = 'duplicate'
  const favorite = {...track, favorite:true}
  const options = {respond({command,args},socket,reply) {
    if (command !== 'music/tracks/library_items') return
    if (behavior === 'duplicate') reply([favorite])
    else if (behavior === 'not-favorite') reply([{...favorite,favorite:false}])
    else if (behavior === 'not-library') reply([{...favorite,provider:'other'}])
    else if (behavior === 'changed') {
      socket.deliver({event:'favorite_updated',object_id:track.uri,data:{token:'omit'}})
      reply([favorite])
    } else if (behavior === 'empty') reply([])
    else if (behavior === 'limit') reply(Array.from({length:args.limit}, (_, i) => ({...favorite,
      item_id:String(args.offset + i + 1),uri:'library://track/' + (args.offset + i + 1)})))
    else if (behavior === 'cancel') socket.close()
    return true
  }}
  const {client} = socketFixture(t,options)
  await client.connect()
  for (const mode of ['duplicate','not-favorite','not-library','changed','limit']) {
    behavior = mode
    await assert.rejects(client.importRows({kind:'favorites'}),mode === 'limit' ? /3,000/ : undefined)
  }
  behavior = 'empty'
  assert.deepEqual(await client.importRows({kind:'favorites'}),[])
  assert.throws(() => playlistText('Favorites',[]),/no songs/)
  behavior = 'cancel'
  const pending = client.importRows({kind:'favorites'})
  client.close()
  await assert.rejects(pending)
})

test('private, grouped child, disabled and broad player targets and untrusted playback locators are excluded', () => {
  assert.deepEqual(players([speaker, ...privatePlayers, {...speaker,enabled:false}, {...speaker,available:false}]),
    [{key:'speaker-one',name:'Studio'}])
  for (const player_id of ['all','*','ALL','https://player','a,b','../target','x\n']) {
    assert.throws(() => players([{...speaker,player_id}]))
  }
  assert.throws(() => players([speaker,speaker]))
  assert.throws(() => players(Array(201).fill(speaker)))
  assert(libraryItem(track,'track').playable)
  assert(!libraryItem({...track,available:false},'track').playable)
  assert(!libraryItem({...track,is_playable:false},'track').playable)
  assert(!libraryItem(second,'track'))
  for (const uri of ['https://omit.invalid','library://album/17','library://track/18','library://track/17?token']) {
    assert(!libraryItem({...track,uri},'track'))
  }
})

test('strict metadata preserves repeats and versions, counts skipped entries, rejects locators and excess size', () => {
  const text = playlistText(playlist.name, songs)
  const first = {title:track.name, artists:['Test artist'], album:'Studio', durationMs:120125, explicit:false}
  assert.deepEqual(JSON.parse(text), {name:playlist.name, tracks:[first, {...first,title:second.name,version:'Alternate'},first],skipped:1})
  assert.doesNotMatch(text,/provider|omit|uri|item_id|library|synthetic/)
  for (const name of ['','界'.repeat(90),'n'.repeat(201),'data:secret','../file']) {
    assert.throws(() => playlistText(name, songs))
  }
  for (const name of ['https://omit.invalid','a\\b','spotify:track:id','./private','a\u0000b','\uD800']) {
    assert.throws(() => playlistText('List',[{...track,name}]))
  }
  const code = ['isrc','gb-abc-12-34567']
  const coded = {...track, external_ids:[code,['provider','omit']]}
  assert.deepEqual(JSON.parse(playlistText('List',[coded])).tracks,[{...first,isrc:'GBABC1234567'}])
  for (const invalid of [{external_ids:[code,code]}, {external_ids:[['isrc','invalid']]}, {duration:-1}]) {
    assert.throws(() => playlistText('List',[{...track,...invalid}]))
  }
  assert.throws(() => playlistText('List',[{...track,artists:[{name:'One two'},{name:'ONE  TWO'}]}]))
  assert.throws(() => playlistText('List',Array(3001).fill(track)))
  assert.throws(() => playlistText('List',Array(1000).fill({...track,name:'x'.repeat(1024)})))
})

// Like the other GPUI browser fixtures, use Playwright with a fresh intercepted
// origin. Run with BLUEFIN_MA_BROWSER=chromium (or webkit) and node --test.
const engine = process.env.BLUEFIN_MA_BROWSER
if (engine) test('dialog, library, remote playback, import and isolated server app in ' + engine, {timeout:90000}, async t => {
  const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:375,height:748},reducedMotion:'reduce'})
  page.setDefaultTimeout(4500)
  const origin = 'https://bluefin.example.test'
  const requests = [], commandsSent = [], unexpected = [], errors = []
  let failure = '', pending, started, authCount = 0
  page.on('pageerror', error => errors.push(error.message))
  await page.route('**/*', async route => {
    const request = route.request(), url = request.url()
    if (url === origin + '/') return route.fulfill({contentType:'text/html', body:
      '<meta name="viewport" content="width=device-width,initial-scale=1"><canvas></canvas>'})
    if (url === origin + '/home-assistant.js') return route.fulfill({contentType:'text/javascript',
      body:readFileSync(new URL('../home-assistant.js',import.meta.url),'utf8')})
    if (url === origin + '/adapter.js') return route.fulfill({contentType:'text/javascript',body:source})
    if (!url.startsWith(base)) {
      if (!url.startsWith(origin + '/') || !/\.(woff2|png)$/.test(url)) unexpected.push(url)
      return route.abort()
    }
    const path = url.slice(base.length)
    const headers = {'Access-Control-Allow-Origin':origin}
    requests.push({path, headers:request.headers()})
    if (!path) {
      const csp = failure === 'frame' ? {'Content-Security-Policy':"frame-ancestors 'none'"} : {}
      return route.fulfill({contentType:'text/html',headers:csp,body:'<h1>Server sign-in</h1>'})
    }
    if (failure === 'network') return route.abort()
    if (path === 'info' && request.method() === 'GET') return route.fulfill({json:info,headers})
    unexpected.push(path)
    return route.abort()
  })
  await page.routeWebSocket('**/*', socket => {
    if (socket.url() !== wsURL) { unexpected.push('wrong WS destination'); return socket.close() }
    let details = 0
    socket.onMessage(async text => {
      const {command,args,message_id} = JSON.parse(text)
      const send = (result,partial = false) => socket.send(JSON.stringify({message_id,result,partial}))
      const reject = error_code => socket.send(JSON.stringify({message_id,error_code,details:'omit'}))
      if (command === 'auth/login') {
        assert.equal(args.username,'listener')
        assert.equal(args.password,'fixture pass')
        return send({success:true,access_token:fixture,user})
      }
      if (command === 'auth') {
        authCount++
        assert.deepEqual(args,{token:fixture})
        return failure === 'expired' ? reject(23) : send({authenticated:true,user})
      }
      assert(!text.includes(fixture))
      commandsSent.push({command,args})
      switch (command) {
      case 'info': return send(info)
      case 'auth/me': return send(user)
      case 'auth/scopes': return send({user:failure === 'library-only' ? ['library.read'] : scopes})
      case 'players/all': return send([speaker,...privatePlayers])
      case 'music/tracks/library_items': return send(args.favorite
        ? args.offset ? [] : [{...track,favorite:true}]
        : [track,{...track,uri:'https://omit.invalid'}])
      case 'music/artists/library_items': return send([{...track, name:'Test artist', uri:'library://artist/17',media_type:'artist'}])
      case 'music/albums/library_items': return send([{...track, name:'Studio', uri:'library://album/17',media_type:'album'}])
      case 'music/playlists/library_items': return send(args.offset ? [] : [playlist])
      case 'music/artists/artist_tracks':
      case 'music/albums/album_tracks': return send([track])
      case 'music/playlists/playlist_tracks':
        send(songs.slice(0,2),true)
        socket.send(JSON.stringify({event:'player_updated', data:'omit'}))
        if (++details === 2 && pending) {
          started.resolve()
          await pending.promise
        }
        return send(songs.slice(2))
      case 'music/search': return send({tracks:[track]})
      case 'player_queues/get_active_queue':
        return send({queue_id:'queue-one',display_name:'Studio',state:'playing',items:1,
          current_item:{queue_item_id:'occurrence',name:'Current fixture'}})
      case 'player_queues/items':
        return send([{queue_id:'queue-one',queue_item_id:'occurrence',name:'Current fixture',streamdetails:{path:'omit'}}])
      case 'player_queues/play_media':
        if (failure === 'denied') return reject(22)
        if (failure === 'lost') return socket.close()
        return send(null)
      case 'player_queues/pause': return send(null)
      default: unexpected.push(command); return reject(12)
      }
    })
    socket.send(JSON.stringify(info))
  })
  await page.goto(origin)
  await page.addStyleTag({content:readFileSync(new URL('../site/style.css',import.meta.url),'utf8')})
  await page.evaluate(async () => { window.adapter = await import('/adapter.js') })
  const open = async mode => {
    await page.evaluate(mode => { window.picked = adapter.openMusicAssistant(mode) },mode)
    await click('Use a profile token')
  }
  const close = () => page.evaluate(() => adapter.closeMusicAssistant())
  const outcome = () => page.evaluate(() => picked)
  const btn = name => page.getByRole('button',{name,exact:true})
  const click = name => btn(name).click()
  const message = text => page.getByRole('status').filter({hasText:text}).waitFor()
  const server = page.getByLabel('Server address'), token = page.getByLabel('Profile token')
  const full = page.getByRole('button',{name:/Full Music Assistant/})
  const fit = () => page.locator('dialog').evaluate(box => box.scrollWidth <= box.clientWidth + 1 &&
    box.getBoundingClientRect().width <= innerWidth && box.getBoundingClientRect().height <= innerHeight)
  const connect = async () => {
    await server.fill(base)
    await token.fill(fixture)
    await click('Connect')
  }
  const idle = () => page.locator('fieldset:not([disabled])').waitFor({state:'attached'})
  await open()
  assert.equal(await page.evaluate(() => adapter.openMusicAssistant()), undefined)
  assert(await fit())
  assert.equal(await btn('Connect').evaluate(b => getComputedStyle(b).transitionDuration),'0s')
  await server.fill('http://music.example.test')
  await full.click()
  await message('HTTPS')
  await server.fill(origin)
  await full.click()
  await message('separate')
  assert.equal(requests.length,0)
  await server.fill(base)
  await token.fill(fixture)
  assert.match(await full.textContent(),/music\.example\.test/)
  await full.click()
  const frame = page.locator('iframe')
  await page.frameLocator('iframe').getByText('Server sign-in').waitFor()
  assert.equal(await frame.getAttribute('src'),base)
  assert.equal(await frame.getAttribute('sandbox'),'allow-scripts allow-forms allow-same-origin')
  assert.equal(await frame.getAttribute('allow'),null)
  assert.equal(await page.locator('#ma-link').getAttribute('rel'),'noopener noreferrer')
  assert.equal(await page.locator('#ma-link').getAttribute('target'),'_blank')
  assert.equal(await frame.getAttribute('referrerpolicy'),'no-referrer')
  assert.equal(await frame.evaluate(node => node.contentDocument),null)
  assert.equal(requests[0].headers.authorization,undefined)
  assert.equal(requests[0].headers.referer,undefined)
  await click('Back to Bluefin controls')
  assert.equal(await frame.count(),0)
  assert.equal(await token.inputValue(),'')
  failure = 'frame'
  await full.click()
  await page.waitForLoadState('load')
  await page.getByText(/frame permissions/).waitFor()
  assert.equal(await page.getByText('Open server separately',{exact:false}).getAttribute('href'),base)
  assert.equal(await page.frameLocator('iframe').getByText('Server sign-in').count(),0)
  await close()
  assert.equal(await frame.count(),0)
  assert.equal(await outcome(),undefined)
  await open()
  failure = 'network'
  await connect()
  await message('CORS')
  failure = 'expired'
  await connect()
  await message('reconnect')
  assert.equal(await token.inputValue(),'')
  failure = 'library-only'
  await connect()
  await idle()
  await page.getByLabel('Search library').fill('First')
  await click('Search')
  await page.getByText('Results for “First”').waitFor()
  assert.equal(await btn('Play · First fixture').count(),0)
  await click('Back to library')
  await page.getByText('First fixture',{exact:false}).first().waitFor()
  await click('Disconnect')
  assert.equal(await token.inputValue(),'')
  failure = ''
  await connect()
  await idle()
  assert(await fit())
  assert.equal(await page.locator('select option').count(),2)
  const play = 'Play · First fixture', add = 'Add · First fixture'
  assert(await btn(play).isDisabled())
  await page.getByLabel('Player',{exact:true}).selectOption('0')
  await page.locator('[aria-current=true]').waitFor()
  assert(await fit())
  assert.equal(await page.locator('dialog').evaluate(d => d.textContent.includes('omit')),false)
  await click(play)
  await message('Playback command sent')
  await click(add)
  await message('Added to queue')
  await click('Pause')
  await idle()
  assert.deepEqual(commandsSent.filter(c => c.command.endsWith('/play_media')).map(c => c.args), [
    {queue_id:speaker.player_id,media:track.uri,option:'play'}, {queue_id:speaker.player_id,media:track.uri,option:'add'}])
  assert.deepEqual(commandsSent.find(c => c.command.endsWith('/pause')).args, {queue_id:'queue-one'})
  failure = 'denied'
  await click(play)
  await message('denied')
  assert(await btn(play).isDisabled())
  await click('Refresh queue')
  failure = 'lost'
  await click(add)
  await message('Playback may have changed')
  assert.equal(await token.inputValue(),'')
  assert.equal(commandsSent.filter(c => c.command.endsWith('/play_media')).length,4)
  failure = ''
  await connect()
  await idle()
  await page.setViewportSize({width:1200,height:825})
  assert(await page.locator('section[aria-label=Library]').evaluate(node =>
    node.clientWidth > node.parentElement.clientWidth / 2))
  await page.getByLabel('Search library').fill('Test')
  await click('Search')
  await page.getByText('Results for “Test”').waitFor()
  for (const [section,title] of [['Artists','Test artist'],['Albums','Studio']]) {
    await click(section)
    await click('View tracks · ' + title)
    await btn(play).waitFor()
    assert(await fit())
    await click('Back to library')
  }
  const choose = async () => {
    await click('Playlists')
    await click('View tracks · Ordered fixtures')
    await page.getByLabel('Save as').fill('Test import')
    await click('Match in Bluefin')
  }
  await choose()
  assert.equal(await outcome(),playlistText('Test import',songs))
  assert.equal(await page.locator('dialog').count(),0)
  assert.deepEqual(commandsSent.filter(c => c.command === 'music/playlists/playlist_tracks').at(-1).args,
    {item_id:'42',provider_instance_id_or_domain:'library'})
  assert(!commandsSent.some(c => 'user' in c.args))
  await open()
  await connect()
  pending = Promise.withResolvers()
  started = Promise.withResolvers()
  await choose()
  await started.promise
  await close()
  assert.equal(await outcome(),undefined)
  await open()
  pending.resolve()
  assert.equal(await token.inputValue(),'')
  assert.equal(await server.inputValue(),'')
  assert.equal(await page.locator('dialog').count(),1)
  await page.keyboard.press('Escape')
  assert.equal(await outcome(),undefined)
  assert.deepEqual(await page.evaluate(() => [localStorage.length,sessionStorage.length]),[0,0])
  await page.setViewportSize({width:375,height:748})
  await open('import')
  assert(await fit())
  await page.getByText('Import from Music Assistant',{exact:true}).waitFor()
  assert(await btn('Connect and import').isVisible())
  await page.getByLabel('Import personal playlists and favorite songs').uncheck()
  await connect()
  await idle()
  assert(await fit())
  assert.equal(await page.locator('.tabs button').count(),2)
  assert.equal(await page.locator('section[aria-label=Playback]').isVisible(),false)
  assert.equal(await page.getByRole('button',{name:'Play · First fixture'}).count(),0)
  const beforeImportPlayers = commandsSent.filter(c => c.command === 'players/all').length
  await click('Favorite songs')
  assert(await fit())
  assert.equal(await page.getByLabel('Search library').isVisible(),false)
  await page.getByLabel('Save as').fill('My favorites')
  await click('Match in Bluefin')
  assert.equal(await outcome(),playlistText('My favorites',[{...track,favorite:true}]))
  assert.equal(commandsSent.filter(c => c.command === 'players/all').length,beforeImportPlayers)
  assert(commandsSent.some(c => c.command === 'music/tracks/library_items' && c.args.favorite && c.args.offset === 1))
  assert.equal(authCount,6)
  await page.evaluate(() => { window.picked = adapter.openMusicAssistant('import') })
  await click('Control speakers')
  assert(await btn('Connect').isVisible())
  await click('Import music')
  await click('Home Assistant')
  await page.getByLabel('Home Assistant address').waitFor()
  await close()
  assert.equal(await outcome(),undefined)
  assert.equal(await page.locator('dialog').count(),0)
  await page.evaluate(() => { window.picked = adapter.openMusicAssistant('import') })
  await server.fill(base)
  await page.getByLabel('Music Assistant username').fill('listener')
  await page.getByLabel('Music Assistant password').fill('fixture pass')
  await click('Connect and import')
  await page.locator('#bf-ma').waitFor({state:'detached'})
  const batch = JSON.parse(await outcome())
  assert.equal(batch.imports.length,2)
  assert(!JSON.stringify(batch).includes(fixture))
  assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0)
  assert.equal(authCount,7)
  assert.deepEqual(unexpected,[])
  assert.deepEqual(errors,[])
  for (const req of requests) assert.equal(req.headers.authorization,undefined)
})


test('automatic import verifies ordered snapshots and skips empty collections',async()=>{
  let revision=1
  const client={libraryRevision:revision,verify:async()=>{},has:k=>['playlist','favorites'].includes(k),
    browse:async(kind,offset)=>offset?[]:[playlist],
    importRows:async parent=>parent.kind==='favorites'?[]:[track,track]}
  const result=JSON.parse(await importCollections(client))
  assert.equal(result.imports.length,1)
  const imported=JSON.parse(result.imports[0])
  assert.equal(imported.name,playlist.name)
  assert.equal(imported.tracks.length,2)
  client.importRows=async()=>[]
  await assert.rejects(importCollections(client),/No songs were found/)
  client.importRows=async()=>{client.libraryRevision++;return [track]}
  await assert.rejects(importCollections(client),/changed during/)
})

test('automatic import rejects changed playlist order before returning any batch',async()=>{
  let reads=0
  const client={libraryRevision:1,verify:async()=>{},has:k=>k==='playlist',
    browse:async(kind,offset)=>offset?[]:[playlist],
    importRows:async()=>++reads===1?[track,second]:[second,track]}
  await assert.rejects(importCollections(client),/changed during/)
})

test('saved songs are a separate opt-in and never require queue or player access',async()=>{
  const client={libraryRevision:0,verify:async()=>{},has:key=>key==='track',
    importRows:async p=>{assert.equal(p.kind,'saved');return [track]}}
  await assert.rejects(importCollections(client),/No songs/)
  const opts={saved:true,playlists:false}
  const result=JSON.parse(await importCollections(client,opts))
  assert.deepEqual(result.imports,[playlistText('Saved songs',[track])])
  client.has=()=>false
  await assert.rejects(importCollections(client,opts),/denied/)
})

for (const server of [info,modern]) test('saved song metadata uses profile-bound pages on schema '+server.schema_version,async t=>{
  const rows=[track,{...track,item_id:'99',uri:'library://track/99'}]
  const {client}=socketFixture(t,{info:server, respond({command,args},socket,reply){
    if(command!=='music/tracks/library_items')return
    assert.deepEqual(Object.keys(args).sort(),['limit','offset'])
    reply(rows.slice(args.offset,args.offset+1))
    return true
  }})
  await client.connect()
  assert.deepEqual(await client.importRows({kind:'saved'}),rows)
  rows[1]=track
  await assert.rejects(client.importRows({kind:'saved'}),/changed/)
  client.close()
})

test('account sign-in exchanges a short-lived token only on the verified socket', async t => {
  let mismatch = false
  const {sent} = socketFixture(t,{respond({command,args},socket,reply) {
    if (command !== 'auth/login') return false
    assert.deepEqual(args,{provider_id:'builtin',device_name:'Bluefin',username:'listener',password:'fixture pass '})
    reply({success:true,access_token:fixture,user:{user_id:mismatch ? 'other' : user.user_id}})
    return true
  }})
  const client = new Connection(base,'fixture pass ',undefined,'listener')
  await client.connect()
  assert.equal(client.token,'')
  assert.equal(client.username,'')
  assert.deepEqual(sent.map(x=>x.command),['auth/login','auth','info','auth/me','auth/scopes'])
  assert.deepEqual(sent[1].args,{token:fixture})
  assert(!JSON.stringify(sent.slice(1)).includes('fixture pass'))
  client.close()
  mismatch = true
  await assert.rejects(new Connection(base,'fixture pass ',undefined,'listener').connect(),/denied/)
})
