// Disposable test credential only. The native interoperability test invokes
// this file on a generated request, never on a real user's authorization.
import {authorize,encode} from '../approval/grant.mjs'
import assert from 'node:assert/strict'
const origin='https://remote.example'
const text=s=>new TextEncoder().encode(s)
const sha=async b=>new Uint8Array(await crypto.subtle.digest('SHA-256',b))
function mock(changes={}) {
  return async ({publicKey:p})=>{
    assert.equal(p.userVerification,'required')
    assert.equal(p.rpId,'remote.example')
    assert.deepEqual(p.extensions.prf.eval.first,text('bluefin/library-return/1 '+origin))
    const auth=new Uint8Array(37)
    auth.set(await sha(text(changes.rp??p.rpId)))
    auth[32]=changes.flags??5
    const first=new Uint8Array(32).fill(changes.seed??9)
    return {
      type:'public-key', rawId:Uint8Array.of(241,255,254,1,changes.id??2),
      response:{authenticatorData:auth,clientDataJSON:text(JSON.stringify({
        type:'webauthn.get',origin,challenge:encode(p.challenge),...changes.client
      }))},
      getClientExtensionResults:()=>({prf:{results:{first:first.buffer}}})
    }
  }
}
const pin=await authorize(null,origin,mock())
const input=process.argv[2]
if(input==='pin'){
  process.stdout.write(Buffer.from(pin,'hex'))
}else if(input){
  process.stdout.write(await authorize(Buffer.from(input,'hex'),origin,mock()))
}else{
  const req=new Uint8Array(230)
  req.set(text('BFR1'))
  req[5]=3
  req.set(Buffer.from(pin,'hex'),6)
  for(let i=0;i<6;i++)req.fill(i+1,38+i*32,70+i*32)
  const viewer=await authorize(req,origin,mock())
  const other=req.slice()
  other[4]=1
  other[229]++
  const host=await authorize(other,origin,mock())
  assert.deepEqual(host.slice(32,64),await sha(viewer.slice(32,64)))
  assert.deepEqual(viewer.slice(64,96),await sha(host.slice(64,96)))
  assert.notDeepEqual(host.slice(0,32),viewer.slice(0,32))
  for(const i of [5,38,70,102,134,166]){
    const changed=req.slice()
    changed[i]^=1
    const a=await authorize(changed,origin,mock())
    assert.notDeepEqual(a.slice(32,64),viewer.slice(32,64))
    assert.notDeepEqual(a.slice(64,96),viewer.slice(64,96))
  }
  for(const change of [{seed:1},{seed:0},{id:3},{flags:4},{flags:1},{rp:'other.example'},
    {client:{type:'webauthn.create'}},{client:{origin:'https://other.example'}},
    {client:{crossOrigin:true}},{client:{challenge:'old'}}]){
    await assert.rejects(authorize(req,origin,mock(change)))
  }
  for(const i of [0,4,5,6]){
    const changed=req.slice()
    changed[i]=255
    await assert.rejects(authorize(changed,origin,mock()))
  }
  await assert.rejects(authorize(req.slice(0,229),origin,mock()))
  await assert.rejects(authorize(req,'http://remote.example',mock()))
  console.log('Browser grant scope, role commitments, credential, origin, freshness and malformed response checks passed')
}
