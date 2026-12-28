import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'
import vm from 'node:vm'

const script = readFileSync(new URL('../src/handlers/bluefin_account_web/passkey.js', import.meta.url), 'utf8')
const id = '4fa266b6-ccfd-4652-ab98-134486f9e042'
function page(reviewId = id) {
  const elements = {}
  for (const key of ['account', 'password', 'username', 'status', 'continue', 'signin', 'register', 'code']) {
    elements[key] = {
      addEventListener(name, handler) { this[name] = handler },
      focus() {}, reportValidity() { return true }, value: 'fixture',
      elements: {namedItem(name) { return elements[name] }}
    }
  }
  const requests = []
  const calls = []
  const credential = async options => {
    calls.push(options)
    return {toJSON: () => ({id: 'test-only-credential', response: {proof: 'fixture'}})}
  }
  const PublicKeyCredential = {
    parseRequestOptionsFromJSON: value => value,
    parseCreationOptionsFromJSON: value => value
  }
  const context = vm.createContext({
    location: {hash: '#' + 'a'.repeat(32)}, PublicKeyCredential, window: {PublicKeyCredential},
    navigator: {credentials: {get: credential, create: credential}},
    document: {querySelector: selector => elements[selector.slice(1)]},
    fetch: async (path, request) => {
      if (path === './Passkey/Challenge') {
        return {ok: true, status: 200, json: async () => ({publicKey: {challenge: 'test'}})}
      }
      assert.equal(path, './Passkey/Verify')
      requests.push(request.body)
      if (requests.length > 1) return {ok: true, status: 204}
      return {ok: false, status: 428, json: async () => ({
        code: 'native_approval_required', id: reviewId, action: 'untrusted text'
      })}
    }
  })
  vm.runInContext(script, context)
  return {elements, context, requests, calls}
}

for (const enroll of [false, true]) {
  test('managed pairing checks native approval with the same ' + (enroll ? 'registration' : 'assertion'), async () => {
    const {elements, context, requests, calls} = page()
    await vm.runInContext('authorize(' + enroll + ')', context)
    await elements.continue.click()
    assert.ok(elements.status.textContent.includes(id))
    assert.equal(elements.continue.textContent, 'Check approval')
    assert.equal(elements.continue.disabled, false)
    assert.ok(!elements.status.textContent.includes('untrusted text'))
    await elements.continue.click()
    assert.equal(calls.length, 1)
    assert.equal(requests.length, 2)
    assert.equal(requests[0], requests[1])
    assert.ok(!requests[0].includes('password'))
    assert.equal(elements.continue.hidden, true)
    assert.equal(vm.runInContext('prepared', context), null)
  })
}

test('invalid comparison IDs stay out of the prompt', async () => {
  const {elements, context} = page('untrusted text')
  await vm.runInContext('authorize(false)', context)
  await elements.continue.click()
  assert.ok(!elements.status.textContent.includes('untrusted text'))
  assert.ok(!elements.status.textContent.includes('Approved'))
})
