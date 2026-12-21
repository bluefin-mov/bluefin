// Keep a passive estimate ready while browsing. A choice applies to exactly
// one decoder session. Never download a probe, create a GL context, or keep
// resource URLs or hardware details in storage.
export function roomReadiness(host) {
  const nav = host.navigator
  const link = nav.connection || nav.mozConnection || nav.webkitConnection
  const now = () => host.performance.now()
  // First open fetches roughly 2–3 MB of furnishings, light maps and
  // textures in addition to the stream. Avoid competing for a slow link.
  const minimumMbps = 5
  const lifetime = 120000
  let estimate, measuredAt = -Infinity, since = 0
  function reset() {
    since = now()
    measuredAt = -Infinity
    estimate = undefined
  }
  function measure(entries) {
    for (const e of entries) {
      // Ignore cache hits, cross-origin/opaque results, small requests and
      // server latency. Only measure substantial transfers from this app.
      if (!(e.startTime >= since && e.responseEnd > measuredAt &&
            e.transferSize > 0 && e.encodedBodySize >= 128 * 1024 &&
            e.responseStart > 0 && e.responseEnd > e.responseStart &&
            e.name.startsWith(host.location.origin + '/'))) continue
      const mbps = e.encodedBodySize * 0.008 / (e.responseEnd - e.responseStart)
      measuredAt = e.responseEnd
      estimate = mbps
    }
  }
  link?.addEventListener?.('change', reset)
  host.addEventListener('online', reset)
  host.addEventListener('offline', reset)
  try {
    const observer = new host.PerformanceObserver(batch => measure(batch.getEntries()))
    observer.observe({entryTypes: ['resource']})
    measure(host.performance.getEntriesByType('resource'))
  } catch {
    // Some embedded browsers have no resource timing.
  }
  return () => {
    if (host.__bluefinConstrained || host.document.querySelector('canvas[data-gpui-software]') ||
        (nav.hardwareConcurrency > 0 && nav.hardwareConcurrency <= 2) ||
        (nav.deviceMemory > 0 && nav.deviceMemory <= 2)) return false
    if (link?.saveData || /^(slow-2g|2g|3g)$/.test(link?.effectiveType) ||
        link?.rtt >= 650 || (link?.downlink > 0 && link.downlink < minimumMbps)) return false
    return !(now() - measuredAt <= lifetime && estimate < minimumMbps)
  }
}

export const roomsReady = typeof window === 'undefined' ? () => true : roomReadiness(window)
