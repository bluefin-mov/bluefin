import { test } from 'node:test'
import assert from 'node:assert/strict'
import { roomReadiness } from '../room-policy.js'

const sample = {
  name: 'https://bluefin.test/assets/app.bin', transferSize: 250300, encodedBodySize: 250000,
  startTime: 1, responseStart: 100, responseEnd: 1100
}

function fixture(entries = [], link = new EventTarget()) {
  let now = 1100, receive, software = false
  const host = Object.assign(new EventTarget(), {
    navigator: { connection: link }, location: {origin:'https://bluefin.test'},
    performance: {now: () => now, getEntriesByType: () => entries},
    document: {querySelector: () => software},
    PerformanceObserver: class {
      constructor(callback) { receive = e => callback({getEntries: () => [e]}) }
      observe() {}
    }
  })
  const ready = roomReadiness(host)
  return {ready, host, link, receive, setTime(t) { now = t }, software() { software = true }}
}

test('unknown hardware and network do not require a probe', () => {
  const host = Object.assign(new EventTarget(), {
    performance: {now: () => 0}, navigator: {}, document: {querySelector: () => null}
  })
  assert.equal(roomReadiness(host)(), true)
})

test('automatic mode respects the current link and device before Play', () => {
  for (const bad of [{effectiveType:'slow-2g'}, {effectiveType:'2g'}, {effectiveType:'3g'},
                     {saveData:true}, {rtt:650}, {downlink:4.9}]) {
    const {link, ready} = fixture()
    Object.assign(link, bad)
    assert.equal(ready(), false)
    Object.assign(link, {downlink:5, effectiveType:'4g', saveData:false, rtt:40})
    assert.equal(ready(), true)
  }
  const {host, ready, software} = fixture()
  host.navigator.deviceMemory = 2
  assert.equal(ready(), false)
  host.navigator.deviceMemory = 8
  host.navigator.hardwareConcurrency = 2
  assert.equal(ready(), false)
  host.navigator.hardwareConcurrency = 6
  assert.equal(ready(), true)
  host.__bluefinConstrained = true
  assert.equal(ready(), false)
  host.__bluefinConstrained = false
  software()
  assert.equal(ready(), false)
})

test('passive timings work without a network information API and expire', () => {
  const {ready, receive, setTime} = fixture([sample], null)
  assert.equal(ready(), false)
  setTime(121101)
  assert.equal(ready(), true)
  setTime(123000)
  receive({...sample, startTime:121500, responseStart:122000, responseEnd:123000})
  assert.equal(ready(), false)
  setTime(125000)
  receive({...sample, startTime:123000, responseStart:124900, responseEnd:125000})
  assert.equal(ready(), true)
})

test('cached, tiny, cross-origin and stale transfers cannot downgrade the new link', () => {
  for (const override of [{transferSize:0}, {encodedBodySize:1200}, {responseStart:0},
                          {name:'https://bluefin.test.example/media'}]) {
    assert.equal(fixture([{...sample, ...override}]).ready(), true)
  }
  const {ready, link, receive, host, setTime} = fixture([sample])
  assert.equal(ready(), false)
  link.dispatchEvent(new Event('change'))
  receive({...sample, responseEnd:1300})
  assert.equal(ready(), true)
  setTime(2600)
  receive({...sample, startTime:1200, responseStart:1300, responseEnd:2600})
  assert.equal(ready(), false)
  host.dispatchEvent(new Event('online'))
  assert.equal(ready(), true)
})
