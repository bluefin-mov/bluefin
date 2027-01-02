// Parsing, identity checks and ordered track lists stay in Rust. The browser
// presents summaries and returns only a selected position and edited name.
const maxBytes = 8 * 1024 * 1024
export async function readPlaylistFile(file, parse, current = () => true) {
  if (!file.size || file.size > maxBytes) throw Error('Choose a nonempty export up to 8 MiB.')
  let bytes
  try { bytes = new Uint8Array(await file.arrayBuffer()) }
  catch { throw Error('Could not read this playlist file.') }
  if (!current()) return null
  if (bytes.length !== file.size) throw Error('The playlist file changed. Choose it again.')
  const fallback = file.name.replace(/\.[^.]+$/, '')
  const {lists, error} = JSON.parse(parse(bytes, fallback))
  if (error) throw Error(error)
  return lists
}

export function pickMusicPlaylist(parse) {
  if (document.getElementById('bf-music-picker')) return Promise.resolve(null)
  const box=document.createElement('dialog')
  box.id='bf-music-picker'
  box.setAttribute('aria-labelledby','bf-import-title')
  box.innerHTML=`<style>
    #bf-music-picker{box-sizing:border-box;width:min(450px,94vw);max-height:90dvh;overflow:auto;padding:clamp(18px,5vw,30px);color:#f4f6ff;background:#122136f7;border:1px solid #bdccff40;border-radius:26px;box-shadow:0 22px 80px #0007;font:16px/1.45 system-ui,sans-serif;color-scheme:dark;text-align:left}
    #bf-music-picker::backdrop{background:#0309159c;backdrop-filter:blur(12px)}
    #bf-music-picker h2{letter-spacing:-.03em;margin:0 0 6px;font-size:26px}
    #bf-music-picker p{font-size:14px;color:#c3cee2;margin:8px 0 16px;overflow-wrap:anywhere}
    #bf-music-picker label{font-size:14px;font-weight:650}
    #bf-music-picker :is(input,select,button){font:inherit;background:#ffffff10;color:inherit;box-sizing:border-box;padding:12px;border:1px solid #bdccff33;border-radius:14px;min-height:46px}
    #bf-music-picker :is(input,select){display:block;width:100%;margin:6px 0 14px}
    #bf-music-picker textarea{width:100%;box-sizing:border-box;display:block;font:inherit}
    #bf-music-picker details{margin:12px 0} #bf-music-picker summary{cursor:pointer}
    #bf-music-picker input[type=checkbox]{width:21px;height:21px;min-height:0;display:inline-block;vertical-align:middle;margin:0 6px 0 0}
    #bf-music-picker footer{display:flex;flex-wrap:wrap;gap:10px}
    #bf-music-picker button{flex:auto;cursor:pointer;font-weight:650}
    #bf-music-picker button[type=submit]{background:#b0bafb;color:#10172c}
    #bf-music-picker button:disabled{opacity:.5;cursor:default}
    #bf-music-picker :focus-visible{outline:3px solid #c4cdff;outline-offset:2px}
    #bf-music-picker [hidden]{display:none!important}
  </style><form>
    <h2 id="bf-import-title">Import music</h2>
    <details><summary>How to get your music list</summary>
      <p>Spotify · In your account privacy settings, request Account data. Unzip it and choose only Playlist*.json and YourLibrary.json together.</p>
      <p>Apple Music · On Mac choose File → Library → Export Library. Select the XML here. For other services use CSV, TSV, text, JSON, XSPF, PLS or extended M3U with titles and artists.</p>
    </details>
    <label>Playlist or library files<input type="file" accept=".csv,.tsv,.txt,.json,.xml,.xspf,.m3u,.m3u8,.pls" multiple></label>
    <details><summary>Paste a list instead</summary>
      <label>One artist - title per line, or a table with column headings<textarea rows="4" maxlength="1000000" spellcheck="false" autocomplete="off" autocorrect="off"></textarea></label>
      <button type="button" data-read>Read list</button>
    </details>
    <label hidden><input type="checkbox" data-all> Save matches for every collection</label>
    <label hidden>Playlist<select></select></label>
    <label hidden>Save as<input type="text" maxlength="200" required></label>
    <p role="status">Your file stays on this device. Bluefin searches your connected library by song title. Review matches before saving.</p>
    <footer><button type="button">Cancel</button><button type="submit" disabled>Match songs</button></footer>
  </form>`
  const file=box.querySelector('[type=file]'), name=box.querySelector('[type=text]'), select=box.querySelector('select')
  const all=box.querySelector('[data-all]'), pasted=box.querySelector('textarea')
  const status=box.querySelector('[role=status]'), submit=box.querySelector('[type=submit]')
  let lists = [], generation = 0
  name.oninput = () => {
    const batch=all.checked && lists.length>1
    submit.textContent=batch ? 'Import all' : 'Match songs'
    select.parentElement.hidden=batch || lists.length<=1
    name.parentElement.hidden=batch || !lists.length
    if (batch) {
      submit.disabled=lists.some(l=>!l.count || l.count>3000 || !l.name.trim() || [...l.name].length>200 || new TextEncoder().encode(l.name).length>256)
      status.textContent=submit.disabled ? 'Choose collections with valid names and 1–3,000 songs each.'
        : lists.length+' collections · '+lists.reduce((n,l)=>n+l.count,0)+' songs · '+lists.reduce((n,l)=>n+l.skipped,0)+' entries skipped. Save matching songs in private playlists. Review missing songs afterward.'
      return
    }
    const list = lists[select.selectedIndex]
    const title = name.value.trim()
    submit.disabled = true
    if (!list) return
    if (list.count > 3000) {
      status.textContent = 'Choose a playlist with up to 3,000 songs.'
    } else if (!title || [...title].length > 200 || new TextEncoder().encode(title).length > 256) {
      status.textContent = 'Enter a playlist name up to 200 characters and 256 bytes.'
    } else {
      submit.disabled = false
      const songs = list.count === 1 ? '1 song' : list.count + ' songs'
      const skipped = list.skipped === 1 ? '1 entry' : list.skipped + ' entries'
      status.textContent = songs + ' · ' + skipped +
        ' skipped. Only song titles are sent to your selected library for matching.'
    }
  }
  select.onchange = () => {
    const list = lists[select.selectedIndex]
    if (!list) return
    name.value = list.name
    name.parentElement.hidden = false
    name.oninput()
  }
  all.onchange=name.oninput
  async function read(files) {
    const epoch = ++generation
    const current = () => epoch === generation && box.open
    lists = []
    all.checked=false
    select.replaceChildren()
    submit.disabled = all.parentElement.hidden = select.parentElement.hidden = name.parentElement.hidden = true
    status.textContent = files.length ? 'Reading music lists on this device…' : 'Choose a playlist file.'
    parse(new Uint8Array(),'__bluefin_reset__')
    if (!files.length) return
    try {
      if(files.length>200 || files.reduce((n,f)=>n+f.size,0)>maxBytes)
        throw Error('Choose up to 200 files and 8 MiB at a time.')
      const staged=[]
      for (const chosen of files) {
        const result = await readPlaylistFile(chosen, parse, current)
        if (!current() || !result) return
        staged.push(...result)
      }
      lists=staged
      lists.forEach((list, i) => select.add(new Option(list.name + ' · ' + list.count, String(i))))
      all.parentElement.hidden=lists.length<2
      select.onchange()
    } catch (error) {
      if (current()) {
        parse(new Uint8Array(),'__bluefin_reset__')
        status.textContent = error.message
      }
    }
  }
  file.onchange = () => {
    pasted.value=''
    return read(Array.from(file.files))
  }
  pasted.oninput=()=>{file.value='';read([])}
  box.querySelector('[data-read]').onclick=()=>read([new File([pasted.value], 'Pasted songs.txt')])
  for (const type of ['keydown','keyup','pointerdown','pointerup','click','wheel']) box.addEventListener(type,e=>e.stopPropagation())
  return new Promise(resolve => {
    let result = null
    box.onclose = () => {
      ++generation
      box.remove()
      resolve(result)
    }
    box.querySelector('footer button').onclick = () => box.close()
    box.querySelector('form').onsubmit = event => {
      event.preventDefault()
      name.oninput()
      if (submit.disabled || !box.open) return
      result = JSON.stringify(all.checked && lists.length>1
        ? {imports:lists.map((list,index)=>[index,list.name])}
        : [select.selectedIndex, name.value.trim()])
      box.close()
    }
    document.body.append(box)
    box.showModal()
  })
}

