#!/usr/bin/env bash
# Type-check the actual callers as well as the hardware wrapper. This does
# not link the Rust archive, embed extensions or sign a distributable app.
cd apps/bluefin-apple || exit 1
set -euo pipefail
sources=()
while IFS= read -r -d '' file; do sources+=("$file"); done < <(find Sources -name '*.swift' ! -path 'Sources/Integrations/Templates/*' -print0)
for sdk in iphoneos appletvos; do
  target=ios
  extra=(Widgets/WidgetRoute.swift Watch/WatchAPI.swift)
  if [[ $sdk == appletvos ]]; then
    target=tvos
    extra=(TopShelf/TopShelfSnapshot.swift)
  fi
  xcrun -sdk "$sdk" swiftc -sdk "$(xcrun -sdk "$sdk" --show-sdk-path)" \
    -target "arm64-apple-${target}18.0" -swift-version 5 -strict-concurrency=minimal \
    -typecheck -module-name Bluefin -parse-as-library -D BLUEFIN_SHAREPLAY \
    -import-objc-header Sources/Rust-Bridging-Header.h "${sources[@]}" "${extra[@]}"
  echo "Bluefin $sdk source type check passed"
done
