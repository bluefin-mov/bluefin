# Bluefin GPUI navigation and test map

This inventory covers the shared view in this app, its two web entry points and handoffs to platform UI. The destinations are Rust view state inside one window. A shelf change does not create a browser history entry. Media, accounts, permissions, device capabilities and server responses determine which rows appear. The tables describe source behavior. The [test record](#test-record) separates executed checks from paths that still need verification.

## Entry and host boundaries

| Entry | Choices, transitions and exits |
| --- | --- |
| Static site at `/` | [Gate](site/index.html) → [boot](site/boot.js) → [profile](site/vault.js). Privacy opens a dialog with License, Fonts and Source code downloads. Close or Escape dismisses it. Startup checks secure top-level origin (bluefin.mov, localhost or 127.0.0.1), storage and browser features. Blocked states show address, update or storage guidance. |
| First visit | Create a passkey → system prompt → unlock, including a second prompt if creation returns a draft. Use existing passkey can initialize new local preferences. Returning visitors choose Unlock with passkey. Cancel, missing PRF support or unlock failure returns to the gate with a message. Opening loads the compressed Wasm module and removes the gate on success. Startup failure offers Reload. |
| Static session | Settings → Lock Bluefin flushes preferences and reloads. Reload, restored page and profile storage changes can require unlock again. Home → Add media or Settings → Sources → Add media from this device opens a multi-file picker. Cancel, unsupported selection or accepted files are separate outcomes. [Files](site/files.js) route video to Movies, audio to Music and M4B to Audiobooks under On this device. Successful import returns to Home. The tab holds the files until lock/reload. |
| Standard web | [index.html](index.html) starts GPUI directly, with loading, startup error and secure media worker status. Hosted paths ending in `/web/bluefin/gpui/` or `/web/bluefin/` can identify the owning library. `#discovery` can enter Search & requests there. Both web entries consume `#bluefin-connect=…` once and remove it from the address bar. A verified invitation opens Connect for confirmation. Static boot also strips other queries and fragments. |
| Desktop | [Launcher and render](src/lib.rs) open Home, normally 1180 × 760. Saved preferences override the `--television` layout default. An available runtime can attach its local owner automatically. Desktop uses native public clients, preferences, URL handoff and libmpv playback. |
| Browser and embedded Wasm | [Browser host](src/browser.rs) uses browser storage or unlocked static preferences, HTML media controls and host events. Ordinary web HLS needs native support. [Static HLS](site/streams.js) can use the bundled player. [Static catalog](src/static_catalog.rs) uses browser-limited publisher requests. Hosted reads can use the public read service. Cross-origin, codec and provider errors can prevent playback. |
| Apple and Android hosts | [Pairing](src/pairing.rs) detects the Apple URL scheme or Android host marker for native Connect. These hosts hide the shared Plex and manual credentials rows. [Attached libraries](src/attached.rs) can handle browsing, retry, playback, guide and account operations. An available attached Wasm host exposes Switch to Apple interface. Native screens beyond the handoff belong to their host. |
| Apple TV | [TV bridge](src/television.rs) starts with menu focus. Directions, Select, Menu, Play/Pause and Info map to arrows, Enter, Escape, Space and I. Menu at the idle menu can return to the host. Play/Pause in Search, YouTube, Podcasts, Books or Audiobooks can bring up native text input. Accept or cancel returns to the view. Native Connect, AVKit, publisher and YouTube handoffs depend on the host. Account reset can return to Home. |

## Menu and focus

[Shell](src/lib.rs) · [Layout](src/navigation.rs) · [Destination order](src/catalog.rs) · [Rail focus](src/surface.rs)

- **Bottom bar** starts with four destinations and an ellipsis in portrait, square or short layouts without a top bar. Left/Right wrap. Up or Down crosses to content.
- **Sidebar** appears in landscape at height ≥265 when the top bar is inactive. Height controls the number of visible entries. Up/Down wrap. Right crosses to content.
- Swipe the bottom bar or sidebar, drag with the mouse, scroll with the wheel, or hold Alt while pressing an arrow along the bar. These interactions move the bar without opening a page. Hold a destination for 350 ms and drag to reorder. Moving to an edge reveals more destinations. Releasing saves the order. Cancelling leaves it unchanged. The ellipsis or **All sections** opens the full list and editor.
- **Top bar** requires the top-bar preference, landscape and width ≥650. Width controls the visible pages, followed by More…, Search and Connect. Left/Right wrap, Down crosses and Up stays. A full-screen feature can hide the bar during rail focus.
- Moving along a menu changes focus. Enter/Space or click opens the target. Crossing to another focused page opens it. Tab, Escape or Back leaves menu focus without activating the pending choice. Connect requires activation. The sliding bar includes Settings. On a TV, Settings is in More. Explore live highlights Live TV.
- **More…** lists all 14 destinations below, including pinned ones. Up/Down select, Enter/Space opens, Up from the first row or Tab/Escape/Back returns to the menu. Move a row with ↑/↓ buttons, Left/Right or Alt+Up/Down. Order persists per device. Saved duplicates and unknown names are dropped, missing destinations appended and legacy Guide mapped to Live TV.
- **Reader** opens on the cover. Open with a left swipe, tap or Select. Swipe, tap a page edge or use the arrows to turn. Pinch or use the two size buttons to reflow text around the current position. Info includes access to the original text for reformatted Archive editions. Reduce Motion disables animated folds, transitions, and tab movement after release.
- **Global input** uses / outside editing or Ctrl/Cmd+F for Search when a higher-priority screen is inactive. Held Enter/Space is ignored. Text fields support platform input, composition, Left/Right, Backspace, Ctrl/Cmd+A and Ctrl/Cmd+V. Escape ends normal editing and retains the query. Enter, Down or Tab finishes editing. Settings uses Escape/Back to cancel and Enter/Down/Tab to commit and advance. Use Escape for keyboard return where a literal Back key has no binding.
- A new shelf clears query, selection, parent stack, detail, reader, category, source, rail focus and scroll position. Sort can carry across shelves. Back usually returns focus to navigation on the **current** shelf. Nested screens have their own return rules below.

## Destinations in default order

| # | Menu entry and Rust shelf | Sections and primary choices |
| --- | --- | --- |
| 1 | Home · Home | Featured selection, previous/next for rotating samples, connected and on-device rows by source label (including Continue Watching when supplied), public media by shelf, Film extras and Live TV & radio. Connect and optional Add media outside the top bar. A large non-top header provides All titles / Discover. |
| 2 | Movies · Movies | Featured film, Open movies, publisher or library rows, portrait posters, extras, playback and source links. Public records can also have Episodes and Music videos categories. |
| 3 | TV Shows · Series | Library rows → show → seasons or episodes → episode playback. Connect prompt when unlinked. |
| 4 | Live TV · Guide | Opens the schedule. Explore → Explore live (Live) → Live TV guide. See [Live TV](#live-tv). |
| 5 | Music · Music | Featured item, Artists → albums, Albums → tracks, Music videos, Playlists and rows by source. Play, Shuffle, Holiday songs and eligible Sing controls. |
| 6 | Sports · Sports | Competition tabs, scoreboard, sport and league directory, event, contest, play log, statistics and related broadcasts. See [Sports](#sports). |
| 7 | Books · Books | Featured book, search, subject shelves, editions, reader or publisher fallback. Sources prompt for country or Gutenberg access. |
| 8 | Audiobooks · Audiobooks | Featured recording, search, subjects, Unabridged classics, More to listen to, Chapters → track playback or publisher link. |
| 9 | Collections · Collections | Connected box sets and folders → child folders or titles. Connect when unlinked. |
| 10 | YouTube · YouTube | Recent uploads by topic, Your YouTube, search, pages and official playback or handoff. |
| 11 | Podcasts · Podcasts | Following, Science & nature, News & society, Video podcasts, Stories & culture and Language lessons. Show → episode list → playback. |
| 12 | Search · Search | Opens in text entry with category shortcuts. Typing filters locally. Search all catalogs or Return submits to the displayed providers. A connected library can also match titles as you type and authorize requests. Open a result, choose a credit, open a project and use Back to retrace the path. |
| 13 | Sources · Sources | Device public-library and live-TV choices. Also reached from Settings → Sources → Public libraries and live TV. |
| 14 | Settings · Settings | Device appearance, Connect, Sources, account, catalog access and conditional administration. |

## Shared browse, details and playback

[Content composition](src/data_flow.rs) · [Cards and details](src/cinema.rs) · [Library requests](src/instance.rs) · [Plex](src/plex_source.rs)

| State | Inputs and branches |
| --- | --- |
| Discover | Swipe horizontally within a rail and vertically between rows. Down enters rows. Left/Right move across cards. Up/Down retain the preferred column where possible. Up from the first row reaches the feature on wider screens when available, then navigation. Left at the first card and Tab/Escape/Back return to the menu, subject to the Explore live exception. A library edge can request another page. |
| Feature | Eligible unfiltered Home, Movies, TV Shows, Music, Books, Audiobooks and Podcasts show primary action and Details. Labels can be Resume, Episodes or Show episodes. Left/Right move choices. At Home another Right can rotate a sample. TV adds All titles outside Home. Enter chooses the focused action. Space on a rail or feature activates the title. |
| Cards and lists | Play, Read, Chapters and Browse covers activate directly. Their Info target shows details. A source-only cover opens details with a separate Open source action. A list row opens details and its button activates. I/Info opens details from the keyboard. Library folders preserve ancestors. Back/Escape or ‹ Back goes up. Plex titles can open Plex Web. Loading, Retry, Load more from your library, PageDown, attached retry and Manage sources depend on availability. |
| All titles | Use Discover / All titles where displayed. Choose All or a category, cycle All sources and available public sources (except YouTube and Podcasts), cycle Featured → Title A–Z → Creator A–Z, or select a row with Up/Down and Enter. Back/Escape/Left returns to Discover and resets sort and filters. Home and Search lists can group by media, People and Channels. |
| Details | Back/Escape closes. Down scrolls, Up resets scroll or closes at the top. Left returns from the secondary choice or closes. Right can select Source or Schedule, then Enter opens it. Enter on the primary or Space activates the title, subject to program recording rules. Description, attribution, metadata and progress depend on the item. Catalog requests have a separate panel. |
| Player | Starting playback can display a waiting overlay for a host session. The player shows title, frame or audio state, status and credits. Pause/Resume or Enter/Space toggles playback. Back/Escape stops, clears the queue and exits. Audiobook siblings can expose Previous chapter, index and Next chapter. Browser and native media controls vary by host. |

## Search, catalog details and requests

[Scope controls](src/search.rs) · [Public search](src/public_search.rs) · [Catalog](src/requests/catalog.rs) · [Request panel](src/requests.rs)

1. Open Search from the menu, a header Search button or a shortcut. Search starts in editing mode. Books, Audiobooks, Podcasts, YouTube and the guide have local fields. A podcast show also has episode search. Empty, searching, no matches, results, partial results and provider failure have separate states.
2. Above the first result, Up reaches the selected scope. Left/Right moves between **All, Movies, TV Shows, Music, People, My library, Artists, Albums, Songs, Channels, Sports, Books, Audiobooks, Podcasts, YouTube, Collections, Year, Genre, Studio**. Enter/Space applies. Changing to or from Year, Genre or Studio clears the term and reopens input. Year expects four digits. Down reaches extra actions when present, then results. Tab leaves the controls. Up/Escape/Back from controls returns to navigation.
3. Local words match title, creator/subtitle, source title, category and description. Connected library and metadata requests can follow typing. My library limits results to owned or connected sources. Year, Genre and Studio use compatible libraries. More results and More channels page the respective services.
4. The explicit online search action names the eligible combination of Apple Books, Apple Podcasts and Internet Archive. The supported origin, scope, nonempty query (up to 120 bytes), region and enabled sources determine availability. More online results and Retry unavailable catalogs can follow. Apple entries can link out. Reviewed shows can open episodes. Archive entries can open a reader or chapters.
5. Catalog Details offers Back, Read more / Show less for long text, an exact match in my library, Request options if issued, valid regional provider links, related titles or people, More credits and Search this title. Following a credit pushes detail history. Up/Down selects controls or scrolls expanded text. Enter/Space chooses. Left/Escape/Back unwinds history or closes.
6. Request options → select any required choices such as seasons → confirm authorized use → Submit request. Changing a choice clears confirmation. Back cancels selection before submission. Sending blocks duplicate submission. Receipt can mark Already requested. On uncertain status, check the library before retrying. Acquisition and approval occur outside this view.

## Live TV

[Guide](src/guide.rs) · [Public directory](src/channels.rs)

- Without live TV or a connected source, Sources, Enter or Right opens public source settings. Otherwise the local-time grid shows two half-hour slots below 580 px and four on wider displays. Up/Down selects channels. Near the end it can fetch more. More public channels and Load more channels are separate actions.
- Up from the first channel focuses Now. Toolbar order is Earlier, Now, Later, Favorites / All channels, Explore, Search, Refresh. Left/Right selects, Enter/Space applies, Down returns to the grid and Up/Tab/Back/Escape goes to navigation. Narrow screens place Search below the row and normally hide Refresh. The narrow keyboard toolbar ends at Search.
- Left/Right changes time by 30 minutes. At Now, Left first focuses the channel star. Right leaves the star, another Left goes earlier. Select on the star or F/I/Info toggles the favorite. Public favorites are local and connected favorites belong to the account. Home/N returns to Now, S edits search, R refreshes and E opens Explore live.
- Select a channel, a currently airing program or a gap at Now to tune. Other listings open program details. A matching future library listing can offer Record this program. Other states include scheduled, no longer upcoming and recording unavailable. Public directory playback requires a fresh channel lookup. A missing schedule need not prevent live playback.
- Explore live groups television and radio cards by category and offers more public channels when available. ‹ Live TV guide, Back or Escape restores Guide. Left with no focused card also returns. Guide Back/Escape/Tab returns to the menu.

## Sports

[Navigation and data](src/sports.rs) · [Controls](src/sports/view.rs) · [Field view](src/sports/field.rs)

- The first favorite opens its board. Default tabs are NHL, NFL, NBA, College football, Men’s college basketball, Women’s college basketball, MLB, WNBA, Premier League and MLS. Select a tab, move to an earlier/later date, choose Today, pin/unpin the competition or Refresh/Retry.
- More… here opens the sports directory. With no favorites the directory is the starting page. Edit favorites → move up/down or Unpin → Done. All sports → sport → competition → scoreboard, or toggle its favorite. Up to 64 unique favorites are retained.
- Select an event, then a contest or session where offered. Detail can show participants, status, scoring segments, field positions, Play-by-play with Newer plays / Older plays, Team statistics and Listed for this event. Broadcasts in your library can open playback or program details. Previous/Next pages provider results. A failed page can offer Refresh from first page. Empty, stale, partial or unsupported feeds have separate messages.
- Arrows move among actionable cells and readable rows. Enter/Space selects, Left in column zero or Back/Escape pops history, then goes to navigation at the root. Up at the top or Tab returns to navigation. Scores can refresh while the focused event stays selected.

## Books, audio and video

| View | Directions and conditional controls |
| --- | --- |
| [Books and Audiobooks](src/editions.rs) | Gutenberg shelves include Adventure & fantasy, Gothic & supernatural, Crime & mystery, Shakespeare on stage, Love & society, Family & historical fiction, Ideas & reference and More to read. Gutenberg requires US eligibility. Archive subjects are All subjects, Fiction, History, Poetry, Mystery, Adventure, Science Fiction, Fantasy and Romance. Changing subject replaces that format’s Archive results. Load more / Retry or PageDown can fetch additional works, up to 120 per format. Unsupported editions can retain Open source. |
| [Reader](src/reading.rs) | Read → loading → paginated complete text, or Try again / Open source. Prev, Left, Up and PageUp go backward. Next, Right, Down, PageDown, Enter and Space advance. Home/End selects first/last page. Info or I toggles credits. Enter on credits opens the publisher. Back/Escape dismisses credits first, then returns to the library. |
| [Shuffle](src/shuffle.rs) | Up from the first song or feature reaches Shuffle and Holiday songs on/off when songs exist. Left/Right selects, Enter/Space applies, Down returns to songs and Up/Tab returns to the menu. Shuffle queues up to 160 eligible loaded tracks. The holiday preference affects new shuffles, with a no-songs state. Direct selection remains possible. |
| [Sing](src/sing.rs) | Eligible music player → Sing or S. Left/Right wraps controls. Up/Down selects lyrics, Enter activates a control or seeks a timed line, Space toggles playback. Follow lyrics resumes tracking. Paste LRC imports local timed lyrics when available. Prepare in library / Cancel preparation depends on track support and duration. Choose Backing, lead percentage, Original or center reduction. Supported layouts expose sliders, others have presets. Minus, plus and equals adjust by five. Monitor mic and Stop mic are conditional on Linux, Windows or supported Wasm playback. Wasm also has Cancel mic while permission is pending. Close Sing, S or Back closes the panel before exiting playback. |
| [Podcasts](src/podcasts.rs) | Browse the [reviewed index](src/podcasts/shows.rs) or filter by text. Show episodes opens a supported show. Search episodes, Clear Search, Play Latest for dated episodes, Follow/Unfollow and Back depend on show state. Following moves eligible shows to the front. Up from the first episode reaches controls, Left/Right selects, Enter/Space applies, Down returns to episodes and Up/Tab goes to navigation. Back restores the prior query, filters and position. Episode audio/video comes from supported publishers. |
| [YouTube](src/youtube.rs) | Browse recent uploads, Refresh uploads, Your subscriptions, Account & Premium, Your library, Watch history or Open YouTube. Filter by title, channel or topic, or paste a link. Depending on host and session, Browse in Bluefin / Search YouTube in Bluefin, Next page, Previous page, Open on YouTube and Search on YouTube can appear. Desktop and native hosts can open the provider directly. |
| [Web YouTube dialog](youtube.js) | Close, Watch on YouTube, YouTube Terms, privacy link or Continue. Consent precedes the eligibility check. Approved videos can use the official embed. Denied or undersized playback retains the external link. Cancel, hide, page exit or an incompatible resize can dispose of the player. |

## Sources and Settings

[Public choices](src/lib.rs) · [Settings pages and actions](src/settings.rs) · [Discovery access](src/settings/discovery.rs) · [Server editor](src/settings/discovery/editor.rs)

**Sources in More** controls public choices on this device. Up/Down moves through Public libraries, Free live TV & radio, Not selected, United States, individual library switches and Refresh source choices. Another stored country can be displayed. Enter/Space applies. Left, Tab, Escape, Back or Up at the first row returns to navigation. The US catalog in this run listed Blender open movies, Incompetech, DVIDS public-service media, ccMixter, LibriVox, Library of Congress films, Wikimedia Commons, Internet Archive collections, Project Gutenberg and Radio Browser. Each can show an eligibility reason. Public directory enablement and broadcaster region come from existing host preferences.

**Settings** has a separate Sources submenu. Up/Down selects rows. Enter/Space acts on an actionable row. Left/Back/Escape returns one level or goes to navigation at the overview. Tab outside editing or Up at the first row reaches navigation. Click/tap uses the same row actions. Leaving Settings clears the editor.

| Page or state | Choices and destinations |
| --- | --- |
| Overview | Bluefin Connect, Sources, current library/account and Refresh library when connected, Navigation (landscape sidebar/top bar), Glass mode on/off, optional Lock Bluefin or Switch to Apple interface, conditional inventories and configuration groups, Sign out for a non-local session. Refresh returns Home. Signing out can restore an existing local library. |
| Bluefin Connect | Enter a code or paste an invitation → Connect, or Show my QR code → one-time code, Full-size QR / Show fin, Stop sharing this code. Static also offers Open QR image (PNG/JPEG up to 8 MiB), Copy invitation link and requires a full invitation for claiming. Pending, connecting, failed and linked states can expose Resume connection, Refresh connection, Open library and linked peers. Opening a library requires its own approval. Back goes to Settings. |
| Settings → Sources | Add media from this device on static, Bluefin Connect, On this device when available, Add a media folder for an active local admin, Public libraries and live TV → Sources shelf, Search & requests, Plex, Manual sign-in and conditional This Bluefin library (legacy account). Login, Plex and discovery return here. |
| Manual sign-in | Library address → Continue → server check → Username and Password → Sign in, or Create administrator for an unconfigured instance. Local login uses a known origin. A changed address needs checking again. Success opens Home or returns to Search & requests if launched there. |
| Plex | Get a Plex PIN → approve at plex.tv/link → Check connection or Get a new PIN → choose available server → Add to library → Home. Waiting, no eligible servers and error states are possible. Disconnect Plex returns to Sources. |
| Search & requests | Guest → sign in to this server when offered or Bluefin Connect. Connected → checking, unavailable, unverified, search only or search and requests → Refresh access. Eligible administrators can open server settings or the web dashboard. Other accounts receive guidance. |
| Hosted web administrator | Manage custom connection requires the separate web-admin build and an eligible same-origin HTTPS administrator. Saved connection and revision → Enable connection, Offer in client apps, Service address, Allow HTTP to private IPs, viewer session or New service API key, Remove saved key / Undo key change, Reload from server. Connected accounts → Add account / existing account → choose Bluefin account → existing service account ID → Search and dependent Requests → Apply to draft / Remove access / Cancel. Review changes → Continue editing or Confirm and save. Back can discard changes. Stale or conflicting state requires reload. Static and web-admin builds are mutually exclusive. |
| Administrator inventory | Libraries lists locations and offers Add a library folder or Scan libraries. Add a library → Library name, Media type (Movies, TV shows, Music, Books, Home videos or Mixed), Folder on this Bluefin instance → Add and scan. Users, Devices and Plugins list records. Scheduled tasks offers Run for eligible idle tasks. |
| Administrator configuration | General, Playback & transcoding, Metadata, NFO metadata, Live TV & recordings, Network and Branding. Each endpoint supplies its own fields. Allowed booleans toggle, permitted numbers and short single-line strings edit, arrays display counts and sensitive fields are excluded. Save changes appears on edits and rechecks the server before and after saving. Back abandons the draft. |

## Test record

Linux, 2026-12-16, from this app directory. The totals describe this run and include the [seven new regression tests](src/navigation_audit.rs).

| Command | Result |
| --- | --- |
| `cargo +1.100.1 test --offline --locked --features render-tests --lib` | 103 passed, 0 failed, 21 ignored. All 7 navigation audit tests passed. |
| `node --test tests/*.test.mjs` | 9 passed, 0 failed, 0 skipped. Node 26.13.0. |
| `rustfmt +1.100.1 --edition 2024 --check src/navigation_audit.rs` | Passed. |

Append `navigation_audit` to the Cargo command for the focused sweep. Append `-- --list` for the current Rust inventory or `-- --ignored --list` to list opt-in tests without running them. This run used the prebuilt Linux GPUI and mpv library paths.

### What ran

| Coverage | Checks and limits |
| --- | --- |
| New menu sweep | GPUI headless windows dispatch key-down events to the focused root and draw after each key. Bottom bar 390 × 844 has 5 direct entries, sidebar 1180 × 760 has 11 and top bar 1280 × 720 has 9. Each sweep checks the expected visible order, wrap in both directions, deferred activation, each direct entry, all 14 More rows, destination state and Escape back to navigation. Search and Connect require an extra exit. |
| New branch checks | Directional crossing from each layout, canceling a pending menu choice, card identity through Info and Back, Guide toolbar → Explore → Guide and channel search, all 19 search scopes, Settings → Connect and field cancellation, guest Search & requests, Plex and Manual sign-in with address cancellation, then every US public source focus position through Refresh. No settings writes or form submissions in this sweep. |
| Existing layout and interaction | [Touch tests](src/touch_tests.rs), layout, cinema, texture and root tests cover axis ownership, cancellation, first tap, delayed artwork, visible ranges, details, TV feature and distant column restoration, All titles, remote scope and shuffle focus, saved order, rail fit and Unicode input. |
| Existing data and action tests | Catalog, editions, previews, public search and reader validate rights, identities, pagination, matching and text boundaries. Guide and channels exercise schedule windows, channel admission and a test timer submission. Sports checks fixture scores, order, field positions and game return. Podcasts, shuffle, Sing and YouTube test grouping, controls, eligibility, timing, links and pagination. |
| Existing account tests | Attached library, local owner, pairing, settings, discovery and requests cover projected items, roles, editor rules, protocol fixtures, session scope, offer matching and confirmation. These fixtures do not certify a live server. |
| JavaScript | [Sing audio](tests/sing-audio.test.mjs) covers signal and microphone lifecycle. [Static provider](tests/static-provider.test.mjs) checks bounded anonymous requests. [YouTube](tests/youtube.test.mjs) checks transport, host handoff, consent, dismissal and unavailable embeds with test doubles. |

### Gaps and opt-in tests

- The new sweep freezes data reconciliation against a bundled US catalog. It checks route and focus state, including on empty pages. It does not verify that services filled those pages, compare pixels, check every pointer target, measure clipping or test every viewport, locale, saved order, appearance or accessibility mode. It does not persist reorder, preference or favorite changes.
- **21 ignored Rust cases** cover layout capture (1), cinema artwork (1), Sports capture and court geometry (2), publisher books and editions (3), previews (1), reader (2), online search and Archive audio (3), podcasts (3), catalog credit navigation (2), launcher owner (1), local runtime settings (1) and Sing acceptance (1). They variously require WGPU, publisher connectivity, an isolated profile, test origins, runtime, media or audio support. See the individual ignore annotations and [Sing harness](test-sing.py).
- [Static browser integration](tests/static-browser.mjs) was not run here. It needs a packaged static build, Playwright and Chromium with a virtual authenticator. It covers privacy, passkey cancellation, enrollment, reuse, lock/reopen, tampering, idle traffic and optional local-file playback. The JavaScript unit tests do not execute this flow.
- Real passkeys, QR exchange, Plex approval, library credentials, live requests, DVR, administration writes, actual streams, hardware audio/microphone, physical remotes, mobile keyboards, native handoffs and packaged device builds remain unverified by this run. External provider pages and device-specific screens beyond the shared app are outside this inventory.

## Static browser checks

The static build starts with a passkey. The Home toolbar groups Add media,
Search and Connect. Discover shows feature art and rows. All titles switches
to the list. Tap a cover to open its primary action or the adjacent information
control for details. In More, Edit exposes drag reordering and movement arrows.
On TV, Left and Right reorder the selected section.

The opt-in [media matrix](tests/media-matrix.mjs) uses an isolated browser
profile, a virtual authenticator, the staged production files and real
publisher responses. It checks a book page round trip, audiobook and podcast
transport, a video podcast, a live channel and sports scores. It does not
exercise a private NAS, real microphone, phone camera or physical remote.
