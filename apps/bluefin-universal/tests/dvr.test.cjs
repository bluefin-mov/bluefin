'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm'),fs=require('node:fs'),path=require('node:path');
const source=fs.readFileSync(path.join(__dirname,'../native-view.js'),'utf8');
const user='1'.repeat(32),channel='2'.repeat(32),program='3'.repeat(32),timer='4'.repeat(32);
const at=Date.now()+86400000;
const airing={Id:program,ChannelId:channel,ChannelName:'Guide channel',Name:'Test match',EpisodeTitle:'North City at West City',
 StartDate:new Date(at).toISOString(),EndDate:new Date(at+3600000).toISOString(),Type:'Program'};
const game={participants:[{name:'North City'},{name:'West City'}],date:airing.StartDate,status:{state:'pre'}};
function harness(){
 const state={session:{user},mode:'mesh',route:{},back:[]},controller=new AbortController();
 const listeners={},timers=new Map(),requests=[],data={allowed:true,guide:[],timers:[],rules:[]};
 function node(tag,text){
  return {tag,text,children:[],dataset:{},style:{},setAttribute(k,v){this[k]=v;},append(...children){this.children.push(...children);},
   querySelectorAll(tag){return this.children.flatMap(el=>el.tag===tag?[el]:[]);}};
 }
 const action=(label,fn)=>({...node('button'),label,fn});
 const c=vm.createContext({state,Date,render(){},routeController:controller,aborted:()=>Error('stale'),node,action,button:action,
  field:(label,type,value)=>[node('label',label),{value}],rememberBrowsePosition(){},mediaTitle:r=>r.Name,subtitle:()=>'',Option:class{},
  setTimeout(fn,ms){timers.set(fn,ms);return fn;},clearTimeout(fn){timers.delete(fn);},
  document:{hidden:false,addEventListener(k,fn){listeners[k]=fn;},removeEventListener(k,fn){if(listeners[k]===fn)delete listeners[k];}},
  async api(path,method,body,query=[]){
   requests.push({path,method,body,query});
   if(path==='Users/'+user)return {Id:user,Policy:{EnableLiveTvManagement:data.allowed}};
   if(path==='Users/'+user+'/Items/'+channel)return {Id:channel,Type:'TvChannel'};
   if(path==='LiveTv/Programs')return {Items:data.guide};
   if(path==='LiveTv/Programs/'+program)return {...airing,...data.latest};
   if(path==='LiveTv/Timers/Defaults')return {ProgramId:program,Id:'f'.repeat(32),ChannelId:channel,Name:airing.Name,
    StartDate:airing.StartDate,EndDate:airing.EndDate,...data.defaults};
   if(path==='LiveTv/Channels')return {Items:[{Id:channel,Name:'Manual',Type:'TvChannel'}],TotalRecordCount:1};
   if(path==='LiveTv/Recordings')return {Items:data.saved||[]};
   const rule=path.startsWith('LiveTv/SeriesTimers'),list=rule?data.rules:data.timers;
   if(path==='LiveTv/'+(rule?'SeriesTimers':'Timers')){
    if(method==='GET')return {Items:list};
    if(!data.noAck)list.push({...body,Id:timer,...(rule?{}:{Status:'New'})});
    return null;
   }
   if(path.endsWith('/'+timer)){
    if(method==='GET')return list[0];
    if(method==='DELETE')list.length=0;
    if(method==='POST'){assert.equal(body.Id,timer);Object.assign(list[0],body);}
    return null;
   }
   throw Error('Unexpected request');
  }
 });
 for(const name of ['uuid','id','items','searchableWords'])vm.runInContext(source.split('\n').find(s=>s.startsWith('function '+name+'(')),c);
 vm.runInContext(source.slice(source.indexOf('function programmeTime('),source.indexOf('function empty(',source.indexOf('function programmeTime('))),c);
 const get=(path,query)=>c.api(path,'GET',undefined,query);
 c.loadRoute=()=>c.loadDvr(state.route,get,()=>{},controller.signal,user);
 return {state,c,requests,data,get,controller,timers,listeners};
}
test('a future match gains and loses airings on refresh, resume and navigation',async()=>{
 const {state,c,get,data,controller,timers,listeners}=harness();
 const route=state.route;
 await c.loadSportsAirings(route,game,get,()=>{});
 c.watchSportsAirings(route,game,get,()=>{},controller.signal);
 assert.equal(route.airings.length,0);
 assert.equal([...timers.values()][0],60000);
 data.guide=[airing,{...airing,Id:timer,EpisodeTitle:'West City at Other City'}];
 await [...timers.keys()][0]();
 assert.equal(route.airings.length,1);assert.equal(route.airings[0].Id,program);
 c.document.hidden=true;data.guide=[];
 await [...timers.keys()][0]();assert.equal(route.airings.length,1);
 c.document.hidden=false;await listeners.visibilitychange();
 assert.equal(route.airings.length,0);
 controller.abort();assert.equal(listeners.visibilitychange,undefined);assert.equal(timers.size,0);
});
test('all guide items require permission, current schedule, current owner and confirmed readback',async()=>{
 const {c,state,data,get,controller,requests}=harness();
 const item={...airing,IsSeries:true};
 state.route={item};data.allowed=false;
 await c.loadProgramme(state.route,get,()=>{},controller.signal,user);assert.equal(state.route.canRecord,false);
 await assert.rejects(c.recordProgramme(item,{},false),/cannot manage/);
 data.allowed=true;data.defaults={ChannelId:timer};
 await assert.rejects(c.recordProgramme(item,{},false),/schedule changed/);
 assert.equal(requests.some(r=>r.method==='POST'),false);
 data.defaults={};data.noAck=true;
 await assert.rejects(c.recordProgramme(item,{},false),/Check the DVR/);
 assert.equal(item.TimerId,undefined);
 const pending=c.recordProgramme(item,{},false);controller.abort();
 await assert.rejects(pending);
 assert.equal(requests.filter(r=>r.method==='POST').length,1);
});
test('record on a game, adjust padding, then cancel without touching another timer',async()=>{
 const {state,c,data,requests}=harness();
 state.back.push({guideWindow:{}});
 const item={...airing};await c.recordProgramme(item,{PostPaddingSeconds:'45'},false);
 assert.equal(item.TimerId,timer);assert.equal(state.back[0].guideWindow,undefined);
 assert.equal(data.timers[0].PostPaddingSeconds,2700);
 assert.equal(requests.find(r=>r.method==='POST').body.Id,undefined);
 await assert.rejects(c.recordProgramme(item,{},false),/Already scheduled/);
 await c.openDvr('timer',timer);
 state.route.draft.PrePaddingSeconds=2;await c.editTimer(state.route,false);
 assert.equal(data.timers[0].PrePaddingSeconds,120);
 await c.editTimer(state.route,true);assert.equal(data.timers.length,0);
 assert.equal(requests.filter(r=>r.method==='DELETE').length,1);
});
test('series rule creation, change and cancellation stay separate from single recordings',async()=>{
 const {state,c,data}=harness();
 const item={...airing,IsSeries:true};
 await c.recordProgramme(item,{RecordNewOnly:false,RecordAnyChannel:true},true);
 assert.equal(item.SeriesTimerId,timer);assert.equal(item.TimerId,undefined);
 assert.equal(data.rules[0].RecordNewOnly,false);assert.equal(data.rules[0].RecordAnyChannel,true);
 await c.openDvr('rule',timer);state.route.draft.RecordNewOnly=true;await c.editTimer(state.route,false);
 assert.equal(data.rules[0].RecordNewOnly,true);
 await c.editTimer(state.route,true);assert.equal(data.rules.length,0);assert.equal(state.route.view,'rules');
});
test('manual timers use the selected visible channel and reject invalid starts or durations',async()=>{
 const {state,c,data}=harness();
 await c.openDvr('manual',channel);const route=state.route;
 c.dvrView(c.node('main'),route);
 for(const draft of [{duration:0},{duration:1.5},{duration:5,start:'2000-01-01T10:10'}])
  assert.throws(()=>c.manualBody(draft,route.channels[0]));
 Object.assign(route.draft,{channel:timer,duration:90,start:new Date(at).toISOString()});
 await assert.rejects(c.recordManual(route),/Choose a channel/);
 route.draft.channel=channel;await c.recordManual(route);
 assert.equal(data.timers[0].ProgramId,undefined);assert.equal(data.timers[0].ChannelId,channel);
 assert.equal(Date.parse(data.timers[0].EndDate)-Date.parse(data.timers[0].StartDate),5400000);
 c.dvrView(c.node('main'),state.route);
});
test('watch-only viewers receive only their scoped recordings and no delete action',async()=>{
 const {state,c,data,requests}=harness();
 data.saved=[{...airing,Type:'Movie'}];data.allowed=false;await c.openDvr('schedule');
 assert.equal(state.route.view,'recordings');
 const page=c.node('main');c.dvrView(page,state.route);
 const labels=page.children.flatMap(row=>row.children.map(child=>child.label));
 assert.ok(labels.includes('Play'));assert.ok(!labels.includes('Delete recording'));
 assert.equal(Object.fromEntries(requests.at(-1).query).UserId,user);
 await assert.rejects(c.deleteDvrItem(state.route,airing),/cannot manage/);
 data.allowed=true;data.saved=[];await assert.rejects(c.deleteDvrItem(state.route,airing),/changed/);
 assert.equal(requests.some(r=>r.method==='DELETE'),false);
});