// Official, read-only Spotify API integration. Credentials live only inside the
// active dialog. No refresh token is retained and no provider token enters Rust.
const spotifyApi = 'https://api.spotify.com'
const spotifyScopes = 'playlist-read-private user-library-read'
const sourceLimit = 3000
function sourceError(status) {
  if (status === 401) return Error('Your Spotify session expired. Sign in again.')
  if (status === 403) return Error('Spotify denied access. Check your app registration, account access and granted permissions.')
  if (status === 429) return Error('Spotify is limiting requests. Wait a little, then sign in again.')
  return Error('Spotify could not complete this request. Try again later.')
}
function safeSpotifyUrl(path) {
  const url = new URL(path, spotifyApi)
  if (url.origin !== spotifyApi || !url.pathname.startsWith('/v1/') || url.username || url.password || url.hash) {
    throw Error('Spotify returned an invalid page link.')
  }
  return url.href
}
async function spotifyRequest(path, token, signal, request = fetch) {
  let response
  try {
    response = await request(safeSpotifyUrl(path), {
      headers:{Authorization:'Bearer ' + token}, credentials:'omit', cache:'no-store',
      redirect:'error', referrerPolicy:'no-referrer',
      signal: signal ? AbortSignal.any([signal, AbortSignal.timeout(20000)]) : AbortSignal.timeout(20000)
    })
  } catch (error) {
    if (signal?.aborted) throw Error('Import canceled.')
    throw Error('Could not reach Spotify. Check your connection and try again.')
  }
  if (!response.ok) throw sourceError(response.status)
  try { return await response.json() } catch { throw Error('Spotify returned an unreadable response.') }
}
async function spotifyPages(path, token, signal, limit, request) {
  const rows=[], seen=new Set()
  while (path) {
    const url=safeSpotifyUrl(path)
    if (seen.has(url) || seen.size >= 100) throw Error('Spotify returned too many pages. Choose a smaller collection.')
    seen.add(url)
    const page=await spotifyRequest(url, token, signal, request)
    if (!Array.isArray(page.items)) throw Error('Spotify returned an unreadable collection.')
    rows.push(...page.items)
    if (rows.length > limit || (Number.isFinite(page.total) && page.total > limit)) {
      throw Error('Choose a collection with up to ' + limit.toLocaleString('en-US') + ' entries.')
    }
    path=page.next
  }
  return rows
}
export async function readSpotifyPlaylists(token, signal, request) {
  const me=await spotifyRequest('/v1/me',token,signal,request)
  if (typeof me.id !== 'string' || !me.id) throw Error('Spotify did not identify your account.')
  const rows=await spotifyPages('/v1/me/playlists?limit=50',token,signal,1000,request)
  // Policy permits transfer of the user's own playlists, not followed/editorial lists.
  return [{id:'liked',name:'Liked Songs',url:'https://open.spotify.com/collection/tracks'},
    ...rows.filter(p => p?.owner?.id === me.id && /^[A-Za-z0-9]+$/.test(p.id) && typeof p.name === 'string')
      .map(p => ({id:p.id,name:p.name,url:'https://open.spotify.com/playlist/'+p.id}))]
}
export async function readSpotifyTracks(list, token, signal, request, skipEmpty=false) {
  if (list.id !== 'liked' && !/^[A-Za-z0-9]+$/.test(list.id)) throw Error('Choose a Spotify playlist.')
  const path=list.id === 'liked' ? '/v1/me/tracks?limit=50' : '/v1/playlists/'+list.id+'/items?limit=50'
  const rows=await spotifyPages(path,token,signal,sourceLimit,request)
  const tracks=[]
  let skipped=0
  for (const row of rows) {
    const track=row?.item ?? row?.track
    const artists=track?.artists?.map(a => a?.name).filter(a => typeof a === 'string' && a.trim())
    if (!track || row.is_local || track.is_local || track.type !== 'track' ||
        typeof track.name !== 'string' || !track.name.trim() || !artists?.length) { ++skipped; continue }
    tracks.push({title:track.name,artists,
      ...(typeof track.album?.name === 'string' ? {album:track.album.name} : {}),
      ...(typeof track.external_ids?.isrc === 'string' ? {isrc:track.external_ids.isrc} : {}),
      ...(Number.isSafeInteger(track.duration_ms) && track.duration_ms >= 0 ? {durationMs:track.duration_ms} : {})})
  }
  if (!tracks.length && skipEmpty) return null
  if (!tracks.length) throw Error('This collection has no song titles and artists to match.')
  const bytes=new TextEncoder().encode(JSON.stringify({name:list.name,tracks,skipped}))
  if (bytes.length > 1000000) throw Error('Choose a smaller playlist.')
  return bytes
}
function randomOAuthValue() {
  return btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32))))
    .replaceAll('+','-').replaceAll('/','_').replaceAll('=','')
}
export async function authorizeSpotify(clientId, redirectUri, signal) {
  if (!/^[A-Za-z0-9]{16,128}$/.test(clientId)) throw Error('Enter the Client ID from your Spotify developer app. Never enter a client secret.')
  const callback=new URL(redirectUri)
  if (callback.origin !== location.origin || callback.search || callback.hash ||
      (callback.protocol !== 'https:' && !['127.0.0.1','[::1]'].includes(callback.hostname))) {
    throw Error('Register a same-origin HTTPS callback URL (or a loopback IP for local development).')
  }
  if (signal?.aborted) throw Error('Import canceled.')
  const state=randomOAuthValue(), verifier=randomOAuthValue()
  // Open synchronously within the button gesture; COOP may sever the opener.
  const popup=window.open('about:blank','bluefin-spotify-'+state,'popup,width=520,height=720')
  if (!popup) throw Error('Allow the sign-in popup, then try again.')
  let channel, timer, listener, abort
  const response=new Promise((resolve,reject) => {
    const receive=data => {
      if (!data || data.type !== 'bluefin-music-oauth' || data.state !== state) return
      if (data.error) { reject(Error('Spotify sign-in was declined or failed.')); return }
      if (typeof data.code === 'string' && data.code.length > 0 && data.code.length <= 4096) resolve(data.code)
    }
    listener=event => {
      if (event.origin === callback.origin && event.source === popup) receive(event.data)
    }
    window.addEventListener('message',listener)
    if (typeof BroadcastChannel !== 'undefined') {
      channel=new BroadcastChannel('bluefin-music-oauth-'+state)
      channel.onmessage=event => receive(event.data)
    }
    abort=() => reject(Error('Import canceled.'))
    signal?.addEventListener('abort',abort,{once:true})
    timer=setTimeout(() => reject(Error('Sign-in timed out. Try again.')),180000)
  })
  // Attach rejection handling while preparing the challenge, including cancellation.
  response.catch(() => {})
  try {
    const digest=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(verifier))
    if (signal?.aborted) throw Error('Import canceled.')
    const challenge=btoa(String.fromCharCode(...new Uint8Array(digest))).replaceAll('+','-').replaceAll('/','_').replaceAll('=','')
    const params=new URLSearchParams({client_id:clientId,response_type:'code',redirect_uri:callback.href,
      state,scope:spotifyScopes,code_challenge_method:'S256',code_challenge:challenge})
    popup.location.href='https://accounts.spotify.com/authorize?'+params
    const code=await response
    const result=await fetch('https://accounts.spotify.com/api/token',{
      method:'POST',headers:{'Content-Type':'application/x-www-form-urlencoded'},
      body:new URLSearchParams({client_id:clientId,grant_type:'authorization_code',code,
        redirect_uri:callback.href,code_verifier:verifier}),
      credentials:'omit',cache:'no-store',redirect:'error',referrerPolicy:'no-referrer',
      signal:signal ? AbortSignal.any([signal,AbortSignal.timeout(20000)]) : AbortSignal.timeout(20000)
    })
    if (!result.ok) throw sourceError(result.status)
    const data=await result.json()
    if (typeof data.access_token !== 'string' || !data.access_token || data.token_type?.toLowerCase() !== 'bearer') {
      throw Error('Spotify did not return a usable sign-in session.')
    }
    const scopes=new Set((data.scope || '').split(' '))
    if (spotifyScopes.split(' ').some(scope => !scopes.has(scope))) throw Error('Allow playlist and saved-song read access, then try again.')
    return data.access_token
  } finally {
    clearTimeout(timer)
    signal?.removeEventListener('abort',abort)
    window.removeEventListener('message',listener)
    channel?.close()
    popup.close()
  }
}

