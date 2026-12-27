# Bluefin CarPlay audio

CarPlay uses Apple's templates and the same account, music queue and MusicKit
connection as Bluefin on iPhone. Library exposes NAS playlists, artists, albums
and songs. Apple Music exposes the authorized library, downloaded songs and
playlists, including playlists imported into Apple Music through Music services.
Favorites refers to the connected Bluefin library's favorite songs. Radio comes
from the connected library. Playing Next keeps the existing queue, its history,
shuffle/repeat state and duplicate song occurrences.

Apple Music permission must be granted on the phone before browsing in CarPlay.
Disconnecting Apple Music, changing the Bluefin account or disconnecting CarPlay
invalidates pending work. Playlist transfer and provider authorization remain on
the phone; CarPlay never starts an authorization prompt while driving.

## Test before approval

Run **Bluefin Preview** on an iPhone simulator with Xcode and XcodeGen.
From `apps/bluefin-apple`, set `IOS_SIMULATOR_ID` to an available iOS 18+
simulator's UDID. Run the following commands.

```sh
cd qa/carplay
xcodegen generate
xcodebuild -scheme CarPlayPreview \
  -destination "platform=iOS Simulator,id=$IOS_SIMULATOR_ID" test
open CarPlayPreview.xcodeproj
```

In Xcode, run the CarPlayPreview scheme on the same simulator. The SwiftUI
view reads the shared CarPlay SDK tabs and lists and invokes their row
handlers. The host uses local sample metadata. It has no CarPlay scene,
production delegate, network requests, audio playback or account access.
It needs no Bluefin player build, provisioning profile or Apple Music login.

- In Library, open Apple Music and browse Downloaded songs. Use the account
  menu in the top right to try disconnected and signed-out states.
- From the initial Playing Next list, select the second Sea Glass. The
  position changes from 2 of 5 to 4 of 5. Reopen the list to check that
  history is hidden. Choose a song from Home to start a fresh sample queue.
- The shared XCTest suite checks tab and category order, row completions,
  duplicate occurrences, hidden history and stale queue selection.

This exercises template construction and selection on iOS. A connected
iPhone with the approved entitlement is still needed to verify the real
CarPlay scene, system layout, focus, driving restrictions and playback in a
vehicle or Apple's connected-phone CarPlay Simulator.

## Opt-in build and provisioning

1. Request Apple's CarPlay Audio App entitlement for the existing app identifier.
   Apple approval and a profile containing `com.apple.developer.carplay-audio`
   are prerequisites for a working CarPlay app icon and scene.
2. With an approved profile, use `CarPlay.entitlements.template` to merge the
   entitlement into that target's existing entitlements. Preserve its existing
   app groups, Keychain groups and account identity.
3. Merge `CarPlay-scene.plist.template` into the app's scene configurations, then
   add `BLUEFIN_CARPLAY` to that target's Swift compilation conditions.
4. Build with Xcode and verify the embedded profile authorizes the entitlement.
   Test a CarPlay connection or Apple's CarPlay Simulator before distribution.

The standard personal build leaves this opt-in disabled. Merely compiling the
source does not grant Apple's entitlement. Do not add the entitlement to an
unapproved personal profile or silently replace the user's signing identity.
On iOS 26.3 and later Apple disallows combining the audio entitlement with other
CarPlay entitlements. Existing parked-video support must continue to use the
system's capability checks; Bluefin cannot override vehicle restrictions.

Official references:

- https://developer.apple.com/documentation/carplay/preparing-your-ios-app-for-carplay-development
- https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.carplay-audio
