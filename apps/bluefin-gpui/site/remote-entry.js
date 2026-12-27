// A standalone receiver never opens a profile, library or gateway.
// Load the same integrity-checked public module only after a real click.
const button = document.querySelector('button')
const status = document.querySelector('[role="status"]')
button.onclick = async event => {
  if (!event.isTrusted || button.disabled || document.hidden || window.top !== window) return
  button.disabled = true
  status.textContent = 'Preparing a private viewer code…'
  const session = new AbortController()
  const cancel = () => session.abort()
  const hidden = () => { if (document.hidden) cancel() }
  window.addEventListener('pagehide', cancel)
  document.addEventListener('visibilitychange', hidden)
  try {
    const [lib, response] = await Promise.all([
      import('./bluefin_gpui.js'),
      fetch(new URL('bluefin.wasm.bin', import.meta.url), {
        integrity: 'MODULE_DIGEST', credentials: 'omit', mode: 'same-origin',
        redirect: 'error', signal: session.signal
      })
    ])
    if (!response.ok || !response.body) throw Error()
    const module = await WebAssembly.compileStreaming(new Response(
      response.body.pipeThrough(new DecompressionStream('gzip')),
      {headers: {'Content-Type': 'application/wasm'}}
    ))
    // Never issue an invitation after leaving during the download.
    if (session.signal.aborted || document.hidden) throw Error()
    // Large modules require asynchronous instantiation on the browser UI thread.
    await lib.default({module_or_path: module})
    if (session.signal.aborted || document.hidden) {
      window.dispatchEvent(new Event('bluefin-lock'))
      throw Error()
    }
    if (!document.querySelector('#bf-remote[open]')) throw Error()
    status.textContent = ''
  } catch {
    status.textContent = 'Could not open Remote. Check your network and WebRTC support.'
  } finally {
    cancel()
    window.removeEventListener('pagehide', cancel)
    document.removeEventListener('visibilitychange', hidden)
    button.hidden = true
    document.querySelector('a').hidden = false
  }
}
