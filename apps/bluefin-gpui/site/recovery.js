// The web profile has two IndexedDB journals in addition to preferences.
// Only a completed, quiescent identity may be recovered. Invitations, device
// approval deliveries and unfinished removals must never be replayed.
const encoder = new TextEncoder()
const decoder = new TextDecoder('utf-8', { fatal: true })
const slots = [
  ['device-links', 'record', null, 262144],
  ['mesh', 'installation', 'bluefin-mesh-installation-v1', 1024],
  ['mesh', 'record', 'bluefin-mesh-v1', 131072],
  ['mesh', 'library-links', 'bluefin-library-links-v1', 131072],
  ['mesh', 'approval-outbox', 'bluefin-mesh-approval-outbox-v1', 131072]
]
function name(profile, group) { return 'bluefin-' + group + '-v1-' + profile.namespace }
async function database(profile, group, action) {
  const db = await new Promise((resolve, reject) => {
    const open = indexedDB.open(name(profile, group), 1)
    open.onupgradeneeded = () => open.result.createObjectStore('vault')
    open.onerror = open.onblocked = () => reject(Error('Storage unavailable'))
    open.onsuccess = () => resolve(open.result)
  })
  try { return await action(db) } finally { db.close() }
}
async function read(profile) {
  const records = []
  for (const group of ['device-links', 'mesh']) {
    await database(profile, group, db => new Promise((resolve, reject) => {
      const tx = db.transaction('vault')
      tx.onabort = () => reject(Error('Profile read failed'))
      tx.oncomplete = () => resolve()
      slots.forEach(([source, key], i) => {
        if (source !== group) return
        const item = tx.objectStore('vault').get(key)
        item.onsuccess = () => { records[i] = item.result }
      })
    }))
  }
  return records
}
function params(profile, i, iv) {
  const [source, , context] = slots[i]
  return [{ name: 'AES-GCM', iv, additionalData: encoder.encode(context || name(profile, source)) },
    source === 'mesh' ? profile.libraryKey : profile.deviceKey]
}
// Keep portable fields explicit even for the installation record. New journal
// fields need review before either export or restore can carry them.
const portableV1 = [
  ['version', 'seed', 'browser_member', 'browser_targets', 'browser_enrollments', 'peers', 'pending', 'issue',
    'issuer_state', 'notification_groups', 'mesh_paused', 'peer_routes', 'manual_lookup'],
  ['version', 'seed'],
  ['version', 'seed', 'state', 'approval_return'],
  ['version', 'receivers', 'approvals', 'offer', 'lookup', 'handoffs', 'provisional',
    'available', 'selectedRoute', 'authorities', 'automaticSession', 'contacts']
]
function check(records) {
  if (records[4] !== null) throw Error('Unfinished connection')
  const [device, , mesh, links] = records.map((value, i) => {
    if (value === null) return null
    if (typeof value !== 'string') throw Error('Invalid record')
    const record = JSON.parse(value)
    if (record?.version !== 1 || Object.keys(record).some(key => !portableV1[i].includes(key))) {
      throw Error('Invalid record')
    }
    return record
  })
  if (device && Object.hasOwn(device, 'browser_enrollments')) {
    const pins = device.browser_enrollments
    const digest = value => Array.isArray(value) && value.length === 32 && value.some(Boolean) &&
      value.every(byte => Number.isInteger(byte) && byte >= 0 && byte <= 255)
    if (!pins || typeof pins !== 'object' || Array.isArray(pins) || !digest(device.browser_member) ||
        Object.entries(pins).some(([server, head]) => !/^[a-f0-9]{64}$/.test(server) ||
          !digest(device.browser_targets?.[server]) || !digest(head))) throw Error('Invalid record')
  }
  if (device?.issue || device?.pending || device?.issuer_state || device?.manual_lookup ||
      (mesh && (mesh.state.phase !== 'connected' || mesh.state.logout_id || mesh.approval_return)) ||
      (links?.lookup && !links.lookup.complete && links.lookup.code) ||
      links?.handoffs?.viewers?.length ||
      links?.handoffs?.intents.some(i => i.peer && !i.cancelled && i.consent &&
        !i.consent.available && !i.consent.completedRegistration) ||
      links?.receivers.some(r => r.removing || r.state === 'pending' || (r.state === 'approved' && (!r.adopted || !r.session))) ||
      links?.approvals.some(a => !a.withdrawn && (a.superseded || !a.approved))) {
    throw Error('Unfinished connection')
  }
}
export async function snapshot(profile) {
  const first = await read(profile)
  const records = await Promise.all(first.map(async (r, i) => {
    if (!r || r.bytes === null) return null
    if (r.iv.length !== 12 || r.bytes.byteLength > slots[i][3] + 16) throw Error('Invalid record')
    const data = new Uint8Array(await crypto.subtle.decrypt(...params(profile, i, r.iv), r.bytes))
    try { return decoder.decode(data) } finally { data.fill(0) }
  }))
  check(records)
  // The journal keeps its last provisional route even after the peer has
  // signed the receipt. Discovery and invitation data are never portable.
  if (records[3]) {
    const links = JSON.parse(records[3])
    links.offer = links.lookup = links.provisional = null
    records[3] = JSON.stringify(links)
  }
  const last = await read(profile)
  if (first.some((r, i) => r?.revision !== last[i]?.revision ||
      String(r?.iv) !== String(last[i]?.iv))) throw Error('Connections changed')
  return records
}
export async function stage(profile, records) {
  if (!Array.isArray(records) || records.length !== slots.length || records[4] !== null) throw Error('Invalid backup')
  check(records)
  const sealed = await Promise.all(records.map(async (value, i) => {
    if (value === null) return null
    if (!value || typeof value !== 'string') throw Error('Invalid record')
    const iv = crypto.getRandomValues(new Uint8Array(12))
    const data = encoder.encode(value)
    try {
      if (data.length > slots[i][3]) throw Error('Oversized record')
      const bytes = await crypto.subtle.encrypt(...params(profile, i, iv), data)
      return i === 1 ? {version: 1, iv, bytes} : {revision: 1, iv, bytes}
    } finally { data.fill(0) }
  }))
  // The caller publishes this fresh namespace only after both stores commit.
  for (const group of ['device-links', 'mesh']) {
    await database(profile, group, db => new Promise((resolve, reject) => {
      const tx = db.transaction('vault', 'readwrite')
      tx.onabort = () => reject(Error('Restore failed'))
      tx.oncomplete = () => resolve()
      slots.forEach(([source, key], i) => {
        if (source === group && sealed[i]) tx.objectStore('vault').add(sealed[i], key)
      })
    }))
  }
}
export function discard(profile) {
  for (const group of ['device-links', 'mesh']) indexedDB.deleteDatabase(name(profile, group))
}
