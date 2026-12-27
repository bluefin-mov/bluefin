package org.bluefin.android

import android.app.AlertDialog
import android.graphics.Color
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.media3.common.Player
import androidx.media3.ui.PlayerView

/** Five stable, independently enabled slots inside Media3's existing controller. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal class VideoTransport(private val view: PlayerView, private val player: Player) : ViewTreeObserver.OnPreDrawListener {
    private val prefs = view.context.getSharedPreferences("bluefin.video", 0)
    private val settings = VideoJumpSettings({ prefs.getString(it, null) }, { key, value -> prefs.edit().putString(key, value).apply() })
    private var backSeconds = settings.get(false)
    private var forwardSeconds = settings.get(true)
    private var displayedBack = 0L
    private var displayedForward = 0L
    private var previous: (() -> Unit)? = null
    private var next: (() -> Unit)? = null
    private var activity: (Boolean) -> Unit = {}
    private var dialog: AlertDialog? = null
    private val density = view.resources.displayMetrics.density
    private fun dp(v: Int) = (v * density).toInt()
    private fun slot(icon: Int, label: String, action: () -> Unit): FrameLayout = FrameLayout(view.context).apply {
        layoutParams = LinearLayout.LayoutParams(dp(52), dp(64))
        contentDescription = label
        isFocusable = true
        isClickable = true
        background = android.graphics.drawable.StateListDrawable().apply {
            for (state in intArrayOf(android.R.attr.state_focused, android.R.attr.state_pressed)) {
                addState(intArrayOf(state), android.graphics.drawable.GradientDrawable().apply {
                    setColor(Color.argb(107, 128, 136, 165)); cornerRadius=dp(18).toFloat()
                })
            }
            addState(intArrayOf(), android.graphics.drawable.ColorDrawable(Color.TRANSPARENT))
        }
        addView(ImageView(context).apply { setImageResource(icon); setColorFilter(Color.WHITE) }, FrameLayout.LayoutParams(dp(32), dp(32), Gravity.CENTER))
        setOnClickListener { activity(false); action() }
    }
    private val previousButton = slot(R.drawable.bluefin_previous, "Skip back") { previous?.invoke() }
    private val backButton = slot(androidx.media3.ui.R.drawable.exo_icon_rewind, "Jump back") { jump(false) }
    private val playButton = slot(R.drawable.bluefin_pause, "Pause") { if (player.playWhenReady && player.playbackState != Player.STATE_ENDED) player.pause() else player.play() }
    private val forwardButton = slot(androidx.media3.ui.R.drawable.exo_icon_fastforward, "Jump forward") { jump(true) }
    private val nextButton = slot(R.drawable.bluefin_next, "Skip forward") { next?.invoke() }
    private fun amount(button: FrameLayout) = TextView(view.context).apply {
        gravity = Gravity.CENTER; textSize = 10f; setTextColor(Color.WHITE)
        setSingleLine(true); ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
        button.addView(this, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(15), Gravity.BOTTOM))
    }
    private val backAmount = amount(backButton)
    private val forwardAmount = amount(forwardButton)
    private var playing: Boolean? = null
    init {
        val center = view.findViewById<LinearLayout>(androidx.media3.ui.R.id.exo_center_controls)
        center.removeAllViews()
        listOf(previousButton, backButton, playButton, forwardButton, nextButton).forEach(center::addView)
        backButton.setOnLongClickListener { edit(false); true }
        forwardButton.setOnLongClickListener { edit(true); true }
        view.viewTreeObserver.addOnPreDrawListener(this)
    }
    fun update(previous: (() -> Unit)?, next: (() -> Unit)?, activity: (Boolean) -> Unit) {
        this.previous = previous; this.next = next; this.activity = activity
        onPreDraw()
    }
    private fun enabled(button: View, value: Boolean) {
        if (button.isEnabled != value) button.isEnabled = value
        val alpha = if (value) 1f else .35f
        if (button.alpha != alpha) button.alpha = alpha
        // Disabled slots remain visible and keep the transport geometry stable.
        if (button.visibility != View.VISIBLE) button.visibility = View.VISIBLE
    }
    override fun onPreDraw(): Boolean {
        enabled(previousButton, previous != null)
        enabled(nextButton, next != null)
        val seekable = player.isCommandAvailable(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM)
        enabled(backButton, seekable); enabled(forwardButton, seekable)
        enabled(playButton, player.mediaItemCount > 0 && player.isCommandAvailable(Player.COMMAND_PLAY_PAUSE))
        val nowPlaying = player.playWhenReady && player.playbackState != Player.STATE_ENDED
        if (playing != nowPlaying) {
            playing = nowPlaying
            (playButton.getChildAt(0) as ImageView).setImageResource(if (nowPlaying) R.drawable.bluefin_pause else R.drawable.bluefin_play)
            playButton.contentDescription = if (nowPlaying) "Pause" else "Play"
        }
        if (displayedBack != backSeconds) {
            displayedBack = backSeconds; backAmount.text = backSeconds.toString()
            backButton.contentDescription = "Jump back $backSeconds seconds. Hold to change."
        }
        if (displayedForward != forwardSeconds) {
            displayedForward = forwardSeconds; forwardAmount.text = forwardSeconds.toString()
            forwardButton.contentDescription = "Jump forward $forwardSeconds seconds. Hold to change."
        }
        val television = view.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_TYPE_MASK == android.content.res.Configuration.UI_MODE_TYPE_TELEVISION
        if (television && view.isControllerFullyVisible && view.findFocus() === view && playButton.isEnabled) playButton.requestFocus()
        return true
    }
    private fun jump(forward: Boolean) {
        if (!player.isCommandAvailable(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM)) return
        player.seekTo(VideoJump.position(player.currentPosition, player.duration, if (forward) forwardSeconds else backSeconds, forward))
    }
    private fun edit(forward: Boolean) {
        if (dialog != null) return
        activity(true)
        val input = EditText(view.context).apply {
            inputType = InputType.TYPE_CLASS_NUMBER
            setSingleLine(true)
            setText((if (forward) forwardSeconds else backSeconds).toString())
            selectAll()
        }
        val prompt = AlertDialog.Builder(view.context).setTitle(if (forward) "Jump forward" else "Jump back")
            .setMessage("Duration in seconds").setView(input).setPositiveButton("Save", null).setNegativeButton("Cancel", null).create()
        dialog = prompt
        prompt.setOnDismissListener { dialog = null; activity(false) }
        prompt.setOnShowListener {
            prompt.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val seconds = settings.save(forward, input.text.toString())
                if (seconds == null) input.error = "Enter positive whole seconds."
                else {
                    if (forward) forwardSeconds = seconds else backSeconds = seconds
                    onPreDraw(); prompt.dismiss()
                }
            }
        }
        prompt.show()
        input.requestFocus()
    }
    fun close() {
        if (view.viewTreeObserver.isAlive) view.viewTreeObserver.removeOnPreDrawListener(this)
        dialog?.dismiss(); previous = null; next = null; activity = {}
    }
}
