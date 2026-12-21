// wgpu 29 does not expose GPURequestAdapterOptions.featureLevel. Negotiate
// inside our binding so wgpu gets the actual adapter we checked, including
// on device recovery. Never change navigator.gpu or GPU.prototype.
export async function bluefinRequestAdapter(gpu, options) {
  for (const request of [options, { ...options, featureLevel: 'compatibility' }]) {
    try {
      const adapter = await gpu.requestAdapter(request)
      if (!adapter) continue
      // The flag moved to GPUAdapterInfo. Do not retain adapter information.
      if (adapter.info?.isFallbackAdapter ?? adapter.isFallbackAdapter) continue
      return adapter
    } catch {
      // Implementations can reject the request instead of returning null.
    }
  }
  return null
}

// wgpu exposes one storage limit for all stages. On compatibility devices
// vertex and fragment limits can be lower, even zero on a granted device.
export function bluefinStorageLimit(limits) {
  const all = limits.maxStorageBuffersPerShaderStage
  return Math.min(all, limits.maxStorageBuffersInVertexStage ?? all,
    limits.maxStorageBuffersInFragmentStage ?? all)
}

export function adaptWebGPU(glue) {
  const request = /\b(arg\d+)\.requestAdapter\((arg\d+)\)/g
  const storage = /\b(arg\d+)\.maxStorageBuffersPerShaderStage(?=;)/g
  if ([...glue.matchAll(request)].length !== 1 || [...glue.matchAll(storage)].length !== 1) {
    throw Error('Browser bindings changed. Check WebGPU adapter negotiation.')
  }
  return bluefinRequestAdapter.toString() + '\n' + bluefinStorageLimit.toString() + '\n' +
    glue.replace(request, 'bluefinRequestAdapter($1, $2)').replace(storage, 'bluefinStorageLimit($1)')
}
