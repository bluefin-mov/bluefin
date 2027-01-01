// Offscreen shader checks only: no app, media, network, or input events.
// Optional baseline path compares helper results against an earlier shader.
import assert from 'node:assert/strict'
import {createRequire} from 'node:module'
import {readFileSync} from 'node:fs'
const {chromium} = createRequire(import.meta.url)('playwright')
const candidate = readFileSync(new URL('../src/space/interior.wgsl', import.meta.url), 'utf8')
const baseline = process.argv[2] ? readFileSync(process.argv[2], 'utf8') : candidate
const browser = await chromium.launch({args:[
  '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader',
  '--ignore-gpu-blocklist', '--enable-unsafe-webgpu'
]})
try {
  const page = await browser.newPage()
  await page.route('**/*', route => route.fulfill({contentType:'text/html',body:'<!doctype html>'}))
  await page.goto('https://localhost/')
  const result = await page.evaluate(async ({candidate, baseline}) => {
    const adapter = await navigator.gpu.requestAdapter()
    if (!adapter) throw Error('WebGPU adapter unavailable')
    const device = await adapter.requestDevice()
    device.pushErrorScope('validation')
    const offsets = {}; let size = 0
    const fields = candidate.slice(candidate.indexOf('struct Scene {'), candidate.indexOf('@group(0)'))
    for (const m of fields.matchAll(/(\w+):\s*(mat4x4f|vec4f|array<vec4f,(\d+)>)/g)) {
      offsets[m[1]] = size / 4
      size += m[2] === 'mat4x4f' ? 64 : 16 * +(m[3] || 1)
    }
    const uniform = device.createBuffer({size, usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
    const count = 256, bytes = count * 3 * 16
    const output = device.createBuffer({size:bytes, usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_SRC})
    const read = device.createBuffer({size:bytes, usage:GPUBufferUsage.MAP_READ|GPUBufferUsage.COPY_DST})
    const probe = `
      @group(1) @binding(0) var<storage,read_write> checks:array<vec4f>;
      @compute @workgroup_size(64) fn check(@builtin(global_invocation_id) id:vec3u) {
        let x=f32(id.x%16u)/15.; let y=f32(id.x/16u)/15.;
        let p=vec3f((x-.5)*8.,y*3.,(y-.5)*6.);
        let uv=parallaxUV(p,vec3f(.2,1.,-.3),vec2f(x,y));
        checks[id.x*3u]=vec4f(roomEra(),cabinetZ(),rackWeight(p),select(0.,1.,hasPhosphor()));
        checks[id.x*3u+1u]=vec4f(uv,0.,0.);
        checks[id.x*3u+2u]=vec4f(dialLight(p,vec3f(0.,0.,1.),normalize(vec3f(.3,1.,1.))),0.);
      }`
    async function pipeline(source, constants) {
      const module = device.createShaderModule({code:source+probe})
      const errors=(await module.getCompilationInfo()).messages.filter(m=>m.type==='error')
      if (errors.length) throw Error(errors.map(e=>`${e.lineNum}: ${e.message}`).join('\n'))
      return device.createComputePipelineAsync({layout:'auto',compute:{module,entryPoint:'check',constants}})
    }
    // An older reference shader read these fields inline.
    if (!baseline.includes('fn roomEra()')) baseline += '\nfn roomEra()->f32 {return scene.media.x;}\n'
    if (!baseline.includes('fn hasPhosphor()')) baseline += '\nfn hasPhosphor()->bool {return scene.phosphor[1].w>0.;}\n'
    const before=await pipeline(baseline,{}), generic=await pipeline(candidate,{})
    const specialized=await pipeline(candidate,{PENTHOUSE:1})
    // The browser specializes only the color fragment, keeping one vertex transform.
    const roomModule=device.createShaderModule({code:candidate})
    const formats=['float32x3','float32x3','float32x2','float32','float32x3',
      'unorm8x4','unorm8x4','unorm8x4','unorm8x4']
    const positions=[0,12,24,32,36,48,52,56,60]
    const vertex={module:roomModule,entryPoint:'vs',buffers:[{arrayStride:64,
      attributes:formats.map((format,shaderLocation)=>({format,shaderLocation,offset:positions[shaderLocation]}))}]}
    const depthStencil={format:'depth24plus',depthWriteEnabled:true,depthCompare:'less-equal'}
    const format='rgba8unorm'
    const depthFragment={module:roomModule,entryPoint:'penthouse_depth',targets:[{format,writeMask:0}]}
    await device.createRenderPipelineAsync({layout:'auto',vertex,depthStencil,fragment:depthFragment})
    for(const constants of [{},{PENTHOUSE:1}]) {
      await device.createRenderPipelineAsync({layout:'auto',vertex,depthStencil,
        fragment:{module:roomModule,entryPoint:'fs',constants,targets:[{format}]}})
    }

    // The depth pass must never fill holes in decals, the sky or reflections.
    // Draw a farther green triangle over each sample. Only the solid room and
    // OLED should still show the original red clear color, including its alpha.
    const cases=[[52,0],[20,1],[12,1],[104,1],[53,0],[57,0],[63,0],[52,8],[52,1],[20,0]]
    const sampleModule=device.createShaderModule({code:`
      struct Sample {
        @builtin(position) pos:vec4f,
        @location(3) @interpolate(flat, either) materialBatch:vec2i,
      }
      @vertex fn sample(@builtin(vertex_index) v:u32, @builtin(instance_index) id:u32)->Sample {
        let batches=array(${cases.map(([m,b])=>`vec2i(${m},${b})`).join(',')});
        let p=array(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.))[v];
        return Sample(vec4f(p,.25,1.),batches[id]);
      }
      @vertex fn behind(@builtin(vertex_index) v:u32)->@builtin(position) vec4f {
        let p=array(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.))[v];
        return vec4f(p,.75,1.);
      }
      @fragment fn green()->@location(0) vec4f { return vec4f(0.,1.,0.,1.); }
    `})
    const coverage=await device.createRenderPipelineAsync({layout:'auto',depthStencil,
      vertex:{module:sampleModule,entryPoint:'sample'},fragment:depthFragment})
    const behind=await device.createRenderPipelineAsync({layout:'auto',depthStencil,
      vertex:{module:sampleModule,entryPoint:'behind'},
      fragment:{module:sampleModule,entryPoint:'green',targets:[{format}]}})
    const extent=[cases.length,1]
    const color=device.createTexture({size:extent,format,usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.COPY_SRC})
    const depth=device.createTexture({size:extent,format:depthStencil.format,usage:GPUTextureUsage.RENDER_ATTACHMENT})
    const encoder=device.createCommandEncoder()
    const pass=encoder.beginRenderPass({
      colorAttachments:[{view:color.createView(),loadOp:'clear',clearValue:[1,0,0,1],storeOp:'store'}],
      depthStencilAttachment:{view:depth.createView(),depthLoadOp:'clear',depthClearValue:1,depthStoreOp:'discard'}
    })
    pass.setPipeline(coverage)
    for(let x=0;x<cases.length;x++) {
      pass.setScissorRect(x,0,1,1)
      pass.draw(3,1,0,x)
    }
    pass.setScissorRect(0,0,cases.length,1)
    pass.setPipeline(behind)
    pass.draw(3)
    pass.end()
    encoder.copyTextureToBuffer({texture:color},{buffer:read,bytesPerRow:256},extent)
    device.queue.submit([encoder.finish()])
    await read.mapAsync(GPUMapMode.READ)
    const pixels=new Uint8Array(read.getMappedRange())
    cases.forEach(([m,b],x)=>{
      const expected=x<2?[255,0,0,255]:[0,255,0,255]
      if(expected.some((v,i)=>v!==pixels[x*4+i])) throw Error(`Unexpected depth for material ${m}, batch ${b}`)
    })
    read.unmap()

    async function run(pipeline, values) {
      device.queue.writeBuffer(uniform,0,values)
      const a=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[{binding:0,resource:{buffer:uniform}}]})
      const b=device.createBindGroup({layout:pipeline.getBindGroupLayout(1),entries:[{binding:0,resource:{buffer:output}}]})
      const encoder=device.createCommandEncoder(), pass=encoder.beginComputePass()
      pass.setPipeline(pipeline);pass.setBindGroup(0,a);pass.setBindGroup(1,b);pass.dispatchWorkgroups(count/64);pass.end()
      encoder.copyBufferToBuffer(output,0,read,0,bytes);device.queue.submit([encoder.finish()])
      await read.mapAsync(GPUMapMode.READ)
      const result=new Float32Array(read.getMappedRange()).slice();read.unmap();return result
    }
    let comparisons=0,maxError=0
    for (const era of [5,6,7,8,9,10]) {
      const values=new Float32Array(size/4)
      values.set([era,1,0,1],offsets.media)
      const tube=era<=6
      values[offsets.phosphor+7]=tube ? .1 : 0
      values.set([.1,.8,0,0],offsets.receiver)
      values.set([.1,.4,-.2,1],offsets.rack)
      values.set([0,.7,0,0],offsets.transport)
      const expected=await run(before,values)
      if(expected[0]!==era || expected[3]!==Number(tube) || Math.abs(expected[1]-(era===5?-2.118:-1.59))>1e-5)
        throw Error('Probe did not return the requested room uniforms')
      for(const pipeline of era===10?[generic,specialized]:[generic]) {
        if (pipeline===specialized) {
          // Deliberately conflict with the override. This catches helpers
          // silently falling back to the generic room and CRT uniforms.
          values[offsets.media]=5
          values[offsets.phosphor+7]=.1
        }
        const actual=await run(pipeline,values)
        for(let i=0;i<actual.length;i++) {
          const error=Math.abs(actual[i]-expected[i]);maxError=Math.max(maxError,error)
          if(!Number.isFinite(actual[i]) || error>1e-5) throw Error(`era ${era}, component ${i}: ${actual[i]} != ${expected[i]}`)
        }
        comparisons++
      }
    }
    const validation=await device.popErrorScope()
    if(validation) throw Error(validation.message)
    device.destroy()
    return {comparisons,pointsPerComparison:count,maxError,depthCases:cases.length}
  },{candidate,baseline})
  assert.equal(result.comparisons,7)
  console.log(JSON.stringify(result))
} finally { await browser.close() }
