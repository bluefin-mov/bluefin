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
