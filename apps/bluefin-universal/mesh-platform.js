// Browser APIs only. Invitation validation, PQ transport, retries, account
// authority and media routes are implemented in Rust.
const journalLimit = 131072;
// Bindings can be imported while the system passkey prompt is still open.
// Resolve custody at first use, after the profile has been authenticated.
const profile = () => globalThis.bluefinConnectStorage;
let databasePromise;
// A scanned invitation creates a temporary browser device by default. Opening
// the page never touches IndexedDB or asks for storage permissions.
let storageMode = 'memory';
let memoryJournal = {revision:0,value:null};
let memoryInstallation = null;
let memoryOutbox = {revision:0,value:null};
let memoryLibraryLinks = {revision:0,value:null};
let journalTouched = false;
let accountRevision = 0;
export function meshAccountRevision(){return Number.isSafeInteger(accountRevision)?accountRevision:NaN;}
export async function selectMeshStorage(remember) {
  if (typeof remember !== 'boolean') throw Error('Invalid connection storage choice');
  const next = remember ? 'persistent' : 'memory';
  if (next === storageMode) return;
  if (journalTouched) {
    const current = storageMode === 'memory' ? memoryJournal : JSON.parse(await loadPersistentMeshVault());
    if (current.value !== null) throw Error('A connection is already active in this tab');
  }
  const pending=storageMode==='memory'?memoryOutbox:JSON.parse(await loadPersistentRecord('approval-outbox','bluefin-mesh-approval-outbox-v1'));
  if(pending.value!==null)throw Error('Resume the saved approval delivery before changing storage');
  const links=storageMode==='memory'?memoryLibraryLinks:JSON.parse(await loadPersistentRecord('library-links','bluefin-library-links-v1'));
  if(links.value!==null)throw Error('Resume the saved library connections before changing storage');
  if (remember) {await database();persistentLifecycle();} // Explicit opt-in only; failures stay visible.
  storageMode=next;journalTouched=false;accountRevision++;
}
export async function loadMeshVault() {
  journalTouched=true;
  if (storageMode === 'persistent') return loadPersistentMeshVault();
  return JSON.stringify(memoryJournal);
}
// wasm-bindgen passes undefined for an empty Option. Persist the same tombstone as null.
export async function saveMeshVault(expected, serialized = null) {
  if (!Number.isSafeInteger(expected) || expected < 0 || expected >= Number.MAX_SAFE_INTEGER
      || (serialized !== null && (typeof serialized !== 'string' || !serialized.length
          || new TextEncoder().encode(serialized).byteLength > journalLimit))) throw Error('Invalid connection journal');
  journalTouched=true;
  if (storageMode === 'persistent') {await savePersistentMeshVault(expected,serialized);accountRevision++;return;}
  if (memoryJournal.revision !== expected) throw Error('Connection changed in this tab');
  memoryJournal={revision:expected+1,value:serialized};accountRevision++;
}
// A separate installation record survives normal journal clear and sign-out.
// Rust owns seed generation and validation; this binding only protects bytes.
export async function loadOrCreateMeshInstallation(candidate) {
  if (typeof candidate !== 'string' || !candidate.length ||
      new TextEncoder().encode(candidate).byteLength > 1024)
    throw Error('Invalid Bluefin installation key');
  if (storageMode === 'memory') return memoryInstallation ??= candidate;
  const db=await database(), secret=await key(db), storeName='installation';
  const read=()=>request(db.transaction('vault').objectStore('vault').get(storeName));
  let record=await read();
  if (!record) {
    const iv=crypto.getRandomValues(new Uint8Array(12)), plain=new TextEncoder().encode(candidate);
    let bytes;
    try {bytes=await crypto.subtle.encrypt({
      name:'AES-GCM',iv,additionalData:new TextEncoder().encode('bluefin-mesh-installation-v1')
    },secret,plain);} finally {plain.fill(0);}
    await new Promise((resolve,reject)=>{
      const tx=db.transaction('vault','readwrite');
      const timer=setTimeout(()=>{try{tx.abort();}catch(_){}reject(Error('Installation key storage did not respond'));},5000);
      tx.objectStore('vault').add({version:1,iv,bytes},storeName);
      tx.oncomplete=()=>{clearTimeout(timer);resolve();};
      // A competing tab may have installed the origin's key first. Read its
      // actual committed record; never replace it with this candidate.
      tx.onabort=()=>{clearTimeout(timer);resolve();};
      tx.onerror=event=>event.preventDefault();
    });
    record=await read();
  }
  if (!record || record.version!==1 || !(record.bytes instanceof ArrayBuffer) ||
      record.bytes.byteLength>1040 || !(record.iv instanceof Uint8Array) || record.iv.byteLength!==12)
    throw Error('The protected Bluefin installation key is invalid');
  const plain=new Uint8Array(await crypto.subtle.decrypt({
    name:'AES-GCM',iv:record.iv,additionalData:new TextEncoder().encode('bluefin-mesh-installation-v1')
  },secret,record.bytes));
  try {return new TextDecoder('utf-8',{fatal:true}).decode(plain);}
  finally {plain.fill(0);}
}
export function meshRemembered() {return storageMode === 'persistent';}
export function clearEphemeralMeshVault() {
  accountRevision++;
  if (storageMode === 'memory') {
    memoryJournal={revision:memoryJournal.revision+1,value:null};
    memoryInstallation=null;
    memoryOutbox={revision:memoryOutbox.revision+1,value:null};
    memoryLibraryLinks={revision:memoryLibraryLinks.revision+1,value:null};
  }
}

