// Assemble a static-only upload. Precompress the module once. A .bin extension
// avoids implicit Content-Encoding and allows the client to stream the decode.
import { createHash } from 'node:crypto'
import { appendFileSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import { execFileSync } from 'node:child_process'
import { gzipSync, gunzipSync, brotliCompressSync, brotliDecompressSync, constants } from 'node:zlib'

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
const interiors = [...Array.from({length:6}, (_,i) => 'radiance-'+i+'.webp'), ...Array.from({length:11}, (_,i) => ['seat-'+i+'.webp','upright-'+i+'.webp']).flat(), 'walnut.webp', 'amplifier.webp', 'heritage.webp', 'den-360.webp', 'moon-print.webp', 'parlor-360.webp', 'loft-360.webp', 'cinema-360.webp', 'auditorium-360.webp', 'oled-360.webp', 'waterfront.webp', 'bay.bin', 'lunar.bin', 'still-life.webp', 'textiles.webp', 'coast.webp', 'den.webp', 'parlor.webp', 'loft.webp', 'cinema.webp', 'nocturne.webp', 'furnishings.bin', 'fixtures.bin', 'heritage.bin']
for (const name of interiors) renameSync(join(stage, name), join(build, name))
for (const name of ['snippets', 'bluefin_gpui.js', 'room-mic.js']) renameSync(join(stage, name), join(build, name))
for (const name of ['shared-file.js', 'vault.js', 'recovery.js', 'startup.js', 'style.css', 'streams.js', 'library-cards.js', 'library-access.js', 'library-reader.js', 'library-player.js', 'libraries-us.json', 'install.js', 'playback.js', 'video-settings.js', 'release.js']) copyFileSync(join('site', name), join(build, name))
for (const name of ['navy', 'silver', 'periwinkle']) {
  copyFileSync('../bluefin-universal/assets/material/bluefin_' + name + '.png', join(build, name + '.png'))
}
copyFileSync('assets/inter/inter-latin.woff2', join(build, 'inter-latin.woff2'))
writeFileSync(join(build, 'favicon.svg'), favicon)
writeFileSync(join(stage, 'favicon.svg'), favicon)
// Common crawler and touch-icon requests should never start the catalog Worker.
writeFileSync(join(stage, 'robots.txt'), 'User-agent: *\nDisallow: /catalog/\n')
copyFileSync('../bluefin-universal/assets/bluefin-connect-dark.png', join(stage, 'apple-touch-icon-precomposed.png'))
for (const mode of ['dark', 'light']) {
  copyFileSync('../bluefin-universal/assets/bluefin-connect-' + mode + '.png', join(build, 'bluefin-' + mode + '.png'))
}
copyFileSync(join(build, 'bluefin-dark.png'), join(stage, 'apple-touch-icon.png'))
copyFileSync('../bluefin-universal/assets/bluefin-app-512.png', join(build, 'icon.png'))
copyFileSync('vendor/hls/hls.min.js', join(build, 'hls.min.js'))
copyFileSync('../bluefin-universal/vendor/hls.LICENSE', join(build, 'hls.LICENSE'))
for (const name of ['mediabunny.min.mjs', 'mediabunny.LICENSE']) {
  copyFileSync(join('../bluefin-universal/vendor',name),join(build,name.replace('.mjs','.js')))
}
const sha = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64')
const digest = sha(compressed)
const resources = Object.fromEntries(interiors.map(name => [name, sha(readFileSync(join(build,name)))]))
// An optional, untrusted speedup for returning browsers. The complete
// signed-in experience must work with only the full download available.
const patches = []
const recovery = new Map()
const blockSize = 384 * 1024
function blocks(file, bytes) {
  const hashes = []
  for (let offset = 0; offset < bytes.length; offset += blockSize) {
    const block = bytes.subarray(offset,offset + blockSize)
    recovery.set(file + '.' + hashes.length + '.bin',block)
    hashes.push(sha(block))
  }
  return {file, blockSize, hashes}
}
const parts = blocks('player',compressed)
// HTTP content decoding avoids adding another decompressor to the application.
// Supplemental assets stay outside the portable player. A missing representation
// or a host without its encoding header uses the verified gzip download.
const brotli = brotliCompressSync(wasm, {params:{[constants.BROTLI_PARAM_QUALITY]:11}})
if (!brotliDecompressSync(brotli).equals(wasm)) throw Error('Brotli module mismatch')
const encoded = brotli.length < compressed.length ? {file:'bluefin.wasm.br.bin',size:brotli.length,digest:sha(brotli)} : null
if (encoded) recovery.set(encoded.file,brotli)
const bases = [process.env.BLUEFIN_PREVIOUS_WASM,
  ...(process.env.BLUEFIN_EARLIER_WASM || '').split(delimiter)].filter(Boolean)
if (bases.length) {
  const work = mkdtempSync(join(tmpdir(), 'bluefin-delta-'))
  try {
    const old = join(work,'previous')
    const tool = join(work,'delta')
    execFileSync('rustc',['--edition=2024','-O','site/delta.rs','-o',tool])
    for (const path of [...new Set(bases)].slice(0,8)) {
      const previous = readFileSync(path)
      const base = gunzipSync(previous, {maxOutputLength:64 * 1024 * 1024})
      const rawHash = sha(base)
      if (base.equals(wasm) || patches.some(p => p.base.raw === rawHash)) continue
      writeFileSync(old,base)
      const edits = execFileSync(tool,[old,raw],{maxBuffer:wasm.length * 2})
      const patch = gzipSync(edits,{level:9})
      if (patch.length < compressed.length * 0.85) {
        const name = patches.length ? 'update-' + patches.length : 'update'
        // Supplemental patches and recovery blocks are for online upgrades.
        // Derive the build ID from their digests in boot.js, then emit them
        // after packaging so they never inflate the portable download.
        if (!patches.length) writeFileSync(join(build,'update.bin'),patch)
        else recovery.set(name+'.bin',patch)
        patches.push({size:patch.length, digest:sha(patch), unpacked:edits.length,
          parts:blocks(name,patch),
          base:{size:previous.length, digest:sha(previous), unpacked:base.length, raw:rawHash}})
      }
    }
  } finally { rmSync(work,{recursive:true,force:true}) }
}
rmSync(raw)
const mesh = readdirSync(join(build,'snippets')).find(name => name.startsWith('bluefin-universal-'))
if (!mesh || !statSync(join(build,'snippets',mesh,'mesh-platform.js')).isFile()) throw Error('Missing Connect bindings')
writeFileSync(join(build, 'play.js'), readFileSync('site/play.js','utf8').replace('MODULE_DIGEST',digest))
writeFileSync(join(build, 'remote-entry.js'), readFileSync('site/remote-entry.js','utf8').replace('MODULE_DIGEST',digest))
const manifest = {size:compressed.length, unpacked:wasm.length, digest, raw:sha(wasm), parts, patches, encoded}
writeFileSync(join(build, 'boot.js'), readFileSync('site/boot.js', 'utf8')
  .replace('MODULE_MANIFEST', JSON.stringify(manifest)).replace('ROOM_HASHES', JSON.stringify(resources)))
execFileSync('python3', ['site/source.py', join(build, 'source.tar.gz')])
const hash = createHash('sha256')
for (const name of readdirSync(build, { recursive: true }).sort()) {
  const file = join(build, name)
  if (statSync(file).isFile()) hash.update(name.replaceAll('\\','/')).update('\0').update(createHash('sha256').update(readFileSync(file)).digest())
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
const mark = signature()
let index = readFileSync('site/index.html', 'utf8').replaceAll('BUILD_ID', id)
  .replace('ARRIVAL_SCRIPT', () => arrival).replace('ARRIVAL_MARK', mark).replace('GATE_MARK', signature('fin signature'))
if (!desktop) index = index.replace('download="Bluefin-Desktop.zip" href="/assets/' + id + '/desktop.bin"', 'href="https://bluefin.mov/#desktop"')
writeFileSync(join(stage, 'index.html'), index)
for (const name of ['music-auth.html', 'music-auth.js']) copyFileSync(join('site',name),join(stage,name))
for (const page of ['privacy.html', 'terms.html', 'copyright.html', 'legal.css']) {
  copyFileSync(join('site', 'legal', page), join(stage, page))
}
writeFileSync(join(stage, 'play.html'), readFileSync('site/play.html','utf8').replaceAll('BUILD_ID',id))
writeFileSync(join(stage, 'remote.html'), readFileSync('remote.html','utf8')
  .replace('src="remote-entry.js"', 'src="/assets/' + id + '/remote-entry.js"'))
writeFileSync(join(stage, '_headers'),readFileSync('site/_headers','utf8')
  .replace("style-src ", "script-src-elem 'self' '" + sha(arrival) + "'; style-src ") +
  (encoded ? '\n/assets/' + id + '/' + encoded.file + '\n  Content-Encoding: br\n  Content-Type: application/wasm\n' : ''))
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
<body><main id="arrival">${mark}
<a href="/">Open Bluefin</a></main></body></html>`)
for (const notice of ['wasm-stdlib.txt', 'web-licenses.txt', 'rust-notices.txt']) {
  appendFileSync(join(stage, 'font-notices.txt'), '\n')
  appendFileSync(join(stage, 'font-notices.txt'), readFileSync(join('site', notice)))
}
if (desktop) execFileSync('python3', ['desktop/package.py', stage, desktop, join(stage, 'assets', id, 'desktop.bin')], {stdio:'inherit'})
for (const [name,bytes] of recovery) writeFileSync(join(stage,'assets',id,name),bytes)
for (const file of readdirSync(stage, { recursive: true })) {
  if (statSync(join(stage, file)).size > 25 * 1024 * 1024) throw Error('Cloudflare file limit exceeded by ' + file)
}
execFileSync('python3', ['site/check-release.py', stage], {stdio:'inherit'})
console.log('bluefin static build', id, wasm.length, 'bytes compressed to', compressed.length)
