import './install.js'
import { launch } from './startup.js'
import { openProfile, profileExists } from './vault.js'
import { startStream, stopStream } from './streams.js'

import { controls } from './playback.js'
const transport = controls(globalThis, async file => (await import('./bluefin_gpui.js')).localQuality(file))
globalThis.bluefinPlaying = transport.attach
globalThis.bluefinStopped = transport.clear
globalThis.bluefinCanRoute = transport.canRoute
globalThis.bluefinRoute = transport.route
globalThis.bluefinCanShare = transport.canShare
globalThis.bluefinShare = transport.share
globalThis.bluefinFileOpened = transport.fileOpened
globalThis.bluefinFileClosed = transport.fileClosed
globalThis.bluefinUseHls = video => !('webkitShowPlaybackTargetPicker' in video) &&
  video.canPlayType('application/vnd.apple.mpegurl') === 'maybe' &&
  !!globalThis.MediaSource?.isTypeSupported('video/mp4; codecs="avc1.42E01E"')
globalThis.bluefinLoadHls = () => import('./hls.min.js')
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

const meter = document.querySelector('#load-progress')
const restart = document.querySelector('#restart')
const gate = document.querySelector('#gate')
const manifest = {size:MODULE_BYTES, unpacked:MODULE_UNPACKED, digest:'MODULE_DIGEST'}
let reload = false
let closing = false

const ui = {
  stage(name, text) {
    meter.removeAttribute('value')
    hint.textContent = text
    label.textContent = name === 'download' ? 'Opening bluefin…' : 'Starting bluefin…'
  },
  progress(bytes, total, attempt) {
    const message = bytes ? 'Downloading the player' : attempt ? 'Reconnecting…' : ''
    if (message && hint.textContent !== message) hint.textContent = message
    const percent = Math.floor(100 * bytes / total)
    if (meter.hasAttribute('value') && meter.value === percent) return
    meter.value = percent
    label.textContent = (bytes / 1e6).toFixed(1) + ' of ' + (total / 1e6).toFixed(1) + ' MB'
  }
}

async function start(retry) {
  button.disabled = true
  existing.hidden = true
  gate.setAttribute('data-opening', '')
  meter.hidden = false
  notice.textContent = ''
  restart.hidden = true
  const timer = setTimeout(() => { restart.hidden = false }, 6000)
  const result = await launch(manifest, ui, retry)
  clearTimeout(timer)
  if (closing) return
  if (result.ready) {
    gate.remove()
    return
  }
  gate.removeAttribute('data-opening')
  meter.hidden = true
  restart.hidden = false
  reload = result.reload
  hint.textContent = 'Your profile is saved on this device.'
  notice.textContent = {
    download: 'The download stopped. Check your connection and try again.',
    interface: 'The app files did not load. Reload for the latest version.',
    compile: 'The player could not start. Try again or reopen this tab.',
    graphics: 'The graphics or controls did not start. Reload to try again.'
  }[result.stage]
  label.textContent = reload ? 'Reload' : 'Try again'
  restart.hidden = reload
  button.disabled = false
}

async function lock() {
  if (closing) return
  closing = true
  document.body.style.visibility = 'hidden'
  await vault?.flush()
  location.reload()
}

restart.addEventListener('click', lock)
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
  if (vault) return reload ? lock() : start(true)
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
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/media-worker.js', { scope: '/' }).catch(() => {
      document.querySelector('#media-status').textContent = 'Secure media playback is unavailable in this browser.'
    })
  }
  await start(false)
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
