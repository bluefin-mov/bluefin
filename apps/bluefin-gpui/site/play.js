// The fragment is never included in a request. Remove it from history before loading Connect.
const code = location.hash.slice(1)
history.replaceState(null, '', location.pathname)
const $ = selector => document.querySelector(selector)
const status = $('#status'), join = $('#join'), leave = $('#leave'), keys = $('#keys')
const canvas = $('canvas'), context = canvas.getContext('2d')
const pixels = context.createImageData(64, 32)
let mode = 0, round = 0, closed = false
let pending = []
let retries=0, retryTimer, lastHost=0, recovering=false
const samples=[
  ['Signal Lane','NES'],['Harbor Catch','Game Boy'],['Harbor Catch Color','Game Boy Color'],
  ['Star Quay','Master System'],['Star Quay Pocket','Game Gear'],['Star Quay Classic','SG-1000'],
  ['Signal Gate','PC Engine'],
]
function pickGame(paused){
  if(mode!==0&&mode!==8)throw Error()
  if(!mode){
    mode=8
    $('h1').textContent='Choose a game'
    keys.className='catalog'
    for(const [i,[title,system]] of samples.entries()){
      const b=document.createElement('button'), sub=document.createElement('small')
      b.type='button'; b.textContent=title; sub.textContent=system; b.append(sub)
      b.onclick=()=>{
        pending=[[8,i]]
        for(const button of keys.children)button.disabled=true
        status.textContent='Starting '+title+'…'
        module.wakeGameGuest()
      }
      keys.append(b)
    }
  }
  if(paused)pending=[]
  if(!pending.length){
    status.textContent=paused?'The screen is paused.':'Play on the screen you scanned. This phone becomes your controller.'
    for(const b of keys.children)b.disabled=paused
  }
}
// Held snapshots combine independent sources. Releasing one finger never
// releases another finger or a physical controller holding the same button.
class ClassicController {
  constructor(){this.contacts=new Map();this.keyboard=new Set();this.physical=0;this.sequence=0;this.enabled=true}
  get value(){if(!this.enabled)return 0;let v=this.physical;for(const x of this.contacts.values())v|=x;for(const x of this.keyboard)v|=x;return v & 7199}
  clear(){this.contacts.clear();this.keyboard.clear();this.physical=0}
  packet(){this.sequence=(this.sequence+1)&65535;return new Uint8Array([7,this.sequence>>8,this.sequence&255,this.value>>8,this.value&255])}
}
function physicalClassic(pads){
  let value=0
  for(const p of pads||[]){
    if(!p||!p.connected||p.mapping!=='standard')continue
    const down=i=>!!p.buttons?.[i]?.pressed
    if(down(12)||p.axes?.[1]<-0.35)value|=1
    if(down(13)||p.axes?.[1]>0.35)value|=2
    if(down(14)||p.axes?.[0]<-0.35)value|=4
    if(down(15)||p.axes?.[0]>0.35)value|=8
    if(down(0))value|=16
    if(down(1))value|=4096
    if(down(8))value|=2048
    if(down(9))value|=1024
  }
  return value
}
// The phone sends only a selected, confirmed cartridge to a receive room.
// Nothing reads the file for a normal controller or game-night invitation.
let upload, candidate, generation=0
const profiles={nes:[0,2097168],gb:[1,8388608],gbc:[1,8388608],sms:[2,4194304],gg:[3,4194304],sg:[4,4194304],sg1000:[4,4194304],pce:[5,4194304]}
function resetUpload(){
  generation++;upload=candidate=undefined
}
function transfer(ready){
  if(mode!==0&&mode!==9)throw Error()
  if(ready){
    resetUpload();keys.replaceChildren()
    status.textContent='On the screen you scanned, choose Add and play. Then use this phone as Player 1.'
    return
  }
  if(mode===9)return
  mode=9;keys.className='catalog'
  $('h1').textContent='Send a cartridge'
  status.textContent='Only send a game you have permission to transfer to this screen. Its library keeps a temporary copy and can keep battery saves.'
  const file=document.createElement('input'),select=document.createElement('button'),submit=document.createElement('button')
  file.type='file';file.accept=Object.keys(profiles).map(k=>'.'+k).join(',');file.hidden=true
  select.textContent='Choose a file';submit.textContent='Send to screen';submit.disabled=true
  const tip=document.createElement('p')
  tip.textContent='NES, Game Boy, Game Boy Color, Master System, Game Gear, SG-1000 or PC Engine. No ZIP files.'
  tip.style.gridColumn='1/-1'
  select.onclick=()=>file.click()
  file.onchange=()=>{
    candidate=undefined;submit.disabled=true
    const f=file.files?.[0];file.value=''
    const ext=/\.([a-z0-9]+)$/i.exec(f?.name||'')?.[1].toLowerCase()
    if(!f||!Object.hasOwn(profiles,ext)||f.size<2||f.size>profiles[ext][1]){
      tip.textContent='Choose a supported, uncompressed cartridge up to the system limit.';return
    }
    candidate={f,system:profiles[ext][0]}
    tip.textContent=f.name+' · '+f.size+' bytes. Your file name stays on this phone.'
    submit.disabled=false
  }
  submit.onclick=async()=>{
    if(!candidate||closed||mode!==9)return
    select.disabled=submit.disabled=true
    const {f,system}=candidate, current=generation
    try{
      const data=new Uint8Array(await f.arrayBuffer())
      if(current!==generation||closed||mode!==9)return
      if(data.length!==f.size)throw Error()
      upload={data,system,pos:-1};candidate=undefined
      tip.textContent='Keep this page open until the transfer finishes.'
      module.wakeGameGuest()
    }catch{
      tip.textContent='Could not read the file. Choose it again.'
      select.disabled=false
    }
  }
  keys.append(file,select,submit,tip)
}
function sendChunk(){
  if(!upload||document.hidden)return new Uint8Array([0])
  const {pos,data,system}=upload,n=data.length
  if(pos===n)return new Uint8Array([0])
  module.wakeGameGuest()
  if(pos<0){
    upload.pos=0
    return new Uint8Array([9,system,n>>>24,n>>>16,n>>>8,n])
  }
  const end=Math.min(n,pos+2047),packet=new Uint8Array(1+end-pos)
  packet[0]=10;packet.set(data.subarray(pos,end),1)
  upload.pos=end
  if(end===n||pos%32752===0)status.textContent='Sending to the screen · '+Math.floor(end*100/n)+'%'
  return packet
}
const classic=new ClassicController()
let controllerSent=-1,controllerAt=0,controllerSeat=0,controllerPaused=false
let ping, roundTrip
function setLayout(profile){
  const [a,b,start,select]=[
    ['A','B','Start','Select'],['1','2','Pause'],['1','2','Start'],['1','2'],['I','II','Run','Select']
  ][profile]
  for(const [bit,label] of [[16,a],[4096,b],[1024,controllerSeat&&profile!==0?undefined:start],[2048,controllerSeat&&profile!==0?undefined:select]]){
    const button=keys.querySelector('[data-pad="'+bit+'"]')
    button.hidden=!label
    if(label&&button.textContent!==label){button.textContent=label;button.setAttribute('aria-label',label)}
  }
  const tip=keys.querySelector('.controller-tip')
  tip.textContent='Hold directions and buttons together. A paired controller also works.'+(roundTrip==null?'':' Connection round trip '+roundTrip+' ms.')
}
const keyboardClassic={ArrowUp:1,ArrowDown:2,ArrowLeft:4,ArrowRight:8,x:16,z:4096,Enter:1024,' ':2048}
function updateClassic(){
  for(const b of keys.querySelectorAll('[data-pad]'))b.setAttribute('aria-pressed',String(!!(classic.value&Number(b.dataset.pad))))
  module?.wakeGameGuest?.()
}
function clearClassic(){classic.clear();updateClassic()}
function pollClassic(now){
  if(mode!==7)return
  if(!recovering&&now-lastHost>3500){
    recovering=true
    clearClassic()
    status.textContent='Waiting for the screen…'
  }
  classic.enabled=!controllerPaused&&!recovering&&!document.hidden&&document.hasFocus()
  let pads=[]
  try{pads=navigator.getGamepads?.()||[]}catch{}
  classic.physical=classic.enabled?physicalClassic(pads):0
  if(classic.value!==controllerSent||now-controllerAt>=100)updateClassic()
}
function controllerControls(){
  mode=7;classic.clear();classic.enabled=!document.hidden&&!controllerPaused;controllerSent=-1
  keys.replaceChildren();keys.className='controller'
  $('main').classList.add('play','controller-mode')
  canvas.hidden=choose.hidden=$('#caption-form').hidden=$('#board').hidden=true
  $('#promote').replaceChildren()
  const dpad=document.createElement('div');dpad.className='dpad';dpad.setAttribute('aria-label','Directional pad')
  const actions=document.createElement('div');actions.className='pad-actions'
  const system=document.createElement('div');system.className='pad-system'
  for(const [label,bit,name] of [['↑',1,'Up'],['←',4,'Left'],['↓',2,'Down'],['→',8,'Right'],['B',4096,'B'],['A',16,'A'],['Select',2048,'Select'],['Start',1024,'Start']]){
    const b=document.createElement('button');b.textContent=label;b.dataset.pad=String(bit);b.setAttribute('aria-label',name);b.setAttribute('aria-pressed','false');b.type='button'
    const held=event=>{event.preventDefault();if(!classic.enabled)return;classic.contacts.set(event.pointerId,bit);try{b.setPointerCapture(event.pointerId)}catch{};if($('#pad-haptics').checked)navigator.vibrate?.(8);updateClassic()}
    b.addEventListener('pointerdown',held)
    for(const type of ['pointerup','pointercancel','lostpointercapture'])b.addEventListener(type,event=>{classic.contacts.delete(event.pointerId);updateClassic()})
    b.addEventListener('contextmenu',event=>event.preventDefault())
    b.onkeydown=event=>{if(event.key==='Enter'||event.key===' '){event.preventDefault();if(!classic.enabled)return;classic.keyboard.add(bit);updateClassic()}}
    b.onkeyup=event=>{if(event.key==='Enter'||event.key===' '){event.preventDefault();classic.keyboard.delete(bit);updateClassic()}}
    ;(bit<=8?dpad:bit===16||bit===4096?actions:system).append(b)
  }
  const tip=document.createElement('p');tip.className='controller-tip';tip.textContent='Hold directions and buttons together. A paired controller also works. Keyboard: arrows, X, Z, Enter and Space.'
  const settings=document.createElement('details');settings.className='pad-settings'
  settings.innerHTML='<summary>Controller settings</summary><label><input id="pad-haptics" type="checkbox"> Touch vibration where supported</label><label>Button size <input id="pad-size" type="range" min="60" max="100" value="80"></label><button id="pad-swap" type="button">Swap A and B</button>'
  keys.append(dpad,actions,system,tip,settings)
  $('#pad-size').oninput=event=>keys.style.setProperty('--pad-size',event.target.value+'px')
  $('#pad-swap').onclick=()=>{clearClassic();actions.classList.toggle('swapped')}
}
window.addEventListener('keydown',event=>{
  if(mode!==7||event.target?.matches('input,summary,button'))return
  const bit=keyboardClassic[event.key.length===1?event.key.toLowerCase():event.key]
  if(bit){event.preventDefault();if(classic.enabled){classic.keyboard.add(bit);updateClassic()}}
})
window.addEventListener('keyup',event=>{
  if(mode!==7)return
  const bit=keyboardClassic[event.key.length===1?event.key.toLowerCase():event.key]
  if(bit){event.preventDefault();classic.keyboard.delete(bit);updateClassic()}
})
window.addEventListener('blur',()=>{classic.enabled=false;clearClassic()})
window.addEventListener('focus',()=>{if(mode===7){classic.enabled=!controllerPaused&&!recovering&&!document.hidden;updateClassic()}})
const choose = $('#choose'), picker = $('input')
let game, last, animation, latest, mask = 0, remoteKeys = 0, paused = false
choose.onclick = () => picker.click()
picker.onchange = async () => {
  const file = picker.files[0]
  picker.value = ''
  if (!file || closed || mode !== 3) return
  try {
    if (!/\.ch8$/i.test(file.name) || file.size < 2 || file.size > 3584) throw Error()
    const bytes = new Uint8Array(await file.arrayBuffer())
    if (closed || mode !== 3) return
    game?.free()
    game = undefined
    game = new module.PocketGame(bytes)
    latest = undefined
    mask = 0
    last = performance.now()
    choose.hidden = true
    status.textContent = 'Playing on the other screen. Keep this page open.'
    controls(3)
  } catch {
    status.textContent = 'Choose a classic CHIP-8 file up to 3,584 bytes.'
  }
}
// Compute follows the display refresh rate. A congested connection reads only
// the newest screen, so stale video frames never accumulate in an app queue.
function advance(now) {
  animation = requestAnimationFrame(advance)
  pollClassic(now)
  if (game && mode === 3) {
    const delta = Math.min(50, Math.max(0, now - last))
    last = now
    if (paused || document.hidden) { mask = 0; return }
    const frame = game.step(delta, mask)
    mask = 0
    if (frame.length === 257) {
      if (!latest || frame.some((value,i) => value !== latest[i])) {
        latest = frame
        module.wakeGameGuest?.()
      }
      return
    }
    game.free()
    game = undefined
    choose.hidden = false
    keys.replaceChildren()
    status.textContent = 'Stopped. Choose a compatible CHIP-8 game.'
  }
}
function send() {
  if (closed) return null
  if(mode===9)return sendChunk()
  if(mode===7){
    if(document.hidden||controllerPaused||!document.hasFocus())classic.enabled=false
    controllerSent=classic.value;controllerAt=performance.now()
    const frame=classic.packet()
    if(frame[2]%16===0)ping=[frame[1],frame[2],controllerAt]
    return frame
  }
  if (document.hidden) return new Uint8Array([0])
  if (game && mode === 3) return paused ? new Uint8Array([0]) : latest ?? new Uint8Array([0])
  if (mode === 2 && remoteKeys) {
    const frame = new Uint8Array([4, remoteKeys >> 8, remoteKeys & 255])
    remoteKeys = 0
    return frame
  }
  return new Uint8Array(pending.shift() ?? [0])
}

