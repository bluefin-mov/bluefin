// The TV presentation owns an opaque account handle. The port owns identity,
// authentication, server routing and the durable Connect retry journal.
(function(root){'use strict';
const handle=/^bluefin-mesh-v1:(?:[a-f0-9]{32}|[a-f0-9]{64})$/;
const stopped=()=>Object.assign(Error('The TV account changed or the request was cancelled.'),{name:'AbortError'});
function route(input){
  if(typeof input!=='string'||input.length>8192||!input.startsWith('/')||input.startsWith('//')||/[\\#\x00-\x1f]/.test(input))throw Error('Invalid account route.');
  const url=new URL(input,'https://bluefin.invalid');
  if(url.origin!=='https://bluefin.invalid'||url.pathname.includes('%')||input.split('?')[0].includes('..'))throw Error('Invalid account route.');
  const query=Array.from(url.searchParams);
  if(query.some(([name])=>/^(api_?key|token|access_token|authorization|x-emby-token|x-emby-authorization)$/i.test(name)))throw Error('Credentials are not account query parameters.');
  return {path:url.pathname.slice(1),query};
}
// Preserve untimed lines and UTF-16 boundaries. An invalid word map falls
// back to its whole line. Never synthesize timing from the track duration.
function lyricLines(data){
  const offset=data?.Metadata?.Offset??0;
  if(!Number.isSafeInteger(offset)||!Array.isArray(data?.Lyrics)||data.Lyrics.length>4096)throw Error('Invalid lyrics.');
  let length=0,count=0;
  return data.Lyrics.map(raw=>{
    const text=raw?.Text;
    if(typeof text!=='string'||text.length>8192||(length+=text.length)>262144)throw Error('Invalid lyrics.');
    const line={text,start:Number.isSafeInteger(raw.Start)?(raw.Start+offset)/1e7:null,cues:[]};
    if(line.start===null||!Array.isArray(raw.Cues))return line;
    if(raw.Cues.length>1000||(count+=raw.Cues.length)>16384)return line;
    let last=0,end=-Infinity;
    for(const cue of raw.Cues){
      const {Start:a,End:b,Position:i,EndPosition:j}=cue||{};
      if(![a,b,i,j].every(Number.isSafeInteger)||i<last||j<=i||j>text.length||a<end||a>=b||
          /[\uDC00-\uDFFF]/.test(text[i])||/[\uD800-\uDBFF]/.test(text[j-1])){line.cues=[];break;}
      line.cues.push({from:i,to:j,start:(a+offset)/1e7,end:(b+offset)/1e7});last=j;end=b;
    }
    return line;
  });
}
function lyricFrame(lines,time){
  let index=-1,start=-Infinity;
  lines.forEach((line,i)=>{if(line.start!==null&&line.start<=time&&line.start>=start){index=i;start=line.start;}});
  const line=lines[index],cue=line?.cues.find(c=>c.start<=time&&time<c.end);
  const singing=[];
  lines.forEach((line,i)=>{
    if(line.voice?line.start<=time&&time<line.end:i===index)
      singing.push({index:i,cue:line.cues.find(c=>c.start<=time&&time<c.end)});
  });
  return {index,cue,singing};
}
function singLines(data,item,source){
  const id=value=>typeof value==='string'?value.replace(/-/g,'').toLowerCase():'';
  if(!/^[a-f0-9]{32}$/.test(id(source))||id(data?.itemId)!==id(item)||id(data?.mediaSourceId)!==id(source))throw Error('Sing timing does not match the playing version.');
  if(data.timingKind==='none'){if(data.timeline!=null)throw Error('Unexpected Sing timing.');return null;}
  if(![undefined,'word','syllable'].includes(data.timingKind))throw Error('Invalid Sing timing.');
  const duration=data.durationSeconds,offset=data.timeline?.offsetSeconds,raw=data.timeline?.lines;
  if(!Number.isFinite(duration)||duration<=0||duration>14400||!Number.isFinite(offset)||Math.abs(offset)>14400||!Array.isArray(raw)||!raw.length||raw.length>4096)throw Error('Invalid Sing timing.');
  let size=0,count=0,previous=-1;const ids=new Set();
  return raw.map(raw=>{
    if(typeof raw.id!=='string'||!raw.id||raw.id.length>128||ids.has(raw.id)||!Array.isArray(raw.tokens)||!raw.tokens.length||raw.tokens.length>1000||(count+=raw.tokens.length)>16384)throw Error('Invalid Sing line.');
    ids.add(raw.id);
    const voice=raw.voice??'lead';if(!['lead','partner','together','backing'].includes(voice))throw Error('Invalid Sing voice.');
    const line={text:'',start:null,end:0,cues:[],voice};let last=0;
    for(const token of raw.tokens){
      if(typeof token.text!=='string'||!token.text||token.text.length>4096||(size+=token.text.length)>262144||line.text.length+token.text.length>8192||!Number.isFinite(token.start)||!Number.isFinite(token.end)||token.start<last||token.end<=token.start||token.end+offset>duration+.05)throw Error('Invalid Sing token.');
      if(line.start===null){if(token.start<previous)throw Error('Invalid Sing order.');previous=token.start;line.start=token.start+offset;}
      const from=line.text.length;line.text+=token.text;
      line.cues.push({from,to:line.text.length,start:token.start+offset,end:token.end+offset});last=token.end;
    }
    line.end=last+offset;return line;
  });
}
function create({invoke,cancel=()=>{}}){
  if(typeof invoke!=='function')throw Error('The native PQ account port is unavailable.');
  let session=null,revision=0,transition=false,visible=true;
  const listeners=new Set();
  const notify=()=>{for(const listener of listeners)listener(session);};
  const current=(owner,version)=>visible&&session===owner&&revision===version;
  let activeReads=0;const waiting=[];
  function cancelQueued(){for(const entry of waiting.splice(0)){entry.clean();entry.reject(stopped());}}
  function releaseRead(){
    activeReads--;
    while(waiting.length){const entry=waiting.shift();entry.clean();
      if(!current(entry.owner,entry.version)||entry.signal?.aborted){entry.reject(stopped());continue;}
      activeReads++;entry.resolve();break;
    }
  }
  async function read(owner,version,signal,work){
    if(!current(owner,version)||signal?.aborted)throw stopped();
    if(activeReads<4)activeReads++;
    else await new Promise((resolve,reject)=>{
      if(waiting.length>=64){reject(Error('The TV account request queue is full.'));return;}
      const entry={owner,version,signal,resolve,reject,clean:()=>signal?.removeEventListener('abort',abort)};
      const abort=()=>{const index=waiting.indexOf(entry);if(index>=0){waiting.splice(index,1);entry.clean();reject(stopped());}};
      waiting.push(entry);signal?.addEventListener('abort',abort,{once:true});if(signal?.aborted)abort();
    });
    try {if(!current(owner,version)||signal?.aborted)throw stopped();return await work();}
    catch(error){if(!current(owner,version)||signal?.aborted)throw stopped();throw error;}
    finally {releaseRead();}
  }
  async function control(op,fields={}){
    if(!visible)throw stopped();if(transition)throw Error('The saved account operation is still finishing.');
    transition=true;const version=revision;
    try{
      const result=await invoke({op,...fields});
      if(version!==revision||!visible)throw stopped();
      if(result?.kind==='connected'){
        if(!handle.test(result.handle)||!/^[a-f0-9-]{32,36}$/i.test(result.user||''))throw Error('Invalid native account owner.');
        session=Object.freeze({handle:result.handle,user:result.user});cancelQueued();notify();
      }else if(result?.kind==='empty'){session=null;cancelQueued();notify();}
      return result;
    }finally{transition=false;}
  }
  async function request(path,method='GET',body,signal){
    if(signal?.aborted)throw stopped();const owner=session,version=revision;
    if(!owner||!visible)throw Error('Connect this TV to your library first.');
    const admitted={op:'request',handle:owner.handle,method,...route(path),body:body??null};
    const value=await read(owner,version,signal,()=>invoke(admitted,signal));
    if(!current(owner,version)||signal?.aborted)throw stopped();return value;
  }
  async function scoped(op,fields={}){
    const owner=session,version=revision;if(!owner||!visible)throw stopped();
    const work=()=>invoke({op,handle:owner.handle,...fields});
    let result;try{result=await (op==='stopMedia'?work():read(owner,version,undefined,work));}
    catch(error){if(op!=='stopMedia'&&!current(owner,version))throw stopped();throw error;}
    if(!current(owner,version))throw stopped();return result;
  }
  async function suspend(){
    revision++;visible=false;session=null;cancelQueued();notify();cancel();
    await invoke({op:'suspend'});
  }
  async function logout(){
    const owner=session;revision++;session=null;cancelQueued();notify();cancel();
    if(owner)await invoke({op:'logout',handle:owner.handle});
    else await invoke({op:'discard'});
  }
  return {
    get session(){return session;},get busy(){return transition;},
    subscribe(fn){listeners.add(fn);fn(session);return()=>listeners.delete(fn);},
    begin(code){if(typeof code!=='string'||code.length>3072)throw Error('Enter the complete Bluefin connection code.');return control('begin',{code:code.trim()});},
    resume(){visible=true;return control('resume');},proceed(){return control('proceed');},
    async libraries(){
      const result=await control('libraries');
      if(!result||!Array.isArray(result.libraries)||result.libraries.length>33||
        result.libraries.some(source=>!source||!/^[a-f0-9]{64}$/.test(source.id)||typeof source.label!=='string'||!source.label.trim()||source.label.length>160||typeof source.current!=='boolean')||
        new Set(result.libraries.map(source=>source.id)).size!==result.libraries.length||
        result.progress!==undefined&&(typeof result.progress!=='string'||result.progress.length>240))throw Error('The saved library list could not be verified.');
      return result;
    },
    openLibrary(id){
      if(typeof id!=='string'||!/^[a-f0-9]{64}$/.test(id))throw Error('Invalid saved library source.');
      if(!visible)throw stopped();if(transition)throw Error('The saved account operation is still finishing.');
      revision++;session=null;cancelQueued();notify();cancel();
      return control('openLibrary',{id});
    },
    requestAccess(){return control('requestAccess');},approvalStatus(){return control('approvalStatus');},
    async discard(){revision++;session=null;cancelQueued();notify();cancel();return invoke({op:'discard'});},
    qr(code){return invoke({op:'qr',code});},
    async lyrics(item,signal,source){
      const id=String(item).replace(/-/g,'');
      if(!/^[a-f0-9]{32}$/i.test(id))throw Error('Invalid song.');
      if(/^[a-f0-9-]{32,36}$/i.test(source||'')){
        try{
          const prepared=singLines(await request('/Bluefin/Karaoke/'+id+'?mediaSourceId='+encodeURIComponent(source),'GET',undefined,signal),id,source);
          if(prepared)return prepared;
        }catch(error){if(error.name==='AbortError')throw error;}
      }
      return lyricLines(await request('/Audio/'+id+'/Lyrics','GET',undefined,signal));
    },
    request,artwork(item,backdrop=false){return scoped('artwork',{item,backdrop});},
    media(path,kind){if(!['audio','video'].includes(kind))throw Error('Invalid TV media kind.');const value=route(path);if(value.query.length)throw Error('Invalid TV media route.');return scoped('media',{path:value.path,kind});},
    stopMedia(){return session?scoped('stopMedia'):Promise.resolve();},
    nas(command,signal){return request('/Bluefin/Connect/Devices','POST',command,signal);},
    suspend,logout,
  };
}
function nativePort(port){
  if(typeof port?.invoke!=='function')throw Error('The Vega native account port is unavailable.');
  async function call(action,input){
    const text=await port.invoke(action,JSON.stringify(input));
    if(typeof text!=='string'||text.length>16*1024*1024)throw Error('Invalid native account reply.');
    const reply=JSON.parse(text);if(reply?.ok!==true)throw Error(reply?.error||'The native account request failed.');return reply.value;
  }
  return {async invoke(command,signal){
    if(signal?.aborted)throw stopped();
    let value=await call('account',command),job=value.job,aborted=false;
    const abort=()=>{aborted=true;if(job)void call('accountCancel',{job}).catch(()=>{});};
    signal?.addEventListener('abort',abort,{once:true});if(signal?.aborted)abort();
    const deadline=Date.now()+120000;
    try{
      while(!value.done){
        if(!Number.isSafeInteger(job)||job<1)throw Error('Invalid native account job.');
        if(aborted)throw stopped();if(Date.now()>deadline){abort();throw Error('The account request is still finishing. Resume its saved operation.');}
        await new Promise(resolve=>setTimeout(resolve,100));value=await call('accountPoll',{job});
      }
      if(aborted||signal?.aborted)throw stopped();if(value.error)throw Error(value.error);return value.value;
    }finally{signal?.removeEventListener('abort',abort);}
  }};
}
// Only select the handler here. The native Connect owner normalizes and verifies the invitation.
function isDeviceCode(value){
  return typeof value==='string'&&value.length<=32&&/^[0-9A-TV-Z]{8}$/i.test(value.replace(/[-\t\n\r\f ]/g,''));
}
const api={create,nativePort,route,lyricLines,lyricFrame,singLines,isDeviceCode};
if(typeof module==='object'&&module.exports)module.exports=api;else root.BluefinTVAccount=api;
})(globalThis);
