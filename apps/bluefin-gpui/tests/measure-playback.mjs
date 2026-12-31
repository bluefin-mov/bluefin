// Called by room-cache.mjs with a synthetic local clip. Frame timestamps
// measure the browser video compositor, not final room scanout or NAS speed.
import assert from 'node:assert/strict'

export async function measurePlayback(page, cdp, mode, baseline, motion = false) {
  await cdp.send('Performance.enable')
  await page.evaluate(room => {
    const times = window.bench = {pictures:[]}
    const stamp = () => performance.now()
    if (room && window.GPUQueue) {
      // Observe the production completion promise without adding a fence.
      // Several render passes can share one submission. Exclude GPUI work
      // on the same device and count the cached movie pass as a room draw.
      const gpu = times.gpu = {submitted:0, uploads:0, peak:0, waits:[], draws:[]}
      const begin = GPUCommandEncoder.prototype.beginRenderPass
      const copy = GPUQueue.prototype.copyExternalImageToTexture
      const done = GPUQueue.prototype.onSubmittedWorkDone
      let drawing = false
      GPUCommandEncoder.prototype.beginRenderPass = function(descriptor) {
        if (descriptor.label === 'Room and screen' || descriptor.label === 'Native full-resolution movie') {
          drawing = true
        }
        return begin.call(this, descriptor)
      }
      GPUQueue.prototype.copyExternalImageToTexture = function(source, ...args) {
        if (source.source instanceof HTMLVideoElement) gpu.uploads++
        return copy.call(this, source, ...args)
      }
      GPUQueue.prototype.onSubmittedWorkDone = function() {
        const work = done.call(this)
        if (drawing) {
          drawing = false
          const submitted = stamp()
          const draw = {submitted}
          gpu.draws.push(draw)
          gpu.submitted++
          gpu.peak = Math.max(gpu.peak, gpu.submitted - gpu.waits.length)
          work.then(() => {
            const completed = stamp()
            draw.completed = completed
            gpu.waits.push(completed - submitted)
            gpu.firstDone ??= completed
          })
        }
        return work
      }
    }
    document.addEventListener('pointerdown', () => { times.select = stamp() }, {once:true,capture:true})
    // Install before the element receives its blob. A 'playing' event is not a presented frame.
    const observe = new MutationObserver(() => {
      const video = document.querySelector('video[src^="blob:"]')
      if (!video) return
      observe.disconnect()
      times.attached = stamp()
      video.requestVideoFrameCallback(function picture(now, frame) {
        times.first ??= frame.presentationTime
        times.presented = frame.presentedFrames
        times.pictures.push(frame.presentationTime)
        video.requestVideoFrameCallback(picture)
      })
    })
    observe.observe(document.documentElement,{subtree:true,childList:true,attributes:true,attributeFilter:['src']})
  }, mode === 'on')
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
    const root = document.querySelector('#bf-room')
    return {
      at:performance.now(), seconds:v.currentTime, total:q.totalVideoFrames, dropped:q.droppedVideoFrames,
      pictures:window.bench.pictures, presented:window.bench.presented, gpu:window.bench.gpu, interior:root?.dataset.interior,
      projected:v.hasAttribute('data-room-plane'), displayOnly:root?.hasAttribute('data-display-only')
    }
  })
  const a = await snapshot()
  await page.waitForTimeout(4000)
  const b = await snapshot()
  const {select,attached,first,press,seeking,seek,to,from} = await page.evaluate(()=>window.bench)
  const {metrics} = await cdp.send('Performance.getMetrics')
  const heap = metrics.find(m => m.name === 'JSHeapUsedSize').value
  assert(first >= select && seek >= press && b.seconds > a.seconds && b.total > a.total)
  assert(Math.abs(to-from-10)<1, 'Unexpected jump of '+(to-from)+' seconds')
  const render = await page.evaluate(()=>[...document.querySelectorAll("#bf-room canvas")].map(c=>[c.dataset.renderer,c.width,c.height]))
  let room
  if (render.some(([driver]) => driver === 'webgpu')) {
    // Fence completions during the same four seconds as the video sample.
    // The first one can include work that was queued before the seek.
    const waits = b.gpu.waits.slice(a.gpu.waits.length).sort((x,y)=>x-y)
    const middle = waits.length / 2
    room = {
      interior:b.interior, projected:b.projected,
      firstSubmitMs:b.gpu.draws[0]?.submitted-select, firstGpuDoneMs:b.gpu.firstDone-select,
      worstGpuWaitMs:waits.at(-1),
      videoUploads:b.gpu.uploads-a.gpu.uploads,
      submissions:b.gpu.submitted-a.gpu.submitted,
      completions:waits.length,
      medianGpuWaitMs:(waits[Math.ceil(middle)-1]+waits[Math.floor(middle)])/2,
      peakPending:b.gpu.peak
    }
    assert(room.videoUploads > 0 && room.submissions > 0 && room.completions > 0,
      'The room must continue uploading and rendering video after the seek')
    if (!baseline && room.interior === '5') {
      assert(a.projected && b.projected && !b.displayOnly, 'Keep the original decoder visible behind the OLED')
      assert.equal(room.peakPending, 1, 'Leave room for the browser to present the next movie frame')
    }
  }
  const pictures = b.pictures.slice(Math.max(0,a.pictures.length-1))
  const gaps = pictures.slice(1).map((t,i)=>t-pictures[i])
  const result = {
    mode, render, room, sampleMs:b.at-a.at, pressToSeekingMs:seeking-press,
    videoCallbacks:gaps.length, worstCallbackGapMs:gaps.length ? Math.max(...gaps) : null,
    attachMs:attached-select, firstFrameMs:first-select,
    seekMs:seek-press, jumpSeconds:to-from, advancedSeconds:b.seconds-a.seconds,
    frames:b.total-a.total, dropped:b.dropped-a.dropped, presented:b.presented-a.presented, jsHeapBytes:heap
  }
  if (motion) {
    assert(room && b.projected, 'Camera timing requires a projected WebGPU picture')
    result.camera = await cameraTiming(video)
  }
  console.log(JSON.stringify(result))
}

