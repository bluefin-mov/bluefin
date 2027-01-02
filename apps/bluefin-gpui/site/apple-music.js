// Session-only adapter for Bluefin's main library. The official SDK owns tokens
// and playback; this bridge exposes metadata and opaque selection identifiers.
const kinds = ['artists', 'albums', 'playlists', 'songs']
const idFor = item => `appleMusic:${item.type}:${item.id}`
const kindFor = item => kinds.find(kind => item.type === kind || item.type === `library-${kind}`)
function artwork(item) {
  try {
    const url = new URL(item.attributes.artwork.url.replaceAll('{w}','320').replaceAll('{h}','320').replaceAll('{f}','jpg'))
    return url.protocol === 'https:' && url.hostname.endsWith('.mzstatic.com') && !url.username && !url.password && !url.port ? url.href : undefined
  } catch { return undefined }
}
function descriptor(item) {
  const a = item.attributes || {}, kind = kindFor(item)
  if (!kind) return null
  return {id:idFor(item), provider:'appleMusic', kind, title:a.name || 'Apple Music',
    artists:a.artistName ? [a.artistName] : [], album:a.albumName || '',
    isrc:typeof a.isrc==='string' && /^[A-Z]{2}[A-Z0-9]{3}[0-9]{7}$/.test(a.isrc.toUpperCase()) ? a.isrc.toUpperCase() : undefined,
    explicit:['clean','explicit'].includes(a.contentRating) ? a.contentRating==='explicit' : undefined,
    durationMs:Number.isFinite(a.durationInMillis) ? a.durationInMillis : undefined,
    artwork:artwork(item), playable:kind !== 'artists' && !!a.playParams}
}
export function createAppleMusicSource({browser=globalThis, changed=()=>{}, beforePlay=async()=>{},
  controllerFactory=browser.BluefinAppleMusic?.create, read=browser.fetch?.bind(browser)}={}) {
  if (!controllerFactory) throw Error('The Apple Music controller is unavailable.')
  let account='browser-session', setup='', disposed=false, browsePromise=null, browseKey=''
  const controller=controllerFactory({
    context:()=>({key:account,available:!disposed}),
    changed:()=>changed(snapshot()), beforePlay,
    token:async()=>{
      const response=await read('/catalog/apple-music/token',{method:'POST',credentials:'same-origin',
        cache:'no-store',redirect:'error',headers:{Accept:'application/json'}})
      if (!response.ok) {
        setup=[404,503].includes(response.status) ? 'Apple Music needs developer configuration on this deployment. Ask the site owner to enable MusicKit and configure its signing key and allowed origin. No Apple account password or private key belongs in Bluefin’s browser UI.' : ''
        throw Error('Apple Music configuration is unavailable.')
      }
      setup=''
      return response.json()
    }
  })
  function authorized() { return !disposed && controller.connected && !!controller.music?.isAuthorized }
  function resources() {
    if (!authorized()) return []
    const rows=kinds.flatMap(kind=>controller.sections[kind].rows)
    for (const detail of [...controller.detailHistory,controller.detail]) {
      if (detail) rows.push(detail.item,...detail.page.rows)
    }
    return [...new Map(rows.filter(kindFor).map(item=>[idFor(item),item])).values()]
  }
  function snapshot() {
    return {authorized:authorized(), prepared:!disposed && controller.ready, busy:controller.busy,
      error:controller.problem || '', setup, hasPlayback:authorized() && controller.hasPlayback,
      playing:authorized() && controller.hasPlayback && !!controller.music?.isPlaying,
      nowPlaying:authorized() && controller.music?.nowPlayingItem ? descriptor(controller.music.nowPlayingItem) || undefined : undefined,
      position:authorized() ? Math.max(0,Number(controller.music?.currentPlaybackTime)||0) : 0,
      duration:authorized() ? Math.max(0,Number(controller.music?.currentPlaybackDuration)||0) : 0,
      rows:resources().map(descriptor).filter(Boolean)}
  }
  // MusicKit stays the owner of the account and the playlist contents.
  // Follow only the current unfiltered library, stopping on account/search
  // changes. A partial page remains usable via More after a provider error.
  async function fillPlaylists() {
    const page=controller.sections.playlists, owner=account
    const current=()=>authorized() && owner===account && page===controller.sections.playlists &&
      controller.source==='library' && !controller.query
    for (let pages=1; current() && page.next && !page.loading && !page.error &&
         page.rows.length<2000 && pages<100; pages++) {
      const next=page.next
      await controller.loadMore('playlists')
      if (page.next===next) break
    }
  }
  function requireAuthorization() {
    if (!authorized() || !controller.ready) throw Error('Connect Apple Music before browsing or playing.')
  }
  function selection(id) {
    requireAuthorization()
    const item=resources().find(item=>idFor(item)===id)
    if (!item) throw Error('This Apple Music selection is no longer available. Refresh your library.')
    return item
  }
  function page(value) {
    return {rows:authorized() ? value.rows.map(descriptor).filter(Boolean) : [],
      hasMore:authorized() && !!value.next, loading:value.loading, error:value.error || ''}
  }
  controller.bind()
  return Object.freeze({
    snapshot,
    async prepare() {
      try { await controller.prepare() } catch {}
      const state=snapshot(); changed(state); return state
    },
    // Do not await preparation here: authorize must run in the click gesture.
    authorize() { return controller.connect().then(fillPlaylists).then(()=>snapshot()) },
    // Use the SDK's authenticated channel. Do not mutate browse state, load
    // artwork or pass provider identifiers or playable URLs to the importer.
    async importLibrary(signal, collect) {
      requireAuthorization()
      const owner=account, music=controller.music, generation=controller.generation
      const check=()=>{
        if (signal.aborted || owner!==account || music!==controller.music ||
            generation!==controller.generation || !authorized()) throw Error('Apple Music import canceled.')
      }
      async function read(path,limit) {
        const items=[], seen=new Set()
        let next=path
        while (next) {
          check()
          const url=new URL(next,'https://api.music.apple.com')
          if (url.origin!=='https://api.music.apple.com' || url.pathname!==path ||
              url.username || url.password || url.hash || seen.has(url.href) || seen.size>=100)
            throw Error('Apple Music returned an invalid page.')
          seen.add(url.href)
          const response=await music.api.music(url.pathname+url.search)
          check()
          const page=response?.data
          if (!Array.isArray(page?.data) || (page.next!=null && typeof page.next!=='string'))
            throw Error('Apple Music returned an incomplete collection.')
          if (items.length+page.data.length>limit)
            throw Error('Apple Music collection is too large.')
          items.push(...page.data)
          next=page.next
        }
        return items
      }
      const emit=(name,items)=>{
        check()
        const tracks=[]
        for (const row of items) {
          if (!row || kindFor(row)!=='songs') continue
          const {artists,album,isrc,explicit,durationMs}=descriptor(row)
          const title=row.attributes?.name
          if (typeof title!=='string' || !title.trim() || typeof artists[0]!=='string' || !artists[0].trim()) continue
          tracks.push({title,artists,album:album||undefined,isrc,explicit,durationMs})
        }
        if (tracks.length) collect({name,tracks,skipped:items.length-tracks.length})
      }
      const playlists=await read('/v1/me/library/playlists',200)
      const seen=new Set()
      for (const item of playlists) {
        const name=item?.attributes?.name, id=item?.id
        if (item?.type!=='library-playlists' || typeof name!=='string' || !name.trim() ||
            typeof id!=='string' || !/^[A-Za-z0-9_-][A-Za-z0-9._-]{0,199}$/.test(id) || seen.has(id)) continue
        seen.add(id)
        emit(name,await read('/v1/me/library/playlists/'+id+'/tracks',3000))
      }
      emit('Apple Music saved songs',await read('/v1/me/library/songs',3000))
      check()
    },
    async list({kind,query='',source='library',more=false}={}) {
      requireAuthorization()
      if (!kinds.includes(kind) || !['library','catalog'].includes(source) || typeof query!=='string' || query.length>512) throw Error('Invalid Apple Music browse request.')
      if (more && (controller.query!==query || controller.source!==source)) throw Error('Refresh Apple Music before loading another page.')
      const key=source+'\u0000'+query
      if (more) {
        if (browsePromise) await browsePromise
        await controller.loadMore(kind)
      } else if (browsePromise && browseKey===key) await browsePromise
      else if (controller.query!==query || controller.source!==source || !controller.sections[kind].loaded) {
        controller.query=query; controller.source=source; browseKey=key
        const pending=controller.search(); browsePromise=pending
        try { await pending } finally { if (browsePromise===pending) browsePromise=null }
      }
      if (controller.query!==query || controller.source!==source) throw Error('The Apple Music browse request changed.')
      if (kind==='playlists' && !more && !query && source==='library') await fillPlaylists()
      requireAuthorization()
      if (controller.query!==query || controller.source!==source) throw Error('The Apple Music browse request changed.')
      return page(controller.sections[kind])
    },
    async detail(id,more=false) {
      const item=selection(id)
      if (kindFor(item)==='songs') throw Error('Songs have no child collection.')
      if (more) {
        if (controller.detail?.item!==item) throw Error('Refresh this Apple Music collection first.')
        await controller.loadDetail(true)
      } else await controller.openItem(item)
      return page(controller.detail.page)
    },
    play(id) {
      const item=selection(id), kind=kindFor(item)
      if (kind==='songs') return controller.playItem(item)
      if (['albums','playlists'].includes(kind)) return controller.playCollection(item)
      return Promise.reject(Error('Choose an album or song to play this artist.'))
    },
    control(action,value) {
      if (action==='stop') return controller.stop()
      if (action==='pause' && !disposed) return controller.control('pause')
      requireAuthorization()
      if (!['play','next','previous','seek','volume','shuffle','repeat'].includes(action)) throw Error('Invalid Apple Music playback action.')
      return controller.control(action,value)
    },
    async disconnect() { await controller.disconnect(); changed(snapshot()) },
    bind(key) {
      if (typeof key!=='string' || !key || key.length>512) throw Error('Invalid Apple Music account context.')
      if (account!==key) { account=key; controller.bind(); changed(snapshot()) }
    },
    async destroy() { disposed=true; await controller.destroy(); changed(snapshot()) }
  })
}
