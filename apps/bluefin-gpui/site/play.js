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
  cancelAnimationFrame(animation)
  latest = undefined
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
document.addEventListener('visibilitychange', () => {
  pending = []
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
