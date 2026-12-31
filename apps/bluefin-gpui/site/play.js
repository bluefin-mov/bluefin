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
// Keyboard entries retain their source so a focused button and a key can overlap.
class ClassicController {
  constructor(){this.contacts=new Map();this.keyboard=new Map();this.physical=0;this.motion=0;this.sequence=0;this.enabled=true}
  get value(){if(!this.enabled)return 0;let v=this.physical|this.motion;for(const x of this.contacts.values())v|=x;for(const x of this.keyboard.values())v|=x;return v & 7199}
  clear(){this.contacts.clear();this.keyboard.clear();this.physical=0;this.motion=0}
  packet(){this.sequence=(this.sequence+1)&65535;return new Uint8Array([7,this.sequence>>8,this.sequence&255,this.value>>8,this.value&255])}
}
function physicalClassic(pads, selected, deadzone){
  let value=0
  for(const p of pads||[]){
    if(!p||!p.connected||p.mapping!=='standard'||p.index!==selected)continue
    const down=i=>!!p.buttons?.[i]?.pressed
    if(down(12)||p.axes?.[1]<-deadzone)value|=1
    if(down(13)||p.axes?.[1]>deadzone)value|=2
    if(down(14)||p.axes?.[0]<-deadzone)value|=4
    if(down(15)||p.axes?.[0]>deadzone)value|=8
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
// Phone-backed saves use a single IndexedDB transaction for compare-and-swap.
// A browser profile owns these bytes. No cartridge, path or invitation is stored.
let portable, adaptive, reply, probing, screenFrame
const word=n=>[n>>>24,(n>>>16)&255,(n>>>8)&255,n&255]
function withSave(key, update) {
  return new Promise((resolve,reject)=>{
    const open=indexedDB.open('bluefin-pocket-saves',1)
    open.onupgradeneeded=()=>open.result.createObjectStore('revisions')
    open.onerror=open.onblocked=()=>reject(Error())
    open.onsuccess=()=>{
      const db=open.result,tx=db.transaction('revisions',update?'readwrite':'readonly')
      const store=tx.objectStore('revisions'),get=store.get(key)
      let value
      get.onsuccess=()=>{
        value=get.result??{revision:0}
        if(update) {
          if(value.revision!==update.expected||!Number.isSafeInteger(value.revision+1)){tx.abort();return}
          value={revision:value.revision+1,current:update.data,previous:value.current}
          store.put(value,key)
        }
      }
      tx.oncomplete=()=>{db.close();resolve(value)}
      tx.onabort=()=>{db.close();reject(Error())}
    }
  })
}
async function receiveSave(frame) {
  const bank=portable
  if(!bank||bank.busy||mode!==7||frame.length<7||frame.length>2048||frame[5]>1)throw Error()
  const rev=new DataView(frame.buffer,frame.byteOffset).getUint32(1)
  if(rev!==bank.sequence+1||bank.used+frame.length-6>262144)throw Error()
  bank.bytes.set(frame.subarray(6),bank.used)
  bank.used+=frame.length-6
  if(!frame[5])return
  bank.busy=true
  let ok=false
  try {
    const entry=await withSave(bank.key,{expected:bank.revision,data:bank.bytes.slice(0,bank.used)})
    bank.revision=entry.revision
    bank.sequence=rev
    bank.used=0
    bank.message='Saved to this phone · revision '+entry.revision
    ok=true
  } catch {
    bank.message='Could not save. Check storage or another session. Previous save kept.'
  }
  if(bank!==portable||closed)return
  bank.busy=false
  $('#save-state').textContent=bank.message
  reply=new Uint8Array([13,...word(rev),Number(ok)])
  module.wakeGameGuest()
}
function profileChip(data) {
  const probe=new module.PocketGame(data)
  const times=[]
  try {
    for(let n=0;n<21;n++){
      const start=performance.now()
      if(probe.step(16.667,0).length!==257)return 0xffffffff
      times.push(Math.ceil(1000*(performance.now()-start)))
    }
    return times.sort((a,b)=>a-b)[19]
  } finally {probe.free()}
}
const profiles={ch8:[6,3584],nes:[0,2097168],gb:[1,8388608],gbc:[1,8388608],sms:[2,4194304],gg:[3,4194304],sg:[4,4194304],sg1000:[4,4194304],pce:[5,4194304]}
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
  const backup=document.createElement('label'),portableBox=document.createElement('input')
  const recover=document.createElement('label'),previous=document.createElement('input')
  backup.hidden=recover.hidden=true
  portableBox.type=previous.type='checkbox'
  backup.append(portableBox,' Keep saves on this phone. Send progress to this screen and save updates in this browser. Pause and wait for confirmation before leaving.')
  recover.append(previous,' Start from previous revision')
  portableBox.onchange=()=>{recover.hidden=!portableBox.checked;previous.checked=false}
  const tip=document.createElement('p')
  tip.textContent='NES, Game Boy, Game Boy Color, Master System, Game Gear, SG-1000, PC Engine or CHIP-8. No ZIP files.'
  tip.style.gridColumn='1/-1'
  select.onclick=()=>file.click()
  file.onchange=()=>{
    candidate=undefined;submit.disabled=true
    backup.hidden=recover.hidden=true;portableBox.checked=previous.checked=false
    const f=file.files?.[0];file.value=''
    const ext=/\.([a-z0-9]+)$/i.exec(f?.name||'')?.[1].toLowerCase()
    if(!f||!Object.hasOwn(profiles,ext)||f.size<2||f.size>profiles[ext][1]){
      tip.textContent='Choose a supported, uncompressed cartridge up to the system limit.';return
    }
    candidate={f,system:profiles[ext][0]}
    tip.textContent=f.name+' · '+f.size+' bytes. Your file name stays on this phone.'
    backup.hidden=candidate.system!==1
    if(candidate.system===6)tip.textContent+=' Bluefin will measure both devices and choose where to run CHIP-8.'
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
      let extra=[],payload=data
      if(system===1&&portableBox.checked) {
        const key=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',data)),b=>b.toString(16).padStart(2,'0')).join('')
        const entry=await withSave(key)
        if(current!==generation||closed||mode!==9)return
        if(previous.checked&&!entry.previous){
          tip.textContent='No previous save on this phone. Clear the previous revision option to continue.'
          submit.disabled=select.disabled=false;return
        }
        const battery=(previous.checked?entry.previous:entry.current)??new Uint8Array()
        if(!(battery instanceof Uint8Array)||battery.length>262144||battery.length+data.length>8388608)throw Error()
        portable={key,revision:entry.revision,sequence:0,used:0,bytes:new Uint8Array(262144)}
        extra=word(battery.length)
        payload=new Uint8Array(data.length+battery.length)
        payload.set(data);payload.set(battery,data.length)
      }else if(system===6){
        extra=word(profileChip(data))
        adaptive=data
        probing=true
      }
      upload={data:payload,rom:data.length,extra,system,pos:-1};candidate=undefined
      tip.textContent='Keep this page open until the transfer finishes.'
      module.wakeGameGuest()
    }catch{
      tip.textContent='Check this file, browser storage and the 8 MiB transfer limit.'
      select.disabled=false
    }
  }
  keys.append(file,select,submit,backup,recover,tip)
}
function sendChunk(){
  if(!upload||document.hidden)return new Uint8Array([0])
  const {pos,data,system}=upload,n=data.length
  if(pos===n)return new Uint8Array([0])
  module.wakeGameGuest()
  if(pos<0){
    upload.pos=0
    return new Uint8Array([9,system,...word(upload.rom),...upload.extra])
  }
  const end=Math.min(n,pos+2047),packet=new Uint8Array(1+end-pos)
  packet[0]=10;packet.set(data.subarray(pos,end),1)
  upload.pos=end
  if(end===n||pos%32752===0)status.textContent='Sending to the screen · '+Math.floor(end*100/n)+'%'
  return packet
}
// Store visual preferences only. No invitation, input, controller identity or game data.
const preferenceKey='bluefin.controller.style.v1'
const defaults={skin:'system',size:80,gap:12,left:false,swap:false,vibrate:false,deadzone:35}
function preferences(value){
  const p=value&&typeof value==='object'?value:{}
  const bounded=(v,min,max,fallback)=>Number.isFinite(v)?Math.max(min,Math.min(max,Math.round(v))):fallback
  return {skin:['system','midnight','ivory','arcade'].includes(p.skin)?p.skin:'system',size:bounded(p.size,60,100,80),gap:bounded(p.gap,4,24,12),left:p.left===true,swap:p.swap===true,vibrate:p.vibrate===true,deadzone:bounded(p.deadzone,15,60,35)}
}
let style=preferences(defaults)
try{style=preferences(JSON.parse(localStorage.getItem(preferenceKey)))}catch{}
function saveStyle(){try{localStorage.setItem(preferenceKey,JSON.stringify(style))}catch{}}
let classicLayout=0, selectedPad, availablePads=[]
const skinNames=['classic','sega','pocket','classic','engine']
function applyStyle(){
  keys.dataset.skin=style.skin==='system'?skinNames[classicLayout]:style.skin
  keys.style.setProperty('--pad-size',style.size+'px')
  keys.style.setProperty('--pad-gap',style.gap+'px')
  keys.classList.toggle('left-handed',style.left)
  keys.querySelector('.pad-actions')?.classList.toggle('swapped',style.swap)
}
function syncPhysical(pads){
  let count=0,changed=false
  for(const p of pads||[]){if(!p?.connected||p.mapping!=='standard')continue;if(availablePads[count++]!==p.index)changed=true}
  changed=changed||count!==availablePads.length||!$('#pad-device')?.options.length
  if(changed){
    const available=Array.from(pads).filter(p=>p?.connected&&p.mapping==='standard')
    availablePads=available.map(p=>p.index)
    if(selectedPad===undefined)selectedPad=availablePads[0]
    else if(!availablePads.includes(selectedPad)){selectedPad=null;classic.physical=0;updateClassic()}
    const choice=$('#pad-device')
    if(choice){
      choice.replaceChildren()
      if(selectedPad===null){const option=document.createElement('option');option.value='';option.textContent='Choose a controller';choice.append(option)}
      for(const p of available){const option=document.createElement('option');option.value=String(p.index);option.textContent='Controller '+(p.index+1)+' · '+String(p.id||'Standard gamepad').slice(0,72);choice.append(option)}
      choice.disabled=!available.length
      if(!available.length){const option=document.createElement('option');option.textContent='Connect a Bluetooth controller in device settings';choice.append(option)}
      else choice.value=selectedPad===null?'':String(selectedPad)
    }
  }
  const hint=$('#pad-connection')
  const text=selectedPad!=null&&availablePads.includes(selectedPad)?'Forwarding controller '+(selectedPad+1)+' · Touch controls also work':count?'Touch controller · Choose a physical controller in settings':'Touch controller · Bluetooth controllers connect in device settings'
  if(hint&&hint.textContent!==text)hint.textContent=text
  return physicalClassic(pads,selectedPad,style.deadzone/100)
}
// Tilt is an optional directional input for the current game only.
let tiltEnabled=false, tiltOrigin, tiltSample, tiltAt=0, tiltGeneration=0
function stopTilt(){
  tiltGeneration++;tiltEnabled=false;tiltOrigin=tiltSample=undefined;classic.motion=0
  window.removeEventListener('deviceorientation',tiltInput)
  window.removeEventListener('orientationchange',recenterTilt)
  screen.orientation?.removeEventListener?.('change',recenterTilt)
  const button=$('#pad-tilt');if(button)button.textContent='Enable tilt directions'
}
function recenterTilt(){tiltOrigin=tiltSample=undefined;classic.motion=0;updateClassic()}
function tiltInput(event){
  if(!tiltEnabled||!classic.enabled||!Number.isFinite(event.beta)||!Number.isFinite(event.gamma))return
  tiltAt=performance.now();tiltSample=[event.beta,event.gamma]
  if(!tiltOrigin)tiltOrigin=tiltSample
  const beta=event.beta-tiltOrigin[0],gamma=event.gamma-tiltOrigin[1]
  const angle=((screen.orientation?.angle??window.orientation??0)%360+360)%360
  const [x,y]=angle===90?[beta,-gamma]:angle===270?[-beta,gamma]:angle===180?[-gamma,-beta]:[gamma,beta]
  const next=(x<-12?4:x>12?8:0)|(y<-12?1:y>12?2:0)
  if(classic.motion!==next){classic.motion=next;updateClassic()}
}
async function toggleTilt(){
  if(tiltEnabled){stopTilt();updateClassic();return}
  const current=++tiltGeneration
  const button=$('#pad-tilt')
  if(!('DeviceOrientationEvent' in window)){button.textContent='Tilt unavailable on this device';return}
  try{
    if(typeof DeviceOrientationEvent.requestPermission==='function'&&await DeviceOrientationEvent.requestPermission()!=='granted')throw Error()
    if(closed||mode!==7||current!==tiltGeneration)return
    tiltEnabled=true;tiltOrigin=undefined;tiltSample=undefined;tiltAt=performance.now()
    window.addEventListener('deviceorientation',tiltInput)
    window.addEventListener('orientationchange',recenterTilt)
    screen.orientation?.addEventListener?.('change',recenterTilt)
    button.textContent='Disable tilt directions'
    $('#pad-tilt-help').textContent='Hold the phone comfortably, then choose Center tilt. Tilt at least 12° to move. Touch directions also work.'
  }catch{button.textContent='Tilt permission was declined. Try again'}
}
const classic=new ClassicController()
let controllerSent=-1,controllerAt=0,controllerSeat=0,controllerPaused=false
let ping, roundTrip
function setLayout(profile){
  if(classicLayout!==profile||!keys.dataset.skin){classicLayout=profile;applyStyle()}
  const badge=keys.querySelector('.console-label')
  const title=['Classic console','Master System','Game Gear','SG-1000','PC Engine'][profile]
  if(badge.textContent!==title)badge.textContent=title
  const [a,b,start,select]=[
    ['A','B','Start','Select'],['1','2','Pause'],['1','2','Start'],['1','2'],['I','II','Run','Select']
  ][profile]
  for(const [bit,label] of [[16,a],[4096,b],[1024,controllerSeat&&profile!==0?undefined:start],[2048,controllerSeat&&profile!==0?undefined:select]]){
    const button=keys.querySelector('[data-pad="'+bit+'"]')
    button.hidden=!label
    if(label&&button.textContent!==label){button.textContent=label;button.setAttribute('aria-label',label)}
  }
  const tip=keys.querySelector('.controller-tip')
  const text='Slide on the D-pad. Hold a direction and a button together.'+(roundTrip==null?'':' Connection round trip '+roundTrip+' ms.')
  if(tip.textContent!==text)tip.textContent=text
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
  if(tiltEnabled&&now-tiltAt>300&&classic.motion){classic.motion=0;updateClassic()}
  let pads=[]
  try{pads=navigator.getGamepads?.()||[]}catch{}
  const physical=syncPhysical(pads)
  classic.physical=classic.enabled?physical:0
  if(classic.value!==controllerSent||now-controllerAt>=100)updateClassic()
}
function controllerControls(){
  mode=7;classic.clear();classic.enabled=!document.hidden&&!controllerPaused;controllerSent=-1
  keys.replaceChildren();keys.className='controller';availablePads=[]
  $('main').classList.add('play','controller-mode')
  canvas.hidden=choose.hidden=$('#caption-form').hidden=$('#board').hidden=true
  $('#promote').replaceChildren()
  const badge=document.createElement('div');badge.className='console-label'
  const connection=document.createElement('p');connection.id='pad-connection';connection.className='pad-connection'
  const dpad=document.createElement('div');dpad.className='dpad';dpad.setAttribute('aria-label','Directional pad')
  const actions=document.createElement('div');actions.className='pad-actions'
  const system=document.createElement('div');system.className='pad-system'
  for(const [label,bit,name] of [['↑',1,'Up'],['←',4,'Left'],['↓',2,'Down'],['→',8,'Right'],['B',4096,'B'],['A',16,'A'],['Select',2048,'Select'],['Start',1024,'Start']]){
    const b=document.createElement('button');b.textContent=label;b.dataset.pad=String(bit);b.setAttribute('aria-label',name);b.setAttribute('aria-pressed','false');b.type='button'
    const held=event=>{event.preventDefault();if(!classic.enabled)return;classic.contacts.set(event.pointerId,bit);try{b.setPointerCapture(event.pointerId)}catch{};if(style.vibrate){try{navigator.vibrate?.(8)}catch{}};updateClassic()}
    b.addEventListener('pointerdown',held)
    if(bit<=8)b.addEventListener('pointermove',event=>{
      if(!classic.contacts.has(event.pointerId)||!classic.enabled)return
      const target=document.elementFromPoint(event.clientX,event.clientY)?.closest('[data-pad]')
      const next=target&&dpad.contains(target)?Number(target.dataset.pad):0
      if(classic.contacts.get(event.pointerId)!==next){classic.contacts.set(event.pointerId,next);updateClassic()}
    })
    for(const type of ['pointerup','pointercancel','lostpointercapture'])b.addEventListener(type,event=>{classic.contacts.delete(event.pointerId);updateClassic()})
    b.addEventListener('contextmenu',event=>event.preventDefault())
    b.onkeydown=event=>{if(event.altKey||event.ctrlKey||event.metaKey||event.isComposing)return;if(event.key==='Enter'||event.key===' '){event.preventDefault();if(!classic.enabled)return;classic.keyboard.set('button:'+(event.code||event.key),bit);updateClassic()}}
    b.onkeyup=event=>{if(event.key==='Enter'||event.key===' '){event.preventDefault();classic.keyboard.delete('button:'+(event.code||event.key));updateClassic()}}
    ;(bit<=8?dpad:bit===16||bit===4096?actions:system).append(b)
  }
  const tip=document.createElement('p');tip.className='controller-tip';tip.textContent='Hold directions and buttons together. A paired controller also works. Keyboard: arrows, X, Z, Enter and Space.'
  const settings=document.createElement('details');settings.className='pad-settings'
  settings.innerHTML='<summary>Controller settings</summary><label>Skin <select id="pad-skin"><option value="system">Match console</option><option value="midnight">Midnight</option><option value="ivory">Ivory</option><option value="arcade">Arcade</option></select></label><label><input id="pad-haptics" type="checkbox"> Touch vibration where supported</label><label><input id="pad-left" type="checkbox"> Left-handed layout</label><label>Button size <input id="pad-size" type="range" min="60" max="100" value="80"></label><label>Button spacing <input id="pad-gap" type="range" min="4" max="24" value="12"></label><label>Physical controller <select id="pad-device"></select></label><label>Stick deadzone <input id="pad-deadzone" type="range" min="15" max="60" value="35"></label><p>One physical controller is forwarded to this player. Other players join on their own devices.</p><button id="pad-tilt" type="button">Enable tilt directions</button><button id="pad-center" type="button">Center tilt</button><p id="pad-tilt-help">Tilt is optional. Motion access is requested only when you enable it.</p><button id="pad-swap" type="button">Swap face button positions</button><button id="pad-reset" type="button">Reset controller settings</button>'
  keys.append(badge,dpad,actions,system,connection,tip,settings)
  const fields={'pad-skin':'skin','pad-size':'size','pad-gap':'gap','pad-deadzone':'deadzone','pad-haptics':'vibrate','pad-left':'left'}
  function restore(){for(const [id,key] of Object.entries(fields)){const input=$('#'+id);if(input.type==='checkbox')input.checked=style[key];else input.value=String(style[key])}$('#pad-swap').setAttribute('aria-pressed',String(style.swap));applyStyle()}
  for(const [id,key] of Object.entries(fields))$('#'+id).oninput=event=>{
    const input=event.target
    style=preferences({...style,[key]:input.type==='checkbox'?input.checked:input.type==='range'?Number(input.value):input.value})
    clearClassic();saveStyle();restore()
  }
  $('#pad-swap').onclick=()=>{clearClassic();style.swap=!style.swap;saveStyle();restore()}
  $('#pad-reset').onclick=()=>{stopTilt();clearClassic();style=preferences(defaults);saveStyle();restore()}
  $('#pad-tilt').onclick=toggleTilt
  $('#pad-center').onclick=()=>{tiltOrigin=tiltSample;classic.motion=0;updateClassic()}
  $('#pad-device').onchange=event=>{clearClassic();selectedPad=event.target.value===''?null:Number(event.target.value)}
  restore();syncPhysical([])
}
window.addEventListener('keydown',event=>{
  if(mode!==7||event.altKey||event.ctrlKey||event.metaKey||event.isComposing||
    event.target?.closest?.('input,textarea,select,summary,button,[contenteditable]'))return
  const bit=keyboardClassic[event.key.length===1?event.key.toLowerCase():event.key]
  if(bit){event.preventDefault();if(classic.enabled){classic.keyboard.set(event.code||event.key,bit);updateClassic()}}
})
window.addEventListener('keyup',event=>{
  const source=event.code||event.key
  if(mode!==7||!classic.keyboard.has(source))return
  event.preventDefault();classic.keyboard.delete(source);updateClassic()
})
window.addEventListener('gamepaddisconnected',event=>{if(event.gamepad?.index===selectedPad){selectedPad=null;availablePads=[];classic.physical=0;updateClassic()}})
window.addEventListener('gamepadconnected',()=>{if(mode===7)pollClassic(performance.now())})
window.addEventListener('blur',()=>{classic.enabled=false;clearClassic()})
window.addEventListener('focus',()=>{if(mode===7){classic.enabled=!controllerPaused&&!recovering&&!document.hidden;updateClassic()}})
const choose = $('#choose'), picker = $('input')
let game, last, animation, latest, mask = 0, remoteKeys = 0, paused = false
let selection = 0, arcade, armed = false, active = 0, repeatAt = 0
const pointers = new Map(), keyboard = new Map()
const titles = [
  ['reef', 'Reef Run', 'Steer through the gaps. Action starts or pauses.'],
  ['prism', 'Prism Break', 'Move the paddle. Action serves or pauses.'],
  ['current', 'Current Runner', 'Steer to collect pearls. Action starts or pauses.'],
  ['stars', 'Star Catch', 'Catch crosses and dodge blocks. Action starts or pauses.'],
  ['beacon', 'Beacon Sprint', 'Run left or right. Down stops. Action jumps. Reach the flag.']
]
const layout = document.createElement('button')
layout.hidden = true
layout.style.marginTop = '12px'
keys.after(layout)
let directions = false
const feedback = document.createElement('button')
feedback.hidden = true
feedback.style.marginTop = '12px'
feedback.textContent = 'Touch feedback off'
feedback.setAttribute('aria-pressed', 'false')
layout.after(feedback)
let vibrating = false
function vibrate(duration) {
  try { navigator.vibrate?.(duration) } catch {}
}
feedback.onclick = () => {
  if (!playing()) return
  vibrating = !vibrating
  feedback.textContent = 'Touch feedback ' + (vibrating ? 'on' : 'off')
  feedback.setAttribute('aria-pressed', String(vibrating))
  if (vibrating) vibrate(12)
  else vibrate(0)
}
function touchFeedback() {
  if (vibrating && playing()) vibrate(12)
}

