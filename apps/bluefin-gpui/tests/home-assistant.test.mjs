import {test} from 'node:test'
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'

const source = readFileSync(new URL('../home-assistant.js', import.meta.url), 'utf8')
const internals = source + '\nexport {endpoint, validId, update, Connection}'
const {endpoint, validId, update, Connection} = await import('data:text/javascript;base64,' + Buffer.from(internals).toString('base64'))
const base = 'https://home.example.test/home/'
const url = 'wss://home.example.test/home/api/websocket'
const registry = 'config/entity_registry/list_for_display'

test('only a separate HTTPS host qualifies, with no credentials, query or fragment', t => {
  globalThis.location = new URL('https://app.example.test')
  t.after(() => { delete globalThis.location })
  assert.equal(endpoint(base).href, url)
  for (const input of ['http://home.example.test','https://app.example.test.:3000/','https://x.bluefin.mov',
    'https://user:password@home.example.test',base + '?token',base + '#',base + '../',base + '%20']) {
    assert.throws(() => endpoint(input))
  }
  assert.doesNotMatch(source, /\b(localStorage|sessionStorage|indexedDB|sendBeacon|XMLHttpRequest|console|fetch)\b/)
})

test('state updates and services are restricted to allowed fields, available targets and supported controls', async () => {
  for (const input of ['all','media_player.*','scene.all','script.none','scene.a,scene.b','light.a','scene.x\n','script.a.b'])
    assert(!validId(input))
  const items = new Map()
  const entries = new Map([['media_player.hidden',{hidden:true}], ['media_player.a',{music:true}]])
  update(items, entries, {a:{'media_player.a':{s:'playing',a:{supported_features:1,media_title:'Track',secret:'omit'}},
    'light.a':{s:'on'},'media_player.hidden':{s:'idle'},'script.a':{s:'off'}}})
  assert.equal(items.size, 2)
  const player = items.get('media_player.a'), script = items.get('script.a')
  assert.equal(player.music, true)
  assert(!('secret' in player))
  const sent = []
  const client = Object.assign(Object.create(Connection.prototype), {items, request(type, args) {
    sent.push({type,...args})
    return {success:true}
  }})
  await assert.rejects(client.send(player,'media_next_track'))
  await assert.rejects(client.send(script,'turn_off'))
  await assert.rejects(client.send({...script},'turn_on'))
  await client.send(player,'media_pause')
  update(items, entries, {c:{'media_player.a':{'+':{s:'unavailable'},'-':{a:['media_title']}}},r:['script.a']})
  assert(!player.media_title)
  await assert.rejects(client.send(player,'media_pause'))
  await assert.rejects(client.send(script,'turn_on'))
  assert.deepEqual(sent,[{type:'call_service',domain:'media_player',service:'media_pause',target:{entity_id:'media_player.a'}}])
})

