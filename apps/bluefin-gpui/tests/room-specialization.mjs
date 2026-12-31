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
        checks[id.x*3u]=vec4f(roomEra(),cabinetZ(),rackWeight(p),0.);
        checks[id.x*3u+1u]=vec4f(uv,0.,0.);
        checks[id.x*3u+2u]=vec4f(dialLight(p,vec3f(0.,0.,1.),normalize(vec3f(.3,1.,1.))),0.);
      }`
    async function pipeline(source, constants) {
      if (!source.includes('fn roomEra()')) source += '\nfn roomEra()->f32 {return scene.media.x;}\n'
      const module = device.createShaderModule({code:source+probe})
      const errors=(await module.getCompilationInfo()).messages.filter(m=>m.type==='error')
      if (errors.length) throw Error(errors.map(e=>`${e.lineNum}: ${e.message}`).join('\n'))
      return device.createComputePipelineAsync({layout:'auto',compute:{module,entryPoint:'check',constants}})
    }
    const before=await pipeline(baseline,{}), generic=await pipeline(candidate,{}), specialized=await pipeline(candidate,candidate.includes('fn roomEra()')?{PENTHOUSE:1}:{})
    // Compile the production vertex/fragment interface with matching constants.
    const roomModule=device.createShaderModule({code:candidate})
    const formats=['float32x3','float32x3','float32x2','float32','float32x3',
      'unorm8x4','unorm8x4','unorm8x4','unorm8x4']
    const positions=[0,12,24,32,36,48,52,56,60]
    for(const constants of [{},{PENTHOUSE:1}]) {
      await device.createRenderPipelineAsync({layout:'auto',
        vertex:{module:roomModule,entryPoint:'vs',constants,buffers:[{arrayStride:64,
          attributes:formats.map((format,shaderLocation)=>({format,shaderLocation,offset:positions[shaderLocation]}))}]},
        fragment:{module:roomModule,entryPoint:'fs',constants,targets:[{format:'rgba8unorm'}]},
        depthStencil:{format:'depth24plus',depthWriteEnabled:true,depthCompare:'less-equal'}})
    }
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
      values.set([.1,.8,0,0],offsets.receiver)
      values.set([.1,.4,-.2,1],offsets.rack)
      values.set([0,.7,0,0],offsets.transport)
      const expected=await run(before,values)
      if(expected[0]!==era || Math.abs(expected[1]-(era===5?-2.118:-1.59))>1e-5)
        throw Error('Probe did not return the requested room uniforms')
      for(const pipeline of era===10?[generic,specialized]:[generic]) {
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
    return {comparisons,pointsPerComparison:count,maxError}
  },{candidate,baseline})
  assert.equal(result.comparisons,7)
  console.log(JSON.stringify(result))
} finally { await browser.close() }
