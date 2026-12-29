package org.bluefin.android

import java.io.Closeable

/** One UI-thread input owner. No address, identity, retries or shared key state. */
internal class NativeRemoteInput(private val send: (ByteArray) -> Boolean) : Closeable {
    // Each physical keyboard, controller button and stick owns its edges.
    // The computer sees one keyboard. Only the last owner releases a key.
    private class Device {
        val pressed = mutableSetOf<Int>()
        var arrows = 0
        var centered = false
        fun holds(usage: Int) = usage in pressed ||
            (usage in 79..82 && arrows and (1 shl (usage - 79)) != 0)
    }
    private val devices = mutableMapOf<Int, Device>()
    private val keys = mutableSetOf<Int>()
    private val buttons = mutableSetOf<Int>()
    private var closed = false
    private fun packet(bytes: ByteArray): Boolean {
        if (closed) return false
        if (!send(bytes)) { closed = true; devices.clear(); keys.clear(); buttons.clear(); return false }
        return true
    }
    private fun sync(usage: Int) = edge(keys, usage, devices.values.any { it.holds(usage) }, 2)
    fun key(usage: Int, down: Boolean, device: Int = 0): Boolean {
        if (closed || (usage !in 4..69 && usage !in 73..82 && usage !in 224..231)) return false
        if (down) devices.getOrPut(device, ::Device).pressed.add(usage)
        else devices[device]?.pressed?.remove(usage)
        return sync(usage)
    }

    // Match the Apple keyboard mapping. This never asserts a virtual HID pad.
    // Suppress already-held sticks after connection, focus change or replug.
    fun directions(device: Int, x: Float, y: Float, hatX: Float, hatY: Float): Boolean {
        if (closed) return false
        if (x !in -1f..1f || y !in -1f..1f || hatX !in -1f..1f || hatY !in -1f..1f) {
            removeDevice(device)
            return false
        }
        val d = devices.getOrPut(device, ::Device)
        val horizontal = if (kotlin.math.abs(hatX) > 0.5f) hatX else x
        val vertical = if (kotlin.math.abs(hatY) > 0.5f) hatY else y
        if (!d.centered) {
            d.centered = kotlin.math.abs(x) < 0.3f && kotlin.math.abs(y) < 0.3f &&
                kotlin.math.abs(hatX) < 0.3f && kotlin.math.abs(hatY) < 0.3f
            return true
        }
        val old = d.arrows
        fun axis(value: Float, mask: Int): Int =
            if (value >= if (old and mask != 0) 0.35f else 0.55f) mask else 0
        val next = axis(horizontal, 1) or axis(-horizontal, 2) or axis(vertical, 4) or axis(-vertical, 8)
        if (next == old) return true
        d.arrows = next
        // Release before changing direction. Don't pulse a shared key.
        for (bit in 0..3) if ((old and next.inv()) and (1 shl bit) != 0 && !sync(79 + bit)) return false
        for (bit in 0..3) if ((next and old.inv()) and (1 shl bit) != 0 && !sync(79 + bit)) return false
        return true
    }

    fun removeDevice(device: Int): Boolean {
        if (closed) return false
        val d = devices.remove(device) ?: return true
        return d.pressed.all { sync(it) } && (79..82).all { sync(it) }
    }
    fun button(button: Int, down: Boolean): Boolean =
        button in 0..2 && edge(buttons, button, down, 3)
    private fun edge(held: MutableSet<Int>, code: Int, down: Boolean, kind: Int): Boolean {
        if (closed) return false
        if ((code in held) == down) return true
        if (!packet(byteArrayOf(kind.toByte(), code.toByte(), if (down) 1 else 0))) return false
        if (down) held.add(code) else held.remove(code)
        return true
    }
    fun motion(x: Float, y: Float, width: Int, height: Int): Boolean {
        if (!x.isFinite() || !y.isFinite() || width <= 0 || height <= 0) return false
        val px = (x / width * 65535f).toInt().coerceIn(0, 65535)
        val py = (y / height * 65535f).toInt().coerceIn(0, 65535)
        return packet(byteArrayOf(4, (px shr 8).toByte(), px.toByte(), (py shr 8).toByte(), py.toByte()))
    }
    fun wheel(steps: Int): Boolean = steps != 0 && packet(byteArrayOf(5, (steps.coerceIn(-7, 7) + 8).toByte()))
    fun release(): Boolean {
        if (!packet(byteArrayOf(1))) return false
        devices.clear(); keys.clear(); buttons.clear()
        return true
    }
    override fun close() {
        if (closed) return
        if (keys.isNotEmpty() || buttons.isNotEmpty()) release()
        closed = true
        devices.clear(); keys.clear(); buttons.clear()
    }
}

/** Android key codes are translated explicitly into the shared bounded USB usage subset. */
internal fun remoteKeyUsage(code: Int): Int? = when (code) {
    in 29..54 -> code - 29 + 4 // A-Z
    in 8..16 -> code - 8 + 30 // 1-9
    7 -> 39
    66 -> 40; 111 -> 41; 67 -> 42; 61 -> 43; 62 -> 44
    69 -> 45; 70 -> 46; 71 -> 47; 72 -> 48; 73 -> 49
    74 -> 51; 75 -> 52; 68 -> 53; 55 -> 54; 56 -> 55; 76 -> 56
    115 -> 57
    in 131..142 -> code - 131 + 58
    124 -> 73; 122 -> 74; 92 -> 75; 112 -> 76; 123 -> 77; 93 -> 78
    22 -> 79; 21 -> 80; 20 -> 81; 19 -> 82
    113 -> 224; 59 -> 225; 57 -> 226; 117 -> 227
    114 -> 228; 60 -> 229; 58 -> 230; 118 -> 231
    else -> null
}

// Android KeyEvent values. This table only runs for game controller events.
internal fun remoteGamepadUsage(code: Int): Int? = when (code) {
    19, 20, 21, 22 -> remoteKeyUsage(code)
    96 -> 44 // A, Space
    97 -> 41 // B, Escape
    99 -> 27 // X
    100 -> 28 // Y
    102 -> 20 // L1, Q
    103 -> 8 // R1, E
    108 -> 40 // Start, Return
    else -> null
}
