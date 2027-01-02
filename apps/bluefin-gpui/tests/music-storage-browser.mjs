// Isolated profile, real IndexedDB/WebCrypto. No user accounts or network.
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
const engine = process.argv[2] || 'chromium'
const browser = await createRequire(import.meta.url)('playwright')[engine].launch()
try {
  const page = await browser.newPage()
  const module = readFileSync(new URL('../../bluefin-universal/mesh-platform.js',import.meta.url),'utf8')
  await page.route('**/*', route => {
    const path = new URL(route.request().url()).pathname
    if (path === '/') return route.fulfill({contentType:'text/html',body:'<!doctype html>'})
    if (path === '/music.js') return route.fulfill({contentType:'text/javascript',body:module})
    return route.abort()
  })
  await page.goto('https://bluefin.example.test/')
  const result = await page.evaluate(async () => {
    const {selectMeshStorage,personalMusicLists} = await import('/music.js')
    const libraryKey = await crypto.subtle.generateKey({name:'AES-GCM',length:256},false,['encrypt','decrypt'])
    const owner = {namespace:'fixture',libraryKey}
    globalThis.bluefinConnectStorage = owner
    await selectMeshStorage(true)
    const scope = 'f'.repeat(64)
    const lists = async (change) => personalMusicLists(scope,JSON.stringify(change))
    const id = crypto.randomUUID(), ids = [crypto.randomUUID(),crypto.randomUUID()]
    const draft = {name:'Test mix',id,ids}
    const count = async()=>JSON.parse(await lists()).length
    const intact = async()=>await lists({read:true,id})===JSON.stringify(ids)
    const fails = async f=>{try{await f(); return false}catch{return true}}
    const original = IDBObjectStore.prototype.put
    let writes = 0
    IDBObjectStore.prototype.put = function(...args) {
      const result = original.apply(this,args)
      if (++writes === 2) this.transaction.abort()
      return result
    }
    const aborted = await fails(()=>lists(draft))
    IDBObjectStore.prototype.put = original
    const empty = await count()===0
    await lists(draft)
    await lists({...draft,name:'  TEST  mix '})
    const retry = await count()===1 && await intact()
    const conflict = await fails(()=>lists({...draft,id:crypto.randomUUID(),ids:[ids[1]]}))
    const preserved = await intact()
    await lists({remove:true,id})
    const removed = await count()===0 && await lists({read:true,id})==='null'
    await Promise.allSettled([lists(draft),lists(draft)])
    await lists(draft)
    const raced = await count()===1 && await intact()
    const isolated = await personalMusicLists('b'.repeat(64))==='[]'
    return {aborted,empty,retry,conflict,preserved,removed,raced,isolated}
  })
  assert.deepEqual(result,{aborted:true,empty:true,retry:true,conflict:true,preserved:true,removed:true,raced:true,isolated:true})
  console.log('PASS',engine,'atomic playlist import, interruption, retry, competing writes, conflicts, removal, scope isolation')
} finally { await browser.close() }
