import './install.js'
import { launch } from './startup.js'
import { openProfile, openWithPhrase, profileState } from './vault.js'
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

const alternative = document.querySelector('#passphrase')
const dialog = document.querySelector('#phrase-dialog')
const form = document.querySelector('#phrase-form')
const secret = document.querySelector('#phrase')
const repeat = document.querySelector('#repeat')
const portable = document.querySelector('meta[name="bluefin-player"]')?.content === 'portable'
const passkeys = !portable && Boolean(globalThis.PublicKeyCredential && navigator.credentials?.get && navigator.credentials.create)
let preferPhrase = !passkeys
let phraseMode = false
let creatingPhrase = false
let vault

function ready() {
  let state
  try { state = profileState() } catch {
    label.textContent = 'Profile unavailable'
    notice.textContent = 'Check site storage and reload. Your saved data has not been replaced.'
    button.disabled = true
    existing.hidden = alternative.hidden = true
    return
  }
  const saved = state === 'passkey' || state === 'phrase'
  phraseMode = state === 'phrase' || (!saved && preferPhrase)
  existing.hidden = saved || !passkeys
  alternative.hidden = saved || phraseMode
  label.textContent = phraseMode ? (saved ? 'Unlock with passphrase' : 'Create a passphrase') :
    state === 'new' ? 'Create a passkey' : state === 'pending' ? 'Finish with passkey' : 'Unlock with passkey'
  hint.textContent = saved ? 'Welcome back.' :
    state === 'pending' && !phraseMode ? 'Confirm the passkey you just created to finish setup.' :
    phraseMode ? 'Protect this browser profile with a private passphrase.' :
      'A private player for your movies, music, books, podcasts and live TV.'
  button.disabled = state === 'passkey' && !passkeys
  if (button.disabled) notice.textContent = 'Enable passkeys in this browser to unlock your saved profile.'
  existing.disabled = alternative.disabled = false
}

function askPhrase() {
  if (button.disabled || dialog.open) return
  creatingPhrase = profileState() !== 'phrase'
  form.reset()
  repeat.disabled = !creatingPhrase
  repeat.parentElement.hidden = !creatingPhrase
  secret.autocomplete = creatingPhrase ? 'new-password' : 'current-password'
  document.querySelector('#phrase-title').textContent = creatingPhrase ? 'Create a passphrase' : 'Unlock your profile'
  document.querySelector('#phrase-help').textContent = creatingPhrase ?
    'Use at least 16 characters. Save it somewhere safe. It encrypts this browser’s profile and cannot be reset.' :
    'Enter the passphrase for this browser.'
  document.querySelector('#phrase-submit').textContent = creatingPhrase ? 'Create profile' : 'Unlock'
  dialog.showModal()
  secret.focus()
}
dialog.onclose = () => { form.reset(); repeat.setCustomValidity('') }
repeat.oninput = secret.oninput = () => repeat.setCustomValidity('')
form.onsubmit = event => {
  event.preventDefault()
  if (creatingPhrase && repeat.value !== secret.value) {
    repeat.setCustomValidity('Enter the same passphrase twice.')
    repeat.reportValidity()
    return
  }
  const value = secret.value
  form.reset()
  dialog.close()
  void enter(false, value)
}
alternative.onclick = askPhrase
document.querySelector('#phrase-close').onclick = () => dialog.close()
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
  existing.hidden = alternative.hidden = true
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

button.addEventListener('click', () => !vault && phraseMode ? askPhrase() : enter(false))
existing.addEventListener('click', () => enter(true))

async function enter(discover, phrase) {
  if (button.disabled) return
  if (vault) return reload ? lock() : start(true)
  button.disabled = true
  existing.disabled = alternative.disabled = true
  label.textContent = phrase ? 'Unlocking…' : 'Waiting for passkey…'
  notice.textContent = ''
  try {
    const conflict = () => {
      document.querySelector('#media-status').textContent = 'Preferences could not be saved. Reload to reopen the saved profile.'
    }
    const profile = phrase ? await openWithPhrase(phrase, creatingPhrase, conflict) :
      await openProfile(conflict, discover)
    if (profile.pending) return ready()
    vault = profile
    Object.defineProperties(globalThis, {
      bluefinPreferences: { value: vault.preferences },
      bluefinConnectStorage: { value: vault.connect }
    })
  } catch (error) {
    const unsupported = error.name === 'NotSupportedError'
    if (unsupported) preferPhrase = true
    ready()
    if (button.disabled) return
    notice.textContent = phrase ? 'Couldn’t open the profile. Check the passphrase and site storage.' :
      unsupported ? (phraseMode ? 'This passkey can’t encrypt a profile here. Use a passphrase or choose another existing passkey.' :
        'This provider did not return the encryption key. Use the original passkey with a provider that supports PRF.') :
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
  } else if (!globalThis.crypto?.subtle || !navigator.locks ||
      !globalThis.DecompressionStream || !globalThis.WebAssembly) {
    label.textContent = 'Browser update needed'
    notice.textContent = 'Use a current browser with secure storage and WebAssembly.'
  } else {
    ready()
    // Absence of capability information is not a negative result.
    if (passkeys && PublicKeyCredential.getClientCapabilities) {
      PublicKeyCredential.getClientCapabilities().then(caps => {
        if (caps['extension:prf'] === false && !button.disabled && !vault && profileState() === 'new') {
          preferPhrase = true
          ready()
        }
      }).catch(() => {})
    }
  }
} catch {
  label.textContent = 'Storage unavailable'
  notice.textContent = 'Allow site storage for bluefin and reload.'
}
