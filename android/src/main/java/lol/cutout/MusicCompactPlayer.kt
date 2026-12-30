package lol.cutout

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.text.TextUtils
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileMusicCommandDto
import uniffi.cutout_mobile_ffi.MobileMusicPlaybackStateDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.musicPlaybackTitleKey
import uniffi.cutout_mobile_ffi.spotifyContentUrl

internal fun validatedSpotifyContentUrl(identifier: String): String? {
    val url = try {
        spotifyContentUrl(identifier)
    } catch (_: Exception) {
        return null
    } ?: return null
    val parsed = try {
        Uri.parse(url)
    } catch (_: IllegalArgumentException) {
        return null
    }
    return url.takeIf { parsed.scheme == "https" && parsed.host == "open.spotify.com" }
}

/** Show a compact player only when there is an item to display. */
internal fun AndroidMusicPresentation.showsCompactPlayer(): Boolean {
    val current = snapshot ?: return false
    val hasItem = current.item != null
    if (!hasItem) return false
    val state = current.state
    return when (state) {
        MobileMusicPlaybackStateDto.PLAYING,
        MobileMusicPlaybackStateDto.PAUSED,
        MobileMusicPlaybackStateDto.BUFFERING,
        MobileMusicPlaybackStateDto.INTERRUPTED -> true
        MobileMusicPlaybackStateDto.STOPPED,
        MobileMusicPlaybackStateDto.DISCONNECTED,
        MobileMusicPlaybackStateDto.STALE -> hasItem
        MobileMusicPlaybackStateDto.UNAVAILABLE -> hasItem && snapshot?.capabilities?.play == true
        MobileMusicPlaybackStateDto.UNAUTHORIZED -> false
    }
}

/** Applies the same playback-state gates Swift uses before showing provider commands. */
internal fun AndroidMusicPresentation.availableCommands(
    includePrevious: Boolean,
    includeOpenProvider: Boolean,
): List<MobileMusicCommandDto> {
    val current = this.snapshot ?: return emptyList()
    if (!listenerAccessGranted && selectedProvider != MobileMusicProviderDto.SOUND_CLOUD) return emptyList()
    val caps = current.capabilities
    val state = current.state
    val commands = mutableListOf<MobileMusicCommandDto>()
    if (includePrevious && state in setOf(MobileMusicPlaybackStateDto.PLAYING, MobileMusicPlaybackStateDto.PAUSED) && caps.previous) {
        commands += MobileMusicCommandDto.PREVIOUS
    }
    when (state) {
        MobileMusicPlaybackStateDto.PLAYING, MobileMusicPlaybackStateDto.BUFFERING ->
            if (caps.pause) commands += MobileMusicCommandDto.PAUSE
        MobileMusicPlaybackStateDto.PAUSED, MobileMusicPlaybackStateDto.STOPPED,
        MobileMusicPlaybackStateDto.DISCONNECTED, MobileMusicPlaybackStateDto.STALE,
        MobileMusicPlaybackStateDto.UNAVAILABLE -> if (caps.play) commands += MobileMusicCommandDto.PLAY
        MobileMusicPlaybackStateDto.INTERRUPTED, MobileMusicPlaybackStateDto.UNAUTHORIZED -> Unit
    }
    if (state in setOf(MobileMusicPlaybackStateDto.PLAYING, MobileMusicPlaybackStateDto.PAUSED) && caps.next) {
        commands += MobileMusicCommandDto.NEXT
    }
    if (includeOpenProvider && commands.none { it == MobileMusicCommandDto.PLAY || it == MobileMusicCommandDto.PAUSE || it == MobileMusicCommandDto.NEXT } && caps.openProvider) {
        commands += MobileMusicCommandDto.OPEN_PROVIDER
    }
    return commands
}

/** Insert newly available controls without moving existing accessibility targets. */
internal fun musicCommandInsertionIndex(
    parent: LinearLayout,
    existing: Map<MobileMusicCommandDto, View>,
    command: MobileMusicCommandDto,
): Int {
    val order = listOf(
        MobileMusicCommandDto.PREVIOUS,
        MobileMusicCommandDto.PLAY,
        MobileMusicCommandDto.PAUSE,
        MobileMusicCommandDto.NEXT,
        MobileMusicCommandDto.OPEN_PROVIDER,
    )
    val next = order.dropWhile { it != command }.drop(1)
        .firstNotNullOfOrNull { existing[it]?.takeIf { view -> view.parent === parent } }
    return next?.let(parent::indexOfChild) ?: parent.childCount
}

