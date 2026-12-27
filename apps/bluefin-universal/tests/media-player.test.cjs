// Runs the actual platform binding with controlled worker acknowledgements.
// DOM/worker stubs observe admission and retirement, not browser decoding.
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const vm=require('node:vm');

function setup({holdReady=false,holdStart=false,foreignWorker=false}={}){
  const pending=[],messages=[],plays=[],listeners=new Set();
  const video={src:'',paused:true,currentTime:0,duration:60,
    pause(){this.paused=true;},removeAttribute(){this.src='';},load(){},
    querySelectorAll(){return [];},canPlayType(){return 'probably';},
    play(){plays.push(this.src);this.paused=false;return Promise.resolve();}};
  const label={textContent:''};
  let generation=0;
  const baseURI='https://server.example/mount/web/bluefin/';
  const worker={scriptURL:new URL('media-worker.js',baseURI).href,postMessage(message,[port]){
    messages.push(message.op);
    const reply=()=>port.postMessage({ok:true,generation:++generation,route:`/media/${generation}`,cleared:true});
    if(message.op==='start'&&holdStart){holdStart=false;pending.push(reply);}else reply();
  }};
  class Channel{
    constructor(){this.port1={close(){}};this.port2={postMessage:data=>queueMicrotask(()=>this.port1.onmessage?.({data})),close(){}};}
  }
  const foreignMessages=[];
  const serviceWorker={
    controller:foreignWorker?{scriptURL:'https://server.example/media-worker.js',
      postMessage:message=>foreignMessages.push(message)}:holdReady?null:worker,
    addEventListener(_event,listener){listeners.add(listener);},
    removeEventListener(_event,listener){listeners.delete(listener);},
  };
  const context=vm.createContext({document:{baseURI,querySelector:id=>id==='#media'?video:label},
    navigator:{serviceWorker},MessageChannel:Channel,URL,
    setTimeout:(fn,ms)=>setTimeout(fn,ms===5000?50:ms),clearTimeout,
    setInterval:()=>1,clearInterval:()=>{},addEventListener:()=>{},queueMicrotask});
  const source=fs.readFileSync(path.join(__dirname,'../web-player.js'),'utf8');
  vm.runInContext(source.replace(/\bexport /g,'')+'\nglobalThis.binding={startMedia,stopMedia,interruptMedia,sampleMedia,controlMedia};',context);
  const start=()=>context.binding.startMedia('https://server.example/', 'MediaBrowser Client="Synthetic"',
    JSON.stringify({selection:{position:0},offset:0,hls:false}),false);
  const ready=()=>{serviceWorker.controller=worker;for(const listener of listeners)listener();};
  return {binding:context.binding,start,ready,pending,messages,plays,video,listeners,foreignMessages,context,label};
}
async function until(check){for(let n=0;n<100;n++){if(check())return;await new Promise(setImmediate);}assert.fail('controlled worker operation was not reached');}
function outcome(promise){return promise.then(()=>({ok:true}),error=>({ok:false,error}));}

