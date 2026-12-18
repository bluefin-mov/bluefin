// Keep an open player pinned to one build. Only public, build-listed room
// files can be reused across releases, after verifying their content.
export function installRelease(resources, reload, canReload) {
  const id = new URL(import.meta.url).pathname.split('/')[2]
  const pending = new Map()
  const update = document.querySelector('#update')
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
    let build = id
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        const response = await fetch('/assets/' + build + '/' + name, {
          credentials:'omit', mode:'same-origin', redirect:'error',
          cache:attempt ? 'reload' : 'default'
        })
        const bytes = await verified(response)
        if (bytes) {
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
    if (!pending.has(name)) pending.set(name,load(name).finally(() => pending.delete(name)))
    return pending.get(name)
  }
  update.querySelector('button').addEventListener('click',reload)
  update.querySelector('button:last-child').addEventListener('click',() => { update.hidden = true })
  const refresh = () => {
    if (!document.hidden && !offered) void latest().catch(() => {})
  }
  document.addEventListener('visibilitychange',refresh)
  setInterval(refresh, 5 * 60 * 1000)
}
