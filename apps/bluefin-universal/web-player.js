// Platform binding only. PlaybackInfo, reporting and queue policy live in Rust.
export function videoTrackPreferences() { return globalThis.bluefinTrackPreferences?.() || '' }
export function preferredVideoStreams(descriptor) {
  return globalThis.bluefinPreferredStreams?.(descriptor) || ''
}
// Runtime probes only. A decoder accepting an E-AC-3 file is not evidence
// of an Atmos receiver. Keep the original mix on the native audio element.
const decoderProbes = new WeakMap()
export async function browserPlaybackCapabilities() {
  const video = media()
  const connection = navigator.connection
  const limited = connection?.saveData || ['slow-2g','2g','3g'].includes(connection?.effectiveType)
  const capabilities = { limited: !!limited }
  if (limited) {
    const down = Number(connection?.downlink)
    const ceiling = connection.saveData ? 1500000 : 2400000
    capabilities.budget = down > 0 ? Math.min(ceiling, Math.max(200000, Math.floor(down * 650000))) :
      ({'slow-2g':200000,'2g':350000,'3g':1500000}[connection.effectiveType] || ceiling)
  }
  if (!video || !navigator.mediaCapabilities?.decodingInfo) return JSON.stringify(capabilities)
  const direct = !globalThis.bluefinStreamOptions || video.hasAttribute('data-bluefin-direct')
  const hdr = direct && (globalThis.matchMedia?.('(video-dynamic-range: high)')?.matches ||
    globalThis.matchMedia?.('(dynamic-range: high)')?.matches)
  // Reuse capability work across track switches. Read connection cost and
  // the current display again for each negotiation, even on a warm decoder.
  const cached = decoderProbes.get(video)
  const api = navigator.mediaCapabilities.decodingInfo
  if (cached && cached.api === api && cached.hdr === hdr && Date.now() < cached.expires)
    return JSON.stringify({...capabilities, ...await cached.result})
  const result = probeDecoder(video,hdr)
  decoderProbes.set(video,{api,hdr,result,expires:Date.now()+30000})
  return JSON.stringify({...capabilities, ...await result})
}
async function probeDecoder(video,hdr) {
  const capabilities = {}
  const probes = []
  function probe(key, codec, transferFunction) {
    const contentType = 'video/mp4; codecs="' + codec + '"'
    if (video.canPlayType(contentType) !== 'probably') return
    probes.push((async () => {
      try {
        const result = await navigator.mediaCapabilities.decodingInfo({type:'file', video:{
          contentType, width:3840, height:2160, bitrate:35000000, framerate:30,
          ...(transferFunction ? {colorGamut:'rec2020',transferFunction} : {})
        }})
        if (result.supported && result.smooth) {
          capabilities[key] = true
          if (result.powerEfficient) capabilities.efficientUhd = true
        }
      } catch {}
    })())
  }
  for (const [name, codec] of [['hevc','hvc1.2.4.L153.B0'],['av1','av01.0.12M.10'],['vp9','vp09.02.51.10']]) {
    probe(name, codec)
    if (hdr) {
      probe(name + 'Pq', codec, 'pq')
      probe(name + 'Hlg', codec, 'hlg')
    }
  }
  if (hdr) probe('dolbyVision5', 'dvh1.05.07', 'pq')
  // A slow or broken capability service must not block Play.
  let timeout
  await Promise.race([Promise.all(probes), new Promise(done => { timeout = setTimeout(done, 250) })])
  clearTimeout(timeout)
  return Object.freeze({...capabilities})
}

