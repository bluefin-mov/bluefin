# Standalone Sports API

Sports is an account presentation surface on the existing authenticated server.
Paths below are relative to the configured server base URL. There is no extra
root alias, service, account store, provider connector or authorization authority.
Standard viewer sessions are required; API keys, nil users and user overrides
are refused. Normal remote and schedule policies still apply. Responses are
private (`Cache-Control: no-store`).

`GET sports/api/v1/preferences` returns `{ "version": 0, "preferences": ... }`
for a fresh viewer, with ETag `"0"`. `PUT` accepts the preferences object alone
and requires one canonical quoted unsigned decimal `If-Match`. Missing tags
return 428, malformed/weak/wildcard/multiple tags 400, and stale tags 412.
A successful atomic SQLite compare-and-replace increments the version and
returns the saved object with its matching ETag. Revision exhaustion and corrupt
or failed storage return errors without resetting or overwriting the record.
Accepted writes retain ownership through commit if HTTP is cancelled.

Schema 1 requires all fields: `sports`, `leagues`, `conferences`, `teams`,
`players` (string arrays), `all_conferences`, `all_teams`, `all_players`, `home`,
`away`, `native_home`, `auto_record`, `sports_only`, `completed` (booleans).
Unknown fields are refused. Each selection array has at most 256 entries, each
opaque nonempty ID at most 128 UTF-8 bytes. Raw request and canonical preferences
are each limited to 60,000 bytes. At least one of home/away must be true. Sets
serialize in stable order. Defaults are empty selectors, all-selection flags and
home/away/native_home true; auto_record/sports_only/completed false. Saving
`auto_record` is inert and creates no recording or timer. Generic display
preferences cannot read or write the reserved Sports namespace.

`GET sports/api/v1/home` additionally requires existing LiveTV access. It returns
schema 1, the saved `sports_only`, `games: []`, `providers: []`,
`presentation_only: true` and authorized `local_broadcasts`. Empty guide data is
valid 200. Both programme and channel visibility are checked through Core for
the actual viewer on every request. Stream/adoption authorization remains at its
existing boundaries.

The server queries current sports first and fills the remaining space with
upcoming sports through seven days ahead. Up to 400 rows are considered
before visibility filtering. A completed event cannot consume the page.
The game view also searches the viewer's connected guide in the kickoff
window, including channels that omit the Sports flag. It checks participants
or the event name and start time. The browser's hosted scores and the native
competition schedules have different coverage.

A guide interval supplies `ON_NOW`, `UPCOMING` or `UNKNOWN`. A current signal
placeholder has `kind: UNKNOWN` and a pending or unavailable `signal_state`.
A playable action in Sports additionally needs `playback_verified: true`
and an unexpired `verified_until` in Unix seconds. The guide endpoint
`LiveTv/Programs?Fields=ChannelInfo` carries the same deadline as
`BluefinVerifiedUntil`. No recent evidence means no direct Watch action.
Guide access, scheduling and ordinary Live TV still use their own policy.

The optional local verifier described below supplies the evidence. Existing
trusted decoders may instead publish the same schema using a private,
atomically replaced JSON file. Include integer `schema` 1, generation time
`generated_at`, and an `entries` array of objects with `channel_number`,
`channel_name`, `program_title`, `start`, `end`, `checked` and Boolean
`audio_video_decoded`. All times are UTC Unix seconds. Channel and program
labels and times must match exactly. The server accepts a regular file up to
512 KiB with at most 1,024 rows. Keep separate stations distinguishable by
number and name. Only the operator's trusted decoder should write this file.
The evidence grants no permissions and contains no media URLs or credentials.

Broadcaster links are separate from verified Watch actions. The ESPN adapter
accepts both summary links and event-specific live Gamecast or preview links.
It checks the competition and game ID before converting query-style links to
the path form used by clients. A provider listing still carries no stream
authority.

When the US broadcaster is Prime Video, the 2026 NFL Thursday schedule in
[Amazon’s guide](https://www.amazon.com/salp/tnf) supplies a direct game page
for each mapped event. The shared catalog builds the optional `watchUrl` from
the event ID and the published product ID. Keep these pairs current when the
schedule changes. Never infer the game from a channel name or a weekday.
Other events can have a provider or ESPN listing without an exact stream link.

The live Prime Video channel action opens Twitch directly because some games
are restricted to its website. The separate player preview on the public
HTTPS site opens only on request and sends Twitch the public hostname.
Twitch controls eligibility, regions and embedding. A small viewport or an
unsupported host uses the official channel link. Opening a page, mounting a
player or seeing a live badge never qualifies as a decoder check.

Opaque favorites are retained but cannot be matched to verified events with the
available guide metadata. This feed therefore makes no personalized-event-match
claim. `sports_only` is presentation state and grants no access. A licensed event
feed and verified identity matching are separate future extensions. No external
provider fetch occurs in these endpoints.

### Optional playback checks for a personal OTA tuner

A self-hosted operator can check reception for current sports listings on a tuner they are authorized to use. This consumes a tuner slot while checking. The check confirms that the mapped feed decoded audio and video. It cannot identify the game, confirm rights or guarantee playback on a viewer’s device. Bluefin still applies normal tuning and access rules.

Install Python 3.10+ and FFmpeg 6+ on the server. Keep the guide, map and output in a private local directory accessible only to the service account. On Windows, use a directory with a restricted access control list. Use the same XMLTV file imported by the server. For example, save a private `stations.json` with one row per station, replacing the sample values with your own.

```json
[
  {
    "station_id": "local.example",
    "channel_number": "22.1",
    "channel_name": "Regional",
    "url": "http://<tuner-ip>:5004/auto/v22.1"
  }
]
```

Use the XMLTV channel ID, the server’s exact channel number and name, and a direct single-channel MPEG-TS URL over HTTP on your trusted private IPv4 LAN. Use a numeric RFC 1918 address. Do not include credentials, queries, playlists or redirects. Only map stations you can tune. Keep your private map out of source control.

Run the following command from the checkout with the service account. Set `BLUEFIN_SPORTS_SIGNAL_FILE` in the server environment to the same absolute output path. In PowerShell use `python` and an absolute Windows path.

```sh
python3 tools/verify-sports-signals.py --stations stations.json --guide guide.xml --output /absolute/private/signals.json
```

Add `--station local.example` to limit this run to one station. Each run atomically replaces the entire snapshot. A UTF-8 guide up to 64 MiB must include full XMLTV start and stop times with numeric offsets such as `20270115030000 +0000`. Only current, unambiguous entries tagged `Sport` or `Sports` (case insensitive) are checked. At most eight probes run sequentially, each sampling up to 8 MiB and requiring at least four distinct decoded timestamps in each stream. A larger active set needs a smaller map or a station filter.

Schedule non-overlapping runs approximately once per minute if ongoing checks are desired. Evidence expires after 180 seconds or at program end, whichever comes first. Exit 0 includes the case of no applicable listings. Exit 1 means at least one airing could not be verified. Exit 2 indicates a configuration, input or output error. Invalid input clears prior observations when the snapshot can be written.
