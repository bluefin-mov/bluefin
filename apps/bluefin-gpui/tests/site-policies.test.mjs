import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
const read = name => readFileSync(new URL('../site/' + name, import.meta.url), 'utf8')

test('policies are readable before sign in, without scripts or a third-party connection', () => {
  const links = read('index.html').match(/<dialog id="privacy"[\s\S]*?<\/dialog>/)[0]
  for (const name of ['privacy','terms','copyright']) {
    const html = read('legal/' + name + '.html')
    assert(links.includes('href="/' + name + '.html"'))
    assert(html.includes('href="/legal.css"'))
    assert(html.includes('aria-current="page"'))
    assert(!/<(?:script|form|iframe|img|object|embed)\b/i.test(html))
    assert(/<h1>[^<>]+<\/h1>/.test(html))
  }
  assert(!/@import|url\(/i.test(read('legal/legal.css')))
  assert.match(read('legal/copyright.html'), /Issues are public/)
  assert.match(read('legal/privacy.html'), /Cloudflare/)
  assert.match(read('legal/terms.html'), /GNU GPL/)
})

test('storage disclosures cover linked downloads and recovery with a passkey', () => {
  for (const document of [read('index.html'), read('legal/privacy.html')]) {
    assert.match(document, /Automatic storage[^.]*linked library/)
    assert.match(document, /restore preferences and eligible device links in another browser/)
    assert.doesNotMatch(document, /stay on the original device/)
  }
})

test('profile recovery explains permanent loss before offering the backup', () => {
  const recovery = read('connect.js').match(/<details id="pair-recovery"[^>]*>([\s\S]*?)<\/details>/)[1]
  const backup = recovery.indexOf('<button id="pair-backup">')
  assert(backup > 0)
  assert.match(recovery.slice(0, backup), /original passkey[^.]*permanently lose access to this browser profile/)
})
