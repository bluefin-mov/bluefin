'use strict'
const {contextBridge, ipcRenderer} = require('electron')

// The signed-in GPUI player already checks the pinned Connect route and
// personal passkey on every action. This adapter cannot read either secret.
// The main process independently validates the sender, picker and OS grant.
if (process.isMainFrame && location.origin === 'https://bluefin.mov' && location.pathname === '/') {
  const version = 'bluefin-desktop/1'
  const id = 'jdchbbamjeagdfobblpbcnpfapoicmbg'
  /** @type {string|undefined} */
  let permit
  /** @type {{ticket:string, close:()=>void, approve:()=>void}|undefined} */
  let active
  function retire() {
    permit = undefined
    active?.close()
  }
  for (const event of ['pagehide', 'bluefin-lock', 'bluefin-retire-media']) {
    addEventListener(event, retire, true)
  }
  ipcRenderer.on('screen-choice', (_, ticket) => {
    retire()
    permit = ticket
  })
  ipcRenderer.on('screen-reply', (_, ticket, approved) => {
    if (!active || active.ticket !== ticket) return
    if (approved === true) active.approve()
    else active.close()
  })

  const desktop = {
    /** @param {string} name @param {string} kind */
    async sendMessage(name, kind) {
      return name === id && kind === version && await ipcRenderer.invoke('screen-supported')
    },
    /** @param {string} name @param {{name:string}} options
     * @returns {{onMessage:{addListener:(callback:(value:'approved')=>void)=>void},
     *   onDisconnect:{addListener:(callback:()=>void)=>void}, postMessage:(frame:number[])=>void, disconnect:()=>void}} */
    connect(name, options) {
      if (!permit || active || name !== id || options?.name !== version) throw Error('No screen selected')
      const ticket = permit
      permit = undefined
      /** @type {((value:'approved')=>void)|undefined} */
      let onMessage
      /** @type {(()=>void)|undefined} */
      let onDisconnect
      // A picker ticket starts the helper. Only its own approval enables input.
      let inputApproved = false
      const port = active = {
        ticket,
        approve() {
          if (inputApproved) return port.close()
          inputApproved = true
          onMessage?.('approved')
        },
        close() {
          if (active !== port) return
          active = undefined
          ipcRenderer.send('screen-end', ticket)
          onDisconnect?.()
        }
      }
      ipcRenderer.send('screen-start', ticket)
      return {
        onMessage: {addListener(cb) { onMessage = cb }},
        onDisconnect: {addListener(cb) { onDisconnect = cb }},
        postMessage(frame) {
          if (active !== port || !inputApproved || !Array.isArray(frame) ||
              frame.length < 1 || frame.length > 5 || frame[0] > 5) return port.close()
          for (const n of frame) if (!Number.isInteger(n) || n < 0 || n > 255) return port.close()
          ipcRenderer.send('screen-frame', ticket, frame)
        },
        disconnect: port.close,
      }
    }
  }
  contextBridge.exposeInMainWorld('bluefinDesktop', desktop)
  // Compatibility with the released GPUI client. Only its two fixed
  // Bluefin operations exist. No extension or native-messaging registry.
  contextBridge.executeInMainWorld({func: () => {
    const globals = /** @type {typeof globalThis & {chrome?:{runtime?:unknown}, bluefinDesktop?:typeof desktop}} */ (globalThis)
    const browser = globals.chrome ??= {}
    if (!browser.runtime) Object.defineProperty(browser, 'runtime', {value: globals.bluefinDesktop})
  }})
}
