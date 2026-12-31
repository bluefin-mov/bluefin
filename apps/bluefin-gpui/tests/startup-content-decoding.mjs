// Real Fetch decoding and compiler ownership, using a disposable Wasm module.
import assert from 'node:assert/strict'
import {createServer} from 'node:http'
import {readFileSync} from 'node:fs'
import {brotliCompressSync,gzipSync} from 'node:zlib'
import {createHash} from 'node:crypto'
import {createRequire} from 'node:module'
const {chromium,webkit}=createRequire(import.meta.url)('playwright')
const raw=Buffer.from([0,97,115,109,1,0,0,0]),gzip=gzipSync(raw),br=brotliCompressSync(raw)
const hash=b=>'sha256-'+createHash('sha256').update(b).digest('base64')
const manifest={size:gzip.length,unpacked:raw.length,digest:hash(gzip),raw:hash(raw),
  patches:[],encoded:{file:'bluefin.wasm.br.bin',size:br.length},parts:{file:'player',blockSize:64,hashes:[hash(gzip)]}}
let fault='',seen=[]
const server=createServer((req,res)=>{
  const path=req.url;seen.push(path)
  if(path==='/')return res.end('<!doctype html><title>Startup fixture</title>')
  if(path==='/startup.js') {res.setHeader('Content-Type','text/javascript');return res.end(readFileSync(new URL('../site/startup.js',import.meta.url),'utf8')+'\nexport {binary};')}
  if(path==='/bluefin_gpui.js'){res.setHeader('Content-Type','text/javascript');return res.end('export default ()=>{}')}
  if(path==='/bluefin.wasm.br.bin'){
    if(fault!=='header'&&!fault.startsWith('static'))res.setHeader('Content-Encoding','br')
    return res.end(fault.endsWith('corrupt')?brotliCompressSync(Buffer.alloc(raw.length)):br)
  }
  if(path==='/bluefin.wasm.bin')return res.end(gzip)
  res.statusCode=404;res.end()
})
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve))
const origin='http://127.0.0.1:'+server.address().port
try {
  for(const [name,engine] of [['chromium',chromium],['webkit',webkit]].filter(([name])=>!process.env.ENGINE || process.env.ENGINE===name)) {
    const browser=await engine.launch()
    try {
      for(const mode of ['','header','corrupt','worker','static','static-short','static-extra','static-corrupt','static-gzip-only']) {
        const context=await browser.newContext();const page=await context.newPage()
        fault=mode;seen=[];await page.goto(origin)
        const result=await page.evaluate(async ({manifest,mode})=>{
          const failWorker=mode==='worker'
          let native=false
          if(mode.startsWith('static')) {
            manifest.encoded.transport='static'
            if(mode==='static-short')manifest.encoded.size++
            if(mode==='static-extra')manifest.encoded.size--
            if(mode==='static-gzip-only'){
              const DS=DecompressionStream
              globalThis.DecompressionStream=class extends DS {
                constructor(format) {
                  if(format==='brotli')throw new TypeError('unsupported')
                  super(format)
                }
              }
            }
            try { new DecompressionStream('brotli');native=true } catch {}
          }
          const {binary,warmPlayer}=await import('/startup.js')
          const hit=await binary(manifest,new AbortController().signal,()=>{},false)
          await new Promise(resolve=>setTimeout(resolve,100))
          if(failWorker) {
            const NativeWorker=Worker
            globalThis.Worker=class extends NativeWorker {
              postMessage(...args) {
                super.postMessage(...args)
                this.terminate()
                this.onerror({preventDefault(){}})
              }
            }
          }
          const warmed=await warmPlayer(manifest)
          return {native,raw:hit.raw,size:hit.bytes.length,warmModule:warmed?.module instanceof WebAssembly.Module,warmSize:warmed?.bytes?.length}
        },{manifest,mode})
        const compressed=mode.startsWith('static') ? mode!=='static'||!result.native : mode==='header'||mode==='corrupt'
        if(mode.startsWith('static'))assert.equal(seen.includes('/bluefin.wasm.br.bin'),result.native)
        if(mode==='static')assert.equal(seen.filter(url=>url.endsWith('.bin')).length,1)
        assert.equal(result.raw,!compressed);assert.equal(result.size,compressed?gzip.length:raw.length)
        assert(result.warmModule || result.warmSize===result.size,'worker fallback lost verified bytes')
        assert.equal(seen.includes('/bluefin.wasm.bin'),compressed)
        console.log(name,mode||'Brotli','passed',result)
        await context.close()
      }
    } finally {await browser.close()}
  }
} finally {server.close()}
