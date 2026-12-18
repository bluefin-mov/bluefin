// Runs before any versioned resources. A suspended tab can be restored
// after that release has retired, including partway through module loading.
;(() => {
  const root = document.documentElement
  const key = 'bluefin.arrival.retry'
  let failed = false, finished = false
  const recover = () => {
    if (finished || !failed || document.hidden) return
    root.setAttribute('data-retry', '')
    if (!navigator.onLine) return
    try {
      const last = Number(sessionStorage.getItem(key))
      if (last && Math.abs(Date.now() - last) < 60000) return
      sessionStorage.setItem(key, String(Date.now()))
    } catch { return } // Without storage the visible home link is safer.
    location.reload()
  }
  const lost = () => { failed = true; recover() }
  const error = e => {
    if (e.target?.id === 'bluefin-theme' || e.target?.matches?.('script[type=module]')) lost()
  }
  const timer = setTimeout(lost, 12000)
  addEventListener('error', error, true)
  addEventListener('online', recover)
  document.addEventListener('visibilitychange', recover)
  addEventListener('pageshow', recover)
  addEventListener('bluefin-ready', () => {
    finished = true
    clearTimeout(timer)
    removeEventListener('error', error, true)
    removeEventListener('online', recover)
    document.removeEventListener('visibilitychange', recover)
    removeEventListener('pageshow', recover)
    root.removeAttribute('data-retry')
    try { sessionStorage.removeItem(key) } catch {}
  }, {once:true})
})()
