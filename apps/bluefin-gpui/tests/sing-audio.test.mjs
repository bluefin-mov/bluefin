import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { runInNewContext } from 'node:vm';

const script = await readFile(new URL('../sing-audio.js', import.meta.url), 'utf8');

const flush = () => new Promise(resolve => setImmediate(resolve));

function setup(getUserMedia, load = async () => {}, state = 'running') {
  const window = new EventTarget(), document = new EventTarget(), devices = new EventTarget();
  const video = Object.assign(new EventTarget(), {
    paused: false, readyState: 3, __bluefinOutputOwner: {},
    currentSrc: 'https://bluefin.test/player/bluefin-media/' + 'a'.repeat(32) + '/0'
  });
  const context = { count: 0, captures: 0 };
  class Node {
    targets = new Set();
    connect(target) { this.targets.add(target); }
    disconnect(target) {
      if (target) this.targets.delete(target);
      else this.targets.clear();
    }
  }
  class AudioContext extends EventTarget {
    state = state;
    destination = {};
    currentTime = 0;
    get audioWorklet() { return {addModule: load}; }
    createGain() { context.audioContext=this;const node=Object.assign(new Node(), {gain: {}});context.lastGain=node;return node; }
    createMediaElementSource() {
      context.count++;
      context.output = this.destination;
      return context.input = new Node();
    }
    createMediaStreamSource() { context.captures++; return new Node(); }
    async resume() {}
    async close() { this.state = 'closed'; }
  }
  let Processor;
  class AudioWorkletNode extends Node {
    port = { close() {}, postMessage: () => this.port.onmessage() };
    parameters = new Map([['amount', {setTargetAtTime: value => { this.amount = value; }}]]);
    constructor(ctx, name, options) {
      super();
      assert.equal(name, 'bluefin-center');
      assert.equal(options.outputChannelCount[0], 1);
      assert.equal(options.channelCountMode, 'max');
      context.node = this;
      this.processor = new Processor();
      this.processor.port = this.port;
    }
    render(input) {
      const correction = new Float32Array(input[0].length);
      this.processor.process([input], [[correction]], {amount: [this.amount]});
      return input.map(channel => channel.map((value, i) => value + correction[i]));
    }
  }
  devices.getUserMedia = getUserMedia;
  const api = runInNewContext(script.replaceAll('export ', '').replace('import.meta.url', '"sing-audio.js"') +
    '\n;({mic_start, mic_stop, mic_state, mic_level, mic_set_level, can_reduce, failed_center, reduce})', {
      document, navigator: {mediaDevices: devices}, location: {origin: 'https://bluefin.test'}, URL,
      AudioContext, AudioWorkletNode, AudioWorkletProcessor: class {},
      registerProcessor: (_, type) => { Processor = type; },
      addEventListener: window.addEventListener.bind(window),
    });
  return { api, video, context, devices };
}

test('the render processor lowers a centered 440 Hz tone and keeps 220 Hz stereo backing', async () => {
  const {api, video, context} = setup();
  const tone = hz => Float32Array.from({length: 16000}, (_, i) => .25 * Math.sin(2 * Math.PI * hz * i / 16000));
  const center = tone(440), side = tone(220);
  const input = [1, -1].map(sign => center.map((c, i) => c + sign * side[i]));
  for (const strength of [.45, .9, 1]) {
    assert.equal(api.reduce(video, strength), true);
    await flush();
    assert.ok(context.input.targets.has(context.output));
    assert.ok(context.input.targets.has(context.node) && context.node.targets.has(context.output));
    const [left, right] = context.node.render(input);
    const remaining = 1 - Math.min(strength, .9);
    for (let i = 0; i < left.length; i++) {
      assert.ok(Math.abs((left[i] + right[i]) / 2 - remaining * center[i]) < 1e-6);
      assert.ok(Math.abs((left[i] - right[i]) / 2 - side[i]) < 1e-6);
    }
  }
  assert.equal(context.count, 1);
  video.dispatchEvent(new Event('emptied'));
  assert.deepEqual([...context.input.targets], [context.output]);
  assert.equal(api.reduce(video, NaN), false);
  video.currentSrc = 'https://another.test/bluefin-media/abc/0';
  assert.equal(api.reduce(video, 1), false);
});

test('local object URLs allow stereo processing and mono or surround always passes through', async () => {
  for (const channels of [1, 2, 6]) {
    const {api, video, context} = setup();
    delete video.__bluefinOutputOwner;
    video.currentSrc = 'blob:https://bluefin.test/id';
    assert.equal(api.can_reduce(video), false);
    assert.equal(api.reduce(video, 1, true), true);
    await flush();
    const input = Array.from({length: channels}, () => new Float32Array([.5, -.5]));
    context.node.render([new Float32Array(128)]);
    assert.equal(api.failed_center(video), false);
    const output = context.node.render(input);
    if (channels === 2) {
      assert.ok(Math.abs(output[0][0] - .05) < 1e-6);
      assert.equal(api.failed_center(video), false);
      assert.equal(api.reduce(video, 0, true), true);
    } else {
      assert.deepEqual(output, input);
      assert.equal(api.failed_center(video), true);
      assert.equal(api.can_reduce(video, true), false);
    }
    assert.deepEqual([...context.input.targets], [context.output]);
  }
});

