// Opt-in integration against two private virtual displays. No host desktop.
// The runner must provide the actual extension/native host and an X11 observer.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {readFileSync} from 'node:fs'
import {join} from 'node:path'
export async function runNativeControl(api) {
  const {appControl,fresh,authenticators,personalPrf,linkDevices,pairLinked,passed,button,clean,reopen,fixtureDir,stage}=api
  assert.equal(process.env.BLUEFIN_SYNTHETIC_DESKTOP,'1')
  async function until(test,message,timeout=15000){
    const end=Date.now()+timeout
    while(Date.now()<end){if(await test())return;await new Promise(r=>setTimeout(r,100))}
    console.error('control diagnostic',message,await Promise.all([viewer,sender].map(p=>p.evaluate(()=>({active:document.activeElement?.tagName,video:!!document.querySelector('#bf-remote video'),ended:document.querySelector('#bf-remote')?.textContent.includes('Desktop control ended.'),states:screenTest.peers.map(p=>p.connectionState),input:window.controlFixtureCounts,streams:screenTest.streams.map(s=>s.active)})))))
    throw Error(message)
  }
  const x11=(...args)=>execFileSync('/bin/python3',[join(fixtureDir,'x11.py'),...args],{env:{...process.env,DISPLAY:':91'},encoding:'utf8',timeout:5000})
  // The observer can lose focus to the host indicator before X delivers
  // KeyRelease. Check the actual state of the test key on the private server.
  const keyState=()=>execFileSync('/bin/python3',['-c',String.raw`
import ctypes as c
import os
assert os.environ["DISPLAY"] == ":91"
assert os.path.isdir("/run/test") and not os.path.exists("/dev/input")
x = c.CDLL("libX11.so.6")
x.XOpenDisplay.restype = c.c_void_p
display = c.c_void_p(x.XOpenDisplay(None))
assert display
try:
    keys = (c.c_ubyte * 32)()
    assert x.XQueryKeymap(display, keys)
    code = 40  # D on the synthetic X11 layout
    print("held" if keys[code // 8] & (1 << (code % 8)) else "up")
finally:
    x.XCloseDisplay(display)
`],{env:{...process.env,DISPLAY:':91'},encoding:'utf8',timeout:5000}).trim()
  const events=()=>readFileSync(join(fixtureDir,'control-events.jsonl'),'utf8').trim().split('\n').filter(Boolean).map(x=>JSON.parse(x))
  async function confirm(allow){
    if (appControl) {
      await until(()=>JSON.parse(x11('windows')).some(([,n])=>n==='Bluefin Remote'),'No screen picker')
      x11('focus','Bluefin Remote')
      x11('key','0xff09')
      x11('key','0xff0d')
      await new Promise(r=>setTimeout(r,500))
    }
    await until(()=>JSON.parse(x11('windows')).some(([,n])=>n==='Bluefin Remote'),'No native confirmation')
    if(allow)x11('confirm','allow')
    else{x11('focus','Bluefin Remote');x11('key','0xff0d')}
  }
  stage('control viewer sign-in')
  const viewer=await fresh()
  const a=authenticators.get(viewer)
  const {credentials}=await a.cdp.send('WebAuthn.getCredentials',{authenticatorId:a.authenticatorId})
  assert.equal(credentials.length,1)
  stage(appControl ? 'bundled Bluefin sign-in' : 'control host sign-in with real extension')
  const sender=await fresh(false,credentials,personalPrf.get(viewer))
  const b=authenticators.get(sender)
  const other=await b.cdp.send('WebAuthn.getCredentials',{authenticatorId:b.authenticatorId})
  assert(other.credentials.length===1 && other.credentials[0].credentialId===credentials[0].credentialId)
  await linkDevices(viewer,sender)
  await pairLinked(viewer,sender)
  passed((appControl ? 'bundled desktop' : 'real extension') + ' host and viewer linked by device-only Connect and personal passkey proofs')
  stage('explicit host control permission')
  await sender.getByLabel('Allow keyboard and mouse',{exact:false}).check({timeout:20000})
  await button(sender,'Choose a screen').click()
  await confirm(true)
  x11('focus','Bluefin Control Fixture')
  const player=viewer.locator('#bf-remote video')
  await player.waitFor()
  await viewer.waitForFunction(()=>{const v=document.querySelector('#bf-remote video');return v?.videoWidth>0&&v.currentTime>0&&!v.paused},null,{timeout:20000})
  await button(viewer,'Take control').waitFor({timeout:20000})
  assert(await sender.evaluate(()=>screenTest.streams[0]?.getVideoTracks()[0]?.getSettings().displaySurface==='monitor'))
  passed('actual Chromium monitor capture and explicit native Allow expose Take control after authentication')
  stage('physical keyboard and pointer through Rust native host')
  await button(viewer,'Take control').click()
  await button(viewer,'Release control').waitFor()
  await player.scrollIntoViewIfNeeded()
  const box=await player.boundingBox(),size=await player.evaluate(v=>[v.videoWidth,v.videoHeight])
  const scale=Math.min(box.width/size[0],box.height/size[1])
  await viewer.mouse.click(box.x+(box.width-size[0]*scale)/2+(312/1280)*size[0]*scale,box.y+(box.height-size[1]*scale)/2+(274/720)*size[1]*scale)
  await viewer.keyboard.press('a')
  await until(()=>events().some(e=>e.type===2&&e.detail===38)&&events().some(e=>e.type===3&&e.detail===38),'No physical key')
  assert(events().some(e=>e.type===4&&e.detail===1))
  stage('touch keyboard through the live Rust input path')
  const start=events().length
  await button(viewer,'Keys').tap()
  await button(viewer,'B').tap()
  await until(()=>events().slice(start).some(e=>e.type===2&&e.detail===56)&&events().slice(start).some(e=>e.type===3&&e.detail===56),'No touch B press/release')
  await button(viewer,'Keys').tap()
  passed('tap on the live touch keyboard sends and releases B in the X11 host')
  stage('Escape releases held native input')
  await viewer.keyboard.down('Shift')
  await until(()=>events().some(e=>e.type===2&&e.detail===50),'No held modifier')
  await viewer.keyboard.press('Escape')
  await until(()=>events().some(e=>e.type===3&&e.detail===50),'Held modifier not released')
  await button(viewer,'Take control').waitFor()
  passed('authorized key and pointer reach the X11 fixture and Escape releases a held modifier')
  stage('disconnect releases native key and actual capture')
  await button(viewer,'Take control').click()
  await viewer.keyboard.down('c')
  await until(()=>events().some(e=>e.type===2&&e.detail===54),'No held key')
  await button(viewer,'Disconnect').click()
  await Promise.all([clean(viewer),clean(sender)])
  await until(()=>events().some(e=>e.type===3&&e.detail===54),'Disconnect did not release')
  passed('disconnect releases held native key, closes channel and ends actual capture')
  await Promise.all([reopen(viewer),reopen(sender)])
  await pairLinked(viewer,sender)
  stage('default native Cancel denies control')
  await sender.getByLabel('Allow keyboard and mouse',{exact:false}).check()
  await button(sender,'Choose a screen').click()
  await confirm(false)
  await Promise.all([clean(viewer),clean(sender)])
  assert.equal(await button(viewer,'Take control').count(),0)
  passed('native confirmation defaults to Cancel and denies control while releasing capture')

  stage('start a visible desktop hosting window')
  await Promise.all([reopen(viewer),reopen(sender)])
  await sender.keyboard.press('ArrowDown')
  await sender.keyboard.press('Enter')
  await button(sender,'Choose display and allow control').click()
  await confirm(true)
  await sender.locator('#bf-hosting').waitFor()
  const picks = await sender.evaluate(() => screenTest.picks)
  const calls = await sender.evaluate(() => screenTest.webauthnCalls)
  for (const pass of [1,2]) {
    stage('verified desktop borrowing ' + pass)
    await pairLinked(viewer,sender)
    assert.equal(await button(viewer, 'Take control').count(), 0)
    await button(sender, 'Share approved display and allow input').click()
    await button(viewer, 'Take control').click()
    x11('focus','Bluefin Control Fixture')
    const before = events().length
    await viewer.keyboard.down('d')
    await until(()=>events().slice(before).some(e=>e.type===2 && e.detail===40), 'Hosted input was not delivered')
    assert.equal(keyState(),'held')
    assert.equal(await sender.evaluate(() => screenTest.picks), picks)
    assert.deepEqual(await sender.evaluate(() => screenTest.webauthnCalls), calls)
    if (pass === 1) {
      await button(viewer, 'Disconnect').click()
      await until(()=>keyState()==='up', 'Return did not release input')
      await sender.locator('#bf-remote').waitFor({state:'detached'})
      await sender.locator('#bf-hosting').waitFor()
      await viewer.keyboard.up('d')
      await reopen(viewer)
      // Exercise a pause longer than the helper's watchdog.
      await sender.waitForTimeout(5500)
    } else {
      await button(sender, 'Stop hosting').click()
      await until(()=>keyState()==='up', 'Revoking did not release input')
      await sender.locator('#bf-hosting').waitFor({state:'detached'})
      await Promise.all([clean(viewer),clean(sender)])
      await viewer.keyboard.up('d')
      await reopen(viewer)
    }
  }
  passed('one local display approval covers two fresh owner calls, releases keys between borrowers and stops on revoke')
  stage('ordinary controls after local stop')
  await pairLinked(viewer,sender)
  await button(sender, 'Choose a screen').waitFor()
  assert.equal(await button(viewer,'Take control').count(),0)
  await button(viewer,'Disconnect').click()
  await sender.locator('#bf-remote').waitFor({state:'detached'})
  await Promise.all([clean(viewer),clean(sender)])
  passed('a stopped host cannot silently reuse the retired display')
}
