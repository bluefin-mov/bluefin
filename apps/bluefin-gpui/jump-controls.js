// A short press is handled by the existing decoder. A hold owns the
// activation through release, including the compatibility click on iOS.
const key = side => 'bluefin.playback.jump-' + side + '-seconds'
function duration(raw) {
  const n = Number(raw)
  return /^\d+$/.test(raw) && Number.isSafeInteger(n) && n > 0 && n <= 4294967295 ? n : null
}

function render(button, seconds) {
  button.dataset.seconds = seconds
  const label = (button.dataset.jump === 'back' ? 'Back ' : 'Forward ') + seconds + (seconds === 1 ? ' second' : ' seconds')
  button.setAttribute('aria-label', label)
  button.setAttribute('aria-description', 'Press and hold to change the jump duration')
  button.title = label + ' · Hold to edit'
  const text = button.querySelector('text')
  text.textContent = seconds
  const digits = String(seconds).length
  text.style.fontSize = (digits <= 2 ? 10 : digits === 3 ? 8 : 7) + 'px'
  if (digits > 4) {
    // Keep long values readable beside the icon without widening one slot.
    text.textContent = 's'
    button.dataset.longJump = seconds
  } else delete button.dataset.longJump
}

function edit(root, button, store) {
  if (!root.isConnected || button.disabled || root.hasAttribute('data-jump-edit')) return
  const side = button.dataset.jump
  const doc = root.ownerDocument
  const dialog = doc.createElement('dialog')
  dialog.className = 'jump-editor'
  const title = side === 'back' ? 'Jump back' : 'Jump forward'
  dialog.setAttribute('aria-label', title)
  dialog.innerHTML = '<form><label><strong></strong><span><input inputmode="numeric" enterkeyhint="done" autocomplete="off" type="text" maxlength="10" required pattern="[0-9]+" aria-label="Seconds">seconds</span></label><div role="alert"></div><footer><button type="button">Cancel</button><button type="submit">Save</button></footer></form>'
  dialog.querySelector('strong').textContent = title
  const input = dialog.querySelector('input')
  input.value = button.dataset.seconds
  const close = () => {
    root.removeAttribute('data-jump-edit')
    dialog.close()
    dialog.remove()
    button.focus({preventScroll:true})
  }
  dialog.oncancel = event => { event.preventDefault(); close() }
  dialog.querySelector('button').onclick = close
  dialog.querySelector('form').onsubmit = event => {
    event.preventDefault()
    const seconds = duration(input.value)
    const error = dialog.querySelector('[role=alert]')
    if (seconds === null) {
      error.textContent = 'Enter a positive whole number of seconds.'
      input.select()
      return
    }
    try {
      store.setItem(key(side), String(seconds))
    } catch {
      error.textContent = 'Could not save this preference. Try again.'
      return
    }
    for (const node of doc.querySelectorAll('#bf-tv [data-jump], #bf-room [data-jump]')) {
      if (node.dataset.jump === side) render(node, seconds)
    }
    close()
  }
  // The decoder listens for input and change on its seek slider. Never
  // forward editor events to the range handler or the room camera.
  for (const name of ['keydown','keyup','click','pointerdown','pointerup','pointermove','input','change','focusin']) {
    dialog.addEventListener(name, event => event.stopPropagation())
  }
  root.setAttribute('data-jump-edit', '')
  root.append(dialog)
  dialog.showModal()
  input.focus()
  input.select()
}

export function bindJumpControls(root, store) {
  for (const button of root.querySelectorAll('[data-jump]')) {
    let saved
    try { saved = store?.getItem(key(button.dataset.jump)) } catch {}
    render(button, duration(saved) ?? 10)
    let press, suppress = false
    const cancel = () => {
      if (press) clearTimeout(press.timer)
      press = null
    }
    const begin = (id, x, y) => {
      cancel()
      suppress = false
      press = {id,x,y,timer:setTimeout(() => {
        suppress = true
        edit(root,button,store)
      }, 550)}
    }
    button.addEventListener('pointerdown', e => {
      if (e.button !== 0 || !e.isPrimary || button.disabled) return
      begin(e.pointerId,e.clientX,e.clientY)
      if (button.hasPointerCapture?.(e.pointerId) === false && e.isTrusted) button.setPointerCapture(e.pointerId)
    })
    button.addEventListener('pointermove', e => {
      if (press?.id === e.pointerId && Math.hypot(e.clientX-press.x, e.clientY-press.y) > 12) {
        suppress = true
        cancel()
      }
    })
    for (const name of ['pointercancel','pointerup','lostpointercapture']) {
      button.addEventListener(name, e => {
        if (press?.id !== e.pointerId) return
        cancel()
        if (suppress) {
          e.preventDefault()
          const input = root.querySelector('.jump-editor input')
          input?.focus()
          input?.select()
        }
      })
    }
    button.addEventListener('contextmenu', e => { e.preventDefault(); suppress = true; cancel(); edit(root,button,store) })
    button.addEventListener('keydown', e => {
      if (e.key !== 'Enter' && e.key !== ' ') return
      e.preventDefault()
      if (!e.repeat) begin(e.key)
    })
    button.addEventListener('keyup', e => {
      if (press?.id !== e.key) return
      e.preventDefault()
      cancel()
      if (!suppress) button.click()
    })
    button.addEventListener('blur', cancel)
    button.addEventListener('click', e => {
      if (suppress) { e.preventDefault(); e.stopImmediatePropagation(); suppress = false }
    })
  }
}