test('interrupt during registration never admits delayed media',async()=>{
  const s=setup({holdStart:true}),result=outcome(s.start());
  await until(()=>s.pending.length===1);
  s.binding.interruptMedia();s.pending.shift()();
  const done=await result;await s.binding.stopMedia();
  assert.equal(s.plays.length,0);assert.equal(done.ok,false);assert.equal(s.video.src,'');
});
test('stop while waiting for worker activation prevents registration',async()=>{
  const s=setup({holdReady:true}),result=outcome(s.start());
  await until(()=>s.listeners.size===1);
  const stopped=s.binding.stopMedia();s.ready();
  const done=await result;await stopped;await s.binding.stopMedia();
  assert.equal(s.plays.length,0);assert.equal(done.ok,false);assert(!s.messages.includes('start'));
});
test('a different controller never receives authorization and activation times out',async()=>{
  const s=setup({foreignWorker:true});
  await assert.rejects(s.start(),/Close all Bluefin tabs and windows/);
  assert.equal(s.listeners.size,0);
  assert.deepEqual(s.foreignMessages,[]);
  assert.equal(s.plays.length,0);
  s.ready();
  await s.start();
  assert.equal(s.plays.length,1);
  await s.binding.stopMedia();
});
test('allowed media starts and acknowledged stop clears local output',async()=>{
  const s=setup();await s.start();
  assert.equal(s.label.textContent,'');
  assert.equal(s.plays.length,1);assert(s.video.src.startsWith('/media/'));assert.equal(s.video.paused,false);
  await s.binding.stopMedia();assert.equal(s.video.src,'');assert.equal(s.video.paused,true);
  assert.equal(s.label.textContent,'');
});
test('cold HLS import keeps its claimed owner and requests the resume segment first',async()=>{
  const s=setup(), loaded=[];
  s.video.canPlayType=()=>'';
  s.context.bluefinLoadHls=async()=>{
    s.context.Hls=class {
      static isSupported(){return true;}
      static Events={FRAG_CHANGED:'changed',ERROR:'error'};
      constructor(settings){assert.equal(settings.startPosition,34);}
      on(){} loadSource(src){loaded.push(src);} attachMedia(v){assert.equal(v,s.video);} destroy(){}
    };
  };
  const plan=JSON.stringify({hls:true,selection:{position:34},offset:0});
  const owner=await s.binding.startMedia('https://server.example/','',plan,false);
  assert.equal(loaded.length,1);assert.equal(s.plays.length,1);
  assert.equal(s.video.__bluefinOutputOwner,owner);
  await s.binding.stopMedia(owner);
});
test('closing during a lazy import never starts playback or reports a stale failure',async()=>{
  const s=setup(), feedback=[];
  s.video.__bluefinTransfer={feedback:kind=>feedback.push(kind)};
  s.video.canPlayType=()=>'';
  let release;
  s.context.bluefinLoadHls=()=>new Promise(resolve=>{release=resolve;});
  const attempt=outcome(s.binding.startMedia('https://server.example/','',JSON.stringify({hls:true,selection:{position:0},offset:0}),false));
  await until(()=>release);
  const stopped=s.binding.stopMedia();
  release();
  assert.equal((await attempt).ok,false);
  await stopped;
  assert.deepEqual(s.plays,[]);
  assert(!feedback.includes('failed'));
  assert.equal(s.label.textContent,'');
});
test('quality follows the playing HLS fragment, not the next download or an old owner',async()=>{
  const s=setup(),events={};
  s.video.canPlayType=()=>'';
  s.context.Hls=class {
    static isSupported(){return true;}
    static Events={FRAG_CHANGED:'changed',ERROR:'error'};
    levels=[{videoCodec:'hvc1',audioCodec:'opus',bitrate:8000000},{videoCodec:'avc1'},
      {videoCodec:'vp09',audioCodec:'opus',audioGroupIds:['separate']}];
    currentLevel=1;
    on(name,listener){events[name]=listener;}
    loadSource(){} attachMedia(){} destroy(){}
  };
  const owner=await s.binding.startMedia('https://server.example/','',JSON.stringify({selection:{position:0},offset:0,hls:true}),false);
  const quality=()=>JSON.parse(s.binding.sampleMedia(owner)).quality;
  assert.equal(quality(),undefined);
  events.changed(null,{frag:{type:'main',level:0,stats:{loaded:500000},duration:2}});
  assert.deepEqual(quality(),{videoCodec:'hvc1',audioCodec:'opus',bitrate:2000000});
  events.changed(null,{frag:{type:'main',level:1,stats:{loaded:500000},duration:0}});
  assert.deepEqual(quality(),{videoCodec:'avc1',audioCodec:''});
  events.changed(null,{frag:{type:'main',level:2,stats:{loaded:500000},duration:2}});
  assert.deepEqual(quality(),{videoCodec:'vp09',audioCodec:''});
  const next=await s.start();
  events.changed(null,{frag:{type:'main',level:0,stats:{loaded:100000},duration:2}});
  assert.equal(quality(),undefined);
  assert.equal(JSON.parse(s.binding.sampleMedia(next)).quality,undefined);
  await s.binding.stopMedia(next);
});
test('replacement cannot publish an old registration or clear the new player',async()=>{
  const s=setup({holdStart:true}),old=outcome(s.start());
  await until(()=>s.pending.length===1);
  const next=outcome(s.start());s.pending.shift()();
  const oldResult=await old,nextResult=await next;
  const active=s.video.src;await s.binding.stopMedia();
  assert.equal(oldResult.ok,false);assert.equal(nextResult.ok,true);
  assert.deepEqual(s.plays,[active]);assert(active.startsWith('/media/'));
});

test('a throwing HLS decoder cannot block local stop or worker retirement',async()=>{
 const s=setup();await s.start();vm.runInContext('current.hls={destroy(){throw Error("decoder failure")}}',s.context);
 s.binding.interruptMedia();await s.binding.stopMedia();
 assert.equal(s.video.src,'');assert.equal(s.video.paused,true);assert(s.messages.includes('clear'));
});

