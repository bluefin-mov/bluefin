// Security contract tests. Actual decoder acceptance uses generated media.
const {test}=require('node:test');const assert=require('node:assert/strict');const vm=require('node:vm');const fs=require('node:fs');const {webcrypto}=require('node:crypto');
function setup(){
 const events={},requests=[];const scope={location:new URL('https://client.example/media-worker.js'),clients:{claim:async()=>{},get:async id=>({id,url:'https://client.example/'})},skipWaiting:()=>{},addEventListener:(kind,fn)=>events[kind]=fn};
 const context=vm.createContext({self:scope,URL,Headers,Response,ReadableStream,TextDecoder,Uint8Array,AbortController,MessageChannel,crypto:webcrypto,setTimeout,clearTimeout,fetch:async(url,options)=>{requests.push({url,options});return new Response('original synthetic bytes',{headers:{'Content-Type':'video/mp4'}});}});
 vm.runInContext(fs.readFileSync(require('node:path').join(__dirname,'../media-worker.js'),'utf8'),context);
 const message=async(id,data)=>{let promise,result;events.message({source:{id},data,ports:[{postMessage:r=>result=r}],waitUntil:p=>promise=p});await promise;return result;};
 const get=async(id,path,options)=>{let result;events.fetch({clientId:id,request:new Request('https://client.example'+path,options),respondWith:p=>result=p});return result;};
 return {message,get,context,requests,scope};
}
const plan={prefix:'/root/Videos/abc/',url:'https://server.example/root/Videos/abc/stream?ApiKey=discard'};
test('client binding, standard header, query stripping and acknowledged retirement',async()=>{
 const s=setup();const ack=await s.message('a',{op:'start',base:'https://server.example/root/',authorization:'MediaBrowser Client="Synthetic", Device="Browser", DeviceId="original", Version="1", Token="synthetic"',plan});assert.equal(ack.ok,true);
 assert.equal((await s.get('b',ack.route)).status,403);
 const response=await s.get('a',ack.route);assert.equal(await response.text(),'original synthetic bytes');
 assert.equal(s.requests.length,1);const {url,options}=s.requests[0];assert.equal(url,'https://server.example/root/Videos/abc/stream');assert(options.headers.has('Authorization'));assert(!options.headers.has('X-Emby-Token'));assert.equal(options.credentials,'omit');assert.equal(options.redirect,'error');
 const clear=await s.message('a',{op:'clear'});assert.equal(clear.cleared,true);assert.equal((await s.get('a',ack.route)).status,403);assert.equal(vm.runInContext('sessions.size',s.context),0);
});
test('replacement retires old capability and rejects origin/path/credential injection',async()=>{
 const s=setup(),start={op:'start',base:'https://server.example/root/',authorization:'MediaBrowser Client="Synthetic", Token="synthetic"',plan};
 const old=await s.message('a',start);const next=await s.message('a',start);assert.equal((await s.get('a',old.route)).status,403);assert.equal((await s.get('a',next.route+'?api_key=evil')).status,403);
 for(const url of ['https://evil.example/root/Videos/abc/stream','https://server.example/root/Users/private','https://server.example/root/Videos/abc/%2fprivate']){const result=await s.message('a',{...start,plan:{...plan,url}});assert.equal(result.ok,false);}
 const invalid=await s.message('a',{...start,authorization:'MediaBrowser Client="x"\r\nCookie: bad'});assert.equal(invalid.ok,false);await s.message('a',{op:'clear'});
});
test('HLS nested resources, keys and variants stay pinned and opaque',async()=>{
 const s=setup(),ack=await s.message('a',{op:'start',base:'https://server.example/root/',authorization:'MediaBrowser Client="Synthetic"',plan});assert(ack.ok);
 const text=vm.runInContext('rewrite(sessions.get("a"),"#EXTM3U\\n#EXT-X-KEY:METHOD=AES-128,URI=\\\"key.bin?api_key=discard\\\"\\nsegment.ts\\n","https://server.example/root/Videos/abc/master.m3u8")',s.context);
 assert(!text.includes('server.example'));assert(!text.includes('api_key'));assert(text.includes('URI="/bluefin-media/'));
 assert.throws(()=>vm.runInContext('rewrite(sessions.get("a"),"#EXTM3U\\nhttps://evil.example/a.ts","https://server.example/root/Videos/abc/master.m3u8")',s.context));await s.message('a',{op:'clear'});
});
test('sliding live resources stay bounded without a total-session resource deadline',async()=>{
 const s=setup(),ack=await s.message('a',{op:'start',base:'https://server.example/root/',authorization:'MediaBrowser Client="Synthetic"',plan});assert(ack.ok);
 const count=vm.runInContext('(()=>{const s=sessions.get("a");for(let n=0;n<5000;n++)resource(s,`segment${n}.ts`,"https://server.example/root/Videos/abc/master.m3u8");return s.resources.size;})()',s.context);
 assert.equal(count,2048);assert.equal((await s.get('a',ack.route)).status,200);await s.message('a',{op:'clear'});
});


