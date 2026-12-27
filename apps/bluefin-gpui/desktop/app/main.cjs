'use strict'
const {app, BrowserWindow, desktopCapturer, dialog, ipcMain, Menu, powerMonitor, screen, session} = require('electron')
const {randomUUID} = require('node:crypto')
const {existsSync} = require('node:fs')
const {join} = require('node:path')
const {spawn} = require('node:child_process')
const {origin, protocol, firstParty, target, geometry, Replies} = require('./policy.cjs')

const wayland = process.platform === 'linux' &&
  (process.env.XDG_SESSION_TYPE === 'wayland' || !!process.env.WAYLAND_DISPLAY)
const helper = join(process.resourcesPath, wayland ? 'bluefin-remote-wayland' :
  process.platform === 'win32' ? 'bluefin-remote-host.exe' : 'bluefin-remote-host')

app.setName('Bluefin')
app.enableSandbox()
if (!app.requestSingleInstanceLock()) app.quit()
else app.whenReady().then(open)

function open() {
  const win = new BrowserWindow({
    width: 1180, height: 800, minWidth: 360, minHeight: 480, title: 'Bluefin',
    icon: join(process.resourcesPath, 'bluefin.png'), backgroundColor: '#0c1117',
    webPreferences: {preload: join(__dirname, 'preload.cjs'), sandbox: true,
      contextIsolation: true, nodeIntegration: false, nodeIntegrationInSubFrames: false,
      webviewTag: false, webSecurity: true, navigateOnDragDrop: false,
      backgroundThrottling: false}
  })
  const web = win.webContents
  const ses = session.defaultSession
  /** @type {{frame:Electron.WebFrameMain, rect:string, ticket:string, until:number}|undefined} */
  let choice
  /** @type {{frame:Electron.WebFrameMain, ticket:string, child:import('node:child_process').ChildProcessByStdio<import('node:stream').Writable,import('node:stream').Readable,null>, replies:Replies, closing:boolean, timeout:NodeJS.Timeout}|undefined} */
  let run
  /** @type {AbortController|undefined} */
  let picker
  let epoch = 0
  /** @param {Electron.WebFrameMain|null} frame @returns {frame is Electron.WebFrameMain} */
  const trusted = frame => !web.isDestroyed() && !!frame && frame === web.mainFrame &&
    !frame.isDestroyed() && firstParty(frame.url)
  /** @param {Electron.IpcMainEvent|Electron.IpcMainInvokeEvent} e */
  const ours = e => e.sender === web && trusted(e.senderFrame)
  const supported = () => existsSync(helper) && (!wayland || screen.getAllDisplays().length === 1)

  function stop() {
    epoch++
    picker?.abort()
    picker = choice = undefined
    const old = run
    if (!old || old.closing) return
    old.closing = true
    clearTimeout(old.timeout)
    if (trusted(old.frame)) old.frame.send('screen-reply', old.ticket, false)
    // Close the pipe even on a renderer crash. Allow Rust to release every
    // held key before terminating. A pending dialog never had input rights.
    if (old.replies.approved) old.child.stdin.end(Buffer.from([3,0,0,0,91,55,93]))
    else old.child.kill()
  }
  const reset = () => {
    stop()
    if (!web.isDestroyed()) web.reload()
  }
  /** @type {Electron.MenuItemConstructorOptions[]} */
  const menu = [
    {role:'editMenu'},
    {label:'Remote', submenu:[
      {label:'Stop sharing and reload Bluefin', accelerator:'CmdOrCtrl+Shift+F12', click:reset},
      {role:'togglefullscreen'},
      {role:'quit'},
    ]}
  ]
  if (process.platform === 'darwin') menu.unshift({role:'appMenu'})
  Menu.setApplicationMenu(Menu.buildFromTemplate(menu))
  app.on('second-instance', () => { if (!win.isDestroyed()) { win.restore(); win.focus() } })
  app.on('before-quit', stop)
  win.on('closed', () => { stop(); app.quit() })
  web.on('render-process-gone', stop)
  web.on('did-start-navigation', details => { if (details.isMainFrame) stop() })
  web.on('will-attach-webview', e => e.preventDefault())
  web.setWindowOpenHandler(() => ({action:'deny'}))
  /** @param {{preventDefault:()=>void, url:string}} event */
  function navigation(event) {
    if (!firstParty(event.url)) { event.preventDefault(); stop() }
  }
  web.on('will-navigate', navigation)
  web.on('will-redirect', navigation)
  web.on('did-navigate-in-page', (_,url,main) => { if (main && !firstParty(url)) stop() })
  screen.on('display-added', stop)
  screen.on('display-removed', stop)
  screen.on('display-metrics-changed', stop)
  powerMonitor.on('lock-screen', reset)
  powerMonitor.on('suspend', reset)
  ses.setPermissionCheckHandler((wc, kind, from) =>
    wc === web && trusted(web.mainFrame) && firstParty(from) && ['fullscreen','display-capture','screen-wake-lock'].includes(kind))
  ses.setPermissionRequestHandler((wc, kind, cb, details) =>
    cb(wc === web && trusted(web.mainFrame) && details.isMainFrame && firstParty(details.requestingUrl) &&
      ['fullscreen','display-capture','screen-wake-lock'].includes(kind)))
  ses.on('select-webauthn-account', async (_, {accounts, relyingPartyId, frame}, callback) => {
    let selected
    try {
      if (!trusted(frame) || relyingPartyId !== 'bluefin.mov' || !accounts.length) return
      const {response} = await dialog.showMessageBox(win, {
        type:'question', message:'Choose your Bluefin passkey', cancelId:0, defaultId:0,
        buttons:['Cancel', ...accounts.map((a,i) => a.displayName || a.name || 'Passkey ' + (i+1))]
      })
      if (trusted(frame)) selected = accounts[response-1]?.credentialId
    } finally { callback(selected) }
  })

  /** @param {Electron.DisplayMediaRequestHandlerHandlerRequest} request
   * @returns {Promise<Electron.Streams>} */
  async function choose(request) {
    const {frame, securityOrigin, userGesture, videoRequested, audioRequested} = request
    if (!trusted(frame) || !firstParty(securityOrigin) || !userGesture || !videoRequested || picker || run) return {}
    stop()
    const attempt = epoch
    const local = picker = new AbortController()
    const audio = audioRequested && process.platform === 'win32'
    try {
      const sources = await desktopCapturer.getSources({types:['screen'],thumbnailSize:{width:0,height:0}})
      if (attempt !== epoch || !trusted(frame) || !sources.length) return {}
      const displays = screen.getAllDisplays()
      const choices = sources.map(s => target(s, displays, sources.length, wayland))
      const labels = sources.map((s,i) => {
        const d = choices[i]
        return [s.name || 'Screen ' + (i+1), d?.label, d && d.size.width + ' × ' + d.size.height,
          !d && '(view only)'].filter(Boolean).join('  ')
      })
      const {response} = await dialog.showMessageBox(win, {
        type:'question', title:'Bluefin Remote', message:'Which screen do you want to share?',
        detail:'The viewer will see the entire chosen screen' + (audio ? ' and hear system audio.' : '.') +
          ' Keyboard and mouse control requires separate approval and can affect applications on every display.',
        buttons:['Cancel', ...labels], cancelId:0, defaultId:0, signal:local.signal
      })
      const selected = sources[response-1]
      if (!selected || attempt !== epoch || !trusted(frame)) return {}
      const rect = geometry(choices[response-1], process.platform, wayland, r => screen.dipToScreenRect(null, r))
      if (rect && supported()) {
        choice = {frame, rect, ticket:randomUUID(), until:performance.now()+15000}
        frame.send('screen-choice', choice.ticket)
      }
      return audio ? {video:selected, audio:'loopback'} : {video:selected}
    } finally { if (picker === local) picker = undefined }
  }
  ses.setDisplayMediaRequestHandler((request, cb) => { choose(request).then(cb, () => cb({})) })

  ipcMain.handle('screen-supported', e => ours(e) && supported())
  ipcMain.on('screen-end', (e,ticket) => { if (ours(e) && run?.ticket === ticket) stop() })
  ipcMain.on('screen-start', (e,ticket) => {
    if (!ours(e) || !e.senderFrame || typeof ticket !== 'string') return
    const grant = choice
    choice = undefined
    const frame = e.senderFrame
    if (!grant || grant.ticket !== ticket || grant.frame !== frame ||
        performance.now() >= grant.until || run || !supported()) {
      return frame.send('screen-reply', ticket, false)
    }
    const child = spawn(helper, [protocol, grant.rect], {windowsHide:true, stdio:['pipe','pipe','ignore']})
    const owner = {child, frame, ticket, replies:new Replies(), closing:false, timeout:setTimeout(stop, 60000)}
    run = owner
    const fail = () => { if (run === owner) stop() }
    child.once('error', fail)
    child.stdin.on('error', fail)
    child.stdout.on('error', fail)
    child.once('close', () => { if (run === owner) { stop(); run = undefined } })
    child.stdout.on('data', data => {
      if (run !== owner || owner.closing) return
      if (!trusted(frame) || !owner.replies.accept(data, () => {
        clearTimeout(owner.timeout)
        frame.send('screen-reply', ticket, true)
      })) stop()
    })
  })
  ipcMain.on('screen-frame', (e,ticket,data) => {
    if (!run || run.closing || !ours(e) || run.frame !== e.senderFrame || run.ticket !== ticket) return
    const bytes = run.replies.send(data)
    if (!bytes || !run.child.stdin.write(bytes)) stop()
  })

  const load = async () => {
    try { await win.loadURL(origin + '/') }
    catch {
      if (win.isDestroyed()) return
      const {response} = await dialog.showMessageBox(win, {message:'Could not reach Bluefin.',
        detail:'Check your internet connection and try again.',buttons:['Quit','Retry'],cancelId:0,defaultId:1})
      if (response === 1) return load()
      app.quit()
    }
  }
  void load()
}