const settings = document.createElement('button')
settings.hidden = true
settings.textContent = 'Controller settings'
settings.setAttribute('aria-expanded', 'false')
settings.style.marginTop = '12px'
feedback.after(settings)
const options = document.createElement('fieldset')
options.hidden = true
options.style.cssText = 'border:1px solid #42647a;border-radius:16px;padding:14px;margin:12px 0;text-align:left'
settings.after(options)
const legend = document.createElement('legend')
legend.textContent = 'Touch controller'
options.append(legend)
const config = {position:'center',size:'normal',action:5}
function preference(title, values) {
  const label = document.createElement('label')
  label.style.cssText = 'display:block;margin:8px 0'
  label.append(title + ' ')
  const select = document.createElement('select')
  select.setAttribute('aria-label',title)
  select.style.cssText = 'font:inherit;max-width:100%;padding:8px;border-radius:8px'
  for (const [value,text] of values) {
    const option = document.createElement('option')
    option.value = value
    option.textContent = text
    select.append(option)
  }
  label.append(select)
  options.append(label)
  return select
}
const position = preference('Direction pad position', [['center','Center'],['left','Left'],['right','Right']])
const size = preference('Button size', [['normal','Standard'],['large','Large']])
const actionKey = preference('Action key', [0,1,3,5,7,9,10,11,12,13,14,15].map(n=>[String(n),n.toString(16).toUpperCase()]))
actionKey.value = '5'
const explanation = document.createElement('p')
explanation.textContent = 'Changing or resetting controls releases pressed buttons. Action key applies to the direction pad for CHIP-8. Arcade games use their own action.'
options.append(explanation)
const reset = document.createElement('button')
reset.textContent = 'Reset controls'
options.append(reset)
function configure() {
  if (!playing()) return
  releaseInputs()
  config.position = position.value
  config.size = size.value
  config.action = Number(actionKey.value)
  buttons(directions)
}
for (const select of [position,size,actionKey]) select.onchange = configure
reset.onclick = () => {
  if (!playing()) return
  position.value = 'center'
  size.value = 'normal'
  actionKey.value = '5'
  configure()
}
settings.onclick = () => {
  if (!playing()) return
  releaseInputs()
  options.hidden = !options.hidden
  settings.setAttribute('aria-expanded', String(!options.hidden))
}
function selectedAction() { return arcade ? 5 : config.action }

