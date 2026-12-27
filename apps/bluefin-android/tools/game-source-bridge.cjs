const {readFileSync}=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict')
const handlers={},listeners=new Set(),responses=[]
const port={start(){},addEventListener(type,fn){listeners.add(fn)},removeEventListener(type,fn){listeners.delete(fn)},postMessage(text){responses.push(text)}}
const w={addEventListener(k,fn){handlers[k]=fn},removeEventListener(){},top:null};w.top=w
const ctx=vm.createContext({window:w,document:{documentElement:{dataset:{}}},location:{href:'https://appassets.androidplatform.net/gpui/index.html'},navigator:{userActivation:{isActive:true}},setTimeout,clearTimeout,Event})
const kotlin=readFileSync(require('node:path').join(__dirname,'../app/src/main/java/org/bluefin/android/GpuiWebPolicy.kt'),'utf8')
const start=kotlin.indexOf('private fun connectHandler'),first=kotlin.indexOf('\"\"\"',start)+3,last=kotlin.indexOf('\"\"\".trimIndent()',first)
const script=kotlin.slice(first,last).replaceAll('${policy.entry}','https://appassets.androidplatform.net/gpui/index.html').replaceAll('${policy.hasPublicService}','false')
vm.runInContext(script,ctx)
handlers.message({isTrusted:true,source:null,data:'',ports:[port]})
;(async()=>{
 const call=w.bluefinGames.postMessage({op:'source',address:'https://games.example.org/games.bluefin-games'})
 await new Promise(resolve=>setImmediate(resolve))
 assert.match(responses[0],/^games:1:/)
 const result=JSON.stringify({sourceAddress:'https://games.example.org/games.bluefin-games',games:[['Test','EgA=','chip']]})
 for(const [sequence,segment]of [result.slice(0,23),result.slice(23)].entries())for(const fn of listeners)fn({data:'games:1:'+JSON.stringify({sequence,segment,last:sequence===1})})
 const received=await call
 assert.equal(received.games[0][1],'EgA=');assert.equal(listeners.size,0)
 const exported=w.bluefinGames.postMessage({op:'export',data:'{}'})
 await new Promise(resolve=>setImmediate(resolve))
 for(const fn of listeners)fn({data:'games:2:{"ok":true}'})
 assert.equal((await exported).ok,true);assert.equal(listeners.size,0)
 console.log('Exact-document private port API, multipart reassembly and export acknowledgement passed')
})().catch(e=>{console.error(e);process.exitCode=1})
