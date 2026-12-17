import './install.js'
import { openProfile, profileExists } from './vault.js'
import { startStream, stopStream } from './streams.js'

import { controls } from './playback.js'
const transport = controls(globalThis)
globalThis.bluefinPlaying = transport.attach
globalThis.bluefinStopped = transport.clear
globalThis.bluefinCanRoute = transport.canRoute
globalThis.bluefinRoute = transport.route
globalThis.bluefinCanShare = transport.canShare
globalThis.bluefinShare = transport.share
globalThis.bluefinFileOpened = transport.fileOpened
globalThis.bluefinFileClosed = transport.fileClosed
globalThis.bluefinStartStream = startStream
globalThis.bluefinStopStream = stopStream

// Native video can fail after GPUI's last paint, including while still paused.
document.addEventListener('error', event => {
  const video = event.target
  if (video instanceof HTMLVideoElement && !video.hidden && video.isConnected && video.error) {
    document.querySelector('#media-status').textContent = 'This stream is unavailable. Go back to choose another title.'
  }
}, true)

let invitation = ''
if (location.hash.startsWith('#bluefin-connect=')) {
  invitation = location.hash.slice('#bluefin-connect='.length)
}
if (location.hash || location.search) {
  try { history.replaceState(null, '', location.pathname) } catch { invitation = '' }
}
globalThis.takeBluefinLaunch = () => {
  const value = invitation
  invitation = ''
  return value
}

const button = document.querySelector('#unlock')
const hint = document.querySelector('#hint')
const notice = document.querySelector('#notice')
const label = button.querySelector('span')
const existing = document.querySelector('#existing')
document.querySelector('#about').onclick = () => document.querySelector('#privacy').showModal()

let draft
let vault

function ready() {
  const saved = profileExists()
  existing.hidden = Boolean(saved || draft)
  label.textContent = draft || saved ? 'Unlock with passkey' : 'Create a passkey'
  hint.textContent = saved ? 'Welcome back.' :
    draft ? 'Use the passkey you just created to finish setup.' :
      'A private player for your movies, music, books, podcasts and live TV.'
  button.disabled = false
  existing.disabled = false
}

async function start() {
  const asset = path => new URL(path, import.meta.url)
  const [bindings, response] = await Promise.all([
    import('./bluefin_gpui.js'),
    fetch(asset('bluefin.wasm.bin'), { credentials: 'omit', mode: 'same-origin', redirect: 'error', integrity: 'MODULE_DIGEST' })
  ])
  if (!response.ok || !response.body) throw Error('Download failed')
  const module_or_path = new Response(response.body.pipeThrough(new DecompressionStream('gzip')), {
    headers: { 'Content-Type': 'application/wasm' }
  })
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/media-worker.js', { scope: '/' }).catch(() => {
      document.querySelector('#media-status').textContent = 'Secure media playback is unavailable in this browser.'
    })
  }
  await bindings.default({ module_or_path })
  document.querySelector('#gate').remove()
}

async function lock() {
  document.body.style.visibility = 'hidden'
  await vault?.flush()
  location.reload()
}

window.addEventListener('bluefin-lock', lock)
window.addEventListener('storage', event => {
  if (vault && (!event.key || event.key === 'bluefin.browser.v1')) void lock()
})
window.addEventListener('pagehide', () => {
  document.body.style.visibility = 'hidden'
})
window.addEventListener('pageshow', event => { if (event.persisted) location.reload() })

button.addEventListener('click', () => enter(false))
existing.addEventListener('click', () => enter(true))

async function enter(discover) {
  if (button.disabled) return
  if (vault) return lock()
  button.disabled = true
  existing.disabled = true
  label.textContent = 'Waiting for passkey…'
  notice.textContent = ''
  try {
    const profile = await openProfile(draft, () => {
      document.querySelector('#media-status').textContent = 'Preferences could not be saved. Reload to reopen the saved profile.'
    }, discover)
    if (profile.draft) {
      draft = profile.draft
      return ready()
    }
    vault = profile
    draft = undefined
    Object.defineProperties(globalThis, {
      bluefinPreferences: { value: vault.preferences },
      bluefinConnectStorage: { value: vault.connect }
    })
  } catch (error) {
    ready()
    notice.textContent = error.name === 'NotSupportedError' ?
      'Use a passkey manager that supports PRF encryption.' :
      error.name === 'NotAllowedError' ? 'Passkey request cancelled. Try again.' :
      'Couldn’t unlock this profile. Check your passkey and site storage, then try again.'
    return
  }
  existing.hidden = true
  label.textContent = 'Opening bluefin…'
  hint.textContent = 'The first download may take a moment.'
  try {
    await start()
  } catch {
    notice.textContent = 'bluefin could not start. Check your connection and browser graphics support.'
    label.textContent = 'Reload'
    button.disabled = false
  }
}

try {
  if (!isSecureContext || window.top !== window || !['bluefin.mov', 'localhost', '127.0.0.1'].includes(location.hostname)) {
    label.textContent = 'Open bluefin.mov'
    notice.textContent = 'Only the official secure address can open this profile.'
  } else if (!globalThis.PublicKeyCredential || !navigator.credentials || !navigator.locks ||
      !globalThis.DecompressionStream || !globalThis.WebAssembly) {
    label.textContent = 'Browser update needed'
    notice.textContent = 'Use a current browser with passkeys, PRF and WebAssembly.'
  } else {
    ready()
  }
} catch {
  label.textContent = 'Storage unavailable'
  notice.textContent = 'Allow site storage for bluefin and reload.'
}