export function pickMusicServicePlaylist(provider, parse, registration) {
  if (document.getElementById('bf-music-picker')) return Promise.resolve(null)
  if (!['apple','spotify'].includes(provider)) return Promise.reject(Error('Choose a supported music service.'))
  const box=document.createElement('dialog'), controller=new AbortController()
  box.id='bf-music-picker'
  box.setAttribute('aria-labelledby','bf-source-title')
  box.innerHTML=`<style>
    #bf-music-picker{box-sizing:border-box;width:min(490px,94vw);max-height:90dvh;overflow:auto;padding:26px;color:#f4f6ff;background:#122136fa;border:1px solid #bdccff40;border-radius:26px;font:16px/1.45 system-ui,sans-serif;color-scheme:dark}
    #bf-music-picker::backdrop{background:#030915ad;backdrop-filter:blur(12px)}
    #bf-music-picker h2{margin:0;font-size:25px}#bf-music-picker p{font-size:14px;color:#c3cee2;overflow-wrap:anywhere}
    #bf-music-picker :is(input,select,button){font:inherit;box-sizing:border-box;min-height:46px;padding:11px;border:1px solid #bdccff44;border-radius:12px;background:#ffffff10;color:inherit}
    #bf-music-picker :is(input,select){display:block;width:100%;margin:6px 0 12px}#bf-music-picker label{font-size:14px}
    #bf-music-picker .batch{display:flex;align-items:center;gap:10px;margin:14px 0}
    #bf-music-picker input[data-all]{flex:none;width:22px;height:22px;min-height:0;margin:0;accent-color:#a5befc}
    #bf-music-picker footer{display:flex;gap:10px;margin-top:15px}#bf-music-picker footer button{flex:1}
    #bf-music-picker a{color:#c4cdff}#bf-music-picker button{cursor:pointer}#bf-music-picker button:disabled{opacity:.5;cursor:default}
    #bf-music-picker [data-connect],#bf-music-picker [data-assistant]{width:100%;margin-top:10px}
    #bf-music-picker [data-connect]{background:#c3cff7;color:#101728;font-weight:650}
    #bf-music-picker summary{cursor:pointer;padding:12px 0}
    #bf-music-picker :focus-visible{outline:3px solid #c4cdff;outline-offset:2px}#bf-music-picker [hidden]{display:none!important}
  </style><form>
    <h2 id="bf-source-title"></h2><p data-intro></p>
    <section data-setup><details data-settings hidden><summary>Use a personal Spotify app</summary>
    <label>Spotify app Client ID<input name="client" autocomplete="off" spellcheck="false"></label>
    <p>Create your own Spotify developer app and register this exact redirect URI: <strong data-callback></strong>. Account access depends on Spotify's app tier and allowlist.</p>
    <p><a href="https://developer.spotify.com/dashboard" target="_blank" rel="noopener noreferrer">Spotify developer dashboard</a></p></details>
    <label class="batch"><input type="checkbox" data-all checked> Automatically save all my playlists and Liked Songs to Bluefin</label>
    <button type="button" data-connect>Sign in to Spotify</button></section>
    <section data-choices hidden><label>Collection<select></select></label>
    <p><a data-source target="_blank" rel="noopener noreferrer">Open in Spotify</a></p>
    <label>Save as<input name="title" maxlength="200" autocomplete="off"></label></section>
    <p role="status" aria-live="polite"></p>
    <button type="button" data-assistant>Import with Music Assistant</button>
    <footer><button type="button" data-cancel>Cancel</button><button type="button" data-file>Use a file</button><button type="submit" disabled>Match songs</button></footer>
  </form>`
  const $=selector => box.querySelector(selector)
  const client=$('[name=client]'), title=$('[name=title]'), select=$('select'), status=$('[role=status]')
  const connect=$('[data-connect]'), submit=$('[type=submit]'), setup=$('[data-setup]'), choices=$('[data-choices]')
  const config=globalThis.bluefinMusicSources || {}, apple=provider==='apple'
  const sdk=apple && globalThis.bluefinAppleMusicSource
  const callback=new URL(!apple && config.spotifyRedirectUri || '/music-auth',location.origin).href
  $('[data-callback]').textContent=callback
  let token='', lists=[], generation=0, result=null, useFile=false, busy=false
  $('#bf-source-title').textContent=apple ? 'Apple Music import' : 'Import from Spotify'
  $('[data-intro]').textContent=apple
    ? 'Match your playlists and saved songs to your Bluefin library, including Favorite Songs when Apple provides it. Apple Music stays unchanged.'
    : 'Match your own playlists and Liked Songs to your Bluefin library. Spotify stays unchanged. Review missing songs after import.'
  submit.hidden=true
  connect.disabled=true
  async function prepare() {
    if (apple) {
      $('.batch').hidden=true
      connect.textContent='Sign in with Apple Music'
      status.textContent='Checking Apple Music…'
      const state=sdk && (sdk.snapshot().prepared ? sdk.snapshot() : await sdk.prepare())
      if (!box.open) return
      if (!state?.prepared) {
        connect.hidden=true
        status.textContent='Direct Apple Music sign-in is unavailable here. You can import from a linked Music Assistant account.'
        return
      }
      status.textContent=''
      if (state.authorized) connect.textContent='Import from Apple Music'
      connect.disabled=false
      return
    }
    // A hosting application can supply a public ID. A connected library
    // may only suggest one for Bluefin's exact built-in callback.
    let configured=typeof config.spotifyClientId==='string' && /^[A-Za-z0-9]{16,128}$/.test(config.spotifyClientId)
    if (configured) client.value=config.spotifyClientId
    if (!configured && registration) {
      status.textContent='Checking your library’s Spotify connection…'
      let timer
      try {
        const raw=await Promise.race([registration,new Promise(resolve=>{timer=setTimeout(resolve,6000)})])
        if (!box.open) return
        const data=typeof raw==='string' && JSON.parse(raw)
        if (typeof data?.clientId==='string' && /^[a-f0-9]{32}$/i.test(data.clientId) &&
            data.redirectUri===location.origin+'/music-auth' && callback===data.redirectUri) {
          client.value=data.clientId
          configured=true
        }
      } catch {} finally { clearTimeout(timer) }
    }
    $('[data-settings]').hidden=!!configured
    status.textContent=configured ? '' : 'Direct Spotify sign-in isn’t set up for this library. You can import from a linked Music Assistant account.'
    client.oninput=()=>{
      connect.disabled=!/^[A-Za-z0-9]{16,128}$/.test(client.value.trim())
      if (!connect.disabled) status.textContent=''
    }
    client.oninput()
  }
  const validTitle=() => title.value.trim() && [...title.value.trim()].length <= 200 && new TextEncoder().encode(title.value.trim()).length <= 256
  title.oninput=() => { submit.disabled=busy || !lists[select.selectedIndex] || !validTitle() }
  select.onchange=() => {
    ++generation
    const list=lists[select.selectedIndex]
    if (!list) return
    title.value=list.name
    $('[data-source]').href=list.url
    title.oninput()
    status.textContent='Only your own playlists and personal Liked Songs are available. Review library matches before saving.'
  }
  const reset=()=>parse(new Uint8Array(),'__bluefin_reset__')
  function stage(bytes,list) {
    const parsed=JSON.parse(parse(bytes,list.name))
    if (parsed.error) throw Error(parsed.error)
    if (parsed.lists?.length!==1 || !parsed.lists[0].count || parsed.lists[0].count>sourceLimit)
      throw Error('Choose a playlist with 1–3,000 songs.')
    return parsed.offset ?? 0
  }
  connect.onclick=async () => {
    if (busy) return
    busy=true; connect.disabled=true; submit.disabled=true
    if (apple) {
      try {
        status.textContent='Connecting to Apple Music…'
        if (!sdk.snapshot().authorized) await sdk.authorize()
        if (!box.open) return
        if (!sdk.snapshot().authorized) throw Error('Apple Music sign-in did not finish.')
        const imports=[]
        let total=0
        status.textContent='Reading your Apple Music library…'
        await sdk.importLibrary(controller.signal,list=>{
          if (!box.open) throw Error('Canceled')
          const bytes=new TextEncoder().encode(JSON.stringify(list))
          total+=bytes.length
          if (imports.length>=200 || total>8*1024*1024 || bytes.length>1000000)
            throw Error('This library is too large for a single import.')
          imports.push([stage(bytes,list),list.name])
          status.textContent='Read '+imports.length+' Apple Music collections…'
        })
        if (!box.open) return
        if (!imports.length) throw Error('No songs available.')
        result=JSON.stringify({imports})
        box.close()
      } catch {
        if (box.open) {
          reset()
          status.textContent='Apple Music import did not finish. Nothing was saved. Check your account and connection or try a smaller library.'
        }
      } finally {
        busy=false
        connect.disabled=false
      }
      return
    }
    status.textContent='Complete Spotify sign-in in the popup…'
    try {
      const authorized=await authorizeSpotify(client.value.trim(),callback,controller.signal)
      if (!box.open) return
      token=authorized
      status.textContent='Reading your playlist names…'
      const loaded=await readSpotifyPlaylists(token,controller.signal)
      if (!box.open) return
      lists=[...new Map(loaded.map(list=>[list.id,list])).values()]
      let issue=''
      if ($('[data-all]').checked) {
        try {
          if (lists.length>200) throw Error('Choose one playlist at a time for collections over 200.')
          const imports=[]
          let total=0
          for (const [index,list] of lists.entries()) {
            status.textContent='Reading collection '+(index+1)+' of '+lists.length+'…'
            const bytes=await readSpotifyTracks(list,token,controller.signal,undefined,true)
            if (!box.open) return
            if (!bytes) continue
            total+=bytes.length
            if (total>8*1024*1024) throw Error('Choose one playlist at a time for imports over 8 MiB.')
            imports.push([stage(bytes,list),list.name])
          }
          if (!imports.length) throw Error('No playlists with song metadata were found.')
          result=JSON.stringify({imports})
          box.close()
          return
        } catch(error) {
          if (!box.open) return
          reset()
          issue='Nothing was saved. '+error.message+' You can choose a single playlist.'
        }
      }
      select.replaceChildren()
      lists.forEach((list,i) => select.add(new Option(list.name,String(i))))
      setup.hidden=true; choices.hidden=false; submit.hidden=false
      select.onchange()
      if (issue) status.textContent=issue
    } catch (error) {
      token=''
      if (box.open) status.textContent=error.message
    } finally {
      busy=false; connect.disabled=false
      if (box.open) title.oninput()
    }
  }
  for (const type of ['keydown','keyup','pointerdown','pointerup','click','wheel']) box.addEventListener(type,e=>e.stopPropagation())
  return new Promise(resolve => {
    box.onclose=() => {
      ++generation; controller.abort(); token=''; lists=[]; client.value=''; box.remove()
      if (useFile) {
        resolve(pickMusicPlaylist(parse))
      } else resolve(result)
    }
    $('[data-cancel]').onclick=() => box.close()
    $('[data-file]').onclick=() => { useFile=true; box.close() }
    $('[data-assistant]').onclick=() => { result='music-assistant'; box.close() }
    $('form').onsubmit=async event => {
      event.preventDefault()
      if (busy || !token || !validTitle() || !lists[select.selectedIndex]) return
      const epoch=++generation, list=lists[select.selectedIndex], name=title.value.trim()
      busy=true; submit.disabled=true; select.disabled=true; title.disabled=true
      status.textContent='Reading song metadata from Spotify…'
      try {
        const bytes=await readSpotifyTracks(list,token,controller.signal)
        if (!box.open || epoch !== generation) return
        result=JSON.stringify([stage(bytes,list),name]); box.close()
      } catch (error) {
        if (box.open && epoch === generation) {
          status.textContent=error.message
          if (/session expired|denied access/.test(error.message)) {
            token=''; setup.hidden=false; choices.hidden=true; lists=[]
          }
        }
      } finally {
        busy=false; select.disabled=false; title.disabled=false
        if (box.open) title.oninput()
      }
    }
    document.body.append(box); box.showModal()
    prepare().catch(()=>{ if (box.open) status.textContent='Could not connect to this service. Try Music Assistant or reopen this panel.' })
  })
}
