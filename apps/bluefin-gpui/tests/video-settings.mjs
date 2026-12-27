// Exercise the shipped module with in-memory preferences and disposable track
// lists. No library request, tokens or external media are needed.
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readdirSync} from 'node:fs'
import {join} from 'node:path'
const [engine,site] = process.argv.slice(2)
const root=site?join(site,'assets',readdirSync(join(site,'assets'))[0]):new URL('../site/',import.meta.url).pathname
const browser=await createRequire(import.meta.url)('playwright')[engine].launch()
try {
  const page=await browser.newPage({viewport:{width:390,height:844},hasTouch:true,colorScheme:'dark'})
  page.setDefaultTimeout(5000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.route('**/*',r=>{
    const path=new URL(r.request().url()).pathname
    if(path==='/')return r.fulfill({contentType:'text/html',body:'<meta name="viewport" content="width=device-width"><link href="/style.css" rel="stylesheet"><video hidden></video>'})
    return ['/video-settings.js','/style.css','/inter-latin.woff2'].includes(path)?r.fulfill({path:join(root,path)}):r.abort()
  })
  await page.goto('https://bluefin.mov')
  const results=await page.evaluate(async()=>{
    window.bluefinPreferences=localStorage
    const ui=window.ui=await import('/video-settings.js')
    const typedPolicy=JSON.parse(ui.trackPreferences())
    if(typedPolicy.audio!=='en' || typedPolicy.text!=='en' || typedPolicy.mode!=='auto' || Object.keys(typedPolicy).length!==3) throw Error('Invalid first-play language policy')
    const audio=(Index,Language,DisplayTitle)=>({Index,Type:'Audio',Language,DisplayTitle})
    const sub=(Index,Language,DisplayTitle)=>({Index,Type:'Subtitle',Language,DisplayTitle})
    const list=window.list=[{...audio(1,'jpn'),IsDefault:true},audio(2,'eng','Commentary'),audio(3,'en-US','5.1'),sub(4,'eng','Signs & Songs'),sub(5,'eng','Full subtitles'), sub(6,'es','Spanish CC')]
    const call=(tracks,mode='auto',text='en')=>ui.chooseTracks(tracks,{audio:'en',text,mode})
    const foreign=list.filter(t=>t.Index!==3)
    const pref=(tracks,audio,subtitle,direct=false)=>ui.preferredStreams(JSON.stringify({tracks,audio,subtitle,direct}))
    return [call(list),call(foreign),call(foreign,'off'),call(list,'on','es'),call(list,'on','en'),
      call([audio(0,'ja'),sub(1,'spa')]),call([audio(0,'ja'),sub(1,'','English (US)')]),
      pref(list,3,null),JSON.parse(pref(list,1,-1,true)),JSON.parse(pref(foreign,1,-1)),
      call([{...audio(1,'fr'),IsDefault:true},{...audio(2,'ja'),IsOriginal:true},sub(3,'eng')]),
      pref([audio(1,'und'),sub(2,'eng')],1,2)]
  })
  const choice=(audio,subtitle)=>({audio,subtitle})
  assert.deepEqual(results,[choice(3,-1),choice(1,5),choice(1,-1),choice(3,6),choice(3,5),choice(0,-1),choice(0,1),'',choice(3,-1),choice(1,5),choice(2,3),''])
  const dialog=page.locator('#video-settings')
  const select=label=>dialog.getByLabel(label,{exact:true})
  const done=()=>dialog.getByRole('button',{name:'Done'}).tap()
  for (const [width,height] of [[320,480],[390,844],[844,390],[1366,768]]) {
    await page.setViewportSize({width,height})
    await page.evaluate(()=>{window.pending=ui.videoSettings()})
    const rect=await dialog.boundingBox()
    assert(rect.x>=0 && rect.y>=0 && rect.y+rect.height<=height+1)
    assert(await dialog.evaluate(d=>d.scrollWidth<=d.clientWidth+1))
    await select('Preferred audio').selectOption('ja')
    await select('Subtitles & closed captions').selectOption('off')
    assert(await select('Subtitle language').isDisabled())
    await select('Subtitles & closed captions').selectOption('on')
    await select('Subtitle language').selectOption('en')
    await done()
    await dialog.waitFor({state:'detached'})
    await page.evaluate(()=>{window.pending=ui.videoSettings()})
    assert.equal(await select('Preferred audio').inputValue(),'ja')
    assert.equal(await select('Subtitles & closed captions').inputValue(),'on')
    await page.keyboard.press('Escape')
    await dialog.waitFor({state:'detached'})
  }
  await page.evaluate(()=>{
    window.video=document.querySelector('video')
    const ctrl=window.ctrl=new AbortController()
    ui.watchVideo(video,ctrl.signal)
    video.addTextTrack('metadata','Ad markers','en').mode='hidden'
    video.addTextTrack('subtitles','Spanish','es')
    video.addTextTrack('captions','English CC','en')
  })
  await page.waitForFunction(()=>video.textTracks[2].mode==='showing')
  await page.evaluate(()=>{window.pending=ui.videoSettings(video)})
  await select('Subtitles & closed captions').selectOption('-1')
  await done()
  await dialog.waitFor({state:'detached'})
  assert.deepEqual(await page.evaluate(()=>Array.from(video.textTracks,t=>t.mode)),['hidden','disabled','disabled'])
  await page.evaluate(()=>{window.pending=ui.videoSettings(video,JSON.stringify({tracks:list,audio:1,subtitle:-1}))})
  await select('Audio track').selectOption('3')
  await select('Subtitles & closed captions').selectOption('5')
  await done()
  assert.equal(await page.evaluate(()=>pending),'[3,5]')
  await page.evaluate(()=>{window.pending=ui.videoSettings(video);ctrl.abort()})
  await dialog.waitFor({state:'detached'})
  assert.deepEqual(errors,[])
  console.log(engine,'Video settings, preferences, audio fallback, late captions, track selection, dismissal and responsive layout passed')
} finally {await browser.close()}