const focused = () => !document.hidden && document.hasFocus()
const playing = () => !closed && !paused && focused() && (mode === 2 || mode === 3 && !!game)
function releaseInputs() {
  mask = remoteKeys = active = repeatAt = 0
  pointers.clear()
  keyboard.clear()
  if (vibrating) vibrate(0)
  armed = false
  game?.release?.()
  last = performance.now()
}

function press(bits) {
  if (!playing() || !bits) return
  if (mode === 3) mask |= bits
  else {
    remoteKeys |= bits
    module.wakeGameGuest?.()
  }
}

// One bounded press set per animation tick. Repeat directions at the same
// cadence as native Games. Actions stay edges. A controller must return to
// neutral after entry, blur, pause or removal before it can supply input.
function samplePad(now = performance.now()) {
  if (!playing()) return
  const held = module.gameGuestButtons?.() ?? 0
  if (!held) armed = true
  let bits = 0
  if (armed) {
    if (held & 1) bits |= 1 << 2
    if (held & 2) bits |= 1 << 8
    if (held & 4) bits |= 1 << 4
    if (held & 8) bits |= 1 << 6
    if (held & 16) bits |= 1 << selectedAction()
  }
  for (const value of pointers.values()) bits |= value
  for (const value of keyboard.values()) bits |= value
  // Opposing directions from different sources resolve to neutral. A raw
  // hex keypad retains arbitrary simultaneous keys for CHIP-8 programs.
  if (directions) {
    if ((bits & 0x104) === 0x104) bits &= ~0x104
    if ((bits & 0x50) === 0x50) bits &= ~0x50
  }
  const edge = bits & ~active
  if (bits !== active) repeatAt = now + 340
  active = bits
  const movement = directions ? bits & (arcade?.[0] === 'beacon' ? 0x150 : 0x154) : 0
  if (edge) press(edge)
  else if (movement && now >= repeatAt) {
    repeatAt = now + 140
    press(movement)
  }
}

