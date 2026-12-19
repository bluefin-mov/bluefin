// Assemble a static-only upload. Precompress the module once. A .bin extension
// avoids implicit Content-Encoding and allows the client to stream the decode.
import { createHash } from 'node:crypto'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { execFileSync } from 'node:child_process'
import { gzipSync, gunzipSync } from 'node:zlib'

import { favicon, signature } from './identity.mjs'

const stage = process.argv[2]
const build = join(stage, 'assets', 'build')
const raw = join(stage, 'bluefin_gpui_bg.wasm')
const wasm = readFileSync(raw)
const player = new WebAssembly.Module(wasm)
for (const section of ['name', 'producers', '.debug_info', '.debug_str']) {
  if (WebAssembly.Module.customSections(player, section).length) throw Error('Release contains development metadata: ' + section)
}
// An optional offline gzip filter (e.g. libdeflate-gzip -12 via a
// wrapper) can spend more time at release without changing the decoder.
const compressed = process.env.BLUEFIN_GZIP
  ? execFileSync(process.env.BLUEFIN_GZIP, [], {input:wasm, maxBuffer:wasm.length * 2})
  : gzipSync(wasm, { level: 9 })
if (!gunzipSync(compressed).equals(wasm)) throw Error('Compressed module mismatch')
mkdirSync(build, { recursive: true })
writeFileSync(join(build, 'bluefin.wasm.bin'), compressed)
rmSync(join(stage, 'README.md'))
const interiors = [...Array.from({length:11}, (_,i) => ['seat-'+i+'.webp','upright-'+i+'.webp']).flat(), 'walnut.webp', 'amplifier.webp', 'heritage.webp', 'den-360.webp', 'moon-print.webp', 'parlor-360.webp', 'loft-360.webp', 'cinema-360.webp', 'auditorium-360.webp', 'oled-360.webp', 'waterfront.webp', 'bay.bin', 'lunar.bin', 'still-life.webp', 'textiles.webp', 'coast.webp', 'den.webp', 'parlor.webp', 'loft.webp', 'cinema.webp', 'nocturne.webp', 'furnishings.bin', 'heritage.bin']
for (const name of interiors) renameSync(join(stage, name), join(build, name))
for (const name of ['snippets', 'bluefin_gpui.js', 'room-mic.js']) renameSync(join(stage, name), join(build, name))
for (const name of ['vault.js', 'startup.js', 'style.css', 'streams.js', 'install.js', 'playback.js', 'release.js']) copyFileSync(join('site', name), join(build, name))
for (const name of ['navy', 'silver', 'periwinkle']) {
  copyFileSync('../bluefin-universal/assets/material/bluefin_' + name + '.png', join(build, name + '.png'))
}
copyFileSync('assets/inter/inter-latin.woff2', join(build, 'inter-latin.woff2'))
writeFileSync(join(build, 'bluefin.svg'), signature)
writeFileSync(join(build, 'favicon.svg'), favicon)
writeFileSync(join(stage, 'favicon.svg'), favicon)
for (const mode of ['dark', 'light']) {
  copyFileSync('../bluefin-universal/assets/bluefin-connect-' + mode + '.png', join(build, 'bluefin-' + mode + '.png'))
}
copyFileSync(join(build, 'bluefin-dark.png'), join(stage, 'apple-touch-icon.png'))
copyFileSync('../bluefin-universal/assets/bluefin-app-512.png', join(build, 'icon.png'))
copyFileSync('vendor/hls/hls.min.js', join(build, 'hls.min.js'))
copyFileSync('../bluefin-universal/vendor/hls.LICENSE', join(build, 'hls.LICENSE'))
const sha = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64')
const digest = sha(compressed)
const resources = Object.fromEntries(interiors.map(name => [name, sha(readFileSync(join(build,name)))]))
// An optional, untrusted speedup for returning browsers. The complete
// signed-in experience must work with only the full download available.
let delta = null
if (process.env.BLUEFIN_PREVIOUS_WASM) {
  const previous = readFileSync(process.env.BLUEFIN_PREVIOUS_WASM)
  const base = gunzipSync(previous, {maxOutputLength:64 * 1024 * 1024})
  if (!base.equals(wasm)) {
    const work = mkdtempSync(join(tmpdir(), 'bluefin-delta-'))
    try {
      const old = join(work,'previous')
      const tool = join(work,'delta')
      writeFileSync(old,base)
      execFileSync('rustc',['--edition=2024','-O','site/delta.rs','-o',tool])
      const edits = execFileSync(tool,[old,raw],{maxBuffer:wasm.length * 2})
      const patch = gzipSync(edits,{level:9})
      if (patch.length < compressed.length * 0.85) {
        writeFileSync(join(build,'update.bin'),patch)
        delta = {size:patch.length, digest:sha(patch), unpacked:edits.length,
          base:{size:previous.length, digest:sha(previous), unpacked:base.length, raw:sha(base)}}
      }
    } finally { rmSync(work,{recursive:true,force:true}) }
  }
}
rmSync(raw)
writeFileSync(join(build, 'boot.js'), readFileSync('site/boot.js', 'utf8').replace('MODULE_DIGEST', digest)
  .replace('MODULE_RAW', sha(wasm)).replace('MODULE_PATCH', JSON.stringify(delta))
  .replace('ROOM_HASHES', JSON.stringify(resources)).replace('MODULE_BYTES', String(compressed.length)).replace('MODULE_UNPACKED', String(wasm.length)))
