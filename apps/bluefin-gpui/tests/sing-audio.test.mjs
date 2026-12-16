import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { runInNewContext } from 'node:vm';

const script = await readFile(new URL('../sing-audio.js', import.meta.url), 'utf8');

function setup(getUserMedia) {
  const window = new EventTarget(), document = new EventTarget(), devices = new EventTarget();
  const video = Object.assign(new EventTarget(), {
    paused: false, readyState: 3, __bluefinOutputOwner: {},
    currentSrc: 'https://bluefin.test/player/bluefin-media/abc/0'
  });
  const context = { count: 0, gains: [], captures: 0 };
  const node = () => ({connect(target) { this.target = target; }, disconnect() { this.target = null; }});
  class AudioContext {
    state = 'running';
    destination = {};
    createGain() {
      const gain = {setTargetAtTime(value) { this.value = value; }};
      context.gains.push(gain);
      return {...node(), gain};
    }
    createChannelSplitter() { return node(); }
    createChannelMerger() { return node(); }
    createMediaElementSource() {
      context.count++;
      context.output = this.destination;
      return context.input = node();
    }
    createMediaStreamSource() { context.captures++; return node(); }
    async resume() {}
    async close() {}
  }
  devices.getUserMedia = getUserMedia;
  const api = runInNewContext(script.replaceAll('export ', '') +
    '\n;({mic_start, mic_stop, mic_state, can_reduce, reduce})', {
      document, navigator: {mediaDevices: devices}, location: {origin: 'https://bluefin.test'},
      AudioContext, addEventListener: window.addEventListener.bind(window),
    });
  return { api, video, context, devices };
}

test('center attenuation preserves the side signal, reuses one source and resets to bypass', () => {
  const {api, video, context} = setup();
  assert.equal(api.reduce(video, .5), true);
  assert.deepEqual(context.gains.map(g => g.value), [.75, -.25, -.25, .75]);
  assert.equal(api.reduce(video, 1), true);
  assert.deepEqual(context.gains.map(g => g.value), [.5, -.5, -.5, .5]);
  assert.equal(context.count, 1);
  video.dispatchEvent(new Event('emptied'));
  assert.equal(context.input.target, context.output);
  assert.equal(api.reduce(video, NaN), false);
  video.currentSrc = 'https://another.test/bluefin-media/abc/0';
  assert.equal(api.reduce(video, 1), false);
  assert.equal(context.input.target, context.output);
});

test('a permission result arriving after pause immediately releases the mic', async () => {
  let finish;
  const {api, video, context} = setup(() => new Promise(resolve => { finish = resolve; }));
  const started = api.mic_start(video);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(api.mic_state(), 1);
  video.dispatchEvent(new Event('pause'));
  let stopped = 0;
  finish({getTracks: () => [{stop: () => ++stopped}]});
  await started;
  assert.equal(stopped, 1);
  assert.equal(context.captures, 0);
  assert.equal(api.mic_state(), 0);
});

test('route changes stop monitoring and no microphone starts for paused media', async () => {
  let stopped = 0;
  const input = Object.assign(new EventTarget(), {stop: () => ++stopped});
  const {api, devices, video, context} = setup(async () => ({
    getTracks: () => [input], getAudioTracks: () => [input],
  }));
  await api.mic_start(video);
  assert.equal(api.mic_state(), 2);
  devices.dispatchEvent(new Event('devicechange'));
  assert.equal(stopped, 1);
  assert.equal(api.mic_state(), 0);
  video.paused = true;
  await api.mic_start(video);
  assert.equal(context.captures, 1);
});
