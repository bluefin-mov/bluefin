'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const {create,nativePort,route}=require('../web/account-client.js');
const identity={kind:'connected',handle:'bluefin-mesh-v1:'+'a'.repeat(64),user:'1'.repeat(32)};
function singManifest(){return {itemId:'1'.repeat(32),mediaSourceId:'2'.repeat(32),durationSeconds:3,timingKind:'syllable',
  timeline:{offsetSeconds:.1,lines:[{id:'one',voice:'lead',tokens:[{text:'Go 🎵',start:0,end:1}]},
    {id:'two',voice:'partner',tokens:[{text:'Hello',start:.5,end:1.5}]}]}};}

test('TV prepared duets highlight both voices on the source clock and stop after each part',()=>{
  const {singLines,lyricFrame}=require('../web/account-client.js'),value=singManifest();
  const lines=singLines(value,value.itemId,value.mediaSourceId);
  assert.equal(lines[0].start,.1);assert.equal(lines[0].cues[0].to,5);
  assert.deepEqual(lyricFrame(lines,.7).singing.map(part=>part.index),[0,1]);
  assert.deepEqual(lyricFrame(lines,1.1).singing.map(part=>part.index),[1]);
  assert.deepEqual(lyricFrame(lines,1.6).singing,[]);
  assert.deepEqual(lyricFrame(lines,.4).singing.map(part=>part.index),[0]);
  for(const mutate of [value=>value.mediaSourceId='3'.repeat(32),value=>value.timeline.lines[1].id='one',
    value=>value.timeline.lines[0].tokens[0].end=4,value=>value.timeline.lines[0].voice='unknown',
    value=>value.timeline.lines[0].tokens[0].start=-1]){
    const bad=singManifest();mutate(bad);assert.throws(()=>singLines(bad,value.itemId,value.mediaSourceId));
  }
});