test('standalone peer worker accepts only an opaque handle and no credential or URL fields',async()=>{
 const s=setup(),handle='bluefin-peer-v1:'+'a'.repeat(64);
 for(const extra of [{authorization:'secret'},{base:'https://provider.example/'},{plan:{url:'https://provider.example/audio'}},{meshHandle:'bluefin-mesh-v1:'+'b'.repeat(64)}]){
  assert.equal((await s.message('a',{op:'start-peer',handle,...extra})).ok,false);
 }
 assert.equal(s.requests.length,0);assert.equal(vm.runInContext('sessions.size',s.context),0);
 const accepted=await s.message('a',{op:'start-peer',handle});assert.equal(accepted.ok,true);
 assert.equal((await s.get('b',accepted.route)).status,403);
 await s.message('a',{op:'clear-peer',generation:accepted.generation});
});
test('standalone peer ranges use window-bound backpressure without network or account authority',async()=>{
 const s=setup(),handle='bluefin-peer-v1:'+'a'.repeat(64),messages=[];
 s.scope.clients.get=async id=>({id,url:'https://client.example/',postMessage(message,ports){
  messages.push(message);const port=ports[0];let pulled=false;
  port.onmessage=event=>{
   if(event.data.op==='cancel'){port.close();return;}
   if(event.data.op==='pull'&&!pulled){pulled=true;port.postMessage({type:'chunk',bytes:new Uint8Array([2,3,4])});}
   else if(event.data.op==='pull'){port.postMessage({type:'end'});port.close();}
  };
  port.postMessage({type:'head',status:206,headers:[['Content-Type','audio/mpeg'],['Content-Length','3'],['Content-Range','bytes 2-4/10'],['Authorization','discard']]});
 }});
 const old=await s.message('a',{op:'start-peer',handle});
 const response=await s.get('a',old.route,{headers:{Range:'bytes=2-4'}});
 assert.equal(response.status,206);assert.deepEqual([...new Uint8Array(await response.arrayBuffer())],[2,3,4]);
 assert.equal(response.headers.has('Authorization'),false);assert.equal(s.requests.length,0);
 assert.deepEqual(Object.keys(messages[0]).sort(),['handle','method','op','range']);assert.equal(messages[0].range,'bytes=2-4');
 const next=await s.message('a',{op:'start-peer',handle:'bluefin-peer-v1:'+'b'.repeat(64)});
 await s.message('a',{op:'clear-peer',generation:old.generation});
 assert.equal(vm.runInContext('sessions.get("a").generation',s.context),next.generation);
 await s.message('a',{op:'clear-peer',generation:next.generation});assert.equal((await s.get('a',next.route)).status,403);
});