function gameStatus() {
  status.textContent = paused ? 'Paused on the other screen.' :
    arcade ? arcade[2] : 'Playing on the other screen. Keep this page open.'
}

function startGame(next, title) {
  selection++
  game = next
  arcade = title
  latest = undefined
  releaseInputs()
  choose.hidden = true
  $('h1').textContent = title?.[1] ?? 'CHIP-8'
  gameStatus()
  buttons(!!arcade)
}

choose.onclick = () => picker.click()
picker.onchange = async () => {
  const file = picker.files[0]
  picker.value = ''
  if (!file || closed || mode !== 3 || game) return
  const attempt = ++selection
  try {
    if (!/\.ch8$/i.test(file.name) || file.size < 2 || file.size > 3584) throw Error()
    const bytes = new Uint8Array(await file.arrayBuffer())
    if (attempt !== selection || closed || mode !== 3) return
    if (bytes.length !== file.size) throw Error()
    startGame(new module.PocketGame(bytes))
  } catch {
    if (attempt === selection) status.textContent = 'Choose a classic CHIP-8 file up to 3,584 bytes.'
  }
}
// Compute follows the display refresh rate. A congested connection reads only
// the newest screen, so stale video frames never accumulate in an app queue.
function advance(now) {
  animation = requestAnimationFrame(advance)
  pollClassic(now)
  samplePad(now)
  if (game && mode === 3) {
    const delta = Math.min(50, Math.max(0, now - last))
    last = now
    if (!playing()) { mask = 0; return }
    const frame = game.step(delta, mask)
    mask = 0
    if (frame.length === 257) {
      if (!latest || frame.some((value,i) => value !== latest[i])) {
        latest = frame
        module.wakeGameGuest?.()
      }
      return
    }
    close()
    status.textContent = 'Game stopped. Scan a fresh invitation to choose another program.'
  }
}
function send() {
  if (closed) return null
  if(reply){const packet=reply;reply=undefined;module.wakeGameGuest();return packet}
  if(mode===9&&probing){
    if(probing==='waiting')return new Uint8Array([0])
    probing='waiting';return new Uint8Array([11])
  }
  if(mode===9)return sendChunk()
  if(mode===7){
    if(document.hidden||controllerPaused||!document.hasFocus())classic.enabled=false
    controllerSent=classic.value;controllerAt=performance.now()
    const frame=classic.packet()
    if(frame[2]%16===0)ping=[frame[1],frame[2],controllerAt]
    return frame
  }
  if (document.hidden || ((mode === 2 || mode === 3) && !focused())) return new Uint8Array([0])
  if (game && mode === 3) return paused ? new Uint8Array([0]) : latest ?? new Uint8Array([0])
  if (mode === 2 && remoteKeys) {
    const frame = new Uint8Array(screenFrame===undefined?[4,remoteKeys>>8,remoteKeys&255]:
      [14,screenFrame>>8,screenFrame&255,remoteKeys>>8,remoteKeys&255])
    remoteKeys = 0
    return frame
  }
  return new Uint8Array(pending.shift() ?? [0])
}

