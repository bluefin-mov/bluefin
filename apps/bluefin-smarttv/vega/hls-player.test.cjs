'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),vm=require('node:vm');
const {stripTypeScriptTypes}=require('node:module');
const supported=typeof stripTypeScriptTypes==='function';
const root='http://127.0.0.1:43210/'+'a'.repeat(64)+'/Bluefin/TV/v1/media/'+'b'.repeat(64)+'/0';
const tick=()=>new Promise(setImmediate);
function fixture({parse=true,live=false,response,startPosition}={}){
  const timers=new Map(),errors=[],actions=[];let player,serial=0;
  class MediaSource {addSourceBuffer(){return {appendBuffer(){}};}}
  class Hls {
    static Events={ERROR:'error',MANIFEST_PARSED:'parsed'};
    constructor(config){this.config=config;this.handlers=new Map();this.latestLevelDetails={live};player=this;}
    on(event,callback){this.handlers.set(event,callback);}
    emit(event,value){this.handlers.get(event)?.(event,value);}
    attachMedia(media){this.media=media;}
    loadSource(url){actions.push(['source',url]);if(parse)this.emit('parsed');}
    startLoad(...args){actions.push(['retry',...args]);}
    recoverMediaError(){actions.push(['recover']);}
    destroy(){actions.push(['destroy']);}
  }
  const media={src:'',currentTime:362.55,paused:true,play(){actions.push(['play']);this.paused=false;},pause(){actions.push(['pause']);this.paused=true;}};
  const resource=(base,candidate)=>{if(base!==candidate&&!candidate.startsWith(base.slice(0,-1)))throw Error('Different grant');return candidate;};
  const context=vm.createContext({MediaSource,SourceBufferImpl:class {},VideoPlayer:class {},
    grantResource:resource,publicResource:resource,publicLibraryResource:resource,URL,Uint8Array,ArrayBuffer,AbortController,Number,Error,
    fetch:async()=>response||{ok:true,status:200,url:'',redirected:false,headers:new Map(),text:async()=>'#EXTM3U\n',arrayBuffer:async()=>new ArrayBuffer(8)},
    performance:{now:()=>1},setTimeout(callback){const id=++serial;timers.set(id,callback);return id;},clearTimeout(id){timers.delete(id);},
    require(name){assert.equal(name,'hls.js/dist/hls.light');return Hls;}});
  const source=stripTypeScriptTypes(fs.readFileSync(__dirname+'/HlsPlayer.ts','utf8'))
    .replace(/^import .*;\s*$/gm,'').replace(/^export /gm,'');
  vm.runInContext(source+'\nglobalThis.adaptive=createAdaptive;',context);
  const adaptive=context.adaptive(media,()=>errors.push('failed'),undefined,startPosition);
  return {adaptive,media,errors,actions,timers,get player(){return player;},async open(){await adaptive.load(root);}};
}

test('Vega keeps the captured VOD position and manual pause through one network and decoder recovery',{skip:!supported},async()=>{
  const f=fixture();await f.open();
  f.player.emit('error',{fatal:true,type:'networkError',response:{code:503}});
  f.player.emit('error',{fatal:true,type:'mediaError'});
  assert.deepEqual(f.actions,[['source',root],['retry',362.55],['recover']]);
  assert.equal(f.media.currentTime,362.55);assert.equal(f.media.paused,true);assert.deepEqual(f.errors,[]);
  f.player.emit('error',{fatal:true,type:'mediaError'});
  f.player.emit('error',{fatal:true,type:'networkError',response:{code:503}});
  assert.deepEqual(f.errors,['failed']);assert.equal(f.actions.filter(x=>x[0]==='retry').length,1);
  await f.adaptive.destroy();
});
test('Vega live recovery lets HLS choose its edge without forcing a VOD seek',{skip:!supported},async()=>{
  const f=fixture({live:true});await f.open();
  f.player.emit('error',{fatal:true,type:'networkError',details:'fragLoadTimeOut'});
  assert.deepEqual(f.actions,[['source',root],['retry']]);assert.equal(f.media.currentTime,362.55);
  await f.adaptive.destroy();
});
test('Vega never retries denial, malformed media, an unprepared stream or a disposed decoder',{skip:!supported},async()=>{
  for(const status of [400,401,403,404]){
    const f=fixture();await f.open();f.player.emit('error',{fatal:true,type:'networkError',response:{code:status}});
    assert.deepEqual(f.errors,['failed']);assert.equal(f.actions.length,1);await f.adaptive.destroy();
  }
  const pending=fixture({parse:false}),load=pending.adaptive.load(root);
  pending.player.emit('error',{fatal:true,type:'networkError',response:{code:503}});
  await assert.rejects(load,/HLS failed/);assert.equal(pending.actions.length,1);await pending.adaptive.destroy();
  const closed=fixture();await closed.open();await closed.adaptive.destroy();
  closed.player.emit('error',{fatal:true,type:'mediaError'});assert.deepEqual(closed.errors,[]);
  assert.deepEqual(closed.actions,[['source',root],['destroy']]);
});
test('Vega loader retains HTTP denial and service failure codes for the recovery decision',{skip:!supported},async()=>{
  for(const status of [403,503]){
    const f=fixture({response:{ok:false,status,url:'',redirected:false}});await f.open();
    const events=[];const loader=new f.player.config.loader();
    loader.load({url:root,responseType:'text'},{},{onError:error=>events.push(error.code),onTimeout:()=>events.push('timeout')});
    await tick();assert.deepEqual(events,[status]);assert.equal(f.timers.size,0);await f.adaptive.destroy();
  }
});
test('Vega recovery failure is terminal once and cannot replace the active source',{skip:!supported},async()=>{
  const f=fixture();await f.open();f.player.startLoad=()=>{throw Error('Decoder gone');};
  f.player.emit('error',{fatal:true,type:'networkError',response:{code:502}});
  f.player.emit('error',{fatal:true,type:'mediaError'});assert.deepEqual(f.errors,['failed']);
  await assert.rejects(f.adaptive.load(root),/already been opened/);await f.adaptive.destroy();
});

test('Vega provides VOD initial position before source loading and leaves live at the manifest default',{skip:!supported},async()=>{
  for(const startPosition of [0,362.55,undefined]){
    const f=fixture({startPosition});await f.open();
    assert.equal(f.player.config.startPosition,startPosition===undefined?-1:startPosition);
    assert.equal(f.actions.filter(x=>x[0]==='retry').length,0);
    await f.adaptive.destroy();
  }
  for(const startPosition of [-1,NaN,Infinity,604801])assert.throws(()=>fixture({startPosition}),/Invalid video start/);
});

test('Vega keeps measured automatic bitrate selection and bounded TV buffers',{skip:!supported},async()=>{
  const f=fixture();await f.open();const c=f.player.config;
  assert.equal(c.startLevel,-1);assert.equal(c.testBandwidth,true);
  assert.equal(c.abrEwmaDefaultEstimate,1000000);
  assert(c.abrBandWidthUpFactor<c.abrBandWidthFactor && c.abrBandWidthFactor<1);
  assert.equal(c.maxBufferSize,32*1024*1024);assert.equal(c.maxMaxBufferLength,60);
  await f.adaptive.destroy();
});