test('feature-length paired VOD keeps first and last segments in the owning window',async()=>{
  const s=setup(), base='https://server.example/root/';
  const prefix='/root/Videos/abc/', params='VideoCodec=h264&SegmentContainer=ts&SegmentLength=2&AllowVideoStreamCopy=false';
  const grant=await s.message('viewer',{op:'start',base,authorization:'',meshHandle:'bluefin-mesh-v1:'+'a'.repeat(64),
    plan:{prefix,hls:true,live:false,item:{RunTimeTicks:72005000000},url:base+'videos/abc/master.m3u8?'+params}});
  assert(grant.ok);
  const session=vm.runInContext('sessions.get("viewer")',s.context);
  const variant=s.context.resource(session,'main.m3u8?'+params+'&api_key=discard',base+'videos/abc/master.m3u8');
  const list=await (await s.get('viewer',variant)).text();
  assert(list.includes('#EXTINF:2.000000,\n'+variant+'/0.ts\n'));
  assert(list.endsWith('#EXTINF:0.500000,\n'+variant+'/3600.ts\n#EXT-X-ENDLIST\n'));
  assert(!list.includes('server.example')&&!list.includes('discard'));
  assert.equal(session.resources.size,2);
  for(const index of [0,2025,3600]){
    const path=variant+'/'+index+'.ts';
    const u=new URL(s.context.fixedSegment(session,path));
    assert.equal(u.pathname,'/root/videos/abc/hls1/main/'+index+'.ts');
    assert.equal(u.searchParams.get('runtimeTicks'),String(index*20000000));
    assert.equal(u.searchParams.get('actualSegmentLengthTicks'),index===3600?'5000000':'20000000');
    assert(!u.search.includes('discard'));
    assert.equal((await s.get('other',path)).status,403);
  }
  for(const suffix of ['3601.ts','-1.ts','01.ts','0.ts?other','0.ts/extra']){
    assert.equal((await s.get('viewer',variant+'/'+suffix)).status,403);
  }
  const upstream=session.resources.get(variant);
  for(const excluded of ['AllowVideoStreamCopy=false','SegmentLength=2','SegmentContainer=ts']){
    assert.equal(s.context.fixedPlaylist(session,upstream.replace(excluded,''),variant,'GET'),undefined);
  }
  await s.message('viewer',{op:'clear'});
  assert.equal((await s.get('viewer',variant+'/0.ts')).status,403);
});

test('paired single-rendition transcodes adapt without exposing URLs or mixing levels at resume',async()=>{
  const s=setup(), base='https://server.example/root/',prefix='/root/Videos/abc/';
  const master=base+'Videos/abc/master.m3u8';
  const grant=await s.message('viewer',{op:'start',base,authorization:'',meshHandle:'bluefin-mesh-v1:'+'a'.repeat(64),
    plan:{prefix,hls:true,live:false,item:{RunTimeTicks:3600000000},url:master}});
  const session=vm.runInContext('sessions.get("viewer")',s.context);
  const info='#EXT-X-STREAM-INF:BANDWIDTH=4000000,VIDEO-RANGE=SDR,CODECS="avc1.64001E,mp4a.40.2",RESOLUTION=704x480';
  const main='main.m3u8?VideoCodec=h264&AudioCodec=aac&AudioStreamIndex=3&SubtitleStreamIndex=4&SegmentContainer=ts&SegmentLength=2&AllowVideoStreamCopy=false&AllowAudioStreamCopy=false&VideoBitrate=3808000&AudioBitrate=192000&MaxWidth=720&api_key=discard';
  const text='#EXTM3U\n'+info+'\n'+main+'\n';
  const rewrite=v=>s.context.rewrite(session,v,master);
  const manifest=rewrite(text);
  const paths=manifest.split('\n').filter(v=>v.startsWith('/'));
  assert.equal(paths.length,6);
  assert(manifest.includes(info));
  assert(!/example|discard|Bitrate=/.test(manifest));
  for (const path of paths) {
    assert((await (await s.get('viewer',path)).text()).includes(path+'/116.ts'));
    assert(Number(new URL(session.resources.get(path)).searchParams.get('MaxWidth'))<=720);
  }
  for (const [index,bitrate] of [[0,87000],[5,3808000],[0,87000]]) {
    const segment=paths[index]+'/116.ts',url=new URL(s.context.fixedSegment(session,segment));
    assert.equal(url.searchParams.get('runtimeTicks'),'2320000000');
    assert.equal(url.searchParams.get('VideoBitrate'),String(bitrate));
    assert.equal(url.searchParams.get('AudioStreamIndex'),'3');
    assert.equal(url.searchParams.get('SubtitleStreamIndex'),'4');
    assert(!url.search.includes('discard'));
    assert.equal((await s.get('other',segment)).status,403);
  }
  for(const original of [text.replace('h264','hevc'),text.replace('SDR','PQ'),
      text.replace('StreamCopy=false','StreamCopy=true'),text.replace('3808000','87000').replace('192000','48000'),
      text.replace('SegmentLength=2','SegmentLength=6'),text+'#EXT-X-MEDIA:TYPE=AUDIO\n',
      text+info+'\n'+main+'\n']){
    assert.equal(s.context.pairedVariants(session,original,master),original);
  }
  assert.throws(()=>rewrite(text.replace('main.m3u8','https://elsewhere.example/main.m3u8')));
  await s.message('viewer',{op:'clear'});
  assert.equal((await s.get('viewer',paths[0]+'/116.ts')).status,403);
});