function finish(message) {
  resetUpload()
  ping=roundTrip=undefined
  cancelAnimationFrame(animation)
  latest = undefined
  classic.clear();classic.enabled=false;controllerSent=-1
  keys.className='';keys.style.removeProperty('--pad-size')
  mask = remoteKeys = 0
  paused = false
  game?.free()
  game = undefined
  choose.hidden = true
  $('#caption-form').hidden = true
  $('#board').hidden = true
  $('#promote').replaceChildren()
  partyEpoch = -1
  status.textContent = message
  keys.replaceChildren()
  $('main').classList.remove('play','controller-mode')
  $('h1').textContent = 'Game night'
  context.clearRect(0, 0, 64, 32)
  canvas.hidden = leave.hidden = true
  join.hidden = closed
  join.disabled = false
  join.textContent = 'Reconnect'
  pending = []
  mode = round = 0
}

function controls(kind) {
  mode = kind
  keys.replaceChildren()
  $('main').classList.add('play')
  canvas.hidden = kind !== 2
  keys.classList.toggle('hex', kind !== 1)
  if (kind === 3 && !game) {
    $('h1').textContent = 'Play from this phone'
    status.textContent = 'Choose a CHIP-8 game you have permission to use. The file stays here. The other screen receives pixels and can press game keys.'
    choose.hidden = false
    return
  }
  const labels = kind !== 1 ? '123C456D789EA0BF' : 'ABCD'
  Array.from(labels).forEach((label, i) => {
    const button = document.createElement('button')
    button.textContent = label
    button.addEventListener('click', () => {
      if (kind === 1) {
        pending = [[1, round, i + 1]]
        for (const key of keys.children) key.setAttribute('aria-pressed', String(button === key))
      } else if (kind === 3) {
        if (!paused) mask |= 1 << parseInt(label,16)
      } else {
        remoteKeys |= 1 << parseInt(label,16)
      }
      module.wakeGameGuest?.()
    })
    keys.append(button)
  })
}

