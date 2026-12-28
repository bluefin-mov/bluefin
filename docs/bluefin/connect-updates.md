# Connect update transfer

Bluefin separates publisher approval, owner consent, byte transfer and
operating system installation. An open Connect route only supplies transport.
A library share, Remote session or public relay cannot authorize an update.

## Host integration

1. Build and provision the [release verifier](post-quantum-trust.md#signing-and-verifying-releases).
   Supply the publisher pin and current installed version from independent
   local records. The package may be up to 512 MiB.
2. Use a trusted local process with a private working directory and an unlocked
   personal passkey profile at each end. The host must decide the exact peer
   pins, release, installed build, expiry and destination. The page and peer
   must never supply the executable, filesystem path, pin or approval policy.
   Keep the profile and proof pipe out of logs and local storage.
3. Call `runApprovedUpdate` in [the native adapter](../../tools/connect-update-host.mjs)
   with the local tool, absolute path, job, local device pin and the profile's
   `updates` authority. Start the source in `offer` mode. Pass its listening
   route privately to the approved destination, which uses `stage` mode.
   Require the same owner and a fresh intent on both ends, valid for at most
   30 minutes and bounded by the signed release lifetime. A lock or retired
   authority invalidates pending proofs. Remote uses a separate key and domain.
4. Observe the path kinds at open and commit. A relay can remain necessary
   when direct traffic is unavailable. These observations describe a Connect
   transfer only. The receiver checks exact bytes before publication to the
   private staging path. Never execute the staged file from a receipt.
5. Check the [platform installer](../../apps/bluefin-apple/README.md#updating-a-paired-device)
   separately. A signed IPA transfer binds the archive bytes. The Apple
   installer takes the final signed app directory and its own signed inventory.
   The two signatures are not interchangeable. An Apple device still needs
   valid provisioning, pairing and an available Apple installation channel.

The adapter is host integration code. It exposes no public upload, automatic
installation endpoint or web-to-shell bridge. A browser by itself cannot
start this native companion. The [passkey integration test](../../apps/bluefin-gpui/tests/connect-update-passkey.mjs)
exercises the contract using disposable accounts, a virtual authenticator
and two local Rust processes. Keep all device and publisher secrets outside
source control, including in test captures.
