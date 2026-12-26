import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import vm from 'node:vm'

const source = readFileSync(new URL('../game-controls.js', import.meta.url), 'utf8').replaceAll('export function ', 'function ')
function harness() {
  const context = vm.createContext({window:{}, document:{hidden:false,hasFocus:()=>true}, navigator:{getGamepads:()=>[]}})
  vm.runInContext(source, context)
  return context
}
const pad = (pressed=[],axes=[0,0]) => ({connected:true,mapping:'standard',axes,
  buttons:Array.from({length:17},(_,i)=>({pressed:pressed.includes(i)}))})
const read = c => vm.runInContext('controllers()',c)

test('samples fresh controller state, simultaneous buttons and removal each display frame',()=>{
  const c=harness()
  let current=pad([0,1,8,9,3],[1,-1])
  c.navigator.getGamepads=()=>[null,current]
  assert.equal(read(c),128|1|8|16|32|1024|2048|4096|8192)
  current=pad()
  assert.equal(read(c),128)
  current=null
  assert.equal(read(c),0)
})
test('native Android key delivery retains analog sticks without duplicating buttons',()=>{
  const c=harness()
  c.window.bluefinNativeButtons=true
  c.navigator.getGamepads=()=>[pad([0,1,9,12],[1,-1])]
  assert.equal(read(c),128|1|8)
})
test('hidden or unfocused pages stop controller commands while preserving capture status',()=>{
  const c=harness()
  c.navigator.getGamepads=()=>[pad([0])]
  c.window.bluefinScreenShared=true
  c.document.hasFocus=()=>false
  assert.equal(read(c),512|256)
  c.document.hasFocus=()=>true
  c.document.hidden=true
  assert.equal(read(c),512|256)
})
test('unmapped controllers and policy denial do not produce gameplay input',()=>{
  const c=harness()
  c.navigator.getGamepads=()=>[{...pad([0]),mapping:''},null]
  assert.equal(read(c),0)
  c.navigator.getGamepads=()=>{throw new Error('policy')}
  assert.equal(read(c),0)
})
