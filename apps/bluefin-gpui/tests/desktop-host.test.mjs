// Exercise the shipped extension with isolated browser-provided sender data.
import assert from 'node:assert/strict'
import test from 'node:test'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { createHash } from 'node:crypto'

const read = path => readFileSync(new URL('../desktop/host/' + path, import.meta.url), 'utf8')
const site = {tab:{id:1},frameId:0,origin:'https://bluefin.mov',url:'https://bluefin.mov/'}
const name = 'bluefin-desktop/1'

function event() {
  const listeners = []
  return {
    addListener(callback) { listeners.push(callback) },
    emit(...args) { for (const callback of listeners) callback(...args) }
  }
}
function port(sender = site) {
  return { name, sender, onMessage:event(), onDisconnect:event(), out:[], closed:false,
    postMessage(frame) { this.out.push(structuredClone(frame)) },
    disconnect() { this.closed = true } }
}
function fixture() {
  const hosts = []
  const runtime = {
    onConnectExternal:event(), onMessageExternal:event(),
    connectNative(id) {
      assert.equal(id,'mov.bluefin.remote')
      hosts.push(port())
      return hosts.at(-1)
    }
  }
  runInNewContext(read('extension/host.js'), { chrome:{runtime}, URL })
  return { runtime, hosts, connect(sender) {
    const page = port(sender)
    runtime.onConnectExternal.emit(page)
    return page
  }}
}

test('manifest and both ends pin the same extension and site', () => {
  const manifest = JSON.parse(read('extension/manifest.json'))
  const hash = createHash('sha256').update(Buffer.from(manifest.key,'base64')).digest('hex')
  const id = [...hash.slice(0,32)].map(n=>String.fromCharCode(97+parseInt(n,16))).join('')
  assert(read('src/main.rs').includes('chrome-extension://' + id + '/'))
  assert(read('install.py').includes(id))
  assert(readFileSync(new URL('../remote.js',import.meta.url),'utf8').includes(id))
  assert.deepEqual(manifest.externally_connectable,{matches:['https://bluefin.mov/*']})
  assert.deepEqual(manifest.permissions,['nativeMessaging'])
})

test('discovery is inert, third parties and nested documents cannot reach the helper', () => {
  const { runtime, hosts, connect } = fixture()
  for (const patch of [{tab:null},{frameId:3},{id:'another-extension'},{origin:'null'},
    {origin:'https://media.bluefin.mov'},{url:'https://bluefin.mov/remote.html'},
    {url:'https://bluefin.mov.example.org/'},{url:undefined}]) {
    const sender = {...site,...patch}
    assert(connect(sender).closed)
    runtime.onMessageExternal.emit(name,sender,()=>assert.fail('unexpected response'))
  }
  let available
  runtime.onMessageExternal.emit(name,site,value=>{available=value})
  assert.equal(available,true)
  assert.equal(hosts.length,0)
})

test('a desktop must approve before the first frame and a second session cannot take over', () => {
  const { hosts, connect } = fixture()
  const first = connect()
  assert(connect().closed)
  assert.equal(hosts.length,1)
  first.onMessage.emit([0])
  assert(first.closed && hosts[0].closed)
  assert.deepEqual(hosts[0].out,[])
  hosts[0].onMessage.emit([6])
  assert.deepEqual(first.out,[])
  const next = connect()
  hosts[1].onMessage.emit([6])
  assert.deepEqual(next.out,['approved'])
  next.onMessage.emit([2,4,1])
  hosts[1].onMessage.emit([0])
  next.onDisconnect.emit()
  next.onMessage.emit([2,5,1])
  assert.deepEqual(hosts[1].out,[[2,4,1],[7]])
  assert(connect().closed)
  hosts[1].onDisconnect.emit()
  assert(!connect().closed)
})

test('invalid messages and backpressure retire the native port', () => {
  for (const bad of [null,[],[6],[7],[0,0,0,0,0,0],[1,-1],[0,256],[0,1.5],['0']]) {
    const {connect,hosts} = fixture()
    const page = connect()
    hosts[0].onMessage.emit([6])
    page.onMessage.emit(bad)
    assert(page.closed)
    assert.deepEqual(hosts[0].out,[[7]])
  }
  const {connect,hosts} = fixture()
  const page = connect()
  hosts[0].onMessage.emit([6])
  for (let i=0;i<65;i++) page.onMessage.emit([0])
  assert(page.closed)
  assert.equal(hosts[0].out.length,65)
  assert.deepEqual(hosts[0].out.at(-1),[7])
})
