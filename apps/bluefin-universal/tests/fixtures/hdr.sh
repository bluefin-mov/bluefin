#!/bin/sh
# Exercise decode, HDR-to-sRGB conversion, resolution, seek and teardown.
# Requires libmpv with the FFmpeg zscale and tonemap filters.
# The software surface is SDR. Verify HDR output and surround on hardware.
set -eu
cd "$(dirname "$0")/../.."
fixtures=$(mktemp -d)
trap 'rm -rf "$fixtures"' EXIT
for transfer in smpte2084 arib-std-b67; do
    case "$transfer" in
        smpte2084)
            extra=':hdr10=1:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400'
            audio=eac3 ;;
        arib-std-b67)
            extra=''
            audio=truehd ;;
    esac
    export BLUEFIN_QUALITY_FIXTURE="$fixtures/$transfer.mkv"
    echo "HEVC Main 10, $transfer, 5.1 $audio"
    ffmpeg -nostdin -v error \
        -f lavfi -i 'smptehdbars=size=1920x1080:rate=24,format=yuv420p10le' \
        -f lavfi -i 'anullsrc=r=48000:cl=5.1' -t 9 \
        -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le \
        -x265-params "log-level=error:pools=2:frame-threads=2:keyint=24:repeat-headers=1${extra}" \
        -color_primaries bt2020 -color_trc "$transfer" -colorspace bt2020nc \
        -c:a "$audio" -strict -2 "$BLUEFIN_QUALITY_FIXTURE"
    cargo test --locked --no-default-features --test render_quality -- --include-ignored --test-threads=1
done
