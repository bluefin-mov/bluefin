// The browser suites abort every external request. Only count anonymous
// public Home reads, and only from an already unlocked document.
export async function observeUnlock(page) {
  // Check at dispatch, since a reload may replace the document before a
  // routed request can be examined by the runner.
  const violations = []
  await page.exposeFunction('recordLockedRead', host => violations.push(host))
  await page.addInitScript(() => {
    const send = window.fetch
    window.fetch = function (input, ...rest) {
      const url = new URL(input.url ?? input, location.href)
      if (url.origin !== location.origin && !window.bluefinPreferences) {
        window.recordLockedRead(url.hostname)
        return Promise.reject(new Error('Locked catalog request'))
      }
      return send.call(this, input, ...rest)
    }
  })
  return violations
}

export async function homeRead(request) {
  const url = new URL(request.url())
  const headers = await request.allHeaders()
  if (request.method() !== 'GET' || request.postData() || headers.cookie ||
      headers.authorization || headers.referer || url.protocol !== 'https:' ||
      url.username || url.password || url.port || url.hash) return
  const p = url.searchParams
  let kind
  if (url.host === 'en.wikipedia.org' && url.pathname === '/w/api.php' &&
      p.get('action') === 'query' && p.get('generator') === 'search' && p.get('gsroffset') === '0' &&
      [...p.keys()].every(key => ['action','format','formatversion','origin','prop','ppprop',
        'pithumbsize','pilimit','pilicense','generator','gsrsearch','gsrlimit','gsroffset'].includes(key))) {
    kind = p.get('gsrsearch')?.match(/^(?:podcast )?hastemplate:"Infobox (film|television|song|album|podcast)"/)?.[1]
  } else if (url.host === 'itunes.apple.com' && url.pathname === '/search' &&
      p.get('explicit') === 'No' && p.get('entity') === p.get('media') && p.size === 6 &&
      /^(ebook|audiobook)$/.test(p.get('media')) && /^[A-Z]{2}$/.test(p.get('country')) &&
      /^(Fiction|Mystery|Fantasy|Biography|History|Science|Poetry|Adventure|Science Fiction|Romance)$/.test(p.get('term'))) {
    kind = p.get('media')
  } else if (!url.search && (
    (/^(upload|thumb)\.wikimedia\.org$/.test(url.host) && /^\/wikipedia\/(en|commons)\/.+\.(png|jpe?g)$/i.test(url.pathname)) ||
    (/^is[1-5]-ssl\.mzstatic\.com$/.test(url.host) && /^\/image\/thumb\/.+\/(100|600)x\1bb\.jpg$/.test(url.pathname)))) {
    kind = 'cover'
  }
  return kind
}
