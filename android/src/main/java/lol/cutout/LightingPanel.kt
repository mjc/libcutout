package lol.cutout

import android.animation.ValueAnimator
import android.app.AlertDialog
import android.app.TimePickerDialog
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Looper
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.animation.LinearInterpolator
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileLightingPlaybackDto
import uniffi.cutout_mobile_ffi.MobileMelkClockDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingException
import uniffi.cutout_mobile_ffi.MobileMelkLightingPatternDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingRestoreStateDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionCore
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionStateDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingCommandStatusDto
import uniffi.cutout_mobile_ffi.MobileMelkScheduleDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingPresetDto
import uniffi.cutout_mobile_ffi.mobileMelkLightingPatternCatalog
import uniffi.cutout_mobile_ffi.mobileMelkCommandStatus
import uniffi.cutout_mobile_ffi.mobileMelkMusicEffects
import java.util.Calendar
import java.util.Locale
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt

/** Standalone MELK RGB route. Connection identity, profile validation and command framing stay Rust-owned. */
class LightingPanel(
    context: Context,
    private val client: AndroidMelkLightingClient,
    private val onCancel: () -> Unit = { client.stopIfUnpaired() },
    private val onSubmitSchedule: ((MobileMelkScheduleDto, MobileMelkClockDto) -> Boolean)? = null,
    private val onRequestBluetooth: () -> Unit,
) : ScrollView(context), HorizonTopInsetTarget {
    private val ui = CutoutUi(context)
    private val root = ui.column()
    private val headerTitle = ui.title(ui.label("lighting.title"))
    private val headerSubtitle = ui.text("", 14f, color = ui.muted).apply {
        tag = "lighting.accessory.status"
    }
    private val connectionName = ui.text("", 16f, true).apply {
        tag = "lighting.accessory.name"
    }
    private val accessoryDetails = ImageButton(context).apply {
        tag = "lighting.accessory.details"
        contentDescription = ui.label("lighting.accessory.details")
        setImageDrawable(CutoutIcon(CutoutSymbol.INFO, ui.muted))
        setPadding(ui.dp(12), ui.dp(12), ui.dp(12), ui.dp(12))
        background = null
        isFocusable = true
        setOnClickListener { showDetails() }
    }
    private val horizonHeader: HorizonScreenHeaderView
    private val headerRow = ui.row()
    private val controls = ui.column()
    private val mainControls = ui.column()
    private val presetsCard = card().apply { visibility = View.GONE }
    private val presetsList = ui.column()
    private val presetsFooter = ui.column()
    private val presetNameInput = EditText(context).apply {
        hint = ui.label("lighting.preset.name")
        setTextColor(HorizonChromeColors.INK)
        setHintTextColor(HorizonChromeColors.MUTED_INK)
        setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
        minimumHeight = ui.dp(48)
        background = HorizonScreenChrome.roundedDrawable(
            context,
            HorizonChromeColors.INPUT_FILL,
            HorizonChromeColors.INPUT_BORDER,
            radiusDp = 12f,
            strokeDp = 1f,
        )
        setSingleLine(true)
        contentDescription = ui.label("lighting.preset.name")
    }
    private var observation: AutoCloseable? = null
    private var observationGeneration = 0L
    private var activeDragCount = 0
    private var deferredRender: LightingPresentation? = null
    private var lastPairingKey: PairingRenderKey? = null
    private var lastReadyMainKey: ReadyMainRenderKey? = null
    private var lastPresetsKey: PresetsRenderKey? = null
    private var active = false
    private var current: LightingPresentation? = null
    private var selectedMode: LightingMode? = null
    private var lastRenderedPlayback: MobileLightingPlaybackDto? = null
    private var hasRenderedPlayback = false
    private var showCustomColorWheel = false
    private var showScheduleEditor = false
    private var scheduleDraft = ScheduleDraft()
    private var pendingSchedule: MobileMelkScheduleDto? = null
    private var confirmedSchedule: MobileMelkScheduleDto? = null
    private var scheduleError: String? = null
    private var lastObservedCommandStatus = MobileMelkLightingCommandStatusDto.IDLE

    private data class ColorSwatch(
        val key: String,
        val labelRes: Int,
        val red: Int,
        val green: Int,
        val blue: Int,
    )

    private data class ScheduleDraft(
        val powerOn: Boolean = true,
        val hour: Int? = null,
        val minute: Int? = null,
        val daysMask: Int = 0,
        val enabled: Boolean = true,
    )

    private data class PairingRenderKey(
        val permissionMissing: Boolean,
        val error: String?,
        val pairedIdentifier: String?,
        val candidates: List<uniffi.cutout_mobile_ffi.MobileMelkLightingSessionCandidateDto>,
        val state: MobileMelkLightingSessionStateDto,
    )

    private data class ReadyMainRenderKey(
        val requested: MobileMelkLightingRestoreStateDto?,
        val confirmed: MobileMelkLightingRestoreStateDto?,
        val commandStatus: MobileMelkLightingCommandStatusDto,
        val error: String?,
        val selectedMode: LightingMode?,
        val showCustomColorWheel: Boolean,
        val showScheduleEditor: Boolean,
        val scheduleDraft: ScheduleDraft,
        val pendingSchedule: MobileMelkScheduleDto?,
        val confirmedSchedule: MobileMelkScheduleDto?,
        val scheduleError: String?,
    )

    private data class PresetsRenderKey(
        val presets: List<MobileRgbLightingPresetDto>,
        val platformIdentifier: String?,
        val restoreEnabled: Boolean,
        val associatedVehicle: String?,
    )

    private enum class LightingMode(val labelKey: String) {
        COLOR("lighting.page.color"),
        EFFECTS("lighting.page.effects"),
        MUSIC("lighting.page.music"),
    }

    init {
        isFillViewport = true
        setBackgroundColor(HorizonChromeColors.CANVAS)
        addView(root)
        headerRow.addView(
            ui.column().apply {
                addView(headerTitle)
                addView(connectionName)
                addView(headerSubtitle)
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        headerRow.addView(accessoryDetails, LinearLayout.LayoutParams(ui.dp(44), ui.dp(44)))
        val scaffold = HorizonScreenChrome.attachScreenScaffold(
            root,
            title = ui.label("lighting.title"),
            subtitle = "",
            style = HorizonHeaderStyle.DETAIL,
            bodyTopPaddingDp = 0,
            bottomPaddingDp = 30,
        )
        horizonHeader = scaffold.header
        headerTitle.visibility = View.GONE
        connectionName.visibility = View.GONE
        headerSubtitle.visibility = View.GONE
        val body = scaffold.body
        body.addView(headerRow)
        body.addView(ui.space(8))
        presetsCard.addView(ui.text(ui.label("lighting.preset.scenes"), 17f, true))
        presetsCard.addView(ui.space(8))
        presetsCard.addView(presetsList)
        presetsCard.addView(
            ui.row().apply {
                setPadding(0, ui.dp(12), 0, 0)
                addView(
                    presetNameInput,
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                        marginEnd = ui.dp(10)
                    },
                )
                addView(
                    HorizonScreenChrome.buildActionButton(
                        context,
                        ui.label("lighting.save"),
                        primary = true,
                        tag = "lighting.preset.save",
                        minHeightDp = 48,
                    ) {
                        client.savePreset(presetNameInput.text.toString())
                        presetNameInput.text.clear()
                    }.apply {
                        minWidth = 0
                        minimumWidth = 0
                    },
                )
            },
        )
        presetsCard.addView(presetsFooter)
        controls.addView(mainControls, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        controls.addView(
            presetsCard,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
            },
        )
        body.addView(controls)
        render(client.currentPresentation())
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (observation == null) {
            val token = ++observationGeneration
            observation = client.addObserver { value ->
                if (observationGeneration != token) return@addObserver
                if (Looper.myLooper() == Looper.getMainLooper()) {
                    if (isAttachedToWindow) render(value)
                } else {
                    post {
                        if (isAttachedToWindow && observationGeneration == token) render(value)
                    }
                }
            }
        }
        render(client.currentPresentation())
    }

    override fun onDetachedFromWindow() {
        dispose()
        super.onDetachedFromWindow()
    }

    fun dispose() {
        observationGeneration++
        observation?.close()
        observation = null
        activeDragCount = 0
        deferredRender = null
    }

    private fun beginControlDrag() {
        activeDragCount++
    }

    private fun endControlDrag() {
        activeDragCount = (activeDragCount - 1).coerceAtLeast(0)
        if (activeDragCount == 0) {
            val pending = deferredRender
            deferredRender = null
            if (pending != null) render(pending)
        }
    }

    internal var onEnsureBluetooth: ((action: () -> Unit) -> Unit)? = null
    internal var onOpenSettings: (() -> Unit)? = null

    private fun runWithBluetooth(action: () -> Unit) {
        val ensure = onEnsureBluetooth
        if (ensure != null) {
            ensure(action)
        } else if (current?.permissionMissing == true) {
            onRequestBluetooth()
        } else {
            action()
        }
    }

    override fun setTopInset(px: Int) = horizonHeader.setTopInset(px)

    /** Called by the host when this route becomes visible. A paired accessory remains connected when hidden. */
    fun setActive(value: Boolean) {
        if (active == value) return
        active = value
        if (value) client.resume() else client.stopIfUnpaired()
    }

    fun render(value: LightingPresentation) {
        if (Looper.myLooper() != Looper.getMainLooper()) {
            post { render(value) }
            return
        }
        val nextPlayback = value.requested?.playback ?: value.confirmed?.playback
        if (hasRenderedPlayback && nextPlayback != lastRenderedPlayback) {
            selectedMode = null
        }
        lastRenderedPlayback = nextPlayback
        hasRenderedPlayback = true
        current = value
        val snapshot = value.snapshot
        val commandStatus = mobileMelkCommandStatus(snapshot.commandStatus)
        if (commandStatus != lastObservedCommandStatus) {
            when (commandStatus) {
                MobileMelkLightingCommandStatusDto.CONFIRMED -> if (pendingSchedule != null) {
                    confirmedSchedule = pendingSchedule
                    pendingSchedule = null
                    scheduleError = null
                }
                MobileMelkLightingCommandStatusDto.UNCONFIRMED -> if (pendingSchedule != null) {
                    pendingSchedule = null
                    scheduleError = ui.label("lighting.error.schedule_failed")
                }
                MobileMelkLightingCommandStatusDto.IDLE,
                MobileMelkLightingCommandStatusDto.REQUESTED,
                -> Unit
            }
            lastObservedCommandStatus = commandStatus
        }

        val ready = isReady(value)
        val hasIdentity = value.pairedIdentifier != null || !snapshot.name.isNullOrBlank() || !value.alias.isNullOrBlank()
        val displayName = value.alias?.takeIf(String::isNotBlank)
            ?: snapshot.name?.takeIf(String::isNotBlank)
            ?: ui.label("lighting.default_name")
        connectionName.text = displayName
        connectionName.visibility = if (ready || hasIdentity) View.VISIBLE else View.GONE
        accessoryDetails.visibility = if (value.pairedIdentifier != null || ready) View.VISIBLE else View.GONE

        headerSubtitle.text = statusSummary(value)
        horizonHeader.updateSubtitle(statusSummary(value))
        headerSubtitle.setTextColor(
            when {
                ready -> HorizonChromeColors.PEACH
                snapshot.state is MobileMelkLightingSessionStateDto.Failed || value.error != null -> 0xFFFF8A8A.toInt()
                else -> HorizonChromeColors.MUTED_INK
            },
        )

        if (!ready) {
            presetsCard.visibility = View.GONE
            lastReadyMainKey = null
            lastPresetsKey = null
            activeDragCount = 0
            deferredRender = null
            val pairingKey = PairingRenderKey(
                permissionMissing = value.permissionMissing,
                error = value.error,
                pairedIdentifier = value.pairedIdentifier,
                candidates = value.candidates,
                state = snapshot.state,
            )
            if (pairingKey != lastPairingKey) {
                lastPairingKey = pairingKey
                mainControls.removeAllViews()
                renderPairingOrReconnecting(value)
            }
            return
        }

        lastPairingKey = null
        presetsCard.visibility = View.VISIBLE
        val presetsKey = PresetsRenderKey(
            presets = value.presets,
            platformIdentifier = snapshot.platformIdentifier,
            restoreEnabled = value.restoreEnabled,
            associatedVehicle = value.associatedVehicle,
        )
        if (presetsKey != lastPresetsKey) {
            lastPresetsKey = presetsKey
            renderPresets(value)
        }
        val mainKey = ReadyMainRenderKey(
            requested = value.requested,
            confirmed = value.confirmed,
            commandStatus = commandStatus,
            error = value.error,
            selectedMode = selectedMode,
            showCustomColorWheel = showCustomColorWheel,
            showScheduleEditor = showScheduleEditor,
            scheduleDraft = scheduleDraft,
            pendingSchedule = pendingSchedule,
            confirmedSchedule = confirmedSchedule,
            scheduleError = scheduleError,
        )
        if (mainKey == lastReadyMainKey) return
        if (activeDragCount > 0) {
            deferredRender = value
            return
        }
        lastReadyMainKey = mainKey
        mainControls.removeAllViews()
        renderReadyControls(value)
    }

    private fun isReady(value: LightingPresentation): Boolean =
        value.snapshot.state == MobileMelkLightingSessionStateDto.Ready && !value.permissionMissing

    private fun statusSummary(value: LightingPresentation): String {
        val snapshot = value.snapshot
        if (value.permissionMissing) return context.getString(R.string.lighting_bluetooth_permission)
        val state = snapshot.state
        if (value.pairedIdentifier == null && state == MobileMelkLightingSessionStateDto.Idle) {
            return context.getString(R.string.lighting_no_accessory)
        }
        return when (state) {
            is MobileMelkLightingSessionStateDto.Retrying ->
                context.getString(
                    R.string.lighting_retrying,
                    state.attempt.toInt(),
                    maxOf(1, ((state.delayMilliseconds.toLong() + 999) / 1000).toInt()),
                )
            is MobileMelkLightingSessionStateDto.Failed ->
                context.getString(R.string.lighting_failed, state.reason)
            MobileMelkLightingSessionStateDto.Idle -> ui.label("lighting.state.idle")
            MobileMelkLightingSessionStateDto.Scanning -> ui.label("lighting.state.scanning")
            MobileMelkLightingSessionStateDto.Connecting -> ui.label("lighting.state.connecting")
            MobileMelkLightingSessionStateDto.Discovering -> ui.label("lighting.state.discovering")
            MobileMelkLightingSessionStateDto.Ready -> ui.label("lighting.state.ready")
            MobileMelkLightingSessionStateDto.Disconnected -> ui.label("lighting.state.disconnected")
        }
    }

    private fun renderPairingOrReconnecting(value: LightingPresentation) {
        val guidanceCard = card().apply { tag = "lighting.pairing.card" }
        val guidanceText = if (value.permissionMissing) {
            context.getString(R.string.lighting_bluetooth_permission)
        } else {
            context.getString(R.string.lighting_pair_guidance)
        }
        guidanceCard.addView(HorizonScreenChrome.buildInfoBox(context, guidanceText))
        value.error?.let { errorMessage ->
            guidanceCard.addView(ui.space(8))
            guidanceCard.addView(ui.text(errorMessage, 14f, color = ui.red).apply {
                tag = "lighting.error"
            })
        }
        mainControls.addView(guidanceCard)
        mainControls.addView(ui.space(14))

        if (value.permissionMissing) {
            mainControls.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    context.getString(R.string.lighting_enable_bluetooth),
                    primary = true,
                    tag = "lighting.enable_bluetooth",
                    onClick = onRequestBluetooth,
                ),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            onOpenSettings?.let { openSettings ->
                mainControls.addView(ui.space(10))
                mainControls.addView(
                    HorizonScreenChrome.buildSecondaryButton(
                        context,
                        context.getString(R.string.picker_open_settings),
                        tag = "lighting.open_settings",
                    ) { openSettings() },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
            }
            return
        }

        val rememberedId = value.pairedIdentifier
        if (rememberedId != null) {
            mainControls.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    context.getString(R.string.lighting_reconnect),
                    primary = true,
                    tag = "lighting.reconnect",
                ) {
                    runWithBluetooth { client.resume(rememberedId) }
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            mainControls.addView(ui.space(10))
            mainControls.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    ui.label("lighting.choose_accessory"),
                    primary = false,
                    tag = "lighting.choose_accessory",
                ) { showPairing() },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        } else {
            if (value.candidates.isNotEmpty()) {
                val foundCard = card().apply { tag = "lighting.candidates.card" }
                foundCard.addView(ui.text(ui.label("lighting.pairing.nearby_title"), 15f, true))
                foundCard.addView(ui.space(8))
                value.candidates.forEachIndexed { index, candidate ->
                    if (index > 0) foundCard.addView(ui.divider())
                    val label = candidate.name?.takeIf(String::isNotBlank) ?: ui.label("lighting.pairing.unknown_name")
                    foundCard.addView(
                        HorizonScreenChrome.buildActionButton(
                            context,
                            "$label  ·  ${candidate.rssi} dBm",
                            primary = false,
                            tag = "lighting.candidate.${candidate.platformIdentifier}",
                            minHeightDp = 44,
                        ) {
                            runWithBluetooth { client.selectCandidate(candidate.platformIdentifier) }
                        },
                        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                    )
                }
                mainControls.addView(foundCard)
                mainControls.addView(ui.space(12))
            }
            mainControls.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    context.getString(R.string.lighting_find_led_strip),
                    primary = true,
                    tag = "lighting.find_strip",
                ) {
                    if (value.snapshot.state == MobileMelkLightingSessionStateDto.Scanning && value.candidates.isNotEmpty()) {
                        showPairing()
                    } else {
                        runWithBluetooth { client.resume() }
                    }
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        mainControls.addView(ui.space(10))
        mainControls.addView(
            HorizonScreenChrome.buildActionButton(
                context,
                context.getString(R.string.cancel),
                primary = false,
                tag = "lighting.cancel",
            ) { onCancel() },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }

    private fun renderReadyControls(value: LightingPresentation) {
        val state = value.requested ?: value.confirmed ?: defaultReadyState()
        val confirmed = value.confirmed
        val commandStatus = mobileMelkCommandStatus(value.snapshot.commandStatus)
        val anyPending = commandStatus == MobileMelkLightingCommandStatusDto.REQUESTED ||
            commandStatus == MobileMelkLightingCommandStatusDto.UNCONFIRMED ||
            confirmed == null ||
            confirmed != state

        val mainCard = card()
        val powerPending = isFieldPending(commandStatus, confirmed) { it.powerOn == state.powerOn }
        mainCard.addView(powerControl(state, powerPending))
        mainCard.addView(ui.divider())
        mainCard.addView(ui.space(20))

        val mode = selectedMode ?: modeFor(state.playback)
        val solidPlayback = mode == LightingMode.COLOR &&
            (state.playback == null || state.playback == MobileLightingPlaybackDto.Solid)
        val effectTempoMs = when (mode) {
            LightingMode.MUSIC -> 680L
            LightingMode.EFFECTS -> {
                val speed = (state.playback as? MobileLightingPlaybackDto.Effect)?.speed?.toInt() ?: 127
                (1800L - (1560L * (255 - speed) / 255L)).coerceAtLeast(240L)
            }
            LightingMode.COLOR -> 1000L
        }

        mainCard.addView(
            ColorStripSampleView(
                context = context,
                red = if (solidPlayback) state.red.toInt() else NEUTRAL_PREVIEW_CHANNEL,
                green = if (solidPlayback) state.green.toInt() else NEUTRAL_PREVIEW_CHANNEL,
                blue = if (solidPlayback) state.blue.toInt() else NEUTRAL_PREVIEW_CHANNEL,
                powerOn = state.powerOn,
                solidMode = mode == LightingMode.COLOR,
                brightness = state.brightness.toInt(),
                tempoMs = effectTempoMs,
            ).apply {
                tag = "lighting.sample_strip"
                contentDescription = if (solidPlayback) {
                    context.getString(R.string.lighting_sample_strip_description)
                } else {
                    context.getString(R.string.lighting_preview_unavailable)
                }
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(84))
            },
        )
        if (mode != LightingMode.COLOR) {
            mainCard.addView(
                ui.text(
                    if (mode == LightingMode.MUSIC) {
                        "Controller microphone · Sample rhythm"
                    } else {
                        "Tempo preview · The strip sets the colors"
                    },
                    12f,
                    color = HorizonChromeColors.MUTED_INK,
                ).apply {
                    gravity = Gravity.CENTER_HORIZONTAL
                    setPadding(0, ui.dp(6), 0, 0)
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        mainCard.addView(ui.space(18))

        val effectPending = isFieldPending(commandStatus, confirmed) { it.playback == state.playback }
        mainCard.addView(modePicker(mode, effectPending))
        mainCard.addView(ui.space(12))

        val colorPending = isFieldPending(commandStatus, confirmed) {
            it.red == state.red && it.green == state.green && it.blue == state.blue &&
                (it.playback == null || it.playback == MobileLightingPlaybackDto.Solid) &&
                (state.playback == null || state.playback == MobileLightingPlaybackDto.Solid)
        }
        val brightnessPending = isFieldPending(commandStatus, confirmed) { it.brightness == state.brightness }
        when (mode) {
            LightingMode.COLOR -> {
                mainCard.addView(colorHeader(colorPending))
                mainCard.addView(ui.space(10))
                mainCard.addView(swatchRow(state))
                if (showCustomColorWheel) {
                    mainCard.addView(ui.space(12))
                    val hsv = FloatArray(3).also {
                        Color.RGBToHSV(state.red.toInt(), state.green.toInt(), state.blue.toInt(), it)
                    }
                    mainCard.addView(
                        LightingColorWheelView(
                            context = context,
                            initialHue = hsv[0],
                            initialSaturation = hsv[1],
                            onDragStateChanged = { dragging ->
                                if (dragging) beginControlDrag() else endControlDrag()
                            },
                            onColor = { red, green, blue, final ->
                                client.setSolidColor(red, green, blue, preview = !final)
                            },
                        ).apply {
                            tag = "lighting.color_wheel"
                            contentDescription = ui.label("lighting.color_wheel")
                            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(220))
                        },
                    )
                }
            }
            LightingMode.EFFECTS -> renderEffects(mainCard, state, effectPending)
            LightingMode.MUSIC -> renderMusic(mainCard, state, effectPending)
        }

        mainCard.addView(ui.space(16))
        renderBrightness(mainCard, state, brightnessPending)

        mainCard.addView(ui.space(14))
        renderScheduleRow(mainCard, commandStatus)

        if (anyPending) {
            mainCard.addView(ui.space(12))
            mainCard.addView(
                ui.column().apply {
                    tag = "lighting.preview_notice"
                    background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
                    setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
                    val notice = if (commandStatus == MobileMelkLightingCommandStatusDto.UNCONFIRMED) {
                        context.getString(R.string.lighting_unconfirmed_note)
                    } else {
                        context.getString(R.string.lighting_preview_only_note)
                    }
                    addView(ui.text(notice, 13f, color = ui.muted))
                },
            )
        } else {
            mainCard.addView(ui.space(10))
            mainCard.addView(
                ui.text(context.getString(R.string.lighting_confirmed_status), 13f, color = HorizonChromeColors.MUTED_INK)
                    .apply { tag = "lighting.confirmed_notice" },
            )
        }

        value.error?.let { err ->
            mainCard.addView(ui.space(8))
            mainCard.addView(ui.text(err, 13f, color = HorizonChromeColors.PEACH).apply { tag = "lighting.control_error" })
        }
        mainControls.addView(mainCard)
    }

    private fun modeFor(playback: MobileLightingPlaybackDto?): LightingMode = when (playback) {
        null, MobileLightingPlaybackDto.Solid -> LightingMode.COLOR
        is MobileLightingPlaybackDto.Effect -> LightingMode.EFFECTS
        is MobileLightingPlaybackDto.Music -> LightingMode.MUSIC
    }

    private fun modePicker(mode: LightingMode, pending: Boolean): View = ui.row().apply {
        tag = "lighting.mode.selector"
        minimumHeight = ui.dp(48)
        isClickable = true
        isFocusable = true
        accessibilityDelegate = buttonRole(false)
        addView(
            ui.column().apply {
                addView(ui.text(ui.label("lighting.controls"), 15f, true))
                addView(ui.text(ui.label(mode.labelKey), 14f, color = ui.muted).apply {
                    tag = "lighting.mode.current"
                })
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        addView(statusBadge(pending, "lighting.mode.status"))
        addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16))
        setOnClickListener { showModePicker(mode) }
    }

    private fun showModePicker(mode: LightingMode) {
        val entries = LightingMode.entries
        HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setTitle(ui.label("lighting.controls"))
                .setSingleChoiceItems(entries.map { ui.label(it.labelKey) }.toTypedArray(), entries.indexOf(mode)) { dialog, which ->
                    selectedMode = entries[which]
                    dialog.dismiss()
                    current?.let(::render)
                }
                .setNegativeButton(android.R.string.cancel, null),
        )
    }

    private fun renderEffects(parent: LinearLayout, state: MobileMelkLightingRestoreStateDto, pending: Boolean) {
        val patterns = mobileMelkLightingPatternCatalog()
        val playback = state.playback as? MobileLightingPlaybackDto.Effect
        val activePattern = patterns.firstOrNull { it.id == playback?.pattern }
        parent.addView(ui.row().apply {
            tag = "lighting.effect.selector"
            minimumHeight = ui.dp(48)
            addView(ui.column().apply {
                addView(ui.text(context.getString(R.string.lighting_pattern_label), 15f, true))
                addView(ui.text(activePattern?.name ?: ui.label("lighting.patterns"), 14f, color = ui.muted)
                    .apply { tag = "lighting.effect.current" })
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(statusBadge(pending, "lighting.effect.status"))
            addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16))
            isClickable = true
            isFocusable = true
            setOnClickListener { showPatternPicker(state, patterns, activePattern?.group) }
        })
        parent.addView(ui.space(8))
        parent.addView(ui.row().apply {
            tag = "lighting.effect.family"
            minimumHeight = ui.dp(44)
            addView(ui.text(context.getString(R.string.lighting_effect_family), 14f, true),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(ui.text(activePattern?.group?.let(::familyLabel) ?: context.getString(R.string.lighting_all_patterns), 14f, color = HorizonChromeColors.PEACH))
            addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16))
            isClickable = true
            isFocusable = true
            setOnClickListener { showPatternFamilyPicker(state, patterns, activePattern?.group) }
        })

        val quickPicks = listOf(1, 16, 22, 75).mapNotNull { id -> patterns.firstOrNull { it.id.toInt() == id } }
        if (quickPicks.isNotEmpty()) {
            parent.addView(ui.space(10))
            parent.addView(ui.text(context.getString(R.string.lighting_quick_picks), 13f, true, color = ui.muted))
            parent.addView(ui.space(4))
            val quickRow = ui.row().apply { tag = "lighting.effect.quick-picks" }
            quickPicks.forEachIndexed { index, pattern ->
                if (index > 0) quickRow.addView(View(context), LinearLayout.LayoutParams(ui.dp(6), 1))
                quickRow.addView(ui.text(pattern.name, 13f, true, color = HorizonChromeColors.PEACH).apply {
                    tag = "lighting.effect.quick.${pattern.id}"
                    setPadding(ui.dp(12), ui.dp(8), ui.dp(12), ui.dp(8))
                    minHeight = ui.dp(44)
                    background = HorizonScreenChrome.roundedDrawable(
                        context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 18f,
                    )
                    isClickable = true
                    isFocusable = true
                    accessibilityDelegate = buttonRole(activePattern?.id == pattern.id)
                    setOnClickListener {
                        selectedMode = LightingMode.EFFECTS
                        client.applyPlayback(MobileLightingPlaybackDto.Effect(pattern.id, playback?.speed ?: 0u))
                    }
                })
            }
            parent.addView(HorizontalScrollView(context).apply {
                isHorizontalScrollBarEnabled = false
                addView(quickRow)
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }

        if (playback != null) {
            parent.addView(ui.space(8))
            parent.addView(ui.text(ui.label("lighting.effect.speed"), 14f, true))
            parent.addView(ui.row().apply {
                addView(ui.text(ui.label("lighting.slower"), 12f, color = ui.muted))
                addView(View(context), LinearLayout.LayoutParams(0, 1, 1f))
                addView(ui.text(ui.label("lighting.faster"), 12f, color = ui.muted))
            })
            parent.addView(SeekBar(context).apply {
                tag = "lighting.effect.speed"
                max = 255
                progress = 255 - playback.speed.toInt()
                contentDescription = ui.label("lighting.effect.speed")
                setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                    override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) = Unit
                    override fun onStartTrackingTouch(seekBar: SeekBar?) = beginControlDrag()
                    override fun onStopTrackingTouch(seekBar: SeekBar?) {
                        seekBar?.let { client.setEffectSpeed(255 - it.progress) }
                        endControlDrag()
                    }
                })
            })
        }
    }

    private fun showPatternFamilyPicker(
        state: MobileMelkLightingRestoreStateDto,
        patterns: List<MobileMelkLightingPatternDto>,
        selectedFamily: String?,
    ) {
        val families = patterns.map(MobileMelkLightingPatternDto::group).distinct()
        HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setTitle(context.getString(R.string.lighting_effect_family))
                .setSingleChoiceItems(families.map(::familyLabel).toTypedArray(), families.indexOf(selectedFamily)) { dialog, which ->
                    dialog.dismiss()
                    showPatternPicker(state, patterns, families[which])
                }
                .setNegativeButton(android.R.string.cancel, null),
        )
    }

    private fun showPatternPicker(
        state: MobileMelkLightingRestoreStateDto,
        patterns: List<MobileMelkLightingPatternDto>,
        family: String?,
    ) {
        val choices = patterns.filter { family == null || it.group == family }
        val speed = (state.playback as? MobileLightingPlaybackDto.Effect)?.speed ?: 0u
        HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setTitle(family?.let(::familyLabel) ?: ui.label("lighting.patterns"))
                .setItems(choices.map { it.name }.toTypedArray()) { _, index ->
                    selectedMode = LightingMode.EFFECTS
                    client.applyPlayback(MobileLightingPlaybackDto.Effect(choices[index].id, speed))
                }
                .setNegativeButton(android.R.string.cancel, null),
        )
    }

    private fun familyLabel(name: String): String = ui.label(
        "lighting.effect.group.${name.lowercase(Locale.ROOT).replace(' ', '_')}",
    )

    private fun renderMusic(parent: LinearLayout, state: MobileMelkLightingRestoreStateDto, pending: Boolean) {
        val playback = state.playback as? MobileLightingPlaybackDto.Music
        val effects = mobileMelkMusicEffects().map { effect -> effect.id.toInt() to ui.label(effect.key) }
        parent.addView(ui.row().apply {
            tag = "lighting.music.selector"
            val activeName = playback?.let { effect -> effects.firstOrNull { it.first == effect.effect.toInt() }?.second }
                ?: ui.label("lighting.music.effect")
            addView(ui.text(activeName, 15f, true), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(statusBadge(pending, "lighting.music.status"))
            addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16))
            isClickable = true
            isFocusable = true
            setOnClickListener {
                HorizonScreenChrome.showStyledDialog(
                    context,
                    AlertDialog.Builder(context)
                        .setTitle(ui.label("lighting.music.effect"))
                        .setItems(effects.map { it.second }.toTypedArray()) { _, which ->
                            val sensitivity = playback?.sensitivity ?: 50u
                            selectedMode = LightingMode.MUSIC
                            client.applyPlayback(MobileLightingPlaybackDto.Music(effects[which].first.coerceIn(0, 255).toUByte(), sensitivity))
                        }
                        .setNegativeButton(android.R.string.cancel, null),
                )
            }
        })
        if (playback != null) {
            parent.addView(ui.space(8))
            parent.addView(ui.text(ui.label("lighting.sensitivity"), 14f, true))
            parent.addView(SeekBar(context).apply {
                tag = "lighting.music.sensitivity"
                max = 100
                progress = playback.sensitivity.toInt()
                contentDescription = ui.label("lighting.microphone_sensitivity")
                setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                    override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) = Unit
                    override fun onStartTrackingTouch(seekBar: SeekBar?) = beginControlDrag()
                    override fun onStopTrackingTouch(seekBar: SeekBar?) {
                        seekBar?.let {
                            client.applyPlayback(MobileLightingPlaybackDto.Music(playback.effect, it.progress.toUByte()))
                        }
                        endControlDrag()
                    }
                })
            })
            parent.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    ui.label("lighting.stop_music"),
                    primary = false,
                    minHeightDp = 44,
                ) { client.stopMusic() },
            )
        }
    }

    private fun isFieldPending(
        commandStatus: MobileMelkLightingCommandStatusDto,
        confirmed: MobileMelkLightingRestoreStateDto?,
        matchesConfirmed: (MobileMelkLightingRestoreStateDto) -> Boolean,
    ): Boolean {
        if (commandStatus == MobileMelkLightingCommandStatusDto.REQUESTED) return true
        if (confirmed == null) return commandStatus == MobileMelkLightingCommandStatusDto.UNCONFIRMED
        return !matchesConfirmed(confirmed)
    }

    private fun statusBadge(pending: Boolean, tagValue: String): TextView =
        ui.text(
            context.getString(if (pending) R.string.lighting_status_pending else R.string.lighting_status_confirmed),
            12f,
            bold = true,
            color = if (pending) HorizonChromeColors.PEACH else HorizonChromeColors.MUTED_INK,
        ).apply {
            tag = tagValue
            setPadding(ui.dp(8), 0, ui.dp(8), 0)
        }

    private fun powerControl(state: MobileMelkLightingRestoreStateDto, pending: Boolean): View = ui.row().apply {
        addView(
            ui.text(ui.label("lighting.power"), 17f, true),
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        addView(statusBadge(pending, "lighting.power.status"))
        val toggle = HorizonScreenChrome.buildSwitch(
            context = context,
            tag = "lighting.power",
            checked = state.powerOn,
        ).apply {
            isEnabled = true
            contentDescription = ui.label("lighting.power")
            setOnCheckedChangeListener { _, checked -> client.setPower(checked) }
        }
        addView(toggle)
    }

    private fun colorHeader(pending: Boolean): View = ui.row().apply {
        addView(
            ui.text(ui.label("lighting.solid_color"), 16f, true),
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        addView(statusBadge(pending, "lighting.color.status"))
        addView(
            ui.text(
                context.getString(if (showCustomColorWheel) R.string.lighting_hide_wheel else R.string.lighting_custom_color),
                13f,
                bold = true,
                color = HorizonChromeColors.PEACH,
            ).apply {
                tag = "lighting.custom_color_toggle"
                minHeight = ui.dp(44)
                gravity = Gravity.CENTER_VERTICAL
                isClickable = true
                isFocusable = true
                setOnClickListener {
                    showCustomColorWheel = !showCustomColorWheel
                    current?.let(::render)
                }
            },
        )
    }

    private fun swatchRow(state: MobileMelkLightingRestoreStateDto): View = BalancedSwatchLayout(
        context = context,
        itemSizePx = ui.dp(48),
        minGapPx = ui.dp(6),
    ).apply {
        tag = "lighting.swatches"
        SWATCHES.forEach { swatch ->
            val selected = (state.playback == null || state.playback == MobileLightingPlaybackDto.Solid) &&
                state.red.toInt() == swatch.red &&
                state.green.toInt() == swatch.green &&
                state.blue.toInt() == swatch.blue
            val circle = View(context).apply {
                tag = "lighting.swatch.${swatch.key}"
                contentDescription = context.getString(swatch.labelRes)
                isClickable = true
                isFocusable = true
                background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor(Color.rgb(swatch.red, swatch.green, swatch.blue))
                    setStroke(ui.dp(if (selected) 2 else 1).coerceAtLeast(1), if (selected) Color.WHITE else HorizonChromeColors.INPUT_BORDER)
                }
                accessibilityDelegate = buttonRole(selected)
                setOnClickListener { client.setSolidColor(swatch.red, swatch.green, swatch.blue) }
            }
            addView(circle)
        }
    }

    private fun renderBrightness(parent: LinearLayout, state: MobileMelkLightingRestoreStateDto, pending: Boolean) {
        val percentLabel = ui.text(
            context.getString(R.string.lighting_percent, state.brightness.toInt()),
            14f,
            color = HorizonChromeColors.PEACH,
        ).apply { tag = "lighting.brightness.value" }
        parent.addView(
            ui.row().apply {
                addView(
                    ui.text(ui.label("lighting.brightness"), 16f, true),
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(statusBadge(pending, "lighting.brightness.status"))
                addView(percentLabel)
            },
        )
        val slider = SeekBar(context).apply {
            tag = "lighting.brightness"
            max = 100
            progress = state.brightness.toInt()
            progressTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
            thumbTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
            contentDescription = ui.label("lighting.brightness")
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                    if (fromUser) percentLabel.text = context.getString(R.string.lighting_percent, progress)
                }

                override fun onStartTrackingTouch(seekBar: SeekBar?) = beginControlDrag()

                override fun onStopTrackingTouch(seekBar: SeekBar?) {
                    seekBar?.let { client.setBrightness(it.progress) }
                    endControlDrag()
                }
            })
        }
        parent.addView(slider)
    }

    private fun renderScheduleRow(parent: LinearLayout, commandStatus: MobileMelkLightingCommandStatusDto) {
        val scheduleSummary = when {
            pendingSchedule != null -> formatScheduleSummary(pendingSchedule, R.string.lighting_status_pending)
            confirmedSchedule != null -> formatScheduleSummary(confirmedSchedule, R.string.lighting_schedule_confirmed_session)
            else -> context.getString(R.string.lighting_schedule_not_configured)
        }
        parent.addView(
            ui.row().apply {
                tag = "lighting.schedule.row"
                minimumHeight = ui.dp(48)
                isClickable = true
                isFocusable = true
                accessibilityDelegate = buttonRole(showScheduleEditor)
                addView(
                    ui.column().apply {
                        addView(ui.text(context.getString(R.string.lighting_schedule_title), 16f, true))
                        addView(ui.text(scheduleSummary, 13f, color = ui.muted).apply {
                            tag = "lighting.schedule.summary"
                        })
                    },
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16))
                setOnClickListener {
                    showScheduleEditor = !showScheduleEditor
                    current?.let(::render)
                }
            },
        )
        if (!showScheduleEditor) return

        val editor = ui.column().apply {
            tag = "lighting.schedule.editor"
            setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
        }
        editor.addView(ui.text(context.getString(R.string.lighting_schedule_new_draft_note), 12f, color = ui.muted))
        editor.addView(ui.space(8))
        editor.addView(
            ui.row().apply {
                addView(
                    ui.text(context.getString(R.string.lighting_schedule_action_power_on), 14f),
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(
                    HorizonScreenChrome.buildSwitch(
                        context = context,
                        tag = "lighting.schedule.power_on",
                        checked = scheduleDraft.powerOn,
                    ).apply {
                        setOnCheckedChangeListener { _, checked ->
                            scheduleDraft = scheduleDraft.copy(powerOn = checked)
                        }
                    },
                )
            },
        )
        editor.addView(
            ui.row().apply {
                addView(
                    ui.text(context.getString(R.string.lighting_schedule_enabled), 14f),
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(
                    HorizonScreenChrome.buildSwitch(
                        context = context,
                        tag = "lighting.schedule.enabled",
                        checked = scheduleDraft.enabled,
                    ).apply {
                        setOnCheckedChangeListener { _, checked ->
                            scheduleDraft = scheduleDraft.copy(enabled = checked)
                        }
                    },
                )
            },
        )
        val timeText = scheduleDraft.let { draft ->
            if (draft.hour != null && draft.minute != null) {
                String.format(Locale.getDefault(), "%02d:%02d", draft.hour, draft.minute)
            } else {
                context.getString(R.string.lighting_schedule_time_unset)
            }
        }
        editor.addView(
            HorizonScreenChrome.buildActionButton(
                context,
                context.getString(R.string.lighting_schedule_pick_time, timeText),
                primary = false,
                tag = "lighting.schedule.pick_time",
                minHeightDp = 44,
            ) {
                val now = Calendar.getInstance()
                val initialHour = scheduleDraft.hour ?: now.get(Calendar.HOUR_OF_DAY)
                val initialMinute = scheduleDraft.minute ?: now.get(Calendar.MINUTE)
                TimePickerDialog(context, { _, pickedHour, pickedMinute ->
                    setScheduleDraftTime(pickedHour, pickedMinute)
                }, initialHour, initialMinute, true).show()
            },
        )
        editor.addView(ui.space(6))
        editor.addView(ui.text(context.getString(R.string.lighting_schedule_repeat_label), 13f, color = ui.muted))
        editor.addView(
            ui.row().apply {
                WEEKDAY_BITS.forEachIndexed { index, (labelRes, bit) ->
                    val selected = (scheduleDraft.daysMask and bit) != 0
                    val chip = ui.text(context.getString(labelRes), 12f, bold = selected).apply {
                        tag = "lighting.schedule.day.$bit"
                        gravity = Gravity.CENTER
                        minHeight = ui.dp(48)
                        background = HorizonScreenChrome.roundedDrawable(context, if (selected) HorizonChromeColors.PEACH else HorizonChromeColors.ELEVATED_SURFACE, radiusDp = 8f)
                        setTextColor(if (selected) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
                        isClickable = true
                        isFocusable = true
                        setOnClickListener {
                            scheduleDraft = scheduleDraft.copy(daysMask = scheduleDraft.daysMask xor bit)
                            current?.let(::render)
                        }
                    }
                    addView(chip, LinearLayout.LayoutParams(0, ui.dp(48), 1f).apply {
                        if (index > 0) marginStart = ui.dp(4)
                    })
                }
            },
        )
        scheduleError?.let { err ->
            editor.addView(ui.space(6))
            editor.addView(ui.text(err, 13f, color = ui.red).apply { tag = "lighting.schedule.error" })
        }
        editor.addView(ui.space(8))
        editor.addView(
            HorizonScreenChrome.buildActionButton(
                context,
                context.getString(R.string.lighting_schedule_apply),
                primary = true,
                tag = "lighting.schedule.apply",
                minHeightDp = 48,
            ) {
                submitScheduleDraft()
            },
        )
        parent.addView(editor)
        if (commandStatus == MobileMelkLightingCommandStatusDto.REQUESTED && pendingSchedule != null) {
            parent.addView(ui.space(4))
            parent.addView(statusBadge(true, "lighting.schedule.status"))
        }
    }

    internal fun setScheduleDraftTime(hour: Int, minute: Int) {
        scheduleDraft = scheduleDraft.copy(hour = hour.coerceIn(0, 23), minute = minute.coerceIn(0, 59))
        scheduleError = null
        current?.let(::render)
    }

    internal fun submitScheduleDraft(nowCalendar: Calendar = Calendar.getInstance()): Boolean {
        val hour = scheduleDraft.hour
        val minute = scheduleDraft.minute
        if (hour == null || minute == null) {
            scheduleError = context.getString(R.string.lighting_schedule_choose_time_first)
            current?.let(::render)
            return false
        }
        val schedule = MobileMelkScheduleDto(
            powerOn = scheduleDraft.powerOn,
            hour = hour.toUByte(),
            minute = minute.toUByte(),
            days = scheduleDraft.daysMask.toUByte(),
            enabled = scheduleDraft.enabled,
        )
        val isoWeekday = ((nowCalendar.get(Calendar.DAY_OF_WEEK) + 5) % 7) + 1
        val clock = MobileMelkClockDto(
            hour = nowCalendar.get(Calendar.HOUR_OF_DAY).toUByte(),
            minute = nowCalendar.get(Calendar.MINUTE).toUByte(),
            second = nowCalendar.get(Calendar.SECOND).toUByte(),
            weekday = isoWeekday.toUByte(),
        )
        val accepted = try {
            onSubmitSchedule?.invoke(schedule, clock) ?: MobileMelkLightingSessionCore().use { session ->
                session.setSchedule(schedule, clock)
            }
        } catch (_: MobileMelkLightingException) {
            scheduleError = ui.label("lighting.error.schedule_failed")
            current?.let(::render)
            return false
        }
        if (!accepted) {
            scheduleError = ui.label("lighting.error.schedule_failed")
            current?.let(::render)
            return false
        }
        scheduleError = null
        pendingSchedule = schedule
        current?.let(::render)
        return true
    }

    private fun formatScheduleSummary(schedule: MobileMelkScheduleDto?, stateRes: Int): String {
        val item = schedule ?: return context.getString(R.string.lighting_schedule_not_configured)
        val time = String.format(Locale.getDefault(), "%02d:%02d", item.hour.toInt(), item.minute.toInt())
        val action = context.getString(if (item.powerOn) R.string.on else R.string.off)
        return "$time · $action · ${context.getString(stateRes)}"
    }

    private fun renderPresets(value: LightingPresentation) {
        presetsList.removeAllViews()
        value.presets.forEach { preset ->
            val summary = presetSummary(preset.requested)
            val row = ui.row().apply {
                tag = "lighting.preset.${preset.name}"
                setPadding(0, ui.dp(12), 0, ui.dp(12))
                background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
                isClickable = true
                isFocusable = true
                addView(
                    ui.column().apply {
                        addView(ui.text(preset.name, 16f, true))
                        addView(ui.text(summary, 13f, color = ui.muted))
                    },
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16))
                contentDescription = context.getString(R.string.lighting_preset_accessibility, preset.name, summary)
                setOnClickListener { client.applyPreset(preset) }
                setOnLongClickListener {
                    HorizonScreenChrome.showStyledDialog(
                        context,
                        AlertDialog.Builder(context)
                            .setItems(arrayOf(ui.label("lighting.preset.replace"), ui.label("lighting.preset.delete"))) { _, which ->
                                if (which == 0) client.replacePreset(preset.name) else client.removePreset(preset.name)
                            },
                    )
                    true
                }
                accessibilityDelegate = buttonRole(false)
            }
            presetsList.addView(
                row,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            presetsList.addView(HorizonScreenChrome.buildDivider(context))
        }
        presetsFooter.removeAllViews()
        if (value.snapshot.platformIdentifier != null) {
            presetsFooter.addView(
                HorizonScreenChrome.buildSwitch(
                    context = context,
                    label = ui.label("lighting.restore.toggle"),
                    checked = value.restoreEnabled,
                ).apply {
                    contentDescription = text
                    setOnCheckedChangeListener { _, checked -> client.setRestoreEnabled(checked) }
                },
            )
        }
        value.associatedVehicle?.let {
            presetsFooter.addView(ui.text(context.getString(R.string.lighting_associated_vehicle, it), 13f, color = ui.muted))
        }
    }

    private fun card(): LinearLayout = ui.column().apply {
        setPadding(ui.dp(16), ui.dp(16), ui.dp(16), ui.dp(16))
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
        addView(ui.space(2))
    }

    private fun defaultReadyState() = MobileMelkLightingRestoreStateDto(false, 255u, 255u, 255u, 100u, null)

    private fun showPairing() {
        val presentation = current ?: return
        if (presentation.permissionMissing) {
            onRequestBluetooth()
            return
        }
        val candidates = presentation.candidates
        val labels = candidates.map {
            (it.name?.takeIf(String::isNotBlank) ?: ui.label("lighting.pairing.unknown_name")) + "  ·  ${it.rssi} dBm"
        }.toTypedArray()
        if (labels.isEmpty()) {
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context)
                    .setTitle(ui.label("lighting.pairing.nearby_title"))
                    .setMessage(context.getString(R.string.lighting_pair_guidance))
                    .setPositiveButton(ui.label("lighting.choose_accessory")) { _, _ -> runWithBluetooth { client.resume() } }
                    .setNegativeButton(android.R.string.cancel, null),
            )
        } else {
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context)
                    .setTitle(ui.label("lighting.pairing.nearby_title"))
                    .setItems(labels) { _, which ->
                        runWithBluetooth { client.selectCandidate(candidates[which].platformIdentifier) }
                    }
                    .setNegativeButton(android.R.string.cancel, null),
            )
        }
    }

    private fun showDetails() {
        val presentation = current ?: return
        if (presentation.pairedIdentifier == null) {
            showPairing()
            return
        }
        val name = EditText(context).apply {
            setSingleLine(true)
            hint = ui.label("lighting.alias.placeholder")
            setText(presentation.alias.orEmpty())
            setTextColor(HorizonChromeColors.INK)
            setHintTextColor(0xFF9B8FA3.toInt())
            setPadding(ui.dp(14), ui.dp(10), ui.dp(14), ui.dp(10))
            minimumHeight = ui.dp(48)
            background = HorizonScreenChrome.roundedDrawable(
                context,
                HorizonChromeColors.INPUT_FILL,
                HorizonChromeColors.INPUT_BORDER,
                radiusDp = 12f,
                strokeDp = 1f,
            )
        }
        val content = ui.column().apply {
            setPadding(ui.dp(12), ui.dp(4), ui.dp(12), 0)
            addView(name)
            val restore = HorizonScreenChrome.buildSwitch(
                context = context,
                label = ui.label("lighting.restore.toggle"),
                checked = presentation.restoreEnabled,
            ).apply {
                setOnCheckedChangeListener { _, checked -> client.setRestoreEnabled(checked) }
            }
            addView(restore)
            addView(
                ui.text(
                    if (presentation.associatedVehicle != null) {
                        context.getString(R.string.lighting_associated_vehicle, presentation.associatedVehicle)
                    } else {
                        context.getString(R.string.lighting_association_none)
                    },
                    14f,
                    color = ui.muted,
                ),
            )
            val selectedVehicle = presentation.selectedVehicle
            if (selectedVehicle != null) {
                addView(
                    HorizonScreenChrome.buildActionButton(
                        context,
                        context.getString(
                            if (presentation.associatedVehicle == selectedVehicle) {
                                R.string.lighting_association_current
                            } else {
                                R.string.lighting_association_set_current
                            },
                        ),
                        primary = false,
                        minHeightDp = 44,
                    ) {
                        client.setAssociatedVehicle(
                            if (presentation.associatedVehicle == selectedVehicle) null else selectedVehicle,
                        )
                    },
                )
            }
            if (presentation.associatedVehicle != null && presentation.associatedVehicle != selectedVehicle) {
                addView(
                    HorizonScreenChrome.buildActionButton(
                        context,
                        context.getString(R.string.lighting_association_clear),
                        primary = false,
                        minHeightDp = 44,
                    ) {
                        client.setAssociatedVehicle(null)
                    },
                )
            }
        }
        HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setTitle(presentation.alias ?: presentation.snapshot.name ?: ui.label("lighting.default_name"))
                .setView(content)
                .setPositiveButton(ui.label("lighting.save")) { _, _ -> client.setAlias(name.text.toString()) }
                .setNeutralButton(ui.label("lighting.forget")) { _, _ ->
                    HorizonScreenChrome.showStyledDialog(
                        context,
                        AlertDialog.Builder(context)
                            .setTitle(ui.label("lighting.forget.confirm_title"))
                            .setMessage(ui.label("lighting.forget.confirm_message"))
                            .setNegativeButton(android.R.string.cancel, null)
                            .setPositiveButton(ui.label("lighting.forget")) { _, _ -> client.forgetAccessory() },
                        positiveColor = HorizonTokens.CORAL,
                    )
                }
                .setNegativeButton(android.R.string.cancel, null),
        )
    }

    private fun presetSummary(requested: MobileMelkLightingRestoreStateDto): String = when (val playback = requested.playback) {
        is MobileLightingPlaybackDto.Effect -> context.getString(
            R.string.lighting_preset_effect_summary,
            mobileMelkLightingPatternCatalog().firstOrNull { it.id == playback.pattern }?.name
                ?: ui.label("lighting.patterns"),
            playback.speed.toInt(),
        )
        is MobileLightingPlaybackDto.Music -> context.getString(
            R.string.lighting_preset_music_summary,
            playback.sensitivity.toInt(),
        )
        MobileLightingPlaybackDto.Solid, null -> context.getString(
            R.string.lighting_preset_solid_summary,
            requested.brightness.toInt(),
        )
    }

    private fun buttonRole(selected: Boolean): View.AccessibilityDelegate = object : View.AccessibilityDelegate() {
        override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            info.className = Button::class.java.name
            info.isSelected = selected
        }
    }

    private companion object {
        val SWATCHES = listOf(
            ColorSwatch("peach", R.string.lighting_swatch_peach, 255, 142, 83),
            ColorSwatch("pink", R.string.lighting_swatch_pink, 255, 158, 187),
            ColorSwatch("lavender", R.string.lighting_swatch_lavender, 193, 158, 255),
            ColorSwatch("sky", R.string.lighting_swatch_sky, 135, 206, 255),
            ColorSwatch("mint", R.string.lighting_swatch_mint, 134, 232, 198),
            ColorSwatch("warm_white", R.string.lighting_swatch_warm_white, 255, 243, 201),
            ColorSwatch("white", R.string.lighting_swatch_white, 255, 255, 255),
        )

        const val NEUTRAL_PREVIEW_CHANNEL = 128

        val WEEKDAY_BITS = listOf(
            R.string.lighting_day_mon to 1,
            R.string.lighting_day_tue to 2,
            R.string.lighting_day_wed to 4,
            R.string.lighting_day_thu to 8,
            R.string.lighting_day_fri to 16,
            R.string.lighting_day_sat to 32,
            R.string.lighting_day_sun to 64,
        )
    }
}

