'use strict';
// Execute the production timeline helpers without loading SceneGraph XML.
// Invoke with the open-source brs runner on PATH, or pass its executable path.
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),{spawnSync}=require('node:child_process');
const root=path.resolve(__dirname,'../roku');
const source=fs.readFileSync(path.join(root,'components/BluefinScene.brs'),'utf8');
const selected=['libraryPlaybackTimeline','singSeconds'].map(name=>{
  const match=source.match(new RegExp('^function '+name+'\\([^]*?^end function','mi'));
  if(!match)throw Error('Missing production playback helper '+name);return match[0];
}).join('\n\n');
const scratch=fs.mkdtempSync(path.join(os.tmpdir(),'bluefin-roku-timeline-'));
try{
  fs.writeFileSync(path.join(scratch,'helpers.brs'),selected);
  fs.copyFileSync(path.join(root,'tests/playback-timeline-cases.brs'),path.join(scratch,'tests.brs'));
  const test=spawnSync(process.argv[2]||'brs',['--root',scratch,path.join(scratch,'helpers.brs'),path.join(scratch,'tests.brs')],{encoding:'utf8',timeout:15000});
  process.stdout.write(test.stdout||'');process.stderr.write(test.stderr||'');
  if(test.error)throw test.error;
  if(test.status!==0||!test.stdout.includes('PLAYBACK_TIMELINE_OK')||test.stdout.includes('FAIL '))process.exitCode=1;
}finally{fs.rmSync(scratch,{recursive:true,force:true});}
