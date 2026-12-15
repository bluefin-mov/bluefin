const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createWindow,title,subtitle,artwork,rankedWorks}=require('../browse-window.js');
const series='11111111111141118111111111111111',episode='22222222222242228222222222222222';
test('episode presentation uses the series and retains exact episode identity',()=>{
 const item={Id:episode,Type:'Episode',Name:'The Big Quiet',SeriesName:'The Adventures of Pete & Pete',SeriesId:series,ParentIndexNumber:2,IndexNumber:4};
 assert.equal(title(item),'The Adventures of Pete & Pete');assert.equal(subtitle(item),'S2 E4 · The Big Quiet');
 assert.deepEqual(artwork(item,true),[{id:episode,type:'Primary'},{id:series,type:'Thumb'},{id:series,type:'Backdrop'},{id:series,type:'Primary'}]);
 assert.equal(item.Id,episode);
 assert.deepEqual(artwork({...item,SeriesId:undefined}),[]);
});
test('movies keep their own title and art; guide episodes stay secondary',()=>{
 const movie={Id:episode,Type:'Movie',Name:'Ocean Crossing',ProductionYear:2026};
 assert.equal(title(movie),'Ocean Crossing');assert.equal(artwork(movie,true)[0].id,episode);
 assert.equal(title({Type:'LiveTvProgram',Name:'Chicago P.D.',EpisodeTitle:'Closure'}),'Chicago P.D.');
 assert.equal(subtitle({Type:'LiveTvProgram',Name:'Chicago P.D.',EpisodeTitle:'Closure'}),'Closure');
});
test('long browsing retains four ranges and fetches evicted ranges again',async()=>{
 const calls=[],window=createWindow(async(start,size)=>{calls.push(start);return {Items:Array.from({length:size},(_,i)=>({Id:String(start+i+1)})),TotalRecordCount:1200};},{size:20,maxPages:4});
 for(let start=0;start<1200;start+=20){window.desired=[start,start+20];await window.request(start);assert(window.pages.size<=4);assert(window.items().length<=80);}
 assert.equal(window.at(0),undefined);window.ensure(0,20);await Promise.all(window.pending.values());
 assert.equal(window.at(0).Id,'1');assert.equal(calls.filter(start=>start===0).length,2);
 assert.equal(window.count(),1200);
});
test('late replies cannot repopulate a retired account/query',async()=>{
 let release,current=true,changes=0;
 const window=createWindow(()=>new Promise(resolve=>release=resolve),{current:()=>current,changed:()=>changes++});
 const pending=window.request(0);await Promise.resolve();current=false;
 release({Items:[{Id:'old'}],TotalRecordCount:1});await pending;
 assert.equal(window.pages.size,0);assert.equal(changes,0);
});
test('in-flight ranges deduplicate and transport errors retry without skipping',async()=>{
 let fail=true,calls=0;
 const window=createWindow(async()=>{calls++;if(fail)throw Error('offline');return {Items:[{Id:'one'}],TotalRecordCount:1};});
 const first=window.request(0),same=window.request(0);assert.equal(first,same);await first;
 assert.equal(calls,1);assert.equal(window.next,0);assert.equal(window.errors.size,1);
 fail=false;await window.retry();assert.equal(window.at(0).Id,'one');assert.equal(window.errors.size,0);
});
test('a server-clamped range resumes at the consumed offset',async()=>{
 const calls=[],window=createWindow(async start=>{calls.push(start);return {Items:[{Id:String(start+1)},{Id:String(start+2)}],TotalRecordCount:10};},{size:60});
 await window.request(0);window.ensure(0,6);await Promise.all(window.pending.values());
 assert.deepEqual(calls,[0,2]);assert.equal(window.next,4);
});
test('empty tail stops loading and stopped windows release resident rows',async()=>{
 let calls=0;
 const window=createWindow(async()=>{calls++;return {Items:[],TotalRecordCount:100};});
 await window.request(0);window.ensure(0,60);assert.equal(window.count(),0);assert.equal(calls,1);
 window.pages.set(0,{items:[{Id:'private'}],raw:1});window.stop();assert.equal(window.items().length,0);
});