/** Illustrative LED strip: dual glowing sine strands for solid color or equalizer meters for effects/music. */
private class ColorStripSampleView(
    context: Context,
    private val red: Int,
    private val green: Int,
    private val blue: Int,
    private val powerOn: Boolean,
    private val solidMode: Boolean = true,
    private val brightness: Int = 100,
    private val tempoMs: Long = 1000L,
) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val backgroundRect = RectF()
    private val barRect = RectF()
    private val sampleColors = intArrayOf(Color.TRANSPARENT, Color.TRANSPARENT)
    private var radialGradient: android.graphics.RadialGradient? = null
    private var gradientWidth = 0f
    private var gradientHeight = 0f
    private var phase = 0f
    private var animator: ValueAnimator? = null

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (!solidMode && powerOn && android.animation.ValueAnimator.areAnimatorsEnabled()) {
            animator = ValueAnimator.ofFloat(0f, (2.0 * PI).toFloat()).apply {
                duration = tempoMs.coerceAtLeast(240L)
                repeatCount = ValueAnimator.INFINITE
                interpolator = LinearInterpolator()
                addUpdateListener {
                    phase = it.animatedValue as Float
                    invalidate()
                }
                start()
            }
        }
    }

    override fun onDetachedFromWindow() {
        animator?.cancel()
        animator = null
        super.onDetachedFromWindow()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val density = resources.displayMetrics.density
        val outputFactor = if (powerOn) (brightness.coerceIn(0, 100) / 100f) else 0f

        if (!solidMode) {
            val count = 30
            val padX = 8f * density
            val usableW = (w - padX * 2f).coerceAtLeast(1f)
            val step = usableW / (count - 1).coerceAtLeast(1)
            val barWidth = 4f * density
            val radius = 2f * density
            paint.shader = null
            paint.style = Paint.Style.FILL
            paint.color = Color.rgb(0xAA, 0xA6, 0xB2)
            paint.alpha = (outputFactor * 255f).toInt()
            for (index in 0 until count) {
                val base = (11f + 38f * sin(index * 0.33).let { it * it }.toFloat()) * density * 0.9f
                val pulse = if (powerOn && android.animation.ValueAnimator.areAnimatorsEnabled()) {
                    0.55f + 0.45f * sin(phase + index * 0.55f)
                } else {
                    1f
                }
                val barHeight = (base * pulse).coerceAtMost(h * 0.85f)
                val cx = padX + index * step
                barRect.set(cx - barWidth * 0.5f, (h - barHeight) * 0.5f, cx + barWidth * 0.5f, (h + barHeight) * 0.5f)
                canvas.drawRoundRect(barRect, radius, radius, paint)
            }
            paint.alpha = 255
            return
        }

        backgroundRect.set(0f, 0f, w, h)
        paint.color = Color.rgb(22, 18, 28)
        paint.style = Paint.Style.FILL
        canvas.drawRoundRect(backgroundRect, 16f * density, 16f * density, paint)

        val count = 30
        val padX = w * 0.06f
        val usableW = w - padX * 2f
        val dotColor = Color.rgb(red.coerceIn(0, 255), green.coerceIn(0, 255), blue.coerceIn(0, 255))
        val radius = 3.0f * density
        if (radialGradient == null || gradientWidth != w || gradientHeight != h) {
            sampleColors[0] = Color.argb((outputFactor * 72f).toInt().coerceAtLeast(if (powerOn) 16 else 0), red, green, blue)
            sampleColors[1] = Color.TRANSPARENT
            radialGradient = android.graphics.RadialGradient(
                w * .5f, h * .55f, w * .48f, sampleColors, null, android.graphics.Shader.TileMode.CLAMP,
            )
            gradientWidth = w
            gradientHeight = h
        }
        paint.shader = radialGradient
        canvas.drawRect(0f, 0f, w, h, paint)
        paint.shader = null
        paint.color = dotColor
        val rowOffset = 15f * density
        for (index in 0 until count) {
            val t = index.toFloat() / (count - 1)
            val x = padX + usableW * t
            val y = h * 0.38f + sin((index - 3) / 4.0).toFloat() * (h * 0.16f)
            for (row in 0..1) {
                val yPos = y + row * rowOffset
                if (powerOn && outputFactor > 0f) {
                    paint.alpha = (55 * outputFactor).toInt()
                    canvas.drawCircle(x, yPos, radius * 3.2f, paint)
                    paint.alpha = (120 * outputFactor).toInt()
                    canvas.drawCircle(x, yPos, radius * 1.9f, paint)
                    paint.alpha = (255 * outputFactor).toInt()
                } else {
                    paint.alpha = 72
                }
                canvas.drawCircle(x, yPos, radius, paint)
            }
        }
        paint.alpha = 255
    }
}

