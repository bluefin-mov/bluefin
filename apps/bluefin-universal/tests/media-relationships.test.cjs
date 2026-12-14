'use strict';
const test=require('node:test'),assert=require('node:assert/strict');
const {create}=require('../media-relationships.js');
const id=n=>n.toString(16).padStart(32,'0'),user=id(1);
const item=(n,type,extra={})=>({Id:id(n),Type:type,Name:'Title '+n,...extra});
const page=Items=>({Items,TotalRecordCount:Items.length});
test('episode ancestry wins over stale SeriesId and ParentId season',async()=>{
 const calls=[];const replies=[item(2,'Episode',{SeriesId:id(99),ParentId:id(3)}),[item(3,'Season'),item(4,'Series')],item(4,'Series')];
 const loader=create({user,current(){},get:async(path)=>{calls.push(path);return replies.shift();}});
 assert.equal((await loader.series(item(2,'Episode'))).Id,id(4));
 assert.deepEqual(calls,['Users/'+user+'/Items/'+id(2),'Items/'+id(2)+'/Ancestors','Users/'+user+'/Items/'+id(4)]);
});
test('orphan episode has no invented series; authorization failures cannot trigger fallback',async()=>{
 const replies=[item(2,'Episode',{ParentId:id(3)}),[]];let count=0;
 const loader=create({user,current(){},get:async()=>{count++;return replies.shift();}});
 assert.equal(await loader.series(item(2,'Episode')),null);assert.equal(count,2);
 const denied=create({user,current(){},get:async()=>{throw Object.assign(Error('Denied'),{status:403});}});
 await assert.rejects(denied.series(item(2,'Episode')),error=>error.status===403);
});
test('all canonical seasons remain reachable beyond the first page in server order',async()=>{
 const rows=Array.from({length:121},(_,i)=>item(i+2,'Season',{IndexNumber:i}));
 const loader=create({user,current(){},get:async(path,q)=>{assert.equal(path,'Shows/'+id(200)+'/Seasons');assert.ok(!q.some(([key])=>key==='StartIndex'));return page(rows);}});
 const values=await loader.all((start,size)=>loader.seasons(id(200),start,size));
 assert.deepEqual(values.map(v=>v.IndexNumber),Array.from({length:121},(_,i)=>i));
});
test('episode paging uses canonical show and exact season without local sorting',async()=>{
 const rows=[item(7,'Episode',{ParentIndexNumber:0}),item(8,'Episode',{ParentIndexNumber:1})];
 const loader=create({user,current(){},get:async(path,q)=>{assert.equal(path,'Shows/'+id(4)+'/Episodes');assert.equal(new Map(q).get('SeasonId'),id(3));assert.equal(new Map(q).get('StartIndex'),60);return {Items:rows,TotalRecordCount:62};}});
 assert.deepEqual((await loader.episodes(id(4),id(3),60)).Items,rows);
});
test('account change discards a completed response before issuing the next request',async()=>{
 let release,active=true,count=0;
 const loader=create({user,current(){if(!active)throw Error('Account changed');},get:()=>{count++;return new Promise(r=>release=r);}});
 const pending=loader.series(item(2,'Episode'));active=false;release(item(2,'Episode',{SeriesId:id(4)}));
 await assert.rejects(pending,/Account changed/);assert.equal(count,1);
});
test('collection pages preserve visibility and exclude current film by ID',async()=>{
 const loader=create({user,current(){},get:async(path,q)=>{
  assert.equal(path,'Users/'+user+'/Items');const fields=new Map(q);assert.equal(fields.get('ParentId'),id(10));assert.equal(fields.get('ExcludeItemIds'),id(2));return page([item(3,'Movie')]);
 }});
 assert.equal((await loader.members(id(10),id(2))).Items[0].Id,id(3));
});
test('franchise exists without a materialized BoxSet and never uses title similarity',async()=>{
 let calls=0;const loader=create({user,current(){},get:async(path)=>{calls++;assert.equal(path,'Users/'+user+'/Items/'+id(2));return item(2,'Movie',{Name:'Same title',ProviderIds:{TmdbCollection:'7'}});}});
 assert.deepEqual((await loader.franchise(item(2,'Movie'))).id,{kind:'tmdbCollection',value:7});assert.equal(calls,1);
 const bad=create({user,current(){},get:async()=>page([item(3,'Movie',{Name:'Same title',ProviderIds:{TmdbCollection:'8'}})])});
 await assert.rejects(bad.members('7',id(2),0,60,true),/exact film-series/);
});
test('typed catalog relationship binds every page to the requested franchise',async()=>{
 const ref={id:{kind:'tmdbCollection',value:7},title:'Series'};
 const loader=create({user,current(){},get:async()=>({collection:ref,results:[{id:{kind:'tmdbMovie',value:11},title:'Film'}],nextStartIndex:61,totalResults:62})});
 assert.equal((await loader.catalog(ref,60,1)).nextStartIndex,61);
 const bad=create({user,current(){},get:async()=>({collection:{...ref,id:{kind:'tmdbCollection',value:8}},results:[],nextStartIndex:null,totalResults:0})});
 await assert.rejects(bad.catalog(ref),/Invalid film-series catalog page/);
});
test('malformed, truncated and repeating membership pages fail visibly',async()=>{
 const truncated=create({user,current(){},get:async()=>({Items:[],TotalRecordCount:10})});
 await assert.rejects(truncated.collections(id(2)),/incomplete/);
 const loader=create({user,current(){},get:async()=>({Items:[item(3,'BoxSet')],TotalRecordCount:2})});
 await assert.rejects(loader.all((start,size)=>loader.collections(id(2),start,size)),/changed while loading/);
});
test('exact owned-film lookup follows every page and rejects a same-title different provider',async()=>{
 const rows=Array.from({length:121},(_,i)=>item(i+2,'Movie',{Name:'Same title',ProviderIds:{Tmdb:'11'}}));
 const starts=[];const loader=create({user,current(){},get:async(path,q)=>{
  assert.equal(path,'Users/'+user+'/Items');const fields=new Map(q);assert.equal(fields.get('AnyProviderIdEquals'),'Tmdb.11');
  const start=fields.get('StartIndex'),size=fields.get('Limit');starts.push(start);return {Items:rows.slice(start,start+size),TotalRecordCount:rows.length};
 }});
 assert.equal((await loader.all((start,size)=>loader.owned(11,start,size))).length,121);assert.deepEqual(starts,[0,60,120]);
 const wrong=create({user,current(){},get:async()=>page([item(3,'Movie',{Name:'Same title',ProviderIds:{Tmdb:'12'}})])});
 await assert.rejects(wrong.owned(11),/exact movie identity/);
});
