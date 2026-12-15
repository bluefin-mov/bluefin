package org.bluefin.android

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.*
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.*

/** Live sidetone only. Audio stays in a short memory buffer and never enters the service. */
private class LocalMonitor(private val context: Context) {
    @Volatile var gain = .12f
    @Volatile var open = true

    fun headphones() = context.getSystemService(AudioManager::class.java)
        .getDevices(AudioManager.GET_DEVICES_OUTPUTS).firstOrNull {
            it.type == AudioDeviceInfo.TYPE_WIRED_HEADSET || it.type == AudioDeviceInfo.TYPE_WIRED_HEADPHONES ||
                it.type == AudioDeviceInfo.TYPE_USB_HEADSET
        }

    suspend fun listen() = withContext(Dispatchers.IO) {
        val route = checkNotNull(headphones())
        check(context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED)
        val rate = 48000
        val pcm = AudioFormat.ENCODING_PCM_16BIT
        val mono = AudioFormat.CHANNEL_IN_MONO
        val out = AudioFormat.CHANNEL_OUT_MONO
        val input = AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION, rate, mono, pcm,
            maxOf(1920, AudioRecord.getMinBufferSize(rate, mono, pcm)))
        try {
            check(input.state == AudioRecord.STATE_INITIALIZED)
            val output = AudioTrack.Builder().setAudioFormat(AudioFormat.Builder().setEncoding(pcm)
                .setSampleRate(rate).setChannelMask(out).build())
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .setBufferSizeInBytes(maxOf(1920, AudioTrack.getMinBufferSize(rate, out, pcm))).build()
            try {
                check(output.setPreferredDevice(route))
                check(output.setVolume(0f) == AudioTrack.SUCCESS)
                output.play()
                // Some devices only report the actual route once playback begins.
                // Prime with silence before ever reading microphone samples.
                val block = ShortArray(480)
                withTimeoutOrNull(500) {
                    while (open && output.routedDevice?.id != route.id) {
                        ensureActive()
                        check(output.write(block, 0, block.size, AudioTrack.WRITE_BLOCKING) == block.size)
                        delay(5)
                    }
                }
                ensureActive()
                if (!open) return@withContext
                check(output.routedDevice?.id == route.id)
                input.startRecording()
                check(input.recordingState == AudioRecord.RECORDSTATE_RECORDING)
                while (isActive && open) {
                    val n = input.read(block, 0, block.size, AudioRecord.READ_BLOCKING)
                    check(n > 0)
                    if (!open || !isActive) break
                    check(output.routedDevice?.id == route.id)
                    output.setVolume(gain.coerceIn(0f, .4f))
                    check(output.write(block, 0, n, AudioTrack.WRITE_BLOCKING) == n)
                }
            } finally { output.release() }
        } finally { input.release() }
    }
}

@Composable internal fun SingMicrophone(track: SingTrack, current: () -> Boolean) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val valid by rememberUpdatedState(current)
    var monitor by remember(track) { mutableStateOf<LocalMonitor?>(null) }
    var gain by remember(track) { mutableFloatStateOf(.12f) }
    var message by remember(track) { mutableStateOf("") }
    var request by remember { mutableStateOf<SingTrack?>(null) }
    fun stop() {
        request = null
        monitor?.open = false
        monitor = null
    }
    fun start() {
        if (!valid() || !lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) return
        val audio = LocalMonitor(context.applicationContext)
        if (audio.headphones() == null) { message = "Plug in wired or USB headphones to hear your voice."; return }
        audio.gain = gain
        message = ""
        monitor = audio
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (request === track) {
            request = null
            if (granted) start() else message = "Microphone access is off. You can still sing along."
        }
    }
    DisposableEffect(lifecycle, track) {
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) stop() }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer); stop() }
    }
    LaunchedEffect(monitor) {
        val active = monitor ?: return@LaunchedEffect
        try {
            coroutineScope {
                val listening = launch { active.listen() }
                while (listening.isActive && valid()) delay(100)
                active.open = false
                listening.cancelAndJoin()
            }
        }
        catch (cancelled: CancellationException) { throw cancelled }
        catch (_: Exception) { if (monitor === active) message = "Microphone stopped. Check your headset and try again." }
        finally { if (monitor === active) stop() }
    }
    val active = monitor
    if (active != null) {
        TextButton(onClick = ::stop) { Text("Turn off microphone") }
        Slider(value = gain, valueRange = 0f..0.4f, onValueChange = { gain = it; active.gain = it },
            modifier = Modifier.semantics { contentDescription = "Microphone volume" })
    } else TextButton(onClick = {
        if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) start()
        else if (LocalMonitor(context).headphones() != null) {
            request = track
            permission.launch(Manifest.permission.RECORD_AUDIO)
        } else message = "Plug in wired or USB headphones to hear your voice."
    }) { Text("Hear my voice in headphones") }
    if (message.isNotEmpty()) Text(message, style = MaterialTheme.typography.bodySmall)
}