let partyEpoch = -1
function partySend(value) {
  const frame=[5,...new TextEncoder().encode(JSON.stringify(value))]
  if(frame.length>256)return
  pending = [frame]
  module.wakeGameGuest?.()
}
function receiveParty(frame) {
  if (frame.length > 2048) throw Error()
  const p = JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(frame.subarray(1)))
  if (!Number.isInteger(p.epoch) || !Number.isInteger(p.phase) || p.phase<0 || p.phase>4 ||
      !Array.isArray(p.options) || p.options.length>4 ||
      p.options.some(x=>typeof x!=='string'||x.length>240) || typeof p.prompt!=='string' || p.prompt.length>200) throw Error()
  mode = 5
  canvas.hidden = choose.hidden = true
  $('main').classList.add('play')
  const fresh = p.epoch !== partyEpoch
  if (fresh) {pending=[];keys.replaceChildren();$('#caption').value='';partyEpoch=p.epoch}
  $('h1').textContent = 'Player '+(p.seat+1)+' · '+p.score+' points'
  $('#caption-form').hidden = p.phase!==1 || p.paused
  $('#caption').disabled = $('#caption-submit').disabled = !!p.paused
  status.textContent = p.paused ? 'The host paused this game.' : p.phase===0 ? 'You joined. Look at the shared screen and wait for the host to start.' :
    p.phase===1 ? p.prompt + (p.submitted ? ' · Caption received. You can change it until voting opens.' : ' · Write your caption below.') :
    p.phase===2 ? p.prompt + (p.vote ? ' · Vote received.' : ' · Pick your favourite. You cannot vote for your own caption.') :
    p.phase===3 ? 'Results are on the shared screen. Wait for the next round.' : 'Game over. The scores are on the shared screen.'
  if (p.phase===2 && fresh) {
    keys.classList.remove('hex')
    p.options.forEach((label,i)=>{
      const button=document.createElement('button')
      button.textContent=label
      button.style.fontSize='1.1rem'
      button.onclick=()=>partySend({epoch:p.epoch,vote:i+1})
      keys.append(button)
    })
  }
  for (let i=0;i<keys.children.length;i++) {
    keys.children[i].disabled=p.phase!==2||!!p.paused||p.own===i+1
    keys.children[i].setAttribute('aria-pressed',String(p.vote===i+1))
  }
}
$('#caption-form').onsubmit = event => {
  event.preventDefault()
  const text=$('#caption').value.normalize('NFC').replace(/[\p{Cc}\u202a-\u202e\u2066-\u2069]/gu,'').trim()
  if(text && new TextEncoder().encode(text).length<=240) partySend({epoch:partyEpoch,text})
}
function boardSend(frame,input) {
  pending=[[6,frame[1],frame[2],input]]
  module.wakeGameGuest?.()
}
function receiveBoard(frame) {
  if(frame.length!==72 || frame[3]>1 || frame[4]>1 || frame[5]>1 || frame[6]>64 || frame[7]>1)throw Error()
  mode=6
  canvas.hidden=choose.hidden=$('#caption-form').hidden=true
  keys.replaceChildren()
  $('#board').hidden=false
  $('#board').replaceChildren()
  $('#promote').replaceChildren()
  $('h1').textContent=frame[7]?'Chess · Black':'Checkers · Player 2'
  status.textContent=frame[4]?'Game over. See the shared screen for the result.':frame[3]?(frame[5]?'Choose a promotion piece.':'Your turn. Tap a piece, then a destination.'):'Waiting for Player 1.'
  const names={p:'Pawn',r:'Rook',n:'Knight',b:'Bishop',q:'Queen',k:'King',c:'Man'}
  for(let screen=0;screen<64;screen++) {
    const i=63-screen,c=String.fromCharCode(frame[8+i]),piece=c.toLowerCase()
    if(c!=='.'&&!Object.hasOwn(names,piece))throw Error()
    const cell=document.createElement('button')
    cell.className='square '+((Math.floor(i/8)+i%8)%2?'dark':'light')
    const black=c===c.toLowerCase()
    cell.classList.add(black?'black-piece':'white-piece')
    cell.textContent=c==='.'?'':frame[7]?piece.toUpperCase():piece==='k'?'K':'●'
    const file='abcdefgh'[i%8], rank=8-Math.floor(i/8)
    cell.setAttribute('aria-label',file+rank+(c==='.'?' empty':' '+(black?'Black ':'White ')+(frame[7]?names[piece]:piece==='k'?'King':'Man')))
    cell.setAttribute('aria-pressed',String(frame[6]===i))
    cell.disabled=frame[3]!==1||frame[4]===1||frame[5]===1
    cell.onclick=()=>boardSend(frame,i)
    $('#board').append(cell)
  }
  if(frame[3]===1&&frame[5]===1&&!frame[4]) {
    for(const [i,label]of ['Queen','Rook','Bishop','Knight'].entries()) {
      const button=document.createElement('button');button.textContent=label
      button.onclick=()=>boardSend(frame,64+i);$('#promote').append(button)
    }
  }
}
function receive(frame) {
  if (closed) return
  if(frame[0]===9){
    if(frame.length!==2||frame[1]>1)throw Error()
    transfer(!!frame[1]);return
  }
  if(frame[0]===8){
    if(frame.length!==2||frame[1]>1)throw Error()
    pickGame(!!frame[1]);return
  }
  if(frame[0]===7){
    lastHost=performance.now();recovering=false;retries=0
    if(![4,6].includes(frame.length)||frame[1]>1||frame[2]>1||frame[3]>4)throw Error()
    if(ping&&frame[4]===ping[0]&&frame[5]===ping[1]){
      roundTrip=Math.round(lastHost-ping[2]);ping=undefined
    }
    if(mode&&mode!==7&&mode!==8&&mode!==9)throw Error()
    if(mode===9)resetUpload()
    const fresh=mode!==7
    const changed=controllerPaused!==(frame[2]===1)
    controllerSeat=frame[1];controllerPaused=frame[2]===1
    if(fresh)controllerControls()
    setLayout(frame[3])
    classic.enabled=!controllerPaused&&!document.hidden&&document.hasFocus()
    if(!classic.enabled)classic.clear()
    $('h1').textContent='Player '+(controllerSeat+1)+' controller'
    status.textContent=controllerPaused?'The host paused the game. Controls resume with the game.':'Connected to the game. Look at the selected screen to play.'
    for(const b of keys.querySelectorAll('[data-pad]'))b.disabled=controllerPaused
    if(fresh||changed)updateClassic()
    return
  }
  if (frame[0] === 6) { receiveBoard(frame); return }
  if (frame[0] === 5) { receiveParty(frame); return }
  if (mode && mode !== frame[0]) throw Error()
  if (!mode) controls(frame[0])
  if (mode === 3) {
    paused = frame[3] === 1
    if (paused) mask = 0
    if (game) {
      status.textContent = paused ? 'Paused on the other screen.' : 'Playing on the other screen. Keep this page open.'
      if (!paused) mask |= (frame[1] << 8) | frame[2]
    }
  } else if (mode === 1) {
    const [, seat, turn, vote, answer, score] = frame
    if (turn !== round) pending = []
    round = turn
    const letter = n => 'ABCD'[n-1]
    $('h1').textContent = 'Player ' + letter(seat) + ' · ' + score + ' points'
    status.textContent = answer ? 'Round ' + turn + ' · Correct answer ' + letter(answer) :
      'Round ' + turn + (vote ? ' · Answer ' + letter(vote) + ' received' : ' · Choose your answer')
    Array.from(keys.children).forEach((key,i) => {
      key.disabled = answer !== 0
      key.setAttribute('aria-pressed', String(vote === i+1))
    })
  } else {
    $('h1').textContent = 'Remote keypad'
    status.textContent = 'The game runs on the host.'
    for (let i = 0; i < 2048; ++i) {
      const on = frame[1 + (i >> 3)] & (128 >> (i % 8))
      const j = i * 4
      pixels.data[j] = on ? 138 : 7
      pixels.data[j+1] = on ? 252 : 17
      pixels.data[j+2] = on ? 206 : 30
      pixels.data[j+3] = 255
    }
    context.putImageData(pixels,0,0)
  }
}