execFileSync('python3', ['site/source.py', join(build, 'source.tar.gz')])
const hash = createHash('sha256')
for (const name of readdirSync(build, { recursive: true }).sort()) {
  const file = join(build, name)
  if (statSync(file).isFile()) hash.update(name).update('\0').update(createHash('sha256').update(readFileSync(file)).digest())
}
const desktop = process.env.BLUEFIN_DESKTOP_DIR
if (desktop) {
  for (const name of ['Bluefin.exe','Bluefin-linux','Bluefin-macOS']) {
    hash.update(name).update(createHash('sha256').update(readFileSync(join(desktop, name))).digest())
  }
}
const id = hash.digest('hex').slice(0, 24)
renameSync(build, join(stage, 'assets', id))
// The recovery code and vector must survive a restored page whose
// build-specific URLs are gone. Authorize just this exact script.
const arrival = readFileSync('site/arrival.js','utf8').replaceAll('\r\n','\n').trim()
const mark = 'data:image/svg+xml;base64,' + Buffer.from(signature).toString('base64')
let index = readFileSync('site/index.html', 'utf8').replaceAll('BUILD_ID', id)
  .replace('ARRIVAL_SCRIPT', () => arrival).replace('ARRIVAL_MARK', mark)
if (!desktop) index = index.replace('download="Bluefin-Desktop.zip" href="/assets/' + id + '/desktop.bin"', 'href="https://bluefin.mov/#desktop"')
writeFileSync(join(stage, 'index.html'), index)
writeFileSync(join(stage, '_headers'),readFileSync('site/_headers','utf8')
  .replace("style-src ", "script-src-elem 'self' '" + sha(arrival) + "'; style-src "))
writeFileSync(join(stage, 'manifest.webmanifest'), JSON.stringify({
  bluefin: {id, resources},
  id: '/', name: 'bluefin', short_name: 'bluefin', start_url: '/', scope: '/',
  related_applications: [{platform:'webapp',url:'https://bluefin.mov/manifest.webmanifest',id:'https://bluefin.mov/'}],
  display: 'standalone', background_color: '#071828', theme_color: '#071828',
  icons: [
    { src: '/assets/' + id + '/icon.png', sizes: '512x512', type: 'image/png', purpose: 'any maskable' },
    { src: '/assets/' + id + '/favicon.svg', sizes: 'any', type: 'image/svg+xml', purpose: 'any' }
  ]
}))
// Retired deep links must also work without a versioned asset directory.
const shellStyle = index.match(/<style>[\s\S]*?<\/style>/)[0]
writeFileSync(join(stage, '404.html'), `<!doctype html>
<html lang="en" data-arriving data-retry>
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>Bluefin</title>${shellStyle}</head>
<body><main id="arrival"><img width="128" alt="Bluefin" src="${mark}">
<a href="/">Open Bluefin</a></main></body></html>`)
if (desktop) execFileSync('python3', ['desktop/package.py', stage, desktop, join(stage, 'assets', id, 'desktop.bin')], {stdio:'inherit'})
for (const file of readdirSync(stage, { recursive: true })) {
  if (statSync(join(stage, file)).size > 25 * 1024 * 1024) throw Error('Cloudflare file limit exceeded by ' + file)
}
console.log('bluefin static build', id, wasm.length, 'bytes compressed to', compressed.length)
