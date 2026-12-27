// Only language preferences live in the unlocked profile. A stream index is
// meaningful for one playback session, never for another episode or edition.
const key = 'bluefin.gpui.video.v1'
const languages = [
  ['en','eng','English'],['ja','jpn','Japanese'],['es','spa','Spanish'],['fr','fra fre','French'],
  ['de','deu ger','German'],['it','ita','Italian'],['pt','por','Portuguese'],['ko','kor','Korean'],
  ['zh','zho chi cmn','Chinese'],['yue','yue','Cantonese'],['ar','ara','Arabic'],['hi','hin','Hindi'],
  ['bn','ben','Bengali'],['cs','ces cze','Czech'],['da','dan','Danish'],['nl','nld dut','Dutch'],
  ['fi','fin','Finnish'],['el','ell gre','Greek'],['he','heb','Hebrew'],['hu','hun','Hungarian'],
  ['id','ind','Indonesian'],['ms','msa may','Malay'],['no','nor nob nno nb nn','Norwegian'],
  ['pl','pol','Polish'],['ro','ron rum','Romanian'],['ru','rus','Russian'],['sv','swe','Swedish'],
  ['ta','tam','Tamil'],['te','tel','Telugu'],['th','tha','Thai'],['tr','tur','Turkish'],
  ['uk','ukr','Ukrainian'],['vi','vie','Vietnamese']
].sort((a,b)=>a[2].localeCompare(b[2],'en'))
function language(tag) {
  const code = String(tag||'').toLowerCase().trim().split(/[-_]/)[0]
  return languages.find(([id,aliases,name])=>id===code || aliases.split(' ').includes(code) || name.toLowerCase()===code)?.[0] || ''
}
function preferences() {
  let value,legacy
  try {
    value = JSON.parse(globalThis.bluefinPreferences?.getItem(key) || '{}')
    legacy = globalThis.bluefinPreferences?.getItem('bluefin.gpui.captions.v1')
  } catch {}
  const preferred = language(globalThis.navigator?.language) || 'en'
  return {
    audio:value?.audio==='default'?'default':language(value?.audio)||preferred,
    text:language(value?.text)||preferred,
    mode:['on','off','auto'].includes(value?.mode)?value.mode:legacy==='on'||legacy==='off'?legacy:'auto'
  }
}
function spoken(t) {
  const code = language(t.Language)
  if (code) return code
  const words = (t.DisplayTitle || '').toLowerCase().split(/[^a-z]+/)
  return languages.find(([, ,name])=>words.includes(name.toLowerCase()))?.[0] || ''
}
const described = t=>/commentary|audio description|descriptive audio/i.test(t.DisplayTitle)
const signs = t=>t.IsForced || /\b(forced|signs|songs only)\b/i.test(t.DisplayTitle)
const stream = (t,kind)=>t.Type===kind && Number.isInteger(t.Index) && t.Index>=0 && t.Index<=1024
export function chooseTracks(tracks,pref=preferences()) {
  const audio = tracks.filter(t=>stream(t,'Audio'))
  const target = audio.find(t=>spoken(t)===pref.audio && !described(t))
  const original = pref.audio!=='default' && audio.find(t=>t.IsOriginal && !described(t))
  const selected = target || original || audio.find(t=>t.IsDefault && !described(t)) || audio.find(t=>!described(t)) || audio[0]
  const wants = pref.mode==='on' || pref.mode==='auto' && selected && spoken(selected) && spoken(selected)!==pref.text
  const subtitles = tracks.filter(t=>stream(t,'Subtitle') && spoken(t)===pref.text && !described(t))
  const sub = wants ? subtitles.find(t=>!signs(t)) : pref.mode==='auto' && subtitles.find(t=>t.IsForced)
  return {audio:selected?.Index ?? null,subtitle:sub?.Index ?? -1}
}
// Pass only stream descriptors across this boundary. Playback leases, URLs
// and account credentials stay in the library transport.
export function trackPreferences() { return JSON.stringify(preferences()) }
export function preferredStreams(raw) {
  const {tracks,audio,subtitle,direct} = JSON.parse(raw)
  const pref = preferences()
  const next = chooseTracks(tracks,pref)
  const selected = tracks.find(t=>t.Type==='Audio' && t.Index===next.audio)
  if (pref.mode==='auto' && selected && !spoken(selected) && tracks.some(t=>
    t.Type==='Subtitle' && t.Index===subtitle && spoken(t)===pref.text && !described(t))) {
    next.subtitle = subtitle
  }
  const current = direct ? tracks.find(t=>t.Type==='Audio' && t.IsDefault)?.Index ??
    tracks.find(t=>t.Type==='Audio')?.Index : audio
  const audioChange = next.audio!=null && current!==next.audio && tracks.filter(t=>t.Type==='Audio').length>1
  const subtitleChange = direct ? next.subtitle>=0 : next.subtitle!==(subtitle??-1)
  return audioChange || subtitleChange ? JSON.stringify(next) : ''
}
const state = new WeakMap()
function localTracks(v) {
  const hls = v.__bluefinHls
  const audio = Array.from(hls?.audioTracks?.length?hls.audioTracks:v.audioTracks||[])
  const text = Array.from(v.textTracks||[]).filter(t=>['subtitles','captions'].includes(t.kind))
  const usesHls = !!hls?.audioTracks?.length
  const tracks = [...audio,...text].map((t,i)=>({
    Type:i<audio.length?'Audio':'Subtitle',Index:i,
    Language:t.lang||t.language,DisplayTitle:t.name||t.label,IsForced:t.forced,
    IsDefault:usesHls?i===hls.audioTrack:t.enabled
  }))
  const active = usesHls?hls.audioTrack:audio.findIndex(t=>t.enabled)
  return {tracks,audio:active<0?null:active,subtitle:tracks.find(t=>t.Type==='Subtitle' && text[t.Index-audio.length].mode==='showing')?.Index??-1,
    apply(choice){
      if (choice.audio!=null && audio[choice.audio]) {
        if (usesHls) { if (hls.audioTrack!==choice.audio) hls.audioTrack=choice.audio }
        else audio.forEach((t,i)=>{if (t.enabled!==(i===choice.audio)) t.enabled=i===choice.audio})
      }
      v.setAttribute('data-cc-choice',choice.subtitle>=0?'on':'off')
      text.forEach((t,i)=>{
        const mode=i+audio.length===choice.subtitle?'showing':'disabled'
        if (t.mode!==mode) t.mode=mode
      })
    }}
}
export function watchVideo(video,signal) {
  const entry = {manual:false}
  state.set(video,entry)
  function apply() {
    if (entry.manual || signal.aborted) return
    const list=localTracks(video)
    if (list.tracks.length) list.apply(chooseTracks(list.tracks))
  }
  for (const event of ['loadedmetadata','bluefin-audio-ready']) video.addEventListener(event,apply,{signal})
  for (const list of [video.audioTracks,video.textTracks]) {
    list?.addEventListener('addtrack',apply,{signal})
    list?.addEventListener('removetrack',apply,{signal})
  }
  signal.addEventListener('abort',()=>{entry.dialog?.close();state.delete(video)},{once:true})
  apply()
}
function label(t) {
  const name=languages.find(([code])=>code===spoken(t))?.[2]
  const title=t.DisplayTitle?.trim() || ''
  const parts=[]
  if (name && !title.toLowerCase().includes(name.toLowerCase())) parts.push(name)
  if (title) parts.push(title)
  if (!parts.length) parts.push(t.Language && t.Language!=='und'?t.Language:'Track '+(t.Index+1))
  if (t.Codec && !title.toLowerCase().includes(t.Codec.toLowerCase())) parts.push(t.Codec.toUpperCase())
  return parts.join(' · ')
}
export function videoSettings(video,library) {
  if (document.querySelector('#video-settings')) return Promise.resolve('')
  const dialog=document.createElement('dialog')
  dialog.id='video-settings'
  dialog.setAttribute('aria-labelledby','video-title')
  dialog.innerHTML='<header><h2 id="video-title"></h2><button type="button">Done</button></header><section></section><p role="status"></p>'
  const body=dialog.querySelector('section'),note=dialog.querySelector('p'),done=dialog.querySelector('button')
  dialog.querySelector('h2').textContent=video?'Audio & subtitles':'Video settings'
  const entry=state.get(video)
  if (entry) entry.dialog=dialog
  function field(title,rows,value) {
    const label=document.createElement('label')
    label.textContent=title
    const select=document.createElement('select')
    select.setAttribute('aria-label',title)
    for (const [id,text] of rows) select.add(new Option(text,id))
    select.value=String(value)
    if (select.selectedIndex===-1) select.selectedIndex=0
    label.append(select)
    body.append(label)
    return select
  }
  return new Promise(resolve=>{
    let result=''
    dialog.onclose=()=>{if(entry)entry.dialog=null;dialog.remove();resolve(result)}
    dialog.onkeydown=e=>e.stopPropagation()
    let save
    if (video) {
      const source=library?JSON.parse(library):localTracks(video)
      const options=kind=>source.tracks.filter(t=>stream(t,kind)).map(t=>[t.Index,label(t)])
      const audio=options('Audio'),text=options('Subtitle')
      const a=field('Audio track',audio.length?audio:[['','Default audio']],source.audio)
      a.disabled=audio.length<2
      const s=field('Subtitles & closed captions',[[-1,'Off'],...text],source.subtitle)
      s.disabled=!text.length
      note.textContent=!text.length?'No selectable subtitles or captions for this video.':'Changes apply to this video only.'
      if (!audio.length && !text.length) note.textContent='This player reports no alternate tracks for this video.'
      const initial=[a.value,s.value]
      save=()=>{
        if (a.value===initial[0] && s.value===initial[1]) return
        const choice={audio:a.value===''?null:Number(a.value),subtitle:Number(s.value)}
        if (library) result=JSON.stringify([choice.audio,choice.subtitle])
        else {
          if (entry) entry.manual=true
          source.apply(choice)
        }
      }
    } else {
      const pref=preferences(),options=languages.map(([id,,name])=>[id,name])
      const a=field('Preferred audio',[['default','Source default'],...options],pref.audio)
      const s=field('Subtitles & closed captions',[['auto','Automatic'],['on','On'],['off','Off']],pref.mode)
      const t=field('Subtitle language',options,pref.text)
      const update=()=>{
        t.disabled=s.value==='off'
        note.textContent=s.value==='auto'?'Show subtitles when the audio is in another language.':s.value==='on'?'Show subtitles whenever the selected language is available.':'Subtitles and captions will stay off.'
      }
      s.onchange=update
      update()
      save=()=>globalThis.bluefinPreferences.setItem(key,JSON.stringify({audio:a.value,mode:s.value,text:t.value}))
    }
    done.onclick=()=>{
      try {save();dialog.close()}
      catch {note.textContent='Couldn’t apply these settings. Try again.'}
    }
    document.body.append(dialog)
    dialog.showModal()
  })
}