test('a directory recording reserves a free tuner, preserves station identity and rejects overlapping duplicates',async()=>{
 const {c,state,data,requests}=harness();
 const station={id:'public-live-iptv-'+'a'.repeat(24),name:'Local News'};
 const show={title:'Report',start:at,end:at+3600000};
 const first={Type:'TvChannel',Name:'Bluefin Directory DVR 1',Id:channel};
 const second={...first,Name:'Bluefin Directory DVR 2',Id:'6'.repeat(32)};
 const api=c.api;
 c.api=(path,...rest)=>path==='LiveTv/Channels'?{Items:[first,second]}:api(path,...rest);
 data.timers.push({...airing,Id:'7'.repeat(32),Status:'New'});
 c.freeTVEnabled=()=>true;
 c.publicDirectory={plan:async()=>({...station,streamUrl:'https://example.invalid/not-stored.m3u8'}),guide:async()=>({[station.id]:[show]})};
 state.route={kind:'live',canRecord:true,directorySlots:[first,second]};
 await c.openDirectoryRecording(station,show);
 assert.equal(state.route.selectedIndex,0);
 c.dvrView(c.node('main'),state.route);
 const route=state.route;
 await c.recordDirectory(route);
 const body=requests.find(r=>r.method==='POST').body;
 assert.equal(body.ChannelId,second.Id);
 assert.equal(c.directoryKey(body),station.id);
 assert.equal(body.Name,'Report · Local News');
 assert.equal(body.StartDate,airing.StartDate);
 assert.equal(body.ProgramId,undefined);
 assert.equal(JSON.stringify(body).includes('https://'),false);
 await assert.rejects(c.recordDirectory(route),/already scheduled/);
 const next={...body,StartDate:airing.EndDate,EndDate:new Date(at+7200000).toISOString()};
 assert(!c.overlapsDvr(next,body));assert(c.overlapsDvr({...next,PrePaddingSeconds:60},body));
 assert.throws(()=>c.pickDirectorySlot([first],data.timers,{...body,Overview:'Bluefin directory v1 public-live-ebs'}),/No free/);
});
test('a directory listing change, missing tuner, or unsupported ID cannot schedule a different stream',async()=>{
 const {c,state,requests}=harness();
 c.freeTVEnabled=()=>true;
 const station={id:'public-live-ebs',name:'News'},show={start:at,end:at+3600000,title:'Bulletin'};
 c.publicDirectory={guide:async()=>({[station.id]:[show]})};
 state.route={canRecord:true,directorySlots:[{Id:channel}]};
 assert.equal(c.directoryStation('https://example.invalid/stream.m3u8'),false);
 await c.openDirectoryRecording(station,show);
 c.publicDirectory.guide=async()=>({});
 await assert.rejects(c.recordDirectory(state.route),/schedule changed/);
 state.route.selectedIndex=-1;
 await assert.rejects(c.recordDirectory(state.route),/No free/);
 assert(!requests.some(r=>r.method==='POST'));
 assert.deepEqual(Array.from(await c.directorySlots(async()=>({Items:[{Id:channel,Type:'TvChannel',Name:'Unrelated'}]}),user)),[]);
});
