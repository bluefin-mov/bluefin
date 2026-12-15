# Free Live TV

Open **Live TV** to browse the guide. The Apple, Android and web apps combine public channels with channels from a connected library. A new installation needs no account or tuner to browse the public lineup. Free TV and the public directory have separate switches. The lineup depends on the current upstream snapshot, the selected region and network availability.

The fixed catalog includes European Commission coverage on EBS and EBS+ and four live [Radio Paradise mixes](https://radioparadise.com/listen/stream-links). EBS+ can show a holding screen between events. Radio Paradise supplies continuous audio. A station may broadcast without publishing a schedule.

## Source and rights

The [European Commission's technical information](https://audiovisual.ec.europa.eu/en/about-ebs) describes its public streams and external embedding. Its [conditions of use](https://audiovisual.ec.europa.eu/en/conditions-of-use) license EU-owned audiovisual content under CC BY 4.0 except where noted, require attribution and unchanged meaning, and retain third-party rights. The player detail retains the source, license and non-endorsement text.

The two exact HTTPS HLS addresses are advertised by the Commission's own current corporate player, reached from its [EBS player](https://audiovisual.ec.europa.eu/embed/index.html?lg=int&channel=1):

- https://streams.prd.commavservices.eu/live/ebs/index.m3u8
- https://streams.prd.commavservices.eu/live/ebsplus/index.m3u8

The published embed resolves its relative scripts under /corporateplayer/. Bluefin reads no private service or credentials, copies no player implementation, and uses its native media player. Original audio and interpretation tracks remain available when included by the broadcaster.

## Using the guide

Select a channel name to watch or change its favorite status. Holding the name toggles the favorite directly. Favorites for public stations stay on the device. Connected channel favorites belong to the signed-in account.

On Apple TV, moving right from the last program advances the time window. Earlier, Now and Later move the guide without changing the source. The shaded area ends at the current time. Search filters public stations and can find upcoming programs from a connected library. Select an upcoming library airing to request a recording when the account and recorder support it. Public directory links provide no recording service.

For EBS and EBS+, Bluefin reads the European Commission’s [programme grid](https://audiovisual.ec.europa.eu/en/ebs/grid). The public directory uses a published US XMLTV feed. Bluefin matches the station and feed identifier and shows times in the local time zone. If no program matches, the channel stays available without a guessed title or time.

The connected antenna guide starts with a two-hour window and provides date,
Earlier, Now, Later and favorite-channel controls. It uses the tuners and
listings providers configured on the current library server. A configured
HDHomeRun with no assigned listings provider uses its own regional SiliconDust
XMLTV guide when the tuner supplies device authorization. Airings and coverage
come from that tuner's lineup. For other tuners, or channels the regional feed
omits, an administrator can assign an XMLTV or Schedules Direct provider in the
server's Live TV settings and map each channel to its station.

On Apple devices, use the playlist control next to Search to open saved playlists. Manage sources and free channel preferences in Settings.

## Playback boundary

bluefin-catalog owns the bounded fixed channel catalog and exact identifier resolution. The native publicLiveChannels and publicLiveChannel operations accept no account, caller-supplied URL, authorization header or arbitrary source. Platform adapters decode those records. Playback uses the released channel URL, rechecks device settings and account generation, and never reports public viewing progress to a connected media server.

A source review on 29 November 2026 confirmed both master and media playlists from the broadcaster. That observation does not substitute for the release's native playback acceptance. Historical NASA TV playlists were excluded because the tested master still responded while its child playlist returned 404.

Each broadcaster retains its own conditions for playback, attribution, territories and commercial use. A successful playlist request alone does not verify decoding or grant redistribution rights.

## Android and browser adapters

Android and Android TV resolve the shared native operations without adding account fields, then hand the exact released stream to Media3. The guide pages through the public directory alongside any connected channels. Public playback uses the normal foreground reader lifecycle, rechecks the current account and preference, and sends no library playback reports.

The universal browser loads the same serialized catalog from its release package when its optional Wasm engine is unavailable. The Rust regression compares those asset bytes semantically with the canonical catalog; packaging gives the catalog a content-derived name and binds the presentation script to it. Selecting a channel validates its fixed identifier and origin again. Video playback uses native HLS or the bundled HLS decoder. Radio Paradise uses the broadcaster’s AAC stream. Playback retires stale preparations on stop, account change or page departure. Public output is not routed through an authenticated library lease or room.

## Public channel directory

The IPTV.org source connects to the complete upstream channel and stream APIs. It
is enabled by default with its own persistent switch under Free TV. Browse/search
pages contain up to 40 channels. Country means the broadcaster's country; it does
not assert that the broadcaster grants viewing rights in a particular territory.
The fixed stations remain available when the directory is disabled.

The [featured list](../../crates/bluefin-catalog/src/public_live_featured.txt) orders 175 public station and feed identities across news, movies, family, sports and other categories. It contains no playback addresses. The directory applies eligibility checks before ranking, then includes the remaining eligible channels. A feed can disappear or change without an app release. Private tuners, household playlist URLs and account credentials stay with the library.

On Android, Bluefin fetches the same published `iptv-org/api` branch through
[jsDelivr](https://cdn.jsdelivr.net/gh/iptv-org/api@gh-pages/) because some
Android certificate providers reject GitHub Pages. The CDN receives the
directory request and may serve a cached copy. These requests include no
Bluefin credentials or library identifiers. The current directory response must
include a valid removal list before Bluefin will show a stream.

The [upstream API](https://github.com/iptv-org/api) supplies channels, streams, station logos, countries and a
blocklist. Its [usage instructions and rights notice](https://github.com/iptv-org/iptv#legal)
describe public stream links intended for media players and the copyright-holder
removal process. The open directory metadata does not make the broadcasts public
domain. Bluefin retains broadcaster attribution and the upstream rights link, does
not record or download directory broadcasts, and does not claim broadcaster
endorsement.

Every refresh fetches the mandatory blocklist before publishing a new snapshot.
Closed, replaced, adult and blocked channels are excluded. Playback candidates must
be public HTTPS HLS URLs and must require neither authentication parameters nor
custom user-agent/referrer headers. Bluefin adds no bypass headers, proxy or account
token and preserves the upstream stream URL, including its advertisements and
ordinary parameters. Regional blocks and unavailable broadcasts remain broadcaster
decisions. Directory inclusion is upstream-provided information, not independent
verification of every broadcaster's rights.

publicLiveDirectoryBrowse and publicLiveDirectoryPlan validate both device
switches before any cache or network access. Playback accepts only a stable exact
channel/feed ID, resolves it again against the current snapshot and checks public
DNS. A caller cannot submit a stream URL. The shared snapshot lasts at most five
minutes, respects shorter upstream cache directives, and is never used after
expiry or a failed removal-list fetch. One fetch is in flight at a time; response
bodies, rows, deadlines and pages are bounded. Cursors bind the snapshot and filter,
so a changed upstream lineup cannot silently substitute the next page.

Native request cancellation uses the existing free-library cancellation lease.
The public HTTP endpoint accepts the same strict anonymous operations without
cookies or account authority. Physical playback acceptance is recorded separately
from metadata availability and unit tests.

## Your own public playlists

Libraries & sources > Add a source also accepts an extended M3U live-channel
playlist. Saved playlists appear in the Live TV playlist control on Apple clients and retain the
same source switch, remove, search and paging controls as other added libraries.
The app reads at most 8 MiB and 25,000 entries per playlist. It resolves an exact
item against that playlist again before playing and offers no broadcast download.

Public HTTPS HLS, MP4, MP3 and AAC entries can play. Private addresses, credentials,
signed/token-only URLs and entries requiring VLC/Kodi/custom HTTP headers are
not turned into playable channels. Authenticated library/TV servers continue to
use Bluefin Connect with their existing account controls.
A media-segment HLS manifest is not treated as a channel list.
