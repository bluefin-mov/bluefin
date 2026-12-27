// GPUI Web Audio. No recording, storage or transfer of media samples.
// This same module is also loaded in the audio rendering thread.
if (typeof AudioWorkletProcessor !== 'undefined') {
  registerProcessor('bluefin-center', class extends AudioWorkletProcessor {
    static get parameterDescriptors() {
      return [{name: 'amount', defaultValue: 0, minValue: 0, maxValue: .9}];
    }
    process([input], [[correction]], {amount}) {
      // Only add a correction to the permanently connected original audio.
      // A paused decoder can initially expose one silent placeholder channel.
      if (input.length !== 2) {
        if (!this.reported && input.some(channel => channel.some(sample => sample !== 0))) {
          this.reported = true;
          this.port.postMessage('unsupported');
        }
        return true;
      }
      const [left, right] = input;
      for (let i = 0; i < correction.length; i++) {
        correction[i] = -.5 * (left[i] + right[i]) * (amount.length === 1 ? amount[0] : amount[i]);
      }
      return true;
    }
  });
}

const Context = globalThis.AudioContext || globalThis.webkitAudioContext;
const matrices = new WeakMap();

// Never bind a cross-origin public stream to a MediaElementAudioSourceNode.
// Browsers permanently silence such sources, even after a node is disconnected.
function allowed(video, local) {
  if (!Context || !globalThis.AudioWorkletNode || !('audioWorklet' in Context.prototype) ||
      video.readyState < 2 || video.error || video.ended || video.videoWidth ||
      video.remote?.state === 'connected' || video.webkitCurrentPlaybackTargetIsWireless) return false;
  const src = video.currentSrc;
  if (local) return !video.__bluefinOutputOwner && src.startsWith('blob:' + location.origin + '/');
  return !!video.__bluefinOutputOwner && src.startsWith(location.origin + '/') &&
    /\/bluefin-media\/[a-f0-9]{32}\/0$/.test(new URL(src).pathname);
}

function bypass(matrix) {
  matrix.amount = 0;
  const node = matrix.node;
  if (node) {
    matrix.node = null;
    node.disconnect();
    matrix.source.disconnect(node);
    node.port.close();
  }
}

function current(video, matrix) {
  return matrix.owner === video.__bluefinOutputOwner && matrix.src === video.currentSrc;
}

export function failed_center(video) {
  return matrices.get(video)?.failed === true;
}
export function can_reduce(video, local = false) {
  const matrix = matrices.get(video);
  if (matrix && !current(video, matrix)) {
    bypass(matrix);
    matrix.failed = false;
    matrix.owner = video.__bluefinOutputOwner;
    matrix.src = video.currentSrc;
  }
  return !matrix?.failed && allowed(video, local);
}

async function attach(video, matrix, local) {
  try {
    await matrix.ready;
    if (!matrix.amount || matrix.node || matrix.failed || !current(video, matrix)) return;
    const {context} = matrix;
    if (!allowed(video, local) || context.state !== 'running') throw Error('Audio is unavailable');
    const node = new AudioWorkletNode(context, 'bluefin-center', {
      channelCountMode: 'max', outputChannelCount: [1],
    });
    const unavailable = () => {
      if (matrix.node !== node) return;
      bypass(matrix);
      matrix.failed = true;
    };
    node.onprocessorerror = unavailable;
    node.port.onmessage = unavailable;
    node.parameters.get('amount').setTargetAtTime(matrix.amount, context.currentTime, .015);
    // The dry connection survives bypass, processor failure and channel-count changes.
    if (!matrix.source) {
      matrix.source = context.createMediaElementSource(video);
      matrix.source.connect(context.destination);
    }
    matrix.source.connect(node);
    matrix.node = node;
    node.connect(context.destination);
  } catch {
    if (!matrix.amount || !current(video, matrix)) return;
    bypass(matrix);
    matrix.failed = true;
  }
}