test('one ranked card retains copies, remakes, separate media types and conflicting IDs',()=>{
 const row=(key,title,type,year,ids,priority=3)=>({key,title,type,year,ids,priority,source:key});
 const rows=[
  row('one','Stella and Sam','series','2011',{tvmaze:'47'}),
  row('tvmaze','Stella','series','2005',{tvmaze:'41',imdb:'tt0443409'}),
  row('library','Stella','series','2005',{tmdb:'4670',imdb:'tt0443409'},0),
  row('discovery','Stella','series','2005',{},2),
  row('remake','Stella','series','2012',{tvmaze:'40'}),
  row('film','Stella','movie','2005',{tmdb:'4670'}),
  row('yearless','Stella','series','',{}),
 ];
 for(const input of [rows,[...rows].reverse()]){
  const works=rankedWorks(input,'stellá');
  assert.equal(works.length,5);assert.equal(works[0].first.key,'library');
  assert.deepEqual(works[0].entries.map(item=>item.key),['library','discovery','tvmaze']);
  assert.equal(works.at(-1).first.key,'one');
 }
 const conflict=row('conflict','Stella','series','2005',{tmdb:'9999'});
 assert.equal(rankedWorks([...rows,conflict],'Stella').length,7);
});

test('equally exact titles use corroborating sources and retain the year from a known copy',()=>{
 const item=(source,year,ids,providerRank)=>({key:source,title:'Example',type:'series',priority:3,source,year,ids,providerRank});
 const input=[item('catalog A','2003',{tmdb:'456'},0),item('catalog B','',{imdb:'tt2345678'},1),
  item('catalog C','2002',{imdb:'tt2345678',tmdb:'123'},0),item('catalog D','2002',{tmdb:'123'},1)];
 const [first,second]=rankedWorks(input,'Example');
 assert.equal(first.first.year,'2002');assert.equal(first.support,3);assert.equal(second.year,'2003');
});

function libraryWork(media){return {key:'library|'+media.Id,title:media.Name,
 type:({MusicArtist:'artist',MusicAlbum:'album',Audio:'recording'})[media.Type]||media.Type.toLowerCase(),
 priority:0,source:'Your library',libraryItem:media};}

test('broad show search collapses linked children into the returned show without inventing parents',()=>{
 const show={Id:series,Name:'Harbor Lights',Type:'Series'},child={Id:episode,Name:'The Storm',Type:'Episode',SeriesName:show.Name,SeriesId:series};
 const sameName={...child,Id:'other',SeriesId:'other-show'};
 const rows=rankedWorks([child,sameName,show].map(libraryWork),'Harbor Lights');
 assert.deepEqual(rows.map(work=>work.first.libraryItem.Id),[series,'other']);
 assert.equal(rows[0].entries[0].libraryItem,show);
 assert.deepEqual(rows[0].matchedChildren.map(entry=>entry.libraryItem.Id),[episode]);
 assert.equal(rankedWorks([libraryWork(child)],'Harbor Lights').length,1);
 for(const sort of ['titleAsc','titleDesc','newest'])assert.equal(rankedWorks([child,show].map(libraryWork),'Harbor Lights',sort).length,2);
});

test('specific episode names and actual episode numbers remain directly reachable alongside the show',()=>{
 const show={Id:series,Name:'Harbor Lights',Type:'Series'},child={Id:episode,Name:'The Storm',Type:'Episode',SeriesName:show.Name,SeriesId:series,ParentIndexNumber:2,IndexNumber:3};
 const other={...child,Id:'other',Name:'Another Day',IndexNumber:4};
 for(const query of ['The Storm','Harbor Lights The Storm','Harbor Lights S02E03','Harbor Lights season 2 episode 3','episode 3']){
  const rows=rankedWorks([show,other,child].map(libraryWork),query);
  assert.equal(rows[0].first.libraryItem.Id,episode,query);
  assert(rows.some(work=>work.first.libraryItem.Id===series),query);
 }
 const named={...child,Name:show.Name};
 assert.equal(rankedWorks([show,named].map(libraryWork),show.Name).length,2,'direct child title is retained');
});

