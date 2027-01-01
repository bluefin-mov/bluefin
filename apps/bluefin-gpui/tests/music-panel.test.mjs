import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'

const source = readFileSync(new URL('../music-panel.js', import.meta.url))
const {readPlaylistFile, pickMusicPlaylist} = await import('data:text/javascript;base64,' + source.toString('base64'))

const summaries = [
  {name:'Morning', count:3001, skipped:0},
  {name:'Evening', count:3, skipped:1}
]
const parse = () => JSON.stringify({lists:summaries})

test('desktop and web share the Rust parser, including UTF-16 and local filenames', async () => {
  const data = new Uint8Array([255,254,65,0])
  const file = new File([data], 'Night.mix.tsv')
  const result = await readPlaylistFile(file, (bytes, title) => {
    assert.deepEqual(bytes, data)
    assert.equal(title, 'Night.mix')
    return parse()
  })
  assert.deepEqual(result, summaries)
  await assert.rejects(readPlaylistFile(file, () => '{"error":"Unsupported playlist."}'), /Unsupported playlist/)
})

test('oversized, empty, changed or superseded files never reach the parser', async () => {
  for (const size of [0, 8*1024*1024+1]) {
    await assert.rejects(readPlaylistFile({size, arrayBuffer:assert.fail}, assert.fail), /8 MiB/)
  }
  await assert.rejects(readPlaylistFile({size:2, arrayBuffer:() => new ArrayBuffer(1)}, assert.fail), /changed/)
  assert.equal(await readPlaylistFile(new File(['X'], 'mix.json'), assert.fail, () => false), null)
  await assert.rejects(readPlaylistFile({size:2, arrayBuffer:() => { throw Error('private detail') }}, assert.fail),
    error => !error.message.includes('private detail'))
})

function picker(t, callback) {
  const file = {files:[]}, name = {parentElement:{}, value:''}, status = {}, submit = {}, cancel = {}, form = {}
  const select = {parentElement:{}, options:[], selectedIndex:-1,
    replaceChildren() { this.options=[]; this.selectedIndex=-1 },
    add(option) { this.options.push(option); if (this.selectedIndex<0) this.selectedIndex=0 }}
  const all={parentElement:{}}, pasted={}, read={}
  const box = {
    setAttribute() {}, addEventListener() {}, querySelectorAll:() => [file,name],
    querySelector:key => ({select,'[role=status]':status,'[type=submit]':submit,'footer button':cancel,form,
      '[type=file]':file,'[type=text]':name,'[data-all]':all,'[data-read]':read,textarea:pasted})[key],
    showModal() { this.open=true }, close() { this.open=false; this.onclose() }, remove() {}
  }
  globalThis.document = {createElement:() => box, getElementById:() => box.open && box, body:{append() {}}}
  globalThis.Option = class { constructor(text) { this.text=text } }
  t.after(() => { delete globalThis.document; delete globalThis.Option })
  const result = pickMusicPlaylist(callback)
  return {select, submit, name, status, result, cancel, all, read, pasted, file,
    choose(entry) { file.files=[entry]; return file.onchange() },
    confirm() { form.onsubmit({preventDefault(){}}) }}
}

test('a single bounded selection returns only the index and edited name', async t => {
  const p = picker(t, parse)
  await p.choose(new File(['omitted'], 'list.json'))
  assert.equal(p.select.options.length, 2)
  assert.equal(p.submit.disabled, true)
  p.select.selectedIndex=1
  p.select.onchange()
  assert.match(p.status.textContent, /3 songs · 1 entry skipped/)
  p.name.value='界'.repeat(90)
  p.name.oninput()
  assert.equal(p.submit.disabled, true)
  p.name.value=' Evening mix '
  p.confirm()
  assert.equal(await p.result, '[1,"Evening mix"]')
})

test('cancel and replacement fence delayed file reads and do not expose stale errors', async t => {
  const parsed = []
  const p = picker(t, (_,name) => { parsed.push(name); return parse() })
  assert.equal(await pickMusicPlaylist(assert.fail), null)
  const pending = Promise.withResolvers()
  const first = p.choose({name:'first.csv', size:1, arrayBuffer:() => pending.promise})
  await p.choose(new File(['X'], 'current.csv'))
  pending.reject(Error('stale'))
  await first
  assert.match(p.status.textContent, /3,000/)
  const last = p.choose(new File(['X'], 'canceled.csv'))
  p.cancel.onclick()
  await last
  assert.deepEqual(parsed.filter(n=>n!=='__bluefin_reset__'), ['current'])
  assert.equal(await p.result, null)
})

test('the portable picker has no network, credentials or durable storage surface', () => {
  assert.doesNotMatch(source.toString().split('// Official, read-only Spotify API integration.')[0], /\b(fetch|XMLHttpRequest|sendBeacon|localStorage|sessionStorage|indexedDB|credentials)\b/)
})

test('choosing multiple exports is atomic and returns the selected collection indices', async t=>{
  const p=picker(t,(_,name)=>JSON.stringify(name==='bad'?{error:'bad data'}:{lists:[{name,count:2,skipped:0}]}))
  p.file.files=['one','bad'].map(n=>new File(['x'],n+'.json'))
  await p.file.onchange()
  assert.equal(p.submit.disabled,true)
  assert.equal(p.select.options.length,0)
  p.file.files=['one','two'].map(n=>new File(['x'],n+'.json'))
  await p.file.onchange()
  p.all.checked=true
  p.all.onchange()
  assert.equal(p.submit.textContent,'Import all')
  p.confirm()
  assert.deepEqual(JSON.parse(await p.result),{imports:[[0,'one'],[1,'two']]})
})

test('pasted lists use the same parser and cannot submit stale text',async t=>{
  const p=picker(t,(bytes,name)=>JSON.stringify({lists:[{name,count:1,skipped:0}]}))
  p.pasted.value='Artist - Title'
  await p.read.onclick()
  assert.equal(p.submit.disabled,false)
  p.pasted.oninput()
  assert.equal(p.submit.disabled,true)
  p.cancel.onclick()
  assert.equal(await p.result,null)
})