/** Wraps circular color swatches across balanced rows so 48dp touch targets fit 320dp widths without clipping. */
private class BalancedSwatchLayout(
    context: Context,
    private val itemSizePx: Int,
    private val minGapPx: Int,
) : ViewGroup(context) {
    private var rowCount = 1
    private var itemsPerRow = 0

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val count = childCount
        if (count == 0) {
            setMeasuredDimension(resolveSize(0, widthMeasureSpec), resolveSize(0, heightMeasureSpec))
            return
        }
        val availableWidth = if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) {
            Int.MAX_VALUE
        } else {
            (MeasureSpec.getSize(widthMeasureSpec) - paddingLeft - paddingRight).coerceAtLeast(itemSizePx)
        }
        val maxPerRow = if (availableWidth == Int.MAX_VALUE) {
            count
        } else {
            ((availableWidth + minGapPx) / (itemSizePx + minGapPx)).coerceIn(1, count)
        }
        rowCount = (count + maxPerRow - 1) / maxPerRow
        itemsPerRow = (count + rowCount - 1) / rowCount
        val childSpec = MeasureSpec.makeMeasureSpec(itemSizePx, MeasureSpec.EXACTLY)
        for (index in 0 until count) {
            getChildAt(index).measure(childSpec, childSpec)
        }
        val totalHeight = paddingTop + paddingBottom + rowCount * itemSizePx + (rowCount - 1) * minGapPx
        val desiredWidth = if (availableWidth == Int.MAX_VALUE) {
            paddingLeft + paddingRight + itemsPerRow * itemSizePx + (itemsPerRow - 1) * minGapPx
        } else {
            MeasureSpec.getSize(widthMeasureSpec)
        }
        setMeasuredDimension(resolveSize(desiredWidth, widthMeasureSpec), resolveSize(totalHeight, heightMeasureSpec))
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val count = childCount
        if (count == 0 || itemsPerRow <= 0) return
        val availableWidth = (right - left - paddingLeft - paddingRight).coerceAtLeast(0)
        val uniformGap = if (itemsPerRow > 1) {
            ((availableWidth - itemsPerRow * itemSizePx) / (itemsPerRow - 1)).coerceAtLeast(minGapPx)
        } else {
            0
        }
        var index = 0
        for (row in 0 until rowCount) {
            val countInRow = minOf(itemsPerRow, count - index)
            val actualRowWidth = countInRow * itemSizePx + (countInRow - 1).coerceAtLeast(0) * uniformGap
            var x = paddingLeft + ((availableWidth - actualRowWidth) / 2).coerceAtLeast(0)
            val y = paddingTop + row * (itemSizePx + minGapPx)
            repeat(countInRow) {
                val child = getChildAt(index++)
                child.layout(x, y, x + itemSizePx, y + itemSizePx)
                x += itemSizePx + uniformGap
            }
        }
    }
}

