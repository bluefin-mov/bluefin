// Keep an open player pinned to one build. Only public, build-listed room
// files can be reused across releases, after verifying their content.
export function installRelease(resources, reload, canReload) {
  const id = new URL(import.meta.url).pathname.split('/')[2]
  const pending = new Map()
  const update = document.querySelector('#update')
  // Room decoders can transfer/detach the buffer. Cache a private copy.
  const rooms = new Map()
  let roomBytes = 0
  let check, checkedAt = -Infinity, offered, deferred, updating = false
  let hiddenAt, resumeUntil = 0, interaction = 0
  const retryKey = 'bluefin.release.attempt'
  const request = cache => ({mode:'same-origin', credentials:'omit', redirect:'error', cache,
    ...(globalThis.AbortSignal?.timeout ? {signal:AbortSignal.timeout(10000)} : {})})
  const idle = resumed =>
    !document.pictureInPictureElement && !document.fullscreenElement &&
    !document.webkitFullscreenElement && !document.querySelector(
      'dialog[open], #bf-room, #bf-remote, [data-native-player], [data-player-docked], input:focus, textarea:focus, [contenteditable=true]:focus'
    ) && !Array.from(document.querySelectorAll('audio,video')).some(m => !m.paused && !m.ended) &&
    canReload(resumed)
  const ready = () => !document.hidden && navigator.onLine !== false && idle(Date.now() < resumeUntil)

  // Never carry credentials, a link, or an unlocked key across the reload.
  // During propagation the manifest and the entry page can reach different
  // edges. Keep running this build until the entry page points at the new one.
  async function apply(next) {
    if (updating || document.hidden || offered !== next) return
    if (deferred !== next) update.hidden = false
    if (!ready()) return
    const before = interaction
    const shell = await fetch('/', request('reload'))
    if (!shell.ok || !(await shell.text()).includes('src="/assets/' + next + '/boot.js"')) return
    if (updating || before !== interaction || next !== offered || !ready()) return
    try {
      const last = Number(sessionStorage.getItem(retryKey))
      if (last && Math.abs(Date.now() - last) < 120000) return
      sessionStorage.setItem(retryKey, String(Date.now()))
    } catch { return }
    updating = true
    reload()
  }

  function latest() {
    if (!check) {
      checkedAt = Date.now()
      check = fetch('/manifest.webmanifest', request('no-store')).then(async r => {
        if (!r.ok) return
        const release = (await r.json()).bluefin
        if (typeof release?.id !== 'string' || !/^[a-f0-9]{24}$/.test(release.id)) return
        if (release.id === id) {
          offered = deferred = undefined
          update.hidden = true
          return
        }
        offered = release.id
        void apply(offered).catch(() => {})
        return release
      }).finally(() => { check = undefined })
    }
    return check
  }

  // Single timer for the whole room, including overlapping requests. Fast
  // cache hits never start it. Count completed assets without cloning or
  // re-reading the response stream for telemetry.
  const notice = document.querySelector('#room-notice')
  let roomLoad
  function trackRoom() {
    if (!notice || roomLoad) return
    const load = roomLoad = {start:performance.now(), done:0, bytes:0}
    function paint() {
      if (roomLoad !== load) return
      const seconds = (performance.now() - load.start) / 1000
      const bar = notice.querySelector('progress')
      bar.max = load.done + pending.size
      if (load.done) bar.value = load.done
      else bar.removeAttribute('value')
      const stats = [load.done + ' of ' + bar.max + ' files', Math.floor(seconds) + 's elapsed']
      if (load.bytes) stats.push(Math.round(load.bytes / seconds / 1000) + ' KB/s avg')
      notice.querySelector('span').textContent = stats.join(' · ')
      notice.hidden = false
      load.timer = setTimeout(paint, 1000)
    }
    load.timer = setTimeout(paint, 800)
  }

  async function load(name) {
    const digest = resources[name]
    const key = new URL('/.bluefin/rooms/' + name, import.meta.url).href
    let cache
    try { cache = await caches.open('bluefin-rooms-v1') } catch {}
    async function verified(response) {
      if (!response?.ok) return
      const bytes = await response.arrayBuffer()
      if (bytes.byteLength > 1048576) return
      const hash = new Uint8Array(await crypto.subtle.digest('SHA-256',bytes))
      if ('sha256-' + btoa(String.fromCharCode(...hash)) === digest) return bytes
    }
    if (cache) {
      const hit = await cache.match(key).then(verified).catch(() => {})
      if (hit) return hit
    }
    trackRoom()
    let build = id
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        const response = await fetch('/assets/' + build + '/' + name, {
          credentials:'omit', mode:'same-origin', redirect:'error',
          cache:attempt ? 'reload' : 'default'
        })
        const bytes = await verified(response)
        if (bytes) {
          if (roomLoad) roomLoad.bytes += bytes.byteLength
          if (cache) void cache.put(key,new Response(bytes)).catch(() => {})
          return bytes
        }
        if (response.status === 404) {
          const next = await latest()
          if (next && next.resources?.[name] !== digest) break
          if (next) build = next.id
        }
      } catch {}
      if (attempt < 2) await new Promise(resolve => setTimeout(resolve, 300 * (attempt+1)))
    }
    throw Error('Room asset unavailable')
  }

  globalThis.bluefinRoomAsset = name => {
    if (!Object.hasOwn(resources,name)) return Promise.reject(Error('Unknown room asset'))
    if (rooms.has(name)) {
      const bytes = rooms.get(name)
      rooms.delete(name)
      rooms.set(name,bytes)
      return Promise.resolve(bytes.slice(0))
    }
    if (!pending.has(name)) pending.set(name,load(name).then(bytes => {
      while (roomBytes + bytes.byteLength > 12 * 1024 * 1024 && rooms.size) {
        const oldest = rooms.keys().next().value
        roomBytes -= rooms.get(oldest).byteLength
        rooms.delete(oldest)
      }
      roomBytes += bytes.byteLength
      rooms.set(name,bytes)
      return bytes
    }).finally(() => {
      pending.delete(name)
      if (!roomLoad) return
      if (pending.size) roomLoad.done++
      else {
        clearTimeout(roomLoad.timer)
        roomLoad = undefined
        notice.hidden = true
      }
    }))
    return pending.get(name).then(bytes => bytes.slice(0))
  }
  update.querySelector('button').addEventListener('click', () => {
    if (!updating) { updating = true; reload() }
  })
  update.querySelector('button:last-child').addEventListener('click', () => {
    deferred = offered
    update.hidden = true
  })
  const active = () => { interaction++; resumeUntil = 0 }
  for (const event of ['pointerdown','keydown','wheel','touchstart']) {
    document.addEventListener(event, active, {capture:true, passive:true})
  }
  function refresh() {
    if (document.hidden || navigator.onLine === false || updating) return
    // Coalesce online and visibility events. A pending offer must
    // still be reconsidered if the profile became safe between two checks.
    if (Date.now() - checkedAt < 20000) {
      if (offered && !check) void apply(offered).catch(() => {})
      return
    }
    void latest().catch(() => { checkedAt = -Infinity })
  }
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) {
      hiddenAt = idle(true) ? Date.now() : undefined
      resumeUntil = 0
      return
    }
    if (hiddenAt !== undefined && Date.now() - hiddenAt >= 60000) resumeUntil = Date.now() + 5000
    hiddenAt = undefined
    refresh()
  })
  window.addEventListener('online',refresh)
  setInterval(refresh, 5 * 60 * 1000)
}

