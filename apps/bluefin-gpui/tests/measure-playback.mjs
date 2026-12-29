// Called by room-cache.mjs with a synthetic local clip. Frame timestamps
// measure the browser video compositor, not final room scanout or NAS speed.
import assert from 'node:assert/strict'

export async function measurePlayback(page, cdp, mode) {
  await cdp.send('Performance.enable')
  await page.evaluate(() => {
    const times = window.bench = {}
    const stamp = () => performance.now()
    document.addEventListener('pointerdown', () => { times.select = stamp() }, {once:true,capture:true})
    // Install before the element receives its blob. A 'playing' event is not a presented frame.
    const observe = new MutationObserver(() => {
      const video = document.querySelector('video[src^="blob:"]')
      if (!video) return
      observe.disconnect()
      times.attached = stamp()
      video.requestVideoFrameCallback((now, frame) => {
        times.first = frame.presentationTime
      })
    })
    observe.observe(document.documentElement,{subtree:true,childList:true,attributes:true,attributeFilter:['src']})
  })
  await page.touchscreen.tap(74,360)
  await page.waitForFunction(()=>window.bench.first && window.bench.select,null,{timeout:30000})
  const video = page.locator('video[src^="blob:"]').first()
  const panel = mode === 'on' ? '#bf-room[data-ready]' : '#bf-tv[data-flat]'
  await page.waitForSelector(panel,{timeout:45000})
  const jump = page.locator(panel+' [data-jump=forward]').first()
  // Pointer interception, including after idle fade, matters even when a
  // button still has a bounding box. Wake the real controls before timing.
  const exposed = await jump.evaluate(button=>{
    const r = button.getBoundingClientRect()
    return button.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))
  })
  if (!exposed) await page.touchscreen.tap(195,290)
  await jump.tap({timeout:14000,trial:true})
  await video.evaluate(v=>{
    const times = window.bench
    document.addEventListener('pointerdown',()=>{
      times.press = performance.now()
      times.from = v.currentTime
      v.addEventListener('seeking', () => { times.seeking = performance.now() }, {once:true})
      const frame = (now, meta) => {
        if (meta.mediaTime < times.from + 9) v.requestVideoFrameCallback(frame)
        else {
          times.seek = meta.presentationTime
          times.to = meta.mediaTime
        }
      }
      v.requestVideoFrameCallback(frame)
    },{once:true,capture:true})
  })
  await jump.tap({timeout:5000})
  await page.waitForFunction(()=>window.bench.seeking && window.bench.seek,null,{timeout:5000})
  const snapshot = () => video.evaluate(v=>{
    const q = v.getVideoPlaybackQuality()
    return {seconds:v.currentTime, total:q.totalVideoFrames, dropped:q.droppedVideoFrames}
  })
  const a = await snapshot()
  await page.waitForTimeout(4000)
  const b = await snapshot()
  const {select,attached,first,press,seek,to,from} = await page.evaluate(()=>window.bench)
  const {metrics} = await cdp.send('Performance.getMetrics')
  const heap = metrics.find(m => m.name === 'JSHeapUsedSize').value
  assert(first >= select && seek >= press && b.seconds > a.seconds && b.total > a.total)
  assert(Math.abs(to-from-10)<1, 'Unexpected jump of '+(to-from)+' seconds')
  const render = await page.evaluate(()=>[...document.querySelectorAll("#bf-room canvas")].map(c=>[c.dataset.renderer,c.width,c.height]))
  console.log(JSON.stringify({
    mode, render, attachMs:attached-select, firstFrameMs:first-select,
    seekMs:seek-press, jumpSeconds:to-from, advancedSeconds:b.seconds-a.seconds,
    frames:b.total-a.total, dropped:b.dropped-a.dropped, jsHeapBytes:heap
  }))
}
