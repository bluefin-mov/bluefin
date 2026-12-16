import { openProfile, profileExists } from './vault.js'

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
let draft
let vault

function ready() {
  const saved = profileExists()
  label.textContent = draft || saved ? 'Unlock with passkey' : 'Create a passkey'
  hint.textContent = saved ? 'Welcome back. Unlock your profile on this browser.' :
    draft ? 'Use the passkey you just created to finish setup.' :
      'Keep your profile in this browser. No email or password needed.'
  button.disabled = false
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

button.addEventListener('click', async () => {
  if (button.disabled) return
  if (vault) return lock()
  button.disabled = true
  label.textContent = 'Waiting for passkey…'
  notice.textContent = ''
  try {
    const profile = await openProfile(draft, () => {
      document.querySelector('#media-status').textContent = 'Preferences could not be saved. Reload to reopen the saved profile.'
    })
    if (profile.draft) {
      draft = profile.draft
      return ready()
    }
    vault = profile
    draft = undefined
    Object.defineProperty(globalThis, 'bluefinPreferences', { value: vault.preferences })
  } catch (error) {
    ready()
    notice.textContent = error.name === 'NotSupportedError' ?
      'Use a passkey manager that supports PRF encryption.' :
      error.name === 'NotAllowedError' ? 'Passkey request cancelled. Try again.' :
      'Couldn’t unlock this profile. Check your passkey and site storage, then try again.'
    return
  }
  label.textContent = 'Opening Bluefin…'
  hint.textContent = 'The first download may take a moment.'
  try {
    await start()
  } catch {
    notice.textContent = 'Bluefin could not start. Check your connection and browser graphics support.'
    label.textContent = 'Reload'
    button.disabled = false
  }
})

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
  notice.textContent = 'Allow site storage for Bluefin and reload.'
}
