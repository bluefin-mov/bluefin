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
