// This callback handles an authorization code only, never an access token.
// Scrub the query before any further resources or messages are sent.
const parameters=new URLSearchParams(location.search)
history.replaceState(null,'',location.pathname)
const state=parameters.get('state'), code=parameters.get('code'), error=parameters.get('error')
const status=document.querySelector('[role=status]')
if (!/^[A-Za-z0-9_-]{43}$/.test(state || '') || (!error && (!code || code.length > 4096))) {
  status.textContent='No valid sign-in response. Close this window and try again in Bluefin.'
} else {
  const message={type:'bluefin-music-oauth',state,...(error ? {error:'denied'} : {code})}
  let sent=false
  if (typeof BroadcastChannel !== 'undefined') {
    const channel=new BroadcastChannel('bluefin-music-oauth-'+state)
    channel.postMessage(message)
    setTimeout(() => channel.close(),1000)
    sent=true
  }
  if (window.opener) {
    window.opener.postMessage(message,location.origin)
    sent=true
  }
  status.textContent=sent ? 'Return to Bluefin to continue. You can close this window.' : 'This browser could not return the sign-in response. Close this window and try another browser.'
  if (sent) setTimeout(() => window.close(),1500)
}