test('TV lyric loading uses exact edition timing and preserves ordinary lyrics when timing is unavailable',async()=>{
  const value=singManifest(),calls=[];let manifest=value;
  const owner=create({invoke:async command=>{
    calls.push(command);if(command.op==='resume')return identity;
    if(command.path.startsWith('Bluefin/Karaoke/'))return manifest;
    return {Lyrics:[{Text:'Ordinary lyrics',Start:0}]};
  }});
  await owner.resume();
  assert.equal((await owner.lyrics(value.itemId,undefined,value.mediaSourceId))[1].voice,'partner');
  assert.deepEqual(calls.at(-1).query,[['mediaSourceId',value.mediaSourceId]]);
  manifest={...value,timingKind:'none',timeline:null};
  assert.equal((await owner.lyrics(value.itemId,undefined,value.mediaSourceId))[0].text,'Ordinary lyrics');
  manifest={...value,mediaSourceId:'3'.repeat(32)};
  assert.equal((await owner.lyrics(value.itemId,undefined,value.mediaSourceId))[0].text,'Ordinary lyrics');
});
test('TV private requests retain only the captured opaque handle and never an HTTP destination',async()=>{
  const calls=[],owner=create({invoke:async command=>{calls.push(command);return command.op==='begin'?identity:{Items:[]};}});
  await owner.begin('MC1-FIXTURE');await owner.request('/Items?Limit=40');
  assert.deepEqual(calls[1],{op:'request',handle:identity.handle,method:'GET',path:'Items',query:[['Limit','40']],body:null});
  for(const bad of ['https://elsewhere.invalid/Items','//elsewhere.invalid/Items','/Items?api_key=x','/Items/../Users','/Items%2fElsewhere'])assert.throws(()=>route(bad));
  assert.equal('base'in owner.session,false);assert.equal('seed'in owner.session,false);
});
test('a delayed library or NAS result cannot publish after suspend or another account',async()=>{
  let release,started;const ready=new Promise(resolve=>started=resolve);
  const owner=create({invoke:async command=>{
    if(command.op==='begin'||command.op==='resume')return identity;
    if(command.op==='request'){started();return new Promise(resolve=>release=resolve);}return null;
  }});
  await owner.begin('MC1-FIXTURE');const reading=owner.nas({action:'status'});await ready;
  await owner.suspend();await owner.resume();release({code:'a stale code'});
  await assert.rejects(reading,{name:'AbortError'});
});
test('cancel and signout remain available while approval is waiting',async()=>{
  let release,started;const ready=new Promise(resolve=>started=resolve),calls=[];
  const owner=create({invoke:async command=>{calls.push(command.op);
    if(command.op==='requestAccess'){started();return new Promise(resolve=>release=resolve);}return null;
  }});
  const pending=owner.requestAccess();await ready;await owner.discard();release({code:'late approval'});
  await assert.rejects(pending,{name:'AbortError'});assert.deepEqual(calls,['requestAccess','discard']);
});
test('native port submits bounded jobs and cancellation does not wait on the pending result',async()=>{
  const calls=[],controller=new AbortController();let polling;
  const port=nativePort({invoke:async(action,text)=>{
    const value=JSON.parse(text);calls.push([action,value]);
    if(action==='account')return JSON.stringify({ok:true,value:{job:7,done:false}});
    if(action==='accountPoll'){controller.abort();polling=true;return JSON.stringify({ok:true,value:{job:7,done:false}});}
    return JSON.stringify({ok:true,value:{job:7,done:false}});
  }});
  await assert.rejects(port.invoke({op:'resume'},controller.signal),{name:'AbortError'});
  assert.equal(polling,true);assert.deepEqual(calls.find(([action])=>action==='accountCancel'),['accountCancel',{job:7}]);
});
test('web and Vega consume the same account ownership contract',()=>{
  assert.equal(fs.readFileSync(path.join(__dirname,'../web/account-client.js'),'utf8'),fs.readFileSync(path.join(__dirname,'../vega/account-client.cjs'),'utf8'));
  for(const file of ['../web/app.js','../vega/session.mjs']){
    const source=fs.readFileSync(path.join(__dirname,file),'utf8');
    assert.doesNotMatch(source,/MediaBrowser|AccessToken|fetch\(/);
  }
});

test('catalogue artwork shares the native read budget while cleanup bypasses queued reads',async()=>{
 const pending=[],calls=[];let running=0,maximum=0;
 const owner=create({invoke:async command=>{
  calls.push(command.op);
  if(command.op==='resume')return identity;
  if(command.op==='request'||command.op==='artwork'){
   running++;maximum=Math.max(maximum,running);
   await new Promise(resolve=>pending.push(resolve));running--;return command.op==='artwork'?{uri:'data:image/png;base64,AA=='}:{};
  }
  return null;
 }});
 await owner.resume();
 const requests=Array.from({length:12},(_,index)=>index%2?owner.artwork('1'.repeat(32)):owner.request('/Items'));
 const settled=Promise.allSettled(requests);
 for(let n=0;n<3;n++)await Promise.resolve();assert.equal(running,4);
 await owner.stopMedia();assert(calls.includes('stopMedia'),'decoder cleanup cannot wait behind artwork');
 await owner.logout();assert(calls.includes('logout'),'account retirement cannot wait behind reads');
 assert.equal(calls.filter(op=>op==='request'||op==='artwork').length,4);
 pending.forEach(resolve=>resolve());const results=await settled;
 assert(results.every(result=>result.status==='rejected'&&result.reason.name==='AbortError'));assert.equal(maximum,4);
});

test('saved library selection fences old reads and adopts only its returned opaque owner',async()=>{
 let release;const selected={...identity,handle:'bluefin-mesh-v1:'+'b'.repeat(64),user:'2'.repeat(32)},calls=[];
 const owner=create({invoke:async command=>{
  calls.push(command);if(command.op==='resume')return identity;
  if(command.op==='openLibrary')return selected;
  if(command.op==='request'&&command.handle===identity.handle)return new Promise(resolve=>release=resolve);
  return {Items:[]};
 }});
 await owner.resume();const old=owner.request('/Items');await Promise.resolve();
 await owner.openLibrary('c'.repeat(64));release({Items:[{Id:'old account'}]});
 await assert.rejects(old,{name:'AbortError'});await owner.request('/Items');
 assert.equal(calls.at(-1).handle,selected.handle);assert.equal(owner.session.user,selected.user);
 assert.deepEqual(calls.find(call=>call.op==='openLibrary'),{op:'openLibrary',id:'c'.repeat(64)});
});
test('a library opening while the page suspends cannot publish a new selected account',async()=>{
 let release;const owner=create({invoke:async command=>{
  if(command.op==='openLibrary')return new Promise(resolve=>release=resolve);return null;
 }});
 const opening=owner.openLibrary('c'.repeat(64));await Promise.resolve();await owner.suspend();release(identity);
 await assert.rejects(opening,{name:'AbortError'});assert.equal(owner.session,null);
});
test('saved library list accepts bounded opaque identities and rejects duplicate or invalid sources',async()=>{
 const row={id:'c'.repeat(64),label:'Family library',current:false};
 for(const libraries of [[row,row],[{...row,id:'https://server.invalid'}],[{...row,current:'yes'}]]){
  const owner=create({invoke:async()=>({libraries})});await assert.rejects(owner.libraries(),/could not be verified/);
 }
 const owner=create({invoke:async()=>({libraries:[row],progress:'Library ready.'})});
 assert.equal((await owner.libraries()).libraries[0].id,row.id);
 assert.throws(()=>owner.openLibrary('https://server.invalid'),/Invalid saved library/);
});

test('the TV code selector accepts eight-character aliases and keeps full invitations on their old path',()=>{
 const {isDeviceCode}=require('../web/account-client.js');
 for(const input of ['ABCD-EFGH','7iol 8bxt','12345678'])assert.equal(isDeviceCode(input),true);
 for(const input of ['MC1-ABCDEFGH','1234567','ABCD-EFGU',null,'A'.repeat(40),'0000-💚-0951'])assert.equal(isDeviceCode(input),false);
});
