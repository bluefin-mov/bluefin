'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict'),vm=require('node:vm'),fs=require('node:fs'),path=require('node:path');
const discovery=require('../sports-discovery.js');
const tv=require('../../bluefin-smarttv/web/sports-presentation.js');
const native=fs.readFileSync(path.join(__dirname,'../native-view.js'),'utf8'),ctx=vm.createContext({});
vm.runInContext(native.slice(native.indexOf('function sportsProviderWatchLink('),native.indexOf('function sportsDetailPresentation(')),ctx);
const targets=[discovery.providerWatchLink,tv.providerWatchLink,ctx.sportsProviderWatchLink];
const prime='https://www.primevideo.com/detail/'+'A'.repeat(26),amazon='https://www.amazon.com/gp/video/detail/B0ABCDEFGH',twitch='https://www.twitch.tv/primevideo';
for(const [i,link]of targets.entries()){
 test('provider handoff validator '+i+' accepts exact Prime NFL.US pages and live Twitch',()=>{
  for(const name of ['Prime Video','Amazon Prime Video','Amazon Prime','PrimeVideo']){
   assert.equal(link(prime,'espn:football:nfl',name,'US','in'),prime);
   assert.equal(link(amazon,'espn:football:nfl',name,'us','pre'),amazon);
   assert.equal(link(twitch,'espn:football:nfl',name,'us','in'),twitch);
  }
  for(const state of ['pre','post','unknown',null])assert.equal(link(twitch,'espn:football:nfl','Prime Video','US',state),null);
 });
 test('provider handoff validator '+i+' rejects untrusted URLs and unrelated coverage',()=>{
  for(const raw of [null,{},'javascript:alert(1)',prime+'\n',prime+'\r\n',prime+'?token=x',prime+'#x',prime+'/',prime.replace('https:','http:'),
   prime.replace('www.primevideo.com','www.primevideo.com.evil.test'),prime.replace('www.primevideo.com','user@www.primevideo.com'),
   prime.replace('www.primevideo.com','www.primevideo.com:443'),prime.replace('detail/','detail/%41'),
   prime.toLowerCase(),amazon+'/extra',amazon+'?x=1',twitch+'?x=1',twitch+'/'])
   assert.equal(link(raw,'espn:football:nfl','Prime Video','US','in'),null,String(raw));
  for(const args of [[prime,'espn:basketball:nba','Prime Video','US','in'],[prime,'espn:football:nfl','Other','US','in'],
   [prime,'espn:football:nfl','Prime Video','CA','in'],[prime,'espn:football:nfl','Prime Video',null,'in']])assert.equal(link(...args),null);
 });
}

test('coverage UI offers explicit website links beside the publisher listing without playback',()=>{
 const report={observedAt:'2027-01-01T00:00:00Z',offers:[{id:'prime',broadcaster:'Prime Video',medium:'online',reportedCountry:'US',sourceUrl:'https://www.espn.com/nfl/game/_/gameId/123',watchUrl:prime}]};
 const context=vm.createContext({Date,Map,window:{BluefinSportsDiscovery:{...discovery,coverage:()=>report}},node:(tag,text)=>({tag,text,dataset:{},children:[],append(...rows){this.children.push(...rows);}})});
 vm.runInContext(native.slice(native.indexOf('function discoveryCoverage('),native.indexOf('function discoverySummaryView(')),context);
 const input={competitionId:'espn:football:nfl',eventId:'123'};
 const view=context.discoveryCoverage({},input,{status:{state:'in'}}),entry=view.children.find(child=>child.tag==='article');
 const links=entry.children.filter(child=>child.tag==='a');
 assert.deepEqual(Array.from(links,link=>link.href),[report.offers[0].sourceUrl,prime,twitch]);
 assert.equal(links[0].text,'Open provider listing');
 assert.ok(links.every(link=>link.target==='_blank'&&link.rel==='noopener noreferrer'&&link.referrerPolicy==='no-referrer'));
 assert.equal(entry.children.filter(child=>child.tag==='iframe'||child.tag==='video').length,0);
 report.offers[0].watchUrl=prime+'?untrusted=1';
 const future=context.discoveryCoverage({},input,{status:{state:'pre'}}),futureEntry=future.children.find(child=>child.tag==='article');
 assert.equal(futureEntry.children.filter(child=>child.tag==='a').length,1);
});