export function reduce(video, amount, local = false) {
  if (!Number.isFinite(amount) || amount < 0 || amount > 1) return false;
  let matrix = matrices.get(video);
  if (!amount) {
    if (matrix) bypass(matrix);
    return true;
  }
  if (!can_reduce(video, local)) return false;
  try {
    if (!matrix) {
      const context = new Context({latencyHint: 'interactive'});
      if (context.state !== 'running') { context.close().catch(() => {}); return false; }
      matrix = {context, ready: context.audioWorklet.addModule(import.meta.url)};
      matrices.set(video, matrix);
      video.addEventListener('emptied', () => {
        bypass(matrix);
        matrix.failed = false;
        // Each picked file owns a disposable element. The library instead
        // reuses one element, which can only be connected to one context.
        if (local && !video.hasAttribute('src')) context.close().catch(() => {});
      });
      video.addEventListener('play', () => context.resume().catch(() => {}));
    }
    matrix.amount = Math.min(.9, amount);
    matrix.src = video.currentSrc;
    matrix.owner = video.__bluefinOutputOwner;
    if (matrix.node) {
      matrix.node.parameters.get('amount').setTargetAtTime(matrix.amount, matrix.context.currentTime, .015);
    } else {
      attach(video, matrix, local);
    }
    return true;
  } catch {
    if (matrix) bypass(matrix);
    return false;
  }
}

let mic = null;
let failed = false;
let micLevel = 12;
export function mic_level() { return micLevel; }
export function mic_set_level(level) {
  if (!Number.isFinite(level) || level < 0 || level > 100) return false;
  micLevel=level;
  if (mic?.gain) {
    const gain=mic.gain.gain;
    if (gain.setTargetAtTime) gain.setTargetAtTime(level/100,mic.context.currentTime,.025);
    else gain.value=level/100;
  }
  return true;
}
export function mic_supported() {
  return !!(Context && navigator.mediaDevices?.getUserMedia);
}
export function mic_state() { return mic ? (mic.source ? 2 : 1) : (failed ? -1 : 0); }
export function mic_stop() {
  const old = mic;
  mic = null;
  if (!old) return;
  old.video.removeEventListener('pause', old.stop);
  old.video.removeEventListener('emptied', old.stop);
  navigator.mediaDevices.removeEventListener?.('devicechange', old.stop);
  old.stream?.getTracks().forEach(t => t.stop());
  old.source?.disconnect();
  old.gain?.disconnect();
  old.context?.close().catch(() => {});
}
export async function mic_start(video) {
  mic_stop();
  if (!mic_supported() || video.paused || document.hidden) return;
  failed = false;
  const owner = mic = {video,output:video.__bluefinOutputOwner,src:video.currentSrc};
  owner.stop = () => { if (mic === owner) mic_stop(); };
  video.addEventListener('pause', owner.stop);
  video.addEventListener('emptied', owner.stop);
  navigator.mediaDevices.addEventListener?.('devicechange', owner.stop);
  try {
    owner.context = new Context({latencyHint: 'interactive'});
    await owner.context.resume();
    if (mic !== owner) return;
    if (owner.context.state !== 'running') throw Error('Microphone output could not start');
    owner.context.addEventListener?.('statechange', () => {
      if (mic===owner && owner.context.state!=='running') {mic_stop();failed=true;}
    });
    const stream = await navigator.mediaDevices.getUserMedia({audio:{echoCancellation:true,autoGainControl:false},video:false});
    if (mic !== owner) { stream.getTracks().forEach(t => t.stop()); return; }
    owner.stream = stream;
    if (video.paused || document.hidden || video.__bluefinOutputOwner !== owner.output || video.currentSrc !== owner.src) { mic_stop(); return; }
    const input = stream.getAudioTracks()[0];
    if (!input || input.readyState === 'ended') throw Error('No input');
    input.addEventListener('ended', owner.stop, {once:true});
    owner.gain = owner.context.createGain();
    owner.gain.gain.value = micLevel/100;
    owner.source = owner.context.createMediaStreamSource(stream);
    owner.source.connect(owner.gain);
    owner.gain.connect(owner.context.destination);
  } catch (_) {
    if (mic === owner) { mic_stop(); failed = true; }
  }
}
if (typeof document !== 'undefined') {
  addEventListener('pagehide', mic_stop);
  addEventListener('blur', mic_stop);
  document.addEventListener('visibilitychange', () => { if (document.hidden) mic_stop(); });
}
