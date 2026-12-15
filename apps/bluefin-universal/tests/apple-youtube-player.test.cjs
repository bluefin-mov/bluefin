'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const swift = fs.readFileSync(path.resolve(__dirname,
  '../../bluefin-apple/Sources/YouTubeVideo.swift'), 'utf8');
const inlineScripts = [...swift.matchAll(/<script>([\s\S]*?)<\/script>/g)];
assert.equal(inlineScripts.length, 1, 'The installed Apple player script must be present once.');
const template = inlineScripts[0][1];
const interpolation = '\\' + '(admittedIDs)';
assert.equal(template.split(interpolation).length, 2,
  'Use the production admitted-video interpolation exactly once.');
const admitted = ['aqz-KE-bpKQ', 'YE7VzlLtp-4'];
const source = template.replace(interpolation, admitted.map(value => JSON.stringify(value)).join(','));
assert.ok(!source.includes('\\' + '('), 'No Swift interpolation may remain in the executable script.');

function player(initial = 'https://www.youtube.com/watch?v=' + admitted[0], options = {}) {
  let current = initial;
  let callbacks;
  const timers = [];
  let clock = 0;
  const reports = [];
  const calls = { stop: 0, destroy: 0, pause: 0, play: 0, clear: 0, constructed: 0 };
  const target = {
    getVideoUrl() {
      if (current instanceof Error) throw current;
      return current;
    },
    stopVideo() { calls.stop++; if (options.stopThrows) throw new Error('stop failed'); },
    destroy() { calls.destroy++; if (options.destroyThrows) throw new Error('destroy failed'); },
    pauseVideo() { calls.pause++; },
    playVideo() { calls.play++; },
  };
  const window = { webkit: { messageHandlers: {
    bluefinYouTube: { postMessage(message) { reports.push({ kind: message.kind, code: message.code }); } },
  } } };
  const YT = { Player: function (_id, configuration) {
    calls.constructed++;
    callbacks = configuration.events;
    return target;
  } };
  vm.runInNewContext(source, {
    window, URL, YT, performance: { now: () => clock },
    setTimeout(callback, delay) { assert([100, 15000].includes(delay)); timers.push({ callback, delay, cleared: false }); return timers.length; },
    clearTimeout(value) { assert(Number.isInteger(value) && value > 0 && value <= timers.length); timers[value - 1].cleared = true; calls.clear++; },
  }, { filename: 'YouTubeVideo.swift embedded official-player script', timeout: 1000 });
  window.onYouTubeIframeAPIReady();
  return {
    calls, reports, window, set(value) { current = value; },
    ready() { callbacks.onReady({ target }); },
    state(data) { callbacks.onStateChange({ target, data }); },
    error(code) { callbacks.onError({ target, data: code }); },
    deadline(index = timers.findLastIndex(timer => timer.delay === 15000)) { const timer = timers[index]; timer.cleared = true; timer.callback(); },
    retry() { const timer = timers.findLast(timer => timer.delay === 100); timer.cleared = true; timer.callback(); },
    pendingRetries() { return timers.filter(timer => timer.delay === 100 && !timer.cleared).length; },
    advance(milliseconds) { clock += milliseconds; },
    timerCount() { return timers.length; },
  };
}

function retired(actual) {
  assert.equal(actual.calls.stop, 1);
  assert.equal(actual.calls.destroy, 1);
  assert.equal(actual.reports.filter(value => value.kind === 'selectionChanged').length, 1);
  const before = JSON.stringify(actual.reports);
  actual.state(1);
  actual.ready();
  actual.error(100);
  actual.deadline();
  actual.window.bluefinDispose();
  actual.window.onYouTubeIframeAPIReady();
  assert.equal(actual.calls.stop, 1, 'Late callbacks must not repeat retirement.');
  assert.equal(actual.calls.destroy, 1);
  assert.equal(actual.calls.constructed, 1);
  assert.equal(JSON.stringify(actual.reports), before);
}

test('Apple official player starts a checked ready selection once on the host play command', () => {
  const actual = player();
  actual.window.bluefinStart();
  assert.equal(actual.calls.play, 0);
  actual.ready();
  assert.equal(actual.calls.play, 0);
  actual.window.bluefinStart();
  actual.window.bluefinStart();
  assert.equal(actual.calls.play, 1);
  actual.window.bluefinDispose();
  actual.window.bluefinStart();
  assert.equal(actual.calls.play, 1);
});

