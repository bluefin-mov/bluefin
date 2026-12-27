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

function picker(files, folder=false, cancel=false) {
  const c=harness()
  let input
  c.document.createElement=()=>input={files,click(){if(cancel)this.oncancel();else this.onchange()}}
  const result=vm.runInContext(folder?'pickChipFolder()':'pickChips()',c)
  return {result,input}
}
const file=(name,size=2,relative=name)=>({name,size,webkitRelativePath:relative,arrayBuffer:async()=>new Uint8Array(size).buffer})
test('folder picker accepts nested local CHIP-8 files and filters unsupported or oversized files',async()=>{
  const {input,result}=picker([file('Local.ch8',2,'roms/system/Local.ch8'),file('image.jpg'),file('oversize.ch8',3585),file('empty.ch8',0),file('bad.ch8',2,'roms/../bad.ch8')],true)
  assert.equal(input.webkitdirectory,true)
  assert.equal(input.multiple,true)
  const games=await result
  assert.equal(games.length,1)
  assert.equal(games[0][0],'Local')
  assert.equal(games[0][1].length,2)
})
test('file selection supports empty, cancellation, unreadable and changed byte lengths',async()=>{
  assert.equal((await picker([]).result).length,0)
  await assert.rejects(picker([],false,true).result,/Cancelled/)
  const unreadable={...file('bad.ch8'),arrayBuffer:async()=>{throw Error('unavailable')}}
  const resized={...file('resized.ch8'),arrayBuffer:async()=>new Uint8Array(3585).buffer}
  assert.equal((await picker([unreadable,resized]).result).length,0)
})
test('folder cap counts supported files and enforces the 5000 game bound',async()=>{
  const files=[file('ignored.png'),...Array.from({length:5001},(_,i)=>file(i+'.ch8'))]
  assert.equal((await picker(files,true).result).length,5000)
})
function moonlight(raw,agree=true) {
  const c=harness(),calls=[]
  c.URL=URL
  c.window.prompt=()=>raw
  c.window.confirm=message=>{calls.push(['confirm',message]);return agree}
  c.window.open=(...args)=>{calls.push(['open',...args]);return null}
  const result=vm.runInContext('openMoonlightWeb()',c)
  return {calls,result}
}
test('streaming handoff requires an explicitly confirmed HTTPS client and strips opener access',()=>{
  const {calls,result}=moonlight('https://gaming.example.org:8443/client/')
  assert.equal(result,true)
  assert.equal(calls.length,2)
  assert.match(calls[0][1],/gaming\.example\.org:8443\/client\//)
  assert.deepEqual(calls[1],['open','https://gaming.example.org:8443/client/','_blank','noopener,noreferrer'])
  assert.equal(moonlight('https://gaming.example.org/',false).calls.length,1)
  assert.equal(moonlight(null).calls.length,0)
})
test('streaming handoff rejects credentials, invitation fragments, queries and non-HTTPS addresses',()=>{
  for(const value of ['javascript:alert(1)','data:text/html,hi','http://pc.local','https://user:password@gaming.example.org/','https://gaming.example.org/?token=example','https://gaming.example.org/#invite','https://gaming.example.org/?','https://gaming.example.org/#','https://gaming.example.org/\nother','https:\\gaming.example.org','/client/','']) {
    const {result,calls}=moonlight(value)
    assert.equal(result,false,value)
    assert.equal(calls.length,0,value)
  }
})
test('desktop browsers include NAS-hosted clients, while touch Apple and Android use mobile options',()=>{
  const c=harness()
  const platform=()=>vm.runInContext('gamePlatform()',c)
  c.window.location={protocol:'https:'}
  assert.equal(platform(),3)
  c.navigator.userAgent='iPhone'
  assert.equal(platform(),1)
  c.navigator.userAgent='Macintosh'
  c.navigator.maxTouchPoints=5
  assert.equal(platform(),1)
  c.window.bluefinNativeButtons=true
  assert.equal(platform(),2)
})
test('only matching numeric Steam app manifests are accepted, without launching anything',()=>{
  const c=harness()
  const parse=(name,id)=>{c.name=name;c.contents='"appid" "'+id+'"\n"name" "A game"\n"arguments" "-unused"'
    return vm.runInContext('steamGame(name,contents)',c)}
  assert.deepEqual(Array.from(parse('appmanifest_42.acf','42')),['A game',42])
  for(const id of ['','0','4294967296','1/exec','-2','3?test'])
    assert.equal(parse('appmanifest_'+id+'.acf',id),undefined)
  assert.equal(parse('appmanifest_43.acf','42'),undefined)
})

test('cartridges and mazes keep their type and bounds across a folder selection', async () => {
  const {input,result}=picker([file('demo.NeS',24592), file('large.nes',2097169),
    file('maze.bluefin-level',220),file('huge.bluefin-level',4097),file('run.exe',50),
    file('bad.nes',480,'a/../bad.nes'),file('a.ch8',8)], true)
  assert.match(input.accept,/\.nes/)
  assert.match(input.accept,/\.bluefin-level/)
  assert.deepEqual(Array.from(await result, ([name,data,kind])=>[name,data.length,kind]),
    [['demo',24592,'nes'],['maze',220,'level'],['a',8,undefined]])
})
test('a single selection never reads more than 64 MiB of cartridges', async () => {
  let reads=0
  const files=Array.from({length:40}, (_,i)=>({...file(i+'.nes',2097152),
    arrayBuffer:async()=>{reads++;return new Uint8Array(2097152).buffer}}))
  assert.equal((await picker(files).result).length,32)
  assert.equal(reads,32)
})
test('export never opens links in the level or requires a network request', () => {
  const c=harness(), clicks=[]
  c.File=class { constructor(data,name){this.data=data;this.name=name} }
  c.URL={createObjectURL:file=>{assert.equal(file.name,'maze.bluefin-level');return 'blob:local'},revokeObjectURL(){}}
  c.setTimeout=fn=>fn()
  c.window.location={protocol:'https:'}
  c.document.createElement=()=>({click(){clicks.push([this.download,this.href])}})
  assert.equal(vm.runInContext("exportMaze('test')",c),true)
  assert.equal(vm.runInContext("exportMaze('a'.repeat(4097))",c),false)
  assert.deepEqual(clicks,[['maze.bluefin-level','blob:local']])
})
