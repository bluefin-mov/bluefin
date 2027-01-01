import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

const id = 'a'.repeat(24), next = 'b'.repeat(24)
const source = readFileSync(new URL('../site/release.js', import.meta.url), 'utf8')
  .replaceAll('export function', 'function')
  .replaceAll('import.meta.url', JSON.stringify('https://bluefin.mov/assets/' + id + '/release.js'))
const drain = () => new Promise(resolve => setImmediate(resolve))
function tab() {
  const state = {now:1000000, locked:true, reloads:0, manifest:next, shell:next, requests:[]}
  const button = new EventTarget(), later = new EventTarget()
  const update = {hidden:true, querySelector:key => key === 'button' ? button : later}
  const document = Object.assign(new EventTarget(), {
    hidden:false, querySelector:key => key === '#update' ? update : null,
    querySelectorAll:() => state.video ? [state.video] : []
  })
  const window = new EventTarget()
  const storage = new Map()
  const install = runInNewContext(source + '\ninstallRelease', {
    URL, document, window, navigator:{onLine:true}, Date:{now:() => state.now},
    setInterval:callback => {state.tick = callback},
    sessionStorage:{getItem:k => storage.get(k),setItem:(k,v) => storage.set(k,v)},
    async fetch(path, options) {
      state.requests.push({path, options})
      if (state.offline) throw Error('offline')
      if (path === '/') {
        state.onShell?.()
        return {ok:true,text:async () => '<script src="/assets/' + state.shell + '/boot.js"></script>'}
      }
      return {ok:true,json:async () => ({bluefin:{id:state.manifest}})}
    }
  })
  install({}, () => state.reloads++, resumed => state.locked || (state.home && resumed))
  const visible = hidden => {
    document.hidden = hidden
    document.dispatchEvent(new Event('visibilitychange'))
  }
  return Object.assign(state,{document, update, later, storage,
    async away(ms) { visible(true); state.now += ms; visible(false); await drain() },
    async online() { window.dispatchEvent(new Event('online')); await drain() }
  })
}

test('offer during playback is reconsidered after a long idle Home return',async () => {
  const t = tab()
  t.locked = false
  t.video = {paused:false}
  await t.away(90000)
  assert.equal(t.reloads,0)
  assert.equal(t.update.hidden,false)
  t.later.dispatchEvent(new Event('click'))
  t.home = true
  t.video = undefined
  await t.away(5000)
  assert.equal(t.reloads,0)
  assert.equal(t.update.hidden,true)
  await t.away(65000)
  assert.equal(t.reloads,1)
  assert.equal(t.requests.length,3)
  assert(t.requests.every(r => r.options.credentials === 'omit' && r.options.redirect === 'error'))
  assert.equal(t.requests[0].options.cache,'no-store')
})

test('PiP and changes of intent during a shell check prevent automatic refresh',async () => {
  const t = tab()
  t.document.pictureInPictureElement = {}
  await t.away(62000)
  assert.equal(t.requests.length,1)
  t.document.pictureInPictureElement = null
  t.onShell = () => t.document.dispatchEvent(new Event('pointerdown'))
  await t.online()
  assert.equal(t.reloads,0)
  t.onShell = () => { t.locked = false }
  await t.online()
  assert.equal(t.reloads,0)
})

test('retry offline, avoid mixed releases and withdraw a rolled back offer', async () => {
  const t = tab()
  t.offline = true
  t.tick()
  await drain()
  t.offline = false
  t.shell = id
  await t.online()
  assert.equal(t.reloads,0)
  assert.equal(t.update.hidden,false)
  t.manifest = id
  await t.away(22000)
  assert.equal(t.update.hidden,true)
  t.manifest = t.shell = next
  await t.away(24000)
  assert.equal(t.reloads,1)
})

test('reload loops are suppressed and unavailable session storage fails safe',async () => {
  const t = tab()
  t.storage.set('bluefin.release.attempt',String(t.now))
  await t.online()
  assert.equal(t.reloads,0)
  t.storage.set = () => { throw Error('restricted') }
  await t.away(125000)
  assert.equal(t.reloads,0)
})