const engine = process.env.BLUEFIN_MA_BROWSER
if (engine) test('Home Assistant panel on ' + engine, {timeout:45000}, async t => {
  const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:320,height:620}, reducedMotion:'reduce'})
  page.setDefaultTimeout(4000)
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  const requests = []
  await page.route('**/*', route => {
    requests.push(route.request().url())
    if (route.request().url() === 'https://app.example.test/home-assistant.js')
      return route.fulfill({contentType:'text/javascript',body:source})
    return route.fulfill({contentType:'text/html',body:'<!doctype html><body></body>'})
  })
  await page.goto('https://app.example.test/')
  await page.evaluate(async () => {
    const api = await import('./home-assistant.js')
    window.start = () => { window.result = api.openHomeAssistant() }
    window.stopPanel = api.closeHomeAssistant
    window.sent = []
    window.WebSocket = class {
      constructor(url) {
        window.socket = this
        this.url = url
        if (!window.wait) this.push({type:'auth_required',ha_version:'2026.12.4'})
      }
      close() { this.closed = true }
      push(message) { queueMicrotask(() => this.onmessage?.({data:JSON.stringify(message)})) }
      send(data) {
        const message = JSON.parse(data)
        const {id,type} = message
        sent.push(message)
        const success = result => this.push({id,type:'result',success:true,result})
        if (type === 'auth') return this.push(window.deny ? {type:'auth_invalid',message:'omit'} : {type:'auth_ok',ha_version:'2026.12.4'})
        if (type === 'config/entity_registry/list_for_display') {
          if (window.legacy && message.include) return this.push({id,type:'result',success:false,error:{code:'invalid_format'}})
          return success({entities:[
            {ei:'media_player.speaker',pl:window.legacy ? 'cast' : 'music_assistant'},
            {ei:'scene.movie',pl:'homeassistant'}, {ei:'script.lights',pl:'script'},
            {ei:'light.other',pl:'other'}, {ei:'media_player.hidden',pl:'cast',hb:true}
          ]})
        }
        if (type === 'config_entries/get') return success([{domain:'music_assistant',source:'user',title:'omit'}])
        if (type === 'subscribe_entities') {
          success(null)
          window.subscription = id
          return this.push({id,type:'event',event:{a:{
            'media_player.speaker':{s:'playing',a:{friendly_name:'Speaker',supported_features:1,media_title:'Song'}},
            'scene.movie':{s:'unknown',a:{friendly_name:'Movie'}},
            'script.lights':{s:'off',a:{friendly_name:'Lights'}}
          }}})
        }
        if (type === 'call_service') return success({context:{id:'omit'}})
        throw new Error(type)
      }
    }
    start()
  })
  const field = selector => page.locator(selector)
  const click = selector => field(selector).click()
  const frames = () => page.evaluate(() => sent)
  const connect = async () => {
    await field('[type=url]').fill(base)
    await field('[type=password]').fill('fixture')
    await click('#ha-connect')
    assert.equal(await field('[type=password]').inputValue(),'')
  }
  await connect()
  assert.equal(await page.evaluate(() => socket.url),url)
  assert.deepEqual((await frames()).map(frame => frame.type),['auth',registry,'subscribe_entities'])
  assert.deepEqual((await frames())[0],{type:'auth',access_token:'fixture'})
  assert.deepEqual((await frames())[2].include,{domains:['media_player','scene','script']})
  assert.match(await field('#ha-link').innerText(),/already linked/)
  assert.match(await field('#ha-player').textContent(),/Music Assistant · Speaker/)
  assert(await field('#bf-ha').evaluate(box => box.scrollWidth <= box.clientWidth))
  assert(await page.getByRole('button',{name:'Next'}).isDisabled())
  await page.getByRole('button',{name:'Pause'}).click()
  await page.evaluate(() => socket.push({id:subscription,type:'event',event:{c:{'media_player.speaker':{'+':{s:'paused'}}}}}))
  assert.match(await field('#ha-track').innerText(),/paused · Song/)
  for (const target of ['scene.movie','script.lights']) {
    await field('#ha-action').selectOption(target)
    const count = (await frames()).length
    await click('#ha-review')
    assert.equal(await field('#ha-target').innerText(),target)
    await click('#ha-cancel')
    assert.equal((await frames()).length,count)
    await click('#ha-review')
    await click('#ha-run')
    const {domain,service,target:chosen} = (await frames()).at(-1)
    assert.deepEqual({domain,service,chosen},{domain:target.split('.')[0],service:'turn_on',chosen:{entity_id:target}})
  }
  await click('#ha-review')
  const before = (await frames()).length
  await page.evaluate(() => socket.push({id:subscription,type:'event',event:{
    c:{'script.lights':{'+':{a:{friendly_name:'New script'}}}},
    a:{'media_player.other':{s:'playing',a:{friendly_name:'Other',supported_features:1}}},
    r:['media_player.speaker']
  }}))
  assert(await field('#ha-run').isHidden())
  assert.match(await field('[role=status]').innerText(),/changed/)
  assert.equal(await field('#ha-player').inputValue(),'')
  assert(await page.getByRole('button',{name:'Pause'}).isDisabled())
  assert.equal((await frames()).length,before)
  await click('#ha-disconnect')
  assert(await page.evaluate(() => socket.closed))
  assert(!JSON.stringify((await frames()).slice(1)).includes('fixture'))
  await page.evaluate(() => { window.legacy = true })
  await connect()
  assert.match(await field('#ha-link').innerText(),/already linked/)
  assert.deepEqual((await frames()).at(-1).entity_ids,['media_player.speaker','scene.movie','script.lights'])
  await page.evaluate(() => { stopPanel(); return result })
  assert.equal(await field('#bf-ha').count(),0)
  await page.evaluate(() => { window.deny = true; start() })
  await connect()
  assert.match(await field('[role=status]').innerText(),/rejected/)
  assert.doesNotMatch(await field('body').innerText(),/omit|fixture/)
  await page.evaluate(() => { window.wait = true })
  await connect()
  const count = (await frames()).length
  await page.keyboard.press('Escape')
  await page.evaluate(() => { socket.push({type:'auth_required',ha_version:'2026.12.4'}); return result })
  assert.equal((await frames()).length,count)
  assert(await page.evaluate(() => socket.closed && !localStorage.length && !sessionStorage.length))
  assert.deepEqual(requests,['https://app.example.test/','https://app.example.test/home-assistant.js'])
  assert.deepEqual(errors,[])
})
