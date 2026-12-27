// Only retain searchable metadata. Ignore provider identifiers, URLs, local
// paths, contacts and listening history even if present in an account export.
const clean = s => typeof s === 'string' ? s.trim() : ''
function track(item) {
  const t = item?.track ?? item
  const title = clean(t?.trackName || t?.title || t?.name || t?.Name)
  const source = t?.artists ?? t?.artistName ?? t?.artist ?? t?.Artist
  const artists = [...new Set((Array.isArray(source) ? source : [source]).map(a => clean(a?.name || a)).filter(Boolean))]
  const isrc = clean(t?.isrc || t?.ISRC).toUpperCase().replaceAll('-', '')
  if (!title || !artists.length) return null
  return {title,artists,...(/^[A-Z]{2}[A-Z0-9]{3}[0-9]{7}$/.test(isrc) ? {isrc} : {})}
}
function playlist(name, rows) {
  if (!Array.isArray(rows)) throw Error('Choose a playlist export with songs and artists.')
  const tracks = rows.map(track).filter(Boolean)
  return {name:clean(name),tracks,skipped:rows.length-tracks.length}
}
function table(text) {
  const first = text.split(/\r?\n/,1)[0]
  const sep = first.includes('\t') ? '\t' : first.includes(',') ? ',' : ';'
  const rows = []
  let row = [], cell = '', quoted = false
  for (let i=0;i<text.length;i++) {
    const c = text[i]
    if (c === '"') {
      if (quoted && text[i+1] === '"') { cell += '"'; i++ }
      else quoted = !quoted
    } else if (!quoted && c === sep) { row.push(cell); cell='' }
    else if (!quoted && (c === '\n' || c === '\r')) {
      if (row.length || cell.trim()) rows.push([...row,cell])
      row=[]; cell=''
    } else cell+=c
    if (row.length>256 || rows.length>10000) throw Error('Choose a smaller playlist file.')
  }
  if (quoted) throw Error('A quoted field is incomplete. Export the playlist again.')
  if (cell.trim() || row.length) rows.push([...row,cell])
  const columns = (rows.shift() || []).map(c=>c.toLowerCase().replace(/[^a-z]/g,''))
  const title=columns.findIndex(c=>['name','trackname','title','tracktitle','song','songname'].includes(c))
  const artist=columns.findIndex(c=>['artist','artists','artistname','artistnames','trackartist'].includes(c))
  if (title<0 || artist<0) throw Error('Include column headings for Title and Artist.')
  const isrc=columns.indexOf('isrc')
  return rows.map(row=>({title:row[title],artists:row[artist]?.split(';'),isrc:row[isrc]}))
}
function appleXML(text) {
  if (/<!ENTITY|<\?xml-stylesheet/i.test(text)) throw Error('Unsupported XML document.')
  const file = new DOMParser().parseFromString(text.replace(/<!DOCTYPE[^>]+>/i,''),'application/xml')
  if (file.documentElement.localName !== 'plist') throw Error('Choose an Apple Music playlist XML file.')
  function fields(dict) {
    const result=Object.create(null)
    if (dict?.localName === 'dict') {
      for(let k=dict.firstElementChild;k?.nextElementSibling;k=k.nextElementSibling.nextElementSibling) {
        if(k.localName==='key') result[k.textContent]=k.nextElementSibling
      }
    }
    return result
  }
  const root=fields(file.documentElement.firstElementChild)
  const tracks=fields(root.Tracks)
  return Array.from(root.Playlists?.children || [], entry=>{
    const list=fields(entry)
    const rows=Array.from(list['Playlist Items']?.children || [],ref=>{
      const song=fields(tracks[fields(ref)['Track ID']?.textContent])
      return {title:song.Name?.textContent, artist:song.Artist?.textContent}
    })
    return playlist(list.Name?.textContent,rows)
  })
}
export function readPlaylists(text,name='Imported playlist') {
  text=text.trim()
  let lists
  if (text.startsWith('<')) lists=appleXML(text)
  else if (/^[\[{]/.test(text)) {
    let data
    try {data=JSON.parse(text)} catch {throw Error('Could not read this JSON export.')}
    const entries=Array.isArray(data) ? [{tracks:data}] : data?.playlists ?? [data]
    if (!Array.isArray(entries)) throw Error('Choose a playlist JSON file.')
    lists=entries.map(p=>playlist(p?.name || name,p?.items ?? p?.tracks?.items ?? p?.tracks))
  } else lists=[playlist(name,table(text))]
  lists=lists.filter(l=>l.tracks.length)
  if (!lists.length) throw Error('No songs with both title and artist were found.')
  return lists
}

export function pickMusicPlaylist() {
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
    #bf-music-picker footer{display:flex;flex-wrap:wrap;gap:10px}
    #bf-music-picker button{flex:auto;cursor:pointer;font-weight:650}
    #bf-music-picker button[type=submit]{background:#b0bafb;color:#10172c}
    #bf-music-picker button:disabled{opacity:.5;cursor:default}
    #bf-music-picker :focus-visible{outline:3px solid #c4cdff;outline-offset:2px}
    #bf-music-picker [hidden]{display:none!important}
  </style><form>
    <h2 id="bf-import-title">Import a playlist</h2>
    <p>Choose Spotify playlist JSON, an Apple Music XML or text export, or a CSV with song titles and artists.</p>
    <label>Playlist file<input type="file" accept=".csv,.tsv,.txt,.json,.xml" required></label>
    <label hidden>Playlist<select></select></label>
    <label hidden>Save as<input type="text" maxlength="200" required></label>
    <p role="status">Your file stays on this device. Bluefin searches your connected library by song title. Review matches before saving.</p>
    <footer><button type="button">Cancel</button><button type="submit" disabled>Match songs</button></footer>
  </form>`
  const [file,name]=box.querySelectorAll('input'), select=box.querySelector('select')
  const status=box.querySelector('[role=status]'), submit=box.querySelector('[type=submit]')
  let lists=[],generation=0
  select.onchange=()=>{
    const list=lists[select.selectedIndex]
    name.value=list.name.slice(0,200)
    name.parentElement.hidden=false
    submit.disabled=list.tracks.length>3000
    status.textContent=submit.disabled ? 'Choose a playlist with up to 3,000 songs.' :
      list.tracks.length+' songs · '+list.skipped+' entries skipped. Only song titles are sent to your selected library for matching.'
  }
  file.onchange=async()=>{
    const epoch=++generation, chosen=file.files[0]
    lists=[];select.replaceChildren()
    submit.disabled=select.parentElement.hidden=name.parentElement.hidden=true
    if (!chosen) return
    try {
      if (chosen.size>8*1024*1024) throw Error('Choose an export up to 8 MB.')
      const bytes=new Uint8Array(await chosen.arrayBuffer())
      if (epoch!==generation || !box.open) return
      const encoding=bytes[0]===255 && bytes[1]===254 ? 'utf-16le' : bytes[0]===254 && bytes[1]===255 ? 'utf-16be' : 'utf-8'
      lists=readPlaylists(new TextDecoder(encoding).decode(bytes),chosen.name.replace(/\.[^.]+$/,''))
      lists.forEach((list,i)=>select.add(new Option(list.name+' · '+list.tracks.length,String(i))))
      select.parentElement.hidden=lists.length===1
      select.onchange()
    } catch(error) {status.textContent=error.message}
  }
  for (const type of ['keydown','keyup','pointerdown','pointerup','click','wheel']) box.addEventListener(type,e=>e.stopPropagation())
  return new Promise(resolve=>{
    let result=null
    box.onclose=()=>{box.remove();resolve(result)}
    box.querySelector('[type=button]').onclick=()=>box.close()
    box.querySelector('form').onsubmit=event=>{
      event.preventDefault()
      if(submit.disabled||!name.value.trim()) return
      result=JSON.stringify({name:name.value.trim(),tracks:lists[select.selectedIndex].tracks})
      box.close()
    }
    document.body.append(box)
    box.showModal()
  })
}
