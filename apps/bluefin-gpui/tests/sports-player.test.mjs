import test from 'node:test'
import assert from 'node:assert/strict'
import {openPrimeFootball} from '../site/sports-player.js'

// Offline DOM. Record navigation at the point the iframe receives a URL.
function fixture(t, {width=960,height=540,origin='https://bluefin.mov',modal=true}={}) {
  const navigations = []
  const size = {width,height}
  class Element extends EventTarget {
    constructor(tag) {
      super()
      this.tag = tag
      this.children = []
      this.style = {}
      if (tag==='dialog' && !modal) this.showModal = undefined
    }
    setAttribute(key,value) { this[key]=value }
    append(...nodes) {
      this.children.push(...nodes)
      for (const node of nodes) node.parent=this
    }
    remove() {
      if (!this.parent) return
      this.parent.children = this.parent.children.filter(node=>node!==this)
      this.parent=null
    }
    getBoundingClientRect() { return size }
    showModal() {
      if (modal==='blocked') throw Error('Unsupported')
      this.open=true
    }
    close() {
      this.open=false
      this.dispatchEvent(new Event('close'))
    }
    set src(value) {
      navigations.push({value,open:this.parent?.open,policy:this.referrerPolicy})
    }
  }
  const body = new Element('body')
  const host = new EventTarget()
  host.top=host
  host.location=new URL(origin+'/view?library=private#selection')
  host.isSecureContext=true
  host.document={
    body, createElement:tag=>new Element(tag),
    getElementById:id=>body.children.find(node=>node.id===id)
  }
  host.setTimeout=fn=>fn()
  globalThis.window=host
  t.after(()=>delete globalThis.window)
  return {body,host,navigations,size}
}

test('the module can load without a browser and declines native playback',()=>{
  assert.equal(openPrimeFootball(),false)
})

test('only the top-level public HTTPS site can send a parent to Twitch',t=>{
  for (const origin of ['http://bluefin.mov','https://localhost','https://media.local','https://127.0.0.1','https://bluefin.mov.example.org']) {
    const {body,navigations}=fixture(t,{origin})
    assert.equal(openPrimeFootball(),false)
    assert.deepEqual([body.children,navigations],[[],[]])
  }
  const {host,navigations}=fixture(t)
  host.top={}
  assert.equal(openPrimeFootball(),false)
  host.top=host
  host.isSecureContext=false
  assert.equal(openPrimeFootball(),false)
  assert.deepEqual(navigations,[])
})

test('a blocked dialog or undersized player leaves no request or residual UI',t=>{
  for (const options of [{modal:false},{modal:'blocked'},{width:399},{height:299}]) {
    const {body,navigations}=fixture(t,options)
    assert.equal(openPrimeFootball(),false)
    assert.deepEqual([body.children,navigations],[[],[]])
  }
})

test('the chosen channel receives no page path, search, fragment or profile',t=>{
  const {body,navigations}=fixture(t,{width:400,height:300})
  assert.equal(openPrimeFootball(),true)
  assert.equal(openPrimeFootball(),true)
  assert.equal(body.children.length,1)
  const [dialog]=body.children
  const [bar,frame]=dialog.children
  const [link,close]=bar.children
  assert.equal(dialog['aria-label'],'Prime Video on Twitch')
  assert.equal(frame.tag,'iframe')
  assert.ok(frame.title && frame.allowFullscreen)
  assert.deepEqual(navigations,[{
    value:'https://player.twitch.tv/?channel=primevideo&parent=bluefin.mov&autoplay=false',
    open:true,policy:'no-referrer'
  }])
  assert.equal(close.textContent,'Close')
  assert.ok(close.autofocus)
  assert.equal(link.textContent,'Open on Twitch')
  assert.equal(link.href,'https://www.twitch.tv/primevideo')
  assert.equal(link.target,'_blank')
  assert.equal(link.rel,'noopener noreferrer')
  link.dispatchEvent(new Event('click'))
  assert.equal(frame.parent,null)
  assert.deepEqual(body.children,[])
})

test('close, Escape, lock, page exit and lost space all unload the player',t=>{
  const {host,body,size}=fixture(t)
  for (const action of ['button','cancel','close','bluefin-lock','pagehide','resize']) {
    assert.equal(openPrimeFootball(),true)
    const [dialog]=body.children
    const [bar,frame]=dialog.children
    host.dispatchEvent(new Event('resize'))
    assert.ok(dialog.open)
    if (action==='button') bar.children[1].dispatchEvent(new Event('click'))
    else if (action==='cancel') dialog.dispatchEvent(new Event('cancel'))
    else if (action==='close') dialog.close()
    else {
      if (action==='resize') size.width=399
      host.dispatchEvent(new Event(action))
    }
    assert.equal(frame.parent,null)
    assert.equal(dialog.open,false)
    assert.deepEqual(body.children,[])
  }
})

test('a layout change alone can take the player below the required height',t=>{
  const {host,body,size}=fixture(t)
  let changed,observed
  host.ResizeObserver=class {
    constructor(callback) { changed=callback }
    observe(element) { observed=element }
    disconnect() { observed=null }
  }
  assert.equal(openPrimeFootball(),true)
  assert.equal(observed.tag,'iframe')
  size.height=299
  changed()
  assert.equal(observed,null)
  assert.deepEqual(body.children,[])
})
