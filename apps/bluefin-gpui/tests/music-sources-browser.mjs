// Disposable OAuth/API fixtures; no service account or outside traffic.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {createRequire} from 'node:module'
const {chromium}=createRequire(import.meta.url)('playwright')
const origin='https://bluefin.example'
const read=name=>readFileSync(new URL('../'+name,import.meta.url),'utf8')
const globalHeaders={
  'Cross-Origin-Opener-Policy':'same-origin', 'Referrer-Policy':'no-referrer',
  'Content-Security-Policy':"default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self' https:; base-uri 'none'; frame-ancestors 'none'"
}
const browser=await chromium.launch({headless:true,args:['--no-sandbox']})
try {
  const context=await browser.newContext()
  const calls=[],requests=[],errors=[]
  const source=read('music-panel.js')
  await context.route('**/*',async route=> {
    const request=route.request(),url=new URL(request.url())
    requests.push(url.origin+url.pathname)
    const path=url.pathname
    if (url.origin===origin) {
      let body,type='text/javascript',headers={...globalHeaders}
      if (path==='/') {type='text/html';body='<button id="start">Spotify</button><button id="apple">Apple</button><script type="module" src="/fixture.js"></script>'}
      else if(path==='/fixture.js') body=`import {pickMusicServicePlaylist} from '/music-panel.js';
        let offset=0;const parse=bytes=>{if(!bytes.length){offset=0;return '{}'} const list=JSON.parse(new TextDecoder().decode(bytes));window.parsed=list;return JSON.stringify({offset:offset++,lists:[{name:list.name,count:list.tracks.length,skipped:list.skipped}]})};
        document.querySelector('#start').onclick=()=>{window.pending=pickMusicServicePlaylist('spotify',parse,window.registration).then(result=>{window.result=result;return result})};
        document.querySelector('#apple').onclick=()=>{window.pending=pickMusicServicePlaylist('apple',parse).then(result=>{window.result=result;return result})};`
      else if(path==='/music-panel.js')body=source
      else if(path==='/music-auth'){type='text/html';body=read('site/music-auth.html');headers['Content-Security-Policy']="default-src 'none'; script-src 'self'; base-uri 'none'; frame-ancestors 'none'";headers['Cache-Control']='no-store'}
      else if(path==='/music-auth.js'){body=read('site/music-auth.js');headers['Cache-Control']='no-store'}
      else return route.abort()
      return route.fulfill({status:200,contentType:type,headers,body})
    }
    if(url.origin==='https://accounts.spotify.com' && path==='/authorize') {
      assert.equal(url.searchParams.get('scope'),'playlist-read-private user-library-read')
      assert.equal(url.searchParams.get('code_challenge_method'),'S256')
      const redirect=new URL(url.searchParams.get('redirect_uri'))
      redirect.searchParams.set('state',url.searchParams.get('state'));redirect.searchParams.set('code','disposable-code')
      return route.fulfill({contentType:'text/html',body:'<meta http-equiv="refresh" content="0;url='+redirect.href.replaceAll('&','&amp;')+'">',headers:{'Cross-Origin-Opener-Policy':'same-origin'}})
    }
    const headers={'Access-Control-Allow-Origin':origin,'Access-Control-Allow-Headers':'authorization,content-type'}
    if(request.method()==='OPTIONS')return route.fulfill({status:204,headers})
    if(url.origin==='https://accounts.spotify.com' && path==='/api/token') {
      assert.equal(request.method(),'POST')
      const params=new URLSearchParams(request.postData())
      assert.equal(params.get('code'),'disposable-code')
      assert.equal(params.get('code_verifier').length,43)
      return route.fulfill({json:{access_token:'disposable-memory-token',refresh_token:'discard-me',token_type:'Bearer',scope:'playlist-read-private user-library-read'},headers})
    }
    if(url.origin==='https://api.spotify.com') {
      assert.equal(request.method(),'GET');assert.equal(request.headers().authorization,'Bearer disposable-memory-token')
      calls.push(path)
      const pages={
        '/v1/me':{id:'self'},
        '/v1/me/playlists':{items:[{id:'own',name:'Evening',owner:{id:'self'}},{id:'editorial',name:'Editorial',owner:{id:'spotify'}}],next:null},
        '/v1/me/tracks':{items:[{track:{type:'track',name:'Liked',artists:[{name:'Artist'}]}}],next:null},
        '/v1/playlists/own/items':{items:[{item:{type:'track',name:'Song',artists:[{name:'Singer'}]}}],next:null}
      }
      assert.ok(pages[path],path)
      return route.fulfill({json:pages[path],headers})
    }
    throw Error('Unexpected request '+url.origin+path)
  })
  const page=await context.newPage()
  page.setDefaultTimeout(10000)
  page.on('pageerror',error=>errors.push(error.message))
  await page.goto(origin)
  await page.click('#apple')
  await page.getByRole('heading',{name:'Apple Music import'}).waitFor()
  assert.equal(requests.filter(p=>!p.startsWith(origin)).length,0)
  await page.click('[data-file]')
  const file=name=>({name:name+'.json',mimeType:'application/json',
    buffer:Buffer.from(JSON.stringify({name,tracks:[{title:'Example',artists:['Artist']}],skipped:0}))})
  await page.locator('input[type=file]').setInputFiles([file('Mix'),file('Library')])
  await page.locator('[data-all]').check()
  await page.getByRole('button',{name:'Import all',exact:true}).click()
  assert.deepEqual(await page.evaluate(async()=>JSON.parse(await window.pending)),{imports:[[0,'Mix'],[1,'Library']]})
  assert.equal(requests.filter(p=>!p.startsWith(origin)).length,0)
  await page.reload()
  await page.click('#start')
  await page.locator('[data-all]').uncheck()
  await page.locator('[data-settings] summary').click()
  await page.locator('[name=client]').fill('a'.repeat(32))
  await page.getByRole('button',{name:'Sign in to Spotify',exact:true}).click()
  await page.locator('[data-choices]').waitFor({state:'visible'}).catch(async error=>{console.log({status:await page.locator('[role=status]').textContent(),requests,errors});throw error})
  assert.deepEqual(await page.locator('select option').allTextContents(),['Liked Songs','Evening'])
  await page.locator('select').selectOption('1')
  await page.locator('[name=title]').fill('My evening')
  await page.getByRole('button',{name:'Match songs',exact:true}).click()
  await page.waitForFunction(()=>window.result)
  assert.equal(await page.evaluate(()=>window.result),'[0,"My evening"]')
  assert.deepEqual(await page.evaluate(()=>window.parsed.tracks),[{title:'Song',artists:['Singer']}])
  assert.deepEqual(calls,['/v1/me','/v1/me/playlists','/v1/playlists/own/items'])
  assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0)
  await page.reload()
  await page.evaluate(()=>{window.registration=Promise.resolve(JSON.stringify({clientId:'a'.repeat(32),redirectUri:location.origin+'/music-auth'}))})
  await page.click('#start')
  assert.equal(await page.locator('[data-settings]').isVisible(),false)
  await page.locator('[data-connect]').click()
  await page.waitForFunction(()=>window.result)
  assert.deepEqual(await page.evaluate(()=>JSON.parse(window.result)),{imports:[[0,'Liked Songs'],[1,'Evening']]})
  assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0)
  await page.reload()
  assert.equal(await page.locator('dialog').count(),0)
  assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0)
  for(const callback of ['https://other.example/music-auth',origin+'/music-auth?next=x',origin+'/anything']) {
    await page.evaluate(redirectUri=>{window.registration=Promise.resolve(JSON.stringify({clientId:'b'.repeat(32),redirectUri}))},callback)
    await page.click('#start')
    await page.locator('[data-settings]').waitFor()
    assert.equal(await page.locator('[data-connect]').isEnabled(),false)
    await page.click('[data-assistant]')
    assert.equal(await page.evaluate(()=>window.pending),'music-assistant')
  }
  await page.reload()
  await page.evaluate(()=>{
    let ready=false,authorized=false
    window.bluefinAppleMusicSource={
      snapshot:()=>({prepared:ready,authorized}),
      async prepare(){ready=true;return this.snapshot()},
      async authorize(){window.active=navigator.userActivation.isActive;authorized=true},
      async importLibrary(signal,collect) {
        for(const name of ['Favorite Songs','Apple Music saved songs']) {
          collect({name,tracks:[{title:'Song',artists:['Artist']}]})
          if (window.simulateFailure) throw Error('disconnected')
        }
      }
    }
  })
  await page.click('#apple')
  await page.getByRole('button',{name:'Sign in with Apple Music',exact:true}).click()
  await page.waitForFunction(()=>window.result)
  assert.equal(await page.evaluate(()=>window.active),true)
  assert.deepEqual(await page.evaluate(()=>JSON.parse(window.result)),{imports:[[0,'Favorite Songs'],[1,'Apple Music saved songs']]})
  await page.evaluate(()=>{window.simulateFailure=true;window.result=null})
  await page.click('#apple')
  await page.getByRole('button',{name:'Import from Apple Music',exact:true}).click()
  await page.getByText(/Nothing was saved/).waitFor()
  await page.click('[data-cancel]')
  assert.equal(await page.evaluate(()=>window.pending),null)
  assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0)
  assert.deepEqual(errors,[])
  console.log('PASS Chromium: Apple import, failure recovery, library registration, Spotify PKCE across COOP popup, owned playlists, metadata parse, empty storage, reload')
} finally {await browser.close()}
