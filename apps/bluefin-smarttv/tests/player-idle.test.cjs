'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict'),vm=require('node:vm'),fs=require('node:fs'),path=require('node:path');
const app=fs.readFileSync(path.join(__dirname,'../web/app.js'),'utf8');
const begin=app.indexOf('  var playbackControlsTimer = 0;'),end=app.indexOf('  function publicOpen(',begin);
function fixture(paused=false) {
  const timers=new Map(),buttons=[{tabIndex:0},{tabIndex:0}],active={},attributes={},classes=new Set();
  let sequence=0,tracks=[];
  const document={activeElement:active,querySelector:()=>bar};
  const bar={contains:x=>x===active,querySelectorAll:()=>buttons,setAttribute:(k,v)=>{attributes[k]=v;}};
  const now={focus(){document.activeElement=now;},classList:{toggle:(key,on)=>on?classes.add(key):classes.delete(key)}};
  const list={get children(){return tracks;},contains:x=>tracks.includes(x),set textContent(_){tracks=[];}};
  const context=vm.createContext({lease:{},publicPlaying:false,singView:null,document,node:id=>id==='now'?now:list,
    platform:{position:()=>({paused})},setTimeout:(fn,ms)=>{const id=++sequence;timers.set(id,{fn,ms});return id;},clearTimeout:id=>timers.delete(id)});
  vm.runInContext(app.slice(begin,end),context);
  return {context,now,document,buttons,attributes,classes,timers,list,setTracks(value){tracks=value;},
    idle(){const last=[...timers.values()].at(-1);timers.clear();last.fn();return last.ms;}};
}
test('playing and paused controls hide together and return focus to the player',()=>{
  for(const paused of [false,true]) {
    const t=fixture(paused);t.context.showPlaybackControls();assert(t.classes.has('show-controls'));
    assert.equal(t.idle(),4000);assert(!t.classes.has('show-controls'));
    assert.equal(t.attributes['aria-hidden'],'true');assert(t.buttons.every(b=>b.tabIndex===-1));
    assert.equal(t.document.activeElement,t.now);
    t.context.showPlaybackControls();assert(t.classes.has('show-controls'));
    assert(t.buttons.every(b=>b.tabIndex===0));
  }
});
test('track list gets time to read then clears with a recoverable focus',()=>{
  const t=fixture(true),choice={};t.setTracks([choice]);t.document.activeElement=choice;
  t.context.showPlaybackControls();assert.equal(t.idle(),12000);
  assert.equal(t.list.children.length,0);assert.equal(t.document.activeElement,t.now);
  assert(!t.classes.has('show-controls'));
});
test('held input and live Sing editing protect the control surface',()=>{
  const t=fixture(true);t.context.playbackControlsHeld=true;t.context.showPlaybackControls();t.idle();
  assert(t.classes.has('show-controls'));
  t.context.playbackControlsHeld=false;t.context.singView={};t.context.showPlaybackControls();t.idle();
  assert(t.classes.has('show-controls'));
  t.context.singView=null;t.context.showPlaybackControls();t.idle();assert(!t.classes.has('show-controls'));
  t.context.resetPlaybackControls();assert.equal(t.timers.size,0);
});
test('Back dismisses an idle surface before stopping the current episode',()=>{
  const t=fixture(true);let stops=0,menus=0;
  t.context.viewName='home';t.context.stop=()=>{stops++;};
  t.context.closeTracks=()=>{menus++;t.list.textContent='';};
  const begin=app.indexOf('  function remoteBack() {'),end=app.indexOf('  function focusFirst(',begin);
  vm.runInContext(app.slice(begin,end),t.context);
  t.setTracks([{}]);t.context.showPlaybackControls();t.context.remoteBack();assert.equal(menus,1);assert.equal(stops,0);
  t.context.remoteBack();assert.equal(stops,0);assert(!t.classes.has('show-controls'));
  t.context.remoteBack();assert.equal(stops,1);
});
test('TV key dispatcher wakes on navigation but never reopens the bar on Back',()=>{
  const t=fixture();let stops=0,focused=0;
  const node=t.context.node;
  Object.assign(t.context,{viewName:'home',stop:()=>{stops++;},guard:fn=>fn(),menuKey:()=>false,
    node:id=>id==='pause'?{focus:()=>{focused++;}}:node(id)});
  t.document.addEventListener=(name,fn)=>{assert.equal(name,'keydown');t.press=fn;};
  vm.runInContext(app.slice(app.indexOf('  function remoteBack() {'),app.indexOf('  function focusFirst(')),t.context);
  const start=app.lastIndexOf("  document.addEventListener('keydown',function(event){");
  vm.runInContext(app.slice(start,app.indexOf("  document.addEventListener('visibilitychange'",start)),t.context);
  function key(key,keyCode,repeat=false){let prevented=false;
    t.press({key,keyCode,repeat,target:t.now,preventDefault:()=>{prevented=true;}});
    assert.equal(prevented,true);}
  for(const [name,code] of [['ArrowDown',40],['Unidentified',13]]){
    key(name,code);assert(t.classes.has('show-controls'));
    key('Unidentified',10009);assert(!t.classes.has('show-controls'));
    key('Back',461,true);assert.equal(stops,0);
  }
  assert.equal(focused,2);
  key('Unidentified',461);assert.equal(stops,1);
});

test('TV remote hold edits one saved jump and consumes its release',()=>{
  const start=app.indexOf('  var jumpSeconds='),end=app.indexOf("  document.getElementById('next')",start);
  assert(start>0&&end>start);
  const saved=new Map(),seeks=[];
  function open(){
    const nodes={},timers=new Map();
    let clock=0;
    const el=(tag,text)=>({textContent:text,dataset:{},children:[],setAttribute(){},select(){},focus(){},click(){this.onclick();},
      appendChild(child){this.children.push(child);}});
    const node=id=>nodes[id]??=el('div');
    const context=vm.createContext({node,el,controlsVisible:true,lease:{},playbackGeneration:1,
      guard:fn=>fn(),seek:s=>seeks.push(s),closeSing(){},showPlaybackControls(){},
      button:(label,handler)=>Object.assign(el('button',label),{onclick:handler}),
      localStorage:{setItem:(k,v)=>saved.set(k,v),getItem:k=>saved.get(k)},
      clearTimeout:id=>timers.delete(id),setTimeout:fn=>{timers.set(++clock,fn);return clock;}});
    vm.runInContext(app.slice(start,end),context);
    return {node,timers,context};
  }
  const first=open(),control=first.node('forward'),key={key:'Enter',preventDefault(){}};
  control.onkeydown(key);control.onkeyup(key);
  assert.deepEqual(seeks,[10]);assert.equal(first.timers.size,0);
  control.onkeydown(key);
  control.onkeydown({...key,repeat:true});
  assert.equal(first.timers.size,1);
  [...first.timers.values()][0]();control.onkeyup(key);
  const [,input,save]=first.node('tracklist').children;
  assert.equal(input.value,'10');
  input.value='0';save.click();assert.equal(saved.size,0);
  input.value='11';save.click();
  assert.deepEqual(seeks,[10]);assert.equal(saved.get('bluefin.playback.jump-forward-seconds'),'11');
  const second=open();
  second.node('forward').click();second.node('rewind').click();
  assert.deepEqual(seeks,[10,11,-10]);
  second.node('forward').onkeydown(key);
  second.context.playbackGeneration++;
  [...second.timers.values()][0]();
  assert.equal(second.node('tracklist').children.length,0);
});
