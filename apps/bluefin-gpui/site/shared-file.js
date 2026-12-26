// The worker owns authentication and the item URL. The local converter can
// only read the worker's short-lived route, never a path from file metadata.
// The local Mediabunny module ships under MPL 2.0. See mediabunny.LICENSE
// and https://github.com/Vanilagy/mediabunny/tree/v1.66.8 for source.
export async function playSharedFile(video, route, plan, signal) {
  const Source = globalThis.MediaSource || globalThis.ManagedMediaSource
  if (!/^\/bluefin-media\/[a-zA-Z0-9_-]+\/\d+$/.test(route)) throw Error('Invalid playback scope')
  if (!Source) {
    video.src = route
    video.load()
    return
  }
  const media = new Source()
  const url = URL.createObjectURL(media)
  let input, buffer, job, stopped = false
  const retire = () => {
    stopped = true
    job?.abort()
    input?.dispose()
    URL.revokeObjectURL(url)
  }
  signal.addEventListener('abort', retire, {once:true})
  video.disableRemotePlayback = true
  const opened = until(media, 'sourceopen', signal)
  video.src = url
  video.load()
  try {
    const [lib] = await Promise.all([import('./mediabunny.min.js'), opened])
    if (stopped) return
    const formats = [lib.MATROSKA, lib.MP4, lib.MPEG_TS, lib.MP3, lib.FLAC, lib.WAVE, lib.OGG, lib.ADTS]
    input = new lib.Input({formats, source:new lib.UrlSource(new URL(route, location.origin), {
      maxCacheSize:8 * 1024 * 1024, parallelism:1,
      requestInit:{mode:'same-origin',credentials:'omit',redirect:'error',cache:'no-store'},
      getRetryDelay:attempt => attempt === 1 ? .25 : null
    })})
    const [picture, audioTracks, primary] = await Promise.all([
      input.getPrimaryVideoTrack(), input.getAudioTracks(), input.getPrimaryAudioTrack()
    ])
    const selected = plan.tracks.find(t => t.kind === 'Audio' && t.index === plan.selection.audio)
    const sound = selected ? audioTracks[plan.tracks.filter(t => t.kind === 'Audio').indexOf(selected)] : primary
    if ((!picture && !sound) || (!picture && plan.item.Type !== 'Audio') || (selected && !sound)) throw Error('Missing media track')
    const duration = await input.getDurationFromMetadata() || Number(plan.item.RunTimeTicks) / 1e7 || await input.computeDuration()
    if (!Number.isFinite(duration) || duration <= 0) throw Error('Missing duration')
    const tracks = [picture, sound].filter(Boolean)
    const options = new Map()
    for (const track of tracks) {
      const type = track === picture ? 'video' : 'audio'
      const codec = await track.getCodecParameterString()
      const compatible = codec && Source.isTypeSupported(type + '/mp4; codecs="' + codec + '"')
      // Keep encoded packets intact where possible. Only convert the tracks
      // the local browser cannot append to a fragmented MP4 source buffer.
      if (compatible) {
        options.set(track, {})
      } else if (type === 'audio') {
        const aac = Source.isTypeSupported('audio/mp4; codecs="mp4a.40.2"') && await lib.canEncodeAudio('aac')
        const opus = !aac && Source.isTypeSupported('audio/mp4; codecs="opus"') && await lib.canEncodeAudio('opus')
        if (!aac && !opus) throw Error('No compatible local audio encoder')
        options.set(track, {codec:aac ? 'aac' : 'opus',forceTranscode:true,numberOfChannels:2,sampleRate:48000})
      } else {
        options.set(track, {codec:'avc',forceTranscode:true})
      }
    }
    if (stopped) return
    media.duration = duration
    const trackOptions = t => options.get(t) || {discard:true}
    let pipeline = Promise.resolve()
    function seek(position) {
      job?.abort()
      job = new AbortController()
      const run = job.signal
      pipeline = pipeline.then(async () => {
        if (run.aborted) return
        if (buffer) {
          if (media.readyState === 'open') buffer.abort()
          if (buffer.buffered.length) {
            buffer.remove(0, Infinity)
            await until(buffer,'updateend',run)
          }
        }
        const anchor = picture && position > 0
          ? await new lib.EncodedPacketSink(picture).getKeyPacket(position, {metadataOnly:true}) : null
        const start = Math.max(0, anchor?.timestamp ?? (picture ? 0 : position))
        if (run.aborted) return
        let initialized = false, ready = false
        const header = []
        const target = new lib.AppendOnlyStreamTarget(new WritableStream({
          async write(bytes) {
            if (run.aborted) return
            if (!ready) { header.push(bytes); return }
            if (!initialized) {
              if (!buffer) buffer = media.addSourceBuffer(await output.getMimeType())
              if (run.aborted) return
              buffer.timestampOffset = start
              for (const part of header) await append(buffer, part, run)
              initialized = true
            }
            // Backpressure reaches the authenticated fetch. Pausing never
            // causes a feature-length file to accumulate in browser memory.
            while (ahead(video) > 15 && !run.aborted) await until(video,'timeupdate',run)
            if (run.aborted) return
            if (buffer.buffered.length && video.currentTime - buffer.buffered.start(0) > 18) {
              buffer.remove(0, video.currentTime - 8)
              await until(buffer,'updateend',run)
            }
            await append(buffer, bytes, run)
          }
        }))
        const output = new lib.Output({target,format:new lib.Mp4OutputFormat({
          fastStart:'fragmented',minimumFragmentDuration:1,onMoov() { ready = true }
        })})
        const convert = await lib.Conversion.init({input,output,video:trackOptions,audio:trackOptions,
          trim:{start},copy:{shiftTolerance:.1},tags:{},showWarnings:false})
        if (run.aborted) return
        if (!convert.isValid || tracks.some(t => !convert.utilizedTracks.includes(t))) throw Error('Cannot convert these tracks')
        const cancel = () => { void convert.cancel().catch(() => {}) }
        run.addEventListener('abort', cancel, {once:true})
        try {
          await convert.execute()
          if (!run.aborted && media.readyState === 'open') media.endOfStream()
        } finally { run.removeEventListener('abort', cancel) }
      }).catch(error => {
        if (!run.aborted) {
          retire()
          if (media.readyState === 'open') media.endOfStream('decode')
        }
      })
    }
    video.addEventListener('seeking', () => {
      if (!stopped && !ahead(video) && video.currentTime < duration) seek(video.currentTime)
    }, {signal})
    seek(Math.min(duration, Math.max(0, plan.selection.position)))
  } catch (error) {
    retire()
    if (!signal.aborted) throw error
  }
}

function ahead(video) {
  const ranges = video.buffered
  for (let i=0;i<ranges.length;i++) {
    if (ranges.start(i) <= video.currentTime && ranges.end(i) > video.currentTime) return ranges.end(i) - video.currentTime
  }
  return 0
}

async function append(buffer, bytes, signal) {
  if (signal.aborted) return
  buffer.appendBuffer(bytes)
  await until(buffer, 'updateend', signal)
}

function until(target, name, signal) {
  return new Promise((resolve,reject) => {
    signal.throwIfAborted()
    const events = new AbortController()
    const done = () => { events.abort(); resolve() }
    target.addEventListener(name,done,{signal:events.signal})
    target.addEventListener('error',() => {events.abort();reject(Error('Media conversion failed'))},{signal:events.signal})
    signal.addEventListener('abort',done,{signal:events.signal})
  })
}