const request = value => new Promise((resolve,reject) => {
  const timer=setTimeout(()=>reject(Error('Protected connection storage did not respond')),5000);
  value.onsuccess = () => {clearTimeout(timer);resolve(value.result);};
  value.onerror = () => {clearTimeout(timer);reject(Error('Protected connection storage unavailable'));};
});
function database() {
  if (profile()?.temporary) throw Error('This session supports temporary connections only. Turn off Remember this device.');
  if (!globalThis.isSecureContext || location.protocol !== 'https:') throw Error('Use a trusted HTTPS address');
  return databasePromise ||= new Promise((resolve,reject) => {
    let open;
    try {
      const storage=globalThis.indexedDB;
      if (!storage || typeof storage.open !== 'function') throw Error('Unavailable');
      open=storage.open('bluefin-mesh-v1' + (profile() ? '-' + profile().namespace : ''),1);
    } catch (_) {
      reject(Error('Protected connection storage unavailable. Leave Remember this device off to use a temporary connection.'));
      return;
    }
    let expired=false;
    const timer=setTimeout(()=>{expired=true;reject(Error('Protected connection storage did not respond'));},5000);
    open.onupgradeneeded = () => open.result.createObjectStore('vault');
    open.onsuccess = () => {clearTimeout(timer);if(expired)open.result.close();else resolve(open.result);};
    open.onerror = () => {clearTimeout(timer);reject(Error('Protected connection storage unavailable'));};
    open.onblocked = () => {clearTimeout(timer);expired=true;reject(Error('Close older Bluefin tabs and retry'));};
  }).catch(error=>{databasePromise=undefined;throw error;});
}
async function key(db) {
  if (profile()) return profile().libraryKey;
  const found = await request(db.transaction('vault').objectStore('vault').get('key'));
  if (found) return found;
  const generated = await crypto.subtle.generateKey({name:'AES-GCM',length:256},false,['encrypt','decrypt']);
  await new Promise(resolve => {
    const transaction = db.transaction('vault','readwrite');
    transaction.objectStore('vault').add(generated,'key');
    transaction.oncomplete = resolve;
    // Another tab may have installed the same origin's key first.
    transaction.onabort = resolve;
    transaction.onerror = event => event.preventDefault();
  });
  const stored = await request(db.transaction('vault').objectStore('vault').get('key'));
  if (!stored) throw Error('Protected connection key unavailable');
  return stored;
}
async function loadPersistentRecord(recordName, aad) {
  const db = await database(), secret = await key(db);
  const record = await request(db.transaction('vault').objectStore('vault').get(recordName));
  if (!record) return JSON.stringify({revision:0,value:null});
  if (!Number.isSafeInteger(record.revision) || record.revision < 1) throw Error('Invalid connection journal');
  if (record.bytes === null) return JSON.stringify({revision:record.revision,value:null});
  if (!(record.bytes instanceof ArrayBuffer) || record.bytes.byteLength > journalLimit + 16
      || !(record.iv instanceof Uint8Array) || record.iv.byteLength !== 12) throw Error('Invalid connection journal');
  const bytes = new Uint8Array(await crypto.subtle.decrypt(
    {name:'AES-GCM',iv:record.iv,additionalData:new TextEncoder().encode(aad)},secret,record.bytes));
  try {return JSON.stringify({revision:record.revision,value:new TextDecoder('utf-8',{fatal:true}).decode(bytes)});}
  finally {bytes.fill(0);}
}
async function encryptRecord(secret, aad, expected, serialized) {
  if (!Number.isSafeInteger(expected) || expected < 0 || expected >= Number.MAX_SAFE_INTEGER) throw Error('Invalid connection revision');
  const iv = crypto.getRandomValues(new Uint8Array(12));
  let bytes = null;
  if (serialized !== null) {
    const plain = new TextEncoder().encode(serialized);
    if (!plain.byteLength || plain.byteLength > journalLimit) {plain.fill(0);throw Error('Connection journal limit');}
    try {bytes = await crypto.subtle.encrypt(
      {name:'AES-GCM',iv,additionalData:new TextEncoder().encode(aad)},secret,plain);}
    finally {plain.fill(0);}
  }
  return {revision:expected+1,iv,bytes};
}
async function savePersistentRecord(recordName, aad, expected, serialized) {
  const db = await database(), secret = await key(db);
  const encrypted = await encryptRecord(secret,aad,expected,serialized);
  return new Promise((resolve,reject) => {
    const transaction = db.transaction('vault','readwrite'), store = transaction.objectStore('vault');
    const old = store.get(recordName);
    old.onsuccess = () => {
      if ((old.result?.revision || 0) !== expected) {transaction.abort();return;}
      store.put(encrypted,recordName);
    };
    transaction.oncomplete = () => {persistentLifecycle()?.postMessage({type:"journal"});resolve();};
    transaction.onabort = () => reject(Error('Connection changed in another tab. Resume the saved connection.'));
    transaction.onerror = () => reject(Error('Connection could not be saved'));
  });
}
async function loadPersistentMeshVault() {return loadPersistentRecord('record','bluefin-mesh-v1');}
async function savePersistentMeshVault(expected, serialized) {
  return savePersistentRecord('record','bluefin-mesh-v1',expected,serialized);
}
export async function loadMeshApprovalOutbox() {
  if (storageMode==='persistent') return loadPersistentRecord('approval-outbox','bluefin-mesh-approval-outbox-v1');
  return JSON.stringify(memoryOutbox);
}
export async function saveMeshApprovalOutbox(expected, serialized = null) {
  if (!Number.isSafeInteger(expected)||expected<0||expected>=Number.MAX_SAFE_INTEGER||
      (serialized!==null&&(typeof serialized!=='string'||!serialized.length||new TextEncoder().encode(serialized).byteLength>journalLimit)))
    throw Error('Invalid saved approval delivery');
  if (storageMode==='persistent') return savePersistentRecord('approval-outbox','bluefin-mesh-approval-outbox-v1',expected,serialized);
  if (memoryOutbox.revision!==expected) throw Error('Approval delivery changed in this tab');
  memoryOutbox={revision:expected+1,value:serialized};
}
// The independent handoff journal holds requests and public receipts, never
// another device's session. Rust retains exact operation IDs across restarts.
export async function loadMeshLibraryLinks() {
  if(storageMode==='persistent')return loadPersistentRecord('library-links','bluefin-library-links-v1');
  return JSON.stringify(memoryLibraryLinks);
}
export async function saveMeshLibraryLinks(expected, serialized = null) {
  if(!Number.isSafeInteger(expected)||expected<0||expected>=Number.MAX_SAFE_INTEGER||
      (serialized!==null&&(typeof serialized!=='string'||!serialized.length||new TextEncoder().encode(serialized).byteLength>journalLimit)))
    throw Error('Invalid saved library connection');
  if(storageMode==='persistent')return savePersistentRecord('library-links','bluefin-library-links-v1',expected,serialized);
  if(memoryLibraryLinks.revision!==expected)throw Error('Library connections changed in this tab');
  memoryLibraryLinks={revision:expected+1,value:serialized};
}
// Never upload exports or create public/shared playlists on a borrowed library.
// One encrypted record per list keeps a large import out of the connection journal.
export async function personalMusicLists(scope, change) {
  const owner = profile()
  if (storageMode !== 'persistent' || !owner?.libraryKey || !/^[a-f0-9]{64}$/.test(scope)) {
    if (change === undefined) return '[]'
    throw Error('Save this connection before importing a playlist')
  }
  const prefix = 'music-v1-' + scope, active = () => profile() === owner && storageMode === 'persistent'
  const load = async slot => {
    if (!active()) throw Error('Profile changed')
    const record = JSON.parse(await loadPersistentRecord(slot,slot))
    if (!active()) throw Error('Profile changed')
    return {revision:record.revision,value:JSON.parse(record.value)}
  }
  const index = await load(prefix), lists = index.value || []
  if (change === undefined) return JSON.stringify(lists)
  const {id,name,ids,read,remove} = JSON.parse(change)
  if (!/^[a-f0-9-]{36}$/.test(id)) throw Error('Invalid playlist')
  const slot = prefix + '-' + id
  if (read) return JSON.stringify(lists.some(list => list.id === id) ? (await load(slot)).value : null)
  // Encrypt before opening the transaction. Both revisions must still match
  // when we commit. A crash or a quota failure can never publish just one half.
  async function commit(next, record, value) {
    const db = await database()
    if (!active()) throw Error('Profile changed')
    const [directory, entry] = await Promise.all([
      encryptRecord(owner.libraryKey,prefix,index.revision,JSON.stringify(next)),
      encryptRecord(owner.libraryKey,slot,record.revision,value)
    ])
    if (!active()) throw Error('Profile changed')
    await new Promise((resolve,reject) => {
      const tx = db.transaction('vault','readwrite'), store = tx.objectStore('vault')
      tx.oncomplete = () => resolve()
      tx.onabort = () => reject(Error('Playlist storage changed or is full. Retry this import.'))
      for (const [key,revision,encrypted] of [[prefix,index.revision,directory],[slot,record.revision,entry]]) {
        const read = store.get(key)
        read.onsuccess = () => {
          if (!active() || (read.result?.revision ?? 0) !== revision) { tx.abort(); return }
          store.put(encrypted,key)
        }
      }
    })
    persistentLifecycle()?.postMessage({type:'journal'})
  }
  if (remove) {
    if (lists.some(list => list.id === id))
      await commit(lists.filter(list => list.id !== id), await load(slot), null)
    return 'Removed from this browser.'
  }
  if (!Array.isArray(ids) || !ids.length || ids.length > 3000 || !ids.every(i=>/^[a-f0-9-]{36}$/.test(i)) ||
      typeof name !== 'string' || !name.trim() || name.length > 400) throw Error('Invalid playlist')
  const canonical = s => s.trim().replace(/\s+/gu,' ').toLowerCase()
  const data = JSON.stringify(ids)
  for (const list of lists) {
    if (canonical(list.name) !== canonical(name) && list.id !== id) continue
    const existing = await load(prefix + '-' + list.id)
    if (canonical(list.name) === canonical(name) && JSON.stringify(existing.value) === data)
      return 'Already in Playlists. No duplicates added.'
    throw Error('A different playlist has this name. Import again with a new name.')
  }
  // Older builds could leave a tombstone after removal or an orphan after
  // interruption between writes. Reuse it only for the identical payload.
  const record = await load(slot)
  if (record.value !== null && JSON.stringify(record.value) !== data)
    throw Error('Playlist changed. Choose a new name.')
  await commit([{id,name,count:ids.length},...lists],record,data)
  return 'Saved to Playlists in this browser.'
}