// When the server approved multiple originals, compare their actual load.
// The baseline UHD probe cannot predict 60/120 fps or a high bitrate encode.
// Nothing about the library, URLs, or account is sent to the decoder.
export async function browserEditionCapabilities(raw) {
  const configs = JSON.parse(raw)
  if (!Array.isArray(configs) || configs.length > 32 || !navigator.mediaCapabilities?.decodingInfo)
    return '[]'
  const pending = new Map()
  const answers = configs.map(() => null)
  const work = configs.map(async (config, index) => {
    if (!config) return
    const key = JSON.stringify(config)
    try {
      if (!pending.has(key))
        pending.set(key, navigator.mediaCapabilities.decodingInfo({type:'file', video:config}))
      const result = await pending.get(key)
      if (result.supported && typeof result.smooth === 'boolean')
        answers[index] = result.smooth ? (result.powerEfficient ? 'efficient' : 'smooth') : 'strained'
    } catch {} // Unsupported or uncertain codec signaling never disables an original.
  })
  let timeout
  await Promise.race([Promise.all(work), new Promise(done => { timeout = setTimeout(done, 80) })])
  clearTimeout(timeout)
  return JSON.stringify(answers)
}
let current = null;
let revision = 0, transition = Promise.resolve();
const retirements = new WeakMap();
function sequential(operation) {
  const next=transition.then(operation,operation);
  transition=next.then(()=>{},()=>{});
  return next;
}
const media = () => document.querySelector('#media');
// The static player owns one dismissible notice. Other hosts have a plain
// status label. Never send retirement diagnostics to either surface.
function feedback(kind, text = '') {
  const transfer = media()?.__bluefinTransfer;
  if (transfer?.feedback) transfer.feedback(kind);
  else {
    const label = document.querySelector('#media-status');
    if (label) label.textContent = text;
  }
}
// The decoder can be empty before the library acknowledges the stop.
// Wake the current UI to read its own service snapshot after that boundary.
export function playbackChanged() {
  media()?.dispatchEvent(new Event('bluefin-playback-state'));
}
export function mediaRevision() { return revision; }
export function preparationFailed(mine) {
  if (mine === revision && !media()?.__bluefinOutputOwner)
    feedback('failed', 'Could not start playback. Try again.');
}
const owns = state => !!state && media().__bluefinOutputOwner === state.owner;
async function mediaWorker() {
  const container = navigator.serviceWorker;
  if (!container) throw Error('Playback requires a secure connection with service worker support');
  const expected = new URL('./media-worker.js', document.baseURI).href;
  const currentWorker = () => {
    const worker = container.controller;
    return worker?.scriptURL === expected ? worker : null;
  };
  const active = currentWorker();
  if (active) return active;
  return new Promise((resolve, reject) => {
    const onChange = () => {
      const worker = currentWorker();
      if (!worker) return;
      clearTimeout(timer);
      container.removeEventListener('controllerchange', onChange);
      resolve(worker);
    };
    const timer = setTimeout(() => {
      container.removeEventListener('controllerchange', onChange);
      reject(Error('Close all Bluefin tabs and windows, then reopen Bluefin to finish updating and resume playback.'));
    }, 5000);
    container.addEventListener('controllerchange', onChange);
    onChange();
  });
}
async function workerMessage(message) {
  const worker = await mediaWorker();
  return new Promise((resolve,reject)=>{
    const channel=new MessageChannel(),timer=setTimeout(()=>{channel.port1.close();reject(Error('Media cleanup/registration acknowledgement timed out'));},12000);
    channel.port1.onmessage=event=>{clearTimeout(timer);channel.port1.close();event.data.ok?resolve(event.data):reject(Error(event.data.error));};
    try { worker.postMessage(message,[channel.port2]); }
    catch (error) {clearTimeout(timer);channel.port1.close();reject(error);}
  });
}
function stopLocal() {
  const old=current;current=null;
  if(!old)return null;
  const video=media(),owned=owns(old);let failed=false;
  clearInterval(old.renew);
  clearInterval(old.watch);
  old.local?.abort();
  if(owned){
    video.onloadedmetadata=video.onended=video.onerror=video.onplaying=null;
    // Source removal cannot depend on a decoder's destructor succeeding.
    try {video.pause();} catch (_) {failed=true;}
    try {video.removeAttribute('src');} catch (_) {failed=true;}
    try {video.load();} catch (_) {failed=true;}
    try {old.hls?.destroy();} catch (_) {failed=true;}
    if (old.remotePlayback !== undefined) video.disableRemotePlayback=old.remotePlayback;
    for(const track of [...video.querySelectorAll('track')]){try {track.remove();} catch (_) {failed=true;}}
    if(video.__bluefinOutputOwner===old.owner)delete video.__bluefinOutputOwner;
  }else{
    // An unrelated local/HTTPS source owns this element. Never detach its
    // source buffers or sample its position on behalf of the previous owner.
    try {old.hls?.stopLoad();} catch (_) {failed=true;}
  }
  if(failed&&owned)console.warn('Local decoder cleanup was incomplete.');
  return old;
}
export function stopMedia(owner) {
  if(owner!==undefined&&owner!==null&&current?.owner!==owner){
    return retirements.get(owner)||Promise.reject(Error('The media retirement owner is unknown.'));
  }
  ++revision;
  const old=stopLocal();
  const result=sequential(()=>workerMessage({op:'clear'}));
  if(old)retirements.set(old.owner,result);
  return result;
}
export function startMedia(base,authorization,serialized,fixture,meshHandle,routeBudget) {
  const retirement=stopMedia(),mine=revision,expectedOwner=media().__bluefinOutputOwner;
  return sequential(async()=>{
    let registration=false,retired=false,state=null;
    const active=()=>{if(mine!==revision||media().__bluefinOutputOwner!==(state?.owner??expectedOwner))throw Error('Media preparation was canceled');};
    try{
      await retirement;
      retired=true;
      active();
      const plan=JSON.parse(serialized);
      registration=true;
      const ack=await workerMessage({op:'start',base,authorization,plan,fixture,meshHandle});
      active();
      state={owner:Object.freeze({revision:mine}),meshHandle,generation:ack.generation,loaded:false,eof:false,failed:false,error:null,hls:null,renew:null};
      const video=media();current=state;video.__bluefinOutputOwner=state.owner;
      feedback('starting');
      function fail(message) {
        if(current!==state||!owns(state)||state.failed)return;
        state.failed=true;state.error=message;feedback('failed',message);
      }
      if (meshHandle && video.__bluefinTransfer) video.__bluefinTransfer.generation=ack.generation;
      const bookmark = plan.live ? 0 : Math.max(0, plan.selection.position - plan.offset);
      let initialPosition = bookmark;
      video.onloadedmetadata=()=>{
        if(current!==state||!owns(state)||state.loaded)return;
        state.loaded=true;
        // Some native decoders reset the pre-load seek. Do not seek again
        // if the decoder already opened at the bookmark or the user moved.
        if(initialPosition>0 && Number.isFinite(video.duration) &&
           Math.abs(video.currentTime-initialPosition)>0.05)video.currentTime=initialPosition;
      };
      state.seek=position=>{
        initialPosition=position;
        video.currentTime=position;
      };
      video.onended=()=>{if(current===state&&owns(state))state.eof=true;};
      video.onplaying=()=>{if(current===state&&owns(state))feedback('playing');};
      // Give the HLS decoder its media-error callback before declaring failure.
      video.onerror=()=>{if(!state.hls)fail('Media decoder failed or account access was denied');};
      state.renew=setInterval(()=>{workerMessage({op:'renew',generation:state.generation}).catch(()=>{
        if(current!==state||!owns(state))return;fail('Media bridge lease expired');video.pause();
      });},15000);
      // Private segment requests need the controlled page's client ID. Keep
      // them in the page on Safari too when MSE or Managed Media Source is
      // available. Retain native HLS if the browser can't attach hls.js.
      const nativeHls = plan.hls && video.canPlayType('application/vnd.apple.mpegurl');
      const pairedHls = plan.hls && meshHandle && (
        globalThis.bluefinCanLoadHls?.() ||
        globalThis.ManagedMediaSource?.isTypeSupported?.('video/mp4; codecs="avc1.42E01E,mp4a.40.2"'));
      let useHls = plan.hls && (!nativeHls || pairedHls || globalThis.bluefinUseHls?.(video));
      if (useHls && !globalThis.Hls && globalThis.bluefinLoadHls) {
        try { await globalThis.bluefinLoadHls(); }
        catch (error) { if (!nativeHls) throw error; }
        active();
      }
      if (useHls && !globalThis.Hls?.isSupported()) {
        if (!nativeHls) throw Error('This browser needs native HLS or MediaSource support');
        useHls = false;
      }
      if (meshHandle && plan.method === 'LocalPlayback' && !plan.live && !plan.hls && globalThis.bluefinLocalPlayback) {
        state.remotePlayback = video.disableRemotePlayback;
        state.local = new AbortController();
        globalThis.bluefinLocalPlayback(video, ack.route, plan, state.local.signal)
          .catch(() => fail('This device could not decode the shared file. Choose a different version or request conversion from the library owner.'));
      } else if (useHls) {
        // hls.js disables remote playback when attaching ManagedMediaSource.
        state.remotePlayback = video.disableRemotePlayback;
        // Ask for the resume fragment first. Waiting for fragment zero before
        // seeking costs a full extra download on a paired library.
        const startPosition = plan.live ? -1 : bookmark;
        const options = {...globalThis.bluefinStreamOptions?.(video)};
        if (meshHandle && !plan.live) {
          // The route budget comes only from recent payload on this peer.
          // A cold route or data-saver still starts on the smallest fragment.
          if (Number.isSafeInteger(routeBudget) && routeBudget >= 135000 && routeBudget <= 40000000) {
            const device = options.abrEwmaDefaultEstimate;
            options.abrEwmaDefaultEstimate = device > 0 ? Math.min(routeBudget, device) : routeBudget;
          } else {
            options.startLevel = 0;
            options.abrEwmaDefaultEstimate = 200000;
          }
        }
        // The bundled hls.js worker owns packet demux/transmux. Keeping that
        // work off the page leaves room rendering and touch input responsive.
        state.hls=new Hls({...options,startPosition,enableWorker:true,maxBufferLength:plan.live?20:30,maxMaxBufferLength:plan.live?40:60,backBufferLength:plan.live?10:60,maxBufferSize:(plan.live?32:64)*1024*1024,liveSyncDurationCount:3,liveMaxLatencyDurationCount:8,manifestLoadingTimeOut:10000,fragLoadingTimeOut:20000,fragLoadingMaxRetry:2,manifestLoadingMaxRetry:1});
        globalThis.bluefinWatchDecoder?.(video,state.hls,Hls.Events);
        // The playing fragment can lag several downloads behind the ABR
        // decision. Use its bytes and media duration, never network speed.
        state.hls.on(Hls.Events.FRAG_CHANGED,(_, {frag})=>{
          if(current!==state||!owns(state)||frag.type!=='main')return;
          const level=state.hls.levels[frag.level];
          const separateAudio=level?.audioGroupIds?.length;
          const bytes=frag.stats?.loaded;
          // With alternate audio, the main fragment omits the separate
          // audio bytes and its level may list multiple audio codecs.
          const rate=!separateAudio && bytes>0 && frag.duration>0 ? bytes*8/frag.duration : 0;
          state.quality={
            videoCodec:level?.videoCodec||'',
            audioCodec:separateAudio?'':level?.audioCodec||'',
            bitrate:Number.isFinite(rate)&&rate>0?Math.round(rate):undefined
          };
        });
        // One repair per failure type until playback is healthy again. Never re-register a
        // capability, seek to the original resume point, or revive retired media.
        let retried=false,repaired=false,healthy=0;
        const eligible=()=>current===state&&owns(state)&&!state.failed&&!state.eof;
        function recover(type,status) {
          if(!eligible())return;
          const hls=state.hls;
          healthy=0;
          try {
            if(type==='networkError'&&!retried&&(!status||status===408||status===429||status>=500)){
              retried=true;
              if(!hls.levels?.length)hls.loadSource(ack.route);
              else hls.startLoad(plan.live ? -1 : (state.loaded ? video.currentTime : initialPosition));
              return;
            }
            if(type==='mediaError'&&!repaired){
              repaired=true;
              hls.recoverMediaError();
              return;
            }
          }catch(_){/* surface the failure through the existing player */}
          fail(status===401||status===403?'Library access was denied.':'HLS playback failed');
        }
        state.hls.on(Hls.Events.ERROR,(_,data)=>{
          if(data.fatal)recover(data.type,data.response?.code??data.networkDetails?.status);
        });
        // A stationary playhead can still be receiving its fragment. Only
        // spend the bounded retry when both download and decoder have stalled.
        function progress() {
          const ranges=video.buffered;
          let end=0;
          if(ranges)for(let i=0;i<ranges.length;i++){
            if(ranges.start(i)<=video.currentTime && video.currentTime<=ranges.end(i)){
              end=ranges.end(i);
              break;
            }
          }
          return [video.currentTime,end,video.__bluefinTransfer?.bytes];
        }
        let last=progress(),ticks=0,startup=0;
        let starting=!!meshHandle && !plan.live;
        state.watch=setInterval(()=>{
          if(!eligible())return;
          const sample=progress();
          // A later outage gets a fresh repair after 30 advancing samples.
          // Pausing, scrubbing, fresh downloads and a frozen decoder cannot
          // reset the budget or turn an ongoing failure into a retry loop.
          const advanced=sample[0]-last[0];
          const playing=!video.paused&&!video.ended&&!video.seeking&&video.readyState>=3;
          healthy=playing&&advanced>0&&advanced<=5*Math.max(1,video.playbackRate||1)?healthy+1:0;
          if(healthy>=30){retried=repaired=false;healthy=0;}
          const waiting=!video.paused&&!video.ended&&!video.seeking&&video.readyState<3&&
            sample.every((value,i)=>value===last[i]);
          ticks=waiting?ticks+1:0;
          last=sample;
          // A trickle of bytes can keep the network watchdog alive forever
          // before the first frame. Bound that wait independently, including
          // a pending initial seek. A real pause must never restart playback.
          if (playing || video.readyState>=3) starting=false;
          startup=starting && !video.paused && !video.ended ? startup+1 : 0;
          if(ticks>=15 || startup>=12){
            startup=0;
            ticks=0;
            recover('networkError');
            if(state.failed)state.hls.stopLoad?.();
          }
        },1000);
        state.hls.loadSource(ack.route);state.hls.attachMedia(video);
      }else{
        video.src=ack.route;video.load();
        // Set the default playback start while the native element still
        // has no metadata. A browser that rejects it uses the fallback above.
        if(bookmark>0 && video.readyState===0){
          try{video.currentTime=bookmark;}catch{}
        }
      }
      if(!plan.selection.startPaused){
        video.play().catch(error=>{
          if(current!==state||!owns(state)||state.failed||!video.paused)return;
          if(error.name==='NotAllowedError')feedback('blocked','Press Play to begin.');
          else if(error.name!=='AbortError')fail('Playback could not start.');
        });
      }
      return state.owner;
    }catch(error){
      if(state&&current===state)stopLocal();
      preparationFailed(mine);
      // This operation still owns the serial lane, so clear the registration
      // before another source can be admitted. Never await a task queued behind it.
      if(registration){
        const cleared=workerMessage({op:'clear'});if(state)retirements.set(state.owner,cleared);
        try{await cleared;error.retired=true;}catch(_){/* Keep retirement unknown. */}
      }else if(retired) error.retired=true;
      throw error;
    }
  });
}
export function sampleMedia(owner) {
  const s=current;
  if(!s||s.owner!==owner||!owns(s))return JSON.stringify({position:0,duration:0,paused:true,loaded:false,eof:false,failed:false,error:null});
  const video=media();
  return JSON.stringify({position:video.currentTime||0,duration:Number.isFinite(video.duration)?video.duration:0,paused:video.paused,loaded:s.loaded,eof:s.eof,failed:s.failed,error:s.error,quality:s.quality});
}
export function controlMedia(owner,kind,value) {
  if(current?.owner!==owner||!owns(current))throw Error('This media source no longer owns playback.');
  const video=media();
  if(kind==='pause'){if(value)video.pause();else video.play().catch(()=>{if(current?.owner===owner&&owns(current))feedback('blocked','Press Play to resume');});}
  if(kind==='seek'){if(!Number.isFinite(value)||value<0)throw Error('Invalid seek');current.seek(value);}
  if(kind==='volume')video.volume=Math.max(0,Math.min(1,value/100));
}
export function delay(ms){return new Promise(resolve=>setTimeout(resolve,ms));}
addEventListener('pagehide',()=>{stopMedia().catch(()=>{});});
export function interruptMedia() {
  stopMedia().catch(()=>{});
}
addEventListener('bluefin-mesh-retired',event=>{if(current?.meshHandle===event.detail)stopMedia(current.owner).catch(()=>{});});

// Standalone peer audio is already authorized by the Rust owner. The worker
// receives only an opaque local handle, never a peer offer, URL or account.
export function registerPeerMedia(handle) {
  if(typeof handle!=='string'||!/^bluefin-peer-v1:[a-f0-9]{64}$/.test(handle))return Promise.reject(Error('Invalid shared audio handle'));
  return sequential(()=>workerMessage({op:'start-peer',handle}));
}
export function renewPeerMedia(generation) { return workerMessage({op:'renew',generation}); }
export function clearPeerMedia(generation) {
  return sequential(()=>workerMessage({op:'clear-peer',generation}));
}
