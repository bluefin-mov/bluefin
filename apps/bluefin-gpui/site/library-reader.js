// Reflowable text from publisher-provided, unencrypted EPUBs. No document,
// font, style, script, remote resource or link from the book enters the page.
import {bounded} from './library-access.js'

const unsupported=()=>{throw Error('This book requires another reader. Open it with the library or publisher.')}
const utf8=new TextDecoder('utf-8',{fatal:true})

async function entries(blob) {
  if(blob.size>32*1024*1024||blob.size<22) unsupported()
  const bytes=new Uint8Array(await blob.arrayBuffer())
  const view=new DataView(bytes.buffer)
  const short=at=>view.getUint16(at,true)
  const long=at=>view.getUint32(at,true)
  let end=bytes.length-22
  while(end>=Math.max(0,bytes.length-65557)&&long(end)!==0x06054b50)end--
  if(end<0||long(end)!==0x06054b50||end+22+short(end+20)!==bytes.length||short(end+4)||short(end+6))unsupported()
  const count=short(end+10),start=long(end+16)
  if(count>4096||start+long(end+12)!==end)unsupported()
  let cursor=start,total=0
  const files=new Map()
  for(let i=0;i<count;i++) {
    if(cursor+46>end||long(cursor)!==0x02014b50||short(cursor+8)&1)unsupported()
    const method=short(cursor+10),size=long(cursor+20),expanded=long(cursor+24),length=short(cursor+28)
    if(expanded>24*1024*1024||(total+=expanded)>96*1024*1024)unsupported()
    const name=utf8.decode(bytes.subarray(cursor+46,cursor+46+length))
    const local=long(cursor+42)
    if(local+30>start||long(local)!==0x04034b50||short(local+6)&1||short(local+8)!==method)unsupported()
    const offset=local+30+short(local+26)+short(local+28)
    if(files.has(name)||offset+size>start||name.split('/').includes('..'))unsupported()
    files.set(name,{offset,method,size,expanded})
    cursor+=46+length+short(cursor+30)+short(cursor+32)
  }
  if(cursor!==end||files.has('META-INF/encryption.xml')||files.has('META-INF/license.lcpl')) unsupported()
  return async name=>{
    const entry=files.get(name)
    if(!entry||entry.expanded>3*1024*1024) unsupported()
    const {offset,size,method,expanded}=entry
    let part=blob.slice(offset,offset+size)
    if(method===8) part=await bounded(part.stream().pipeThrough(new DecompressionStream('deflate-raw')),expanded)
    else if(method!==0) unsupported()
    if(part.size!==expanded) unsupported()
    return utf8.decode(await part.arrayBuffer())
  }
}

function parse(input) {
  const xml=input.replace(/<!DOCTYPE\s+html\s*>/ig,'')
  if(/<!DOCTYPE|<!ENTITY|<\?xml-stylesheet/i.test(xml))unsupported()
  const doc=new DOMParser().parseFromString(xml,'application/xml')
  if(doc.getElementsByTagNameNS('*','parsererror').length)unsupported()
  return doc
}
const tags=(root,name)=>[...root.getElementsByTagNameNS('*',name)]
export async function epub(file) {
  const get=await entries(file)
  if((await get('mimetype')).trim()!=='application/epub+zip')unsupported()
  const container=parse(await get('META-INF/container.xml'))
  const path=tags(container,'rootfile')[0]?.getAttribute('full-path')
  if(!path) unsupported()
  const pkg=parse(await get(path))
  const manifest=new Map()
  for(const item of tags(pkg,'item')) {
    if(item.getAttribute('media-type')!=='application/xhtml+xml')continue
    const href=item.getAttribute('href')
    if(!href||/^(?:[a-z]+:|\/)/i.test(href))continue
    const file=new URL(href,'https://book.invalid/'+path)
    if(file.origin==='https://book.invalid')manifest.set(item.getAttribute('id'),decodeURIComponent(file.pathname.slice(1)))
  }
  const spine=tags(pkg,'itemref').filter(item=>item.getAttribute('linear')!=='no').map(i=>manifest.get(i.getAttribute('idref'))).filter(Boolean)
  if(!spine.length)unsupported()
  return {length:spine.length,async section(index){
    const doc=parse(await get(spine[index]))
    const body=tags(doc,'body')[0]
    if(!body)unsupported()
    for(const name of ['script','style','iframe','object','audio','video','svg','template','noscript']) {
      for(const el of tags(body,name))el.remove()
    }
    for(const name of ['p','br','div','li','tr','h1','h2','h3','h4','h5','h6','blockquote','section']) {
      for(const el of tags(body,name))el.append('\n')
    }
    return body.textContent.replace(/[ \t]+/g,' ').replace(/\s*\n\s*/g,'\n\n').trim()||'This section has no readable text. Try the next section or use the original reader.'
  }}
}