test('never bind a network, video, remote or unowned source to Web Audio', () => {
  for (const override of [
    {currentSrc: 'https://bluefin.test/track.mp3?x=/bluefin-media/' + 'a'.repeat(32) + '/0'},
    {currentSrc: 'blob:https://elsewhere.test/id', __bluefinOutputOwner: null},
    {__bluefinOutputOwner: null}, {videoWidth: 1920}, {remote: {state: 'connected'}}, {readyState: 1}
  ]) {
    const {api, video, context} = setup();
    Object.assign(video, override);
    assert.equal(api.reduce(video, .5), false);
    assert.equal(api.reduce(video, .5, true), false);
    assert.equal(context.count, 0);
  }
});

test('a suspended audio context never captures playback', () => {
  const {api, video, context} = setup(null, undefined, 'suspended');
  assert.equal(api.reduce(video, .9), false);
  assert.equal(context.count, 0);
});

test('a new library owner cannot inherit a correction or a late processor error', async () => {
  const {api, video, context} = setup();
  api.reduce(video, .9);
  await flush();
  const previous = context.node;
  video.__bluefinOutputOwner = {};
  assert.equal(api.can_reduce(video), true);
  assert.deepEqual([...context.input.targets], [context.output]);
  api.reduce(video, .3);
  await flush();
  previous.onprocessorerror();
  assert.ok(context.input.targets.has(context.node));
  assert.equal(api.failed_center(video), false);
  assert.equal(context.count, 1);
});

test('slow setup cannot capture a new owner or restart after Original', async () => {
  for (const cancel of [
    (api, video) => api.reduce(video, 0),
    (_, video) => { video.__bluefinOutputOwner = {}; },
    (_, video) => { video.dispatchEvent(new Event('emptied')); }
  ]) {
    let ready;
    const {api, video, context} = setup(null, () => new Promise(resolve => { ready = resolve; }));
    assert.equal(api.reduce(video, .9), true);
    cancel(api, video);
    ready();
    await flush();
    assert.equal(context.count, 0);
  }
});

test('a failed module never binds the element and a failed processor leaves the original connected', async () => {
  const failed = setup(null, async () => { throw Error('unavailable'); });
  failed.api.reduce(failed.video, .8);
  await flush();
  assert.equal(failed.context.count, 0);
  assert.equal(failed.api.failed_center(failed.video), true);
  const {api, video, context} = setup();
  api.reduce(video, .8);
  await flush();
  context.node.onprocessorerror();
  assert.deepEqual([...context.input.targets], [context.output]);
  assert.equal(api.failed_center(video), true);
  video.dispatchEvent(new Event('emptied'));
  assert.equal(api.failed_center(video), false);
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

test('microphone volume is bounded and zero mutes only the monitor', async () => {
  const input=Object.assign(new EventTarget(),{stop(){}});
  const {api,video,context}=setup(async()=>({getTracks:()=>[input],getAudioTracks:()=>[input]}));
  assert.equal(api.mic_level(),12);
  for(const invalid of [NaN,Infinity,-1,101])assert.equal(api.mic_set_level(invalid),false);
  assert.equal(api.mic_set_level(37),true);await api.mic_start(video);
  assert.equal(context.lastGain.gain.value,.37);assert.equal(api.mic_state(),2);
  api.mic_set_level(0);assert.equal(context.lastGain.gain.value,0);
  assert.equal(context.count,0,'monitor must not intercept the original playback audio');
  api.mic_stop();assert.equal(api.mic_state(),0);
});
test('permission result for a retired player owner stops capture before connecting', async () => {
  let finish,stopped=0;const input=Object.assign(new EventTarget(),{stop(){stopped++}});
  const {api,video,context}=setup(()=>new Promise(resolve=>finish=resolve));
  const pending=api.mic_start(video);await flush();assert.equal(api.mic_state(),1);
  video.__bluefinOutputOwner={};finish({getTracks:()=>[input],getAudioTracks:()=>[input]});
  await pending;assert.equal(stopped,1);assert.equal(context.captures,0);assert.equal(api.mic_state(),0);
});
test('suspended output is reported as a microphone failure before capture', async () => {
  const {api,video,context}=setup(async()=>{throw Error('must not capture')},async()=>{},'suspended');
  await api.mic_start(video);assert.equal(api.mic_state(),-1);assert.equal(context.captures,0);
});

test('an interrupted monitor context releases capture and reports failure', async()=>{
  let stopped=0;const input=Object.assign(new EventTarget(),{stop(){stopped++}});
  const {api,video,context}=setup(async()=>({getTracks:()=>[input],getAudioTracks:()=>[input]}));
  await api.mic_start(video);assert.equal(api.mic_state(),2);
  context.audioContext.state='suspended';context.audioContext.dispatchEvent(new Event('statechange'));
  assert.equal(api.mic_state(),-1);assert.equal(stopped,1);
});