/** Map-scoped compact live player; only commands advertised by the current Rust-projected snapshot render. */
class MusicCompactPlayer(
    context: Context,
    private val client: AndroidMusicClient,
    private val ui: CutoutUi = CutoutUi(context),
    private val onOpenDetails: () -> Unit = {},
) : LinearLayout(context) {
    private val artwork = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER_CROP
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.ELEVATED_SURFACE, radiusDp = 8f)
        contentDescription = context.getString(R.string.music_artwork)
    }
    private val itemTitle = ui.text(context.getString(R.string.music_nothing_playing), 14f, true).apply {
        tag = "music.now-playing-title"
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
    }
    private val itemArtist = ui.text("", 12f, color = ui.muted).apply {
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
    }
    private val controls = ui.row()
    private val commandButtons = linkedMapOf<MobileMusicCommandDto, TextView>()
    private val contentLink = TextView(context).apply {
        text = "↗"
        textSize = 17f
        setTextColor(HorizonChromeColors.PEACH)
        gravity = Gravity.CENTER
        minWidth = ui.dp(44)
        minHeight = ui.dp(44)
        tag = "music.spotify-content-link"
        contentDescription = context.getString(R.string.music_spotify_content_link)
        visibility = View.GONE
    }
    private val expandChevron = ui.icon(CutoutSymbol.CHEVRON, ui.muted, 14)
    private val track = ui.row().apply {
        gravity = Gravity.CENTER_VERTICAL
        tag = "music.expand"
        setOnClickListener { onOpenDetails() }
        isClickable = true
        isFocusable = true
        contentDescription = context.getString(R.string.music_expand)
    }

    init {
        orientation = HORIZONTAL
        tag = "music.compact-player"
        background = android.graphics.drawable.GradientDrawable().apply {
            setColor(0xFF121019.toInt())
            cornerRadius = ui.dp(0).toFloat()
        }
        gravity = Gravity.CENTER_VERTICAL
        setPadding(ui.dp(8), 0, ui.dp(4), 0)
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        track.addView(artwork, LayoutParams(ui.dp(32), ui.dp(32)))
        val metadata = ui.column().apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(10), 0, ui.dp(4), 0)
            addView(itemTitle, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(itemArtist, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        track.addView(metadata, LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f))
        track.addView(expandChevron, LayoutParams(ui.dp(14), ui.dp(14)).apply { marginEnd = ui.dp(4) })
        addView(track, LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f))
        addView(contentLink, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT))
        addView(controls, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT))
    }

    fun render(state: AndroidMusicPresentation) {
        val snapshot = state.snapshot
        itemTitle.text = snapshot?.item?.title ?: ui.label(
            musicPlaybackTitleKey(snapshot?.state ?: MobileMusicPlaybackStateDto.UNAVAILABLE),
        )
        itemArtist.text = snapshot?.item?.artist.orEmpty()
        itemArtist.visibility = if (itemArtist.text.isNullOrBlank()) View.GONE else View.VISIBLE
        val statusLabel = context.getString((snapshot?.state ?: MobileMusicPlaybackStateDto.UNAVAILABLE).settingsStateLabel())
        track.contentDescription = listOfNotNull(
            context.getString(R.string.music_expand),
            snapshot?.item?.title?.takeIf(String::isNotBlank),
            snapshot?.item?.artist?.takeIf(String::isNotBlank),
            statusLabel,
        ).joinToString(", ")
        artwork.setImageBitmap(state.artwork)
        val spotifyUrl = snapshot?.takeIf { it.provider == MobileMusicProviderDto.SPOTIFY }
            ?.item?.identifier?.let(::validatedSpotifyUri)
        contentLink.visibility = if (spotifyUrl == null) View.GONE else View.VISIBLE
        contentLink.setOnClickListener {
            spotifyUrl?.let(::openExternalLink)
        }
        val visibleCommands = state.availableCommands(includePrevious = false, includeOpenProvider = false)
            .filter { it == MobileMusicCommandDto.PLAY || it == MobileMusicCommandDto.PAUSE }.toSet()
        val symbols = mapOf(
            MobileMusicCommandDto.PLAY to "▶",
            MobileMusicCommandDto.PAUSE to "Ⅱ",
            MobileMusicCommandDto.NEXT to "›",
            MobileMusicCommandDto.OPEN_PROVIDER to "↗",
        )
        commandButtons.keys.toList().filterNot(visibleCommands::contains).forEach { commandButtons[it]?.visibility = View.GONE }
        visibleCommands.forEach { command -> addCommand(symbols.getValue(command), command).visibility = View.VISIBLE }
    }

    private fun validatedSpotifyUri(identifier: String): String? = validatedSpotifyContentUrl(identifier)

    private fun openExternalLink(url: String) {
        try {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (error: ActivityNotFoundException) {
            Log.w(TAG, "Unable to open Spotify content link", error)
        } catch (error: SecurityException) {
            Log.w(TAG, "Permission denied opening Spotify content link", error)
        }
    }

    private fun addCommand(title: String, command: MobileMusicCommandDto): TextView {
        commandButtons[command]?.let { return it }
        val label = when (command) {
            MobileMusicCommandDto.PLAY -> context.getString(R.string.music_play)
            MobileMusicCommandDto.PAUSE -> context.getString(R.string.music_pause)
            MobileMusicCommandDto.PREVIOUS -> context.getString(R.string.music_previous)
            MobileMusicCommandDto.NEXT -> context.getString(R.string.music_next)
            MobileMusicCommandDto.OPEN_PROVIDER -> context.getString(R.string.music_open_provider)
        }
        val button = TextView(context).apply {
            tag = "music.command.${command.name.lowercase()}"
            text = title
            textSize = 18f
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setTextColor(HorizonChromeColors.PEACH)
            gravity = Gravity.CENTER
            minWidth = ui.dp(48)
            minHeight = ui.dp(44)
            setOnClickListener { client.command(command) }
            isClickable = true
            isFocusable = true
            contentDescription = label
        }
        controls.addView(
            button,
            musicCommandInsertionIndex(controls, commandButtons, command),
            LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT),
        )
        commandButtons[command] = button
        return button
    }

    private companion object {
        const val TAG = "CutoutMusicCompact"
    }
}
