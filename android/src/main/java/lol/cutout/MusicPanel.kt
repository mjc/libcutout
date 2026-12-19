package lol.cutout

import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Outline
import android.graphics.Typeface
import android.net.Uri
import android.text.format.DateFormat
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileMusicCommandDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStatusDto
import uniffi.cutout_mobile_ffi.MobileMusicPlaybackStateDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileMusicRideEventKindDto
import uniffi.cutout_mobile_ffi.MobileMusicSnapshotDto
import uniffi.cutout_mobile_ffi.musicPlaybackTitleKey
import uniffi.cutout_mobile_ffi.spotifyContentUrl
import java.util.Date

private data class MusicTransportControl(
    val command: MobileMusicCommandDto,
    val glyph: String,
    val labelRes: Int,
)

private fun openNotificationAccessSettings(context: Context, client: AndroidMusicClient) {
    try {
        context.startActivity(client.notificationListenerSettingsIntent())
    } catch (error: ActivityNotFoundException) {
        Log.w("CutoutMusicPanel", "Notification listener settings activity unavailable", error)
    } catch (error: SecurityException) {
        Log.w("CutoutMusicPanel", "Permission denied opening notification listener settings", error)
    }
}

/** Expanded live player and inline Music provider/privacy settings. */
class MusicPanel(
    context: Context,
    private val client: AndroidMusicClient,
    private val ui: CutoutUi = CutoutUi(context),
    private val onOpenSettings: () -> Unit = {},
    private val onHidePlayer: () -> Unit = {},
    private val onDone: () -> Unit = {},
    private val onRequestListenerAccess: () -> Unit = { openNotificationAccessSettings(context, client) },
    private val onChooseSoundCloud: () -> Unit = {},
    private val useInlineSettings: Boolean = false,
) : LinearLayout(context) {
    private val playerPage = ui.column()
    private val horizonHeader = HorizonScreenChrome.buildHeader(context, context.getString(R.string.music_now_playing_title), context.getString(R.string.music_live_player_subtitle), HorizonHeaderStyle.DETAIL)
    private val inlineSettingsPage = MusicSettingsContent(
        context = context,
        client = client,
        ui = ui,
        onRequestListenerAccess = onRequestListenerAccess,
        onChooseSoundCloud = onChooseSoundCloud,
        onOpenPlayer = { showInlineSettings(false) },
    )
    private val artworkFrame = FrameLayout(context).apply {
        background = HorizonScreenChrome.roundedDrawable(
            context,
            HorizonChromeColors.ELEVATED_SURFACE,
            HorizonChromeColors.DIVIDER,
            radiusDp = 16f,
            strokeDp = 1f,
        )
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) {
                outline.setRoundRect(0, 0, view.width, view.height, ui.dp(16).toFloat())
            }
        }
        clipToOutline = true
    }
    private val artworkPlaceholder = ui.icon(CutoutSymbol.MUSIC, HorizonChromeColors.PEACH, 44)
    private val artwork = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER_CROP
        contentDescription = context.getString(R.string.music_artwork)
    }
    private val headerSubtitle = ui.text("", 14f, color = HorizonChromeColors.MUTED_INK).apply {
        tag = "music.player.subtitle"
        visibility = View.GONE
    }
    private val title = ui.text(context.getString(R.string.music_nothing_playing), 22f, true, HorizonChromeColors.INK)
    private val artist = ui.text("", 15f, color = HorizonChromeColors.MUTED_INK)
    private val status = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
    private val accessPrompt = ui.action(context.getString(R.string.music_enable_media_access), primary = true) {
        onRequestListenerAccess()
    }.apply {
        tag = "music.player.enable-access"
        minHeight = ui.dp(52)
        minimumHeight = ui.dp(52)
        visibility = View.GONE
    }
    private val controls = ui.row().apply { gravity = Gravity.CENTER }
    private val controlViews = linkedMapOf<MobileMusicCommandDto, View>()
    private val timeline = ui.column()
    private var renderedTimelineKey: List<String>? = null
    private val spotifyLink = HorizonScreenChrome.buildSecondaryButton(
        context,
        context.getString(R.string.music_spotify_content_link),
        tag = "music.spotify-content-link",
    ) {
        spotifyLinkUrl?.let(::openValidatedLink)
    }.apply {
        visibility = View.GONE
    }
    private var spotifyLinkUrl: String? = null
    private val providerAction = HorizonScreenChrome.buildSecondaryButton(
        context,
        context.getString(R.string.music_open_provider),
        tag = "music.open-provider",
    ) {
        client.openSelectedProvider()
    }
    private var showingInlineSettings = false
    private var lastTopInset = 0
    private var observation: AutoCloseable? = null

    init {
        orientation = VERTICAL
        tag = "music.player.screen"
        setBackgroundColor(HorizonChromeColors.CANVAS)

        playerPage.addView(horizonHeader, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        playerPage.addView(headerSubtitle)

        val form = ui.column().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(ui.dp(20), ui.dp(12), ui.dp(20), ui.dp(28))
        }
        val hero = ui.column().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(0, ui.dp(4), 0, ui.dp(8))
        }
        artworkFrame.addView(
            artworkPlaceholder,
            FrameLayout.LayoutParams(ui.dp(44), ui.dp(44), Gravity.CENTER),
        )
        artworkFrame.addView(
            artwork,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
        )
        hero.addView(artworkFrame, LayoutParams(ui.dp(216), ui.dp(204)))
        val metadata = ui.column().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(0, ui.dp(18), 0, 0)
            title.gravity = Gravity.CENTER
            artist.gravity = Gravity.CENTER
            status.gravity = Gravity.CENTER
            addView(title, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(
                artist,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(4)
                },
            )
            addView(
                status,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(4)
                },
            )
        }
        hero.addView(
            metadata,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        form.addView(hero, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        form.addView(
            accessPrompt,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(12)
            },
        )
        form.addView(
            controls,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
                bottomMargin = ui.dp(18)
            },
        )
        val settingsRow = HorizonScreenChrome.buildFlatRow(
            context = context,
            title = context.getString(R.string.music_settings),
            leadingIcon = CutoutIcon(CutoutSymbol.GEAR, HorizonChromeColors.PEACH),
            showChevron = true,
            showBottomDivider = true,
            tag = "music.open-settings",
        ) {
            if (useInlineSettings) showInlineSettings(true) else onOpenSettings()
        }.apply {
            setPadding(0, ui.dp(12), 0, ui.dp(12))
        }
        form.addView(settingsRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        form.addView(timeline, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        form.addView(
            providerAction,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
            },
        )
        form.addView(
            spotifyLink,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        form.addView(
            HorizonScreenChrome.buildSecondaryButton(
                context,
                context.getString(R.string.music_hide),
            ) { onHidePlayer() },
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        form.addView(
            HorizonScreenChrome.buildSecondaryButton(
                context,
                context.getString(R.string.music_done),
                tag = "music.done",
            ) { onDone() },
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        val scroll = ScrollView(context).apply {
            isFillViewport = true
            addView(form, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        playerPage.addView(scroll, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        addView(playerPage, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        inlineSettingsPage.visibility = View.VISIBLE
        addView(
            ScrollView(context).apply {
                isFillViewport = true
                setBackgroundColor(HorizonChromeColors.CANVAS)
                tag = "music.inline.settings"
                visibility = View.GONE
                addView(inlineSettingsPage, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            },
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
        )
        render(client.latestPresentation)
    }

    fun setTopInset(px: Int) {
        val safePx = px.coerceAtLeast(0)
        if (lastTopInset == safePx) return
        lastTopInset = safePx
        horizonHeader.setTopInset(safePx)
        inlineSettingsPage.setTopInset(safePx)
    }

    /** Switches between Now Playing and Music provider/privacy settings inside this screen. */
    fun showInlineSettings(show: Boolean) {
        showingInlineSettings = show
        playerPage.visibility = if (show) View.GONE else View.VISIBLE
        inlineSettingsPage.visibility = View.VISIBLE
        (inlineSettingsPage.parent as? View)?.visibility = if (show) View.VISIBLE else View.GONE
        if (show) client.refreshHistory()
    }

    fun render(value: AndroidMusicPresentation) {
        val providerName = value.selectedProvider.providerTitle(context)
        headerSubtitle.text = context.getString(R.string.music_live_player_provider, providerName)
        horizonHeader.updateSubtitle(headerSubtitle.text)
        val snapshot = value.snapshot
        title.text = snapshot?.item?.title ?: ui.label(
            musicPlaybackTitleKey(snapshot?.state ?: MobileMusicPlaybackStateDto.UNAVAILABLE),
        )
        artist.text = snapshot?.item?.artist.orEmpty()
        artist.visibility = if (artist.text.isNullOrBlank()) View.GONE else View.VISIBLE
        status.text = value.error ?: value.snapshot?.state?.let { context.getString(it.settingsStateLabel()) }
            ?: context.getString(R.string.music_state_not_connected)
        status.contentDescription = status.text
        accessPrompt.visibility = if (!value.listenerAccessGranted && value.selectedProvider != MobileMusicProviderDto.SOUND_CLOUD) {
            View.VISIBLE
        } else {
            View.GONE
        }
        artwork.setImageBitmap(value.artwork)
        artworkPlaceholder.visibility = if (value.artwork == null) View.VISIBLE else View.GONE
        val visibleCommands = value.availableCommands(includePrevious = true, includeOpenProvider = false).toSet()
        val controlsByCommand = listOf(
            MusicTransportControl(MobileMusicCommandDto.PREVIOUS, "‹", R.string.music_previous),
            MusicTransportControl(MobileMusicCommandDto.PAUSE, "Ⅱ", R.string.music_pause),
            MusicTransportControl(MobileMusicCommandDto.PLAY, "▶", R.string.music_play),
            MusicTransportControl(MobileMusicCommandDto.NEXT, "›", R.string.music_next),
        )
        controlViews.keys.toList().filterNot(visibleCommands::contains).forEach { controlViews[it]?.visibility = View.GONE }
        controlsByCommand.filter { it.command in visibleCommands }.forEach { control ->
            addControl(control.glyph, context.getString(control.labelRes), control.command).visibility = View.VISIBLE
        }
        val caps = snapshot?.capabilities
        providerAction.text = context.getString(R.string.music_open_named_provider, providerName)
        providerAction.visibility = if (
            value.selectedProvider == MobileMusicProviderDto.SOUND_CLOUD || caps?.openProvider == true || snapshot == null
        ) {
            View.VISIBLE
        } else {
            View.GONE
        }

        val events = value.history?.events.orEmpty().filter {
            it.kind != MobileMusicRideEventKindDto.PROVIDER_DISCONNECTED &&
                !(it.kind == MobileMusicRideEventKindDto.STOPPED && it.itemIdentifier == null && it.title == null)
        }
        val timelineKey = events.map {
            listOf(it.sequence.toString(), it.kind.name, it.itemIdentifier.orEmpty(), it.title.orEmpty(), it.artist.orEmpty())
                .joinToString("|")
        }
        if (timelineKey != renderedTimelineKey) {
            timeline.removeAllViews()
            renderedTimelineKey = timelineKey
            if (events.isNotEmpty()) {
                timeline.addView(
                    HorizonScreenChrome.buildSectionLabel(context, context.getString(R.string.music_timeline_title)),
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
                events.forEach { event ->
                    val titleText = event.title ?: context.getString(R.string.music_history_opaque_item)
                    val providerTitle = event.provider.providerTitle(context)
                    val subtitle = "${event.kind.timelineTitle(context)} · $providerTitle" +
                        (event.artist?.takeIf(String::isNotBlank)?.let { " · $it" } ?: "")
                    val eventRow = ui.row().apply {
                        gravity = Gravity.CENTER_VERTICAL
                        setPadding(0, ui.dp(10), 0, ui.dp(10))
                        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                        val eventMetadata = ui.column()
                        eventMetadata.addView(
                            ui.text(titleText, 15f, true, HorizonChromeColors.INK),
                            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                        )
                        eventMetadata.addView(
                            ui.text(subtitle, 13f, color = HorizonChromeColors.MUTED_INK),
                            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                        )
                        addView(eventMetadata, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                        addView(
                            ui.text(DateFormat.getTimeFormat(context).format(Date(event.wallClockAtMs.toLong())), 12f, color = HorizonChromeColors.MUTED_INK),
                            LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                        )
                    }
                    timeline.addView(eventRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                    if (event.provider == MobileMusicProviderDto.SPOTIFY) {
                        event.itemIdentifier?.takeIf(String::isNotBlank)?.let(::spotifyContentLink)?.let { url ->
                            timeline.addView(
                                HorizonScreenChrome.buildSecondaryButton(
                                    context,
                                    context.getString(R.string.music_spotify_content_link),
                                    tag = "music.timeline.spotify-link",
                                    minHeightDp = 44,
                                ) { openValidatedLink(url) },
                                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                                    topMargin = ui.dp(6)
                                    bottomMargin = ui.dp(6)
                                },
                            )
                        }
                    }
                }
            }
        }
        spotifyLinkUrl = contentLink(snapshot)
        spotifyLink.visibility = if (spotifyLinkUrl == null) View.GONE else View.VISIBLE
        inlineSettingsPage.render(value)
    }

    private fun contentLink(snapshot: MobileMusicSnapshotDto?): String? =
        if (snapshot?.provider == MobileMusicProviderDto.SPOTIFY) {
            snapshot.item?.identifier?.let(::spotifyContentLink)
        } else {
            null
        }

    private fun spotifyContentLink(identifier: String): String? {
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

    private fun openValidatedLink(value: String) {
        try {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(value)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (error: ActivityNotFoundException) {
            status.text = error.localizedMessage ?: context.getString(R.string.music_provider_unavailable)
        } catch (error: SecurityException) {
            status.text = error.localizedMessage ?: context.getString(R.string.music_provider_unavailable)
        }
    }

    private fun addControl(glyph: String, label: String, command: MobileMusicCommandDto): View {
        controlViews[command]?.let { return it }
        val primary = command == MobileMusicCommandDto.PLAY || command == MobileMusicCommandDto.PAUSE
        val size = ui.dp(if (primary) 56 else 48)
        val view = Button(context).apply {
            text = glyph
            textSize = if (primary) 20f else 22f
            isAllCaps = false
            includeFontPadding = false
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            gravity = Gravity.CENTER
            setTextColor(if (primary) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
            minWidth = size
            minimumWidth = size
            minHeight = size
            minimumHeight = size
            setPadding(0, 0, 0, 0)
            elevation = 0f
            stateListAnimator = null
            background = HorizonScreenChrome.clickableBackground(
                context,
                if (primary) HorizonChromeColors.PEACH else HorizonChromeColors.SECONDARY_BUTTON_FILL,
                radiusDp = if (primary) 28f else 24f,
            )
            contentDescription = label
            tag = "music.command.${command.name.lowercase()}"
            setOnClickListener { client.command(command) }
        }
        controls.addView(
            view,
            musicCommandInsertionIndex(controls, controlViews, command),
            LayoutParams(size, size).apply {
                marginStart = ui.dp(10)
                marginEnd = ui.dp(10)
            },
        )
        controlViews[command] = view
        return view
    }

    fun dispose() {
        observation?.close()
        observation = null
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (observation == null) observation = client.observe(::render)
    }

    override fun onDetachedFromWindow() {
        dispose()
        super.onDetachedFromWindow()
    }
}

/** Provider selection, notification-access setup, and Ride listening history privacy controls. */
class MusicSettingsPanel(
    context: Context,
    private val client: AndroidMusicClient,
    private val ui: CutoutUi = CutoutUi(context),
    private val onRequestListenerAccess: () -> Unit,
    private val onChooseSoundCloud: () -> Unit = {},
    private val onOpenPlayer: (() -> Unit)? = null,
) : ScrollView(context) {
    private val content = MusicSettingsContent(
        context = context,
        client = client,
        ui = ui,
        onRequestListenerAccess = onRequestListenerAccess,
        onChooseSoundCloud = onChooseSoundCloud,
        onOpenPlayer = onOpenPlayer,
    )
    private var observation: AutoCloseable? = null

    init {
        isFillViewport = true
        setBackgroundColor(HorizonChromeColors.CANVAS)
        tag = "music.settings.screen"
        addView(content, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        render(client.latestPresentation)
        client.refreshHistory()
    }

    fun render(value: AndroidMusicPresentation) = content.render(value)

    fun setTopInset(px: Int) = content.setTopInset(px)

    fun dispose() {
        observation?.close()
        observation = null
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (observation == null) observation = client.observe(::render)
    }

    override fun onDetachedFromWindow() {
        dispose()
        super.onDetachedFromWindow()
    }
}

private class MusicSettingsContent(
    context: Context,
    private val client: AndroidMusicClient,
    private val ui: CutoutUi,
    private val onRequestListenerAccess: () -> Unit,
    private val onChooseSoundCloud: () -> Unit,
    private val onOpenPlayer: (() -> Unit)?,
) : LinearLayout(context) {
    private val horizonHeader = HorizonScreenChrome.buildHeader(
        context,
        context.getString(R.string.music_title),
        context.getString(R.string.music_live_player_subtitle),
        HorizonHeaderStyle.DETAIL,
    )
    private var lastTopInset = 0
    private val status = ui.text("", 14f, color = HorizonChromeColors.MUTED_INK)
    private val accessExplanation = HorizonScreenChrome.buildInfoBox(
        context,
        context.getString(R.string.music_access_explanation),
    )
    private val accessAction = ui.action(context.getString(R.string.music_enable_media_access), primary = true) {
        onRequestListenerAccess()
    }.apply {
        tag = "music.enable-media-access"
        minHeight = ui.dp(52)
        minimumHeight = ui.dp(52)
    }
    private val connectAction = HorizonScreenChrome.buildSecondaryButton(
        context,
        context.getString(R.string.music_connect_provider),
        tag = "music.connect-provider",
    ) {
        client.connectOrRetrySelectedProvider()
    }
    private val openProviderAction = HorizonScreenChrome.buildSecondaryButton(
        context,
        context.getString(R.string.music_open_provider),
        tag = "music.open-provider",
    ) {
        client.openProviderFromSettings()
    }
    private val spotifyDisconnect = HorizonScreenChrome.buildSecondaryButton(
        context,
        context.getString(R.string.music_spotify_disconnect),
        tag = "music.disconnect-spotify",
    ) {
        HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setMessage(R.string.music_spotify_disconnect_confirm)
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.music_spotify_disconnect) { _, _ -> client.disconnectSpotify() },
            positiveColor = HorizonTokens.CORAL,
        )
    }
    private val soundCloudChoose = ui.action(context.getString(R.string.music_soundcloud_choose_music), primary = true) {
        onChooseSoundCloud()
    }.apply {
        tag = "music.soundcloud.choose-music"
        minHeight = ui.dp(52)
        minimumHeight = ui.dp(52)
    }
    private val providerError = ui.text("", 13f, color = HorizonTokens.CORAL)
    private val providers = ui.column()
    private val providerRows = linkedMapOf<MobileMusicProviderDto, ProviderRowViews>()
    private var bindingHistorySwitch = false
    private var lastActivePolicy = MobileMusicHistoryPolicyDto.HUMAN_READABLE
    private val historySwitch = Switch(context).apply {
        tag = "music.history.switch"
        contentDescription = context.getString(R.string.music_ride_listening_history)
        HorizonScreenChrome.applyHorizonSwitchStyle(this, context)
        setOnCheckedChangeListener { _, checked ->
            if (bindingHistorySwitch) return@setOnCheckedChangeListener
            client.setHistoryPolicy(if (checked) lastActivePolicy else MobileMusicHistoryPolicyDto.DISABLED)
        }
    }
    private val historyPolicies = ui.column()
    private val historyStatus = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
    private val historyExplanation = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
    private val forgetHistory = HorizonScreenChrome.buildSecondaryButton(
        context,
        context.getString(R.string.music_history_forget),
        tag = "music.history.forget",
    ) {
        client.deleteCurrentHistory()
    }
    private val openPlayerAction = HorizonScreenChrome.buildSecondaryButton(
        context,
        context.getString(R.string.music_open_player),
        "music.open-player",
    ) {
        onOpenPlayer?.invoke()
    }.apply {
        visibility = if (onOpenPlayer != null) View.VISIBLE else View.GONE
    }

    init {
        orientation = VERTICAL
        setPadding(0, 0, 0, ui.dp(28))
        setBackgroundColor(HorizonChromeColors.CANVAS)
        addView(
            horizonHeader,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        val body = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(4), ui.dp(20), 0)
        }
        body.addView(
            section(R.string.music_provider_title) {
                addView(providers, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                addView(
                    status,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
                addView(
                    accessExplanation,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
                addView(
                    accessAction,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(12)
                    },
                )
                addView(
                    connectAction,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
                addView(
                    openProviderAction,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
                addView(
                    spotifyDisconnect,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
                addView(
                    soundCloudChoose,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
                addView(
                    providerError,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(8)
                    },
                )
            },
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        body.addView(
            section(R.string.music_privacy_heading) {
                addView(
                    ui.row().apply {
                        minimumHeight = ui.dp(52)
                        setPadding(0, ui.dp(10), 0, ui.dp(10))
                        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                        addView(
                            ui.text(context.getString(R.string.music_ride_listening_history), 16f, false, HorizonChromeColors.INK),
                            LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                        )
                        addView(historySwitch)
                    },
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
                addView(
                    HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.music_history_privacy_card)),
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(12)
                        bottomMargin = ui.dp(8)
                    },
                )
                addView(historyPolicies, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                addView(
                    historyStatus,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
                addView(
                    historyExplanation,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(6)
                    },
                )
                addView(
                    forgetHistory,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(12)
                    },
                )
            },
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        body.addView(
            openPlayerAction,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(16)
            },
        )
        addView(body, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    fun setTopInset(px: Int) {
        val safePx = px.coerceAtLeast(0)
        if (lastTopInset == safePx) return
        lastTopInset = safePx
        horizonHeader.setTopInset(safePx)
    }

    fun render(value: AndroidMusicPresentation) {
        status.text = when {
            value.selectedProvider == MobileMusicProviderDto.SOUND_CLOUD -> context.getString(R.string.music_soundcloud_ready)
            !value.listenerAccessGranted -> context.getString(R.string.music_access_required)
            value.error != null -> value.error
            else -> context.getString(R.string.music_access_enabled)
        }
        accessAction.visibility = if (value.listenerAccessGranted || value.selectedProvider == MobileMusicProviderDto.SOUND_CLOUD) {
            View.GONE
        } else {
            View.VISIBLE
        }
        accessExplanation.visibility = accessAction.visibility
        // Android session control is unavailable until the user grants notification access.
        connectAction.visibility = if (
            !value.listenerAccessGranted ||
            value.spotifyDisconnectPending ||
            value.selectedProvider == MobileMusicProviderDto.SOUND_CLOUD
        ) {
            View.GONE
        } else {
            View.VISIBLE
        }
        openProviderAction.text = context.getString(R.string.music_open_named_provider, value.selectedProvider.providerTitle(context))
        spotifyDisconnect.visibility = if (value.selectedProvider == MobileMusicProviderDto.SPOTIFY) View.VISIBLE else View.GONE
        spotifyDisconnect.isEnabled = !value.spotifyDisconnectPending
        spotifyDisconnect.text = context.getString(
            if (value.spotifyDisconnectError != null) R.string.music_spotify_disconnect_retry else R.string.music_spotify_disconnect,
        )
        soundCloudChoose.visibility = if (value.selectedProvider == MobileMusicProviderDto.SOUND_CLOUD) View.VISIBLE else View.GONE
        providerError.text = when {
            value.spotifyDisconnectPending -> context.getString(R.string.music_spotify_disconnect_pending)
            !value.listenerAccessGranted && value.selectedProvider != MobileMusicProviderDto.SOUND_CLOUD -> ""
            else -> value.spotifyDisconnectError ?: value.error.orEmpty()
        }
        providerError.visibility = if (providerError.text.isNullOrBlank()) View.GONE else View.VISIBLE

        listOf(
            MobileMusicProviderDto.APPLE_MUSIC to context.getString(R.string.music_apple_music),
            MobileMusicProviderDto.SPOTIFY to context.getString(R.string.music_spotify),
            MobileMusicProviderDto.SOUND_CLOUD to context.getString(R.string.music_soundcloud),
        ).forEach { (provider, label) ->
            val selected = value.selectedProvider == provider
            val rowViews = providerRows.getOrPut(provider) {
                val icon = ui.icon(CutoutSymbol.MUSIC, HorizonChromeColors.MUTED_INK, 20)
                val labelView = ui.text(label, 16f, false, HorizonChromeColors.INK)
                val statusView = ui.text("", 14f, true, HorizonChromeColors.MUTED_INK)
                val root = LinearLayout(context).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    minimumHeight = ui.dp(54)
                    setPadding(0, ui.dp(11), 0, ui.dp(11))
                    background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
                    foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                    isClickable = true
                    isFocusable = true
                    setOnClickListener { client.selectProvider(provider) }
                    tag = when (provider) {
                        MobileMusicProviderDto.APPLE_MUSIC -> "music.provider.apple_music"
                        MobileMusicProviderDto.SPOTIFY -> "music.provider.spotify"
                        MobileMusicProviderDto.SOUND_CLOUD -> "music.provider.soundcloud"
                    }
                    addView(icon, LayoutParams(ui.dp(22), ui.dp(22)).apply { marginEnd = ui.dp(12) })
                    addView(labelView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    addView(statusView)
                }
                providers.addView(root, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                ProviderRowViews(root, icon, labelView, statusView)
            }
            val (stateLabel, stateColor) = providerRowStatus(value, provider)
            if (rowViews.selected != selected) {
                rowViews.selected = selected
                rowViews.root.isSelected = selected
                rowViews.icon.setImageDrawable(
                    CutoutIcon(
                        CutoutSymbol.MUSIC,
                        if (selected) HorizonChromeColors.PEACH else HorizonChromeColors.MUTED_INK,
                    ),
                )
                rowViews.label.typeface = Typeface.create("sans-serif", if (selected) Typeface.BOLD else Typeface.NORMAL)
            }
            if (rowViews.statusLabel != stateLabel) {
                rowViews.statusLabel = stateLabel
                rowViews.status.text = stateLabel
            }
            if (rowViews.statusColor != stateColor) {
                rowViews.statusColor = stateColor
                rowViews.status.setTextColor(stateColor)
            }
        }

        val providerSupportsHistory = value.selectedProvider != MobileMusicProviderDto.SOUND_CLOUD
        if (value.historyPolicy != MobileMusicHistoryPolicyDto.DISABLED) {
            lastActivePolicy = value.historyPolicy
        }
        bindingHistorySwitch = true
        historySwitch.isChecked = value.historyPolicy != MobileMusicHistoryPolicyDto.DISABLED
        historySwitch.isEnabled = providerSupportsHistory
        bindingHistorySwitch = false

        listOf(
            MobileMusicHistoryPolicyDto.DISABLED to context.getString(R.string.music_history_disabled),
            MobileMusicHistoryPolicyDto.OPAQUE_ITEM to context.getString(R.string.music_history_opaque),
            MobileMusicHistoryPolicyDto.HUMAN_READABLE to context.getString(R.string.music_history_human_readable),
        ).forEachIndexed { index, (policy, label) ->
            val selected = value.historyPolicy == policy
            val row = historyPolicies.getChildAt(index) as? Button ?: Button(context).apply {
                isAllCaps = false
                includeFontPadding = false
                textSize = 15f
                gravity = Gravity.CENTER_VERTICAL or Gravity.START
                textAlignment = View.TEXT_ALIGNMENT_VIEW_START
                minimumHeight = ui.dp(50)
                minHeight = ui.dp(50)
                minWidth = 0
                minimumWidth = 0
                setPadding(0, ui.dp(10), 0, ui.dp(10))
                elevation = 0f
                stateListAnimator = null
                background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
                foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                tag = "music.history.policy.${policy.name.lowercase()}"
                setOnClickListener { client.setHistoryPolicy(policy) }
            }
            if (row.parent == null) {
                historyPolicies.addView(row, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            row.text = if (selected) "✓  $label" else label
            row.typeface = Typeface.create("sans-serif", if (selected) Typeface.BOLD else Typeface.NORMAL)
            row.setTextColor(if (selected) HorizonChromeColors.PEACH else HorizonChromeColors.INK)
            row.isSelected = selected
            row.isEnabled = providerSupportsHistory
        }
        historyPolicies.isEnabled = providerSupportsHistory
        historyPolicies.alpha = if (providerSupportsHistory) 1f else 0.55f
        historyStatus.text = value.historyError ?: when (value.history?.status) {
            MobileMusicHistoryStatusDto.UNAVAILABLE -> context.getString(R.string.music_history_unavailable)
            MobileMusicHistoryStatusDto.DELETED -> context.getString(R.string.music_history_deleted)
            MobileMusicHistoryStatusDto.REDACTED -> context.getString(R.string.music_history_redacted)
            MobileMusicHistoryStatusDto.AVAILABLE -> context.getString(R.string.music_history_available)
            MobileMusicHistoryStatusDto.DISABLED -> context.getString(R.string.music_history_disabled)
            MobileMusicHistoryStatusDto.MISSING, null -> ""
        }
        if (!providerSupportsHistory) {
            historyStatus.text = context.getString(R.string.music_history_provider_unavailable)
        }
        historyStatus.contentDescription = historyStatus.text
        historyExplanation.text = context.getString(
            when (value.historyPolicy) {
                MobileMusicHistoryPolicyDto.DISABLED -> R.string.music_history_disabled_explanation
                MobileMusicHistoryPolicyDto.OPAQUE_ITEM -> R.string.music_history_opaque_explanation
                MobileMusicHistoryPolicyDto.HUMAN_READABLE -> R.string.music_history_human_readable_explanation
            },
        ) + " " + context.getString(R.string.music_history_privacy)
        historyExplanation.visibility = if (providerSupportsHistory) View.VISIBLE else View.GONE
        forgetHistory.visibility = if (value.history?.events?.isNotEmpty() == true) View.VISIBLE else View.GONE
    }

    private data class ProviderRowViews(
        val root: LinearLayout,
        val icon: ImageView,
        val label: TextView,
        val status: TextView,
        var selected: Boolean? = null,
        var statusLabel: String? = null,
        var statusColor: Int? = null,
    )

    private data class ProviderStatusPresentation(val label: String, val color: Int)

    private fun providerRowStatus(
        value: AndroidMusicPresentation,
        provider: MobileMusicProviderDto,
    ): ProviderStatusPresentation = when {
        value.selectedProvider != provider -> ProviderStatusPresentation(
            context.getString(R.string.music_provider_disconnected),
            HorizonChromeColors.MUTED_INK,
        )
        provider == MobileMusicProviderDto.SOUND_CLOUD -> ProviderStatusPresentation(
            context.getString(R.string.connected),
            HorizonChromeColors.MINT,
        )
        !value.listenerAccessGranted -> ProviderStatusPresentation(
            context.getString(R.string.music_state_authorization_needed_short),
            HorizonChromeColors.PEACH,
        )
        value.snapshot?.state == MobileMusicPlaybackStateDto.PLAYING ||
            value.snapshot?.state == MobileMusicPlaybackStateDto.PAUSED -> ProviderStatusPresentation(
            context.getString(R.string.connected),
            HorizonChromeColors.MINT,
        )
        else -> ProviderStatusPresentation(
            context.getString(R.string.music_provider_selected),
            HorizonChromeColors.PEACH,
        )
    }

    private fun section(title: Int, content: LinearLayout.() -> Unit): LinearLayout = ui.column().apply {
        setBackgroundColor(HorizonChromeColors.CANVAS)
        addView(
            HorizonScreenChrome.buildSectionLabel(context, context.getString(title)),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        content()
    }
}

internal fun MobileMusicPlaybackStateDto.settingsStateLabel(): Int = when (this) {
    MobileMusicPlaybackStateDto.PLAYING -> R.string.music_state_playing
    MobileMusicPlaybackStateDto.PAUSED -> R.string.music_state_paused
    MobileMusicPlaybackStateDto.STOPPED -> R.string.music_state_stopped
    MobileMusicPlaybackStateDto.BUFFERING -> R.string.music_state_buffering
    MobileMusicPlaybackStateDto.INTERRUPTED -> R.string.music_state_interrupted
    MobileMusicPlaybackStateDto.UNAUTHORIZED -> R.string.music_state_unauthorized
    MobileMusicPlaybackStateDto.UNAVAILABLE -> R.string.music_state_unavailable
    MobileMusicPlaybackStateDto.DISCONNECTED -> R.string.music_state_disconnected
    MobileMusicPlaybackStateDto.STALE -> R.string.music_state_stale
}

internal fun MobileMusicProviderDto.providerTitle(context: Context): String = when (this) {
    MobileMusicProviderDto.APPLE_MUSIC -> context.getString(R.string.music_apple_music)
    MobileMusicProviderDto.SPOTIFY -> context.getString(R.string.music_spotify)
    MobileMusicProviderDto.SOUND_CLOUD -> context.getString(R.string.music_soundcloud)
}

private fun MobileMusicRideEventKindDto.timelineTitle(context: Context): String = when (this) {
    MobileMusicRideEventKindDto.PLAY -> context.getString(R.string.music_timeline_play)
    MobileMusicRideEventKindDto.PAUSE -> context.getString(R.string.music_timeline_pause)
    MobileMusicRideEventKindDto.SKIP -> context.getString(R.string.music_timeline_skip)
    MobileMusicRideEventKindDto.ITEM_CHANGED -> context.getString(R.string.music_timeline_item_changed)
    MobileMusicRideEventKindDto.STOPPED -> context.getString(R.string.music_timeline_stopped)
    MobileMusicRideEventKindDto.PROVIDER_DISCONNECTED -> context.getString(R.string.music_timeline_disconnected)
}
