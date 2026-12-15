import {test} from 'node:test';
import assert from 'node:assert/strict';
import {selectPublicItem,libraryItemOnSelection} from './catalog-selection.mjs';

test('public video card starts the admitted player once without opening details',async()=>{
  for(const kind of ['movie','episode','musicVideo','tvChannel']){
    const item={kind,hasChildren:false,permittedActions:['play']};let starts=0,details=0;
    await selectPublicItem({visible:value=>value===item},item,async value=>{assert.equal(value,item);starts++;},()=>details++);
    assert.equal(starts,1);assert.equal(details,0);
  }
});
test('unavailable videos never start and containers or handoff-only media retain details',async()=>{
  let starts=0,details=0;const play=()=>starts++,show=()=>details++;
  await assert.rejects(selectPublicItem({visible:()=>false},{kind:'movie',permittedActions:['play']},play,show),/no longer available/);
  for(const item of [{kind:'movie',hasChildren:true,permittedActions:['play']},{kind:'movie',permittedActions:['openSource']},{kind:'book',permittedActions:['read']},{kind:'audio',permittedActions:['play']},{kind:'youtube',permittedActions:['openSource']}])await selectPublicItem({visible:()=>true},item,play,show);
  assert.equal(starts,0);assert.equal(details,5);
});

test('library folders remain browsable even when their type can also describe video',()=>{
  for(const Type of ['Movie','Episode','Video','MusicVideo','Trailer','Audio','TvChannel']){
    assert.equal(libraryItemOnSelection({Type}),true);
    assert.equal(libraryItemOnSelection({Type,IsFolder:true}),false);
  }
  for(const Type of ['Series','Season','MusicAlbum','MusicArtist','Playlist','LiveTvChannel'])assert.equal(libraryItemOnSelection({Type}),false);
});
