// Keep the browser's one-use install event inside this document. Safari
// presents the action in Share, so its directions must stay available too.
const button = document.querySelector('#install')
const guide = document.querySelector('#install-guide')
const standalone = matchMedia('(display-mode: standalone)')
const dark = matchMedia('(prefers-color-scheme: dark)')
const appleIcon = document.querySelector('link[rel="apple-touch-icon"]')
let pending
let installed = false

function appearance() {
  appleIcon.href = new URL(dark.matches ? 'bluefin-dark.png' : 'bluefin-light.png', import.meta.url)
}
appearance()
dark.addEventListener('change', appearance)

function visibility() {
  button.hidden = installed || standalone.matches || Boolean(navigator.standalone)
  document.documentElement.toggleAttribute('data-installable', !button.hidden)
  if (button.hidden && guide.open) guide.close()
}
visibility()
standalone.addEventListener('change', visibility)
window.addEventListener('appinstalled', () => {
  installed = true
  pending = undefined
  visibility()
})
window.addEventListener('beforeinstallprompt', event => {
  event.preventDefault()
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
    'Choose Install Bluefin or Install this site as an app. If your browser has no install option, bookmark this page.'
  ]
}

async function install() {
  if (button.hidden || guide.open) return
  const prompt = pending
  pending = undefined
  if (prompt) {
    try {
      await prompt.prompt()
      return
    } catch { /* A stale prompt can be replaced by menu instructions. */ }
  }
  document.querySelector('#steps').replaceChildren(...directions().map(text => {
    const item = document.createElement('li')
    item.textContent = text
    return item
  }))
  guide.showModal()
}
button.addEventListener('click', install)
window.addEventListener('bluefin-install', install)
guide.addEventListener('keydown', event => event.stopPropagation())
guide.addEventListener('keyup', event => event.stopPropagation())
