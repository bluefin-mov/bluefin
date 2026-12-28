# Bluefin Remote engineering and release review

Reviewed 27 December 2026. Scope is the development checkout and the public
terms linked below. The service review uses US materials where identifiable.
The legal screen covers selected US and EU issues. The operator, launch
countries, account plans, partner agreements, releases and store decisions
remain unverified. This is an engineering assessment, with no legal
certification or assurance against claims.

**Release recommendation — keep Remote in testing.** Generic access to a
computer the user controls works in the tested configurations. There is no
basis here to market Bluefin as an authorized replacement player for the
subscription services below. Unreliable startup and unqualified clients also
prevent a performance or cross-platform release claim.

## What actually happens

| Path | Media, control and trust |
| --- | --- |
| More → Remote and Settings → Remote | Independent of Sources, with no library login required in the shared UI. A user must initiate a connection. |
| Linked devices | Sign in on both devices with the same personal passkey on the same origin. Select a saved Bluefin Connect peer. The passkey-enabled web app requires mutual proofs bound to both device IDs, direction and the current connection. A library grant cannot substitute for the proof. The legacy viewer URL only links back to the app. |
| Device names | Opening Remote makes a bounded lookup over existing Connect routes. Only after mutual passkey verification do devices exchange a platform category. Discovery consumes the channel. A local nickname in encrypted preferences is indexed by the complete endpoint and certificate and carries no authority. |
| Bluefin preview | The visible, unlocked host can transmit the GPUI canvas after choosing **Show Bluefin preview** for this call. It includes visible app information. A separate video type carries no audio or input permission. Changing to a desktop requires a fresh desktop key frame. |
| Browser desktop viewer | A VP8 WebCodecs decoder can render into a canvas when writable media tracks are missing. The canvas path supports pointer and keyboard control when authorized and has no audio playback. Hosting still requires screen capture and encoding APIs. |
| Desktop hosting | With local approval the Rust helper and browser bridge keep a display open across viewer disconnects until stopped. The host stays visible. Each new call requires the same channel and pin checks and a host click to share the approved display with that caller. A disconnect releases held input. Stop hosting, lock the app or retire the journal to release the selection. |
| Bluefin controls | An unlocked, visible host must choose **Allow Bluefin controls** for this call. A notice offers Disconnect. The peer can select Home, Movies, Series, Music or toggle existing playback. The host checks the live route again before dispatch. No text entry, system input or screen access is granted by these commands. |
| View only | The sending browser requires a user-selected screen or window. In this testing build, Connect carries the encoded stream on the authenticated channel. Browser iroh routes encrypted traffic through a relay. Switching applications on the sender can leave capture running. Disconnect or stop sharing to end capture. |
| Linked desktop control preview | After both proofs, the host can explicitly authorize keyboard and mouse on a single full monitor. The [desktop app](desktop/APP.md) bundles the native helper and requires local approval. The browser extension is optional for the separate browser setup. The v5 channel binds host permission frames to both endpoint IDs and the TLS exporter with ML-DSA-65 and Ed25519. It admits typed input only after the host grants control and starts sending video. Removing the peer or ending capture closes control. Desktop applications and files are accessible while control is granted. See [setup and boundaries](desktop/host/README.md). |
| Static browser desktop | Moonlight Web accepts a manually entered, canonical HTTPS Desktop link. Rust issues a single-use review tied to its origin and the exact desktop selection. Review alone makes no gateway request. The user can visit the gateway sign-in or open a sandboxed stream. Browser session isolation may prevent embedded sign-in. The gateway can observe input and controls host and app mapping. |
| Regular self-hosted web build | An operator can pin one Moonlight Web stream at a separate HTTPS sibling origin. Its sign-in is external to the embedded stream. The static build ignores this setting. The browser sandbox constrains the frame. The gateway still has access to the desktop and input. |
| Android and Android TV, iPhone, iPad, Catalyst, visionOS | A user reviews the destination for a Moonlight Web Desktop link. This opens an isolated browser surface without a Bluefin library bridge. The site executes its own code. Browser data clearing does not guarantee server logout or prevent all third-party network requests. |
| Linux, Windows and macOS Rust desktop | Sign in to Moonlight Web over HTTPS and receive H.264 and Opus over WSS. Compressed packets are repackaged in memory for libmpv. No second video encode. Bounded queues, limited input, focus-loss disconnect and a video deadline. |
| Apple TV | Direct HTTPS/WSS gateway client with AVFoundation, stereo Opus and directional, select and play/pause input. It requires an interactive gateway. |
| Other TV clients | No verified Remote receiver for Roku SceneGraph, Tizen, webOS, Vega or the other vendor TV projects. Their existing media-player tests do not certify desktop support. Do not offer a nonfunctional Remote control or substitute a provider proxy. Watch and car companions are outside the desktop viewer scope. |

