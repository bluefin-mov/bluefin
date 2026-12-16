// Derive all web marks from the official vectors. Keep the curves and both
// wave strokes intact when switching foreground and background together.
import { readFileSync } from 'node:fs'

const source = readFileSync('../bluefin-universal/assets/bluefin-connect-dark.svg', 'utf8')
const outline = source.slice(source.indexOf('<path'), source.indexOf('</svg>'))
const svg = (box, body) => '<svg xmlns="http://www.w3.org/2000/svg" viewBox="' + box + '">' + body + '</svg>'
const colors = '<style>@media(prefers-color-scheme:light){rect{fill:#a2acb0}path:first-of-type{fill:#071828}}</style>'
export const signature = svg('200 210 610 610', colors + outline)
export const favicon = svg('0 0 1024 1024', colors +
  '<rect width="1024" height="1024" rx="220" fill="#071828"/>' +
  '<g transform="translate(512 512) scale(1.22) translate(-507 -516)">' + outline + '</g>')

// A pair of fine, continuous currents flank the mark. Drawing the geometry
// once at build time avoids canvas loops, texture uploads and resize listeners.
export function tide() {
  const paths = []
  for (let i = 0; i < 36; i++) {
    const a = i / 35
    const path = [
      'M0', 273 - 139 * a,
      'C220', 370 - 302 * a, 230, 86 + 286 * a, 480, 193 + 71 * a,
      'S779', 264 - 124 * a, 966, 203 + 34 * a,
      'S1250', 75 + 290 * a, 1440, 110 + 160 * a
    ].map(v => typeof v === 'number' ? Math.round(v) : v).join(' ')
    paths.push('<path d="' + path + '" opacity="' + (.17 + .51 * (1 - a) ** 3).toFixed(2) + '"/>')
  }
  return svg('0 0 1440 440', '<g fill="none" stroke="#8088a5" stroke-width="1.2">' + paths.join('') + '</g>').replace('<svg ', '<svg preserveAspectRatio="none" ')
}
