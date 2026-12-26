const test = require('node:test');
const assert = require('node:assert/strict');
const {controlDelay, seekTarget, controlPress} = require('./player-controls.cjs');
test('ordinary and reading controls use shared idle intervals', () => {
  assert.equal(controlDelay(false), 4000);
  assert.equal(controlDelay(true), 12000);
});
test('10 second jumps keep original native timeline and remain bounded', () => {
  assert.equal(seekTarget(273, 1200, 10), 283);
  assert.equal(seekTarget(273, 1200, -10), 263);
  assert.equal(seekTarget(3, 1200, -10), 0);
  assert.equal(seekTarget(1197, 1200, 10), 1200);
  for (const args of [[0,Infinity,10],[NaN,1200,10],[0,0,10],[0,1200,Infinity]]) assert.equal(seekTarget(...args), null);
});
test('first center press reveals the focused control without changing playback', async () => {
  const calls = [];
  await controlPress(false, () => calls.push('reveal'), async () => calls.push('play'));
  assert.deepEqual(calls, ['reveal']);
  await controlPress(true, () => calls.push('reveal'), async () => calls.push('play'));
  assert.deepEqual(calls, ['reveal','reveal','play']);
});