test('an explicit season query retains the actual season and folds its episodes into that destination',()=>{
 const show={Id:series,Name:'Harbor Lights',Type:'Series'},season={Id:'season',Name:'Season 2',Type:'Season',SeriesId:series,SeriesName:show.Name,IndexNumber:2},
  child={Id:episode,Name:'The Storm',Type:'Episode',SeriesName:show.Name,SeriesId:series,SeasonId:season.Id,ParentIndexNumber:2,IndexNumber:3};
 for(const query of ['Harbor Lights S02','Harbor Lights season 2']){
  const rows=rankedWorks([show,season,child].map(libraryWork),query);
  assert.equal(rows[0].first.libraryItem.Id,season.Id);
  assert.equal(rows[0].matchedChildren[0].libraryItem.Id,episode);
  assert.equal(rows.length,2);
 }
});

test('broad artist and album searches use real identity links and retain specific songs',()=>{
 const artist={Id:'artist',Name:'Aster',Type:'MusicArtist'},album={Id:'album',Name:'Nightfall',Type:'MusicAlbum',AlbumArtist:'Aster',ArtistItems:[{Id:'artist',Name:'Aster'}]},
  song={Id:'song',Name:'Beacon',Type:'Audio',Album:'Nightfall',AlbumId:'album',Artists:['Aster'],ArtistItems:album.ArtistItems};
 const entries=[song,album,artist].map(libraryWork),broad=rankedWorks(entries,'Aster');
 assert.deepEqual(broad.map(work=>work.first.libraryItem.Id),['artist']);
 assert.deepEqual(new Set(broad[0].matchedChildren.map(entry=>entry.libraryItem.Id)),new Set(['album','song']));
 for(const query of ['Beacon','Aster Beacon'])assert.equal(rankedWorks(entries,query)[0].first.libraryItem.Id,'song',query);
 const byAlbum=rankedWorks(entries,'Nightfall');
 assert.equal(byAlbum[0].first.libraryItem.Id,'album');assert.equal(byAlbum.length,2);
 assert.equal(rankedWorks([libraryWork({...song,AlbumId:undefined,ArtistItems:undefined}),libraryWork(artist)],'Aster').length,2);
 assert.equal(rankedWorks([libraryWork(song)],'Aster').length,1);
});

test('search deduplicates actual library IDs without merging distinct named artists',()=>{
 const artist={Id:series,Name:'Aster',Type:'MusicArtist'},duplicate={...artist,Id:'11111111-1111-4111-8111-111111111111'},other={...artist,Id:'different'};
 const rows=rankedWorks([artist,duplicate,other].map(libraryWork),'Aster');
 assert.equal(rows.length,2);assert.equal(rows.reduce((sum,work)=>sum+work.entries.length,0),2);
});

test('related titles keep provider identities, nested groups and exact episode results separate',()=>{
 const {titleFamily}=require('../browse-window.js');
 const titles=[['Star Wars','movie'],['LEGO Star Wars Holiday Special','movie'],['LEGO Star Wars Adventures','series'],
  ['Star Warsque','series'],['Star Wars','recording'],['Star Wars','episode']].map(([title,type])=>({title,type}));
 const group=titleFamily(titles,'star wars');
 assert.deepEqual(group.members,titles.slice(0,3));
 assert.deepEqual(group.sections.map(s=>s.label),['All titles','LEGO Star Wars','Movies','TV shows']);
 assert.equal(group.sections[1].members[1],titles[2]);
 assert.equal(titleFamily(titles,'star wars holiday special'),null);
 assert.equal(titleFamily(titles,'star wars s03e02'),null);
 assert.equal(titleFamily(titles,'star'),null);
});