function pairedPage(s,handler,legacyWorker=false) {
 const platform=fs.readFileSync(require('node:path').join(__dirname,'../mesh-platform.js'),'utf8');
 const begin=platform.indexOf('let meshMediaHandler;'),end=platform.indexOf('let lifecycleHandler;',begin);
 const worker={scriptURL:'https://client.example/media-worker.js'};
 let receive;
 const page=vm.createContext({URL,Headers,Response,ReadableStream,Uint8Array,ArrayBuffer,AbortController,setTimeout,clearTimeout,
  navigator:{serviceWorker:{controller:worker,addEventListener:(name,fn)=>{receive=fn;}}},
  document:{baseURI:'https://client.example/',querySelector:()=>null}});
 vm.runInContext(platform.slice(begin,end).replace('export function setMeshMediaHandler','function setMeshMediaHandler'),page);
 page.setMeshMediaHandler(handler);
 let replies=0;
 s.scope.clients.get=async id=>({id,url:'https://client.example/',postMessage(data,ports){
  ports[0].addEventListener('message',event=>{if(event.data.op==='pull')replies++;});
  if(legacyWorker===true)delete data.transferChunkLimit;
  else if(legacyWorker===65536)data.transferChunkLimit=65536;
  receive({data,source:worker,ports});
 }});
 return {page,pulls:()=>replies,active:()=>vm.runInContext('mediaStreams.size',page)};
}
function frames(lengths){
 let cursor=0,cancel=0,free=0,reads=0;
 return {head:()=>JSON.stringify({status:200,headers:[['Content-Type','video/mp4']]}),
  next:async()=>{reads++;return cursor<lengths.length?new Uint8Array(lengths[cursor++]).fill(cursor%251):null;},
  cancel:()=>{cancel++;},free:()=>{free++;},state:()=>({reads,cancel,free})};
}
async function pairedStart(s){return s.message('a',{op:'start',base:'https://server.example/root/',authorization:'',meshHandle:'bluefin-mesh-v1:'+'a'.repeat(64),plan});}
test('paired page batches wire frames without delaying the first frame or changing bytes',async()=>{
 const s=setup(),lengths=Array.from({length:34},(_,i)=>i===33?319:8192),source=frames(lengths);
 const page=pairedPage(s,async()=>source),ack=await pairedStart(s);
 const response=await s.get('a',ack.route),reader=response.body.getReader();
 const first=await reader.read();assert.equal(first.value.byteLength,8192);
 assert(source.state().reads<=33,'Read-ahead plus the consumed first frame stays bounded');
 const chunks=[first.value];for(;;){const r=await reader.read();if(r.done)break;chunks.push(r.value);}
 assert.equal(chunks.reduce((n,c)=>n+c.length,0),lengths.reduce((n,v)=>n+v,0));
 assert.deepEqual(chunks.map(c=>c.length),[8192,262144,319]);
 const all=Buffer.concat(chunks.map(c=>Buffer.from(c)));
 let offset=0;for(let i=0;i<lengths.length;i++){
   assert(all.subarray(offset,offset+lengths[i]).every(x=>x===(i+1)%251));offset+=lengths[i];
 }
 assert.equal(page.pulls(),4,'34 wire frames need four page round trips including EOF');
 assert.equal(source.state().free,1);
 await s.message('a',{op:'clear'});
});
test('WebKit forwards paired audio incrementally and cancels the owner before replacement',async()=>{
 const s=setup(),source=frames(Array(96).fill(8192));
 s.scope.navigator={userAgent:'AppleWebKit/605.1.15 Mobile'};
 let pipes=0;
 s.context.TransformStream=class extends TransformStream{constructor(){super();pipes++;}};
 const page=pairedPage(s,async()=>source);
 const start={op:'start',base:'https://server.example/root/',authorization:'',meshHandle:'bluefin-mesh-v1:'+'a'.repeat(64),
  plan:{prefix:'/root/Audio/abc/',url:'https://server.example/root/Audio/abc/stream'}};
 const ack=await s.message('a',start);
 const reader=(await s.get('a',ack.route)).body.getReader();
 assert.equal(pipes,1);
 assert.equal((await reader.read()).value.byteLength,8192);
 await new Promise(resolve=>setTimeout(resolve,10));
 assert(source.state().reads<=2,'one consumed and at most one in transit');
 await reader.cancel();
 for(let n=0;n<100&&page.active();n++)await new Promise(resolve=>setTimeout(resolve,2));
 assert.equal(source.state().free,1);
 assert.equal(page.active(),0);
 assert((await s.message('a',start)).ok);
 assert.equal((await s.get('a',ack.route)).status,403);
 await s.message('a',{op:'clear'});
});
test('cancel during read-ahead releases the reader without sending buffered media',async()=>{
 const s=setup();let unblock;
 const source=frames([8192]);const next=source.next;
 source.next=async()=>source.state().reads?new Promise(resolve=>{unblock=resolve;}):next();
 const page=pairedPage(s,async()=>source),ack=await pairedStart(s),response=await s.get('a',ack.route);
 const reader=response.body.getReader();await reader.read();
 const pending=reader.read();await new Promise(resolve=>setTimeout(resolve,10));
 await reader.cancel();
 for(let n=0;n<100&&!source.state().cancel;n++)await new Promise(resolve=>setTimeout(resolve,2));
 assert(source.state().cancel>0);
 assert.equal(page.active(),1,'Pending read retains admission');
 unblock?.(new Uint8Array(8192));await pending;
 await new Promise(resolve=>setTimeout(resolve,10));
 assert.equal(source.state().free,1);assert.equal(page.pulls(),2);
 assert.equal(page.active(),0);
 await s.message('a',{op:'clear'});
});
test('a paired frame exceeding the authenticated wire limit is still refused',async()=>{
 const s=setup(),source=frames([8193]);pairedPage(s,async()=>source);
 const ack=await pairedStart(s),response=await s.get('a',ack.route);
 await assert.rejects(()=>response.arrayBuffer());assert.equal(source.state().free,1);
 await s.message('a',{op:'clear'});
});

