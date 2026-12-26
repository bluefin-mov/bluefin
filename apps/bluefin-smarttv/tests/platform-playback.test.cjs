'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict'),vm=require('node:vm'),fs=require('node:fs'),path=require('node:path');
const source=fs.readFileSync(path.join(__dirname,'../web/platform.js'),'utf8');
function fixture(){
  const calls=[],pending=[];
  const video={paused:true,currentTime:0,duration:120,addEventListener(){},canPlayType(){return 'probably';},
    play(){calls.push('play');this.paused=false;return new Promise(resolve=>pending.push(resolve));},
    pause(){calls.push('pause');this.paused=true;},removeAttribute(name){calls.push(['remove',name]);},load(){calls.push('load');}};
  const document={hidden:false,getElementById(){return video;}};
  const window={};vm.runInNewContext(source,{window,document,Promise,Error,isFinite});
  const platform=window.BluefinPlatform;platform.init(()=>{},()=>{});
  return {platform,video,document,calls,pending};
}
test('browser TV cancels pending native play when Stop retires its output',async()=>{
  const f=fixture(),first=f.platform.play('https://fixture.invalid/first.m3u8');
  f.platform.stop();f.pending.shift()();await assert.rejects(first,/cancelled/);
  assert.equal(f.video.paused,true);assert.equal(f.calls.filter(v=>v==='play').length,1);
});
test('superseded TV play cannot finish as the new title or stop its replacement',async()=>{
  const f=fixture(),first=f.platform.play('https://fixture.invalid/first.m3u8'),second=f.platform.play('https://fixture.invalid/second.m3u8');
  f.pending.shift()();await assert.rejects(first,/cancelled/);f.pending.shift()();await second;
  assert.equal(f.video.src,'https://fixture.invalid/second.m3u8');assert.equal(f.video.paused,false);
});
test('backgrounded TV play is rejected before source load and after pending native play',async()=>{
  const f=fixture();f.document.hidden=true;
  await assert.rejects(f.platform.play('https://fixture.invalid/first.m3u8'),/Return to/);assert.deepEqual(f.calls,[]);
  f.document.hidden=false;const pending=f.platform.play('https://fixture.invalid/second.m3u8');
  f.document.hidden=true;f.pending.shift()();await assert.rejects(pending,/cancelled/);
});
