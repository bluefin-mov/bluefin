import assert from 'node:assert/strict'
import { test } from 'node:test'
import { openYouTube, readYouTube, youtubeDialog } from '../youtube.js'

const id = 'sdqmf-ZuWJ4'
const watch = 'https://www.youtube.com/watch?v=' + id
const origin = 'https://library.invalid'
const feed = origin + '/Bluefin/Public/YouTube/Highlights'

// Deliberately no provider network. Exercise the actual DOM adapter with a
// minimal modal and the same async boundaries as the Rust admission check.
class Element extends EventTarget {
    constructor(tag) {
        super()
        this.tag = tag
        this.style = {}
        this.children = []
        this.clientWidth = 980
        this.offsetHeight = 44
    }
    setAttribute(key, value) { this[key] = value }
    append(...children) {
        for (const child of children) {
            if (typeof child === 'string') continue
            child.parent = this
            this.children.push(child)
        }
    }
    remove() {
        if (this.parent) this.parent.children = this.parent.children.filter(child => child !== this)
    }
    showModal() { this.open = true }
    close() { this.open = false }
    find(tag, text) {
        if (this.tag === tag && (!text || this.textContent === text)) return this
        for (const child of this.children) {
            const result = child.find(tag, text)
            if (result) return result
        }
    }
}

function context() {
    const body = new Element('body')
    globalThis.document = Object.assign(new EventTarget(), {
        body, createElement: tag => new Element(tag),
        documentElement: { hasAttribute: () => false }
    })
    globalThis.window = new EventTarget()
    globalThis.location = new URL(origin)
    globalThis.innerHeight = 760
    globalThis.HTMLDialogElement = Element
    return body
}

test('anonymous, same-origin metadata has a byte limit and no redirects or account authority', async t => {
    context()
    let body = '[{"title":"café"}]'
    t.mock.method(globalThis, 'fetch', async (url, options) => {
        assert.equal(url, feed)
        assert.equal(options.mode, 'same-origin')
        assert.equal(options.credentials, 'omit')
        assert.equal(options.redirect, 'error')
        assert.equal(options.cache, 'no-store')
        assert.equal(options.referrerPolicy, 'no-referrer')
        assert.equal(options.headers, undefined)
        return new Response(body, {headers: {'Content-Type':'application/json; charset=utf-8'}})
    })
    const controller = new AbortController()
    assert.equal(await readYouTube(feed, 512, controller.signal), body)
    await assert.rejects(readYouTube(feed, body.length, controller.signal), /Oversized/)
    await assert.rejects(readYouTube('https://other.invalid', 512, controller.signal), /Missing/)
    controller.abort()
    await assert.rejects(readYouTube(feed, 512, controller.signal), /Cancelled/)
})

test('iOS guest feed and account handoff stay with the host', async t => {
    context()
    t.mock.method(globalThis, 'fetch', () => assert.fail('unexpected request'))
    globalThis.bluefinYouTubeHighlights = async () => '[]'
    let opened
    globalThis.bluefinOpenYouTube = url => { opened = url }
    try {
        const signal = new AbortController().signal
        assert.equal(await readYouTube('', 512, signal), '[]')
        await assert.rejects(readYouTube('', 1, signal), /Invalid/)
        assert.equal(openYouTube(watch, true), true)
        assert.equal(opened, watch)
        assert.equal(openYouTube('https://www.youtube.com/feed/subscriptions', false), true)
        assert.equal(opened, 'https://www.youtube.com/feed/subscriptions')
    } finally {
        delete globalThis.bluefinYouTubeHighlights
        delete globalThis.bluefinOpenYouTube
    }
})

test('only the official player appears after consent and approval, and hiding removes it', async () => {
    const body = context()
    assert.equal(openYouTube(watch, true), false)
    const dialog = youtubeDialog(watch, 'Example title')
    assert.equal(body.find('iframe'), undefined)
    assert.equal(body.find('a', 'Watch on YouTube ↗').href, watch)
    body.find('button', 'Agree and continue').onclick()
    assert.equal(await dialog.consent(), true)
    assert.equal(body.find('iframe'), undefined)
    const closed = dialog.show(id, 62, true)
    const frame = body.find('iframe')
    const url = new URL(frame.src)
    assert.equal(url.origin + url.pathname, 'https://www.youtube.com/embed/' + id)
    assert.equal(url.searchParams.get('origin'), origin)
    assert.equal(url.searchParams.get('start'), '62')
    assert.equal(url.searchParams.has('autoplay'), false)
    assert.equal(url.searchParams.has('controls'), false)
    assert.equal(frame.referrerPolicy, 'strict-origin-when-cross-origin')
    document.hidden = true
    document.dispatchEvent(new Event('visibilitychange'))
    await closed
    assert.equal(body.children.length, 0)
})

test('closing before consent or during verification prevents late iframe attachment', async () => {
    for (const consented of [false, true]) {
        const body = context()
        const dialog = youtubeDialog(watch, 'Example')
        if (consented) body.find('button', 'Agree and continue').onclick()
        dialog.close()
        assert.equal(await dialog.consent(), consented)
        await dialog.show(id, 0, true)
        assert.equal(body.children.length, 0)
    }
})

test('denial, invalid identity and undersized viewports preserve only the watch link', async () => {
    for (const [video, allowed, height] of [[id, false, 760], ['../bad-path', true, 760], [id, true, 150]]) {
        const body = context()
        globalThis.innerHeight = height
        const dialog = youtubeDialog(watch, 'Example')
        body.find('button', 'Agree and continue').onclick()
        const closed = dialog.show(video, 0, allowed)
        assert.equal(body.find('iframe'), undefined)
        assert.equal(body.find('a').href, watch)
        assert.match(body.find('p').textContent, /unavailable/)
        dialog.close()
        await closed
    }
})