// A view owns its media, URLs, timers and fetches until the first navigation
// or dismissal. Closing or expiring a loan also stops background audio.
export function viewer({main,signal,element,action,status,bookmark,remember}) {
  function player(src,audio=false) {
    const node=element(audio?'audio':'video')
    node.controls=true
    node.playsInline=true
    node.preload='metadata'
    node.autoplay=false
    node.controlsList?.add('nodownload')
    node.setAttribute('x-webkit-airplay','deny')
    node.disableRemotePlayback=true
    node.onerror=()=>{if(!signal.aborted)status.textContent='This format or stream is unavailable here. Try the provider’s player.'}
    node.disablePictureInPicture=true
    node.onloadedmetadata=()=>{
      if(!signal.aborted&&bookmark?.unit==='time'&&bookmark.position>0&&bookmark.position<node.duration-1)
        node.currentTime=bookmark.position
    }
    node.src=src
    signal.addEventListener('abort',()=>{
      if(node.readyState>0&&!node.error)remember('time',node.ended?0:node.currentTime)
      node.pause()
      node.removeAttribute('src')
      node.load()
      if(src.startsWith('blob:'))URL.revokeObjectURL(src)
    },{once:true})
    main.append(node)
    return node
  }
  function frame(src,label,kanopy=false) {
    const f=element('iframe')
    f.title=label
    f.className=kanopy?'card-film':'card-book'
    f.referrerPolicy='no-referrer'
    f.allowFullscreen=true
    f.allow='fullscreen; encrypted-media'
    f.setAttribute('sandbox','allow-forms allow-popups allow-popups-to-escape-sandbox allow-scripts allow-same-origin allow-presentation'+
      (kanopy?' allow-storage-access-by-user-activation':''))
    f.src=src
    signal.addEventListener('abort',()=>f.remove(),{once:true})
    main.append(f)
  }
  function pager(count,render,scanned=false) {
    let index=0,sequence=0
    const tools=element('div',null,'reader-controls')
    const input=element('input')
    input.type='number'
    input.inputMode='numeric'
    input.min='1'
    input.max=String(count)
    input.setAttribute('aria-label','Page or section')
    const page=element('article')
    const prev=action('Previous',()=>change(index-1))
    const next=action('Next',()=>change(index+1))
    async function change(n) {
      if(signal.aborted)return
      index=Math.max(0,Math.min(count-1,n))
      input.value=String(index+1)
      prev.disabled=index===0
      next.disabled=index===count-1
      const pass=++sequence
      page.replaceChildren()
      try{
        const content=await render(index)
        if(!signal.aborted&&sequence===pass) {
          page.replaceChildren(content)
          page.scrollTop=page.scrollLeft=0
          main.scrollTop=0
        }
      } catch {if(!signal.aborted&&sequence===pass) page.textContent='This page could not be read. Try another page or open the original.'}
    }
    input.onchange=()=>change(parseInt(input.value,10)-1||0)
    tools.append(prev,input,element('span','of '+count),next)
    if(scanned) {
      const zoom=action('Zoom in',()=>{
        zoom.textContent=page.classList.toggle('enlarged')?'Fit page':'Zoom in'
      })
      zoom.className='page-zoom'
      tools.append(zoom)
    }
    main.append(tools,page)
    signal.addEventListener('abort',()=>remember('page',index),{once:true})
    change(bookmark?.unit==='page'&&Number.isSafeInteger(bookmark.position)&&bookmark.position<count?bookmark.position:0)
  }
  function scans(pages) {
    pager(pages.length,index=>{
      if(!pages[index]) return 'No preview for this page.'
      const img=element('img')
      img.alt='Page '+(index+1)
      img.referrerPolicy='no-referrer'
      img.onerror=()=>img.replaceWith('Page unavailable. Try the original link.')
      img.src=pages[index]
      return img
    },true)
  }
  async function file(blob) {
    if(signal.aborted)return
    if(blob.type==='text/plain') {
      if(blob.size>12*1024*1024)unsupported()
      const content=utf8.decode(await blob.arrayBuffer())
      if(!signal.aborted)main.append(element('article',content))
    } else if(blob.type==='application/epub+zip') {
      const book=await epub(blob)
      if(!signal.aborted)pager(book.length,book.section)
    } else if(/^(audio|video)\//.test(blob.type)) {
      return player(URL.createObjectURL(blob),blob.type.startsWith('audio/'))
    } else unsupported()
  }
  return {player,frame,scans,file}
}
