import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'
import policy from '../desktop/app/policy.cjs'

const {firstParty, target, geometry, packet, Replies} = policy
const id = 'jdchbbamjeagdfobblpbcnpfapoicmbg'
const version = 'bluefin-desktop/1'

test('only the first-party player origin and path may host', () => {
  assert(firstParty('https://bluefin.mov/'))
  for (const url of ['http://bluefin.mov/', 'https://bluefin.mov:8080/', 'https://a.bluefin.mov/',
    'https://bluefin.mov/other', 'https://bluefin.mov.example/', 'https://test@bluefin.mov/', 'data:,',
    'http://localhost:48327/', 'about:blank', '']) assert.equal(firstParty(url), false)
})

test('capture IDs select the monitor independent of enumeration order or scale', () => {
  const a = {id:41,bounds:{x:0,y:0,width:1920,height:1080},scaleFactor:1}
  const b = {id:71,bounds:{x:-1280,y:0,width:1280,height:720},scaleFactor:2}
  const source = {id:'screen:1:0',display_id:'71'}
  assert.equal(target(source,[a,b],2,false), b)
  assert.equal(target(source,[b,a],2,false), b)
  assert.equal(target(source,[a,b],2,true), undefined)
  assert.equal(target(source,[b,b],2,false), undefined)
  assert.equal(target({...source,display_id:''},[a,b],2,false), undefined)
  assert.equal(target({...source,display_id:''},[a],1,true), a)
  assert.equal(target({...source,id:'window:1:0'},[b],1,false), undefined)
  assert.equal(target(source,[a],1,false), undefined)
  assert.equal(geometry(b,'linux',false), '-2560,0,2560,1440')
  assert.equal(geometry(b,'linux',true), undefined)
  assert.equal(geometry(b,'darwin',false), '-1280,0,1280,720')
  assert.equal(geometry(b,'win32',false,()=>({x:-1600,y:0,width:1600,height:900})), '-1600,0,1600,900')
})

test('only canonical bounded transport frames cross the private pipe', () => {
  for (const value of [null, undefined, '0', [], new Array(1), [6], [7], [-1], [0,NaN],
    [2,256], [2,'3'], [4,0,0,0,0,0], [[]], [0,1.5]]) assert.equal(packet(value), undefined)
  const frame = packet([4,255,0,1,5])
  assert.equal(frame.readUInt32LE(), frame.length-4)
  assert.equal(frame.toString('ascii',4), '[4,255,0,1,5]')
})

test('one approval owns a bounded queue even across split or coalesced replies', () => {
  const grant = Buffer.from([3,0,0,0,91,54,93])
  const ack = Buffer.from([3,0,0,0,91,48,93])
  for (let split = 0; split < grant.length; split++) {
    const r = new Replies()
    let n=0
    assert.equal(r.send([0]), undefined)
    assert(r.accept(grant.subarray(0,split),()=>n++))
    assert.equal(n,0)
    assert(r.accept(grant.subarray(split),()=>n++))
    assert.equal(n,1)
    for (let i=0;i<64;i++) assert(r.send([0]))
    assert.equal(r.send([0]),undefined)
    assert(r.accept(Buffer.concat(Array(64).fill(ack)),()=>assert.fail()))
    assert.equal(r.pending,0)
    assert(!r.accept(ack,()=>assert.fail()))
    assert(!r.accept(grant,()=>assert.fail()))
  }
  for (const value of [ack, Buffer.alloc(456), Buffer.from([3,0,0,0,91,55,93])]) {
    assert(!new Replies().accept(value,()=>assert.fail()))
  }
})

function preload(isMainFrame=true, pathname='/') {
  const events={}, channels={}, output=[], calls=[]
  const contextBridge = {exposeInMainWorld(name, value) { output[name]=value },executeInMainWorld(){}}
  const ipcRenderer = {invoke:async(channel)=>channel==='screen-supported',
    send:(...args)=>calls.push(args),on:(name,fn)=>{ channels[name]=(...args)=>fn(null,...args) }}
  runInNewContext(readFileSync(new URL('../desktop/app/preload.cjs',import.meta.url),'utf8'), {
    process:{isMainFrame}, location:{origin:'https://bluefin.mov',pathname},
    addEventListener:(name,fn)=>{events[name]=fn}, require:(name)=>{
      assert.equal(name,'electron')
      return {contextBridge,ipcRenderer}
    }
  })
  return {bridge:output.bluefinDesktop,events,channels,calls}
}

test('web frames cannot start a session without a fresh picker grant', async () => {
  assert.equal(preload(false).bridge,undefined)
  assert.equal(preload(true,'/other').bridge,undefined)
  const {bridge,channels,calls}=preload()
  assert(!await bridge.sendMessage('other',version))
  assert(await bridge.sendMessage(id,version))
  assert.throws(()=>bridge.connect(id,{name:version}))
  channels['screen-choice']('one')
  assert.throws(()=>bridge.connect(id,{name:'other'}))
  assert.equal(calls.length,0)
})

test('retired ports cannot send, approve or close their replacement', () => {
  for (const reason of ['pagehide','bluefin-lock','bluefin-retire-media']) {
    const {bridge,channels,calls,events}=preload()
    channels['screen-choice']('one')
    const old=bridge.connect(id,{name:version})
    let closed=0
    old.onDisconnect.addListener(()=>closed++)
    events[reason]()
    assert.throws(()=>bridge.connect(id,{name:version}))
    channels['screen-choice']('two')
    const next=bridge.connect(id,{name:version})
    let approved=false
    next.onMessage.addListener(message=>{approved=message==='approved'})
    channels['screen-reply']('one',true)
    assert(!approved)
    old.postMessage([0])
    old.disconnect()
    assert.equal(closed,1)
    channels['screen-reply']('two',true)
    assert(approved)
    next.postMessage([0])
    assert.deepEqual(calls,[['screen-start','one'],['screen-end','one'],['screen-start','two'],['screen-frame','two',[0]]])
  }
})
