const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm'),fs=require('node:fs'),path=require('node:path');
const {webcrypto}=require('node:crypto');
const source=name=>fs.readFileSync(path.join(__dirname,'..',name),'utf8');
function platform(){
 const events=[],context=vm.createContext({crypto:webcrypto,TextEncoder,TextDecoder,Uint8Array,ArrayBuffer,URL,
  location:new URL('https://bluefin.test/web/bluefin/'),isSecureContext:true,navigator:{},
  document:{addEventListener(){}},addEventListener(){},dispatchEvent:event=>events.push(event),
  CustomEvent:class{constructor(type,options){this.type=type;this.detail=options?.detail;}},setTimeout,clearTimeout});
 vm.runInContext(source('mesh-platform.js').replace(/\bexport /g,'')+
  '\nglobalThis.api={loadMeshApprovalOutbox,saveMeshApprovalOutbox,loadMeshLibraryLinks,saveMeshLibraryLinks,loadMeshVault,saveMeshVault,selectMeshStorage,clearEphemeralMeshVault,notifyLibraryLinked,recentMeshArt};',context);
 return {api:context.api,context,events};
}
test('library request custody retains exact receipt and rejects stale replacement independently of account',async()=>{
 const {api}=platform();
 const first=JSON.stringify({version:1,requestId:'a'.repeat(64),route:{originalPins:'saved'},registrationId:null});
 const registered=JSON.stringify({version:1,requestId:'a'.repeat(64),route:{originalPins:'saved'},registrationId:'b'.repeat(64)});
 assert.deepEqual(JSON.parse(await api.loadMeshLibraryLinks()),{revision:0,value:null});
 await api.saveMeshLibraryLinks(0,first);
 await api.saveMeshVault(0,'separate current account');
 await api.saveMeshLibraryLinks(1,registered);
 await assert.rejects(api.saveMeshLibraryLinks(1,first),/changed/);
 assert.deepEqual(JSON.parse(await api.loadMeshLibraryLinks()),{revision:2,value:registered});
 assert.equal(JSON.parse(await api.loadMeshVault()).value,'separate current account');
});
test('a pending library request cannot silently change its storage owner',async()=>{
 const {api}=platform();
 await api.saveMeshLibraryLinks(0,'{"requestId":"stable operation"}');
 await assert.rejects(api.selectMeshStorage(true),/saved library connections/);
 assert.equal(JSON.parse(await api.loadMeshLibraryLinks()).value,'{"requestId":"stable operation"}');
});
test('temporary lifecycle clears the exact journal only on explicit page retirement',async()=>{
 const {api,events}=platform();
 await api.saveMeshLibraryLinks(0,'saved receiver approval receipt');
 api.notifyLibraryLinked();
 assert.equal(events.at(-1).type,'bluefin-library-linked');
 assert.equal(events.at(-1).detail.remembered,false);
 assert.equal(JSON.parse(await api.loadMeshLibraryLinks()).value,'saved receiver approval receipt');
 api.clearEphemeralMeshVault();
 assert.deepEqual(JSON.parse(await api.loadMeshLibraryLinks()),{revision:2,value:null});
});
test('startup restoration never creates a persistent identity on a fresh browser',async()=>{
 let opens=0;
 const context=vm.createContext({crypto:webcrypto,TextEncoder,TextDecoder,Uint8Array,ArrayBuffer,URL,
  location:new URL('https://bluefin.test/web/bluefin/'),isSecureContext:true,navigator:{},setTimeout,clearTimeout,
  indexedDB:{databases:async()=>[],open(){opens++;throw Error('must not create storage');}}});
 vm.runInContext(source('device-links-platform.js').replace(/\bexport /g,'')+
  '\nglobalThis.restore=hasRememberedDeviceLinkVault;',context);
 assert.equal(await context.restore(),false);
 assert.equal(opens,0);
});
test('Wasm None clears an empty journal without losing revision checks or sibling records',async()=>{
 const {api}=platform();
 for(const name of ['Vault','ApprovalOutbox','LibraryLinks']){
  const save=api['saveMesh'+name], load=api['loadMesh'+name];
  await save(0,undefined);
  assert.deepEqual(JSON.parse(await load()),{revision:1,value:null});
  await save(1,'active');
  await assert.rejects(save(1,undefined),/changed/);
  await assert.rejects(save(2,''));
  assert.equal(JSON.parse(await load()).value,'active');
  await save(2,undefined);
  assert.deepEqual(JSON.parse(await load()),{revision:3,value:null});
 }
});

test('private artwork is temporary, bounded and scoped to its library and account',async()=>{
 const {api,context,events}=platform();
 const slots=new Map();
 function request(result) {
  const op={result};
  queueMicrotask(()=>op.onsuccess());
  return op;
 }
 const vault={
  get:key=>request(slots.get(key)),
  put:(value,key)=>{slots.set(key,value);return request(key);}
 };
 context.indexedDB={open:()=>request({transaction:()=>({objectStore:()=>vault})})};
 const makeKey=()=>webcrypto.subtle.generateKey({name:'AES-GCM',length:256},false,['encrypt','decrypt']);
 const owner={namespace:'test',libraryKey:await makeKey()};
 context.bluefinConnectStorage=owner;
 let now=100;
 context.Date={now:()=>now};
 const id='a'.repeat(64),other='aaaa'+'b'.repeat(60),bytes=Uint8Array.of(10,20,30);
 await api.recentMeshArt(id,bytes);
 assert.equal(slots.size,0);
 await api.selectMeshStorage(true);
 await api.recentMeshArt(id,new Uint8Array(160*1024+1));
 assert.equal(slots.size,0);
 await api.recentMeshArt(id,bytes);
 assert.equal(slots.size,1);
 assert.notDeepEqual(new Uint8Array([...slots.values()][0].bytes),bytes);
 assert.deepEqual(await api.recentMeshArt(id),bytes);
 assert.equal(await api.recentMeshArt(other),undefined);
 context.bluefinConnectStorage={...owner,libraryKey:await makeKey()};
 assert.equal(await api.recentMeshArt(id),undefined);
 context.bluefinConnectStorage={...owner,temporary:true};
 assert.equal(await api.recentMeshArt(id),undefined);
 context.bluefinConnectStorage=owner;
 await api.recentMeshArt(other,bytes);
 assert.equal(slots.size,1);
 assert.equal(await api.recentMeshArt(id),undefined);
 assert.deepEqual(await api.recentMeshArt(other),bytes);
 const wide = new Uint8Array(256*1024).fill(19)
 await api.recentMeshArt(id,wide,true)
 assert.deepEqual(await api.recentMeshArt(id,undefined,true),wide)
 assert.deepEqual(await api.recentMeshArt(other),bytes)
 await api.recentMeshArt(id,new Uint8Array(768*1024+1),true)
 assert.deepEqual(await api.recentMeshArt(id,undefined,true),wide)
 now+=3600000;
 assert.equal(await api.recentMeshArt(id,undefined,true),undefined)
 assert.equal(await api.recentMeshArt(other),undefined);
 assert.equal(events.length,0);
});
