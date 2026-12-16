// Web Audio binding for the GPUI player. No network, recording or storage.
// Only the private, same-origin media worker may feed the stereo matrix.
// Routing a cross-origin public stream through Web Audio can silence it.
const Context = globalThis.AudioContext || globalThis.webkitAudioContext;
const matrices = new WeakMap();
export function can_reduce(video) {
  return !!(Context && video.__bluefinOutputOwner && video.readyState >= 2 &&
    video.currentSrc.startsWith(location.origin + '/') && video.currentSrc.includes('/bluefin-media/'));
}
export function reduce(video, amount) {
  if (!Number.isFinite(amount) || amount < 0 || amount > 1) return false;
  let matrix = matrices.get(video);
  if (!amount && !matrix) return true;
  if (amount && !can_reduce(video)) return false;
  try {
    if (!matrix) {
      const context = new Context({latencyHint: 'interactive'});
      // Avoid permanently rebinding the media element to a suspended context.
      if (context.state !== 'running') { context.close().catch(() => {}); return false; }
      const split = context.createChannelSplitter(2);
      const merge = context.createChannelMerger(2);
      const gains = [];
      for (let i = 0; i < 4; ++i) {
        const gain = context.createGain();
        gain.gain.value = i === 0 || i === 3 ? 1 : 0;
        split.connect(gain, i >> 1);
        gain.connect(merge, 0, i % 2);
        gains.push(gain.gain);
      }
      merge.connect(context.destination);
      // A media element can have only one source. Keep the bypass path
      // connected between songs and reset it on every change of ownership.
      const source = context.createMediaElementSource(video);
      source.connect(context.destination);
      matrix = { context, source, split, gains, enabled: false };
      matrices.set(video, matrix);
      video.addEventListener('emptied', () => reduce(video, 0));
      video.addEventListener('play', () => context.resume().catch(() => {}));
    }
    const {context, source, split, gains} = matrix;
    if (!!amount !== matrix.enabled) {
      source.disconnect();
      source.connect(amount ? split : context.destination);
      matrix.enabled = !!amount;
    }
    // Same mid/side attenuation as the native mpv filter.
    const cross = amount / 2;
    gains.forEach((g, i) => g.setTargetAtTime(i === 0 || i === 3 ? 1 - cross : -cross, context.currentTime, .015));
    return true;
  } catch (_) { return false; }
}

let mic = null;
let failed = false;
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
  const owner = mic = {video};
  owner.stop = () => { if (mic === owner) mic_stop(); };
  video.addEventListener('pause', owner.stop);
  video.addEventListener('emptied', owner.stop);
  navigator.mediaDevices.addEventListener?.('devicechange', owner.stop);
  try {
    owner.context = new Context({latencyHint: 'interactive'});
    await owner.context.resume();
    if (mic !== owner) return;
    const stream = await navigator.mediaDevices.getUserMedia({audio:{echoCancellation:true,autoGainControl:false},video:false});
    if (mic !== owner) { stream.getTracks().forEach(t => t.stop()); return; }
    owner.stream = stream;
    if (video.paused || document.hidden) { mic_stop(); return; }
    const input = stream.getAudioTracks()[0];
    if (!input || input.readyState === 'ended') throw Error('No input');
    input.addEventListener('ended', owner.stop, {once:true});
    owner.gain = owner.context.createGain();
    owner.gain.gain.value = .12;
    owner.source = owner.context.createMediaStreamSource(stream);
    owner.source.connect(owner.gain);
    owner.gain.connect(owner.context.destination);
  } catch (_) {
    if (mic === owner) { mic_stop(); failed = true; }
  }
}
addEventListener('pagehide', mic_stop);
addEventListener('blur', mic_stop);
document.addEventListener('visibilitychange', () => { if (document.hidden) mic_stop(); });