// Measure a separate camera phase so smooth seated playback cannot hide
// stalled input. Ignore completions submitted before the gesture began.
async function cameraTiming(video) {
  const sample = await video.evaluate(async v => {
    const room = document.querySelector('#bf-room')
    const canvas = room.querySelector('canvas')
    const {gpu} = window.bench
    const next = () => new Promise(resolve=>requestAnimationFrame(resolve))
    const start = performance.now()
    const before = v.getVideoPlaybackQuality()
    const from = gpu.draws.length
    const uploads = gpu.uploads
    const presented = window.bench.presented
    const sizes = new Set()
    let steps = 0
    while (performance.now()-start < 3000) {
      canvas.dispatchEvent(new WheelEvent('wheel', {
        deltaY: steps++ % 30 < 20 ? -4 : 4, bubbles:true, cancelable:true
      }))
      await next()
      sizes.add(canvas.width+'x'+canvas.height)
    }
    const end = performance.now()
    const after = v.getVideoPlaybackQuality()
    const draws = gpu.draws.slice(from).filter(draw=>draw.completed)
    const active = {
      durationMs:end-start, steps, sizes:[...sizes], completions:draws.length,
      firstSubmitMs:draws[0]?.submitted-start, firstDoneMs:draws[0]?.completed-start,
      frames:after.totalVideoFrames-before.totalVideoFrames,
      dropped:after.droppedVideoFrames-before.droppedVideoFrames,
      presented:window.bench.presented-presented, uploads:gpu.uploads-uploads,
      peakPending:gpu.peak, offset:room.hasAttribute('data-offset') && !v.hasAttribute('data-room-plane')
    }
    const recenter = performance.now()
    const home = gpu.draws.length
    room.querySelector('[data-key=home]').click()
    while (!v.hasAttribute('data-room-plane') || !gpu.draws[home]?.completed) {
      if (performance.now()-recenter > 5000) throw Error('Recenter failed to restore the projected picture')
      await next()
    }
    return {...active, recenterMs:gpu.draws[home].completed-recenter,
      playing:v.isConnected && !v.paused && v.videoWidth > 0}
  })
  assert(sample.offset && sample.playing, 'Zoom and recenter must keep the original decoder playing')
  assert(sample.completions > 0 && sample.peakPending <= 2, 'Camera frames need bounded GPU progress')
  assert(sample.uploads > 0 && sample.uploads <= sample.presented+2, 'Do not upload duplicate pictures on camera input')
  return sample
}
