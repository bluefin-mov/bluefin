// The transfer and HTTP content decoding boundary with a tiny Wasm fixture.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {createHash,webcrypto} from 'node:crypto'
import {brotliCompressSync,gzipSync} from 'node:zlib'
import {test} from 'node:test'
import vm from 'node:vm'
const raw=new Uint8Array([0,97,115,109,1,0,0,0]), zipped=gzipSync(raw)
const digest=b=>'sha256-'+createHash('sha256').update(b).digest('base64')
const metadata={size:zipped.length,unpacked:raw.length,raw:digest(raw),digest:digest(zipped),patches:[],
  encoded:{file:'bluefin.wasm.br.bin',size:6},parts:{file:'player',blockSize:64,hashes:[digest(zipped)]}}
function fixture({brotli,encoding='br',invalid=false,worker='success',cache=true,missingCache=false,resume=false}={}) {
  let get=0,posted,reads=0
  const source=readFileSync(new URL('../site/startup.js',import.meta.url),'utf8')
    .replaceAll('import.meta.url',JSON.stringify('https://example.test/assets/test/startup.js'))
    .replaceAll("import('./bluefin_gpui.js')",'Promise.resolve({})').replaceAll('export ','')
  const c={URL,Uint8Array,DataView,WebAssembly,Response,ReadableStream,AbortController,
    setTimeout,clearTimeout,crypto:webcrypto,btoa:s=>Buffer.from(s,'binary').toString('base64'),
    localStorage:{getItem(){return null},setItem(){}},
    caches:{async open(name){return {async match(){if(name!=='bluefin-player-v1')return resume?new Response(zipped,{headers:{'X-Bluefin-Digest':metadata.digest}}):undefined;reads++;if(!cache||missingCache&&reads>1)return;
      return new Response(zipped,{headers:{'X-Bluefin-Digest':metadata.digest}})},async put(){},async delete(){}}}},
    fetch:async url=>{get++;return String(url).endsWith('br.bin')?
      new Response(brotli??(invalid?new Uint8Array(raw.length):raw),{headers:encoding?{'Content-Encoding':encoding}:{}}):new Response(zipped)},
    Worker:class {postMessage(msg,list){posted=msg;structuredClone(msg,{transfer:list});
      setTimeout(()=>worker==='success'?this.onmessage({data:new WebAssembly.Module(raw)}):this.onerror({preventDefault(){}}),0)}terminate(){}},
    DecompressionStream,TransformStream,
  }
  vm.createContext(c);vm.runInContext(source+'\nthis.api={binary,warmPlayer};',c)
  return {api:c.api,get:()=>get,reads:()=>reads,posted:()=>posted}
}
test('HTTP decoded representation is bounded, checked and retained as raw',async()=>{
  const f=fixture({cache:false});const progress=[]
  const result=await f.api.binary(metadata,new AbortController().signal,(...v)=>progress.push(v),false)
  assert.equal(result.raw,true);assert.equal(digest(result.bytes),metadata.raw);assert.equal(f.get(),1)
  assert(progress.length);assert(progress.every(p=>p[3]===0),'expanded bytes must not count as network speed')
})
for(const fault of [{encoding:null},{invalid:true}])test('missing encoding or wrong decoded module falls back to verified gzip '+JSON.stringify(fault),async()=>{
  const f=fixture({...fault,cache:false});const result=await f.api.binary(metadata,new AbortController().signal,()=>{},false)
  assert.equal(result.raw,false);assert.equal(digest(result.bytes),metadata.digest);assert.equal(f.get(),2)
})
const supportsBrotli=(()=>{try {new DecompressionStream('brotli');return true} catch{return false}})()
const compressed=brotliCompressSync(raw)
for (const [name,bytes,size] of [
  ['verified',compressed,compressed.length],
  ['long body',compressed,compressed.length-1],
  ['short body',compressed,compressed.length+1],
  ['wrong digest',brotliCompressSync(new Uint8Array(raw.length))],
  ['oversize output',brotliCompressSync(new Uint8Array(raw.length+1))],
  ['truncated',compressed.subarray(0,-2)]
]) test('opaque static Brotli '+name,{skip:!supportsBrotli},async()=>{
  const f=fixture({cache:false,encoding:null,brotli:bytes})
  const manifest={...metadata,encoded:{...metadata.encoded,transport:'static',size:size??bytes.length}}
  const hit=await f.api.binary(manifest,new AbortController().signal,()=>{},false)
  const ok=name==='verified'
  assert.equal(hit.raw,ok)
  assert.equal(digest(hit.bytes),ok?metadata.raw:metadata.digest)
  assert.equal(f.get(),ok?1:2)
})
test('cached verified module bypasses optional download',async()=>{
  const f=fixture();const hit=await f.api.binary(metadata,new AbortController().signal,()=>{},false)
  assert.equal(digest(hit.bytes),metadata.digest);assert.equal(f.get(),0)
})
test('warm compiler transfers its full buffer and returns a compiled module',async()=>{
  const f=fixture();const hit=await f.api.warmPlayer(metadata)
  assert(hit.module instanceof WebAssembly.Module);assert.equal(f.posted().bytes.byteLength,0);assert.equal(f.get(),0)
})
test('a failed warm compiler rereads and verifies cache after detaching its input',async()=>{
  const f=fixture({worker:'fail'});const hit=await f.api.warmPlayer(metadata)
  assert.equal(digest(hit.bytes),metadata.digest);assert.equal(f.reads(),2);assert.equal(f.get(),0)
})
test('a failed worker and missing cache return a cold miss without detached bytes',async()=>{
  const f=fixture({worker:'fail',missingCache:true});assert.equal(await f.api.warmPlayer(metadata),null)
})

test('verified recovery data takes priority over a fresh encoded download',async()=>{
  const f=fixture({cache:false,resume:true});const hit=await f.api.binary(metadata,new AbortController().signal,()=>{},false)
  assert.equal(hit.raw,false);assert.equal(digest(hit.bytes),metadata.digest);assert.equal(f.get(),0)
})
