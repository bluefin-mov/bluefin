// A handoff lasts for one reader or player. The catalog and progress store
// only opaque IDs. Direct URLs, files and decoded text stay in this document.
import {bounded} from './library-access.js'
import {epub} from './library-reader.js'

export async function libraryText(blob,signal) {
  const max=12*1024*1024
  if(blob.type==='text/plain'&&blob.size<=max) {
    const text=new TextDecoder('utf-8',{fatal:true}).decode(await blob.arrayBuffer())
    if(text.trim())return text
  } else if(blob.type==='application/epub+zip') {
    const book=await epub(blob)
    const sections=[]
    let total=0
    for(let i=0;i<book.length;i++) {
      signal.throwIfAborted()
      const section=await book.section(i)
      total+=section.length+2
      if(total>max)break
      sections.push(section)
    }
    if(sections.length===book.length&&sections.some(s=>s.trim()))return sections.join('\n\n')
  }
  throw Error('This edition needs the original reader. Check the format and file size.')
}

async function raster(url,signal) {
  if(!url)throw Error('Missing page')
  const response=await fetch(url,{credentials:'omit',mode:'cors',redirect:'error',referrerPolicy:'no-referrer',signal})
  const type=response.headers.get('content-type')?.split(';')[0]
  if(!response.ok||!['image/jpeg','image/png','image/webp'].includes(type))throw Error('Page unavailable')
  const data=await bounded(response.body,16*1024*1024)
  signal.throwIfAborted()
  const image=await createImageBitmap(data.slice(0,data.size,type))
  try {
    signal.throwIfAborted()
    const factor=Math.min(1,2048/Math.max(image.width,image.height))
    const canvas=document.createElement('canvas')
    canvas.width=Math.max(1,Math.round(image.width*factor))
    canvas.height=Math.max(1,Math.round(image.height*factor))
    const ctx=canvas.getContext('2d')
    ctx.drawImage(image,0,0,canvas.width,canvas.height)
    const bytes=new Uint8Array(8+canvas.width*canvas.height*4)
    const header=new DataView(bytes.buffer)
    header.setUint32(0,canvas.width,true)
    header.setUint32(4,canvas.height,true)
    bytes.set(ctx.getImageData(0,0,canvas.width,canvas.height).data,8)
    return bytes
  } finally {image.close()}
}

export function libraryPlayer(host=window) {
  const sessions=new Map(),playing=new WeakMap()
  function release(handle,expired=false) {
    const s=sessions.get(handle)
    if(!s)return
    sessions.delete(handle)
    clearTimeout(s.timer)
    clearTimeout(s.claim)
    s.controller.abort()
    for(const req of s.pages.values())req.abort()
    if(s.video) {
      playing.delete(s.video)
      if(expired){
        s.video.pause()
        s.video.removeAttribute('src')
        s.video.load()
      }
    }
    if(s.object)URL.revokeObjectURL(s.object)
    s.done(expired)
  }
  function check(handle) {
    const s=sessions.get(handle)
    if(s?.until&&s.until<=Date.now()){release(handle,true);return}
    return s
  }
  function claim(handle) {
    const s=check(handle)
    if(!s)throw Error('This library session ended.')
    clearTimeout(s.claim)
    return s
  }
  const retire=()=>{for(const key of sessions.keys())release(key,true)}
  host.addEventListener('bluefin-retire-media',retire)
  host.addEventListener('pagehide',retire)
  host.document.addEventListener('visibilitychange',()=>{for(const key of sessions.keys())check(key)})

  host.bluefinLibraryRelease=handle=>release(handle)
  host.bluefinLibraryEnded=handle=>check(handle)?.ended??Promise.resolve(true)
  host.bluefinLibraryText=handle=>{
    const s=claim(handle)
    const text=s.text
    s.text=undefined
    return text
  }
  host.bluefinLibraryPage=async(handle,index)=>{
    const s=claim(handle)
    const req=new AbortController()
    s.pages.set(index,req)
    const timer=setTimeout(()=>req.abort(),25000)
    try{return await raster(s.scans[index],req.signal)}
    finally{
      clearTimeout(timer)
      if(s.pages.get(index)===req)s.pages.delete(index)
    }
  }
  host.bluefinCancelPage=(handle,index)=>check(handle)?.pages.get(index)?.abort()
  host.bluefinLibraryMedia=handle=>{
    const s=claim(handle)
    if(s.url)return s.url
    if(s.files?.length)return s.object=URL.createObjectURL(s.files[0])
    throw Error('No media')
  }
  host.bluefinLibraryAttach=(handle,video)=>{
    const s=claim(handle)
    playing.set(video,handle)
    s.video=video
    video.dataset.libraryPlayer=s.kind
    if(s.until||s.private) {
      video.disableRemotePlayback=true
      video.setAttribute('x-webkit-airplay','deny')
      video.controlsList?.add('nodownload')
    }
    if(s.files?.length>1) {
      let track=0
      video.addEventListener('ended',()=>{
        if(!check(handle)||track+1>=s.files.length)return
        URL.revokeObjectURL(s.object)
        video.src=s.object=URL.createObjectURL(s.files[++track])
        video.play().catch(()=>{})
      },{signal:s.controller.signal})
    }
  }
  function offer(input) {
    const handle=crypto.randomUUID()
    if(input.until!=null&&(!Number.isFinite(input.until)||input.until<=Date.now()))throw Error('Library access has ended.')
    if(input.url&&new URL(input.url).protocol!=='https:')throw Error('This stream needs the original player.')
    const s={...input,controller:new AbortController(),pages:new Map()}
    s.ended=new Promise(done=>{s.done=done})
    s.claim=setTimeout(()=>release(handle,true),30000)
    sessions.set(handle,s)
    if(s.until) {
      const arm=()=>{
        if(check(handle))s.timer=setTimeout(arm,Math.min(60000,Math.max(1,s.until-Date.now())))
      }
      arm()
    }
    return JSON.stringify([handle,s.id||handle,s.title,s.kind,s.credit,s.page,s.scans?.length||0])
  }
  return {offer,stopped:video=>release(playing.get(video))}
}
