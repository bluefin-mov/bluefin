import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'

const source = readFileSync(new URL('../music-panel.js',import.meta.url))
const {readPlaylists} = await import('data:text/javascript;base64,' + source.toString('base64'))

test('Spotify export keeps separate lists and only metadata for matching', () => {
  const rows = readPlaylists(JSON.stringify({playlists:[
    {name:'Morning',owner:'omit',items:[{track:{trackName:'One',artistName:'A',trackUri:'private'}},{episode:{}}]},
    {name:'Evening',tracks:{items:[{track:{name:'Two',artists:[{name:'B'},{name:'C'}],uri:'private'}}]}}
  ]}))
  assert.deepEqual(rows,[
    {name:'Morning',tracks:[{title:'One',artists:['A']}],skipped:1},
    {name:'Evening',tracks:[{title:'Two',artists:['B','C']}],skipped:0}
  ])
})

test('table formats keep Unicode and quoted titles, excluding unrelated columns', () => {
  const [csv] = readPlaylists('Track Name,Artist Name(s),ISRC,Address\r\n"Sun, ""Moon""",A;B,gb-abc-12-34567,omit', 'Mix')
  assert.deepEqual(csv.tracks,[{title:'Sun, "Moon"',artists:['A','B'],isrc:'GBABC1234567'}])
  const [apple] = readPlaylists('\ufeffName\tArtist\tLocation\rBlue\tBjörk\tfile:///omit\r')
  assert.deepEqual(apple.tracks,[{title:'Blue',artists:['Björk']}])
})

test('malformed lists and XML entity declarations cannot reach matching', () => {
  for (const text of ['{', 'Name,Artist\n"unclosed,Art', 'Name,Address\nOne,Two',
    '{"playlists":[{"items":[{"track":{"name":"No artist"}}]}]}',
    '<!DOCTYPE plist [<!ENTITY file SYSTEM "file:///private">]><plist/>']) {
    assert.throws(() => readPlaylists(text))
  }
})
