// Exercise the production GPU stages with known energy, including narrow
// stripes that do not align with the reduction grid. No network or media.
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import assert from 'node:assert/strict'
const { chromium } = createRequire(import.meta.url)('playwright')
const shaders = Object.fromEntries(['light.vert', 'light.frag', 'light.wgsl', 'interior.vert', 'interior.frag', 'interior.wgsl']
  .map(k => [k, readFileSync(new URL('../src/space/' + k, import.meta.url), 'utf8')]))
const browser = await chromium.launch({ args: [
  '--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader','--enable-webgl',
  '--ignore-gpu-blocklist','--enable-unsafe-webgpu','--enable-features=Vulkan','--disable-vulkan-surface'
] })
try {
  const page = await browser.newPage()
  await page.route('**/*', route => route.fulfill({contentType: 'text/html', body: '<canvas></canvas>'}))
  await page.goto('https://localhost/')
  const results = await page.evaluate(async s => {
    const gl = document.querySelector('canvas').getContext('webgl2')
    const compile = name => {
      const program = gl.createProgram()
      for (const [stage, ext] of [[gl.VERTEX_SHADER, '.vert'], [gl.FRAGMENT_SHADER, '.frag']]) {
        const shader = gl.createShader(stage)
        gl.shaderSource(shader, s[name + ext])
        gl.compileShader(shader)
        if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader))
        gl.attachShader(program, shader)
      }
      gl.linkProgram(program)
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program))
      return program
    }
    compile('interior')
    // Exercise the actual Den material with the lamp switched independently
    // of incoming sky light, screen spill and a second light in the room.
    s['pendant.vert'] = s['interior.vert'].split('void main(')[0] + s['light.vert'].slice(s['light.vert'].indexOf('void main('))
    s['pendant.frag'] = s['interior.frag'].split('void main(){')[0] + `
      uniform vec3 skyTest, screenTest;
      uniform vec3 eyeTest;
      uniform int checkMode;
      void main() {
        if(checkMode==1){color=vec4(pendantBeam(eyeTest),1.);return;}
        if(checkMode>1){
          vec4 opt=roomFinish(checkMode);
          color=vec4(coatReturn(opt,eyeTest.x).r,bodyReturn(opt,eyeTest.x).r,opt.a,1.);
          return;
        }
        color = pendant(vec3(5.35,1.91,1.34),vec3(0.,0.,1.),normalize(eyeTest),
                        vec2(.028,.55),.001,skyTest,screenTest,189);
      }`
    const shade = compile('pendant')
    gl.useProgram(shade)
    gl.viewport(0,0,1,1)
    gl.disable(gl.DITHER)
    const uniform = name => gl.getUniformLocation(shade,name)
    const black = [0,0,0]
    const measure = (sky,screen,lamp,neighbor,view = [0,0,1]) => {
      const probe = new Uint8Array(4)
      gl.uniform3fv(uniform('skyTest'),sky)
      gl.uniform3fv(uniform('screenTest'),screen)
      gl.uniform3fv(uniform('eyeTest'),view)
      gl.uniform4f(uniform('sourceDiscs[3]'),5.35,1.881,1.03,.097)
      gl.uniform4f(uniform('sourcePower[3]'),...lamp,0)
      gl.uniform4f(uniform('sourceDiscs[0]'),5.35,1.91,3.1,.13)
      gl.uniform4f(uniform('sourcePower[0]'),...neighbor,0)
      gl.drawArrays(gl.TRIANGLES,0,3)
      gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,probe)
      if(gl.getError()!==gl.NO_ERROR) throw Error('Den pendant readback failed')
      return Array.from(probe.slice(0,3))
    }
    const pendant = {
      dark:measure(black,black,black,black),
      daylight:measure([.8,.8,.8],black,black,black),
      screen:measure(black,[0,0,.5],black,black),
      on:measure(black,black,[24,16,6],black),
      aligned:measure(black,black,black,[5,4,3]),
      away:measure(black,black,black,[5,4,3],[1,0,1])
    }
    // Aim rays from the bulb through the open lip, two panes and a lead seam.
    gl.uniform1i(uniform('checkMode'),1)
    const beam = (u,h) => {
      const r=.354*(.953-(h-.38)*.103/.2)
      return measure(black,black,black,black,[5.35+4*r*Math.sin(2*Math.PI*u),
        1.881+4*(.322*h-.121),1.03+4*r*Math.cos(2*Math.PI*u)])
    }
    const rays={open:measure(black,black,black,black,[5.35,.8,1.03]),
      ruby:beam(.03125,.578),opal:beam(.03125,.415),join:beam(0,.578)}
    const finish = (id,cosine=1) => {
      gl.uniform1i(uniform('checkMode'),id)
      return measure(black,black,black,black,[cosine,0,0])
    }
    const optics={cloth:finish(60),brass:finish(244),wood:finish(243),rim:finish(243,.1)}
    const program = compile('light')
    gl.useProgram(program)
    gl.disable(gl.DITHER)
    const adapter = await navigator.gpu.requestAdapter()
    const device = await adapter.requestDevice()
    device.pushErrorScope('validation')
    const module = device.createShaderModule({code:s['light.wgsl']})
    for (const shader of [module, device.createShaderModule({code:s['interior.wgsl']})]) {
      for (const msg of (await shader.getCompilationInfo()).messages) {
        if (msg.type === 'error') throw Error(msg.lineNum + ' ' + msg.message)
      }
    }
    const pipelines = await Promise.all(['integrate', 'fs'].map(entryPoint => device.createRenderPipelineAsync({
      layout:'auto', vertex:{module,entryPoint:'vs'}, fragment:{module,entryPoint,targets:[{format:'rgba8unorm'}]}
    })))
    const nativeIntegration = await device.createRenderPipelineAsync({
      layout:'auto', vertex:{module,entryPoint:'vs'},
      fragment:{module,entryPoint:'integrate',constants:{NATIVE_LIGHT_SAMPLING:1},targets:[{format:'rgba8unorm'}]}
    })
    const scale = device.createBuffer({size:16, usage:GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST})
    const sampler = device.createSampler({magFilter:'linear', minFilter:'linear'})
    const width = 387, height = 198
    const sizes = [[width,height],[96,64],[12,5]]
    const raster = new Uint8Array(width*height*4)
    const textures = sizes.map(size => device.createTexture({size, format:'rgba8unorm',
      usage:GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC | GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING}))
    const targets = sizes.map(([w,h],i) => {
      const t = gl.createTexture()
      gl.activeTexture(gl.TEXTURE0+i)
      gl.bindTexture(gl.TEXTURE_2D,t)
      gl.texStorage2D(gl.TEXTURE_2D,1,gl.RGBA8,w,h)
      gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR)
      const fb = gl.createFramebuffer()
      gl.bindFramebuffer(gl.FRAMEBUFFER,fb)
      gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,t,0)
      return fb
    })
    const samples = []
    for (const native of [false,true]) for (const [mode,sy] of [['off',1],['on',1],['stripe',1],['letterbox',2],['crop',0.5],['gray',1]]) {
      raster.fill(0)
      for (let y=0;y<height;y++) for (let x=0;x<width;x++) {
        const i=(y*width+x)*4
        raster[i+3]=255
        if (mode==='stripe') {
          if (x===74 && y<height/2) raster[i]=255
          if (y===127 && x>=width*2/3) raster[i+2]=255
        } else if (mode==='crop') {
          if (y<45 || y>=height-45) raster[i]=255
        } else if (mode!=='off') raster.fill(mode==='gray'?128:255,i,i+3)
      }
      gl.activeTexture(gl.TEXTURE0)
      gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,width,height,gl.RGBA,gl.UNSIGNED_BYTE,raster)
      gl.uniform2f(gl.getUniformLocation(program,'rasterScale'),1,sy)
      device.queue.writeTexture({texture:textures[0]},raster,{bytesPerRow:width*4},sizes[0])
      device.queue.writeBuffer(scale,0,new Float32Array([1,sy,0,0]))
      const enc=device.createCommandEncoder()
      const passes=native ? [nativeIntegration,pipelines[1]] : pipelines
      for (const [i,pipeline] of passes.entries()) {
        gl.bindFramebuffer(gl.FRAMEBUFFER,targets[i+1])
        gl.uniform1i(gl.getUniformLocation(program,'picture'),i)
        gl.uniform1i(gl.getUniformLocation(program,'reducing'),1-i)
        gl.viewport(0,0,...sizes[i+1])
        gl.drawArrays(gl.TRIANGLES,0,3)
        if (gl.getError()!==gl.NO_ERROR) throw Error('GL integration failure')
        const pass=enc.beginRenderPass({colorAttachments:[{view:textures[i+1].createView(),
          loadOp:'clear', clearValue:[0,0,0,0], storeOp:'store'}]})
        pass.setPipeline(pipeline)
        pass.setBindGroup(0,device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[
          {binding:0,resource:textures[i].createView()}, i ? {binding:1,resource:sampler} : {binding:2,resource:{buffer:scale}}
        ]}))
        pass.draw(3)
        pass.end()
      }
      const read=device.createBuffer({size:256,usage:GPUBufferUsage.MAP_READ|GPUBufferUsage.COPY_DST})
      enc.copyTextureToBuffer({texture:textures[2],origin:[0,4,0]},{buffer:read,bytesPerRow:256},[6,1])
      device.queue.submit([enc.finish()])
      await read.mapAsync(GPUMapMode.READ)
      const gpu=Array.from(new Uint8Array(read.getMappedRange(),0,24))
      read.unmap()
      const rgb=new Uint8Array(24)
      gl.readPixels(0,4,6,1,gl.RGBA,gl.UNSIGNED_BYTE,rgb)
      samples.push({mode,native,gpu,gl:Array.from(rgb)})
    }
    const error=await device.popErrorScope()
    if (error) throw Error(error.message)
    return {samples,pendant,rays,optics}
  },shaders)
  const {dark,daylight,screen,on,aligned,away}=results.pendant
  assert.deepEqual(dark,[0,0,0])
  assert(daylight[0]>30 && daylight[0]>daylight[2],JSON.stringify(results.pendant))
  assert(screen[2]>20 && screen[0]===0)
  assert(on[0]>daylight[0] && on[1]>daylight[1])
  assert(aligned[0]>away[0]+10 && away[0]>0)
  console.log('Den stained glass passed', results.pendant)
  console.log('Transmission and finishes', results.rays, results.optics)
  const {open,ruby,opal,join}=results.rays
  assert.deepEqual(open,[255,255,255])
  assert(ruby[0]>ruby[1] && opal[1]>ruby[1] && join[0]<ruby[0])
  const {cloth,brass,wood,rim}=results.optics
  assert(cloth[2]>wood[2] && brass[1]===0 && brass[0]>wood[0] && rim[0]>wood[0])
  for (const [coat,body] of [cloth,brass,wood,rim]) assert(coat+body<=256)
  for (const {mode,native,gpu,gl} of results.samples) {
    const expected = {on:255,off:0,letterbox:180,crop:0,gray:118,stripe:0}[mode]
    for (const [index,value] of gpu.entries()) {
      const stripe = mode==='stripe' && (index===0 || index===22)
      const target = stripe ? 255/Math.sqrt(index===0?129:99) : index%4===3?255:expected
      // A one-pixel stripe can fall between native strata. Bound its
      // integrated error while keeping exact web parity for all cases.
      const sampledStripe = native && stripe
      assert(Math.abs(value-target)<(sampledStripe?3:1.6), [mode,native,index,value,target])
      assert(Math.abs(value-gl[index])<=(sampledStripe?3:1), [mode,native,index,value,gl[index]])
    }
    console.log(mode,native?'native sampling passed':'passed on WebGL2 and WebGPU')
  }
} finally { await browser.close() }
