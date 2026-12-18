import './install.js'
import { installRelease } from './release.js'
import { launch } from './startup.js'
import { openProfile, profileState, profileChanged } from './vault.js'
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

let signedSession
let vault

function ready() {
  const state = profileState()
  existing.hidden = state === 'passkey'
  label.textContent = signedSession ? 'Continue for this session' :
    state === 'new' ? 'Create a passkey' :
    state === 'pending' ? 'Finish with passkey' : 'Unlock with passkey'
  hint.textContent = signedSession ? 'Passkey verified. This provider can’t encrypt a saved profile. Settings and connections will last only until you reload or lock.' :
    state === 'pending' ? 'Confirm the passkey you just created to finish setup.' :
    state === 'temporary' ? 'Sign in with your passkey for a temporary session.' :
    state === 'passkey' ? 'Welcome back.' :
      'A private player for your movies, music, books, podcasts and live TV.'
  button.disabled = false
  existing.disabled = false
}

const meter = document.querySelector('#load-progress')
const restart = document.querySelector('#restart')
const gate = document.querySelector('#gate')
const manifest = {size:MODULE_BYTES, unpacked:MODULE_UNPACKED, digest:'MODULE_DIGEST', raw:'MODULE_RAW', delta:MODULE_PATCH}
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
  hint.textContent = vault.temporary ? 'Signed in for this session.' : 'Your profile is saved on this device.'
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
  document.documentElement.setAttribute('data-arriving', '')
  await vault?.flush()
  location.reload()
}

installRelease(ROOM_HASHES, lock, () => !vault && !signedSession && !invitation && !button.disabled)
restart.addEventListener('click', lock)
window.addEventListener('bluefin-lock', lock)
window.addEventListener('storage', event => {
  if ((vault || signedSession) && profileChanged(event.key)) void lock()
  else if (!vault && !button.disabled && profileChanged(event.key)) location.reload()
})
window.addEventListener('pagehide', () => {
  document.documentElement.setAttribute('data-arriving', '')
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
    const accepted = !discover && signedSession && performance.now() < signedSession.expires
    const session = signedSession
    signedSession = null
    const profile = accepted ? session.profile : await openProfile(() => {
      document.querySelector('#media-status').textContent = 'Preferences could not be saved. Reload to reopen the saved profile.'
    }, discover)
    if (profile.pending) return ready()
    if (profile.temporary && !accepted) {
      signedSession = {profile, expires:performance.now() + 60000}
      return ready()
    }
    vault = profile
    Object.defineProperties(globalThis, {
      bluefinPreferences: { value: vault.preferences },
      bluefinConnectStorage: { value: vault.connect }
    })
  } catch (error) {
    try { ready() } catch {
      label.textContent = 'Profile unavailable'
      notice.textContent = 'Check site storage and reload. Your saved data has not been replaced.'
      return
    }
    notice.textContent = error.name === 'NotSupportedError' ?
      (profileState() === 'passkey' ? 'Your saved profile needs the original passkey and a provider that supports PRF encryption.' :
        'This provider couldn’t verify a profile key. Use a compatible passkey or a different passkey manager.') :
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
  } else if (!globalThis.PublicKeyCredential || !navigator.credentials?.get || !navigator.credentials.create ||
      !globalThis.crypto?.subtle || !navigator.locks ||
      !globalThis.DecompressionStream || !globalThis.WebAssembly) {
    label.textContent = 'Passkeys required'
    notice.textContent = 'Use a current browser with passkeys and WebAssembly enabled.'
  } else {
    ready()
  }
} catch {
  label.textContent = 'Storage unavailable'
  notice.textContent = 'Allow site storage for bluefin and reload.'
}

// The stylesheet and the passkey controller may finish in either order.
const theme = document.querySelector('#bluefin-theme')
function reveal() {
  theme.media = 'all'
  document.documentElement.removeAttribute('data-arriving')
  window.dispatchEvent(new Event('bluefin-ready'))
}
if (theme.sheet) reveal()
else theme.addEventListener('load', reveal, {once:true})