test('an old owner cannot clear, sample or control a successor after acknowledged retirement',async()=>{
 const s=setup(),owner=await s.start();await s.binding.stopMedia(owner);
 const nativeOwner={generation:1};s.video.__bluefinOutputOwner=nativeOwner;s.video.src='blob:private-local';s.video.currentTime=37;s.video.paused=false;
 const messages=s.messages.length;await s.binding.stopMedia(owner);
 assert.equal(s.video.src,'blob:private-local');assert.equal(s.video.paused,false);assert.equal(s.messages.length,messages);
 const sample=JSON.parse(s.binding.sampleMedia(owner));assert.equal(sample.loaded,false);assert.equal(sample.position,0);
 assert.throws(()=>s.binding.controlMedia(owner,'pause',1),/no longer owns/);
 assert.equal(s.video.paused,false);
});
test('a delayed media registration cannot overwrite a new output owner',async()=>{
 const s=setup({holdStart:true}),attempt=outcome(s.start());await until(()=>s.pending.length===1);
 s.video.__bluefinOutputOwner={generation:7};s.video.src='blob:local-successor';s.video.paused=false;
 s.pending.shift()();const result=await attempt;
 assert.equal(result.ok,false);assert.equal(s.plays.length,0);assert.equal(s.video.src,'blob:local-successor');assert.equal(s.video.paused,false);
});
test('global cancellation with no mesh owner leaves an unrelated output source intact',async()=>{
 const s=setup();s.video.__bluefinOutputOwner={generation:8};s.video.src='blob:ordinary-player';s.video.paused=false;
 s.binding.interruptMedia();await s.binding.stopMedia();
 assert.equal(s.video.src,'blob:ordinary-player');assert.equal(s.video.paused,false);
});

test('paired VOD uses page-owned HLS with Managed Media Source and retains native fallback',async()=>{
  const s=setup(), attached=[];
  s.context.ManagedMediaSource={isTypeSupported:()=>true};
  s.video.disableRemotePlayback=false;
  s.context.Hls=class {
    static isSupported(){return true;}
    static Events={FRAG_CHANGED:'changed',ERROR:'error'};
    on(){} loadSource(){} destroy(){}
    attachMedia(v){attached.push(v);v.disableRemotePlayback=true;}
  };
  const start=()=>s.binding.startMedia('https://server.example/','',
    JSON.stringify({hls:true,live:false,selection:{position:0},offset:0}),false,'bluefin-mesh-v1:'+'a'.repeat(64));
  const first=await start();
  assert.deepEqual(attached,[s.video]);
  await s.binding.stopMedia(first);
  assert.equal(s.video.disableRemotePlayback,false);
  delete s.context.Hls;
  s.context.bluefinLoadHls=async()=>{throw Error('unavailable')};
  const next=await start();
  assert.match(s.video.src,/^\/media\//);
  await s.binding.stopMedia(next);
});

function recoveringPlayer(paired=false){
  const s=setup(),actions=[],callbacks={},timers={};
  s.context.setInterval=(f,ms)=>{timers[ms]=f;return ms;};
  s.context.clearInterval=id=>delete timers[id];
  s.video.canPlayType=()=>'';
  s.context.Hls=class {
    static isSupported(){return true;}
    static Events={ERROR:'error',FRAG_CHANGED:'change'};
    levels=[{}];
    on(name,f){callbacks[name]=f;}
    attachMedia(){} destroy(){} loadSource(){}
    recoverMediaError(){actions.push('repair');}
    startLoad(position){actions.push(position);}
  };
  const start=()=>s.binding.startMedia('https://server.example/','',
    JSON.stringify({hls:true,selection:{position:3},offset:0}),false, paired ? "bluefin-mesh-v1:"+"a".repeat(64) : null);
  return {...s,start,actions,timers,fatal:(type,code)=>callbacks.error(null,{type,fatal:true,response:{code}})};
}

test('recover at the current position once and ignore retired HLS callbacks',async()=>{
  const s=recoveringPlayer(),owner=await s.start();
  s.video.onloadedmetadata();s.video.currentTime=18;
  s.fatal('networkError',503);s.fatal('mediaError');
  s.video.onloadedmetadata();
  assert.equal(s.video.currentTime,18);
  assert.deepEqual(s.actions,[18,'repair']);
  assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,false);
  s.fatal('mediaError');
  assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,true);
  await s.binding.stopMedia(owner);
  assert.equal(s.timers[1000],undefined);
  s.fatal('networkError',503);
  assert.deepEqual(s.actions,[18,'repair']);
});

