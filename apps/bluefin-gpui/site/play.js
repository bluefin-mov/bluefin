// The fragment is never included in a request. Remove it from history before loading Connect.
const code = location.hash.slice(1)
history.replaceState(null, '', location.pathname)
const $ = selector => document.querySelector(selector)
const status = $('#status'), join = $('#join'), leave = $('#leave'), keys = $('#keys')
const canvas = $('canvas'), context = canvas.getContext('2d')
const pixels = context.createImageData(64, 32)
let mode = 0, round = 0, closed = false
let pending = []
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
  if (document.hidden || ((mode === 2 || mode === 3) && !focused())) return new Uint8Array([0])
  if (game && mode === 3) return paused ? new Uint8Array([0]) : latest ?? new Uint8Array([0])
  if (mode === 2 && remoteKeys) {
    const frame = new Uint8Array([4, remoteKeys >> 8, remoteKeys & 255])
    remoteKeys = 0
    return frame
  }
  return new Uint8Array(pending.shift() ?? [0])
}

function finish(message) {
  cancelAnimationFrame(animation)
  latest = undefined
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
  $('main').classList.remove('play')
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
  keys.replaceChildren()
  $('main').classList.add('play')
  canvas.hidden = kind !== 2
  if (kind === 3) {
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
  if (!closed) finish('Connection ended. Check the host is still inviting players.')
}
function close() {
  closed = true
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
  releaseInputs()
  module?.wakeGameGuest?.()
})
if (!/^bfg1-[A-Za-z0-9_-]{128}$/.test(code) || window.top !== window || !isSecureContext) {
  closed = true
  finish('Scan a fresh game invitation from Bluefin.')
} else {
  join.onclick = connect
}