// One encrypted, replaceable Home preview. It never participates in
// profile backups, authorization, peer discovery or media grants.
const homeRecord = 'recent-home', homeDomain = 'bluefin-local-home-v1'
function readRecent(record,scope,now) {
    if (!record.value) return
    const saved = JSON.parse(record.value)
    if (scope !== saved.scope || !Number.isSafeInteger(saved.at) ||
        now < saved.at || now - saved.at >= 3600000) return
    const rows = typeof saved.rows === 'string' ? JSON.parse(saved.rows) : saved.rows
    if (!Array.isArray(rows) || !rows.length || rows.length > 128) return
  return {rows, fresh: saved.complete === true && now - saved.at < 45000}
}

export async function recentMeshHome(scope, rows) {
  if (storageMode !== 'persistent' || !profile()?.libraryKey || !/^[a-f0-9]{64}$/.test(scope)) return
  const record = JSON.parse(await loadPersistentRecord(homeRecord, homeDomain))
  if (rows === 'clear') {
    if (record.value && JSON.parse(record.value).scope === scope) {
      await savePersistentRecord(homeRecord, homeDomain, record.revision, null)
    }
    return
  }
  const now = Date.now()
  if (rows === undefined) return JSON.stringify(readRecent(record,scope,now))
  if (storageMode !== 'persistent' || typeof rows !== 'string') return
  // Count UTF-8 bytes including the wrapper. A long synopsis used to
  // silently prevent any Home data from being saved for a large library.
  const snapshot = JSON.parse(rows)
  if (!Array.isArray(snapshot.rows)) return
  const items = snapshot.rows.slice(0,128)
  let value
  while (items.length) {
    value = JSON.stringify({scope, at:now, rows:items,
      complete:snapshot.complete === true && items.length === snapshot.rows.length})
    const size = new TextEncoder().encode(value).byteLength
    if (size <= journalLimit) break
    items.length = Math.min(items.length-1,Math.max(1,Math.floor(items.length * journalLimit / size)))
  }
  if (!items.length) return
  await savePersistentRecord(homeRecord, homeDomain, record.revision, value)
}

