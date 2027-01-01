'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm'),fs=require('node:fs'),path=require('node:path');
const source=fs.readFileSync(path.join(__dirname,'../native-view.js'),'utf8');
function harness(){
 const state={session:{user:'1'.repeat(32)},mode:'mesh',route:{}};
 const calls=[],context=vm.createContext({
  state, Date, play:channel=>calls.push(channel), action:(label,fn)=>({label,fn}),
  node:(tag,text)=>({tag,text,children:[],append(...nodes){this.children.push(...nodes);}}),
 });
 for(const name of ['uuid','id','items','searchableWords']){
  vm.runInContext(source.split('\n').find(line=>line.startsWith('function '+name+'(')),context);
 }
 vm.runInContext(source.slice(source.indexOf('function programmeTime('),source.indexOf('function empty(',source.indexOf('function programmeTime('))),context);
 return {state,calls,context};
}
const at=Date.now()+7200000;
const game={date:new Date(at).toISOString(),participants:[{name:'South Bay'},{name:'Red River'}],status:{state:'pre'}};
const item={Id:'2'.repeat(32),ChannelId:'3'.repeat(32),Type:'Program',IsSports:true,
 Name:'Cup',EpisodeTitle:'South Bay at Red River',StartDate:game.date,EndDate:new Date(at+7200000).toISOString()};
test('sports matches both names and kickoff, including episode titles, across competition formats',()=>{
 const {context:{sportsAiring:matches}}=harness();
 assert.ok(matches(game,item));
 for(const patch of [{IsSports:false},{ChannelId:item.Id},{EpisodeTitle:'South Bay at Red Rivers'},
  {StartDate:new Date(at-3700000).toISOString()},{EndDate:game.date}])assert.equal(matches(game,{...item,...patch}),false);
 assert.equal(matches({...game,status:{state:'post'}},item),false);
 assert.ok(matches({...game,name:'Open Grand Prix',participantCount:20},{...item,Name:'Open Grand Prix'}));
 assert.equal(matches({...game,name:'Final',participantCount:20},{...item,Name:'Final'}),false);
});
test('only the selected viewer gets source controls and a scoped recording action',async()=>{
 const {state,context:c}=harness();
 const get=async(path,args)=>{
  if(path.startsWith('Users/'))return {Id:state.session.user,Policy:{EnableLiveTvManagement:true}};
  assert.equal(path,'LiveTv/Programs');
  assert.equal(Object.fromEntries(args).UserId,state.session.user);
  return {Items:[item,item,{...item,Id:'4'.repeat(32),ChannelId:'5'.repeat(32)}]};
 };
 const box=c.node('main');
 c.sportsWatchOptions(box,state.route,game);assert.equal(box.children.length,0);
 await c.loadSportsAirings(state.route,game,get,()=>{});
 c.sportsWatchOptions(box,state.route,game);
 assert.equal(box.children[0].children[0].text,'Channel guide and recording options');
 assert.equal(box.children[0].children.length,3);
 assert.ok(box.children[0].children[1].children.some(child=>child.label==='Record'));
 assert.equal(await c.sportsRecordingAccess(async()=>({Id:item.Id,Policy:{EnableLiveTvManagement:true}}),state.session.user),false);
 await c.loadSportsAirings(state.route,game,async()=>{throw Error('denied');},()=>{});
 assert.equal(state.route.airings.length,0);
 await c.loadSportsAirings(state.route,game,get,()=>{state.session={...state.session}});
 assert.equal(state.route.airings.length,0);
});
test('live playback verifies the channel and rejects late results after navigation',async()=>{
 const {context:c,calls,state}=harness(),box=c.node('main');
 c.programmeActions(box,{...item,StartDate:new Date(at-7300000).toISOString()},false,true);
 const watch=box.children[0];assert.equal(watch.label,'Watch now');
 c.api=async()=>({Id:item.Id,Type:'TvChannel'});
 await assert.rejects(watch.fn,/no longer available/);
 c.api=async()=>({Id:item.ChannelId,Type:'TvChannel'});
 await watch.fn();assert.equal(calls.length,1);assert.equal(calls[0].Id,item.ChannelId);
 c.api=async()=>{state.route={};return {Id:item.ChannelId,Type:'TvChannel'};};
 await assert.rejects(watch.fn,/no longer available/);assert.equal(calls.length,1);
});
test('a busy guide retries a refused read and cancels on navigation',async()=>{
 const controller=new AbortController();
 const ctx=vm.createContext({setTimeout,clearTimeout,aborted:()=>Error('cancelled')});
 vm.runInContext(source.slice(source.indexOf('async function meshRead('),source.indexOf('async function api(')),ctx);
 let attempts=0;
 const read=async()=>{if(++attempts===1)throw Error('The device connection is busy or closing.');return 'guide';};
 assert.equal(await ctx.meshRead(read,()=>{},controller.signal),'guide');
 assert.equal(attempts,2);
 await assert.rejects(ctx.meshRead(async()=>{throw Error('Denied');},()=>{},controller.signal),/Denied/);
 attempts=0;
 const pending=ctx.meshRead(read,()=>{},controller.signal);
 controller.abort();await assert.rejects(pending,/cancelled/);assert.equal(attempts,1);
});

test('Sports direct watch requires a current LIVE event and bounded current server verification',()=>{
 const {context:c}=harness(),now=Date.now(),live={...game,date:new Date(now-60000).toISOString(),status:{state:'in'}};
 const current={...item,StartDate:live.date,EndDate:new Date(now+60000).toISOString(),BluefinVerifiedUntil:Math.floor(now/1000)+120};
 assert.equal(c.sportsVerifiedAiring(live,current,now),true);
 for(const patch of [{BluefinVerifiedUntil:null},{BluefinVerifiedUntil:String(current.BluefinVerifiedUntil)},
  {BluefinVerifiedUntil:Math.floor(now/1000)},{BluefinVerifiedUntil:Math.floor(now/1000)+181},
  {signal_state:'pending'},{signal_state:'unavailable'},{ChannelName:'Checking for signal'}])
  assert.equal(c.sportsVerifiedAiring(live,{...current,...patch},now),false);
 assert.equal(c.sportsVerifiedAiring({...live,status:{state:'pre'}},current,now),false);
 const box=c.node('main');c.programmeActions(box,{...current,BluefinVerifiedUntil:null},false,true,live);
 assert.equal(box.children.length,0);
});
test('Sports expiry is rechecked when selected and after the channel lookup',async()=>{
 const {context:c,calls}=harness(),now=Date.now(),live={...game,date:new Date(now-60000).toISOString(),status:{state:'in'}};
 const current={...item,StartDate:live.date,EndDate:new Date(now+60000).toISOString(),BluefinVerifiedUntil:Math.floor(now/1000)+120};
 const box=c.node('main');c.programmeActions(box,current,false,true,live);
 assert.equal(box.children[0].label,'Watch now');
 c.api=async()=>{current.BluefinVerifiedUntil=Math.floor(now/1000)-1;return {Id:item.ChannelId,Type:'TvChannel'};};
 await assert.rejects(box.children[0].fn,/no longer available/);assert.equal(calls.length,0);
 await assert.rejects(box.children[0].fn,/verify this broadcast/);assert.equal(calls.length,0);
});
