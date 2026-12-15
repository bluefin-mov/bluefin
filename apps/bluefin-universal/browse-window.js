// Bounded absolute ranges for server-backed browsing. Offset paging is a
// transport detail; unloaded ranges can be fetched again in either direction.
(() => {
'use strict';
function createWindow(load,{size=60,maxPages=4,current=()=>true,changed=()=>{},pageStart=(index,size)=>Math.floor(index/size)*size}={}){
 const model={size,maxPages,pages:new Map(),pending:new Map(),errors:new Map(),total:0,known:false,next:0,revision:0,desired:[0,size],stopped:false};
 const live=()=>!model.stopped&&current();
 model.items=()=>{const seen=new Set();return [...model.pages].sort((a,b)=>a[0]-b[0]).flatMap(([,page])=>page.items).filter(item=>{const key=item?.Id||item?.id;if(!key||seen.has(key))return false;seen.add(key);return true;});};
 model.at=index=>{for(const [start,page]of model.pages)if(index>=start&&index<start+page.raw)return page.items[index-start];};
 model.contains=index=>[...model.pages].some(([start,page])=>index>=start&&index<start+page.raw);
 model.count=()=>model.known?model.total:Math.max(model.size,model.next+model.size);
 model.request=start=>{
  if(!live()||start<0||model.known&&start>=model.total)return Promise.resolve();
  if(model.pending.has(start))return model.pending.get(start);
  const request=Promise.resolve().then(async()=>{
   try{
    const result=await load(start,model.size);if(!live())return;
    const rows=Array.isArray(result)?result:result.Items||[],raw=rows.length;
    if(raw>model.size)throw Error('The server returned more results than requested.');
    const total=Number(result?.TotalRecordCount);
    if(Number.isSafeInteger(total)&&total>=0){model.known=true;model.total=Math.max(total,start+raw);}
    else if(raw<model.size){model.known=true;model.total=start+raw;}
    else model.total=Math.max(model.total,start+raw);
    if(raw===0){model.known=true;model.total=Math.min(model.total,start);}
    model.pages.set(start,{items:rows,raw});model.next=Math.max(model.next,start+raw);model.errors.delete(start);model.revision++;
    while(model.pages.size>model.maxPages){
     const [first,last]=model.desired;
     const distance=key=>key+model.pages.get(key).raw<first?first-key:key>last?key-last:0;
     const choices=[...model.pages.keys()].filter(key=>key!==start).sort((a,b)=>distance(b)-distance(a));
     model.pages.delete(choices[0]);
    }
   }catch(error){if(live()&&error.name!=='AbortError')model.errors.set(start,String(error.message||error));}
   finally{model.pending.delete(start);if(live())changed(model);}
  });
  model.pending.set(start,request);return request;
 };
 model.ensure=(first,last)=>{
  if(!live())return;
  first=Math.max(0,first);last=Math.min(model.count(),Math.max(first,last));model.desired=[first,last];
  if(model.pending.size)return;
  for(let index=first;index<last;index++){
   if(model.contains(index))continue;
   let start=pageStart(index,model.size);
   if(!Number.isSafeInteger(start)||start<0||start>index)return;
   // A server may clamp Limit. Continue after its short range without gaps.
   for(const [at,page]of model.pages)if(at<=index&&at+page.raw<=index)start=Math.max(start,at+page.raw);
   if(!model.errors.has(start))model.request(start);return;
  }
 };
 model.retry=()=>{const starts=[...model.errors.keys()];model.errors.clear();if(starts.length)return model.request(starts[0]);};
 model.stop=()=>{model.stopped=true;model.pages.clear();model.errors.clear();};
 return model;
}
function title(item){
 if(item.Type==='Episode')return item.SeriesName?.trim()||'TV episode';
 return item.SeriesName?.trim()||item.Name||'Untitled';
}
function subtitle(item){
 if(item.Type==='Episode'){
  const numbers=[Number.isInteger(item.ParentIndexNumber)?'S'+item.ParentIndexNumber:'',Number.isInteger(item.IndexNumber)?'E'+item.IndexNumber:''].filter(Boolean).join(' ');
  return [numbers,item.Name].filter(Boolean).join(' · ');
 }
 if(['Program','LiveTvProgram'].includes(item.Type))return item.EpisodeTitle||'';
 return [item.AlbumArtist||item.Artists?.join(', ')||item.ProductionYear,item.Album].filter(Boolean).join(' · ');
}
function artwork(item,landscape=false){
 const valid=value=>typeof value==='string'&&/^(?:[a-f0-9]{32}|[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12})$/i.test(value)&&!/^0+$/.test(value.replaceAll('-',''));
 const episode=landscape&&item.Type==='Episode'&&valid(item.Id)?[{id:item.Id.replaceAll('-','').toLowerCase(),type:'Primary'}]:[];
 const series=item.Type==='Episode',owner=series?(valid(item.SeriesId)?item.SeriesId:valid(item.ParentThumbItemId)?item.ParentThumbItemId:null):item.Id;
 if(!valid(owner))return episode;
 const key=owner.replaceAll('-','').toLowerCase();
 return episode.concat((landscape?['Thumb','Backdrop','Primary']:['Primary','Thumb','Backdrop']).map(type=>({id:key,type})));
}
const normalize=value=>String(value||'').normalize('NFKD').toLowerCase().replace(/\p{M}/gu,'').replace(/[^\p{L}\p{N}]+/gu,' ').trim();
// Related-title groups describe this result set only. Provider IDs and real
// box-set membership stay on their original records.
function titleFamily(works,query){
 const key=normalize(query);
 if(!key.includes(' '))return null;
 const groups=new Map(),members=[],needle=' '+key+' ';
 for(const work of works){
  if(!['movie','series'].includes(work.type))continue;
  const words=' '+normalize(work.title)+' ',position=words.indexOf(needle);
  if(position<0)continue;
  members.push(work);
  const prefix=words.slice(0,position).trim();
  if(!prefix||prefix.split(' ').length>3)continue;
  if(!groups.has(prefix))groups.set(prefix,[]);
  groups.get(prefix).push(work);
 }
 // Alternate encodings, remakes and a single similar sequel should
 // keep their original Play and Request actions directly reachable.
 if(new Set(members.map(work=>normalize(work.title))).size<3)return null;
 const sections=[{key:'all',label:'All titles',members}];
 for(const [prefix,items] of groups)if(items.length>1){
  const label=items[0].title.trim().split(/\s+/).slice(0,(prefix+' '+key).split(' ').length).join(' ');
  sections.push({key:'series:'+prefix,label,members:items});
 }
 for(const [type,label] of [['movie','Movies'],['series','TV shows']]){
  const titles=members.filter(work=>work.type===type);
  if(titles.length&&titles.length<members.length)sections.push({key:type,label,members:titles});
 }
 return {title:query.trim(),sections,members};
}
// A group is presentation only. Opening a copy always uses its own source record.
function rankedWorks(entries,query='',sort='relevance'){
 const groups=[],byID=new Map(),fallback=new Map();
 const label=normalize(query);
 const rank=(title,needle=label)=>{
  const name=normalize(title);
  if(!needle)return 0;
  const words=needle.split(' ').filter(Boolean);
  if(name===needle)return 0;
  if(name.startsWith(needle+' '))return 1;
  if(name.startsWith(needle))return 2;
  if((' '+name+' ').includes(' '+needle+' '))return 3;
  if(words.every(word=>name.split(' ').some(token=>token.startsWith(word))))return 4;
  return name.includes(needle)?5:6;
 };
 const hierarchy=type=>({series:0,movie:0,artist:0,musicartist:0,season:1,album:1,musicalbum:1,release:1,releaseGroup:1,releasegroup:1,episode:2,audio:2,recording:2})[type]??3;
 const identity=value=>/^(?:[a-f\d]{32}|[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12})$/i.test(value||'')?value.replaceAll('-','').toLowerCase():value;
 const episode=/\b(?:s(?:eason)?\s*0*(\d{1,3})\s*)?e(?:pisode)?\s*0*(\d{1,4})\b/i.exec(query);
 const season=episode?null:/\bs(?:eason)?\s*0*(\d{1,3})\b/i.exec(query),selector=episode||season;
 const remaining=selector?normalize(query.replace(selector[0],' ')):'';
 const context=media=>[media.SeriesName,media.Album,media.AlbumArtist,...(media.Artists||[])].filter(Boolean).join(' ');
 const matchesEpisode=media=>episode&&media?.Type==='Episode'&&media.IndexNumber===Number(episode[2])&&(!episode[1]||media.ParentIndexNumber===Number(episode[1]));
 const entryRank=entry=>{
  if(!label)return 0;
  const direct=rank(entry.title),media=entry.libraryItem;
  if(selector&&media){
   const selected=episode?matchesEpisode(media):media.Type==='Season'&&media.IndexNumber===Number(season[1]);
   if(selected&&(!remaining||rank(entry.title+' '+context(media),remaining)<6))return -1;
   return direct<6?direct:14;
  }
  if(direct<6)return direct;
  if(!media)return 14;
  const metadata=context(media),extra=Math.min(rank(entry.title+' '+metadata),rank(metadata+' '+entry.title));
  return extra<6?8+extra:14;
 };
 const common=new Set(['the','a','an','and','or','of','in','on','to','for','with','from','by']);
 const specific=entry=>{
  if(rank(entry.title)<6||entryRank(entry)===-1)return true;
  if(entryRank(entry)>=14)return false;
  const own=new Set(normalize(entry.title).split(' '));
  return label.split(' ').some(word=>!common.has(word)&&own.has(word));
 };
 const compatible=(a,b)=>Object.entries(b).every(([k,v])=>!a[k]||a[k]===v);
 const merge=(target,other)=>{
  target.entries.push(...other.entries);Object.assign(target.ids,other.ids);other.merged=true;
  for(const [k,v] of Object.entries(other.ids))byID.set(JSON.stringify([target.type,k,v]),target);
 };
 const seen=new Set();
 for(const entry of entries){
  const key=entry.libraryItem?'library|'+identity(entry.libraryItem.Id):entry.key;
  if(seen.has(key))continue;seen.add(key);
  const ids=entry.ids||{},type=entry.type,keys=Object.entries(ids).map(([k,v])=>JSON.stringify([type,k,v]));
  const hits=[...new Set(keys.map(key=>byID.get(key)).filter(Boolean))];
  const combined={...ids};
  const safe=hits.every(hit=>{if(!compatible(combined,hit.ids))return false;Object.assign(combined,hit.ids);return true;});
  let group=safe&&hits[0];
  if(!group){group={type,ids:{},entries:[]};groups.push(group);}
  if(safe){for(const other of hits.slice(1))merge(group,other);for(const key of keys)byID.set(key,group);}
  group.entries.push(entry);Object.assign(group.ids,ids);
 }
 // Permit a bibliographic match only when the entire same-title/year/type set agrees.
 for(const group of groups.filter(g=>!g.merged)){
  const keys=new Set(group.entries.filter(e=>['movie','series'].includes(e.type)&&/^\d{4}$/.test(e.year)&&!e.ambiguous).map(e=>JSON.stringify([e.type,normalize(e.title),e.year])));
  if(keys.size!==1||group.entries.some(e=>e.ambiguous))continue;
  const [key]=keys;if(!fallback.has(key))fallback.set(key,[]);fallback.get(key).push(group);
 }
 for(const bucket of fallback.values()){
  const ids={};
  if(bucket.length<2||!bucket.every(g=>{if(!compatible(ids,g.ids))return false;Object.assign(ids,g.ids);return true;}))continue;
  for(const other of bucket.slice(1))merge(bucket[0],other);
 }
 let results=groups.filter(g=>!g.merged).map(g=>{
  g.entries.sort((a,b)=>a.priority-b.priority||Number(!!b.year)-Number(!!a.year)||a.source.localeCompare(b.source)||a.key.localeCompare(b.key));
  const first=g.entries[0];
  return {...g,matchedChildren:[],support:new Set(g.entries.map(e=>e.source)).size,providerRank:Math.min(...g.entries.map(e=>e.providerRank??Number.MAX_SAFE_INTEGER)),queued:g.entries.some(e=>e.queued),title:first.title,year:g.entries.find(e=>e.year)?.year||'',rank:Math.min(...g.entries.map(entryRank)),first};
 });
 if(sort==='relevance'&&label){
  const library=new Map(),parents=new Map();
  for(const work of results)for(const entry of work.entries)if(entry.libraryItem)library.set(identity(entry.libraryItem.Id),{work,entry});
  const links=media=>{
   const values=[];
   if(['Episode','Season'].includes(media.Type))values.push([media.SeriesId,'Series']);
   if(media.Type==='Episode')values.push([media.SeasonId,'Season']);
   if(media.Type==='Audio')values.push([media.AlbumId,'MusicAlbum']);
   if(['Audio','MusicAlbum'].includes(media.Type))for(const artist of media.ArtistItems||[])values.push([artist.Id,'MusicArtist']);
   return values;
  };
  for(const work of results){
   const children=work.entries.filter(entry=>entry.libraryItem),targets=children.map(entry=>{
    if(specific(entry))return null;
    const candidates=links(entry.libraryItem).map(([id,type])=>{const parent=library.get(identity(id));return parent?.entry.libraryItem.Type===type?parent:null;})
     .filter(parent=>parent&&parent.work!==work&&entryRank(parent.entry)<14)
     .sort((a,b)=>entryRank(a.entry)-entryRank(b.entry)||hierarchy(a.work.type)-hierarchy(b.work.type)||a.entry.key.localeCompare(b.entry.key));
    return candidates[0]?.work||null;
   });
   if(targets.length&&targets[0]&&targets.every(parent=>parent===targets[0]))parents.set(work,targets[0]);
  }
  for(const [child,destination]of parents){
   let parent=destination;const visited=new Set([child]);
   while(parents.has(parent)&&!visited.has(parent)){visited.add(parent);parent=parents.get(parent);}
   if(!visited.has(parent))parent.matchedChildren.push(...child.entries);
  }
  results=results.filter(work=>!parents.has(work));
 }
 const titleOrder=(a,b)=>a.title.localeCompare(b.title,undefined,{sensitivity:'base',numeric:true});
 return results.sort((a,b)=>{
  if(sort==='titleAsc'||sort==='titleDesc')return (sort==='titleAsc'?1:-1)*titleOrder(a,b)||a.first.key.localeCompare(b.first.key);
  if(sort==='newest'&&a.year!==b.year)return b.year.localeCompare(a.year);
  return a.rank-b.rank||Number(b.first.priority===0)-Number(a.first.priority===0)||hierarchy(a.type)-hierarchy(b.type)||Number(b.queued)-Number(a.queued)||a.first.priority-b.first.priority||b.support-a.support||a.providerRank-b.providerRank||titleOrder(a,b)||b.year.localeCompare(a.year)||a.first.key.localeCompare(b.first.key);
 });
}
globalThis.BluefinBrowse={createWindow,title,subtitle,artwork,rankedWorks,titleFamily};
if(typeof module!=='undefined'&&module.exports)module.exports=globalThis.BluefinBrowse;
})();
