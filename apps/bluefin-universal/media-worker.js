// Ephemeral media authority is bound to the sending WindowClient. Account
// credentials stay in worker memory and leave only in Authorization headers.
const sessions = new Map();
const operations = new Map(), pending = new Map();
const idleMs = 10000, manifestLimit = 1024 * 1024, resourceLimit = 2048;
const credential = key => /^(api_?key|token|access_token|authorization|x-emby-token|x-emby-authorization)$/i.test(key);
// Live grants exist only in this worker's memory. An update must wait until
// its controlled pages close, so it cannot replace their active media owner.
// Claim still lets the first installation serve the page that registered it.
self.addEventListener('activate', event => event.waitUntil(self.clients.claim()));
function pinned(session, raw, base) {
  if (typeof raw !== 'string' || raw.length > 16384 || /[\x00-\x1f\x7f\\]/.test(raw)) throw Error('Invalid media URI');
  const url = new URL(raw, base);
  if (url.origin !== session.origin || !url.pathname.toLowerCase().startsWith(session.prefix.toLowerCase()) || url.username || url.password || url.hash || url.pathname.includes('%')) throw Error('Media URI escaped item scope');
  for (const key of [...url.searchParams.keys()]) if (credential(key)) url.searchParams.delete(key);
  return url.href;
}
function resource(session, raw, base) {
  const upstream = pinned(session, raw, base);
  for (const [key, value] of session.resources) if (value === upstream) {if(key!==session.root){session.resources.delete(key);session.resources.set(key,value);}return key;}
  if (session.resources.size >= resourceLimit) {const old=[...session.resources.keys()].find(key=>key!==session.root);session.resources.delete(old);session.timelines?.delete(old);}
  const route = `${session.route}/${session.next++}`;
  session.resources.set(route, upstream);
  return route;
}
// A paired browser can be behind a relay even when the encoder sees a
// local client. Only expand Bluefin's single, fixed-GOP AVC/AAC VOD stream.
// Keep the negotiated original as the top level. Nothing transcodes until
// the decoder actually requests a segment from one of these private routes.
function pairedVariants(session, text, base) {
  if (!session.vodTicks || base !== session.resources.get(session.root) ||
      session.vodTicks > 16_384 * 20_000_000) return text;
  const lines = text.split(/\r?\n/);
  const index = lines.findIndex(line => line.startsWith('#EXT-X-STREAM-INF:'));
  if (index < 0 || !lines[index+1] ||
      lines.filter(line => line.startsWith('#EXT-X-STREAM-INF:')).length !== 1 ||
      lines.some(line => /^#EXT-X-(MEDIA:|SESSION-KEY:|KEY:)/.test(line))) return text;
  const info = lines[index];
  const codecs = info.match(/\bCODECS="(avc1\.[0-9a-f]+,mp4a\.40\.2)"/i)?.[1];
  if (!codecs || /VIDEO-RANGE=(?!SDR)|(?:AUDIO|VIDEO|SUBTITLES)=/.test(info)) return text;
  const main = new URL(pinned(session, lines[index+1].trim(), base));
  const q = main.searchParams;
  const video = Number(q.get('VideoBitrate')), audio = Number(q.get('AudioBitrate'));
  if (!fixedMain(session, main) || q.get('AudioCodec') !== 'aac' ||
      q.get('AllowAudioStreamCopy') !== 'false' || !Number.isSafeInteger(video) ||
      !Number.isSafeInteger(audio) || audio < 48000 || video <= 0) return text;
  const lower = [];
  // Leave room for TS overhead and keyframe bursts. Do not raise a user,
  // source or device limit, or change the chosen audio/subtitle streams.
  for (const [budget, sound, width] of [
    [135000,48000,384], [260000,64000,512], [520000,96000,720],
    [1000000,128000,960], [2000000,160000,1280], [4000000,192000,1920],
    [8000000,192000,2560], [16000000,192000,3840]
  ]) {
    const mix = Math.min(audio, sound);
    if (budget * 1.4 >= video + audio || budget - mix >= video) break;
    const variant = new URL(main);
    const params = variant.searchParams;
    params.set('VideoBitrate', String(budget - mix));
    params.set('AudioBitrate', String(mix));
    if (!q.has('MaxWidth') || Number(q.get('MaxWidth')) > width)
      params.set('MaxWidth', String(width));
    lower.push('#EXT-X-STREAM-INF:BANDWIDTH='+Math.ceil(budget*1.2)+',CODECS="'+codecs+'"', variant.href);
  }
  lines.splice(index,0,...lower);
  return lines.join('\n');
}
function fixedMain(session, main) {
  const q = main.searchParams;
  return main.pathname.toLowerCase() === session.prefix.toLowerCase()+'main.m3u8' &&
    q.get('AllowVideoStreamCopy') === 'false' && q.get('VideoCodec') === 'h264' &&
    q.get('SegmentLength') === '2' && q.get('SegmentContainer') === 'ts';
}
function rewrite(session, text, base) {
  if (!text.startsWith('#EXTM3U')) throw Error('Invalid HLS playlist');
  return pairedVariants(session, text, base).split(/\r?\n/).map(line => line.startsWith('#') ? line.replace(/URI="([^"]*)"/g, (_, uri) => `URI="${resource(session, uri, base)}"`) : line.trim() ? resource(session, line.trim(), base) : '').join('\n');
}
// Bluefin's fixed-keyframe VOD encoder cuts equal segments and one short
// tail (ferrofin-hls compute_equal_length_segments). A 2 h film at 2 s per
// segment would repeat the same query 3,600 times, overflowing both the
// manifest byte limit and the route cache. Use the authenticated master's
// main variant as a template, keeping only its private URL in this session.
// Live playlists, remuxes, external servers and variable keyframes continue
// through the normal manifest reader.
function fixedPlaylist(session, upstream, path, method) {
  const ticks = session.vodTicks;
  if (!ticks || path === session.root || path.endsWith('.ts')) return;
  const main = new URL(upstream);
  if (!fixedMain(session, main)) return;
  const step = 20_000_000, count = Math.ceil(ticks / step);
  if (count > 16_384) return;
  const prefix = path + '/';
  // In-flight requests from the previous level can outlive an ABR switch.
  session.timelines ??= new Map();
  session.timelines.set(path, {main, prefix, ticks, step, count});
  const lines = ['#EXTM3U','#EXT-X-VERSION:3','#EXT-X-PLAYLIST-TYPE:VOD',
    '#EXT-X-TARGETDURATION:2','#EXT-X-MEDIA-SEQUENCE:0'];
  if (method !== 'HEAD') {
    for (let i = 0; i < count; ++i) {
      const duration = Math.min(step, ticks - i * step) / 10_000_000;
      lines.push('#EXTINF:'+duration.toFixed(6)+',', prefix+i+'.ts');
    }
    lines.push('#EXT-X-ENDLIST','');
  }
  return new Response(method === 'HEAD' ? null : lines.join('\n'), {headers:{
    'Cache-Control':'no-store', 'Content-Type':'application/vnd.apple.mpegurl',
    'X-Content-Type-Options':'nosniff'}});
}
function fixedSegment(session, path) {
  const route = path.slice(0, path.lastIndexOf('/'));
  const t = session.resources.has(route) && session.timelines?.get(route);
  if (!t || !path.startsWith(t.prefix)) return;
  const match = /^(0|[1-9][0-9]{0,4})\.ts$/.exec(path.slice(t.prefix.length));
  if (!match || Number(match[1]) >= t.count) return;
  const index = Number(match[1]), start = index * t.step;
  const url = new URL('hls1/main/'+index+'.ts', t.main);
  url.search = t.main.search;
  url.searchParams.set('runtimeTicks', String(start));
  url.searchParams.set('actualSegmentLengthTicks', String(Math.min(t.step, t.ticks - start)));
  return pinned(session, url.href, t.main);
}
async function retire(id) {
  const session = sessions.get(id);
  sessions.delete(id);
  if (!session) return;
  clearTimeout(session.expiry);
  const closing = [];
  for (const [controller, active] of session.active) {
    controller.abort();
    if (active.reader) closing.push(active.reader.cancel().catch(() => {}));
  }
  await Promise.all(closing);
  session.active.clear(); session.resources.clear(); session.auth = '';
}
function lease(id, session) {
  clearTimeout(session.expiry);
  session.expiry = setTimeout(() => { retire(id); }, 60000);
}
self.addEventListener('message', event => {
  const clientId=event.source?.id;
  if(!clientId)return;
  if((pending.get(clientId)||0)>=8){event.ports?.[0]?.postMessage({ok:false,error:'Media operation limit'});return;}
  pending.set(clientId,(pending.get(clientId)||0)+1);
  const task=(operations.get(clientId)||Promise.resolve()).catch(()=>{}).then(async () => {
    const id = event.source?.id, port = event.ports?.[0];
    if (!id || !port) return;
    try {
      const client = await self.clients.get(id);
      if (!client || new URL(client.url).origin !== self.location.origin) throw Error('Invalid client');
      const message = event.data;
      if (message?.op === 'clear') { await retire(id); port.postMessage({ok:true, cleared:true}); return; }
      if (message?.op === 'clear-peer') {
        if(Object.keys(message).some(key=>!['op','generation'].includes(key))||typeof message.generation!=='string')throw Error('Invalid peer retirement');
        const session=sessions.get(id);
        if(session?.peerHandle&&session.generation===message.generation)await retire(id);
        port.postMessage({ok:true,cleared:true});return;
      }
      if (message?.op === 'renew') {
        const session = sessions.get(id);
        if (!session || session.generation !== message.generation) throw Error('Retired session');
        lease(id, session); port.postMessage({ok:true}); return;
      }
      if(message?.op==='start-peer'){
        if(Object.keys(message).some(key=>!['op','handle'].includes(key))||typeof message.handle!=='string'||!/^bluefin-peer-v1:[a-f0-9]{64}$/.test(message.handle))throw Error('Invalid peer grant handle');
        await retire(id);
        const generation=crypto.randomUUID().replaceAll('-','');
        const scope=new URL('./bluefin-media/',self.location.href).pathname;
        const route=`${scope}${generation}/0`;
        const session={clientId:id,peerHandle:message.handle,auth:'',generation,resources:new Map([[route,'peer-audio']]),active:new Map(),root:route};
        if(sessions.size>=64)await retire(sessions.keys().next().value);
        sessions.set(id,session);lease(id,session);port.postMessage({ok:true,generation,route});return;
      }
      await retire(id);
      const mesh = typeof message?.meshHandle === 'string' && /^bluefin-mesh-v1:[a-f0-9]{64}$/.test(message.meshHandle);
      if (message?.op !== 'start' || typeof message.authorization !== 'string' || message.authorization.length > 8192 || /[\x00-\x1f\x7f]/.test(message.authorization)
          || (mesh ? message.authorization !== '' || message.fixture === true : !message.authorization.startsWith('MediaBrowser Client='))) throw Error('Invalid authorization');
      if (!mesh && message.meshHandle != null) throw Error('Invalid mesh reference');
      const base = new URL(message.base), plan = message.plan;
      const localFixture = message.fixture === true && base.origin === self.location.origin && ['localhost','127.0.0.1','[::1]'].includes(base.hostname) && base.pathname.endsWith('/fixture/');
      if ((base.protocol !== 'https:' && !localFixture) || base.username || base.password || base.search || base.hash || typeof plan.prefix !== 'string' || !plan.prefix.startsWith(base.pathname) || !/^\/[A-Za-z0-9_./-]+\/$/.test(plan.prefix)) throw Error('Invalid server scope');
      const generation = crypto.randomUUID().replaceAll('-', '');
      const scope = new URL('./bluefin-media/', self.location.href).pathname;
      const session = {clientId:id, meshHandle:mesh ? message.meshHandle : null, origin:base.origin, prefix:plan.prefix, auth:message.authorization, resources:new Map(), active:new Map(), next:0, generation, route:`${scope}${generation}`};
      const route = resource(session, plan.url, base);
      session.root=route;
      // Available video frames are coalesced without waiting for more data,
      // including live TV. Audio retains its existing low-latency path.
      session.batchMedia = plan.prefix.toLowerCase().includes('/videos/');
      session.progressive = mesh && session.batchMedia && !plan.hls && !plan.live;
      const ticks = plan.item?.RunTimeTicks;
      if (mesh && plan.hls && !plan.live && plan.prefix.toLowerCase().includes('/videos/') &&
          Number.isSafeInteger(ticks) && ticks > 0) session.vodTicks = ticks;
      if(sessions.size>=64)await retire(sessions.keys().next().value);
      sessions.set(id,session); lease(id,session);
      port.postMessage({ok:true, generation, route});
    } catch (_) { port.postMessage({ok:false, error:'Media bridge rejected or could not clear the session'}); }
  });
  operations.set(clientId,task);
  event.waitUntil(task.finally(()=>{
    const count=(pending.get(clientId)||1)-1;if(count)pending.set(clientId,count);else pending.delete(clientId);
    if(operations.get(clientId)===task)operations.delete(clientId);
  }));
});
async function boundedRead(reader, controller) {
  let timer;
  try { return await Promise.race([reader.read(), new Promise((_,reject) => { timer=setTimeout(() => {controller.abort(); reject(Error('Media read idle'));},idleMs); })]); }
  finally {clearTimeout(timer);}
}

async function meshFetch(session, upstream, method, range, signal) {
  const client = await self.clients.get(session.clientId);
  if (!client || new URL(client.url).origin !== self.location.origin || signal.aborted)
    throw Error('Paired browser is unavailable');
  return new Promise((resolve, reject) => {
    const channel=new MessageChannel();
    let closed=false,head=false,waiting,output,chunkLimit=8192;
    const fail = () => {
      if(closed)return;closed=true;
      channel.port1.postMessage({op:'cancel'});channel.port1.close();
      signal.removeEventListener('abort',fail);
      waiting?.reject(Error('Paired media canceled'));waiting=undefined;
      if(!head)reject(Error('Paired media request failed'));
      else try {output?.error(Error('Paired media canceled'));} catch (_) {}
    };
    const finish = () => {
      closed=true;channel.port1.close();signal.removeEventListener('abort',fail);
    };
    signal.addEventListener('abort',fail,{once:true});
    channel.port1.onmessage = event => {
      const message=event.data;
      if (closed)return;
      if (sessions.get(session.clientId) !== session) {fail();return;}
      try {
      if (message?.type === 'head' && !head) {
        if (!Number.isInteger(message.status) || message.status<200 || message.status>599
            || !Array.isArray(message.headers) || message.headers.length>64) {fail();return;}
        const headers=new Headers();
        for(const pair of message.headers) {
          if(!Array.isArray(pair)||pair.length!==2||typeof pair[0]!=='string'||typeof pair[1]!=='string'){fail();return;}
          if(/^(content-type|content-length|content-range|accept-ranges)$/i.test(pair[0]))
            headers.set(pair[0],pair[1]);
        }
        // Older pages and peer streams keep the existing frame limit.
        // Only the pinned page's mesh bridge can negotiate larger batches.
        if(message.transferChunkLimit!==undefined){
          if(!session.meshHandle||![65536,262144].includes(message.transferChunkLimit)){fail();return;}
          chunkLimit=message.transferChunkLimit;
        }
        head=true;
        if(method==='HEAD'||[204,205,304].includes(message.status)) {
          channel.port1.postMessage({op:'cancel'});finish();
          resolve(new Response(null,{status:message.status,headers}));return;
        }
        const body=new ReadableStream({
          start(controller){output=controller;},
          pull(controller){
            if(closed){controller.close();return;}
            return new Promise((resolveRead,rejectRead)=>{
              if(waiting){rejectRead(Error('Concurrent media pull'));fail();return;}
              waiting={controller,resolve:resolveRead,reject:rejectRead};
              channel.port1.postMessage({op:'pull'});
            });
          },
          cancel(){fail();}
        },{highWaterMark:0});
        resolve(new Response(body,{status:message.status,headers}));
      } else if (message?.type === 'chunk' && head && waiting) {
        const current=waiting;waiting=undefined;
        if(!(message.bytes instanceof Uint8Array)||!message.bytes.byteLength||message.bytes.byteLength>chunkLimit){current.reject(Error('Media chunk limit'));fail();return;}
        current.controller.enqueue(message.bytes);current.resolve();
      } else if (message?.type === 'end' && head && waiting) {
        const current=waiting;waiting=undefined;finish();current.controller.close();current.resolve();
      } else {fail();}
      } catch (_) {head=false;fail();}
    };
    const request=session.peerHandle
      ? {op:'bluefin-peer-read',handle:session.peerHandle,method,range:range||''}
      : {op:'bluefin-mesh-read',generation:session.generation,handle:session.meshHandle,url:upstream,method,range:range||'',...(session.batchMedia?{transferChunkLimit:262144}:{})};
    client.postMessage(request,[channel.port2]);
  });
}

async function media(event, session, upstream) {
  const controller = new AbortController(), active = {reader:null};
  session.active.set(controller, active);
  const finish = () => { session.active.delete(controller);event.request.signal.removeEventListener('abort',abort); };
  // Once headers have arrived a discarded response may never get a body pull.
  const abort = () => {controller.abort();finish();};
  event.request.signal.addEventListener('abort',abort,{once:true});
  try {
    const headers = new Headers();if(!session.meshHandle&&!session.peerHandle)headers.set('Authorization',session.auth);
    const range=event.request.headers.get('Range');if(range){if(range.length>128)throw Error('Invalid range');headers.set('Range',range);}
    // A progressive seek can follow an aborted open-ended range. Connect
    // allows up to 25s for the preceding reader to release its permit. A
    // premature 502 here permanently tears down the native video element.
    // The request abort signal still cancels superseded seeks immediately.
    const seek=session.progressive && range && /^bytes=[1-9]\d*-\d*$/i.test(range);
    const deadline=setTimeout(abort,seek ? 25000 : idleMs);
    let response;
    try {response=session.meshHandle||session.peerHandle
      ? await meshFetch(session,upstream,event.request.method,range,controller.signal)
      : await fetch(upstream,{method:event.request.method,headers,redirect:'error',credentials:'omit',cache:'no-store',referrerPolicy:'no-referrer',signal:controller.signal});}
    finally {clearTimeout(deadline);}
    if(controller.signal.aborted){await response.body?.cancel();throw Error('Media request canceled');}
    const safe=new Headers({'Cache-Control':'no-store','X-Content-Type-Options':'nosniff'});
    for(const key of ['Content-Type','Content-Length','Content-Range','Accept-Ranges'])if(response.headers.has(key))safe.set(key,response.headers.get(key));
    if(!response.ok || !response.body || event.request.method==='HEAD'){await response.body?.cancel();finish();return new Response(null,{status:response.status,headers:safe});}
    active.reader=response.body.getReader();
    if(!session.peerHandle&&(new URL(upstream).pathname.endsWith('.m3u8') || /mpegurl/i.test(safe.get('Content-Type')||''))) {
      let total=0;const chunks=[];
      for(;;){const {done,value}=await boundedRead(active.reader,controller);if(done)break;total+=value.length;if(total>manifestLimit)throw Error('Playlist limit');chunks.push(value);}
      const bytes=new Uint8Array(total);let offset=0;for(const chunk of chunks){bytes.set(chunk,offset);offset+=chunk.length;}
      const text=rewrite(session,new TextDecoder('utf-8',{fatal:true}).decode(bytes),upstream);
      finish();safe.delete('Content-Length');safe.set('Content-Type','application/vnd.apple.mpegurl');return new Response(text,{status:response.status,headers:safe});
    }
    // One fetch-reader chunk is pulled at a time. Browser/media backpressure
    // bounds memory; no full movie Blob or arrayBuffer is created.
    const body=new ReadableStream({
      async pull(output){try{const {done,value}=await boundedRead(active.reader,controller);if(done){finish();output.close();}else{output.enqueue(value);}}catch(_){finish();controller.abort();output.error(Error('Media stream interrupted or idle'));}},
      async cancel(){controller.abort();await active.reader.cancel().catch(()=>{});finish();}
    },{highWaterMark:0});
    // WebKit can stop pumping a custom response stream after reading its
    // last bytes, blocking both native range playback and the next worker
    // message (including clear). A native identity transform drives pulls
    // independently, passes the same chunks on, and propagates cancellation.
    // Keep the direct path elsewhere. Never collect an entire song or movie.
    const agent = self.navigator?.userAgent || '';
    const usePipe = /AppleWebKit\//.test(agent) && !/(?:Chrome|Chromium)\//.test(agent)
      && typeof TransformStream === 'function';
    return new Response(usePipe ? body.pipeThrough(new TransformStream()) : body,
      {status:response.status,headers:safe});
  } catch (_) {controller.abort();await active.reader?.cancel().catch(()=>{});finish();return new Response(null,{status:502,headers:{'Cache-Control':'no-store'}});}
}

// The unlocking page owns the key. Never fall through to HTTP, cache media,
// or look up another page when a requester has no active handle.
async function localMedia(event, token) {
  const deny = status => new Response(null,{status, headers:{'Cache-Control':'no-store'}})
  try {
    const {request} = event
    if (!event.clientId || !/^[0-9a-f-]{36}$/.test(token) ||
        !['GET','HEAD'].includes(request.method)) return deny(403)
    const client = await self.clients.get(event.clientId)
    if (!client) return deny(403)
    function read(part) {
      return new Promise((resolve,reject) => {
        const channel = new MessageChannel()
        const finish = data => {
          clearTimeout(timer)
          channel.port1.close()
          if (data) resolve(data)
          else reject(Error('Closed media'))
        }
        const timer = setTimeout(() => finish(null),15000)
        channel.port1.onmessage = e => finish(e.data)
        client.postMessage({op:'bluefin-local-read',token,part},[channel.port2])
      })
    }
    const {size,mime,chunkSize} = await read(-1)
    if (!Number.isSafeInteger(size) || size <= 0 || chunkSize !== 1048576 ||
        !/^(audio|video)\/[a-z0-9-]+$/.test(mime)) return deny(403)
    const range = request.headers.get('Range')
    let start = 0, end = size - 1
    if (range !== null) {
      const parsed = /^bytes=(\d{0,16})-(\d{0,16})$/.exec(range)
      if (!parsed || !(parsed[1] || parsed[2])) return deny(416)
      if (!parsed[1]) start = Math.max(0,size - Number(parsed[2]))
      else {
        start = Number(parsed[1])
        if (parsed[2]) end = Math.min(end,Number(parsed[2]))
      }
      if (start > end) return new Response(null,{status:416,headers:{
        'Content-Range':'bytes */' + size,'Cache-Control':'no-store'}})
    }
    const headers = {'Accept-Ranges':'bytes','Content-Type':mime,'Content-Length':String(end-start+1),
      'Cache-Control':'no-store','Cross-Origin-Resource-Policy':'same-origin','X-Content-Type-Options':'nosniff'}
    if (range) headers['Content-Range'] = 'bytes ' + start + '-' + end + '/' + size
    let cursor = start
    const body = request.method === 'HEAD' ? null : new ReadableStream({
      async pull(controller) {
        const part = Math.floor(cursor/chunkSize)
        const {data} = await read(part)
        const base = part * chunkSize
        if (!(data instanceof ArrayBuffer) || data.byteLength !== Math.min(chunkSize,size-base)) throw Error('Incomplete media')
        const count = Math.min(end + 1, base + data.byteLength) - cursor
        controller.enqueue(new Uint8Array(data, cursor - base, count))
        cursor += count
        if (cursor > end) controller.close()
      }
    }, {highWaterMark:0})
    return new Response(body,{status:range ? 206 : 200, headers})
  } catch { return deny(403) }
}
self.addEventListener('fetch', event => {
  const url=new URL(event.request.url),scope=new URL('./bluefin-media/',self.location.href).pathname;
  if(url.origin!==self.location.origin || !url.pathname.startsWith(scope))return;
  // Registering an abort listener cannot observe a cancellation that has
  // already happened. Reject it before opening a reader or returning bytes.
  if (event.request.signal.aborted) {
    event.respondWith(new Response(null,{status:502,headers:{'Cache-Control':'no-store'}}));
    return;
  }
  if (url.pathname.startsWith(scope+'local/')) {
    event.respondWith(localMedia(event, url.href.slice((url.origin + scope + 'local/').length)))
    return
  }
  event.respondWith((async()=>{
    const session=sessions.get(event.clientId);
    const upstream=session && (session.resources.get(url.pathname) || fixedSegment(session,url.pathname));
    if(!session || !upstream || url.search || !['GET','HEAD'].includes(event.request.method) || session.active.size>=4)return new Response(null,{status:403,headers:{'Cache-Control':'no-store'}});
    return fixedPlaylist(session,upstream,url.pathname,event.request.method) || media(event,session,upstream);
  })());
});