test('Apple official player keeps a paused pending selection stopped after readiness', () => {
  const actual = player();
  actual.window.bluefinPause();
  actual.ready();
  actual.window.bluefinStart();
  assert.equal(actual.calls.pause, 1);
  assert.equal(actual.calls.play, 0);
});

test('Apple official player defers a requested start until a state event confirms its admitted identity', () => {
  const actual = player(null);
  actual.ready();
  actual.window.bluefinStart();
  const count = actual.timerCount();
  for (const state of [-1, 3, 5]) actual.state(state);
  assert.equal(actual.calls.play, 0);
  assert.equal(actual.calls.stop, 0);
  assert.equal(actual.timerCount(), count, 'Repeated events must not extend the pending deadline.');
  actual.set('https://www.youtube.com/watch?v=' + admitted[0]);
  actual.state(5);
  actual.state(3);
  actual.ready();
  assert.equal(actual.calls.play, 1);
  assert.deepEqual(actual.reports, [{ kind: 'ready', code: 0 }]);
});

test('Apple official player finishes a pending start on a fresh matching ready event', () => {
  const actual = player(null);
  actual.ready();
  actual.window.bluefinStart();
  assert.equal(actual.calls.play, 0);
  actual.set('https://www.youtube.com/watch?v=' + admitted[1]);
  actual.ready();
  assert.equal(actual.calls.play, 1);
  assert.deepEqual(actual.reports, [{ kind: 'ready', code: 0 }]);
});

test('Apple official player cancels deferred starts on host pause, provider pause and disposal', () => {
  for (const action of ['hostPause', 'providerPause', 'dispose']) {
    const actual = player(null);
    actual.ready();
    actual.window.bluefinStart();
    if (action === 'hostPause') actual.window.bluefinPause();
    else if (action === 'providerPause') actual.state(2);
    else actual.window.bluefinDispose();
    actual.set('https://www.youtube.com/watch?v=' + admitted[0]);
    actual.ready();
    actual.state(5);
    actual.window.bluefinStart();
    actual.deadline();
    assert.equal(actual.calls.play, 0, action);
    assert.equal(actual.calls.destroy, action === 'dispose' ? 1 : 0, action);
    assert.deepEqual(actual.reports, [{ kind: 'ready', code: 0 }], action);
  }
});

test('Apple official player bounds deferred identity waits and ignores stale deadlines', () => {
  const actual = player(null);
  actual.ready();
  actual.window.bluefinStart();
  const count = actual.timerCount();
  actual.deadline(0);
  actual.ready();
  actual.state(3);
  assert.equal(actual.calls.destroy, 0);
  assert.equal(actual.timerCount(), count);
  actual.deadline();
  assert.equal(actual.calls.play, 0);
  assert.equal(actual.calls.destroy, 1);
  assert.deepEqual(actual.reports, [{ kind: 'ready', code: 0 }, { kind: 'error', code: 0 }]);
  actual.set('https://www.youtube.com/watch?v=' + admitted[0]);
  actual.ready();
  actual.state(5);
  actual.window.bluefinStart();
  assert.equal(actual.calls.play, 0);
});

test('Apple official player retires changed or unverified playing identities during a pending start', () => {
  for (const changed of [true, false]) {
    const actual = player(null);
    actual.ready();
    actual.window.bluefinStart();
    if (changed) actual.set('https://www.youtube.com/watch?v=M7lc1UVf-VE');
    actual.state(changed ? 5 : 1);
    assert.equal(actual.calls.play, 0);
    retired(actual);
  }
});

test('Apple official player cancels a start after its readiness deadline', () => {
  const actual = player();
  actual.window.bluefinStart();
  actual.deadline(0);
  actual.ready();
  actual.state(5);
  actual.window.onYouTubeIframeAPIReady();
  assert.equal(actual.calls.play, 0);
  assert.equal(actual.calls.constructed, 1);
  assert.equal(actual.calls.destroy, 1);
  assert.deepEqual(actual.reports, [{ kind: 'error', code: 0 }]);
});

test('Apple official player retries a pending identity without another provider event and respects its deadline', () => {
  for (const elapsed of [100, 15001]) {
    const actual = player(null);
    actual.ready();
    actual.window.bluefinStart();
    assert.equal(actual.pendingRetries(), 1);
    actual.advance(elapsed);
    actual.set('https://www.youtube.com/watch?v=' + admitted[0]);
    actual.retry();
    assert.equal(actual.calls.play, elapsed === 100 ? 1 : 0);
    assert.equal(actual.pendingRetries(), 0);
    assert.equal(actual.calls.destroy, elapsed === 100 ? 0 : 1);
    actual.retry();
    assert.equal(actual.calls.play, elapsed === 100 ? 1 : 0, 'Stale retries cannot restart the player.');
  }
});