// Private, disposable image slots. Never write these to the public asset
// cache, signal a journal change or include them in a recovery backup.
// Bind the full library/item/variant digest and timestamp as authenticated
// data. A collision in the fixed slot table is an ordinary miss.
// Bound storage by image class. A large backdrop must never evict a grid
// thumbnail. Only the authenticated renderer requests the large class.
async function artSlot(owner, digest, data, large) {
  const artLimit = (large ? 768 : 160) * 1024
  const db = await database()
  const active = () => storageMode === 'persistent' && profile() === owner
  if (!active()) return
  const slot = (large ? 'hero-art-' : 'art-') + (parseInt(digest.slice(0,4),16) % (large ? 12 : 256))
  const params = (iv,at) => ({name:'AES-GCM',iv,
    additionalData:new TextEncoder().encode('bluefin-recent-art-v1|' + digest + '|' + at)})
  const now = Date.now()
  if (data !== undefined) {
    if (!(data instanceof Uint8Array) || !data.length || data.length > artLimit) return
    const iv = crypto.getRandomValues(new Uint8Array(12))
    const bytes = await crypto.subtle.encrypt(params(iv,now),owner.libraryKey,data)
    if (active()) await request(db.transaction('vault','readwrite').objectStore('vault').put({iv,bytes,at:now},slot))
    return
  }
  const rec = await request(db.transaction('vault').objectStore('vault').get(slot))
  if (!Number.isSafeInteger(rec?.at) || now < rec.at || now - rec.at >= 3600000 ||
      !(rec.iv instanceof Uint8Array) || rec.iv.length !== 12 ||
      !(rec.bytes instanceof ArrayBuffer) || rec.bytes.byteLength > artLimit + 16) return
  const result = await crypto.subtle.decrypt(params(rec.iv,rec.at),owner.libraryKey,rec.bytes)
  if (active()) return new Uint8Array(result)
}

export async function recentMeshArt(digest, data, large = false) {
  const owner = profile()
  if (storageMode !== 'persistent' || !owner?.libraryKey || owner.temporary || !/^[a-f0-9]{64}$/.test(digest)) return
  let timer
  try {
    const work = artSlot(owner,digest,data,large === true)
    if (data !== undefined) return await work
    return await Promise.race([work,new Promise(resolve => {timer=setTimeout(resolve,100)})])
  } catch { /* unavailable, expired or replaced */ }
  finally {clearTimeout(timer)}
}

