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
