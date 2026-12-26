// Usage: node tests/graphics-backends.mjs <static-site build directory>
// Real Wasm and GPU API calls on a test rasterizer. Faults are injected here
// only. This exercises negotiation and recovery, not hardware performance.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { existsSync } from 'node:fs'
import { join, resolve } from 'node:path'
const { chromium } = createRequire(import.meta.url)('playwright')
const root = resolve(process.argv[2])
const origin = 'https://bluefin.mov'
const browser = await chromium.launch({ args: [
  '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader',
  '--enable-webgl', '--ignore-gpu-blocklist', '--enable-unsafe-webgpu',
  '--enable-features=Vulkan', '--disable-vulkan-surface'
] })

function instrument(mode) {
  // Mobile browsers can deliver visible display callbacks while the
  // document itself lacks focus. This must not apply a second frame cap.
  if (mode === 'normal') Object.defineProperty(Document.prototype, 'hasFocus', {value: () => false})
  const stats = window.graphics = { contexts: [], adapters: [], devices: [], bindings: 0, textures: 0, lenses: 0, diffusions: 0, largestLens: 0, largestFilter: 0, submits: 0, paints: 0, copies: 0, caveat: false }
  let pendingLenses = 0
  const hook = (object, method, handler) => {
    const original = object[method]
    object[method] = function (...args) { return handler(original.bind(this), args, this) }
  }
  Object.defineProperty(GPUAdapterInfo.prototype, 'isFallbackAdapter', { get: () => mode === 'software' })
  if (mode === 'missing') Object.defineProperty(navigator, 'gpu', {value: undefined})
  hook(GPU.prototype, 'requestAdapter', async (run, args) => {
    const level = args[0]?.featureLevel ?? 'core'
    stats.adapters.push(level)
    if (level === 'core' && mode === 'compat') return null
    if (level === 'core' && mode === 'restricted') throw new TypeError('Core unavailable')
    if (mode === 'absent' || mode === 'webgl') return Promise.resolve(null)
    if (mode === 'stalled') return new Promise(() => {})
    const adapter = await run(...args)
    if (mode === 'restricted' && adapter) {
      Object.defineProperty(adapter.limits, 'maxStorageBuffersInVertexStage', {value: 0})
    }
    return adapter
  })
  hook(GPUAdapter.prototype, 'requestDevice', (run, [desc]) => {
    stats.devices.push({ features: [...desc.requiredFeatures], limits: { ...desc.requiredLimits } })
    if (mode === 'rejected' || (mode === 'retry' && stats.devices.length === 1))
      return Promise.reject(new DOMException('Test device refusal', 'OperationError'))
    return run(desc).then(device => {
      if (mode === 'lost') window.destroyDevice = () => device.destroy()
      return device
    })
  })
  hook(GPUDevice.prototype, 'createBindGroup', (run, [desc]) => {
    if (desc.label === 'instance_bind_group') {
      stats.bindings++
      if (desc.entries[0].resource instanceof GPUTextureView) stats.textures++
    }
    return run(desc)
  })
  hook(GPUDevice.prototype, 'popErrorScope', async (run, args) => {
    const error = await run(...args)
    return (mode === 'validation' || (mode === 'vertex' && stats.bindings === 1)) ? new GPUValidationError('Test validation failure') : error
  })
  if (mode === 'normal') {
    const frame = window.requestAnimationFrame.bind(window)
    window.requestAnimationFrame = callback => frame(t => {
      const clock = window.controlledDisplayTime
      if (clock) {
        // Every callback in a display frame receives the same timestamp.
        // Slow screenshots and software draws must not exhaust the fling
        // before the six display callbacks under test have been observed.
        if (clock.frame !== t) {
          clock.frame = t
          clock.time += 1000 / 60
        }
        t = clock.time
      }
      callback(window.heldFrame ?? t)
    })
  }
  hook(GPUCommandEncoder.prototype, 'beginRenderPass', (run, args) => {
    const pass = run(...args)
    if (args[0].label === 'glass diffusion') {
      stats.diffusions++
      hook(pass, 'setViewport', (draw, rect) => {
        stats.largestFilter = Math.max(stats.largestFilter, rect[2] * rect[3])
        return draw(...rect)
      })
    }
    return pass
  })
  hook(GPUCommandEncoder.prototype, 'copyTextureToTexture', (run, args) => {
    if (args[1].texture.label === 'glass backdrop') {
      const { width, height } = args[2]
      pendingLenses++
      stats.lenses++
      stats.largestLens = Math.max(stats.largestLens, width * height)
    }
    return run(...args)
  })
  // Budget upload volume, independent of the GPU or the test runner's speed.
  stats.firstMaskPixels = 0
  hook(GPUQueue.prototype, 'writeTexture', (run, args) => {
    if (!stats.submits && args[0].texture.format === 'r8unorm') {
      const size = args[3]
      stats.firstMaskPixels += (size.width ?? size[0]) * (size.height ?? size[1])
    }
    return run(...args)
  })
  hook(GPUQueue.prototype, 'submit', (run, args) => {
    if (!stats.submits) {
      const canvas = document.querySelector('body > canvas')
      stats.firstFrame = [canvas.width, canvas.height, pendingLenses]
    }
    stats.submits++
    stats.maxLenses = Math.max(stats.maxLenses || 0, pendingLenses)
    pendingLenses = 0
    if (mode === 'lost' && stats.bindings === 2) stats.restored = true
    return run(...args)
  })
  hook(GPUCanvasContext.prototype, 'configure', (run, [opts]) => {
    stats.preferred = opts.format === navigator.gpu.getPreferredCanvasFormat()
    return run(opts)
  })
  hook(HTMLCanvasElement.prototype, 'getContext', (run, args, canvas) => {
    if (canvas.isConnected && ['webgpu', 'webgl2', '2d'].includes(args[0])) {
      stats.contexts.push(args[0])
      if (mode === 'surface' && args[0] === 'webgpu') return null
      if (args[0] === 'webgl2') {
        stats.caveat ||= args[1]?.failIfMajorPerformanceCaveat === true
        if (mode === 'absent') return null
        // Let the test rasterizer exercise the real WebGL paths, without
        // changing the application's hardware requirement.
        if (mode === 'webgl') return run(args[0], { ...args[1], failIfMajorPerformanceCaveat: false })
      }
    }
    return run(...args)
  })
  if (mode === 'webgl') {
    // Override the software adapter label only in this dedicated test.
    hook(WebGL2RenderingContext.prototype, 'getParameter', (run, args) => {
      const value = run(...args)
      return typeof value === 'string' && /swiftshader|llvmpipe/i.test(value) ? 'Test GPU' : value
    })
  }
  hook(WebGL2RenderingContext.prototype, 'copyTexSubImage2D', (run, args, context) => {
    if (context.canvas.isConnected && args[7] === 124 && args[6] >= 740) stats.copies++
    return run(...args)
  })
  hook(CanvasRenderingContext2D.prototype, 'clearRect', (run, args, context) => {
    if (context.canvas.isConnected) stats.paints++
    return run(...args)
  })
}

