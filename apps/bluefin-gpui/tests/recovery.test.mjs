import test from 'node:test'
import assert from 'node:assert/strict'
import {snapshot, stage} from '../site/recovery.js'

// Only the storage API is simulated. Use the production record encryption.
async function fixture(t) {
  const rows = new Map()
  const previous = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB')
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, 'indexedDB', previous)
    else delete globalThis.indexedDB
  })
  const storage = {open(name) {
    const request = {result: {close() {}, transaction() {
      const store = {
        add(value, key) { rows.set(name + '/' + key, value) },
        get(key) {
          const read = {result: rows.get(name + '/' + key)}
          queueMicrotask(() => read.onsuccess())
          return read
        }
      }
      const tx = {objectStore: () => store}
      setImmediate(() => tx.oncomplete())
      return tx
    }}}
    queueMicrotask(() => request.onsuccess())
    return request
  }}
  Object.defineProperty(globalThis, 'indexedDB', {configurable: true, value: storage})
  const key = () => crypto.subtle.generateKey({name: 'AES-GCM', length: 256}, false, ['encrypt', 'decrypt'])
  const profile = {namespace: 'test', deviceKey: await key(), libraryKey: await key()}
  const seed = n => Array(32).fill(n)
  const records = [
    {version: 1, seed: seed(1), peers: [], pending: null, issue: null, browser_member: seed(2)},
    {version: 1, seed: seed(3)},
    {version: 1, seed: seed(3), state: {phase: 'connected', logout_id: null}},
    {version: 1, receivers: [], approvals: [], offer: null, lookup: null, provisional: null},
    null
  ].map(record => record && JSON.stringify(record))
  return {rows, profile, records}
}

test('recovery preserves the browser member and installation records', async t => {
  const {profile, records} = await fixture(t)
  assert.deepEqual(await snapshot(profile), Array(5).fill(null))
  await stage(profile, records)
  assert.deepEqual(await snapshot(profile), records)
})

test('restore rejects extra authority in every portable journal before writing', async t => {
  const {rows, profile, records} = await fixture(t)
  for (let i = 0; i < 4; i++) {
    const changed = records.slice()
    changed[i] = JSON.stringify({...JSON.parse(records[i]), root_seed: 'nonportable fixture'})
    await assert.rejects(stage(profile, changed), /Invalid record/)
    assert.equal(rows.size, 0)
  }
  const future = records.slice()
  future[1] = JSON.stringify({...JSON.parse(records[1]), version: 2})
  await assert.rejects(stage(profile, future), /Invalid record/)
  assert.equal(rows.size, 0)
})

test('portable native receipts must name an existing server and a public enrollment head', async t => {
  const {profile, records, rows} = await fixture(t)
  const server = 'af'.repeat(32)
  const digest = Array(32).fill(4)
  const device = {...JSON.parse(records[0]), browser_targets: {[server]: digest}}
  for (const pins of [null, [], {root_seed: digest}, {['ab'.repeat(32)]: digest},
    {[server]: {root_seed: digest}}, {[server]: Array(32).fill(0)}, {[server]: [1]}]) {
    records[0] = JSON.stringify({...device, browser_enrollments: pins})
    await assert.rejects(stage(profile, records), /Invalid record/)
    assert.equal(rows.size, 0)
  }
  records[0] = JSON.stringify({...device, browser_enrollments: {[server]: digest}})
  await stage(profile, records)
  assert.deepEqual(await snapshot(profile), records)
})

test('snapshot refuses unreviewed fields in an existing installation record', async t => {
  const {rows, profile, records} = await fixture(t)
  await stage(profile, records)
  const record = rows.get('bluefin-mesh-v1-test/installation')
  const data = JSON.stringify({...JSON.parse(records[1]), futureAuthority: 'fixture'})
  const additionalData = new TextEncoder().encode('bluefin-mesh-installation-v1')
  record.iv = crypto.getRandomValues(new Uint8Array(12))
  record.bytes = await crypto.subtle.encrypt({name: 'AES-GCM', iv: record.iv, additionalData},
    profile.libraryKey, new TextEncoder().encode(data))
  await assert.rejects(snapshot(profile), /Invalid record/)
})
