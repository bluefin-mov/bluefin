// Native viewers can display the consent screen without loading the GPUI
// bundle. Signaling starts only after the viewer asks for a code.
const button = document.querySelector('button')
const status = document.querySelector('[role="status"]')
button.onclick = async () => {
  if (button.disabled) return
  button.disabled = true
  status.textContent = 'Preparing a private viewer code…'
  try {
    const { default: start } = await import('./bluefin_gpui.js')
    await start()
    if (!document.querySelector('#bf-remote[open]')) throw Error()
    status.textContent = ''
  } catch {
    status.textContent = 'Could not open Remote. Check your network and WebRTC support.'
  } finally {
    button.hidden = true
    document.querySelector('a').hidden = false
  }
}
