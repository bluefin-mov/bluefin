// Local native host adapter. The host supplies the executable, protected local
// profile, independently approved release and private staging path. Do not
// expose this entry point to page messages, remote peers or HTTP handlers.
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { isAbsolute } from 'node:path'
import { createInterface } from 'node:readline'

export async function runApprovedUpdate({tool, mode, path, job, localPin, authority, onListening, onReceipt}) {
  // Freeze the local decision before awaiting the owner's vault. The verifier
  // checks the independently supplied publisher pin before any network work.
  const input = JSON.stringify(job)
  job = JSON.parse(input)
  const release = job.manifest?.release
  if (!isAbsolute(tool) || !isAbsolute(path) || !['offer','stage'].includes(mode) ||
      !release || release.platform !== job.platform || !job.publisher_pin || job.expires > job.manifest.expires || job.profile.mesh_paused) throw Error('Invalid update request')
  const offer = mode === 'offer'
  const sources = offer ? [localPin] : [job.peer, ...(job.alternates ?? [])]
  const handle = await authority.approve({
    sources: sources.map(pin => pin.endpoint_id),
    target: (offer ? job.peer : localPin).endpoint_id,
    release, installed: job.installed, expires: job.expires
  })
  if (!handle) throw Error('Update needs fresh owner approval')
  let child, messages
  try {
    child = spawn(tool,[mode,path], {stdio:['pipe','pipe','ignore'], windowsHide:true})
    // An early rejection can close stdin before a pending proof is written.
    child.stdin.on('error', () => child.stdin.destroy())
    const exited = once(child, 'exit').catch(() => [null])
    messages = createInterface({input:child.stdout,crlfDelay:Infinity})
    child.stdin.write(input+'\n')
    let state, paths, announced = false, count = 0
    for await (const line of messages) {
      const message = JSON.parse(line)
      if (state) throw Error('Unexpected data after update receipt')
      if (message.state === 'listening' && offer && !announced && !count) {
        announced = true
        await onListening?.(message.route)
      } else if (message.state === 'owner_proof' && ++count <= 4) {
        const proof = await handle.prove(Uint8Array.from(message.context))
        child.stdin.write(JSON.stringify(proof?.length === 32 ? Array.from(proof) : null)+'\n')
        proof?.fill(0)
      } else if (count === 4 && message.state === (offer ? 'peer_verified_bytes' : 'staged')) {
        state = message.state
        // Expose only observed path kinds. Keep peer addresses and local job
        // details out of the receipt, even with an older host binary.
        const kind = value => ['direct_ip','relay','other'].includes(value) ? value : 'unknown'
        paths = {open:kind(message.paths?.open),commit:kind(message.paths?.commit)}
      } else throw Error('Unexpected update response')
    }
    const [code] = await exited
    if (code !== 0 || !state) throw Error('Update did not complete')
    await onReceipt?.({state,paths})
    return state
  } finally {
    messages?.close()
    child?.stdin.end()
    if (child && child.exitCode === null && child.signalCode === null) child.kill()
    await handle.close()
  }
}
