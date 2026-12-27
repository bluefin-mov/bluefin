// Only developer tokens leave this endpoint. Apple user tokens and library
// requests remain between the official MusicKit SDK and Apple.
const headers = {'Cache-Control':'no-store','Content-Type':'application/json',
  'X-Content-Type-Options':'nosniff','Cross-Origin-Resource-Policy':'same-origin',
  'Content-Security-Policy':"default-src 'none'; frame-ancestors 'none'; sandbox"}
const json=(value,status=200)=>new Response(JSON.stringify(value),{status,headers})
function base64url(bytes) {
  return btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'')
}
const encode=value=>base64url(new TextEncoder().encode(JSON.stringify(value)))
export async function appleMusicToken(request,env={},cryptoAPI=globalThis.crypto,now=Date.now()) {
  const url=new URL(request.url)
  if (url.pathname!=='/catalog/apple-music/token' || url.search || request.method!=='POST' || request.body) return json({error:'not_found'},404)
  if (url.protocol!=='https:' || request.headers.get('Origin')!==url.origin ||
      request.headers.get('Sec-Fetch-Site')==='cross-site') return json({error:'forbidden'},403)
  const origins=(env.APPLE_MUSIC_ORIGINS || '').split(',').map(value=>value.trim())
  if (!/^[A-Z0-9]{10}$/.test(env.APPLE_MUSIC_TEAM_ID || '') ||
      !/^[A-Z0-9]{10}$/.test(env.APPLE_MUSIC_KEY_ID || '') ||
      typeof env.APPLE_MUSIC_PRIVATE_KEY!=='string' || !origins.includes(url.origin)) {
    return json({error:'apple_music_not_configured'},503)
  }
  try {
    const pem=env.APPLE_MUSIC_PRIVATE_KEY.trim()
    if (!/^-----BEGIN PRIVATE KEY-----\s+[A-Za-z0-9+/=\s]+-----END PRIVATE KEY-----$/.test(pem) || pem.length>4096) throw Error('Invalid signing configuration')
    const der=Uint8Array.from(atob(pem.replace(/-----[A-Z ]+-----/g,'').replace(/\s/g,'')),c=>c.charCodeAt(0))
    const key=await cryptoAPI.subtle.importKey('pkcs8',der,{name:'ECDSA',namedCurve:'P-256'},false,['sign'])
    const issued=Math.floor(now/1000), expiresAt=issued+900
    const unsigned=encode({alg:'ES256',kid:env.APPLE_MUSIC_KEY_ID})+'.'+encode({iss:env.APPLE_MUSIC_TEAM_ID,iat:issued,exp:expiresAt,origin:[url.origin]})
    const signature=await cryptoAPI.subtle.sign({name:'ECDSA',hash:'SHA-256'},key,new TextEncoder().encode(unsigned))
    return json({developerToken:unsigned+'.'+base64url(signature),expiresAt})
  } catch { return json({error:'apple_music_not_configured'},503) }
}
