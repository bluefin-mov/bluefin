import './install.js'
import { installRelease } from './release.js'
import { prepare } from './startup.js'
import { openProfile, profileState, profileChanged, readBackup } from './vault.js'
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
const restore = document.querySelector('#restore')
const file = document.querySelector('#backup-file')
let backup
let vault

function ready() {
  const state = profileState()
  existing.hidden = state === 'passkey'
  if (state !== 'new') backup = null
  restore.hidden = state !== 'new' || !!backup || !!signedSession
  restore.disabled = false
  existing.textContent = backup ? 'Cancel restore' : 'Use existing passkey'
  label.textContent = backup ? 'Restore with passkey' : signedSession ? 'Continue for this session' :
    state === 'new' ? 'Create a passkey' :
    state === 'pending' ? 'Finish with passkey' : 'Unlock with passkey'
  hint.textContent = backup ? 'Recover this lost profile with its original passkey. If the other device is still in use, link it with Connect instead.' : signedSession ? 'Passkey verified. This provider can’t encrypt a saved profile. Settings and connections will last only until you reload or lock.' :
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

let pending

async function start(retry) {
  button.disabled = true
  restore.hidden = true
  existing.hidden = true
  notice.textContent = ''
  restart.hidden = true
  const task = pending || prepare(manifest, retry)
  pending = undefined
  const began = performance.now()
  let phase, transfer, clock
  function show() {
    const elapsed = (performance.now() - began) / 1000
    const text = transfer ? transfer.attempt && !transfer.bytes ? 'Reconnecting…' :
      transfer.total === manifest.size ? 'Downloading the player' : 'Updating the player' :
      phase === 'graphics' ? 'Opening your library' :
      phase === 'compile' ? 'Preparing the player' : 'Checking this device'
    if (hint.textContent !== text) hint.textContent = text
    meter.hidden = !transfer
    if (transfer) meter.value = transfer.percent
    const amount = transfer ? (transfer.bytes / 1e6).toFixed(1) + ' of ' +
      (transfer.total / 1e6).toFixed(1) + ' MB' : ''
    const status = [amount, elapsed.toFixed(elapsed < 1 ? 1 : 0) + 's elapsed'].filter(Boolean).join(' · ')
    if (label.textContent !== status) label.textContent = status
    restart.hidden = elapsed < 6
  }
  // Short launches go straight from the passkey sheet to the app. This
  // deadline only reveals feedback. It never delays execution or drawing.
  const feedback = setTimeout(() => {
    gate.setAttribute('data-opening', '')
    clock = setInterval(show, 1000)
    show()
  }, 350)
  const result = await task.launch((next, progress) => {
    phase = next
    transfer = progress
    if (clock) show()
  })
  clearTimeout(feedback)
  clearInterval(clock)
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

installRelease(ROOM_HASHES, lock, () => !vault && !backup && !signedSession && !invitation && !button.disabled)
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
existing.addEventListener('click', () => {
  if (!backup) return enter(true)
  backup = null
  notice.textContent = ''
  ready()
})
restore.onclick = () => { file.value = ''; file.click() }
file.onchange = async () => {
  if (!file.files[0] || vault || button.disabled || profileState() !== 'new') return
  restore.disabled = existing.disabled = button.disabled = true
  notice.textContent = ''
  try { backup = await readBackup(file.files[0]) }
  catch { notice.textContent = 'Choose a Bluefin backup from this site.' }
  finally { file.value = ''; ready() }
}

async function enter(discover) {
  if (button.disabled) return
  if (vault) return reload ? lock() : start(true)
  button.disabled = true
  restore.disabled = existing.disabled = true
  label.textContent = 'Waiting for passkey…'
  notice.textContent = ''
  try {
    const accepted = !discover && signedSession && performance.now() < signedSession.expires
    const session = signedSession
    signedSession = null
    const request = accepted ? session.profile : openProfile(() => {
      document.querySelector('#media-status').textContent = 'Preferences could not be saved. Reload to reopen the saved profile.'
    }, discover, backup)
    // Keep WebAuthn in the original gesture. Enrollment and confirmation
    // share one preparation, even if the user needs a second tap.
    pending ??= prepare(manifest)
    const profile = await request
    if (profile.pending) return ready()
    if (profile.temporary && !accepted) {
      signedSession = {profile, expires:performance.now() + 60000}
      return ready()
    }
    backup = null
    vault = profile
    Object.defineProperties(globalThis, {
      bluefinSaveProfile: { value: vault.saveProfile },
      bluefinPreferences: { value: vault.preferences },
      bluefinConnectStorage: { value: vault.connect }
    })
  } catch (error) {
    pending?.cancel()
    pending = undefined
    try { ready() } catch {
      label.textContent = 'Profile unavailable'
      notice.textContent = 'Check site storage and reload. Your saved data has not been replaced.'
      return
    }
    notice.textContent = error.name === 'NotSupportedError' ?
      (profileState() === 'passkey' ? 'Your saved profile needs the original passkey and a provider that supports PRF encryption.' :
        'This provider couldn’t verify a profile key. Use a compatible passkey or a different passkey manager.') :
      error.name === 'NotAllowedError' ? 'Passkey request cancelled. Try again.' :
      backup ? 'Couldn’t open this backup. Check the original passkey and file. No profile was replaced.' :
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
