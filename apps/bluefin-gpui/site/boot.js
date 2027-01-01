import './install.js'
import './apple-music-controller.js'
import {createAppleMusicSource} from './apple-music.js'
globalThis.bluefinAppleMusicSource = createAppleMusicSource({
  changed:snapshot=>globalThis.dispatchEvent(new CustomEvent('bluefin-apple-music-changed',{detail:snapshot})),
  beforePlay:async()=>{
    globalThis.dispatchEvent(new CustomEvent('bluefin-retire-media',{detail:{source:'appleMusic'}}))
    for (const media of document.querySelectorAll('audio,video')) media.pause()
  }
})
globalThis.addEventListener('pagehide',event=>{
  if (event.persisted) globalThis.bluefinAppleMusicSource.disconnect()
  else globalThis.bluefinAppleMusicSource.destroy()
})
import { installRelease, keepViewport } from './release.js'
if (CSS.supports('(-webkit-touch-callout: none) and (height: 100lvh)') &&
    matchMedia('(display-mode: browser) and (pointer: coarse)').matches) keepViewport()
import { prepare, warmPlayer } from './startup.js'
import { browserProfile, openProfile, temporaryProfile, profileState, profileChanged, readBackup } from './vault.js'
import { startStream, stopStream, streamOptions, watchDecoder } from './streams.js'