for(const mode of ['old-worker','audio'])test(mode+' keeps one wire frame per pull',async()=>{
 const s=setup(),source=frames([8192,8192,99]);
 const bridge=pairedPage(s,async()=>source,mode==='old-worker');
 const ack=await s.message('a',{op:'start',base:'https://server.example/root/',authorization:'',
  meshHandle:'bluefin-mesh-v1:'+'a'.repeat(64),plan:mode==='audio'?{
    prefix:'/root/Audio/abc/',url:'https://server.example/root/Audio/abc/stream.mp3'
  }:plan});
 const response=await s.get('a',ack.route),reader=response.body.getReader(),chunks=[];
 for(;;){const {done,value}=await reader.read();if(done)break;chunks.push(value.length);}
 assert.deepEqual(chunks,[8192,8192,99]);assert.equal(bridge.pulls(),4);
 assert.equal(source.state().free,1);await s.message('a',{op:'clear'});
});

test('new worker still accepts an older paired page without batch negotiation',async()=>{
 const s=setup();let pulled=0;
 s.scope.clients.get=async id=>({id,url:'https://client.example/',postMessage(message,[port]){
   assert.equal(message.transferChunkLimit,262144);
   port.onmessage=event=>{
     if(event.data.op==='cancel'){port.close();return;}
     if(pulled++===0)port.postMessage({type:'chunk',bytes:new Uint8Array([1,2,3])});
     else {port.postMessage({type:'end'});port.close();}
   };
   port.postMessage({type:'head',status:200,headers:[['Content-Type','video/mp4']]});
 }});
 const ack=await pairedStart(s),response=await s.get('a',ack.route);
 assert.deepEqual([...new Uint8Array(await response.arrayBuffer())],[1,2,3]);
 await s.message('a',{op:'clear'});
});

for(const live of [false,true])test((live?'live':'library')+' video delivers available bytes while later wire frames are stalled',async()=>{
 const s=setup();let unblock,reads=0,freed=0,canceled=0;
 const source={head:()=>JSON.stringify({status:200,headers:[['Content-Type','video/mp4']]}),
  next:async()=>++reads<=2?new Uint8Array(8192).fill(reads):new Promise(resolve=>{unblock=resolve;}),
  cancel:()=>{canceled++;unblock?.(null);},free:()=>{freed++;}};
 pairedPage(s,async()=>source);
 const ack=await s.message('a',{op:'start',base:'https://server.example/root/',authorization:'',meshHandle:'bluefin-mesh-v1:'+'a'.repeat(64),plan:{...plan,live}}),response=await s.get('a',ack.route),reader=response.body.getReader();
 let deadline;
 try {
   assert.equal((await reader.read()).value[0],1);
   const second=await Promise.race([reader.read(),new Promise((_,reject)=>{
     deadline=setTimeout(()=>reject(Error('Available frame waited for future network data')),100);
   })]);
   assert.equal(second.value.length,8192);assert.equal(second.value[0],2);
   assert.equal(reads,3,'Only one wire read may be pending');
 } finally {
   clearTimeout(deadline);await reader.cancel();
   await new Promise(resolve=>setTimeout(resolve,5));await s.message('a',{op:'clear'});
 }
 assert.equal(freed,1);assert(canceled>0);
});

