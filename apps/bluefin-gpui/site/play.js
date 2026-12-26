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

function receive(frame) {
  if (closed) return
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