function finish(message) {
  resetUpload()
  portable=adaptive=reply=probing=screenFrame=undefined
  $('#save-state')?.remove()
  ping=roundTrip=undefined
  cancelAnimationFrame(animation)
  latest = undefined
  stopTilt();classic.clear();classic.enabled=false;controllerSent=-1
  keys.className='';keys.style.removeProperty('--pad-size');keys.style.removeProperty('--pad-gap');delete keys.dataset.skin;availablePads=[];selectedPad=undefined
  selection++
  releaseInputs()
  arcade = undefined
  layout.hidden = feedback.hidden = settings.hidden = options.hidden = true
  settings.setAttribute('aria-expanded', 'false')
  config.position = position.value = 'center'
  config.size = size.value = 'normal'
  config.action = 5
  actionKey.value = '5'
  vibrating = false
  feedback.textContent = 'Touch feedback off'
  feedback.setAttribute('aria-pressed', 'false')
  keys.style.gridTemplateColumns = ''
  keys.classList.remove('hex')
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

function buttons(directional) {
  directions = directional
  feedback.hidden = typeof navigator.vibrate !== 'function'
  settings.hidden = false
  actionKey.disabled = !!arcade
  actionKey.value = String(selectedAction())
  layout.hidden = !!arcade
  layout.textContent = directional ? 'Show hex keypad' : 'Show direction pad'
  keys.replaceChildren()
  keys.classList.add('hex')
  keys.style.gridTemplateColumns = directional ? (config.position === 'center' ? 'repeat(3,1fr)' : 'repeat(4,1fr)') : ''
  const action = selectedAction().toString(16).toUpperCase()
  const labels = directional ? ['2', '4', action, '6', '8'] : Array.from('123C456D789EA0BF')
  const names = {2:'↑', 4:'←', [action]:'Action', 6:'→', 8:'↓'}
  const accessible = {2:'Up', 4:'Left', [action]:'Action', 6:'Right', 8:'Down'}
  for (const label of labels) {
    const bit = 1 << parseInt(label, 16)
    const button = document.createElement('button')
    button.textContent = directional ? names[label] : label
    if (directional) {
      button.setAttribute('aria-label', accessible[label])
      button.style.minHeight = config.size === 'large' ? '18dvh' : '12dvh'
      const center = config.position === 'right' ? 3 : 2
      button.style.gridRow = label === '2' ? '1' : label === '8' ? '3' : '2'
      button.style.gridColumn = String(label === '4' ? center-1 : label === '6' ? center+1 :
        label === action ? (config.position === 'left' ? 4 : config.position === 'right' ? 1 : 2) : center)
      button.style.padding = '.4rem'
    } else {
      button.style.minHeight = config.size === 'large' ? '12dvh' : '8dvh'
    }
    button.style.touchAction = 'none'
    button.addEventListener('pointerdown', event => {
      if (event.button !== 0 || !playing()) return
      button.setPointerCapture(event.pointerId)
      pointers.set(event.pointerId, bit)
      touchFeedback()
      samplePad()
    })
    const release = event => {
      pointers.delete(event.pointerId)
      samplePad()
    }
    button.addEventListener('pointerup', release)
    button.addEventListener('pointercancel', event => {
      pointers.delete(event.pointerId)
      // A cancelled gesture must not leave an unsent press in the packet.
      mask &= ~bit
      remoteKeys &= ~bit
      samplePad()
    })
    button.addEventListener('lostpointercapture', release)
    // Keyboard and accessibility activation have no preceding pointerdown.
    button.addEventListener('click', event => {
      if (event.detail === 0) { press(bit); touchFeedback() }
    })
    keys.append(button)
  }
}
layout.onclick = () => {
  if (!playing()) return
  releaseInputs()
  buttons(!directions)
}

function controls(kind) {
  mode = kind
  // Old guests stay on fixed-length frames. A legacy host sees a no-op.
  if (kind === 2 && module.keypadTimingVersion?.() === 1) {
    pending.push([4, 0, 0])
    module.wakeGameGuest()
  }
  keys.replaceChildren()
  $('main').classList.add('play')
  canvas.hidden = kind !== 2
  if (kind === 3) {
    if (game) { startGame(game); return }
    $('h1').textContent = 'Play from this phone'
    status.textContent = 'Choose a game to run here. The other screen gets pixels and can press game keys. Keep this page open. Only use files you have permission to play.'
    choose.hidden = false
    for (const title of titles) {
      const button = document.createElement('button')
      button.textContent = title[1]
      button.style.fontSize = '1.05rem'
      button.style.minHeight = '64px'
      button.onclick = () => {
        if (closed || mode !== 3 || game) return
        startGame(module.PocketArcade.choose(title[0]), title)
      }
      keys.append(button)
    }
    return
  }
  if (kind === 2) {
    buttons(false)
    return
  }
  Array.from('ABCD').forEach((label, i) => {
    const button = document.createElement('button')
    button.textContent = label
    button.addEventListener('click', () => {
      pending = [[1, round, i + 1]]
      for (const key of keys.children) key.setAttribute('aria-pressed', String(button === key))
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
  if(frame[0]===11&&mode===9&&adaptive&&probing==='waiting'){
    probing=false
    reply=new Uint8Array([11]);module.wakeGameGuest();return
  }
  if(frame[0]===12){
    receiveSave(frame).catch(()=>close())
    return
  }
  if(mode===9&&adaptive&&(frame[0]===2||frame[0]===3)){
    if(frame[0]===3){
      game=new module.PocketGame(adaptive);last=performance.now()
    }
    resetUpload();adaptive=undefined;mode=0;keys.className=''
  }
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
    if(portable&&!$('#save-state')){
      const label=document.createElement('p');label.id='save-state'
      label.textContent='Phone saves on · Pause to save progress'
      status.after(label)
    }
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
    const nextPaused = frame[3] === 1
    if (paused !== nextPaused) releaseInputs()
    paused = nextPaused
    if (game) {
      gameStatus()
      if (playing()) mask |= (frame[1] << 8) | frame[2]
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
    screenFrame=frame.length===259?(frame[257]<<8)|frame[258]:undefined
    $('h1').textContent = 'Remote keypad'
    status.textContent = directions ? 'Use touch, arrow keys or a gamepad. Hold a direction to move. Action presses 5.' : 'Use touch, 0–9 and A–F, or a gamepad. Switch to the direction pad for arcade controls.'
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
  if(!portable&&(mode===7||retries>0)&&retries<3){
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
function keyboardBit(event) {
  if (['Space','Enter'].includes(event.code) && event.target?.closest?.('button') && !keys.contains(event.target)) return -1
  if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing ||
      event.target?.closest?.('input,textarea,select,[contenteditable]')) return -1
  if (directions) return ({ArrowUp:2,ArrowLeft:4,ArrowRight:6,ArrowDown:8,Space:selectedAction(),Enter:selectedAction()})[event.code] ?? -1
  const key = event.key?.toUpperCase()
  return /^[0-9A-F]$/.test(key ?? '') ? parseInt(key,16) : -1
}
window.addEventListener('keydown', event => {
  if (!playing() || event.repeat) return
  const key = keyboardBit(event)
  if (key < 0 || !Number.isInteger(key)) return
  event.preventDefault()
  keyboard.set(event.code, 1 << key)
  samplePad()
})
window.addEventListener('keyup', event => {
  if (!keyboard.has(event.code)) return
  event.preventDefault()
  keyboard.delete(event.code)
  samplePad()
})
window.addEventListener('blur', releaseInputs)
window.addEventListener('gamepaddisconnected', releaseInputs)
document.addEventListener('visibilitychange', () => {
  pending = []
  clearClassic()
  releaseInputs()
  last = performance.now()
  module?.wakeGameGuest?.()
})
if (!/^bfg1-[A-Za-z0-9_-]{128}$/.test(code) || window.top !== window || !isSecureContext) {
  closed = true
  finish('Scan a fresh game invitation from Bluefin.')
} else {
  join.onclick = connect
}