test('paired video read-ahead stops at 256 KiB until the decoder consumes bytes',async()=>{
 const s=setup(),source=frames(Array(256).fill(8192));
 const bridge=pairedPage(s,async()=>source),ack=await pairedStart(s);
 const response=await s.get('a',ack.route),reader=response.body.getReader();
 try {
   await new Promise(resolve=>setTimeout(resolve,5));
   assert.equal(source.state().reads,32,'A paused decoder can buffer at most 256 KiB');
   assert.equal(bridge.pulls(),0,'Read-ahead does not request extra decoder pulls');
   const first=await reader.read();assert.equal(first.value.length,8192);
   await new Promise(resolve=>setTimeout(resolve,5));
   assert.equal(source.state().reads,33,'Read-ahead replenishes only consumed bytes');
   const second=await reader.read();assert.equal(second.value.length,262144);
   await new Promise(resolve=>setTimeout(resolve,5));
   assert.equal(source.state().reads,65,'One decoder pull can transfer 32 buffered frames');
 } finally {
   await reader.cancel();await new Promise(resolve=>setTimeout(resolve,5));
   await s.message('a',{op:'clear'});
 }
 assert.equal(source.state().free,1);
});

test('paired HEAD requests do not read or buffer a response body',async()=>{
 const s=setup(),source=frames([8192]);pairedPage(s,async()=>source);
 const ack=await pairedStart(s),response=await s.get('a',ack.route,{method:'HEAD'});
 assert.equal(response.status,200);assert.equal(response.body,null);
 await new Promise(resolve=>setTimeout(resolve,5));assert.equal(source.state().reads,0);
 assert.equal(source.state().free,1);await s.message('a',{op:'clear'});
});

for(const live of [false,true])test((live?'live':'library')+' video batches a buffered segment with bounded page round trips',async()=>{
 const s=setup(),source=frames(Array(128).fill(8192));
 const bridge=pairedPage(s,async()=>source);
 const ack=await s.message('a',{op:'start',base:'https://server.example/root/',authorization:'',meshHandle:'bluefin-mesh-v1:'+'a'.repeat(64),plan:{...plan,live}});
 const response=await s.get('a',ack.route);
 const bytes=new Uint8Array(await response.arrayBuffer());
 assert.equal(bytes.length,1048576);
 for(let i=0;i<128;i++)assert(bytes.subarray(i*8192,(i+1)*8192).every(x=>x===(i+1)%251));
 assert.equal(bridge.pulls(),6,'First frame, four buffered batches and EOF');
 assert.equal(source.state().free,1);await s.message('a',{op:'clear'});
});
test('updated page honors the previous worker 64 KiB batch limit',async()=>{
 const s=setup(),source=frames(Array(33).fill(8192));
 pairedPage(s,async()=>source,65536);
 const ack=await pairedStart(s),response=await s.get('a',ack.route),reader=response.body.getReader(),sizes=[];
 for(;;){const {done,value}=await reader.read();if(done)break;sizes.push(value.length);}
 assert.deepEqual(sizes,[8192,65536,65536,65536,65536]);
 assert.equal(source.state().free,1);await s.message('a',{op:'clear'});
});

test('tiny frames cannot exhaust the batch descriptor budget',async()=>{
 const s=setup(),source=frames(Array(1024).fill(1));
 pairedPage(s,async()=>source);
 const ack=await pairedStart(s),response=await s.get('a',ack.route);
 await new Promise(resolve=>setTimeout(resolve,10));
 assert.equal(source.state().reads,32);
 await response.body.cancel();
 await s.message('a',{op:'clear'});
});
test('a frame view never transfers adjacent payload bytes',async()=>{
 const s=setup(),source=frames([]),slab=new Uint8Array([22,33,44]);
 let done=false;
 source.next=async()=>done?null:(done=true,slab.subarray(1,2));
 pairedPage(s,async()=>source);
 const ack=await pairedStart(s),response=await s.get('a',ack.route);
 const reader=response.body.getReader(),chunk=(await reader.read()).value;
 assert.deepEqual([...chunk],[33]);assert.equal(chunk.buffer.byteLength,1);
 assert.deepEqual([...slab],[22,33,44]);assert((await reader.read()).done);
 await s.message('a',{op:'clear'});
});