async function check(mode) {
  const ctx = await browser.newContext({ serviceWorkers: 'block', deviceScaleFactor: 2,
    viewport: { width: 390, height: 720 }, isMobile: true, hasTouch: true })
  const page = await ctx.newPage()
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await ctx.route('**/*', route => {
    const url = new URL(route.request().url())
    const path = join(root, url.pathname === '/' ? 'index.html' : url.pathname)
    if (url.origin !== origin || !existsSync(path)) return route.abort()
    return route.fulfill({ path })
  })
  const cdp = await ctx.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true,
    hasUserVerification: true, isUserVerified: true, hasPrf: true, hasHmacSecret: true
  } })
  await page.addInitScript(instrument, mode)
  page.setDefaultTimeout(15000)
  try {
    await page.goto(origin)
    for (let i = 0; i < 2 && await page.locator('#gate').count(); i++) {
      await page.locator('#unlock').click()
      await page.waitForFunction(() => !document.querySelector('#gate') || !document.querySelector('#unlock').disabled)
    }
    await page.waitForFunction(() => window.graphics.submits || window.graphics.paints || window.graphics.copies)
    if (mode === 'normal') await page.waitForFunction(() => window.graphics.lenses > 0)
    const stats = await page.evaluate(() => window.graphics)
    if (mode === 'normal') {
      assert.deepEqual(stats.firstFrame, [390 * 2, 720 * 2, 2],
        'Home and its controls should draw on the first submission at the correct backing size')
      const pixels = stats.firstFrame[0] * stats.firstFrame[1]
      assert(stats.firstMaskPixels > 0 && stats.firstMaskPixels <= pixels * 2,
        `Home uploaded ${stats.firstMaskPixels} mask pixels for ${pixels} screen pixels`)
      assert.equal(stats.largestLens, 370 * 62 * 4, 'Copy only the navigation backdrop at 2×')
      assert.equal(stats.diffusions, stats.lenses, 'Filter each resting backdrop once before bending it')
      assert.equal(stats.largestFilter, Math.ceil(370 * 2 / 6) * Math.ceil(62 * 2 / 6),
        'Diffuse only the reduced backdrop, including partial blocks')
      assert.equal(stats.maxLenses, 2,
        'The header and bottom bar each need a single lens, including at rest')
    }
    const gpu = ['normal', 'compat', 'restricted', 'vertex', 'retry', 'lost'].includes(mode)
    assert.deepEqual(errors, [])
    assert.equal(stats.submits > 0, gpu)
    assert.equal(stats.paints > 0, !gpu && mode !== 'webgl')
    assert.equal(stats.copies > 0, mode === 'webgl', 'WebGL2 must sample the navigation backdrop')
    assert.equal(stats.caveat, !gpu)
    assert.equal(stats.devices.length, { normal: 1, compat: 1, restricted: 1, vertex: 1, retry: 2, validation: 1, rejected: 2, lost: 1 }[mode] ?? 0)
    if (stats.devices.length) assert.equal(stats.contexts[0], 'webgpu')
    if (['compat', 'restricted', 'software', 'webgl', 'absent'].includes(mode))
      assert.deepEqual(stats.adapters, ['core', 'compatibility'])
    if (mode === 'missing') assert.deepEqual(stats.adapters, [])
    if (gpu) {
      if (mode === 'normal') assert.deepEqual(stats.adapters, ['core'])
      assert.equal(stats.bindings, mode === 'vertex' ? 2 : 1)
      assert.equal(stats.textures, ['compat', 'restricted', 'retry', 'vertex'].includes(mode) ? 1 : 0)
      assert.equal(stats.preferred, true)
      assert(!stats.contexts.includes('webgl2'))
      const desc = stats.devices.at(-1)
      assert.deepEqual(desc.features, [])
      assert.equal(desc.limits.maxStorageBuffersPerShaderStage, ['restricted', 'retry'].includes(mode) ? 0 : 1)
      assert.equal(desc.limits.maxComputeInvocationsPerWorkgroup, 0)
      if (mode === 'retry') assert(desc.limits.maxTextureDimension2D <= 8192)
    }
    const canvas = page.locator('body > canvas')
    assert.equal(await canvas.count(), 1)
    await page.waitForFunction(() => document.querySelector('body > canvas')?.width === 780)
    if (mode === 'normal') {
      // Allow the short public shelf to scroll for the gesture tests.
      await page.setViewportSize({width:390,height:490})
      await page.waitForFunction(() => document.querySelector("body > canvas")?.height === 980)
      // Queue the next input before each draw. An invalidation consumed
      // by the current frame must not strand the following input until
      // the frame after next. Include coalesced moves and a direction change.
      const drag = await page.evaluate(async () => {
        const canvas = document.querySelector('body > canvas')
        const send = (type, y) => canvas.dispatchEvent(new PointerEvent('pointer' + type, {
          pointerType: 'touch', pointerId: 2, isPrimary: true, bubbles: true,
          cancelable: true, clientX: 148, clientY: y, button: 0, buttons: 1
        }))
        const samples = []
        const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
        await frame()
        send('down', 360)
        await new Promise(done => {
          let i = 0
          function move() {
            samples.push(window.graphics.submits)
            if (++i > 14) return done()
            requestAnimationFrame(move)
            const y = 360 - Math.min(i, 16 - i) * 14
            send('move', y + (i > 8 ? -4.25 : 4.25))
            send('move', y)
          }
          requestAnimationFrame(move)
        })
        send('cancel', 332)
        for (let i = 0; i < 3; i++) await frame()
        const stopped = window.graphics.submits
        for (let i = 0; i < 4; i++) await frame()
        return { samples, idle: window.graphics.submits - stopped }
      })
      assert(drag.samples.slice(3).every((v, i) => v === drag.samples[i + 2] + 1),
        'A continuous drag should paint once per display callback: ' + drag.samples)
      assert.equal(drag.idle, 0, 'Cancelling the drag must return the renderer to idle')
      const wheel = await page.evaluate(() => new Promise(done => {
        const canvas = document.querySelector('body > canvas')
        const frames = []
        function step() {
          frames.push(window.graphics.submits)
          if (frames.length > 10) return done(frames)
          requestAnimationFrame(step)
          canvas.dispatchEvent(new WheelEvent('wheel', {
            bubbles: true, cancelable: true, clientX: 148, clientY: 355, deltaY: 4.5
          }))
        }
        requestAnimationFrame(step)
      }))
      assert(wheel.slice(3).every((v, i) => v === wheel[i + 2] + 1),
        'Wheel input must not skip alternate frames: ' + wheel)
      // Dispatch a real pan, then deliver callbacks with the same display
      // timestamp. Elapsed CPU time must not advance inertial scrolling.
      await page.evaluate(async () => {
        const canvas = document.querySelector('body > canvas')
        const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
        // Deliver a fixed sample history even on a slow software adapter.
        const end = performance.now()
        const send = (type, i) => {
          const event = new PointerEvent('pointer' + type, {
            pointerType: 'touch', pointerId: 3, isPrimary: true, bubbles: true,
            cancelable: true, clientX: 148, clientY: 355 - i * 16, button: 0, buttons: type === 'up' ? 0 : 1
          })
          Object.defineProperty(event, 'timeStamp', { value: end - (6 - i) * 14 })
          canvas.dispatchEvent(event)
        }
        send('down', 0)
        for (let i = 1; i <= 6; i++) send('move', i)
        send('up', 6)
        window.heldFrame = performance.now()
        for (let i = 0; i < 3; i++) await frame()
      })
      const clip = { x: 20, y: 165, width: 300, height: 235 }
      const held = await page.screenshot({ clip })
      await page.waitForTimeout(100)
      assert(held.equals(await page.screenshot({ clip })), 'Late callbacks must not move a held frame')
      await page.evaluate(() => {
        window.controlledDisplayTime = { time: window.heldFrame, frame: null }
        delete window.heldFrame
      })
      const coast = await page.evaluate(async () => {
        const samples = []
        for (let i = 0; i < 6; i++) {
          await new Promise(resolve => requestAnimationFrame(resolve))
          samples.push(window.graphics.submits)
        }
        return samples
      })
      assert(coast.slice(1).every((v, i) => v === coast[i] + 1),
        'Visible momentum must follow display callbacks even without focus: ' + coast)
      assert(!held.equals(await page.screenshot({ clip })), 'Momentum must resume on the next display frame')
      await page.evaluate(() => { delete window.controlledDisplayTime })
    }
    if (mode === 'lost') {
      await page.evaluate(() => {
        window.originalCanvas = document.querySelector('body > canvas')
        window.destroyDevice()
      })
      await page.waitForFunction(() => window.graphics.devices.length === 2 && window.graphics.bindings === 2)
      await page.waitForFunction(() => window.graphics.restored)
      assert.deepEqual(await page.evaluate(() => [window.originalCanvas.width, window.originalCanvas.height]), [780, 1440])
      assert(await page.evaluate(() => window.originalCanvas === document.querySelector('body > canvas')))
      assert.equal(await page.locator('#gate').count(), 0)
    }
    const beforeResize = await page.evaluate(() => window.graphics.submits + window.graphics.paints + window.graphics.copies)
    await page.setViewportSize({ width: 720, height: 390 })
    await page.waitForFunction(() => document.querySelector('body > canvas')?.width === 1440)
    await page.waitForFunction(before => window.graphics.submits + window.graphics.paints + window.graphics.copies > before,
      beforeResize)
    assert.deepEqual(errors, [])
    if (gpu) assert.equal(await page.evaluate(() => window.graphics.bindings), ['lost', 'vertex'].includes(mode) ? 2 : 1)
    console.log(mode, 'passed', [...new Set(stats.contexts)].join(' → '))
  } catch (error) {
    console.error(mode, errors, await page.evaluate(() => window.graphics))
    throw error
  } finally {
    await ctx.close()
  }
}

try {
  for (const mode of ['normal', 'compat', 'restricted', 'vertex', 'webgl', 'missing', 'retry', 'lost', 'surface', 'rejected', 'validation', 'software', 'absent', 'stalled']) await check(mode)
} finally {
  await browser.close()
}
