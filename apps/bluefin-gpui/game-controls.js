// Local files never leave the device. No filesystem permission or persistent handle.
export function pickChips() {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.multiple = true
    input.accept = '.ch8'
    input.oncancel = () => reject(new Error('Cancelled'))
    input.onchange = async () => {
      const games = []
      for (const file of Array.from(input.files).slice(0, 64)) {
        if (!/\.ch8$/i.test(file.name) || file.size < 2 || file.size > 3584) continue
        try { games.push([file.name.slice(0,-4), new Uint8Array(await file.arrayBuffer())]) } catch {}
      }
      resolve(games)
    }
    input.click()
  })
}

export function controllers() {
  let flags = window.bluefinScreenShared ? 256 : 0
  // A visible tab can still be unfocused, including an external app handoff.
  if (document.hidden || document.hasFocus?.() === false) return flags | 512
  try {
    for (const pad of navigator.getGamepads?.() ?? []) {
      if (!pad?.connected || pad.mapping !== 'standard') continue
      flags |= 128
      const pressed = i => pad.buttons[i]?.pressed
      const [x, y] = pad.axes
      // Android sends digital buttons as real key events, while analog sticks
      // still need sampling. Suppressing every input also disabled the sticks.
      const digital = !window.bluefinNativeButtons
      if (digital && pressed(12) || y < -0.6) flags |= 1
      if (digital && pressed(13) || y > 0.6) flags |= 2
      if (digital && pressed(14) || x < -0.6) flags |= 4
      if (digital && pressed(15) || x > 0.6) flags |= 8
      if (digital && pressed(0)) flags |= 16
      if (digital && (pressed(1) || pressed(9))) flags |= 32
      if (digital && pressed(9)) flags |= 1024
      if (digital && pressed(8)) flags |= 2048
      if (digital && pressed(1)) flags |= 4096
      if (digital && pressed(3)) flags |= 8192
    }
  } catch {} // A browser policy can disable Gamepad access.
  return flags
}

export function playing(active) {
  window.bluefinPlayingGame = active
}