// The document carries artwork above and below the visible rectangle on
// touch Safari. The snap anchor can be lost on return from native media or
// a viewport change. Restore it only at rest, never on camera/scroll frames.
export function keepViewport() {
  const body=document.body, viewport=window.visualViewport
  let frame=0, touching=false, deferred=false, room
  const schedule=()=>{
    if (frame) return
    frame=requestAnimationFrame(()=>{
      frame=0
      deferred=touching
      if (touching || document.hidden || document.fullscreenElement || document.webkitFullscreenElement ||
          document.pictureInPictureElement || (viewport && Math.abs(viewport.scale-1)>.001) ||
          !body.querySelector(':scope > canvas') ||
          body.querySelector('video[data-native-player],dialog[open],input:focus,textarea:focus:not([inputmode=none]),[contenteditable=true]:focus')) return
      const anchor=getComputedStyle(body,'::before')
      if (anchor.scrollSnapAlign!=='start') return
      const y=parseFloat(anchor.top)
      if (Number.isFinite(y) && y>0 && Math.abs(window.scrollY-y)>1)
        window.scrollTo({top:y,behavior:'instant'})
    })
  }
  const changes=new MutationObserver(schedule)
  function attach() {
    const next=document.getElementById('bf-room')
    if (next!==room) {
      changes.disconnect()
      room=next
      if (room) changes.observe(room,{attributeFilter:['data-edit','data-full-video','data-ready','data-couch','data-theater']})
    }
    schedule()
  }
  new MutationObserver(attach).observe(body,{childList:true,attributeFilter:['data-player-docked']})
  for (const name of ['pageshow','resize','orientationchange']) window.addEventListener(name,schedule)
  for (const name of ['visibilitychange','fullscreenchange','webkitfullscreenchange','webkitendfullscreen',
                      'leavepictureinpicture','webkitpresentationmodechanged','focusout','close'])
    document.addEventListener(name,schedule,true)
  viewport?.addEventListener('resize',schedule)
  const touch=e=>{
    touching=e.touches.length>0
    if (!touching && deferred) schedule()
  }
  for (const name of ['touchstart','touchend','touchcancel'])
    document.addEventListener(name,touch,{passive:true,capture:true})
  attach()
}
