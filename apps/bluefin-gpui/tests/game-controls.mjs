import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import vm from 'node:vm'

const source = readFileSync(new URL('../game-controls.js', import.meta.url), 'utf8').replaceAll('export function ', 'function ').replaceAll('export async function ', 'async function ')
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
  assert.equal(games.skipped,4)
  assert.equal(games.truncated,undefined)
  assert.equal(games[0][0],'Local')
  assert.equal(games[0][1].length,2)
})
test('file selection supports empty, cancellation, unreadable and changed byte lengths',async()=>{
  assert.equal((await picker([]).result).length,0)
  await assert.rejects(picker([],false,true).result,/Cancelled/)
  const unreadable={...file('bad.ch8'),arrayBuffer:async()=>{throw Error('unavailable')}}
  const resized={...file('resized.ch8'),arrayBuffer:async()=>new Uint8Array(3585).buffer}
  const rejected=await picker([unreadable,resized]).result
  assert.equal(rejected.length,0)
  assert.equal(rejected.skipped,2)
  assert(!JSON.stringify({...rejected}).includes('ch8'))
})
test('folder cap counts supported files and enforces the 5000 game bound',async()=>{
  const files=[file('ignored.png'),...Array.from({length:5001},(_,i)=>file(i+'.ch8'))]
  const batch=await picker(files,true).result
  assert.equal(batch.length,5000)
  assert.equal(batch.skipped,1)
  assert.equal(batch.truncated,true)
  assert.equal((await picker(files.slice(0,-1),true).result).truncated,undefined)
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
  const games=await picker(files).result
  assert.equal(games.length,32)
  assert.equal(games.skipped,8)
  assert.equal(games.overBudget,true)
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

test('handheld picker has per-file and combined cartridge bounds',async()=>{
 const {input,result}=picker([file('homebrew.GBC',32768),file('too-large.gb',8388609),file('classic.gb',32768)])
 assert.match(input.accept,/\.gbc/)
 assert.deepEqual(Array.from(await result,([title,data,kind])=>[title,data.length,kind]),[['homebrew',32768,'handheld'],['classic',32768,'handheld']])
})
async function sourceHarness(manifest, entries={},agree=true){
 const c=harness(),calls=[]
 Object.assign(c,{URL,AbortController,TextDecoder,TextEncoder,setTimeout,clearTimeout,Uint8Array,crypto:(await import('node:crypto')).webcrypto})
 c.window.confirm=()=>agree
 c.fetch=async (url,options)=>{
   calls.push([String(url),options])
   const body=entries[String(url)]??(String(url).endsWith('/list.bluefin-games')?JSON.stringify(manifest):undefined)
   return new Response(body,{status:body===undefined?404:200})
 }
 c.address='https://games.example.org/list.bluefin-games'
 return {c,calls,run:()=>vm.runInContext('loadGameSource(address)',c)}
}
const digest=async bytes=>(await import('node:crypto')).createHash('sha256').update(bytes).digest('hex')
test('source validates checksums, merges repeated content and sends no credentials',async()=>{
 const data=new Uint8Array([0x12,0]),sha256=await digest(data)
 const game={title:'Homebrew',url:'demo.ch8',sha256}
 const h=await sourceHarness({version:1,games:[game,{...game,title:'Duplicate'}]},{'https://games.example.org/demo.ch8':data})
 const games=await h.run()
 assert.equal(games.length,1)
 assert.equal(games[0][0],'Homebrew')
 assert.equal(h.calls.length,2)
 for(const [,opts] of h.calls){assert.equal(opts.credentials,'omit');assert.equal(opts.redirect,'error');assert.equal(opts.referrerPolicy,'no-referrer')}
})
test('source refusal performs no network access and invalid destinations fail closed',async()=>{
 const denied=await sourceHarness({version:1,games:[]},{},false)
 assert.equal((await denied.run()).length,0);assert.equal(denied.calls.length,0)
 for(const url of ['http://games.example.org/a.ch8','https://other.example.org/a.ch8','https://games.example.org/a.exe','https://a:b@games.example.org/a.ch8']){
  const h=await sourceHarness({version:1,games:[{title:'Bad',url,sha256:'a'.repeat(64)}]})
  await assert.rejects(h.run());assert.equal(h.calls.length,1)
 }
 const mismatch=await sourceHarness({version:1,games:[{title:'Bad',url:'demo.ch8',sha256:'a'.repeat(64)}]},{'https://games.example.org/demo.ch8':new Uint8Array([1,2])})
 await assert.rejects(mismatch.run(),/checksum/)
})

test('source reads cancel on explicit exit and release the request signal',async()=>{
 const h=await sourceHarness({version:1,games:[]})
 let signal
 h.c.fetch=async(url,opts)=>{signal=opts.signal;return new Promise((resolve,reject)=>opts.signal.addEventListener('abort',()=>reject(Error('cancelled')),{once:true}))}
 const pending=h.run()
 assert.equal(signal.aborted,false)
 vm.runInContext('cancelGameImports()',h.c)
 await assert.rejects(pending,/cancelled/)
 assert.equal(signal.aborted,true)
})
test('source validates every entry before it downloads any cartridge',async()=>{
 const bytes=new Uint8Array([0x12,0]),sha256=await digest(bytes)
 const h=await sourceHarness({version:1,games:[{title:'Good',url:'first.ch8',sha256},{title:'Bad',url:'second.exe',sha256}]})
 await assert.rejects(h.run(),/format/)
 assert.equal(h.calls.length,1)
})

test('source URL bookmarks identify successful imports and refreshing still asks consent',async()=>{
 const h=await sourceHarness({version:1,games:[]})
 const result=await h.run()
 assert.equal(result.sourceAddress,'https://games.example.org/list.bluefin-games')
 h.c.window.confirm=()=>false
 const refreshed=await vm.runInContext('reloadGameSource(address)',h.c)
 assert.equal(refreshed.sourceAddress,undefined)
 assert.equal(h.calls.length,1)
})

test('packaged games use the main-frame bridge for source confirmation, export and cancellation',async()=>{
  for(const apple of [false,true]) {
    const c=harness(), calls=[]
    Object.assign(c,{atob,URL,AbortController})
    const url='https://games.example/library.bluefin-games'
    const reply={sourceAddress:url,games:[['Chips','AAE=','chip'],['Maze','e30=','level']]}
    let pending
    const bridge={postMessage:async request=>{
      calls.push(request.op)
      if(request.op==='source' && request.address) return new Promise(resolve=>{ pending=resolve })
      return reply
    }}
    if(apple)c.window.webkit={messageHandlers:{bluefinGames:bridge}}
    else c.window.bluefinGames=bridge
    const games=await c.pickGameSource()
    assert.equal(games.sourceAddress,url)
    assert.equal(games[0].length,2)
    assert.deepEqual(Array.from(games[0][1]),[0,1])
    assert.equal(games[1][2],'level')
    assert.ok(c.exportMaze('{}'))
    const delayed=c.reloadGameSource(url)
    c.cancelGameImports()
    pending(reply)
    assert.equal((await delayed).length,0)
    assert.deepEqual(calls,['source','export','source','cancel'])
    reply.games=[['Bad','AAE=','exe']]
    await assert.rejects(c.pickGameSource(),/Invalid game/)
    await assert.rejects(c.reloadGameSource('http://games.example/'),/HTTPS/)
  }
})

test('Super-CHIP picker preserves the profile and rejects oversized or disguised programs', async()=>{
  const {input,result}=picker([file('Gate.SC8',3584),file('Small.sch8',2),file('Large.sc8',3585),file('Other.sc8.txt',4)])
  assert.match(input.accept,/\.sc8,\.sch8/)
  assert.deepEqual(Array.from(await result,([name,bytes,kind])=>[name,bytes.length,kind]),[['Gate',3584,'schip'],['Small',2,'schip']])
})
test('sync requires an explicit choice and unchanged sources transfer no game bodies',async()=>{
  const bytes=new Uint8Array([0x12,0]),sha256=await digest(bytes)
  const manifest={version:1,games:[{title:'Gate',url:'demo.sc8',sha256}]}
  const h=await sourceHarness(manifest,{'https://games.example.org/demo.sc8':bytes})
  assert.equal(await h.c.allowGameSync(h.c.address),true)
  const games=await h.run()
  assert.equal(games[0][2],'schip')
  assert.equal(games.sourceRevision,await digest(JSON.stringify(manifest)))
  const again=await h.c.syncGameSource(h.c.address,games.sourceRevision)
  assert.equal(again.unchanged,true)
  assert.equal(again.length,0)
  assert.equal(h.calls.length,3)
  manifest.games[0].title='A new title'
  const changed=await h.c.syncGameSource(h.c.address,games.sourceRevision)
  assert.equal(changed[0][0],'A new title')
  assert.equal(h.calls.length,5)
  h.c.window.confirm=()=>false
  assert.equal(await h.c.allowGameSync(h.c.address),false)
  h.c.document.hidden=true
  assert.throws(()=>h.c.syncGameSource(h.c.address,''),/unavailable/)
  assert.equal(h.calls.length,5)
})


test('Sega and PC Engine picker retains systems and enforces cartridge and batch bounds', async()=>{
  const cases=[['sms','sms'],['GG','gamegear'],['sg','sg1000'],['SG1000','sg1000'],['pce','pce']]
  const files=cases.flatMap(([ext])=>[file('Homebrew.'+ext,4194304),file('Oversized.'+ext,4194305),file('Disguised.'+ext+'.exe',10)])
  files.push(file('sms',10))
  const {input,result}=picker(files)
  for(const ext of ['sms','gg','sg','sg1000','pce']) assert.ok(input.accept.includes('.'+ext))
  assert.deepEqual(Array.from(await result,([name,bytes,kind])=>[name,bytes.length,kind]),cases.map(([,kind])=>['Homebrew',4194304,kind]))
  let reads=0
  const batch=Array.from({length:17},(_,i)=>({...file(i+'.sms',4194304),arrayBuffer:async()=>{reads++;return new Uint8Array(4194304).buffer}}))
  assert.equal((await picker(batch).result).length,16)
  assert.equal(reads,16)
})
test('Sega and PC Engine HTTPS sources verify checksums and deduplicate SG aliases', async()=>{
  const bytes=new Uint8Array([0,1]),sha256=await digest(bytes)
  const profiles=[['sms','sms'],['GG','gamegear'],['sg','sg1000'],['sg1000','sg1000'],['pce','pce']]
  const games=profiles.map(([ext])=>({title:ext,url:'game.'+ext,sha256}))
  const entries=Object.fromEntries(games.map(g=>['https://games.example.org/'+g.url,bytes]))
  const h=await sourceHarness({version:1,games},entries)
  assert.deepEqual(Array.from(await h.run(),g=>g[2]),['sms','gamegear','sg1000','pce'])
  assert.equal(h.calls.length,5)
  const oversized=new Uint8Array(4194305)
  const bad=await sourceHarness({version:1,games:[{title:'Bad',url:'big.pce',sha256:await digest(oversized)}]},{'https://games.example.org/big.pce':oversized})
  await assert.rejects(bad.run(),/size|large|limit/i)
})
test('packaged source bridges accept all four new systems with their size limits', async()=>{
  for(const apple of [false,true]) {
    const c=harness()
    Object.assign(c,{atob,URL,AbortController})
    const reply={sourceAddress:'https://games.example/library.bluefin-games',games:['sms','gamegear','sg1000','pce'].map(kind=>[kind,'AAE=',kind])}
    const bridge={postMessage:async()=>reply}
    if(apple)c.window.webkit={messageHandlers:{bluefinGames:bridge}}
    else c.window.bluefinGames=bridge
    assert.deepEqual(Array.from(await c.pickGameSource(),g=>g[2]),['sms','gamegear','sg1000','pce'])
    reply.games=[['Oversize',Buffer.alloc(4194305).toString('base64'),'sms']]
    await assert.rejects(c.pickGameSource(),/Invalid game/)
  }
})