test('never retry denied HLS access or nudge a paused or seeking player',async()=>{
  const s=recoveringPlayer(),owner=await s.start();
  s.video.readyState=2;s.video.paused=true;
  const wait=()=>{for(let i=0;i<15;i++)s.timers[1000]();};
  wait();s.video.paused=false;s.video.seeking=true;wait();
  assert.deepEqual(s.actions,[]);
  s.fatal('networkError',403);
  assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,true);
  assert.deepEqual(s.actions,[]);
  await s.binding.stopMedia(owner);
  const next=await s.start();
  s.video.seeking=false;wait();
  assert.equal(s.actions.length,1);
  wait();
  assert.equal(JSON.parse(s.binding.sampleMedia(next)).failed,true);
  await s.binding.stopMedia(next);
});

test('native resume opens at its relative position and a pending manual seek wins',async()=>{
  const s=setup();
  s.video.readyState=0;
  let atPlay;
  s.video.play=async()=>{atPlay=s.video.currentTime;};
  const owner=await s.binding.startMedia('https://server.example/','',
    JSON.stringify({selection:{position:38},offset:8,hls:false}),false);
  assert.equal(atPlay,30);
  s.binding.controlMedia(owner,'seek',9);
  s.video.currentTime=0;
  s.video.onloadedmetadata();
  assert.equal(s.video.currentTime,9);
  await s.binding.stopMedia(owner);
});

test('a growing download or contiguous buffer does not spend the HLS retry',async()=>{
  const s=recoveringPlayer();
  s.video.__bluefinTransfer={bytes:0};
  let end=3.5;
  s.video.buffered={length:1,start:()=>0,end:()=>end};
  const owner=await s.start();
  s.video.onloadedmetadata();
  s.video.readyState=2;
  for(let i=0;i<30;i++){end+=0.1;s.timers[1000]();}
  for(let i=0;i<30;i++){s.video.__bluefinTransfer.bytes+=100;s.timers[1000]();}
  assert.deepEqual(s.actions,[]);
  s.binding.controlMedia(owner,'seek',0);
  s.fatal('networkError',503);
  assert.deepEqual(s.actions,[0]);
  await s.binding.stopMedia(owner);
});


test('sustained playback replenishes recovery for later independent interruptions',async()=>{
  const s=recoveringPlayer(),owner=await s.start();
  s.video.onloadedmetadata();
  s.fatal('networkError',503);s.fatal('mediaError');
  assert.deepEqual(s.actions,[3,'repair']);
  s.video.readyState=4;
  for(let i=0;i<30;i++){s.video.currentTime+=1;s.timers[1000]();}
  s.fatal('networkError',503);s.fatal('mediaError');
  assert.deepEqual(s.actions,[3,'repair',33,'repair']);
  assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,false);
  // The second failure in this same interruption is still terminal.
  s.fatal('networkError',503);
  assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,true);
  await s.binding.stopMedia(owner);
});

test('pause, seeks and a stationary decoder never replenish recovery',async()=>{
  for(const mode of ['paused','seeking','stationary','jump']){
    const s=recoveringPlayer(),owner=await s.start();
    s.video.onloadedmetadata();s.fatal('networkError',503);
    s.video.readyState=4;
    for(let i=0;i<40;i++){
      s.video.paused=mode==='paused';s.video.seeking=mode==='seeking';
      if(mode!=='stationary')s.video.currentTime+=mode==='jump'?20:1;
      s.timers[1000]();
    }
    s.fatal('networkError',503);
    assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,true,mode);
    assert.deepEqual(s.actions,[3],mode);
    await s.binding.stopMedia(owner);
  }
});


test('recovery needs continuous playback and still refuses denied access after recovery',async()=>{
  const s=recoveringPlayer(),owner=await s.start();
  s.video.onloadedmetadata();s.fatal('networkError',503);
  s.video.readyState=4;
  const advance=n=>{for(let i=0;i<n;i++){s.video.currentTime+=1;s.timers[1000]();}};
  advance(20);s.video.paused=true;s.timers[1000]();s.video.paused=false;advance(20);
  s.fatal('networkError',503);
  assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,true);
  assert.deepEqual(s.actions,[3]);
  await s.binding.stopMedia(owner);
  const next=await s.start();s.video.onloadedmetadata();s.fatal('networkError',503);
  advance(30);s.fatal('networkError',403);
  assert.equal(JSON.parse(s.binding.sampleMedia(next)).failed,true);
  assert.deepEqual(s.actions,[3,3]);
  await s.binding.stopMedia(next);
});

