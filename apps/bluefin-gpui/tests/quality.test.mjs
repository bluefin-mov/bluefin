import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync, execFileSync } from 'node:child_process'
import { readFileSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { localQuality } from '../site/quality.js'

test('unknown or truncated files do not inherit the picker MIME', async () => {
  for (const bytes of [[], [255,251,144], [255,240,70], [73,68,51], [0,0,0,7,102,116,121,112]]) {
    const info = await localQuality(new Blob([Uint8Array.from(bytes)], {type:'audio/aac'}))
    assert.equal(info.audioCodec, undefined)
    assert.equal(info.videoCodec, undefined)
  }
})

const enabled = process.env.BLUEFIN_TEST_FFMPEG
test('inspect actual encoded recordings without using their extensions', {skip:!enabled}, async t => {
  const root = mkdtempSync(join(tmpdir(), 'bluefin-quality-'))
  t.after(()=>rmSync(root, {recursive:true,force:true}))
  assert.equal(spawnSync(enabled, ['-version']).status, 0)
  const source = ['-loglevel','error','-f','lavfi','-i','sine=frequency=440:duration=1']
  for (const [ext, expected] of Object.entries({wav:'pcm',mp3:'mp3',flac:'flac',m4a:'mp4a.40.2',opus:'opus',ogg:'vorbis'})) {
    const output = join(root, 'recording.'+ext)
    execFileSync(enabled, [...source,output])
    const quality = await localQuality(new Blob([readFileSync(output)]))
    assert.equal(quality.audioCodec, expected, ext)
  }
  for (const multi of [false,true]) {
    const out = join(root,multi?'two.mp4':'one.mp4')
    execFileSync(enabled,[...source,'-f','lavfi','-i','color=c=black:s=64x64:d=1','-map','1:v','-map','0:a',
      ...(multi?['-map','0:a']:[]),'-c:v','libx264','-c:a','aac',out])
    const quality = await localQuality(new Blob([readFileSync(out)]))
    assert.equal(quality.videoCodec, 'avc1')
    assert.equal(quality.audioCodec, multi ? undefined : 'mp4a.40.2')
  }
})
