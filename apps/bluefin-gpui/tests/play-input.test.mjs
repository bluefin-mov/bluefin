import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import vm from 'node:vm'

const source=readFileSync(new URL('../site/play.js',import.meta.url),'utf8').replaceAll('import.meta.url',"'https://bluefin.test/play.js'")
class Element {
  constructor(tag){this.tagName=tag.toUpperCase();this.children=[];this.dataset={};this.attributes={};this.listeners={};this.hidden=false;this.textContent='';this.value='';this.className='';this.style={setProperty(){},removeProperty(){}};this.classList={add:(...names)=>{this.className=[...new Set([...this.className.split(' ').filter(Boolean),...names])].join(' ')},remove:(...names)=>{this.className=this.className.split(' ').filter(n=>!names.includes(n)).join(' ')},contains:name=>this.className.split(' ').includes(name),toggle:(name,enabled)=>{if(enabled??!this.classList.contains(name))this.classList.add(name);else this.classList.remove(name)}}}
  append(...nodes){for(const node of nodes)if(typeof node!=='string'){node.parent=this;this.children.push(node)}}
  replaceChildren(...nodes){for(const node of this.children)node.parent=undefined;this.children=[];this.append(...nodes)}
  after(node){node.parent=this.parent;this.parent?.children.splice(this.parent.children.indexOf(this)+1,0,node)}
  remove(){if(this.parent)this.parent.children=this.parent.children.filter(n=>n!==this);this.parent=undefined}
  setAttribute(name,value){this.attributes[name]=String(value)}
  addEventListener(name,callback){(this.listeners[name]??=[]).push(callback)}
  dispatch(name,event={}){event={preventDefault(){},target:this,...event};this['on'+name]?.(event);for(const callback of this.listeners[name]??[])callback(event)}
  matches(selector){return selector.split(',').some(part=>{part=part.trim();if(part.startsWith('#'))return this.id===part.slice(1);if(part.startsWith('.'))return this.classList.contains(part.slice(1));const attr=/^\[data-pad(?:="(\d+)")?\]$/.exec(part);if(attr)return this.dataset.pad!==undefined&&(!attr[1]||this.dataset.pad===attr[1]);if(part==='[contenteditable]')return this.attributes.contenteditable!==undefined;return this.tagName===part.toUpperCase()})}
  closest(selector){return this.matches(selector)?this:this.parent?.closest(selector)}
  contains(node){return this===node||this.children.some(child=>child.contains(node))}
  querySelectorAll(selector){return this.children.flatMap(child=>[...(child.matches(selector)?[child]:[]),...child.querySelectorAll(selector)])}
  querySelector(selector){return this.querySelectorAll(selector)[0]??null}
  get options(){return this.children.filter(child=>child.tagName==='OPTION')}
  set innerHTML(value){this.replaceChildren();for(const match of value.matchAll(/<(select|input|button|p)\b([^>]*\bid="([^"]+)"[^>]*)>/g)){const child=new Element(match[1]);child.id=match[3];child.type=/\btype="([^"]+)"/.exec(match[2])?.[1]??'';this.append(child)}}
  setPointerCapture(){}
}
function harness(){
  const root=new Element('main'),events={},documentEvents={},frames=new Map()
  for(const tag of ['h1','canvas','input'])root.append(new Element(tag))
  for(const id of ['status','join','leave','keys','choose','caption-form','caption','caption-submit','board','promote']){const node=new Element(id.includes('form')?'form':'div');node.id=id;root.append(node)}
  root.querySelector('canvas').getContext=()=>({createImageData:()=>({data:new Uint8Array(8192)}),clearRect(){},putImageData(){}})
  let frameId=0,now=10
  const window={addEventListener:(name,fn)=>(events[name]??=[]).push(fn),removeEventListener(){}}
  window.top=window
  const context=vm.createContext({window,document:{hidden:false,hasFocus:()=>true,querySelector:selector=>selector==='main'?root:root.querySelector(selector),createElement:tag=>new Element(tag),addEventListener:(name,fn)=>(documentEvents[name]??=[]).push(fn),elementFromPoint:()=>null},navigator:{getGamepads:()=>[]},screen:{orientation:{}},location:{hash:'#bfg1-'+'A'.repeat(128),pathname:'/play.html'},history:{replaceState(){}},isSecureContext:true,performance:{now:()=>now},localStorage:{getItem:()=>null,setItem(){}},Uint8Array,TextEncoder,TextDecoder,requestAnimationFrame:fn=>{frames.set(++frameId,fn);return frameId},cancelAnimationFrame:id=>frames.delete(id),clearTimeout(){},setTimeout(){},fakeModule:{wakeGameGuest(){},gameGuestButtons:()=>0,PocketGame:class {step(){return new Uint8Array(257)}release(){}free(){}}}})
  vm.runInContext(source,context)
  const run=code=>vm.runInContext(code,context)
  run('module=fakeModule')
  return {run,root,frames,context,event(name,event={}){for(const callback of events[name]??[])callback({preventDefault(){},target:root,key:'',...event})},value(){return run('classic.value')},setTime(value){now=value}}
}

test('merged guest initializes classic controls, switches console labels and selects one physical pad',()=>{
  const h=harness()
  h.run('receive(new Uint8Array([7,0,0,0]))')
  assert.equal(h.root.querySelectorAll('[data-pad]').length,8)
  h.run('receive(new Uint8Array([7,0,0,4]))')
  assert.equal(h.root.querySelector('[data-pad="16"]').textContent,'I')
  h.run('receive(new Uint8Array([7,1,0,4]))')
  assert.equal(h.root.querySelector('[data-pad="1024"]').hidden,true)
  h.run('classic.physical=syncPhysical([{index:0,connected:true,mapping:"standard",axes:[.8,0],buttons:[]},{index:1,connected:true,mapping:"standard",axes:[-.8,0],buttons:[]}])')
  assert.equal(h.value(),8)
  h.event('gamepaddisconnected',{gamepad:{index:0}})
  assert.equal(h.value(),0)
  h.run('classic.physical=syncPhysical([{index:1,connected:true,mapping:"standard",axes:[-.8,0],buttons:[]}])')
  assert.equal(h.value(),0,'removal requires an explicit replacement selection')
})

test('classic keyboard ignores shortcuts and editable controller settings',()=>{
  const h=harness()
  h.run('receive(new Uint8Array([7,0,0,0]))')
  h.event('keydown',{key:'x',code:'KeyX',ctrlKey:true})
  assert.equal(h.value(),0)
  h.event('keydown',{key:'ArrowLeft',code:'ArrowLeft',target:new Element('select')})
  assert.equal(h.value(),0)
  h.event('keydown',{key:'x',code:'KeyX',target:new Element('textarea')})
  assert.equal(h.value(),0)
  h.event('keydown',{key:'x',code:'KeyX'})
  assert.equal(h.value(),16)
  h.event('keyup',{key:'x',code:'KeyX'})
  assert.equal(h.value(),0)
})

test('classic button keyboard activation remains independent of a held keyboard key',()=>{
  const h=harness()
  h.run('receive(new Uint8Array([7,0,0,0]))')
  const button=h.root.querySelector('[data-pad="16"]')
  h.event('keydown',{key:'x',code:'KeyX'})
  button.dispatch('keydown',{key:'Enter',code:'Enter'})
  button.dispatch('keyup',{key:'Enter',code:'Enter'})
  assert.equal(h.value(),16,'releasing Enter on A must preserve physical X')
  h.event('keyup',{key:'x',code:'KeyX'})
  assert.equal(h.value(),0)
})

test('adaptive phone compute starts with active CHIP-8 controls',()=>{
  const h=harness()
  h.run('mode=9;adaptive=new Uint8Array([0,0]);receive(new Uint8Array([3,0,0,0]))')
  assert.equal(h.run('mode'),3)
  assert.equal(h.root.querySelector('#choose').hidden,true)
  assert.equal(h.root.querySelectorAll('#keys')[0].children.length,16)
  assert.equal(h.run('settings.hidden'),false)
})

test('one display callback advances phone compute and finish cancels its pending callback',()=>{
  const h=harness()
  h.run('mode=3;game=new module.PocketGame();last=0;advance(10)')
  assert.equal(h.frames.size,1)
  h.run('finish("done")')
  assert.equal(h.frames.size,0)
  assert.equal(h.run('mode'),0)
})

test('classic touch sources release independently and pause, blur and stale host clear held input',()=>{
  const h=harness()
  h.run('receive(new Uint8Array([7,0,0,0]))')
  const right=h.root.querySelector('[data-pad="8"]'),a=h.root.querySelector('[data-pad="16"]')
  right.dispatch('pointerdown',{pointerId:1})
  right.dispatch('pointerdown',{pointerId:2})
  a.dispatch('pointerdown',{pointerId:3})
  right.dispatch('pointerup',{pointerId:1})
  assert.equal(h.value(),24)
  right.dispatch('pointercancel',{pointerId:2})
  assert.equal(h.value(),16)
  h.run('receive(new Uint8Array([7,0,1,0]))')
  assert.equal(h.value(),0)
  assert.equal(a.disabled,true)
  h.run('receive(new Uint8Array([7,0,0,0]))')
  a.dispatch('pointerdown',{pointerId:4})
  h.event('blur')
  assert.equal(h.value(),0)
  h.event('focus')
  a.dispatch('pointerdown',{pointerId:5})
  h.run('pollClassic(4000)')
  assert.equal(h.value(),0)
  assert.equal(h.run('recovering'),true)
  h.run('receive(new Uint8Array([7,0,0,0]))')
  assert.equal(h.run('classic.enabled'),true)
  assert.equal(h.value(),0)
})

test('remote keypad layout and controller settings retire pending input before rebuilding keys',()=>{
  const h=harness()
  h.run('receive(new Uint8Array([2,...new Array(256).fill(0)]))')
  assert.equal(h.root.querySelector('#keys').children.length,16)
  h.event('keydown',{key:'f',code:'KeyF'})
  assert.deepEqual(Array.from(h.run('send()')),[4,128,0])
  h.event('keyup',{key:'f',code:'KeyF'})
  h.run('layout.onclick()')
  assert.equal(h.root.querySelector('#keys').children.length,5)
  h.event('keydown',{key:'ArrowLeft',code:'ArrowLeft'})
  assert.deepEqual(Array.from(h.run('send()')),[4,0,16])
  h.event('keyup',{key:'ArrowLeft',code:'ArrowLeft'})
  h.event('keydown',{key:'ArrowRight',code:'ArrowRight'})
  h.run('position.value="right";size.value="large";actionKey.value="10";configure()')
  assert.deepEqual(Array.from(h.run('send()')),[0])
  assert.equal(h.run('selectedAction()'),10)
  assert.equal(h.root.querySelector('#keys').children.length,5)
})
