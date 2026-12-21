// iroh stores absolute DNS names (with a root dot) in its signed routes.
// WebKit rejects both the /ping HTTPS probe and the /relay WebSocket for
// those names. Change only the dial spelling of an admitted relay, keeping
// the route identity, path, port, query, TLS checks and subprotocols intact.
export function browserRelayUrl(value, hosts) {
  if (!value.startsWith('wss://') && !value.startsWith('https://')) return value
  const match = /^(wss|https):\/\/([a-z0-9.-]+\.)(?::\d+)?\/(relay|ping)(?:\?|$)/i.exec(value)
  if (!match || !hosts.has(match[2]) || (match[1] === 'wss') !== (match[3] === 'relay')) return value
  return value.replace(match[2], match[2].slice(0,-1))
}

// Limit this to the generated module. Never override the browser globals.
export function adaptRelaySockets(glue, policy) {
  const hosts = policy.relays.map(relay => new URL(relay).hostname)
  const calls = /new (WebSocket|Request)\((getStringFromWasm\d+\(\w+, \w+\))(?=,|\))/g
  const bindings = new Set([...glue.matchAll(calls)].map(match => match[1]))
  if (bindings.size !== 2) throw Error('Browser bindings changed. Check the iroh relay adapter.')
  return browserRelayUrl.toString() + '\nconst bluefinRelayHosts = new Set(' + JSON.stringify(hosts) + ')\n' +
    glue.replace(calls, 'new $1(browserRelayUrl($2, bluefinRelayHosts)')
}
