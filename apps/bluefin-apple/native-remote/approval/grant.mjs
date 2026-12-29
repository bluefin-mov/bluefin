// Separate origin- and credential-specific keys. Neither is a vault key.
// The personal WebAuthn PRF input matches Bluefin's existing vault.js.
const text = s => new TextEncoder().encode(s)
const join = (...parts) => {
  const buf = new Uint8Array(parts.reduce((n,p)=>n+p.byteLength,0))
  let at=0
  for(const p of parts){buf.set(new Uint8Array(p),at); at+=p.byteLength}
  return buf
}
export function encode(bytes) {
  return btoa(String.fromCharCode(...bytes)).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'')
}
export function decode(s) {
  if(!/^[A-Za-z0-9_-]{307}$/.test(s)) throw Error()
  const b=Uint8Array.from(atob(s.replaceAll('-','+').replaceAll('_','/')),c=>c.charCodeAt(0))
  if(b.length!==230 || encode(b)!==s) throw Error()
  return b
}
const equal = (a,b)=> a.length===b.length && a.every((x,i)=>x===b[i])
const sha = async b=>new Uint8Array(await crypto.subtle.digest('SHA-256',b))
const id = b=>Array.from(b,x=>x.toString(16).padStart(2,'0')).join('')
export function describe(b) {
  if(!(b instanceof Uint8Array) || b.length!==230 || !equal(b.slice(0,4),text('BFR1')) ||
     b[4]>1 || b[5]>3) throw Error()
  const fields = Array.from({length:7},(_,i)=>b.slice(6+i*32,38+i*32))
  if(fields.some(f=>!f.some(Boolean)) || equal(fields[1],fields[3]) || equal(fields[2],fields[4])) throw Error()
  return {hosting:b[4]===1,control:!!(b[5]&1),sound:!!(b[5]&2),
    viewer:id(fields[1]),host:id(fields[3])}
}
const ed = {name:'Ed25519'}
async function signKey(material, info, enroll) {
  const seed = new Uint8Array(await crypto.subtle.deriveBits(info,material,256))
  // RFC 8410 PKCS#8 prefix for a 32-byte Ed25519 seed.
  const der = join(Uint8Array.of(48,46,2,1,0,48,5,6,3,43,101,112,4,34,4,32),seed)
  seed.fill(0)
  try {return await crypto.subtle.importKey('pkcs8',der,ed,enroll,['sign'])}
  finally {der.fill(0)}
}

// Only a fresh get() may authorize. A profile restoration, cookie or
// passkey without a PRF can never produce either result.
export async function authorize(request, origin, get) {
  const url = new URL(origin)
  if(origin!==url.origin || url.protocol!=='https:' || url.port) throw Error()
  const b=request===null?null:request.slice()
  if(b) describe(b)
  const challenge=b?await sha(b):crypto.getRandomValues(new Uint8Array(32))
  const credential=await get({publicKey:{challenge:challenge.slice(),rpId:url.hostname,
    userVerification:'required',timeout:60000,
    extensions:{prf:{eval:{first:text('bluefin/library-return/1 '+origin)}}}}})
  const secret=new Uint8Array(credential.getClientExtensionResults().prf?.results?.first)
  try {
    const rawId=new Uint8Array(credential.rawId)
    const auth=new Uint8Array(credential.response.authenticatorData)
    const client=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(credential.response.clientDataJSON))
    if(credential.type!=='public-key' || rawId.length<1 || rawId.length>1023 ||
       secret.length!==32 || !secret.some(Boolean) || client.type!=='webauthn.get' ||
       client.origin!==origin || (client.crossOrigin!==undefined && client.crossOrigin!==false) ||
       client.challenge!==encode(challenge) || auth.length<37 || (auth[32]&5)!==5 ||
       !equal(auth.slice(0,32),await sha(text(url.hostname)))) throw Error()
    const material=await crypto.subtle.importKey('raw',secret,'HKDF',false,['deriveBits','deriveKey'])
    secret.fill(0)
    const salt=text(JSON.stringify([origin,btoa(String.fromCharCode(...rawId)),'bluefin/browser-remote/1']))
    const info=name=>({name:'HKDF',hash:'SHA-256',salt,info:text('Bluefin browser Remote '+name+' v1')})
    const signer=await signKey(material,info('approval'),!b)
    if(!b) {
      const jwk=await crypto.subtle.exportKey('jwk',signer)
      const x=jwk.x
      delete jwk.d
      return id(Uint8Array.from(atob(x.replaceAll('-','+').replaceAll('_','/')),c=>c.charCodeAt(0)))
    }
    const key=await crypto.subtle.deriveKey(info('proof'),material,{name:'HMAC',hash:'SHA-256',length:256},false,['sign'])
    // The two installations have independent local callback nonces. Only
    // the role, rights, owner, ordered pins and channel enter the peer MACs.
    const proof=role=>crypto.subtle.sign('HMAC',key,join(b.slice(0,4),Uint8Array.of(role),b.slice(5,198)))
    // Only the calling installation's proof may leave this browser. A
    // commitment is sufficient to check the opposite direction.
    const response=async role=>{
      const value=new Uint8Array(await proof(role))
      if(role===b[4])return value
      try {return await sha(value)} finally {value.fill(0)}
    }
    const data=join(challenge,await response(0),await response(1))
    const signature=await crypto.subtle.sign(ed,signer,data)
    const pinned=await crypto.subtle.importKey('raw',b.slice(6,38),ed,false,['verify'])
    if(!await crypto.subtle.verify(ed,pinned,signature,data)) throw Error()
    return join(data,signature)
  } finally {secret.fill(0)}
}