/** HSV color wheel with a movable hue/saturation marker and coalesced Rust-owned preview writes. */
private class LightingColorWheelView(
    context: Context,
    initialHue: Float,
    initialSaturation: Float,
    private val onDragStateChanged: (Boolean) -> Unit,
    private val onColor: (Int, Int, Int, Boolean) -> Unit,
) : View(context) {
    private var bitmapSize = 240
    private var bitmap: Bitmap? = createWheelBitmap(bitmapSize)
    private var dragging = false
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val markerPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        style = Paint.Style.STROKE
        strokeWidth = 3f * resources.displayMetrics.density
    }
    private val wheelRect = RectF()
    private var hue = initialHue
    private var saturation = initialSaturation

    private fun createWheelBitmap(size: Int): Bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888).also { image ->
        val pixels = IntArray(size * size)
        val center = (size - 1) / 2f
        val radius = center * 0.94f
        for (y in 0 until size) {
            for (x in 0 until size) {
                val dx = (x - center) / radius
                val dy = (y - center) / radius
                val distance = sqrt(dx * dx + dy * dy)
                pixels[y * size + x] = if (distance <= 1f) {
                    val hue = ((Math.toDegrees(atan2(dy.toDouble(), dx.toDouble())) + 360.0) % 360.0).toFloat()
                    Color.HSVToColor(floatArrayOf(hue, distance, 1f))
                } else {
                    Color.TRANSPARENT
                }
            }
        }
        image.setPixels(pixels, 0, size, 0, 0, size, size)
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        if (width <= 0 || height <= 0) return
        val requestedSize = minOf(width, height).coerceAtMost(480).coerceAtLeast(1)
        val existing = bitmap
        if (requestedSize == bitmapSize && existing != null && !existing.isRecycled) return
        val shouldCreate = isAttachedToWindow || existing != null
        bitmapSize = requestedSize
        existing?.takeIf { !it.isRecycled }?.recycle()
        bitmap = if (shouldCreate) createWheelBitmap(bitmapSize) else null
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        val existing = bitmap
        if (existing == null || existing.isRecycled) {
            bitmap = createWheelBitmap(bitmapSize)
        }
    }

    override fun onDetachedFromWindow() {
        if (dragging) {
            dragging = false
            onDragStateChanged(false)
        }
        bitmap?.takeIf { !it.isRecycled }?.recycle()
        bitmap = null
        super.onDetachedFromWindow()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val diameter = minOf(width, height).toFloat()
        if (diameter <= 0f) return
        val wheelBitmap = bitmap?.takeIf { !it.isRecycled } ?: return
        val left = (width - diameter) / 2f
        val top = (height - diameter) / 2f
        wheelRect.set(left, top, left + diameter, top + diameter)
        canvas.drawBitmap(wheelBitmap, null, wheelRect, paint)
        val angle = Math.toRadians(hue.toDouble())
        val radius = diameter * 0.47f * saturation
        val x = wheelRect.centerX() + cos(angle).toFloat() * radius
        val y = wheelRect.centerY() + sin(angle).toFloat() * radius
        canvas.drawCircle(x, y, 9f * resources.displayMetrics.density, markerPaint)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (!isEnabled) return false
        when (event.action) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE, MotionEvent.ACTION_UP -> {
                if (event.action == MotionEvent.ACTION_DOWN && !dragging) {
                    dragging = true
                    onDragStateChanged(true)
                }
                val diameter = minOf(width, height).toFloat()
                if (diameter <= 0f) {
                    if (event.action == MotionEvent.ACTION_UP && dragging) {
                        dragging = false
                        onDragStateChanged(false)
                    }
                    return false
                }
                val cx = width / 2f
                val cy = height / 2f
                val dx = event.x - cx
                val dy = event.y - cy
                val saturationValue = (sqrt(dx * dx + dy * dy) / (diameter * 0.47f)).coerceIn(0f, 1f)
                hue = ((Math.toDegrees(atan2(dy.toDouble(), dx.toDouble())) + 360.0) % 360.0).toFloat()
                saturation = saturationValue
                invalidate()
                val rgb = Color.HSVToColor(floatArrayOf(hue, saturation, 1f))
                onColor(Color.red(rgb), Color.green(rgb), Color.blue(rgb), event.action == MotionEvent.ACTION_UP)
                if (event.action == MotionEvent.ACTION_UP) {
                    if (dragging) {
                        dragging = false
                        onDragStateChanged(false)
                    }
                    performClick()
                }
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                if (dragging) {
                    dragging = false
                    onDragStateChanged(false)
                }
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }
}
