package org.bluefin.android

import java.io.Closeable

/** One UI-thread input owner. No address, identity, retries or shared key state. */
internal class NativeRemoteInput(private val send: (ByteArray) -> Boolean) : Closeable {
    private val keys = mutableSetOf<Int>()
    private val buttons = mutableSetOf<Int>()
    private var closed = false
    private fun packet(bytes: ByteArray): Boolean {
        if (closed) return false
        if (!send(bytes)) { closed = true; keys.clear(); buttons.clear(); return false }
        return true
    }
    fun key(usage: Int, down: Boolean): Boolean {
        if (usage !in 4..69 && usage !in 73..82 && usage !in 224..231) return false
        return edge(keys, usage, down, 2)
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
        keys.clear(); buttons.clear()
        return true
    }
    override fun close() {
        if (closed) return
        if (keys.isNotEmpty() || buttons.isNotEmpty()) release()
        closed = true
        keys.clear(); buttons.clear()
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