export function notifyLibraryLinked(){globalThis.dispatchEvent?.(new CustomEvent('bluefin-library-linked',{detail:{remembered:meshRemembered()}}));}
export function takeMeshLaunch() {
  return globalThis.takeBluefinLaunch?.() || '';
}
export async function readMeshPolicy() {
  if (!globalThis.isSecureContext || location.protocol !== 'https:') throw Error('Use a trusted HTTPS address');
  const controller = new AbortController(), timer = setTimeout(() => controller.abort(),10000);
  try {
    const response = await fetch(new URL('./mesh-policy.json', document.baseURI),{
      credentials:'omit',redirect:'error',cache:'no-store',referrerPolicy:'no-referrer',signal:controller.signal});
    if (!response.ok || !response.body) throw Error('Browser mesh policy unavailable');
    const reader = response.body.getReader(), chunks=[];let total=0;
    try {for(;;){const {done,value}=await reader.read();if(done)break;total+=value.length;if(total>8192)throw Error('Policy limit');chunks.push(value);}}
    catch(error){await reader.cancel();throw error;}
    const bytes = new Uint8Array(total);let at=0;for(const chunk of chunks){bytes.set(chunk,at);at+=chunk.length;}
    return new TextDecoder('utf-8',{fatal:true}).decode(bytes);
  } finally {clearTimeout(timer);}
}
function decode(value) {
  if (typeof value !== 'string' || !/^[A-Za-z0-9_-]+$/.test(value) || value.length > 65536 || value.length % 4 === 1) throw Error('Invalid passkey options');
  return Uint8Array.from(atob(value.replace(/-/g,'+').replace(/_/g,'/')),c=>c.charCodeAt(0));
}
function encode(value) {
  return btoa(String.fromCharCode(...new Uint8Array(value))).replace(/\+/g,'-').replace(/\//g,'_').replace(/=+$/,'');
}
let passkeyController;
export function meshPasskeyPreflight() {
  if (!globalThis.isSecureContext || location.protocol !== 'https:' || !window.PublicKeyCredential
      || typeof navigator.credentials?.create !== 'function' || typeof navigator.credentials?.get !== 'function')
    throw Error('This browser cannot show native passkeys. Use an updated Bluefin app or browser.');
}
export function cancelMeshPasskey() {
  passkeyController?.abort();
}
function matchingUserHandle(value, expected) {
  if (typeof value !== 'string' || value !== expected) return false;
  const bytes = decode(value);
  return bytes.byteLength === 16 && encode(bytes) === value;
}
export async function meshPasskey(serialized, expectedUserHandle) {
  meshPasskeyPreflight();
  if (typeof serialized !== 'string' || serialized.length > 65536) throw Error('Invalid native passkey options');
  const value = JSON.parse(serialized);
  if (value.kind === 'account_verification') throw Error('Confirm your account in Bluefin before creating a passkey.');
  if (value.origin !== location.origin || typeof value.rpId !== 'string'
      || value.origin !== 'https://' + value.rpId || !['assertion','registration'].includes(value.kind))
    throw Error('This Bluefin app is not configured for this passkey identity.');
  const enroll = value.kind === 'registration', options = value.publicKey;
  if (!options || (enroll ? options.rp?.id : options.rpId) !== value.rpId)
    throw Error('The native passkey identity does not match this Bluefin app.');
  // This value comes from the Rust client's pinned NAS identity, never the
  // server's RP or a claim in the response.
  if (!matchingUserHandle(expectedUserHandle, expectedUserHandle))
    throw Error('The native passkey account binding is invalid.');
  if (enroll && !matchingUserHandle(options.user?.id, expectedUserHandle))
    throw Error('The passkey registration belongs to a different NAS account.');
  if (passkeyController) throw Error('A passkey prompt is already active.');
  const controller = new AbortController();passkeyController = controller;
  try {
    const parser = enroll ? PublicKeyCredential.parseCreationOptionsFromJSON : PublicKeyCredential.parseRequestOptionsFromJSON;
    let publicKey;
    if (parser) publicKey = parser.call(PublicKeyCredential,options);
    else {
      publicKey = {...options,challenge:decode(options.challenge)};
      if (enroll) publicKey.user={...options.user,id:decode(options.user.id)};
      for (const name of ['allowCredentials','excludeCredentials']) if (options[name])
        publicKey[name]=options[name].map(item=>({...item,id:decode(item.id)}));
    }
    const credential = enroll ? await navigator.credentials.create({publicKey,signal:controller.signal})
      : await navigator.credentials.get({publicKey,signal:controller.signal});
    // A late platform result after closing Connect cannot authorize Finish.
    if (controller.signal.aborted) throw Error('Passkey sign-in was closed.');
    if (!credential) throw Error('No passkey selected');
    let result;
    if (credential.toJSON) result=credential.toJSON();
    else {
      const response=credential.response,clientDataJSON=encode(response.clientDataJSON);
      result={id:credential.id,rawId:encode(credential.rawId),type:credential.type,
        authenticatorAttachment:credential.authenticatorAttachment,
        clientExtensionResults:credential.getClientExtensionResults(),
        response:enroll ? {clientDataJSON,attestationObject:encode(response.attestationObject),transports:response.getTransports?.()}
          : {clientDataJSON,authenticatorData:encode(response.authenticatorData),signature:encode(response.signature),userHandle:response.userHandle ? encode(response.userHandle) : null}};
    }
    if (!enroll && !matchingUserHandle(result.response?.userHandle, expectedUserHandle))
      throw Error('The selected passkey belongs to a different NAS account.');
    return JSON.stringify(result);
  } finally {if(passkeyController === controller)passkeyController=undefined;}
}

let meshMediaHandler;
const mediaStreams = new Set();
export function setMeshMediaHandler(handler) {
  meshMediaHandler = handler;
  // Keep the authenticated stream inside the page. Rust checks the pinned
  // origin and session, and the library enforces download access on this item.
  globalThis.bluefinMeshDownload = async (handle, url) => {
    if (!/^bluefin-mesh-v1:[a-f0-9]{64}$/.test(handle) ||
        !/^\/Items\/[0-9a-f-]{36}\/Download$/.test(new URL(url).pathname)) throw Error();
    const source = await handler(handle, 'GET', url, '');
    let closed = false;
    const close = () => {
      if (!closed) { closed = true; source.cancel(); source.free(); }
    };
    try {
      const head = JSON.parse(source.head());
      if (head.status !== 200 || !Array.isArray(head.headers)) throw Error();
      const headers = new Headers(head.headers);
      const body = new ReadableStream({
        async pull(controller) {
          try {
            const data = await source.next();
            if (closed) return;
            if (data === null) { close(); controller.close(); }
            else controller.enqueue(data);
          } catch (e) { close(); controller.error(e); }
        },
        cancel: close
      });
      return new Response(body, {headers});
    } catch (e) { close(); throw e; }
  };
}
navigator.serviceWorker?.addEventListener('message', async event => {
  if (event.data?.op !== 'bluefin-mesh-read') return;
  const port = event.ports?.[0];
  if (!port) return;
  const expected = new URL('./media-worker.js',document.baseURI).href;
  if (!meshMediaHandler || event.source !== navigator.serviceWorker.controller
      || event.source?.scriptURL !== expected || mediaStreams.size >= 4) {
    port.postMessage({type:'error'});port.close();return;
  }
  const message = event.data;
  if (typeof message.handle !== 'string' || !/^bluefin-mesh-v1:[a-f0-9]{64}$/.test(message.handle)
      || !['GET','HEAD'].includes(message.method) || typeof message.url !== 'string'
      || typeof message.range !== 'string') {
    port.postMessage({type:'error'});port.close();return;
  }
  const operation = new AbortController();
  mediaStreams.add(operation);
  const meter=document.querySelector?.('#media')?.__bluefinTransfer;
  const measured=meter && typeof message.generation==='string' && meter.generation===message.generation;
  if (measured) meter.measured=true;
  const chunkLimit=[65536,262144].includes(message.transferChunkLimit)?message.transferChunkLimit:8192;
  const batched=chunkLimit>8192;
  let stream,opening=true,reading=false,closed=false,idle,first=true,ended=false;
  // A decoder pull crosses two browser contexts. Keep a bounded window of
  // authenticated video frames ready while that round trip is in progress.
  // This also lets a slow consumer exert backpressure before a whole response
  // is buffered. Audio and older workers retain their original behavior.
  const ready=[];const readAheadLimit=262144;
  let buffered=0,filling=false,wake,readError;
  const release = () => {
    // Keep the slot until the open or read has actually unwound. A canceled
    // request can still deliver a stream that needs to be disposed of.
    if (!closed || opening || reading || filling) return;
    stream?.free();stream=undefined;
    mediaStreams.delete(operation);
  };
  const notify = () => {const waiting=wake;wake=undefined;waiting?.();};
  const finish = () => {
    if (closed) return;
    clearTimeout(idle);closed=true;
    if (opening) operation.abort();
    stream?.cancel();
    ready.length=0;buffered=0;notify();release();port.close();
  };
  const validate = bytes => {
    if (!(bytes instanceof Uint8Array)||bytes.byteLength===0||bytes.byteLength>8192)
      throw Error('Invalid media frame');
    return bytes;
  };
  const fill = async () => {
    if (!batched || filling || closed || ended || readError) return;
    filling=true;
    try {
      while (!closed && !ended && ready.length<32 && buffered+8192<=readAheadLimit) {
        const bytes=await stream.next();
        if (closed) return;
        if (bytes===null) ended=true;
        else {validate(bytes);ready.push(bytes);buffered+=bytes.byteLength;}
        notify();
      }
    } catch (error) {readError=error;notify();}
    finally {filling=false;release();}
  };
  const nextReady = async () => {
    while (!closed && !ready.length && !ended && !readError) {
      const available=new Promise(resolve=>{wake=resolve;});
      fill();await available;
    }
    if (closed) return null;
    if (readError) throw readError;
    if (!ready.length) return null;
    const bytes=ready.shift();buffered-=bytes.byteLength;
    fill();return bytes;
  };
  const arm = () => {clearTimeout(idle);idle=setTimeout(finish,30000);};
  port.onmessage = async input => {
    if (input.data?.op === 'cancel') {finish();return;}
    if (input.data?.op !== 'pull' || reading || closed || !stream) {
      port.postMessage({type:'error'});finish();return;
    }
    reading=true;clearTimeout(idle);
    try {
      if (ended && (!batched || !ready.length)) {port.postMessage({type:'end'});finish();return;}
      // Deliver the first frame immediately. Afterwards transfer frames
      // that have arrived, up to the negotiated bound, without waiting for more frames
      // on a slow connection or at a segment boundary.
      const chunks=[];let size=0;
      const frame=batched?await nextReady():await stream.next();
      if(closed)return;
      if(frame===null)ended=true;
      else {validate(frame);chunks.push(frame);size+=frame.byteLength;}
      if (batched && !first) {
        while (ready.length && chunks.length<32 && size+ready[0].byteLength<=chunkLimit) {
          const bytes=ready.shift();buffered-=bytes.byteLength;
          chunks.push(bytes);size+=bytes.byteLength;
        }
        fill();
      }
      first=false;
      if(!size){port.postMessage({type:'end'});finish();return;}
      // One transferred buffer means one decoder read, even for 32 frames.
      // A single whole frame needs no copy. Never expose adjacent view bytes.
      const copying=chunks.length>1 || chunks[0].byteOffset!==0 || size!==chunks[0].buffer.byteLength;
      if (measured && meter.generation===message.generation) {
        meter.bytes+=size;
        meter.wasmCopyBytes=(meter.wasmCopyBytes||0)+size;
        if (copying) meter.batchCopyBytes=(meter.batchCopyBytes||0)+size;
      }
      const bytes=copying?new Uint8Array(size):chunks[0];
      if(copying){let offset=0;for(const chunk of chunks){bytes.set(chunk,offset);offset+=chunk.byteLength;}}
      port.postMessage({type:'chunk',bytes},[bytes.buffer]);
      arm();
    } catch (_) {if(!closed)port.postMessage({type:'error'});finish();}
    finally {
      reading=false;
      release();
    }
  };
  arm();
  try {
    stream=await meshMediaHandler(message.handle,message.method,message.url,message.range,operation.signal);
    if (closed) {stream.cancel();return;}
    const head=JSON.parse(stream.head());
    port.postMessage({type:'head',status:head.status,headers:head.headers,...(batched?{transferChunkLimit:chunkLimit}:{})});arm();
    if (message.method==='GET' && head.status>=200 && head.status<300 && ![204,205].includes(head.status)) fill();
  } catch (_) {if(!closed)port.postMessage({type:'error'});finish();}
  finally {opening=false;release();}
});

let lifecycleHandler;
let lifecycleChannel = null;
function persistentLifecycle() {
  if (!lifecycleChannel && typeof BroadcastChannel === 'function') {
    try {lifecycleChannel=new BroadcastChannel('bluefin-mesh-lifecycle-v1');lifecycleChannel.addEventListener('message',receiveLifecycle);} catch (_) {}
  }
  return lifecycleChannel;
}
function stopOutput(handle) {dispatchEvent(new CustomEvent('bluefin-mesh-retired',{detail:handle}));}
export function setMeshLifecycleHandler(handler) { lifecycleHandler=handler; }
export function notifyMeshRetiring(handle) {
  accountRevision++;
  stopOutput(handle);
  if (storageMode === 'persistent') persistentLifecycle()?.postMessage({type:'retire',handle});
}
export function stopMeshOutput(handle) {stopOutput(handle);}
function receiveLifecycle(event) {
  if (storageMode !== 'persistent') return;
  const value=event.data;
  if (value?.type === 'retire' && typeof value.handle === 'string'
      && /^bluefin-mesh-v1:[a-f0-9]{64}$/.test(value.handle)) {
    accountRevision++;stopOutput(value.handle);lifecycleHandler?.(value.handle).catch(()=>{});
  } else if (value?.type === 'journal') {accountRevision++;lifecycleHandler?.('').catch(()=>{});}
}
document.addEventListener('visibilitychange',()=>{
  if (document.visibilityState === 'visible') lifecycleHandler?.('').catch(()=>{});
});


// One document-owned recovery loop per installed Rust session. Every callback
// carries the local owner generation so an old result cannot revive a replaced
// account, closed page, or explicitly retired session.
let meshRecoveryHandler;
let meshPageExitHandler;
let recoveryPageRetired=false;
const meshRecoveryOwners=new Map();
const recoveryDelays=[1000,2000,4000,8000,15000,30000];
const recoveryVisible=()=>!document.hidden && document.visibilityState!=='hidden' && navigator.onLine!==false;
function recoveryCurrent(owner){return !recoveryPageRetired && meshRecoveryOwners.get(owner.handle)===owner;}
function recoveryStatus(owner,status){
  if(!recoveryCurrent(owner)||owner.status===status)return;
  owner.status=status;
  dispatchEvent(new CustomEvent('bluefin-mesh-status',{detail:{handle:owner.handle,state:status}}));
}
function scheduleRecovery(owner,delay){
  clearTimeout(owner.timer);owner.timer=null;
  if(!recoveryCurrent(owner)||owner.blocked||!recoveryVisible())return;
  owner.timer=setTimeout(()=>{owner.timer=null;runMeshRecovery(owner);},delay);
}
async function runMeshRecovery(owner){
  if(!recoveryCurrent(owner)||owner.blocked||owner.running||!meshRecoveryHandler||!recoveryVisible())return;
  owner.running=true;owner.pending=false;
  const changed=owner.changed;owner.changed=false;
  let result;
  try{result=await meshRecoveryHandler(owner.handle,owner.generation,changed,true);}
  catch(_){result='blocked';}
  owner.running=false;
  if(!recoveryCurrent(owner)||owner.blocked)return;
  if(result==='retired'){stopMeshRecovery(owner.handle,owner.generation);return;}
  if(result==='blocked'){
    owner.blocked=true;clearTimeout(owner.timer);owner.timer=null;
    recoveryStatus(owner,'blocked');return;
  }
  if(!recoveryVisible()){recoveryStatus(owner,navigator.onLine===false?'offline':'paused');return;}
  if(result==='healthy'){
    owner.failures=0;recoveryStatus(owner,'healthy');
    scheduleRecovery(owner,owner.pending?0:20000);
  }else if(result==='transient'){
    owner.changed=true;recoveryStatus(owner,'reconnecting');
    const delay=recoveryDelays[Math.min(owner.failures++,recoveryDelays.length-1)];
    scheduleRecovery(owner,owner.pending?0:delay);
  }else if(result==='busy'){
    scheduleRecovery(owner,1000);
  }else{
    owner.blocked=true;recoveryStatus(owner,'blocked');
  }
}
export function setMeshRecoveryHandler(handler){meshRecoveryHandler=handler;}
export function setMeshPageExitHandler(handler){meshPageExitHandler=handler;}
export function startMeshRecovery(handle,generation){
  if(recoveryPageRetired||typeof handle!=='string'||!/^bluefin-mesh-v1:[a-f0-9]{64}$/.test(handle)
      ||typeof generation!=='string'||!/^\d{1,20}$/.test(generation))return;
  const old=meshRecoveryOwners.get(handle);if(old)clearTimeout(old.timer);
  const owner={handle,generation,timer:null,running:false,waking:false,pending:false,changed:false,blocked:false,failures:0,status:''};
  meshRecoveryOwners.set(handle,owner);
  if(!recoveryVisible())recoveryStatus(owner,navigator.onLine===false?'offline':'paused');
  else scheduleRecovery(owner,0);
}
export function stopMeshRecovery(handle,generation){
  const owner=meshRecoveryOwners.get(handle);
  if(!owner||owner.generation!==generation)return;
  clearTimeout(owner.timer);meshRecoveryOwners.delete(handle);
}
function wakeRecovery(owner){
  if(!recoveryCurrent(owner)||owner.blocked)return;
  owner.changed=true;owner.pending=true;
  clearTimeout(owner.timer);owner.timer=null;
  if(!recoveryVisible()){recoveryStatus(owner,navigator.onLine===false?'offline':'paused');return;}
  if(!owner.running)scheduleRecovery(owner,0);
  else if(!owner.waking&&meshRecoveryHandler){
    // A stalled probe must not delay the signal that unblocks its relay.
    owner.waking=true;
    Promise.resolve(meshRecoveryHandler(owner.handle,owner.generation,true,false))
      .catch(()=>{}).finally(()=>{owner.waking=false;});
  }
}
export function meshTransportFailed(handle,generation,retryable){
  const owner=meshRecoveryOwners.get(handle);
  if(!owner||owner.generation!==generation||owner.blocked)return;
  if(retryable){recoveryStatus(owner,'reconnecting');wakeRecovery(owner);}
  else{owner.blocked=true;clearTimeout(owner.timer);owner.timer=null;recoveryStatus(owner,'blocked');}
}
function wakeMeshOwners(){for(const owner of meshRecoveryOwners.values())wakeRecovery(owner);}
addEventListener('online',wakeMeshOwners);
addEventListener('offline',wakeMeshOwners);
addEventListener('pageshow',wakeMeshOwners);
navigator.connection?.addEventListener?.('change',wakeMeshOwners);
document.addEventListener('visibilitychange',wakeMeshOwners);
addEventListener('pagehide',()=>{
  recoveryPageRetired=true;
  try{meshPageExitHandler?.();}
  finally{
    for(const owner of meshRecoveryOwners.values())clearTimeout(owner.timer);
    meshRecoveryOwners.clear();
  }
});

export async function copyMeshCode(value) {
  if (typeof value !== 'string' || value.length > 3072) throw Error('Invalid connection code');
  await navigator.clipboard.writeText(value);
}

export function notifyLibraryProgress(message){if(typeof message!=="string"||message.length>240)return;globalThis.dispatchEvent?.(new CustomEvent("bluefin-library-progress",{detail:{message}}));}

// The passkey never leaves the authenticator. The local profile supplies
// separate derived material for the encrypted library return service.
export function libraryReturnRequested() {
  return !!profile()?.rejoin && globalThis.bluefinPreferences?.getItem('bluefin.gpui.findLibrary') === 'true'
}
export async function libraryReturnSeeds() { return profile()?.rejoin?.seeds() }
export async function sealLibraryReturn(value) { return profile().rejoin.seal(value) }
export async function openLibraryReturn(value) { return profile().rejoin.open(value) }
export function libraryReturnReady() {
  globalThis.bluefinPreferences.setItem('bluefin.gpui.rememberLinks','true')
  globalThis.bluefinPreferences.setItem('bluefin.gpui.findLibrary','false')
  notifyLibraryLinked()
}