test('Apple official player cancels the pending identity timer on pause', () => {
  const actual = player(null);
  actual.ready();
  actual.window.bluefinStart();
  const count = actual.timerCount();
  actual.window.bluefinPause();
  assert.equal(actual.pendingRetries(), 0);
  actual.set('https://www.youtube.com/watch?v=' + admitted[0]);
  actual.advance(100);
  actual.retry();
  assert.equal(actual.calls.pause, 1);
  assert.equal(actual.calls.play, 0);
  assert.equal(actual.timerCount(), count);
  assert.deepEqual(actual.reports, [{ kind: 'ready', code: 0 }]);
});

test('Apple official player keeps only checked video and playlist identities playable', () => {
  const actual = player();
  actual.ready();
  for (const id of admitted) {
    for (const url of [
      'https://www.youtube.com/watch?v=' + id,
      'https://youtube.com/watch?v=' + id,
      'https://m.youtube.com/watch?v=' + id,
      'https://youtu.be/' + id,
      'https://www.youtube.com/embed/' + id,
      'https://www.youtube.com/shorts/' + id,
      'https://www.youtube.com/live/' + id,
      'https://www.youtube-nocookie.com/embed/' + id,
    ]) {
      actual.set(url);
      for (const state of [-1, 0, 1, 2, 3, 5]) actual.state(state);
    }
  }
  assert.equal(actual.calls.stop, 0);
  assert.equal(actual.calls.destroy, 0);
  assert.deepEqual(actual.reports, [{ kind: 'ready', code: 0 }]);
});

test('Apple official player retires a different provider selection in every state', () => {
  for (const event of ['ready', -1, 0, 1, 2, 3, 5]) {
    const actual = player('https://www.youtube.com/watch?v=M7lc1UVf-VE');
    if (event === 'ready') actual.ready();
    else actual.state(event);
    retired(actual);
  }
});

test('Apple official player fails closed when a playing identity is unknown or malformed', () => {
  for (const value of [
    null, undefined, '', new Error('provider identity unavailable'), 'not a URL',
    'http://www.youtube.com/watch?v=' + admitted[0],
    'https://example.org/watch?v=' + admitted[0],
    'https://www.youtube.com.evil.example/watch?v=' + admitted[0],
    'https://user@www.youtube.com/watch?v=' + admitted[0],
    'https://www.youtube.com:444/watch?v=' + admitted[0],
    'https://www.youtube.com/watch?v=' + admitted[0] + '&v=' + admitted[0],
    'https://www.youtube.com/watch?v=short',
    'https://www.youtube.com/embed/' + admitted[0] + '/extra',
    'https://www.youtube.com/playlist?list=PLfixture',
    'x'.repeat(2049),
  ]) {
    const actual = player();
    actual.set(value);
    actual.state(1);
    retired(actual);
  }
});

test('Apple official player tolerates unavailable identity before actual playback', () => {
  const actual = player(null);
  actual.ready();
  for (const state of [-1, 0, 2, 3, 5]) actual.state(state);
  assert.equal(actual.calls.stop, 0);
  assert.equal(actual.calls.destroy, 0);
  actual.set('https://www.youtube.com/watch?v=' + admitted[1]);
  actual.state(1);
  assert.equal(actual.calls.stop, 0);
  assert.deepEqual(actual.reports, [{ kind: 'ready', code: 0 }]);
  actual.set(null);
  actual.state(1);
  retired(actual);
});

test('Apple official player destroys an unverified playing selection even if stopping throws', () => {
  const actual = player(null, { stopThrows: true });
  actual.state(1);
  retired(actual);
});

test('Apple official player retires once even if provider destruction throws', () => {
  const actual = player(null, { destroyThrows: true });
  actual.state(1);
  retired(actual);
});

test('Apple official player explicit disposal cannot recreate or report a retired selection', () => {
  const actual = player();
  actual.ready();
  actual.window.bluefinPause();
  assert.equal(actual.calls.pause, 1);
  actual.window.bluefinDispose();
  const before = JSON.stringify(actual.reports);
  actual.set(null);
  actual.state(1);
  actual.ready();
  actual.error(153);
  actual.deadline();
  actual.window.onYouTubeIframeAPIReady();
  assert.equal(actual.calls.stop, 1);
  assert.equal(actual.calls.destroy, 1);
  assert.equal(actual.calls.constructed, 1);
  assert.equal(JSON.stringify(actual.reports), before);
});
