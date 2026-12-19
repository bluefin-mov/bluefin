// Derive all web marks from the official vectors. Keep the curves and both
// wave strokes intact when switching foreground and background together.
import { readFileSync } from 'node:fs'

const source = readFileSync('../bluefin-universal/assets/bluefin-connect-dark.svg', 'utf8')
const outline = source.slice(source.indexOf('<path'), source.indexOf('</svg>'))
const svg = (box, body) => '<svg xmlns="http://www.w3.org/2000/svg" viewBox="' + box + '">' + body + '</svg>'
const colors = '<style>@media(prefers-color-scheme:light){rect{fill:#a2acb0}path:first-of-type{fill:#071828}}</style>'
// Only the favicon has its own opaque background. A transparent fin
// needs the page's foreground even if an image was decoded in another theme.
const paths = outline.replace('fill="#a2acb0"', 'fill="currentColor" stroke="none"')
if (paths === outline) throw Error('Missing Bluefin foreground in the source vector')
export const signature = (classes = 'fin') =>
  `<svg class="${classes}" aria-hidden="true" viewBox="200 210 610 610">${paths}</svg>`
export const favicon = svg('0 0 1024 1024', colors +
  '<rect width="1024" height="1024" rx="220" fill="#071828"/>' +
  '<g transform="translate(512 512) scale(1.22) translate(-507 -516)">' + outline + '</g>')
