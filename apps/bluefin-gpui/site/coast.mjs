// Build a resolution-independent dusk scene once. Keep all colors in the
// Bluefin palette and use the same horizon for the sky and its reflection.
export function coast() {
  let state = 92
  function random() {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0
    return state / 4294967296
  }
  const round = x => Math.round(x * 10) / 10
  const navy = '#071828', silver = '#a2acb0', blue = '#8088a5'
  const stars = [], water = [], lights = []
  for (let i = 0; i < 190; i++) {
    const x = Math.floor(1600 * random()), y = Math.floor(460 * random())
    stars.push(`<circle cx="${x}" cy="${y}" r="${round(.4 + random() ** 3 * 1.35)}" opacity="${round(.2 + random() * .7)}"/>`)
  }
  // A few broad, uneven headlands with fine detail at the ridge.
  function range(points, opacity, roughness) {
    function ridge([x,y],[u,v],r) {
      if (u - x < 5) return ` ${round(u)},${round(v)}`
      const m = [(x+u)/2, (y+v)/2 + (random()-.5) * r]
      return ridge([x,y],m,r*.62) + ridge(m,[u,v],r*.62)
    }
    let d = 'M0,556'
    points.forEach((p,i) => d += i ? ridge(points[i-1],p,roughness) : ' ' + p.join(','))
    return `<path opacity="${opacity}" d="${d}L1600 556Z"/>`
  }
  for (let i = 0; i < 730; i++) {
    const t = random() ** 1.65
    const y = 557 + 420 * t
    const x = 340 + random()*1320
    const w = (6 + random()*125) * (.24+1.8*t)
    const h = .6 + t * random()*7
    water.push(`M${round(x)} ${round(y)}q${round(w*.44)} ${round(-h*1.1)} ${round(w)} 0q${round(-w*.7)} ${round(h*.55)} ${round(-w)} 0`)
    if (i < 210) {
      const depth = random() ** 1.65
      const length = (5 + 52 * random()) * (1 + depth)
      const at = 1170 + (random()+random()-1)*(64 + depth*230) - length/2
      lights.push(`M${round(at)} ${round(557 + 350*depth)}l${round(length*.46)} ${round(-.45-1.7*depth)} ${round(length*.54)} ${round(.45+1.7*depth)}Z`)
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 960" fill="${navy}">
<defs>
<linearGradient id="sky" x2="0" y2="1">
<stop stop-color="${navy}"/><stop offset=".41" stop-color="${blue}"/><stop offset=".583" stop-color="${silver}"/><stop offset=".584" stop-color="${blue}"/><stop offset=".73" stop-color="${navy}"/>
</linearGradient>
<radialGradient id="halo"><stop stop-color="${silver}"/><stop offset="1" stop-color="${silver}" stop-opacity="0"/></radialGradient>
<linearGradient id="sea" x2="0" y2="1"><stop stop-color="${silver}" stop-opacity=".72"/><stop offset=".12" stop-color="${blue}" stop-opacity=".72"/><stop offset="1" stop-color="${navy}"/></linearGradient>
<linearGradient id="glint" x2="0" y2="1"><stop stop-color="${silver}"/><stop offset="1" stop-color="${silver}" stop-opacity="0"/></linearGradient>
<linearGradient id="fade"><stop stop-color="${navy}"/><stop offset=".29" stop-color="${navy}" stop-opacity=".91"/><stop offset=".63" stop-color="${navy}" stop-opacity="0"/></linearGradient>
<linearGradient id="rim" x2="0.8" y2="0.2"><stop stop-color="${blue}" stop-opacity=".28"/><stop offset=".8" stop-color="${navy}"/></linearGradient>
</defs>
<rect width="1600" height="960" fill="url(#sky)"/>
<g fill="${silver}">${stars.join('')}</g>
<circle cx="1170" cy="355" r="435" fill="url(#halo)" opacity=".62"/>
<circle cx="1170" cy="355" r="121" fill="${silver}"/>
<g fill="${blue}" opacity=".34"><path d="M1365 336q-82 4-150 0l98-6 29-7 231 9zM911 397l143-7 40 5 88 1-106 3zM949 411l182-2-54 4z"/></g>
${range([[0,370],[560,408],[810,335],[964,450],[1010,433],[1108,498],[1280,445],[1377,386],[1438,404],[1600,285]],.21,40)}
${range([[0,447],[610,349],[784,415],[823,406],[894,462],[945,460],[1068,524],[1281,504],[1375,443],[1443,441],[1600,364]],.44,25)}
${range([[0,338],[555,340],[784,470],[928,523],[1002,549],[1100,555],[1230,555],[1385,509],[1547,432],[1600,415]],.68,16)}
<rect y="556" width="1600" height="404"/>
<rect y="556" width="1600" height="404" fill="url(#sea)"/>
<path fill="${navy}" opacity=".39" d="${water.join('')}"/>
<path fill="url(#glint)" d="${lights.join('')}"/>
<path d="M0 377L603 422 790 494 863 537 950 560 967 563 767 561 690 571 0 570ZM1600 469l-95 28-48 32-85 27-60 9 166-6-31 7 153 10Z"/>
<g fill="none" stroke="${navy}" stroke-width="3.4" stroke-linecap="round">
<path d="M946 282q15-1 24 10 4-12 19-17M1009 244q9-2 15 4 4-7 12-9M995 307q6-1 11 4 3-6 9-7"/>
</g>
<path d="M917 683C1046 621 1074 459 1249 372C1216 507 1293 640 1394 683C1200 640 1082 753 917 683Z"/>
<path fill="url(#rim)" d="M917 683C1046 621 1074 459 1249 372C1150 464 1134 588 1240 672Q1027 721 917 683Z"/>
<path fill="${silver}" opacity=".55" d="M973 643C1051 577 1101 450 1249 372C1110 456 1056 580 973 643Z"/>
<path d="M787 688Q904 664 1007 682C1159 719 1261 623 1481 691C1260 647 1133 731 968 694Q892 677 787 688ZM860 715C1120 776 1230 647 1444 714C1240 679 1131 804 860 715Z"/>
<path fill="${silver}" d="M883 705C1091 739 1217 636 1436 696C1219 651 1121 754 883 705ZM1065 753Q1150 747 1254 720Q1152 755 1065 753Z"/>
<path fill="${blue}" d="M735 752Q921 744 1044 763Q925 751 735 752ZM1296 756Q1433 726 1500 743Q1401 742 1296 756ZM1130 814Q1257 794 1328 800Q1262 801 1130 814Z"/>
<rect width="1600" height="960" fill="url(#fade)"/>
</svg>`
}
