// Keep the browser's one-use install event inside this document. Safari
// presents the action in Share, so its directions must stay available too.
const button = document.querySelector('#install')
const guide = document.querySelector('#install-guide')
const standalone = matchMedia('(display-mode: standalone)')
const dark = matchMedia('(prefers-color-scheme: dark)')
const appleIcon = document.querySelector('link[rel="apple-touch-icon"]')
let pending
const promptButton = document.querySelector('#use-prompt')
const portable = document.querySelector('meta[name="bluefin-player"]')?.content === 'portable'
let installed = false
let check = 0
const standaloneApp = () => standalone.matches || Boolean(navigator.standalone)

function appearance() {
  appleIcon.href = new URL(dark.matches ? 'bluefin-dark.png' : 'bluefin-light.png', import.meta.url)
}
appearance()
dark.addEventListener('change', appearance)

function visibility() {
  const active = installed || standaloneApp()
  button.hidden = portable || active
  promptButton.hidden = button.hidden || !pending
  document.querySelector('#install-steps').hidden = button.hidden
  document.querySelector('#desktop-card').hidden = portable
  document.querySelector('#install-state').textContent = portable ?
    'You’re running the portable desktop player. Open bluefin.mov for the latest version.' :
    standaloneApp() ? 'You’re using the installed web app.' :
    installed ? 'The web app is installed in this browser.' : ''
  document.documentElement.toggleAttribute('data-installable', !button.hidden)
}

// Check only this manifest. Never probe nearby ports, guess from cookies,
// or equate an empty response with proof that an app is absent.
async function refresh() {
  const request = ++check
  visibility()
  if (portable || standaloneApp() || !navigator.getInstalledRelatedApps) return
  try {
    const apps = await navigator.getInstalledRelatedApps()
    if (request !== check) return
    const manifest = document.querySelector('link[rel=manifest]').href
    installed = apps.some(app => app.platform === 'webapp' && app.url === manifest &&
      (!app.id || app.id === '/' || app.id === location.origin + '/'))
    visibility()
  } catch { /* Installation state is private in some browsers. */ }
}
refresh()
standalone.addEventListener('change', refresh)
window.addEventListener('pageshow', refresh)
window.addEventListener('appinstalled', () => {
  ++check
  installed = true
  pending = undefined
  visibility()
})
window.addEventListener('beforeinstallprompt', event => {
  event.preventDefault()
  ++check
  installed = false
  pending = event
  visibility()
})

function directions() {
  const agent = navigator.userAgent
  const apple = /iPad|iPhone|iPod/.test(agent) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1)
  if (apple) return [
    'In Safari, tap Share. If it’s hidden, tap the More button first.',
    'Choose Add to Home Screen. Scroll down or tap Edit Actions if needed.',
    'Leave Open as Web App on, then tap Add.'
  ]
  if (/Firefox\//.test(agent) && /Windows/.test(agent)) return [
    'In Firefox, click the web app button in the address bar and choose Add to taskbar.',
    'If the button is missing, bookmark bluefin or use the desktop download.'
  ]
  if (/Firefox\//.test(agent) && !/Android/.test(agent)) return [
    'Use the desktop player above or bookmark bluefin in Firefox. To install the web app, open this page in Chrome.'
  ]
  if (/Android/.test(agent)) return [
    'Open the browser menu in Chrome.',
    'Tap Add to Home screen, then choose Install or Create shortcut.'
  ]
  if (/Macintosh/.test(agent) && /Version\/.*Safari/.test(agent)) return [
    'In Safari, open the File menu or click Share.',
    'Choose Add to Dock, then click Add.'
  ]
  return [
    'In Chrome or Edge, click the install icon in the address bar, or open the browser menu.',
    'Choose Install bluefin or Install this site as an app. If your browser has no install option, bookmark this page.'
  ]
}

function showGuide(webFirst = false) {
  if (guide.open) return
  const steps = document.querySelector('#install-steps')
  const card = document.querySelector('#desktop-card')
  const host = document.querySelector('#remote-host-downloads')
  if (host) host.hidden = location.origin !== 'https://bluefin.mov'
  if (webFirst === true) card.before(steps)
  else card.after(steps)
  const platform = navigator.userAgentData?.platform || navigator.platform || ''
  const launcher = /^Win/i.test(platform) ? 'Bluefin.exe' :
    /^Mac/i.test(platform) ? 'Bluefin-macOS' : /^Linux/i.test(platform) ? 'Bluefin-linux' : ''
  if (launcher && !/Android|iPhone|iPad/.test(navigator.userAgent) && !(platform === 'MacIntel' && navigator.maxTouchPoints > 1)) {
    document.querySelector('#launch-help').textContent = 'Extract the ZIP, then open ' + launcher + ' from the Bluefin folder.'
  }
  visibility()
  document.querySelector('#steps').replaceChildren(...directions().map(text => {
    const item = document.createElement('li')
    item.textContent = text
    return item
  }))
  guide.showModal()
  guide.scrollTop = 0
}
async function install() {
  const prompt = pending
  pending = undefined
  visibility()
  try { await prompt?.prompt() } catch { /* The guide still shows the manual steps. */ }
}
button.addEventListener('click', () => {
  const mobile = /Android|iPhone|iPad|iPod/.test(navigator.userAgent) ||
    (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1)
  showGuide(mobile)
})
promptButton.addEventListener('click', install)
window.addEventListener('bluefin-install', showGuide)
guide.addEventListener('keydown', event => event.stopPropagation())
guide.addEventListener('keyup', event => event.stopPropagation())

if (location.hash === '#desktop') showGuide()