test('a paired progressive seek can outlive the ordinary header timeout, and cancellation still wins',async()=>{
 const s=setup(),ack=await pairedStart(s),timers=[];
 const setTimer=s.context.setTimeout;
 s.context.setTimeout=(fn,ms)=>{timers.push(ms);return setTimer(fn,ms);};
 pairedPage(s,async()=>frames([8]));
 for(const [range,budget] of [['bytes=0-',10000],['bytes=32768-',25000]]){
   timers.length=0;
   const response=await s.get('a',ack.route,{headers:{Range:range}});
   assert.equal(timers[0],budget);
   await response.arrayBuffer();
 }
 const cancel=new AbortController();
 let opened;
 const entered=new Promise(resolve=>{opened=resolve;});
 let finish;
 const stream=frames([16]);
 pairedPage(s,async()=>{opened();await new Promise(resolve=>{finish=resolve;});return stream;});
 const response=s.get('a',ack.route,{headers:{Range:'bytes=999-'},signal:cancel.signal});
 await entered;cancel.abort();
 assert.equal((await response).status,502);
 finish();
 for(let i=0;i<100&&!stream.state().free;i++)await new Promise(resolve=>setTimeout(resolve,2));
 assert.equal(stream.state().free,1);
 await s.message('a',{op:'clear'});
});

test('an already aborted request never opens a paired stream',async()=>{
 const s=setup(),ack=await pairedStart(s),cancel=new AbortController();
 let opened=0;
 pairedPage(s,async()=>{opened++;return frames([8192,8192,8192]);});
 cancel.abort();
 const response=await s.get('a',ack.route,{signal:cancel.signal});
 const bytes=await response.arrayBuffer();
 await s.message('a',{op:'clear'});
 assert.deepEqual([response.status,bytes.byteLength,opened],[502,0,0]);
});

test('clearing a pending open aborts the source and keeps its slot until cleanup settles',async()=>{
 const s=setup(),pending=[];
 let entered;
 const {page,active}=pairedPage(s,(_handle,_method,_url,_range,signal)=>new Promise((resolve,reject)=>{
   pending.push({signal,release:()=>reject(Error('Canceled'))});
   entered();
 }));
 try {
   for(let i=0;i<9;i++) {
     const ack=await pairedStart(s);
     const start=new Promise(resolve=>{entered=resolve;});
     const response=s.get('a',ack.route);
     // Either an open entered the handler or admission refused it.
     await Promise.race([start,response]);
     await s.message('a',{op:'clear'});
     assert.equal((await response).status,502);
     await new Promise(resolve=>setImmediate(resolve));
   }
   assert.equal(pending.length,4);
   for(let i=0;i<100 && !pending.every(op=>op.signal?.aborted);i++)await new Promise(resolve=>setTimeout(resolve,2));
   assert(pending.every(op=>op.signal?.aborted));
   assert.equal(active(),4);
 } finally {
   for(const op of pending)op.release();
 }
 for(let i=0;i<100 && active();i++)await new Promise(resolve=>setTimeout(resolve,2));
 assert.equal(active(),0);
 const ack=await pairedStart(s);
 page.setMeshMediaHandler(async()=>frames([9]));
 assert.equal((await (await s.get('a',ack.route)).arrayBuffer()).byteLength,9);
 await s.message('a',{op:'clear'});
});

test('aborting an unread response releases its worker slot without another pull',async()=>{
 const s=setup(),ack=await pairedStart(s),source=frames([8]);
 pairedPage(s,async()=>source);
 const cancel=new AbortController();
 const response=await s.get('a',ack.route,{signal:cancel.signal});
 try {
   assert.equal(response.status,200);
   cancel.abort();
   for(let i=0;i<100&&!source.state().free;i++)await new Promise(resolve=>setTimeout(resolve,2));
   assert.equal(source.state().free,1);
   assert.equal(vm.runInContext('sessions.get("a").active.size',s.context),0);
   await assert.rejects(()=>response.arrayBuffer());
 } finally {
   await s.message('a',{op:'clear'});
 }
});
