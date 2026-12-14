(function(root){
'use strict';
const uuid=/^(?:[a-f0-9]{32}|[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12})$/i;
const number=/^[1-9][0-9]{0,14}$/;
function identity(value){if(typeof value!=='string'||!uuid.test(value))throw Error('Invalid library relationship identity.');return value.replace(/-/g,'').toLowerCase();}
function provider(item,key){const entry=Object.entries(item?.ProviderIds||{}).find(([name])=>name.toLowerCase()===key.toLowerCase());return entry&&typeof entry[1]==='string'&&number.test(entry[1])?entry[1]:null;}
function reference(value){if(!value||value.id?.kind!=='tmdbCollection'||!number.test(String(value.id.value))||!Number.isSafeInteger(Number(value.id.value))||typeof value.title!=='string'||!value.title.trim()||value.title.length>256)throw Error('Invalid film-series relationship.');return value;}
function page(value,type,start,limit){
 const rows=value?.Items,total=value?.TotalRecordCount;
 if(!Array.isArray(rows)||!Number.isSafeInteger(total)||total<0||total>1000000||rows.length>limit||
 (!rows.length&&start<total)||(rows.length&&start+rows.length>total))throw Error('The library returned an incomplete relationship page.');
 const seen=new Set();
 for(const item of rows){const key=identity(item?.Id);if(item.Type!==type||seen.has(key))throw Error('Invalid relationship members.');seen.add(key);}
 return {Items:rows,TotalRecordCount:total};
}
function create({get,user,current}){
 identity(user);if(typeof get!=='function'||typeof current!=='function')throw Error('Missing relationship account.');
 async function read(path,query=[]){current();const value=await get(path,query);current();return value;}
 async function item(value){const key=identity(value);try{const row=await read('Users/'+user+'/Items/'+key,[['Fields','SeriesName,SeriesId,SeasonId,ParentId,ProviderIds']]);if(identity(row?.Id)!==key)throw Error('The library returned a different item.');return row;}catch(error){if(error.status===404)return null;throw error;}}
 async function series(value){
  const row=await item(value.Id);if(!row)return null;
  if(row.Type==='Series')return row;if(!['Episode','Season'].includes(row.Type))return null;
  const ancestors=await read('Items/'+identity(row.Id)+'/Ancestors',[['UserId',user]]);
  if(!Array.isArray(ancestors)||ancestors.length>128)throw Error('Invalid series ancestry.');
  const ancestor=ancestors.find(parent=>parent?.Type==='Series');
  const key=ancestor?.Id||row.SeriesId;if(!key)return null;
  const result=await item(key);return result?.Type==='Series'?result:null;
 }
 const paging=(start,limit)=>{if(!Number.isSafeInteger(start)||start<0||start>1000000||!Number.isSafeInteger(limit)||limit<1||limit>200)throw Error('Invalid relationship page.');return [['UserId',user],['Fields','Overview,SeriesName,SeriesId,SeasonId,ParentId,ProviderIds'],['StartIndex',start],['Limit',limit]];};
 async function seasons(seriesId,start=0,limit=60){
  paging(start,limit);const value=await read('Shows/'+identity(seriesId)+'/Seasons',[['UserId',user],['Fields','Overview,SeriesId,SeasonId,ParentId']]);
  if(!Array.isArray(value?.Items)||value.Items.length>4096||value.TotalRecordCount!==value.Items.length)throw Error('The library did not return every season.');
  return page({Items:value.Items.slice(start,start+limit),TotalRecordCount:value.Items.length},'Season',start,limit);
 }
 async function episodes(seriesId,seasonId,start=0,limit=60){
  const query=paging(start,limit);if(seasonId)query.push(['SeasonId',identity(seasonId)]);
  return page(await read('Shows/'+identity(seriesId)+'/Episodes',query),'Episode',start,limit);
 }
 async function collections(itemId,start=0,limit=60){return page(await read('Items/'+identity(itemId)+'/Collections',paging(start,limit)),'BoxSet',start,limit);}
 async function members(collectionId,exclude,start=0,limit=60,franchise=false){
  const query=paging(start,limit).concat([['IncludeItemTypes','Movie'],['Recursive',true],['CollapseBoxSetItems',false],['SortBy','PremiereDate,SortName'],['SortOrder','Ascending']]);
  if(franchise){if(!number.test(String(collectionId)))throw Error('Invalid film-series identity.');query.push(['AnyProviderIdEquals','TmdbCollection.'+collectionId]);}
  else query.push(['ParentId',identity(collectionId)]);
  if(exclude)query.push(['ExcludeItemIds',identity(exclude)]);
  const value=page(await read('Users/'+user+'/Items',query),'Movie',start,limit);
  if(value.Items.some(row=>exclude&&identity(row.Id)===identity(exclude)||franchise&&provider(row,'TmdbCollection')!==String(collectionId)))throw Error('The library did not apply the exact film-series relationship.');
  return value;
 }
 async function owned(movieId,start=0,limit=60){
  if(!number.test(String(movieId)))throw Error('Invalid catalog movie identity.');
  const query=paging(start,limit).concat([['IncludeItemTypes','Movie'],['Recursive',true],['CollapseBoxSetItems',false],['AnyProviderIdEquals','Tmdb.'+movieId]]);
  const value=page(await read('Users/'+user+'/Items',query),'Movie',start,limit);
  if(value.Items.some(row=>provider(row,'Tmdb')!==String(movieId)))throw Error('The library did not apply the exact movie identity.');
  return value;
 }
 async function franchise(movie){
  const row=await item(movie.Id);if(!row||row.Type!=='Movie')return null;
  const collection=provider(row,'TmdbCollection');if(collection)return reference({id:{kind:'tmdbCollection',value:Number(collection)},title:'Film series'});
  const tmdb=provider(row,'Tmdb');if(!tmdb)return null;
  const record=await read('Bluefin/Catalog/Details/movie/'+tmdb);
  if(record?.id?.kind!=='tmdbMovie'||String(record.id.value)!==tmdb)throw Error('The catalog returned a different movie.');
  return record.movieCollection?reference(record.movieCollection):null;
 }
 async function catalog(collection,start=0,limit=60){
  reference(collection);paging(start,limit);
  const value=await read('Bluefin/Catalog/MovieCollections/'+collection.id.value,[['startIndex',start],['limit',limit]]);
  reference(value?.collection);
  const total=value?.totalResults,rows=value?.results,end=start+(rows?.length||0);
  if(String(value.collection.id.value)!==String(collection.id.value)||!Array.isArray(rows)||rows.length>limit||!Number.isSafeInteger(total)||total<0||total>4096||
  (!rows.length&&start<total)||(rows.length&&end>total)||(value.nextStartIndex??null)!==(end<total?end:null)||
  rows.some(row=>row?.id?.kind!=='tmdbMovie'||!number.test(String(row.id.value))||typeof row.title!=='string'||!row.title.trim()||
    row.movieCollection&&String(row.movieCollection.id?.value)!==String(collection.id.value)))throw Error('Invalid film-series catalog page.');
  return value;
 }
 async function all(fetch){let start=0,result=[],seen=new Set();for(;;){current();const value=await fetch(start,60);current();for(const row of value.Items){const key=identity(row.Id);if(seen.has(key))throw Error('The relationship changed while loading. Try again.');seen.add(key);result.push(row);}start+=value.Items.length;if(start>=value.TotalRecordCount)return result;if(!value.Items.length)throw Error('The relationship page did not advance.');}}
 return {series,seasons,episodes,collections,members,owned,franchise,catalog,all};
}
const api=Object.freeze({create,identity,reference});root.BluefinRelationships=api;
if(typeof module!=='undefined'&&module.exports)module.exports=api;
})(typeof window==='object'?window:globalThis);
