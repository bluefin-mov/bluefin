// Chromium supplies sender identity. Never use an origin asserted by the page.
function trusted(sender) {
  return sender?.tab && sender.frameId === 0 && !sender.id &&
    sender.origin === 'https://bluefin.mov' && typeof sender.url === 'string' &&
    sender.url.startsWith('https://bluefin.mov/') && new URL(sender.url).pathname === '/'
}

chrome.runtime.onMessageExternal.addListener((message, sender, respond) => {
  if (trusted(sender) && message === 'bluefin-desktop/1') respond(true)
})

let busy = false
chrome.runtime.onConnectExternal.addListener(page => {
  if (busy || page.name !== 'bluefin-desktop/1' || !trusted(page.sender)) {
    page.disconnect()
    return
  }
  busy = true
  let desktop
  try { desktop = chrome.runtime.connectNative('mov.bluefin.remote') }
  catch {
    busy = false
    page.disconnect()
    return
  }
  let confirmed = false, closed = false, pending = 0
  function stop() {
    if (closed) return
    closed = true
    // An explicit terminal frame lets Rust release held inputs before exit.
    // Keep the native port alive until the host exits.
    if (confirmed) {
      try { desktop.postMessage([7]) } catch { desktop.disconnect(); busy = false }
    } else desktop.disconnect()
    page.disconnect()
    if (!confirmed) busy = false
  }
  page.onDisconnect.addListener(stop)
  desktop.onDisconnect.addListener(() => {
    void chrome.runtime.lastError
    closed = true
    busy = false
    page.disconnect()
  })
  desktop.onMessage.addListener(frame => {
    if (closed) return
    if (!Array.isArray(frame) || frame.length !== 1) return stop()
    if (!confirmed && frame[0] === 6) {
      confirmed = true
      try { page.postMessage('approved') } catch { stop() }
    } else if (confirmed && frame[0] === 0 && pending) {
      pending--
    } else stop()
  })
  page.onMessage.addListener(frame => {
    if (closed) return
    if (!confirmed || pending >= 64 || !Array.isArray(frame) ||
        frame.length < 1 || frame.length > 5 || frame[0] > 5 ||
        !frame.every(n => Number.isInteger(n) && n >= 0 && n <= 255)) return stop()
    pending++
    try { desktop.postMessage(frame) } catch { stop() }
  })
})
