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
    #bf-music-picker footer{display:flex;flex-wrap:wrap;gap:10px}
    #bf-music-picker button{flex:auto;cursor:pointer;font-weight:650}
    #bf-music-picker button[type=submit]{background:#b0bafb;color:#10172c}
    #bf-music-picker button:disabled{opacity:.5;cursor:default}
    #bf-music-picker :focus-visible{outline:3px solid #c4cdff;outline-offset:2px}
    #bf-music-picker [hidden]{display:none!important}
  </style><form>
    <h2 id="bf-import-title">Import a playlist</h2>
    <p>Choose a playlist export with song titles and artists. Supports Spotify JSON, Apple Music XML or text, CSV, TSV, XSPF, PLS and extended M3U. Links or IDs alone cannot be matched.</p>
    <label>Playlist file<input type="file" accept=".csv,.tsv,.txt,.json,.xml,.xspf,.m3u,.m3u8,.pls" required></label>
    <label hidden>Playlist<select></select></label>
    <label hidden>Save as<input type="text" maxlength="200" required></label>
    <p role="status">Your file stays on this device. Bluefin searches your connected library by song title. Review matches before saving.</p>
    <footer><button type="button">Cancel</button><button type="submit" disabled>Match songs</button></footer>
  </form>`
  const [file,name]=box.querySelectorAll('input'), select=box.querySelector('select')
  const status=box.querySelector('[role=status]'), submit=box.querySelector('[type=submit]')
  let lists = [], generation = 0
  name.oninput = () => {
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
  file.onchange = async () => {
    const epoch = ++generation, chosen = file.files[0]
    const current = () => epoch === generation && box.open
    lists = []
    select.replaceChildren()
    submit.disabled = select.parentElement.hidden = name.parentElement.hidden = true
    status.textContent = chosen ? 'Reading playlist on this device…' : 'Choose a playlist file.'
    if (!chosen) return
    try {
      const result = await readPlaylistFile(chosen, parse, current)
      if (!current() || !result) return
      lists = result
      lists.forEach((list, i) => select.add(new Option(list.name + ' · ' + list.count, String(i))))
      select.parentElement.hidden = lists.length === 1
      select.onchange()
    } catch (error) {
      if (current()) status.textContent = error.message
    }
  }
  for (const type of ['keydown','keyup','pointerdown','pointerup','click','wheel']) box.addEventListener(type,e=>e.stopPropagation())
  return new Promise(resolve => {
    let result = null
    box.onclose = () => {
      ++generation
      box.remove()
      resolve(result)
    }
    box.querySelector('[type=button]').onclick = () => box.close()
    box.querySelector('form').onsubmit = event => {
      event.preventDefault()
      name.oninput()
      if (submit.disabled || !box.open) return
      result = JSON.stringify([select.selectedIndex, name.value.trim()])
      box.close()
    }
    document.body.append(box)
    box.showModal()
  })
}
