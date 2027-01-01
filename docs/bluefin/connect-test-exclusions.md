# Connect test exclusions

The Linux workflow at `3713a1ba2` reported 41 ignored Rust tests. The four
Games room tests and the library page timing test bring the reviewed
inventory to 46. Each test appears once.
The release verifier compares this inventory to the
individual signed Forge step logs. A new exclusion, a renamed test or a changed
reason requires a new review. Passing the inventory check says nothing about
whether an excluded case passed.

- **Replay** means a separate successful Forge run using disposable fixtures.
  The 600-frame video and JSON cases passed in `paced-replay-30b`.
  Desktop recording, preferences, decoding and scroll tests ran in
  `gpui-extra-30b`. The owner handshake and restart passed in
  `desktop-owner-30a` and the settings and video round trip passed in
  `desktop-settings-30a`, each with a disposable desktop profile.
  `desktop-sing-30b` exercised generated music, seeking, the animated
  mini player and Sing through the launcher. The test draws frames until
  the dock transition completes and retains the player and session checks.
  SDL virtual devices ran in `sdl-30c`. `ma-loopback-30c` used an isolated
  HTTPS server and process-local test CA. The three live transport tests
  used disposable identities, the application's two configured relays and
  an ephemeral listener in `relay-session-30b`.
  At `c6f5a421a`, `qa-c6f5a421ae-games-pad-1` passed the phone controller
  exchange with two temporary identities. `qa-c6f5a421ae-games-staged-1`
  passed the adaptive, cartridge and portable cases with a local copy of
  the staged site, a Chromium phone viewport and temporary Connect rooms.
  These runs exercise the guest and host software. Physical controller
  timing needs separate evidence. Repeat the replays for each candidate.
  The 10,000-title Home and Movies page benchmark ran separately at
  `1cf652301` in `qa-1cf652301c-scroll-pairs`. Run the [library drawing
  tests](../../apps/bluefin-gpui/README.md#library-drawing-benchmarks)
  on every candidate. They time headless drawing and exclude presentation.
- **Block** means a release still needs that environment and evidence.
- **Measure** requires separate signed evidence for the exact commit from
  [the dedicated Forge workflow](../../gates/connect/latency.json). Missing,
  failed, incomplete or wrong-revision measurements block qualification.
  The current five schedules require 320 acknowledgements, including
  the paired input schedule. The earlier four-schedule runs below describe
  historical results only. Two heavily loaded replays missed acknowledgements with
  17 ms input spacing. The test still requires all 64 acknowledgements.
  `room-replay-30c` passed all schedules with affinity to three shared CPUs.
  The 17 ms case measured p50 3.864 ms and p95 12.476 ms for acknowledgement
  on loopback. A separate unpinned run on the original source passed all
  256 acknowledgements, with p50 9.415 ms and p95 31.843 ms at 17 ms input
  spacing. Historical results cannot clear a candidate. This measures
  loopback acknowledgement, excludes display and does not guarantee delivery
  under arbitrary host contention.
- **Exclude** applies to offline graphics exports, UI rendering, media decoding
  and external publisher availability. None is an authorization assertion.
  Live publisher lookups are excluded from the private Connect workflow to
  avoid third-party requests. These cases remain relevant to product QA.

| Rust test | Disposition | Fixture or reason supplied by the test |
| --- | --- | --- |
| `native::device_link::manual::tests::live_manual_code_resolves_the_saved_relay_only_invitation` | Replay | requires the approved public Bluefin relays |
| `native::device_link::peer_relay_tests::saved_peer_invitation_connects_after_late_relay_registration` | Replay | late relay registration proof requires an explicitly approved relay and its own source-bound Forge run |
| `native::relay_probe_tests::live_relay_only_pinned_pq_handshake` | Replay | live relay proof requires explicit public inputs and its own source-bound Forge run |
| `native::rooms::linked_tests::linked_screen_protected_paced_video_and_reverse_input` | Replay | requires a synthetic 600-frame VP8 IVF stream in BLUEFIN_IVF |
| `native::rooms::tests::game_room_loopback_latency` | Measure | manual wall-clock benchmark, run alone with --nocapture |
| `response_part_runtime` | Replay | measures JSON processing only, no network or encryption |
| `cabinets::scene_tests::export_architecture` | Exclude | offline Cycles visibility export |
| `cabinets::scene_tests::export_table_optics` | Exclude | offline Cycles asset export |
| `capture_layouts` | Exclude | requires a WGPU adapter and BLUEFIN_RENDER_DIR |
| `catalog::publisher_complete_books_as_public_resources` | Exclude | downloads every readable edition with the phone bridge’s public document operation |
| `catalog::publisher_complete_edition_round_trip` | Exclude | requires the reviewed publisher network |
| `cinema::tests::rendered_art_keeps_all_edges_on_phone_tablet_and_tv` | Exclude | requires a WGPU adapter |
| `editions::tests::publisher_pages_and_cover_art` | Exclude | reads the public publisher catalog and covers |
| `games::room::tests::live_adaptive` | Replay | requires staged browser and a temporary Connect room |
| `games::room::tests::live_cartridge` | Replay | needs BLUEFIN_TEST_SITE and the configured Connect relay |
| `games::room::tests::live_phone_pad` | Replay | uses the configured Connect relay with two ephemeral identities |
| `games::room::tests::live_portable` | Replay | requires staged browser and a temporary Connect room |
| `local_media::tests::encoded_recordings_use_the_selected_stream` | Replay | set BLUEFIN_TEST_FFMPEG to an FFmpeg executable with libx264 |
| `local_owner::tests::launcher_owner` | Replay | launched by bluefin-runtime/smoke.py in a disposable home |
| `music_assistant_desktop::api::tests::verified_loopback_https` | Replay | requires isolated loopback Music Assistant HTTPS fixture and test CA |
| `podcasts::tests::browse_live_shows_and_episodes` | Exclude | requires WGPU, publisher connectivity, BLUEFIN_RENDER_DIR and BLUEFIN_RENDER_PUBLISHER |
| `podcasts::tests::decode_live_audio_and_video` | Exclude | live publisher connectivity and BLUEFIN_TEST_NULL_AUDIO |
| `podcasts::tests::follow_and_unfollow_persist_across_windows` | Replay | requires an isolated XDG_CONFIG_HOME set to BLUEFIN_RENDER_DIR/settings |
| `previews::tests::reviewed_catalog_previews_decode` | Exclude | publisher connectivity |
| `public_search::audio::tests::live_archive_recording_and_reader` | Exclude | checks live public editions with the publisher and requires BLUEFIN_TEST_NULL_AUDIO |
| `public_search::tests::live_catalog_windows_and_artwork` | Exclude | performs anonymous publisher searches and cover requests |
| `quality::tests::decoder_reports_the_playing_tracks_of_generated_media` | Replay | requires ffmpeg and libmpv |
| `reading::tests::live_archive_books_read_without_a_country_selection` | Exclude | live CC0 publisher and an isolated default profile |
| `reading::tests::live_books_shelf_opens_turns_and_closes_on_phone_and_tv` | Exclude | live publisher and an isolated US test profile with Gutenberg enabled |
| `requests::catalog::tests::live_film_person_film` | Exclude | anonymous catalog requests to an explicit local test origin |
| `requests::catalog::tests::live_search_credit_navigation` | Exclude | WGPU, anonymous local catalog and public poster downloads |
| `requests::listings::live_watch_pages` | Exclude | Reads two region-specific public watch pages |
| `requests::listings::tests::live_storefront_lookup` | Exclude | contacts Wikidata and Apple for a public title |
| `requests::open::tests::live_title_person_projects` | Exclude | contacts Wikipedia and Wikidata |
| `requests::world::tests::live_browse` | Exclude | Reads six public catalog pages and their continuation from the publishers |
| `settings::tests::local_runtime_round_trip` | Replay | requires a fresh isolated Bluefin runtime and disposable test library |
| `sing::acceptance::local_round_trip` | Replay | requires the isolated launcher, generated music and libmpv |
| `sports::tests::capture_sports` | Exclude | requires a WGPU adapter and BLUEFIN_RENDER_DIR |
| `sports::tests::connected_guide_replay` | Exclude | requires a private guide and scoreboard replay directory |
| `sports::tests::court_position_matches_the_measured_location_after_layout` | Exclude | requires a WGPU adapter |
| `touch_tests::home_library_runtime` | Replay | local performance comparison |
| `touch_tests::measure_large_library_scroll` | Replay | local before/after timing, run with --ignored --nocapture |
| `touch_tests::measure_library_page_draws` | Replay | local performance comparison |
| `gamepad::tests::queued_audio_is_bounded_and_clearable` | Replay | requires SDL_AUDIODRIVER=dummy and SDL2 runtime |
| `gamepad::tests::virtual_controller_hotplug_buttons_axes_and_disconnect` | Replay | requires SDL2 2.0.14+ with virtual joystick support |
| `sing::microphone::tests::dummy_headphone_stream_releases_devices_on_close_and_lost_heartbeat` | Replay | requires SDL2 with SDL_AUDIODRIVER=dummy |
