import {authorize,decode,describe,encode} from './grant.mjs'
const el=id=>document.querySelector(id)
const status=el('[role=status]')
const button=el('button')
let valid = true
addEventListener('pagehide',()=>{ valid=false; button.disabled=true; el('output').textContent='' })
try {
  if(self!==top || opener || !isSecureContext || location.search || location.protocol!=='https:') throw Error()
  const hash=location.hash.slice(1)
  // An empty, reloaded or malformed callback cannot become an enrollment.
  history.replaceState(null,'',location.pathname)
  const request=hash==='enroll'?null:decode(hash)
  if(request){
    const d=describe(request)
    el('h1').textContent=d.hosting?'Share this screen?':'View a linked screen?'
    el('#summary').textContent='Only approve a request you started in Bluefin. Check both devices and the access you chose.'
    el('#viewer').textContent=d.viewer
    el('#host').textContent=d.host
    el('#rights').textContent=['Screen',d.control?'keyboard and pointer':'view only',d.sound?'system sound':'no sound'].join(' · ')
    el('dl').hidden=false
  }else{
    el('h1').textContent='Get your public owner key'
    el('#summary').textContent='Use your existing Bluefin passkey. Put this public verification key into both personal builds. This step grants no screen access.'
  }
  button.hidden=false
  button.onclick=async e=>{
    if(!e.isTrusted || button.disabled || !valid || document.hidden)return
    button.disabled=true
    status.textContent='Waiting for your passkey…'
    try {
      const result=await authorize(request,location.origin,options=>navigator.credentials.get(options))
      if(!valid || document.hidden)throw Error()
      if(request){
        status.textContent='Returning to Bluefin…'
        location.replace('mov.bluefin.remote:/approve#'+encode(result))
        result.fill(0)
      }else{
        status.textContent='Your public owner key'
        el('output').textContent=result
      }
    } catch { status.textContent='Approval failed. Use the original personal passkey in a browser that supports PRF and Ed25519. Start a new request to retry.' }
  }
}catch{
  el('#summary').textContent='Start a new connection in Bluefin to approve access.'
}
