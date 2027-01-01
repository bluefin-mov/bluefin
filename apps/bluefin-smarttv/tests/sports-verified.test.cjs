'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),vm=require('node:vm'),path=require('node:path');
const source=fs.readFileSync(path.join(__dirname,'../web/app.js'),'utf8');
const c=vm.createContext({Date,Number});
vm.runInContext(source.slice(source.indexOf('  function sportsVerified('),source.indexOf('  function sports(){')),c);
const now=Date.now(),base={kind:'LIVE',playback_verified:true,verified_until:Math.floor(now/1000)+120,start:new Date(now-60000).toISOString(),end:new Date(now+60000).toISOString(),channel_name:'Example OTA'};
test('TV direct Sports playback requires boolean proof and a fresh bounded deadline',()=>{
 assert.equal(c.sportsVerified(base,now),true);
 assert.equal(c.sportsVerified({...base,kind:'ON_NOW',start:null,end:null,native_start:base.start,native_end:base.end},now),true);
 assert.equal(c.sportsVerified({...base,channel_name:'Example upstream'},now),true);
 for(const patch of [{kind:'UPCOMING'},{kind:'UNKNOWN'},{playback_verified:false},{playback_verified:'true'},
  {verified_until:null},{verified_until:String(base.verified_until)},{verified_until:Math.floor(now/1000)},
  {verified_until:Math.floor(now/1000)+181},{signal_state:'pending'},{signal_state:'unavailable'},
  {native_title:'CHECKING  FOR  SIGNAL'},{channel_name:'Checking for signal'},
  {start:new Date(now+1000).toISOString()},{end:new Date(now).toISOString()}])assert.equal(c.sportsVerified({...base,...patch},now),false,JSON.stringify(patch));
});
test('TV proof expires while its guide slot remains current',()=>{
 assert.equal(c.sportsVerified({...base,end:new Date(now+3600000).toISOString()},base.verified_until*1000),false);
});