let module
async function connect() {
  clearTimeout(retryTimer)
  if(closed)return
  join.hidden = true
  leave.hidden = false
  status.textContent = 'Connecting to the game…'
  try {
    if (!module) {
      const lib = await import('./bluefin_gpui.js')
      const data = await fetch(new URL('bluefin.wasm.bin', import.meta.url),
        {integrity:'MODULE_DIGEST',credentials:'omit'})
      if (!data.ok || !data.body) throw Error()
      await lib.default({module_or_path:new Response(data.body.pipeThrough(new DecompressionStream('gzip')),
        {headers:{'Content-Type':'application/wasm'}})})
      module = lib
    }
    if (closed) return
    animation = requestAnimationFrame(advance)
    await module.playGuest(code, send, receive)
  } catch {}
  if (closed) return
  // A finished call has already dropped its channel. Never race a second
  // guest against it, and never retry an explicit Leave.
  if((mode===7||retries>0)&&retries<3){
    finish('Connection interrupted. Reconnecting…')
    join.hidden=true;leave.hidden=false
    retryTimer=setTimeout(connect,600*2**retries++)
  }else{
    retries=0
    finish('Connection ended. Check the host is still inviting players.')
  }
}
function close() {
  closed = true
  clearTimeout(retryTimer)
  module?.wakeGameGuest?.()
  finish('You left the game. Scan the host’s invitation to join again.')
}
leave.onclick = close
window.addEventListener('pagehide',close)
document.addEventListener('visibilitychange', () => {
  pending = []
  clearClassic()
  mask = remoteKeys = 0
  last = performance.now()
  module?.wakeGameGuest?.()
})
if (!/^bfg1-[A-Za-z0-9_-]{128}$/.test(code) || window.top !== window || !isSecureContext) {
  closed = true
  finish('Scan a fresh game invitation from Bluefin.')
} else {
  join.onclick = connect
}