The computer can run software the user chooses. Hardware ownership by itself
does not confer content rights. Bluefin cannot tell whether a given frame is
licensed, whether everyone shown consented, or whether a gateway app ID
represents a desktop. A publisher can block video or audio while the rest of
the desktop still works. Accept the block. There is no provider-specific
Remote mapping, sign-in automation, DRM fallback, ad removal, region masking,
provider token forwarding, recording or public rebroadcast feature.

## Provider decisions

Keep official playback and Remote separate. The following rows describe
what Bluefin should offer. They do not purport to decide every private use
of a remote computer. Plan, country and device restrictions can differ.
Where specific permission has not been verified, default to a permitted
official destination. Require written approval or an applicable documented
grant before adding any provider-specific embedded experience.

| Service and primary reference | Finding and product decision |
| --- | --- |
| [Netflix terms, usage rights and restrictions](https://help.netflix.com/legal/termsofuse) | Account and household limits, limited use rights and protection of the service and its controls. No Netflix stream extraction, special desktop launch or promise of mirrored playback. |
| [Hulu, Disney+ and ESPN subscriber agreement](https://www.hulu.com/subscriber_agreement) | The content restrictions expressly cover transmission, rebroadcast and DRM interference. Use approved playback. No assurance that sending a screen to a second device qualifies. |
| [Paramount+ terms](https://legal.paramount.com/us/en/pplus/termsofuse) | Preserve the provider player, its surroundings, access controls, ads and location checks. No player substitution or isolated feed. |
| [HBO Max regional hub](https://www.hbomax.com/terms-of-use) and [US Spanish terms](https://www.hbomax.com/terms-of-use/es-us) | The US material restricts copying, framing and transmission and limits downloads. The US English text could not be verified directly in this review. Check the governing language and plan before release. |
| [Prime Video terms](https://www.primevideo.com/help?nodeId=202095490) and [Peacock terms](https://www.peacocktv.com/terms) | Restrictions on use, transfer and protections apply. A rental, download or purchase does not establish a right to relay it through Bluefin. |
| [YouTube terms](https://www.youtube.com/static?template=terms), [paid services](https://www.youtube.com/t/terms_paidservice) and [API policies](https://developers.google.com/youtube/terms/developer-policies) | Offer the official player only where embedding is allowed, or an official link. Preserve identity, ads, controls, eligibility and playback restrictions. No stream URL extraction, audio separation or substitute player. Recheck API disclosure, child-directed content, attribution, deletion and quota obligations separately. YouTube Music and YouTube TV do not inherit an embed grant from a public video. |
| [Spotify user guidelines](https://www.spotify.com/us/legal/user-guidelines/) and [Developer Policy III–IV](https://developer.spotify.com/policy) | No Remote playback SDK, audio relay or mixing. Section III.9 narrowly addresses user-directed personal data or metadata of the user's own playlists. The web and Apple transfer flows now require ownership for playlists, including saved transfer references, and omit the collaborative-read scope on new authorizations. Liked Songs uses the current-user endpoint. Existing grants may need revocation and reauthorization. Confirm the saved-song interpretation, restrictions on combining services, child access, attribution, data lifecycle and the registered app's access before release. |
| [Apple Music and Apple TV services](https://www.apple.com/legal/internet-services/itunes/us/terms.html), [developer agreement](https://developer.apple.com/support/terms/apple-developer-program-license-agreement/) | Keep approved MusicKit activity within its consent and playback rules. Never capture MusicKit output as a feature. Check the accepted developer agreement, subscription, branding and permissions for each integration. |
| [TIDAL](https://tidal.com/terms), [Deezer](https://www.deezer.com/legal/cgu), [Qobuz](https://www.qobuz.com/us-en/legal/terms) and [Amazon Music](https://digprjsurvey.amazon.com/csad/help/node/201380010) | These have separate consumer, subscription and device conditions. No authorization to build a combined player or re-stream their catalogs was established. Use the official destinations. |
| Other providers, channels, games and sports | Treat every unreviewed service or territory as unapproved for in-app remote playback. Examples include Fubo, Sling, DAZN and league passes. Keep official handoffs subject to review of deep-link rules, data and artwork licenses, blackouts and branding. Do not infer rights from a catalog result. |

The service list is open-ended. For each new integration record the legal
entity and country, effective contract and accepted API terms, exact capability,
grant, device and store scope, ads and DRM requirements, data retention,
approval evidence, owner and review date. Disable the integration if its grant
expires. Recheck on contract, service, SDK, region or distribution changes.

## Legal and distribution checks still required

* **Copyright and permission.** In the US distinguish ownership of an object
  from copyright under [17 USC 202](https://www.law.cornell.edu/uscode/text/17/202).
  Assess copying, distribution, public performance and display under
  [section 106](https://www.law.cornell.edu/uscode/text/17/106) and the
  [definitions in section 101](https://www.law.cornell.edu/uscode/text/17/101).
  A private one-to-one session does not automatically constitute a public
  performance. Facts, statutory exceptions and contract restrictions matter.
  Review access controls, circumvention tools and narrow exceptions under
  [section 1201](https://www.copyright.gov/title17/92chap12.html).
  For EU markets check national implementations of
  [Directive 2001/29/EC, articles 2, 3, 5 and 6](https://eur-lex.europa.eu/legal-content/EN/ALL/?uri=CELEX%3A32001L0029).
* **Access and privacy.** Obtain permission for the host and for any screen,
  audio or communications captured. Review [US computer access law](https://www.law.cornell.edu/uscode/text/18/1030),
  [interception rules](https://www.law.cornell.edu/uscode/text/18/2511),
  state consent rules and local equivalents. Inventory relay and gateway
  operators, IP addresses, device metadata, session identifiers, cookies,
  clipboard exposure, logs, data locations, recipients, deletion and retention.
  Distinguish purely household activity from operator processing. Where
  applicable assess [GDPR articles 2, 5, 6, 13, 25, 28, 32 and 44](https://eur-lex.europa.eu/eli/reg/2016/679/oj/eng),
  local tracking rules, workplace and children's privacy. Reconcile the Apple
  privacy manifest, store labels and Play Data safety form with release traffic.
* **Store classification.** [Apple guidelines 4.2.7, 4.5.2 and 5.2](https://developer.apple.com/app-store/review/guidelines/)
  distinguish general screen mirroring from mirroring particular services.
  A configured stream can point at an individual app. Bluefin cannot enforce
  computer ownership, LAN topology, app mapping or host-only account creation.
  If classified as a specific-service client, the LAN, user-owned host,
  host execution, account management, interface and cloud-client conditions
  require separate verification. Resolve classification before shipping,
  or omit that mode from the affected distribution. Supply review evidence
  and provider authorization where required. Check Google Play
  [network abuse](https://support.google.com/googleplay/android-developer/answer/9888379?hl=en),
  [user data](https://support.google.com/googleplay/android-developer/answer/10144311?hl=en)
  and [intellectual property](https://support.google.com/googleplay/android-developer/answer/9888072?hl=en)
  requirements. Review TV stores, regional distribution and age ratings separately.
* **Software and codecs.** Sunshine and the Moonlight Web gateway are separate
  installations. No distribution of those binaries is required by this design.
  Review [Sunshine](https://github.com/SunshineStream/Sunshine),
  [Moonlight Web](https://github.com/MrCreativ3001/moonlight-web-stream),
  [mpv build options](https://github.com/mpv-player/mpv/blob/master/Copyright),
  [FFmpeg](https://ffmpeg.org/legal.html) and all shipped runtime libraries
  against the exact artifacts. Preserve upstream attribution. Resolve GPLv3
  sections 5–6, modification notices, corresponding source, build scripts,
  installation information where applicable and store restrictions. Verify
  H.264 patent licensing and encryption/export requirements per market.
  The client notice indexes now cover the package names and versions in all
  eleven default-feature Apple and Android Rust graphs checked. The review
  added 78 distinct package versions and nine original notice files. The
  checkout's docs/legal/bluefin-clients/UNRESOLVED.md records incomplete
  license grants, changed dependency inputs, native binary provenance and
  final packaging work. Passing resource tests cannot close those issues.

## Technology and operational choices

[Moonlight](https://moonlight-stream.org/) is the client family for Sunshine.
[Moonfin](https://github.com/Moonfin-Client/Roku) is a media client. The current
gateway protocol target is [Moonlight Web 3.1.1](https://github.com/MrCreativ3001/moonlight-web-stream/releases/tag/v3.1.1).
The gateway terminates the stream and must be trusted. Its first login can
create an administrator. Provision it privately, disable first-login creation
after setup, use a dedicated restricted account, verify the desktop ID, require
trusted HTTPS, protect host-only cookies, minimize logs, check ICE servers
and keep both services private. Lock the computer after use. The native Rust
and Apple TV clients request logout on disconnect. Closing an embedded site
cannot guarantee remote logout. See [setup](README.md#remote).

Use browser [screen capture](https://www.w3.org/TR/screen-capture/) and
[WebCodecs](https://www.w3.org/TR/webcodecs/) over Bluefin Connect
for attended sessions. Keep browser prompts, native decoders and lifecycle
controls in the platform layer. Rust handles desktop transport and packet
processing. WASM is useful for shared UI and state. Moving decoded frames
through WASM or webhooks adds work. Webhooks may convey optional lifecycle
events after a separate privacy review. VMs and microVMs can isolate ordinary
workloads but still require capture, encoding and a licensed playback path.
[RustDesk](https://github.com/rustdesk/rustdesk) would introduce a separate
trust, protocol, license and update surface. No benchmark establishes it as
faster here. No alternative technology supplies additional content rights.

## Verification and performance

### December 27 follow-up

* The browser viewer now waits for a picture before enabling sound or
  clearing its startup timer. The sender still needs the browser's screen
  picker. Chromium and WebKit exercised startup and teardown with generated
  pixels. In ten paired Chromium trials with local signaling, median time
  from the simulated screen selection to the first displayed frame fell
  from 542 ms with periodic polling to 225 ms with immediate notification.
  This excluded human interaction, relay setup and the public network.
  A separate Rust loopback test exercised a full 16 KiB offer and answer
  exchange after pairing, with a short answer and no game permissions.
* The Rust client checks for recent decoded video before accepting and
  transmitting input. It stops accepting input after one second without a
  fresh frame and ends the stream after twelve seconds without video.
  Changing the account clears the password. Losing window focus or hiding
  the desktop viewer ends the session.
* A packet-processing benchmark reused 120 generated 720p frames across
  six alternating runs of 12,000 packets per implementation. The packets
  matched byte for byte on the initial comparison. Median CPU time per
  packet fell from 19.694 to 2.538 microseconds using memchr to locate
  H.264 start codes. This measures only the mux.
* Three new Linux pairings under heavy CPU load used the same isolated
  software-encoded setup described below. Two delivered a decoded frame
  after 2.19 and 3.13 seconds and then averaged 20.2 and 14.0 fps over
  five seconds. One delivered audio without video and disconnected at
  the video deadline. All three logouts returned 200 and all three old
  sessions returned 401. Startup reliability remains a release blocker.

### December 26 baseline

* The browser checks use synthetic surfaces and exercise viewer startup,
  cancellation and peer teardown. The full Android app reached both navigation
  routes on phone and TV emulators. A standalone iPhone simulator build of
  the actual SwiftUI viewer exercised URL rejection, error clearing, origin
  review and cancellation. Apple type checks covered iOS, tvOS, visionOS,
  Catalyst and macOS. The macOS desktop route uses Rust. There is no physical
  device, signed store build, subscription account or protected-content test
  in this evidence.
* A Linux integration harness used Sunshine 2026.914.233613, Moonlight Web
  3.1.1, a synthetic X11 display and a virtual audio sink inside a disposable
  loopback-only network. The harness compiled the Rust session, mux and
  libmpv adapter with a test-only trust root and TLS provider initialization.
  Production certificate checks remain enabled. The test sent discrete input
  with host injection disabled. The host used software encoding. This measures
  frames consumed from the decoder, excluding UI composition and display.
* Across two batches of three fresh pairings requesting 720p60, five delivered
  video. In the first batch, one received audio without usable video and hit
  the deadline. The other two delivered **13.2 and 16.8 fps**. Repeating the
  same workload with less competing work delivered **41.0, 35.2 and 39.0 fps**.
  Samples count decoded frames consumed for five seconds after one warm-up
  second. Time to first decoded frame ranged from 0.62 to 1.80 seconds on
  successful runs. All six logout requests returned 200 and subsequent use
  of the old session returned 401. Separate isolated decoder tests reached
  59 fps. These results do not demonstrate 60 fps end to end or bound input latency.
* The desktop software renderer now copies RGB and sets opacity in one pass.
  Six alternating optimized Rust runs of 120 identical 720p frames each
  produced byte-identical results. Median per-frame conversion time fell
  from 382.5 to 215 microseconds. This comparison measures only that operation.
  An additional live pairing with the updated renderer delivered its first
  frame in 1.16 seconds and 25.4 fps over five seconds. Revocation again
  returned 200 and the old session returned 401. In total, six of seven
  verification runs delivered video and all seven invalidated the session.
* All 513 files from the legal resource tree matched the debug Android package
  byte for byte. The Software licenses screen opened on Android TV. All eight
  Apple resource selections staged successfully. Those checks do not verify
  which native code a store build links or what the final store package retains.
* One real stream delivered a timestamp about 130 ms behind the previous
  one. The Rust mux now preserves decode order across small timing regressions
  and clock wrap, rejects large discontinuities and tests both. Audio or a
  successful handshake alone cannot enable desktop input or keep the Rust
  viewer alive indefinitely.
* Before release, reproduce on separate physical LAN hosts with hardware
  encode and decode. Capture successful starts and failures, first visible
  frame, host and gateway frame counts, decoder drops, queue depth, A/V
  offset, input-to-display percentiles, power and background disconnects.
  Compare WSS with the gateway's WebRTC transport on the same content and
  hardware. Prioritize reliable first video, then avoiding CPU copies between
  decode and the renderer. Verify app suspension, host input and session
  expiry on each supported platform. Use only original or authorized media.
