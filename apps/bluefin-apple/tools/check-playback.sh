#!/usr/bin/env bash
# Compile the GPUI targets with their real device SDKs and import those
# modules into the playback tests. No signing, linking or device execution.
set -euo pipefail
cd "$(dirname "$0")/.."
B="$(mktemp -d "${TMPDIR:-/tmp}/bluefin-playback.XXXXXXXX")"
trap 'rm -rf "$B"' EXIT
export CLANG_MODULE_CACHE_PATH="$B/modules"
fail() { cat "$1" >&2; exit 1; }
sources=()
while IFS= read -r -d '' file; do sources+=("$file"); done < <(find Sources -name '*.swift' ! -path 'Sources/Integrations/Templates/*' -print0)
for sdk in iphoneos appletvos; do
  target=ios;name=Bluefin;cfg=BLUEFIN_GPUI_FIRST
  extra=(Widgets/WidgetRoute.swift Watch/WatchAPI.swift)
  if [[ $sdk == appletvos ]]; then
    target=tvos;name=BluefinTV;cfg=BLUEFIN_GPUI_TV
    extra=(TopShelf/TopShelfSnapshot.swift)
  fi
  common=(-sdk "$(xcrun -sdk "$sdk" --show-sdk-path)" -target "arm64-apple-${target}18.0" -swift-version 5 -strict-concurrency=minimal -parse-as-library -D BLUEFIN_SHAREPLAY -D DEBUG -D "$cfg")
  xcrun -sdk "$sdk" swiftc "${common[@]}" \
    -emit-module -enable-testing -module-name "$name" -emit-module-path "$B/$name.swiftmodule" \
    -import-objc-header Sources/Rust-Bridging-Header.h "${sources[@]}" "${extra[@]}" >"$B/$sdk.out" 2>&1 || fail "$B/$sdk.out"
  echo "$name source passed"
  xcrun -sdk "$sdk" swiftc "${common[@]}" -I "$B" -I Sources \
    -I "$(xcrun -sdk "$sdk" --show-sdk-platform-path)/Developer/usr/lib" \
    -F "$(xcrun -sdk "$sdk" --show-sdk-platform-path)/Developer/Library/Frameworks" \
    -typecheck Tests/NativePlayback*.swift Tests/RoomVideoConfigurationTests.swift >"$B/$sdk-test.out" 2>&1 || fail "$B/$sdk-test.out"
  echo "$name native playback test type check passed"
done
