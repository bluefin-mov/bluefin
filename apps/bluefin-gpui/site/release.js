// Keep an open player pinned to one build. Only public, build-listed room
// files can be reused across releases, after verifying their content.
export function installRelease(resources, reload, canReload) {
  const id = new URL(import.meta.url).pathname.split('/')[2]
  const pending = new Map()
  const update = document.querySelector('#update')
  // Room decoders can transfer/detach the buffer. Cache a private copy.
  const rooms = new Map()
  let roomBytes = 0, checkedAt = -Infinity
  let check, offered = false

  function latest() {
    if (!check) check = fetch('/manifest.webmanifest', {
      mode:'same-origin', credentials:'omit', cache:'no-cache', redirect:'error'
    }).then(async r => {
      if (!r.ok) return
      const release = (await r.json()).bluefin
      if (!release || !/^[a-f0-9]{24}$/.test(release.id) || release.id === id) return
      if (!offered) {
        offered = true
        if (canReload() && !document.hidden) reload()
        else update.hidden = false
      }
      return release
    }).finally(() => { check = undefined })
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
  update.querySelector('button').addEventListener('click',reload)
  update.querySelector('button:last-child').addEventListener('click',() => { update.hidden = true })
  const refresh = () => {
    if (document.hidden || offered || performance.now() - checkedAt < 300000) return
    checkedAt = performance.now()
    void latest().catch(() => {})
  }
  document.addEventListener('visibilitychange',refresh)
  setInterval(refresh, 5 * 60 * 1000)
}
