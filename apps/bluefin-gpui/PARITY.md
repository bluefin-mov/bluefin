# bluefin.mov and the Apple apps

Browser and simulator observations, 17 December 2026

The [navigation map](NAVIGATION.md) lists screens, controls, choices and exits. This comparison separates opening a page from using a service on that page. Tests used disposable profiles, synthetic credentials and test media. No personal library or device identity was used to test a public connection.

## Opening the app

The website unlocks its local profile with a passkey, then loads the [verified player](site/startup.js). This release transfers 10.8 MB on a cold start. The progress indicator counts incoming bytes and names the preparation and graphics stages. A stalled download retries once after 12 seconds without data. The browser checks size and SHA-256 before use, including on cache hits. Only the public player binary goes in this cache.

If a download fails, **Try again** keeps the unlocked profile. If graphics initialization fails, **Lock and reload** starts a fresh document. Reloading an older open tab picks up the new launcher. Keep site data intact to retain local keys and grants.

The [iPhone and iPad host](../bluefin-apple/Sources/GPUIWebHost.swift) bundles the GPUI player in WebKit. Both web launchers now wait for the drawing surface and input bridge. [Apple TV](../bluefin-apple/Sources/GPUITelevision.swift) runs the Rust view through Metal with remote focus and native presentation. Apple devices use [native authentication](../bluefin-apple/Sources/NativePasskey.swift) and device storage. A synced passkey alone cannot reconstruct another device’s local profile or authorize a library.

## Screen and feature comparison

| Sections | Public site | Apple apps and limits |
| --- | --- | --- |
| Home, Movies | Rotating features, portrait browsing, detail artwork, local files and public titles. The floating menu accepts the first tap during a fling. | Shared GPUI navigation. The [native library bridge](../bluefin-apple/Sources/GPUILibrary.swift) presents permitted video through AVKit. Artwork and title logos depend on the record. |
| TV Shows | Same Discover, poster layout, primary action and All titles as Movies. Details opens episode selection. The Internet Archive source supplies a public collection. | Shared GPUI browsing. Connected seasons and episodes depend on the selected library. |
| Collections | When unlinked, search for franchises, set up public search, connect a device or open library sources. | Connected box sets depend on the selected library. |
| Search | Local matches, explicit public catalog searches, credits, filmographies and regional offers where supplied. | Connected discovery and requests require the owning service and viewer permissions. A store search link does not verify availability. No purchase or live request was submitted. |
| Live TV, Sports | Public schedules, logos, scores and playback where the publisher allows browser access. | Native hosts can also use authorized library broadcasts and recording operations. Schedule gaps and stream restrictions remain possible. DVR writes were excluded. |
| Music | Now Playing, mini player, shuffle, verified quality when known and music-only [Karaoke](SING.md). | Output and mixing depend on the player. Timed lyrics need matching data. Center reduction can soften instruments. Isolated vocals need suitable stems. |
| Books, Audiobooks | Eligible editions open in the paginated reader. Authorized recordings open by chapter. | Shared reading and transport controls, with host limits on document size and publisher access. |
| Podcasts, YouTube | Supported podcast episodes play in the app. YouTube embeds require consent and eligibility. | Native viewers and external handoffs depend on service policy. Provider restrictions can require opening the original app. |
| Sources, Settings | Local public choices, glass and navigation preferences, Connect and eligible server management. | Apple hosts use native Connect and account storage. The desktop runtime can run a library server. The static site does not host an always-on server. Some administrative tools open the owning server’s dashboard. |

[Browser output](site/playback.js) uses available system sharing, AirPlay or Remote Playback interfaces. Chromecast availability depends on browser and receiver support. Native car integrations run outside the web page. Physical routes, CarPlay, Android Auto, microphones and signed desktop installers were not verified in this release.

## Web pairing

[The browser controls](site/README.md#checking-the-hosted-app) use a selectable
code field, local QR import, PNG download and a double confirmation for
short codes. The short-code flow requires both screens to be online for
the comparison. A complete invitation can be saved and resumed.

## Earlier verification on release `71dde0fbde1f5feb1a115113`

- **Live site** — All 47 deployed files matched the release. Chromium with disposable virtual passkeys reached all 14 sections. A throttled cold start took about 11 seconds and a warm start about 2.5 seconds, including a 1.2-second test wait in each. The warm start made no player download. An isolated Apple WebKit view reached the canvas and input bridge. These observations do not establish the exact cause of a stall on an individual phone.
- **Playback** — Separate live checks used real publisher responses for a book, audiobook, audio podcast, video podcast, live channel and sports boards. Generated music and lyrics exercised local playback and Karaoke. The navigation-only sweep blocked outside providers.
- **Connect** — Fresh profiles without libraries generated scannable QR images offline. Both QR and typed codes paired on the live site. Relay exchange requires brief overlap online. In a separate [three-browser test](tests/static-mesh-handoff.mjs) with the same release and a disposable server, the third browser reopened and decoded video after the other two closed. Signing out revoked its session. Each library grant required authorization. A peer link never grants unrestricted access to every connected service.
- **Apple** — 51 iOS simulator checks and 19 tvOS checks passed, including the opt-in playback smoke test and [remote UI test](../bluefin-apple/TVUITests/GPUIRemoteTests.swift). The builds combined current Swift and rebuilt GPUI with the existing build 124 simulator Rust bridge. Buttons and holds used XCUIRemote. Pan recognition used synthetic input. These results do not cover physical Siri Remote swipes, mobile carrier conditions or installed app updates.