import { controls } from './playback.js'
import { videoSettings, watchVideo, preferredStreams, trackPreferences } from './video-settings.js'
globalThis.bluefinVideoSettings = videoSettings
globalThis.bluefinPreferredStreams = preferredStreams
globalThis.bluefinTrackPreferences = trackPreferences
globalThis.bluefinWatchVideo = watchVideo
import { libraryCards } from './library-cards.js'
import { libraryPlayer, libraryText } from './library-player.js'
const libraryPlayback = libraryPlayer()
const libraries = libraryCards({...libraryPlayback,libraryText})
globalThis.bluefinOpenLibraries = libraries.open
globalThis.bluefinLibraryRows = libraries.poll
globalThis.bluefinLibrarySummary = libraries.summary
const transport = controls(globalThis, async file => (await import('./bluefin_gpui.js')).localQuality(file))
globalThis.bluefinPlaying = transport.attach
// Licensing information travels with the selected work. No remote artwork,
// tracking pixel, iframe or additional request is needed to display it.
let activeCredit
globalThis.bluefinCredits = (media, record) => {
  activeCredit?.panel.remove()
  const {title, text, url, license, links} = JSON.parse(record)
  const panel = document.createElement('details')
  panel.id = 'work-credit'
  const label = document.createElement('summary')
  label.textContent = text.split(' · ')[0].split('\n')[0].slice(0,32) + ' · Credits'
  const body = document.createElement('div')
  const heading = document.createElement('strong')
  heading.textContent = title
  const copy = document.createElement('p')
  copy.textContent = text
  body.append(heading,copy)
  function link(href,label) {
    if (!/^https?:\/\//.test(href)) return
    const a = document.createElement('a')
    a.textContent = label
    a.href = href
    a.target = '_blank'
    a.rel = 'noopener noreferrer'
    body.append(a)
  }
  link(url,'Publisher')
  if (license !== url) link(license, 'License')
  for (const href of links || []) link(href, new URL(href).hostname)
  panel.append(label,body)
  document.body.append(panel)
  activeCredit = {media,panel}
}
globalThis.bluefinStopped = media => {
  libraryPlayback.stopped(media)
  if (activeCredit?.media === media) {
    activeCredit.panel.remove()
    activeCredit = undefined
  }
  transport.clear(media)
}
globalThis.bluefinDocked = transport.dock
globalThis.bluefinCanRoute = transport.canRoute
globalThis.bluefinRoute = transport.route
globalThis.bluefinCanShare = transport.canShare
globalThis.bluefinShare = transport.share
globalThis.bluefinFileOpened = transport.fileOpened
globalThis.bluefinFileClosed = transport.fileClosed
globalThis.bluefinCanLoadHls = () => !!globalThis.MediaSource?.isTypeSupported(
  'video/mp4; codecs="avc1.42E01E,mp4a.40.2"')
globalThis.bluefinUseHls = video => !('webkitShowPlaybackTargetPicker' in video) &&
  video.canPlayType('application/vnd.apple.mpegurl') === 'maybe' &&
  !!globalThis.MediaSource?.isTypeSupported('video/mp4; codecs="avc1.42E01E"')
import { playSharedFile } from './shared-file.js'
globalThis.bluefinLocalPlayback = playSharedFile
globalThis.bluefinLoadHls = () => import('./hls.min.js')
globalThis.bluefinStreamOptions = streamOptions
globalThis.bluefinWatchDecoder = watchDecoder
globalThis.bluefinStartStream = startStream
globalThis.bluefinStopStream = stopStream

// Remember only the fixed destination while the normal passkey gate runs.
globalThis.bluefinOpenGames = location.hash === '#games'
// Native clients can request the device list, never a target or a grant.
globalThis.bluefinOpenRemote = !location.search && location.hash === '#remote'
let invitation = ''
if (!location.search && location.hash.startsWith('#bluefin-connect=') && location.hash.length <= 8192) {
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

// Merely visiting a link, a link preview or a failed passkey request
// must never submit a claim. Native validation still checks type and life.
const invited = () => /^MC1-[0-9A-HJKMNP-TV-Z-]+$/.test(invitation)
const button = document.querySelector('#unlock')
const hint = document.querySelector('#hint')
const notice = document.querySelector('#notice')
const label = button.querySelector('span')
const existing = document.querySelector('#existing')
const browserButton = document.querySelector('#browser-link')
const sessionButton = document.querySelector('#session')
const canUsePasskeys = !!(globalThis.PublicKeyCredential && navigator.credentials?.get &&
  navigator.credentials.create && navigator.locks)
document.querySelector('#about').onclick = () => document.querySelector('#privacy').showModal()

let signedSession
const restore = document.querySelector('#restore')
const file = document.querySelector('#backup-file')
let backup
let vault

function ready() {
  // Keep an explicit choice even if the saved authenticator is unavailable.
  // A cancelled or failed passkey request must never start a session.
  browserButton.hidden = !!backup || !!signedSession || !navigator.locks?.request || !globalThis.indexedDB
  browserButton.disabled = false
  if (!canUsePasskeys) {
    label.textContent = 'Connect for this session'
    hint.textContent = 'Only remember a private browser. Anyone using it can reopen approved libraries.'
    button.disabled = false
    return
  }
  sessionButton.hidden = !!backup || !!signedSession
  sessionButton.disabled = false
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
    state === 'passkey' ? 'Remembered links open separately without a passkey. Only remember a private browser.' :
      'Use a passkey or link a device. Anyone using a remembered browser can reopen approved libraries.'
  if (invited() && !backup && !signedSession) {
    label.textContent = state === 'new' ? 'Create passkey & connect' :
      state === 'pending' ? 'Confirm passkey & connect' : 'Unlock & connect'
    existing.textContent = 'Use existing passkey & connect'
    hint.textContent = 'Private invitation. Continue only if you trust the sender. This links your device without sharing your own library or desktop.'
  } else if (!backup) existing.textContent = 'Use existing passkey'
  button.disabled = false
  existing.disabled = false
}

const meter = document.querySelector('#load-progress')
const restart = document.querySelector('#restart')
const gate = document.querySelector('#gate')
const manifest = MODULE_MANIFEST
let reload = false
let closing = false

let pending
let localPlayer
// Keep the same passkey surface until the first real Home frame is
// painted. No additional vault reads, title lists or network requests.
let finishHome
let homeProgress
globalThis.bluefinHomeProgress = (waiting, done, total, rate) => {
  if (!finishHome) return false
  if (waiting) homeProgress = {done, total, rate}
  else finishHome()
  return waiting
}
const browse = document.querySelector('#browse-now')
browse.onclick = () => finishHome?.()
const retryLibrary = document.querySelector('#retry-library')
retryLibrary.onclick = () => {
  if (!finishHome || homeProgress?.total || retryLibrary.disabled) return
  retryLibrary.disabled = true
  retryLibrary.textContent = 'Checking connection…'
  window.dispatchEvent(new Event('bluefin-retry-library'))
  setTimeout(() => {
    retryLibrary.disabled = false
    retryLibrary.textContent = 'Retry library connection'
  }, 3500)
}

function speed(bytes) {
  return bytes >= 1e6 ? (bytes / 1e6).toFixed(1) + ' MB/s' :
    bytes >= 1000 ? (bytes / 1000).toFixed(1) + ' KB/s' : Math.round(bytes) + ' B/s'
}

async function start(retry) {
  button.disabled = true
  restore.hidden = true
  existing.hidden = browserButton.hidden = sessionButton.hidden = true
  notice.textContent = ''
  restart.hidden = true
  const task = pending || prepare(manifest, retry)
  pending = undefined
  const saved = vault.preferences.getItem('bluefin.gpui.rememberLinks') === 'true'
  const returning = !invitation && (saved || vault.preferences.getItem('bluefin.gpui.findLibrary') === 'true')
  const home = returning && new Promise(resolve => { finishHome = resolve })
  homeProgress = undefined
  const began = performance.now()
  let phase, transfer, clock, waitingAt
  function show() {
    const elapsed = (performance.now() - began) / 1000
    const library = waitingAt === undefined ? undefined : homeProgress
    const connecting = waitingAt !== undefined && !library?.total
    const stalled = connecting && performance.now() - waitingAt >= 6000
    const text = library?.total ? 'Loading your library' : stalled ? 'Still waiting for your library to respond' :
      connecting ? 'Connecting to your library' :
      transfer ? transfer.attempt && !transfer.bytes ? 'Reconnecting…' :
      transfer.decoded ? 'Preparing the player' : transfer.total === manifest.size ? 'Downloading the player' : 'Updating the player' :
      phase === 'graphics' ? 'Opening your library' :
      phase === 'compile' ? 'Preparing the player' : 'Checking this device'
    if (hint.textContent !== text) hint.textContent = text
    meter.hidden = !transfer && waitingAt === undefined
    if (transfer) meter.value = transfer.percent
    else if (library?.total) meter.value = Math.floor(100 * library.done / library.total)
    else meter.removeAttribute('value')
    const amount = transfer ? (transfer.bytes / 1e6).toFixed(1) + ' of ' +
      (transfer.total / 1e6).toFixed(1) + ' MB' :
      library?.total ? library.done + ' of ' + library.total + ' sections' :
      connecting ? 'Profile unlocked' : ''
    const rate = transfer ? transfer.rate() : library?.rate
    const status = [amount, rate >= 0 ? speed(rate) : '', Math.floor(elapsed) + 's elapsed']
      .filter(Boolean).join(' · ')
    browse.hidden = waitingAt === undefined || (saved && performance.now() - waitingAt < 3500)
    retryLibrary.hidden = !stalled || !saved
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
  if (result.ready && home && !closing) {
    waitingAt = performance.now()
    if (clock) show()
    // A lost peer must never trap someone behind the launch surface.
    // Browse now leaves the normal, cancellable reconnect running.
    // A slow active transfer must never time out into the sample catalog.
    // With no saved link, bound the first search for a passkey backup.
    const fallback = setTimeout(() => {
      if (!saved && !homeProgress?.total && vault.preferences.getItem('bluefin.gpui.rememberLinks') !== 'true') finishHome()
    }, 12000)
    await home
    clearTimeout(fallback)
    if (!document.hidden && !closing) {
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
    }
  }
  finishHome = undefined
  homeProgress = undefined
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
  hint.textContent = vault.temporary ? 'This session lasts until you lock or reload.' : 'Your profile is saved on this device.'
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
  vault?.remote?.close()
  vault?.updates?.close()
  vault?.closeRecovery?.()
  window.dispatchEvent(new Event("bluefin-retire-media"))
  finishHome?.()
  document.documentElement.setAttribute('data-arriving', '')
  await vault?.flush()
  location.reload()
}

installRelease(ROOM_HASHES, lock, resumed => {
  if (closing || backup || signedSession || invitation || location.hash || location.search) return false
  if (!vault) return !button.disabled && !globalThis.bluefinOpenGames && !globalThis.bluefinOpenRemote &&
    profileState() !== 'pending'
  return resumed && !vault.temporary && !gate.isConnected &&
    document.documentElement.hasAttribute('data-release-home') &&
    !document.querySelector('#media-status').textContent &&
    !globalThis.bluefinAppleMusicSource.snapshot().playing
})
restart.addEventListener('click', lock)
window.addEventListener('bluefin-lock', lock)
window.addEventListener('storage', event => {
  if ((vault || signedSession) && profileChanged(event.key)) void lock()
  else if (!vault && !button.disabled && profileChanged(event.key)) location.reload()
})
window.addEventListener('pagehide', () => {
  vault?.remote?.close()
  vault?.updates?.close()
  vault?.closeRecovery?.()
  finishHome?.()
  document.documentElement.setAttribute('data-arriving', '')
})
window.addEventListener('pageshow', event => { if (event.persisted) location.reload() })

button.addEventListener('click', () => enter(false, !canUsePasskeys))
browserButton.addEventListener('click', () => {
  if (!browserButton.hidden && !browserButton.disabled && !backup && !signedSession) enter(false, false, true)
})
sessionButton.addEventListener('click', () => {
  if (!sessionButton.hidden && !sessionButton.disabled) enter(false, true)
})
existing.addEventListener('click', () => {
  if (!backup) return enter(true)
  backup = null
  notice.textContent = ''
  ready()
})
restore.onclick = () => { file.value = ''; file.click() }
file.onchange = async () => {
  if (!file.files[0] || vault || button.disabled || profileState() !== 'new') return
  browserButton.disabled = sessionButton.disabled = restore.disabled = existing.disabled = button.disabled = true
  notice.textContent = ''
  try { backup = await readBackup(file.files[0]) }
  catch { notice.textContent = 'Choose a Bluefin backup from this site.' }
  finally { file.value = ''; ready() }
}

async function enter(discover, temporary = false, browser = false) {
  if (button.disabled) return
  if (vault) return reload ? lock() : start(true)
  button.disabled = true
  browserButton.disabled = sessionButton.disabled = restore.disabled = existing.disabled = true
  label.textContent = temporary || browser ? 'Opening Bluefin Connect…' : 'Waiting for passkey…'
  notice.textContent = ''
  try {
    const accepted = !discover && signedSession && performance.now() < signedSession.expires
    const session = signedSession
    signedSession = null
    const conflict = () => {
      document.querySelector('#media-status').textContent = 'Preferences could not be saved. Reload to reopen the saved profile.'
    }
    const request = browser ? browserProfile(conflict) : temporary ? temporaryProfile() :
      accepted ? session.profile : openProfile(conflict, discover, backup)
    // Keep WebAuthn in the original gesture. Enrollment and confirmation
    // share one preparation, even if the user needs a second tap.
    pending ??= prepare(manifest, false, localPlayer)
    localPlayer = undefined
    const profile = await request
    if (profile.pending) return ready()
    if (profile.temporary && !temporary && !accepted) {
      signedSession = {profile, expires:performance.now() + 60000}
      return ready()
    }
    // A signed-in profile with persistent passkey custody is required for
    // the combined action. Keep an explicit review on every other path.
    globalThis.bluefinJoinOnUnlock = invited() && !backup && !accepted && !temporary &&
      !browser && !profile.temporary && profile.connect?.passkeyProfile === true
    backup = null
    vault = profile
    Object.defineProperties(globalThis, {
      bluefinRemote: { value: vault.remote },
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
    notice.textContent = browser ? 'Couldn’t open the saved browser link. Check site storage or connect for this session.' :
      error.name === 'NotSupportedError' ?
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
  } else if (!globalThis.crypto?.subtle || !globalThis.DecompressionStream || !globalThis.WebAssembly) {
    label.textContent = 'Browser update required'
    notice.textContent = 'Use a current browser with Web Crypto and WebAssembly enabled.'
  } else {
    ready()
    if (canUsePasskeys && profileState() === 'passkey' && !document.hidden) {
      localPlayer = warmPlayer(manifest)
    }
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