test('a paired initial seek has a deadline even with trickling bytes, but pause and healthy playback do not',async()=>{
  const s=recoveringPlayer(true),owner=await s.start();
  s.video.__bluefinTransfer={bytes:0};
  s.video.readyState=0;s.video.seeking=true;
  function tick(seconds){for(let i=0;i<seconds;i++){s.video.__bluefinTransfer.bytes++;s.timers[1000]();}}
  s.video.paused=true;tick(30);
  s.video.paused=false;tick(11);
  assert.deepEqual(s.actions,[]);
  tick(1);assert.deepEqual(s.actions,[3]);
  tick(12);assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,true);
  const next=await s.start();
  s.video.readyState=4;s.video.seeking=false;tick(1);
  s.video.readyState=2;tick(25);
  assert.equal(JSON.parse(s.binding.sampleMedia(next)).failed,false);
  assert.deepEqual(s.actions,[3]);
  await s.binding.stopMedia(next);
});

// Safari's media subsystem can request native HLS outside the controlled
// document. A paired live stream needs the same page-owned requests as VOD.
test('paired live HLS keeps segment requests in the page and recovers at the live edge',async()=>{
  const s=setup(),events={},actions=[],settings=[];
  s.context.ManagedMediaSource={isTypeSupported:()=>true};
  s.video.disableRemotePlayback=false;
  s.context.Hls=class {
    static isSupported(){return true;}
    static Events={FRAG_CHANGED:'changed',ERROR:'error'};
    levels=[{}];
    constructor(config){settings.push(config);}
    on(name,listener){events[name]=listener;}
    loadSource(){} destroy(){}
    attachMedia(video){actions.push('attach');video.disableRemotePlayback=true;}
    startLoad(position){actions.push(position);}
  };
  const owner=await s.binding.startMedia('https://server.example/','',
    JSON.stringify({hls:true,live:true,selection:{position:400},offset:0}),false,
    'bluefin-mesh-v1:'+'a'.repeat(64));
  assert.deepEqual(actions,['attach']);
  assert.equal(settings[0].startPosition,-1);
  assert.equal(settings[0].startLevel,undefined);
  s.video.currentTime=450;
  events.error(null,{type:'networkError',fatal:true,response:{code:503}});
  assert.deepEqual(actions,['attach',-1]);
  assert.equal(JSON.parse(s.binding.sampleMedia(owner)).failed,false);
  await s.binding.stopMedia(owner);
  assert.equal(s.video.disableRemotePlayback,false);
  events.error(null,{type:'networkError',fatal:true,response:{code:503}});
  assert.deepEqual(actions,['attach',-1]);
});

test('paired live HLS retains native playback on devices without MSE support',async()=>{
  const s=setup();
  s.context.ManagedMediaSource={isTypeSupported:()=>true};
  s.context.bluefinLoadHls=async()=>{s.context.Hls={isSupported:()=>false};};
  const owner=await s.binding.startMedia('https://server.example/','',
    JSON.stringify({hls:true,live:true,selection:{position:0},offset:0}),false,
    'bluefin-mesh-v1:'+'a'.repeat(64));
  assert.match(s.video.src,/^\/media\//);
  assert.equal(s.plays.length,1);
  await s.binding.stopMedia(owner);
});

test('paired HLS uses only a current route estimate and respects device limits',async()=>{
  const s=setup(),settings=[];s.context.bluefinCanLoadHls=()=>true;
  s.context.Hls=class {
    static isSupported(){return true;}
    static Events={FRAG_CHANGED:'changed',ERROR:'error'};
    constructor(config){settings.push(config);}
    on(){} loadSource(){} attachMedia(){} destroy(){}
  };
  for(const [budget,device,expected,level] of [
    [undefined,{},200000,0],[12000000,{},12000000,undefined],
    [12000000,{abrEwmaDefaultEstimate:360000,startLevel:0},360000,0],
    [Infinity,{},200000,0]
  ]){
    s.context.bluefinStreamOptions=()=>device;
    const owner=await s.binding.startMedia('https://server.example/','',
      JSON.stringify({hls:true,live:false,selection:{position:35},offset:0}),false,
      'bluefin-mesh-v1:'+'a'.repeat(64),budget);
    const options=settings.at(-1);
    assert.equal(options.startPosition,35);
    assert.equal(options.abrEwmaDefaultEstimate,expected);
    assert.equal(options.startLevel,level);
    await s.binding.stopMedia(owner);
  }
});
