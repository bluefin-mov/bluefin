// Private SQLite Durable Object. One name per competition and no public route.
// No viewer request, location, search, account or device data enters this class.
import { DurableObject } from 'cloudflare:workers'

const competitions = new Set(['pl', 'bl1', 'bl2', 'ffb1', 'del'])
const minute = 60000, hour = 60 * minute
const userAgent = 'Bluefin/1.0 (+https://bluefin.mov; https://github.com/bluefin-mov/bluefin/issues)'
const api = 'https://api.openligadb.de/'
export default { fetch() { return new Response(null, {status: 404}) } }

async function get(path, limit) {
  const r = await fetch(api + path, {
    headers: {Accept: 'application/json', 'User-Agent': userAgent},
    // Workers supports manual redirect handling without any compatibility
    // flags. Only the exact API origin and status 200 may supply records.
    redirect: 'manual', signal: AbortSignal.timeout(6000)
  })
  if (r.status !== 200 || !r.body || Number(r.headers.get('content-length')) > limit) {
    await r.body?.cancel()
    throw Error('Invalid score response')
  }
  const decoder = new TextDecoder('utf-8', {fatal: true})
  let body = ''
  for await (const bytes of r.body) {
    limit -= bytes.byteLength
    if (limit < 0) throw Error('Large score response')
    body += decoder.decode(bytes, {stream:true})
  }
  return JSON.parse(body + decoder.decode())
}

// Only poll a previously active round for changes. An idle league must also
// pick up the next round, so it gets an occasional full refresh on demand.
function changes(data, league) {
  if (!data?.active) return
  const {leagueSeason: season, group} = data.matches[0]
  const round = group?.groupOrderID
  if (/^\d{4}$/.test(season) && Number.isInteger(round) && round > 0 && round <= 200) {
    return 'getlastchangedate/' + league + '/' + season + '/' + round
  }
}

function schedule(matches, now) {
  const starts = matches.filter(m => !m.matchIsFinished).map(m => Date.parse(m.matchDateTimeUTC))
  const active = starts.some(start => start <= now && now - start < 4 * hour)
  const wait = active ? 90_000 : Math.min(6 * hour, ...starts.filter(t => t > now).map(t => t - now))
  return {active, until: now + Math.max(75_000, wait) + Math.floor(Math.random() * 14000)}
}

export class LeagueScores extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env)
    this.sql = ctx.storage.sql
    this.sql.exec('CREATE TABLE IF NOT EXISTS board (id INTEGER PRIMARY KEY, retry INTEGER, errors INTEGER, full INTEGER, data TEXT)')
    this.sql.exec('INSERT OR IGNORE INTO board VALUES (1,0,0,0,NULL)')
  }

  async read(league) {
    if (!competitions.has(league) || league !== this.ctx.id.name) return null
    // Assign synchronously before the first await, including on a cold object.
    this.pending ??= this.refresh(league).finally(() => { this.pending = undefined })
    return this.pending
  }

  async refresh(league) {
    const now = Date.now()
    const row = this.sql.exec('SELECT * FROM board WHERE id=1').one()
    const data = JSON.parse(row.data)
    const fallback = retry => data && now - Date.parse(data.fetchedAt) < 24 * hour
      ? {...data, stale: true, until: retry} : null
    if (row.retry > now) return row.errors ? fallback(row.retry) : data

    // Reserve the retry window before any I/O, including when an instance
    // restarts mid-request. Failed refreshes never overwrite good scores.
    const retry = now + Math.min(6 * hour, 10 * minute * 2 ** Math.min(6,row.errors)) + Math.floor(Math.random()*minute)
    this.sql.exec('UPDATE board SET retry=?, errors=errors+1 WHERE id=1', retry)
    try {
      const poll = changes(data,league)
      let matches, full = row.full
      if (poll && now - row.full < 30 * minute) {
        const last = await get(poll, 256)
        if (typeof last !== 'string' || !Number.isFinite(Date.parse(last))) throw Error('Invalid update')
        const time = Date.parse(last)
        if (data.matches.some(m => Date.parse(m.lastUpdateDateTime) === time)) {
          matches = data.matches
        } else {
          // Fetch the changed data on the next tick, never twice in a minute.
          const until = now + 75000 + Math.floor(Math.random() * 14000)
          const pending = {...data, until}
          this.sql.exec('UPDATE board SET retry=?, errors=0, full=0, data=? WHERE id=1', until, JSON.stringify(pending))
          return pending
        }
      }
      if (!matches) {
        matches = await get('getmatchdata/' + league, 160 * 1024)
        if (!Array.isArray(matches) || matches.length < 1 || matches.length > 32 ||
            matches.some(m => m?.leagueShortcut !== league || !Number.isFinite(Date.parse(m.matchDateTimeUTC)) ||
              !m.team1?.teamName || !m.team2?.teamName || typeof m.matchIsFinished !== 'boolean')) {
          throw Error('Invalid matchday')
        }
        full = now
      }
      // Retain the unmodified records with the license. The UI ignores logos.
      const result = {schema: 1, league, matches, ...schedule(matches,now), fetchedAt: new Date(now).toISOString(),
        source: 'https://www.openligadb.de/', license: 'https://opendatacommons.org/licenses/odbl/1-0/'}
      this.sql.exec('UPDATE board SET retry=?, errors=0, full=?, data=? WHERE id=1',
        result.until, full, JSON.stringify(result))
      return result
    } catch {
      return fallback(retry)
    }
  }
}
