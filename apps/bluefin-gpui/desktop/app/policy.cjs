'use strict'

const origin = 'https://bluefin.mov'
const protocol = 'bluefin-desktop/1'

/** @param {string} url */
function firstParty(url) {
  try {
    const u = new URL(url)
    return u.origin === origin && u.pathname === '/' && !u.username && !u.password
  } catch { return false }
}

// Never infer a monitor from enumeration order, a translated label or an
// image size. A native picker may omit the display id for a single output.
/** @param {Electron.DesktopCapturerSource} source
 * @param {Electron.Display[]} displays
 * @param {number} sourceCount
 * @param {boolean} wayland */
function target(source, displays, sourceCount, wayland) {
  if (!source?.id.startsWith('screen:')) return
  if (wayland && (displays.length !== 1 || sourceCount !== 1)) return
  const id = source.display_id
  if ((!id || id === '-1') && displays.length === 1 && sourceCount === 1) return displays[0]
  const matches = displays.filter(d => String(d.id) === id && d.id !== -1)
  if (matches.length === 1) return matches[0]
}

/** @param {Electron.Display|undefined} display
 * @param {NodeJS.Platform} platform
 * @param {boolean} wayland
 * @param {(rect:Electron.Rectangle)=>Electron.Rectangle} toPhysical */
function geometry(display, platform, wayland, toPhysical) {
  if (!display) return
  let rect = display.bounds
  if (platform === 'win32') rect = toPhysical(rect)
  if (platform === 'linux' && !wayland) {
    const scale = display.scaleFactor
    rect = {x:Math.round(rect.x * scale), y:Math.round(rect.y * scale),
      width:Math.round(rect.width * scale), height:Math.round(rect.height * scale)}
  }
  const {x,y,width,height} = rect
  if (wayland && (x || y)) return
  if ([x,y,width,height].every(Number.isSafeInteger) && width > 0 && height > 0) return [x,y,width,height].join(',')
}

// The Rust decoder and Held own key validity, transitions and release. The
// transport accepts only bounded, canonical byte arrays. No terminal frames
// from web content, arbitrary commands, names, credentials or file paths.
/** @param {unknown} frame */
function packet(frame) {
  if (!Array.isArray(frame) || !frame.length || frame.length > 5 || frame[0] > 5) return
  for (const n of frame) if (!Number.isInteger(n) || n < 0 || n > 255) return
  const data = Buffer.from(JSON.stringify(frame))
  const out = Buffer.allocUnsafe(4 + data.length)
  out.writeUInt32LE(data.length)
  data.copy(out, 4)
  return out
}

class Replies {
  approved = false
  pending = 0
  /** @type {Buffer} */
  #rest = Buffer.alloc(0)
  /** @param {unknown} frame */
  send(frame) {
    if (!this.approved || this.pending >= 64) return
    const bytes = packet(frame)
    if (bytes) this.pending++
    return bytes
  }
  /** @param {Buffer} data @param {()=>void} approve */
  accept(data, approve) {
    // Fixed-size replies are [6] once, then one [0] per outstanding input.
    if (this.#rest.length + data.length > 65 * 7) return false
    const buf = this.#rest.length ? Buffer.concat([this.#rest, data]) : data
    let i = 0
    while (buf.length - i >= 7) {
      if (buf.readUInt32LE(i) !== 3 || buf[i+4] !== 91 || buf[i+6] !== 93) return false
      if (buf[i+5] === 54 && !this.approved) {
        this.approved = true
        approve()
      } else if (buf[i+5] === 48 && this.approved && this.pending) this.pending--
      else return false
      i += 7
    }
    this.#rest = buf.subarray(i)
    return true
  }
}

module.exports = {origin, protocol, firstParty, target, geometry, packet, Replies}
