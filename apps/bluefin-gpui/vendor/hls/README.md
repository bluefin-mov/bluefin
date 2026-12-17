# Browser HLS fallback

The unmodified full [hls.js 1.7.4 distribution](https://github.com/video-dev/hls.js/tree/v1.7.4) comes from the npm package `hls.js@1.7.4` under Apache-2.0. The shared [license](../../../bluefin-universal/vendor/hls.LICENSE) ships with the player. SHA-256 of `dist/hls.min.js` is `cfc70cc9e9fc63d071919e087670abc760c8fd1bc889b88588026e4d22193bbe`.

The static site imports this file on demand for HLS playback in browsers without native support. It includes the WebVTT, alternate audio and CEA caption modules.
