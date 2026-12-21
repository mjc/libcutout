package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Outline
import android.graphics.Typeface
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.Button
import android.widget.CheckBox
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileHorizonRideModeDto
import uniffi.cutout_mobile_ffi.MobileHorizonScenePreferencesDto
import uniffi.cutout_mobile_ffi.MobileHorizonSeasonDto
import uniffi.cutout_mobile_ffi.MobileHorizonSkyTimeDto
import uniffi.cutout_mobile_ffi.MobileRideDisplayPreferencesDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.mobileAllRideTelemetryTiles
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileHorizonRideMode
import uniffi.cutout_mobile_ffi.mobileNormalizeRideDisplayPreferences
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh

/** Per-vehicle Horizon settings and live Ride preview. */
object RideDisplaySettingsDialog {
    data class PreviewSpeed private constructor(val millimetersPerSecond: Long, val expiresInMs: Long?) {
        companion object {
            internal fun read(speed: Long?, aggregateAt: ULong?, observedAt: ULong?, now: ULong, demo: Boolean): PreviewSpeed? {
                if (speed == null || aggregateAt == null || observedAt == null ||
                    !telemetrySampleIsFresh(aggregateAt, now) || !telemetrySampleIsFresh(observedAt, now)
                ) return null
                // The fake device advances on its own clock and sends updates for dropout.
                val age = now - minOf(aggregateAt, observedAt)
                val delay = if (demo) null else (RideDashboardView.TELEMETRY_STALE_AFTER_MS + 1uL - age).toLong()
                return PreviewSpeed(speed, delay)
            }
        }
    }

    fun show(
        context: Context,
        app: CutoutApplication,
        deviceIdentity: String,
        vehicleKind: MobileVehicleKindDto,
        vehicleName: String? = null,
        initialPreferences: MobileRideDisplayPreferencesDto? = null,
        originalPreferences: MobileRideDisplayPreferencesDto? = null,
        initialScenePreferences: MobileHorizonScenePreferencesDto? = null,
        originalScenePreferences: MobileHorizonScenePreferencesDto? = null,
        persistChanges: Boolean = true,
        previewSpeedProvider: () -> PreviewSpeed? = { null },
        observePreviewSpeed: ((() -> Unit) -> (() -> Unit))? = null,
        onPreferencesSaved: (MobileRideDisplayPreferencesDto) -> Unit,
        onScenePreferencesSaved: (MobileHorizonScenePreferencesDto) -> Unit = {},
        onPreviewRide: ((
            MobileRideDisplayPreferencesDto,
            MobileHorizonScenePreferencesDto,
            MobileRideDisplayPreferencesDto,
            MobileHorizonScenePreferencesDto,
        ) -> Boolean)? = null,
    ): AlertDialog {
        val session = DialogSession(
            context = context,
            app = app,
            normalizedIdentity = deviceIdentity.ifBlank { DEFAULT_DEVICE_IDENTITY },
            vehicleKind = vehicleKind,
            vehicleName = vehicleName,
            initialPreferences = initialPreferences,
            initialOriginalPreferences = originalPreferences,
            initialScenePreferences = initialScenePreferences,
            initialOriginalScenePreferences = originalScenePreferences,
            persistChanges = persistChanges,
            previewSpeedProvider = previewSpeedProvider,
            observePreviewSpeed = observePreviewSpeed,
            onPreferencesSaved = onPreferencesSaved,
            onScenePreferencesSaved = onScenePreferencesSaved,
            onPreviewRide = onPreviewRide,
        )
        return session.show()
    }

    internal fun rideDisplaySettingsActionEnabled(
        hasPreviewHandler: Boolean,
        readyToEdit: Boolean,
        sceneReady: Boolean,
        saving: Boolean,
        originalPreferencesKnown: Boolean,
    ): Boolean = readyToEdit && sceneReady && !saving && (!hasPreviewHandler || originalPreferencesKnown)

    private class ChipBinding(
        val container: LinearLayout,
        val labelView: TextView,
    )

    private class RidePreviewSky(context: Context) : View(context) {
        private val banner = HorizonHeaderBannerDrawable(context)

        init {
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }

        override fun onDraw(canvas: Canvas) {
            val moving = isShown && android.animation.ValueAnimator.areAnimatorsEnabled()
            banner.setPhase(if (moving) (drawingTime % 420_000L) / 1_000f else 0f)
            banner.setBounds(0, 0, width, height)
            banner.draw(canvas)
            if (moving) postInvalidateDelayed(33L)
        }

        override fun onDetachedFromWindow() {
            banner.release()
            super.onDetachedFromWindow()
        }

        fun setScene(scene: MobileHorizonScenePreferencesDto) {
            banner.setScene(scene)
            invalidate()
        }
    }

    private class DialogSession(
        private val context: Context,
        private val app: CutoutApplication,
        private val normalizedIdentity: String,
        private val vehicleKind: MobileVehicleKindDto,
        private val vehicleName: String?,
        private val initialPreferences: MobileRideDisplayPreferencesDto?,
        initialOriginalPreferences: MobileRideDisplayPreferencesDto?,
        private val initialScenePreferences: MobileHorizonScenePreferencesDto?,
        initialOriginalScenePreferences: MobileHorizonScenePreferencesDto?,
        private val persistChanges: Boolean,
        private val previewSpeedProvider: () -> PreviewSpeed?,
        private val observePreviewSpeed: ((() -> Unit) -> (() -> Unit))?,
        private val onPreferencesSaved: (MobileRideDisplayPreferencesDto) -> Unit,
        private val onScenePreferencesSaved: (MobileHorizonScenePreferencesDto) -> Unit,
        private val onPreviewRide: ((
            MobileRideDisplayPreferencesDto,
            MobileHorizonScenePreferencesDto,
            MobileRideDisplayPreferencesDto,
            MobileHorizonScenePreferencesDto,
        ) -> Boolean)?,
    ) {
        private val ui = CutoutUi(context)
        private var draft: MobileRideDisplayPreferencesDto =
            initialPreferences ?: mobileDefaultRideDisplayPreferences(vehicleKind)
        private var originalPreferences: MobileRideDisplayPreferencesDto = initialOriginalPreferences ?: draft
        private var originalPreferencesKnown = initialOriginalPreferences != null || initialPreferences != null
        private var dismissed = false
        private var saving = false
        private var readyToEdit = initialPreferences != null
        private var prefsLoadFailed = false
        private var sceneLoadFailed = false
        private val loadFailed: Boolean get() = prefsLoadFailed || sceneLoadFailed
        private var loadGeneration = 0
        private var binding = false
        private var sceneDraft = initialScenePreferences
            ?: MobileHorizonScenePreferencesDto(MobileHorizonSeasonDto.SUMMER, MobileHorizonSkyTimeDto.SUNSET)
        private var originalScenePreferences = initialOriginalScenePreferences ?: sceneDraft
        private var sceneReady = initialScenePreferences != null
        private var previewSky: RidePreviewSky? = null
        private var previewSpeed: TextView? = null
        private val expireSpeed = Runnable { if (!dismissed) refreshPreviewSpeed() }
        private var activeDialog: AlertDialog? = null
        private var previewButton: Button? = null

        private val root = ui.column().apply {
            setBackgroundColor(HorizonChromeColors.CANVAS)
            setPadding(0, 0, 0, ui.dp(12))
        }
        private val body = ui.column().apply {
            setBackgroundColor(HorizonChromeColors.CANVAS)
            setPadding(ui.dp(20), ui.dp(12), ui.dp(20), ui.dp(8))
        }
        private val statusMessage = HorizonScreenChrome.buildInfoBox(context, "").apply {
            setTextColor(HorizonTokens.AMBER)
            visibility = View.GONE
        }
        private val seasonChips = linkedMapOf<MobileHorizonSeasonDto, ChipBinding>()
        private val skyChips = linkedMapOf<MobileHorizonSkyTimeDto, ChipBinding>()
        private val alarmValueLabel: TextView
        private val alarmSeekBar: SeekBar
        private val sessionStripSwitch: Switch
        private val estimatedRangeSwitch: Switch
        private val metricUnitsSwitch: Switch
        private val tilesContainer = ui.column()
        private val retryButton: Button
        private val resetButton: Button
        private var saveButton: Button? = null

        init {
            val vehicleSubtitle = "${vehicleName?.takeIf { it.isNotBlank() } ?: vehicleLabel(vehicleKind)} · Horizon"
            root.addView(
                HorizonScreenChrome.buildHeader(
                    context,
                    context.getString(R.string.ride_display_settings),
                    vehicleSubtitle,
                    HorizonHeaderStyle.DETAIL,
                    onBack = { activeDialog?.dismiss() },
                ),
            )
            root.addView(body, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            val horizonPreview = object : FrameLayout(context) {
                override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
                    val cardHeight = (MeasureSpec.getSize(widthMeasureSpec) * 38f / 88.8f).toInt()
                    super.onMeasure(widthMeasureSpec, MeasureSpec.makeMeasureSpec(cardHeight, MeasureSpec.EXACTLY))
                }
            }.apply {
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 16f)
                clipToOutline = true
                outlineProvider = object : ViewOutlineProvider() {
                    override fun getOutline(view: View, outline: Outline) {
                        outline.setRoundRect(0, 0, view.width, view.height, ui.dp(16).toFloat())
                    }
                }
                previewSky = RidePreviewSky(context).also { addView(it, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)) }
                previewSpeed = ui.text(
                    "${context.getString(R.string.unavailable)} ${RideMetricFormatting.rideSpeedUnit(context, draft.useMetricUnits)}",
                    43f,
                    true,
                    HorizonChromeColors.INK,
                ).apply {
                    tag = "ride.display.preview.speed"
                    letterSpacing = -0.05f
                    maxLines = 1
                    setAutoSizeTextTypeUniformWithConfiguration(20, 43, 1, android.util.TypedValue.COMPLEX_UNIT_SP)
                }.also {
                    addView(it, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.START).apply {
                        marginStart = ui.dp(12)
                        topMargin = ui.dp(12)
                    })
                }
            }
            body.addView(horizonPreview, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(8) })

            body.addView(statusMessage, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(8) })

            sessionStripSwitch = horizonToggle(
                context.getString(R.string.ride_display_session_strip),
                "ride.display.session_strip",
            ) { checked ->
                if (!binding && readyToEdit && !saving) {
                    draft = draft.copy(showSessionStrip = checked)
                }
            }
            body.addView(sessionStripSwitch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            val alarmSection = ui.column().apply {
                setPadding(0, ui.dp(16), 0, ui.dp(12))
                HorizonScreenChrome.applyBottomHairline(this)
            }
            alarmValueLabel = ui.text("", 13.5f, true, HorizonChromeColors.PEACH).also { alarmSection.addView(it) }
            alarmSeekBar = SeekBar(context).apply {
                max = 45
                tag = "ride.display.alarm_seekbar"
                contentDescription = context.getString(R.string.ride_display_alarm_headroom)
                progressTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
                progressBackgroundTintList = ColorStateList.valueOf(HorizonTokens.TRACK)
                thumbTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
                setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                    override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                        if (binding || !readyToEdit || saving) return
                        val pct = (progress + 5).coerceIn(5, 50)
                        draft = draft.copy(alarmHeadroomPermille = (pct * 10).toUShort())
                        alarmValueLabel.text = alarmIndicatorLabel(pct)
                    }
                    override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
                    override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
                })
            }
            alarmSection.addView(
                alarmSeekBar,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(8)
                },
            )
            val mode = mobileHorizonRideMode(vehicleKind)
            val note = when (mode) {
                MobileHorizonRideModeDto.BALANCE -> null
                MobileHorizonRideModeDto.DRIVE -> R.string.ride_display_drive_note
                MobileHorizonRideModeDto.UNAVAILABLE -> R.string.ride_display_unavailable_note
            }
            if (note == null) {
                body.addView(alarmSection)
            } else {
                body.addView(
                    HorizonScreenChrome.buildInfoBox(context, context.getString(note)).apply {
                        tag = if (mode == MobileHorizonRideModeDto.DRIVE) "ride.display.drive_note" else "ride.display.unavailable_note"
                    },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(12)
                        bottomMargin = ui.dp(6)
                    },
                )
            }

            if (onPreviewRide != null) {
                previewButton = HorizonScreenChrome.buildActionButton(
                    context, context.getString(R.string.ride_display_preview_ride),
                    primary = true, tag = "ride.display.preview",
                ) { activeDialog?.let(::preview) }.also { button ->
                    body.addView(button, LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT,
                    ).apply { topMargin = ui.dp(14) })
                }
            }
            val additional = ui.column().apply { visibility = View.GONE }
            val moreTitle = context.getString(R.string.ride_display_additional_settings)
            val disclosure = horizonSecondaryButton("$moreTitle  ▾", "ride.display.additional") {}
            disclosure.setOnClickListener {
                val expand = additional.visibility != View.VISIBLE
                additional.visibility = if (expand) View.VISIBLE else View.GONE
                disclosure.text = if (expand) "$moreTitle  ▴" else "$moreTitle  ▾"
                disclosure.contentDescription = context.getString(
                    if (expand) R.string.ride_display_hide_additional else R.string.ride_display_additional_settings,
                )
            }
            body.addView(disclosure)
            body.addView(additional)
            additional.addView(
                buildChipStripRow(
                    title = context.getString(R.string.ride_display_season),
                    stripTag = "ride.display.horizon.season",
                    stripDescription = context.getString(R.string.ride_display_season),
                    items = MobileHorizonSeasonDto.entries,
                    chips = seasonChips,
                    labelFor = ::seasonLabel,
                    accentFor = ::seasonAccent,
                    onSelect = { season -> sceneDraft = MobileHorizonScenePreferencesDto(season, sceneDraft.skyTime) },
                ),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            additional.addView(
                buildChipStripRow(
                    title = context.getString(R.string.ride_display_sky),
                    stripTag = "ride.display.horizon.sky_time",
                    stripDescription = context.getString(R.string.ride_display_sky_time),
                    items = MobileHorizonSkyTimeDto.entries,
                    chips = skyChips,
                    labelFor = ::skyLabel,
                    accentFor = ::skyAccent,
                    onSelect = { sky -> sceneDraft = MobileHorizonScenePreferencesDto(sceneDraft.season, sky) },
                ),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )

            estimatedRangeSwitch = horizonToggle(
                context.getString(R.string.ride_display_estimated_range),
                "ride.display.estimated_range",
            ) { checked ->
                if (!binding && readyToEdit && !saving) {
                    draft = draft.copy(showEstimatedRange = checked)
                }
            }
            additional.addView(estimatedRangeSwitch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            metricUnitsSwitch = horizonToggle(
                context.getString(R.string.ride_display_metric_units),
                "ride.display.metric_units",
            ) { checked ->
                if (!binding && readyToEdit && !saving) {
                    draft = draft.copy(useMetricUnits = checked)
                    refreshPreviewSpeed()
                }
            }
            additional.addView(metricUnitsSwitch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            additional.addView(HorizonScreenChrome.buildSectionLabel(context, context.getString(R.string.ride_display_tiles)))
            additional.addView(
                tilesContainer,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )

            retryButton = horizonSecondaryButton(context.getString(R.string.garage_retry), "ride.display.retry", ::retryLoad).apply {
                visibility = View.GONE
            }
            body.addView(
                retryButton,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(12)
                },
            )

            resetButton = horizonSecondaryButton(
                context.getString(R.string.ride_display_reset_defaults),
                "ride.display.reset",
                ::resetToDefaults,
            )
            additional.addView(
                resetButton,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(14)
                },
            )
            val saveAction = horizonSecondaryButton(
                context.getString(R.string.ride_display_save),
                "ride.display.save",
            ) { activeDialog?.let(::save) }
            saveButton = saveAction
            body.addView(
                saveAction,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(8)
                },
            )
        }

        private fun <T : Enum<T>> buildChipStripRow(
            title: String,
            stripTag: String,
            stripDescription: String,
            items: List<T>,
            chips: MutableMap<T, ChipBinding>,
            labelFor: (T) -> String,
            accentFor: (T) -> Int,
            onSelect: (T) -> Unit,
        ): LinearLayout {
            val section = ui.column().apply {
                setPadding(0, ui.dp(10), 0, ui.dp(12))
                HorizonScreenChrome.applyBottomHairline(this)
            }
            section.addView(ui.text(title, 13.5f, true, HorizonChromeColors.PEACH))
            section.addView(ui.space(8))
            val strip = ui.row().apply {
                tag = stripTag
                contentDescription = stripDescription
            }
            items.forEachIndexed { index, item ->
                val label = labelFor(item)
                val chip = buildPaletteChip(label, accentFor(item)) {
                    if (!readyToEdit || !sceneReady || saving) return@buildPaletteChip
                    onSelect(item)
                    refreshPreviewScene()
                    refreshUi()
                }
                chips[item] = chip
                strip.addView(
                    chip.container,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        if (index > 0) marginStart = ui.dp(8)
                    },
                )
            }
            val scroller = HorizontalScrollView(context).apply {
                isHorizontalScrollBarEnabled = false
                addView(strip)
            }
            section.addView(scroller, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            return section
        }

        private fun buildPaletteChip(label: String, swatchColor: Int, onClick: () -> Unit): ChipBinding {
            val dot = View(context).apply {
                background = HorizonScreenChrome.roundedDrawable(context, swatchColor, radiusDp = 5f)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            }
            val textView = ui.text(label, 13.5f, true, HorizonChromeColors.INK)
            val container = ui.row().apply {
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = ui.dp(38)
                setPadding(ui.dp(12), ui.dp(8), ui.dp(14), ui.dp(8))
                isClickable = true
                isFocusable = true
                contentDescription = label
                accessibilityDelegate = HorizonScreenChrome.buttonRoleDelegate
                addView(dot, LinearLayout.LayoutParams(ui.dp(10), ui.dp(10)).apply { marginEnd = ui.dp(7) })
                addView(textView)
                setOnClickListener { onClick() }
            }
            return ChipBinding(container, textView)
        }

        private fun horizonToggle(label: String, tagValue: String, onChanged: (Boolean) -> Unit): Switch =
            HorizonScreenChrome.buildSwitch(context, label = label, tag = tagValue, minHeightDp = 52).apply {
                textSize = 15.5f
                setPadding(0, ui.dp(10), 0, ui.dp(10))
                HorizonScreenChrome.applyBottomHairline(this)
                setOnCheckedChangeListener { _, checked -> onChanged(checked) }
            }

        private fun horizonSecondaryButton(label: String, tagValue: String, onClick: () -> Unit): Button =
            HorizonScreenChrome.buildActionButton(context, label, primary = false, tag = tagValue, minHeightDp = 44, onClick = onClick)

        fun show(): AlertDialog {
            refreshUi()
            val scroll = ScrollView(context).apply {
                setBackgroundColor(HorizonChromeColors.CANVAS)
                addView(root)
            }
            val dialog = AlertDialog.Builder(context)
                .setView(scroll)
                .create()
            activeDialog = dialog

            val unsubscribe = observePreviewSpeed?.invoke {
                if (!dismissed) refreshPreviewSpeed()
            }
            dialog.setOnDismissListener {
                dismissed = true
                unsubscribe?.invoke()
                previewSpeed?.removeCallbacks(expireSpeed)
            }
            dialog.setOnShowListener {
                HorizonScreenChrome.styleDialog(context, dialog, hideTitlePanel = true)
            }
            dialog.show()

            if (initialPreferences == null) {
                startLoad()
            }
            refreshPreviewScene()
            if (initialScenePreferences == null) {
                startLoadScene()
            }
            return dialog
        }

        private fun retryLoad() {
            if (saving) return
            if (initialPreferences == null && prefsLoadFailed && !originalPreferencesKnown) {
                startLoad()
            }
            if (!sceneReady) {
                sceneLoadFailed = false
                if (!prefsLoadFailed) {
                    statusMessage.visibility = View.GONE
                }
                refreshUi()
                startLoadScene()
            }
        }

        private fun startLoadScene() {
            app.rides.withDatabase({ db -> db.horizonScenePreferences(normalizedIdentity) }) { result ->
                if (dismissed) return@withDatabase
                result.onSuccess { loaded ->
                    sceneDraft = loaded
                    originalScenePreferences = loaded
                    refreshPreviewScene()
                    sceneReady = true
                    sceneLoadFailed = false
                    if (!prefsLoadFailed) {
                        statusMessage.visibility = View.GONE
                    }
                    refreshUi()
                }.onFailure {
                    sceneReady = false
                    sceneLoadFailed = true
                    statusMessage.text = context.getString(R.string.ride_display_load_failed)
                    statusMessage.visibility = View.VISIBLE
                    refreshUi()
                }
            }
        }

        private fun resetToDefaults() {
            if (saving) return
            loadGeneration += 1
            readyToEdit = true
            prefsLoadFailed = false
            if (!sceneLoadFailed) {
                statusMessage.visibility = View.GONE
            }
            draft = mobileNormalizeRideDisplayPreferences(mobileDefaultRideDisplayPreferences(vehicleKind))
            refreshUi()
        }

        private fun startLoad() {
            loadGeneration += 1
            val currentGen = loadGeneration
            val replaceDraftOnSuccess = !readyToEdit
            readyToEdit = false
            prefsLoadFailed = false
            if (!sceneLoadFailed) {
                statusMessage.visibility = View.GONE
            }
            refreshUi()
            app.rides.withDatabase({ db ->
                db.rideDisplayPreferences(normalizedIdentity, vehicleKind)
            }) { result ->
                if (dismissed || currentGen != loadGeneration) return@withDatabase
                result.onSuccess { loaded ->
                    val normalized = mobileNormalizeRideDisplayPreferences(loaded)
                    if (replaceDraftOnSuccess) draft = normalized
                    originalPreferences = normalized
                    originalPreferencesKnown = true
                    readyToEdit = true
                    prefsLoadFailed = false
                    if (!sceneLoadFailed) {
                        statusMessage.visibility = View.GONE
                    }
                    refreshUi()
                }.onFailure {
                    readyToEdit = false
                    prefsLoadFailed = true
                    statusMessage.text = context.getString(R.string.ride_display_load_failed)
                    statusMessage.visibility = View.VISIBLE
                    refreshUi()
                }
            }
        }

        private fun save(dialog: AlertDialog) {
            if (dismissed || saving || !readyToEdit || !sceneReady) return
            saving = true
            statusMessage.visibility = View.GONE
            val toSave = mobileNormalizeRideDisplayPreferences(draft)
            if (!persistChanges) {
                saving = false
                onPreferencesSaved(toSave)
                onScenePreferencesSaved(sceneDraft)
                dialog.dismiss()
                return
            }
            refreshUi()
            app.rides.withDatabase({ db ->
                db.saveRideDisplayPreferences(normalizedIdentity, toSave)
            }) { result ->
                if (dismissed) {
                    saving = false
                    return@withDatabase
                }
                result.onSuccess { saved ->
                    if (sceneDraft == originalScenePreferences) {
                        completeSave(dialog, saved, sceneDraft)
                    } else app.rides.withDatabase({ db -> db.saveHorizonScenePreferences(normalizedIdentity, sceneDraft) }) { sceneResult ->
                        if (dismissed) {
                            saving = false
                            return@withDatabase
                        }
                        sceneResult.onSuccess { sceneSaved -> completeSave(dialog, saved, sceneSaved) }
                            .onFailure { failSave() }
                    }
                }.onFailure {
                    failSave()
                }
            }
        }

        private fun preview(dialog: AlertDialog) {
            if (dismissed || !RideDisplaySettingsDialog.rideDisplaySettingsActionEnabled(
                    hasPreviewHandler = onPreviewRide != null,
                    readyToEdit = readyToEdit,
                    sceneReady = sceneReady,
                    saving = saving,
                    originalPreferencesKnown = originalPreferencesKnown,
                )
            ) return
            val preview = onPreviewRide ?: return
            val accepted = preview(
                mobileNormalizeRideDisplayPreferences(draft),
                sceneDraft,
                originalPreferences,
                originalScenePreferences,
            )
            if (accepted) {
                dialog.dismiss()
            } else {
                statusMessage.text = context.getString(R.string.settings_stale_attempt)
                statusMessage.visibility = View.VISIBLE
                refreshUi()
            }
        }

        private fun completeSave(dialog: AlertDialog, saved: MobileRideDisplayPreferencesDto, sceneSaved: MobileHorizonScenePreferencesDto) {
            saving = false
            if (dismissed) return
            onPreferencesSaved(saved)
            onScenePreferencesSaved(sceneSaved)
            refreshUi()
            dialog.dismiss()
        }

        private fun failSave() {
            saving = false
            if (!dismissed) {
                statusMessage.text = context.getString(R.string.ride_display_save_failed)
                statusMessage.visibility = View.VISIBLE
                refreshUi()
            }
        }

        private fun refreshUi() {
            binding = true
            val interactive = readyToEdit && sceneReady && !saving
            seasonChips.forEach { (season, chip) ->
                val selected = season == sceneDraft.season
                chip.container.isSelected = selected
                chip.container.isEnabled = interactive
                chip.container.alpha = if (interactive) 1f else 0.45f
                chip.container.background = HorizonScreenChrome.clickableBackground(
                    context,
                    if (selected) HorizonChromeColors.PEACH else HorizonChromeColors.SECONDARY_BUTTON_FILL,
                    18f,
                )
                chip.labelView.setTextColor(if (selected) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
            }
            skyChips.forEach { (sky, chip) ->
                val selected = sky == sceneDraft.skyTime
                chip.container.isSelected = selected
                chip.container.isEnabled = interactive
                chip.container.alpha = if (interactive) 1f else 0.45f
                chip.container.background = HorizonScreenChrome.clickableBackground(
                    context,
                    if (selected) HorizonChromeColors.PEACH else HorizonChromeColors.SECONDARY_BUTTON_FILL,
                    18f,
                )
                chip.labelView.setTextColor(if (selected) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
            }
            val alarmPct = ((draft.alarmHeadroomPermille.toInt() + 5) / 10).coerceIn(5, 50)
            alarmValueLabel.text = alarmIndicatorLabel(alarmPct)
            alarmSeekBar.progress = alarmPct - 5
            alarmSeekBar.isEnabled = interactive
            sessionStripSwitch.isChecked = draft.showSessionStrip
            sessionStripSwitch.isEnabled = interactive
            estimatedRangeSwitch.isChecked = draft.showEstimatedRange
            estimatedRangeSwitch.isEnabled = interactive
            metricUnitsSwitch.isChecked = draft.useMetricUnits
            metricUnitsSwitch.isEnabled = interactive
            refreshPreviewSpeed()
            val positiveActionEnabled = RideDisplaySettingsDialog.rideDisplaySettingsActionEnabled(
                hasPreviewHandler = onPreviewRide != null,
                readyToEdit = readyToEdit,
                sceneReady = sceneReady,
                saving = saving,
                originalPreferencesKnown = originalPreferencesKnown,
            )
            previewButton?.isEnabled = positiveActionEnabled
            previewButton?.alpha = if (positiveActionEnabled) 1f else 0.45f
            saveButton?.isEnabled = interactive && sceneReady
            saveButton?.alpha = if (interactive && sceneReady) 1f else 0.45f
            resetButton.isEnabled = !saving && (readyToEdit || loadFailed)
            retryButton.visibility = if (loadFailed && !saving) View.VISIBLE else View.GONE
            rebuildTileRows()
            binding = false
        }

        private fun alarmIndicatorLabel(pct: Int): String =
            "${context.getString(R.string.ride_display_alarm_headroom)} · ${context.getString(R.string.ride_display_alarm_headroom_value, pct)}"

        private fun refreshPreviewScene() {
            previewSky?.setScene(sceneDraft)
        }

        private fun refreshPreviewSpeed() {
            val unit = RideMetricFormatting.rideSpeedUnit(context, draft.useMetricUnits)
            val label = previewSpeed ?: return
            label.removeCallbacks(expireSpeed)
            val reading = previewSpeedProvider()
            val speed = reading?.let { RideMetricFormatting.rideSpeed(it.millimetersPerSecond, draft.useMetricUnits) }
                ?: context.getString(R.string.unavailable)
            val text = "$speed $unit"
            if (label.text.toString() != text) label.text = text
            label.contentDescription = if (reading == null) context.getString(R.string.ride_display_speed_unavailable) else null
            reading?.expiresInMs?.let { label.postDelayed(expireSpeed, it) }
        }

        private fun vehicleLabel(kind: MobileVehicleKindDto): String = when (kind) {
            MobileVehicleKindDto.ELECTRIC_UNICYCLE -> ui.label("vesc.vehicle.electric_unicycle")
            MobileVehicleKindDto.ONEWHEEL -> ui.label("vesc.vehicle.float")
            MobileVehicleKindDto.EBIKE -> ui.label("vesc.vehicle.bike")
            MobileVehicleKindDto.ESKATE -> ui.label("vesc.vehicle.skateboard")
            MobileVehicleKindDto.SCOOTER -> ui.label("device.type.scooter")
            MobileVehicleKindDto.EMOTO -> ui.label("device.type.emoto")
            MobileVehicleKindDto.UNKNOWN -> ui.label("vesc.vehicle.unknown")
        }

        private fun rebuildTileRows() {
            tilesContainer.removeAllViews()
            val interactive = readyToEdit && sceneReady && !saving
            val allTiles = mobileAllRideTelemetryTiles()
            val orderedTiles = draft.tiles + allTiles.filterNot { it in draft.tiles }
            val checkTint = ColorStateList(
                arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
                intArrayOf(HorizonChromeColors.PEACH, HorizonChromeColors.MUTED_INK),
            )
            orderedTiles.forEach { tile ->
                val enabled = tile in draft.tiles
                val activeIndex = draft.tiles.indexOf(tile)
                val label = cockpitTileLabel(context, ui, tile)
                val row = ui.row().apply {
                    minimumHeight = ui.dp(50)
                    setPadding(0, ui.dp(6), 0, ui.dp(6))
                    setBackgroundColor(HorizonChromeColors.CANVAS)
                    HorizonScreenChrome.applyBottomHairline(this)
                }
                val check = CheckBox(context).apply {
                    text = label
                    textSize = 15f
                    setTextColor(HorizonChromeColors.INK)
                    buttonTintList = checkTint
                    isChecked = enabled
                    isEnabled = interactive
                    tag = "ride.display.tile.${tile.name.lowercase()}"
                    setOnCheckedChangeListener { _, checked ->
                        if (binding || !readyToEdit || !sceneReady || saving) return@setOnCheckedChangeListener
                        val next = if (checked) {
                            (draft.tiles + tile).distinct()
                        } else {
                            draft.tiles.filterNot { it == tile }
                        }
                        draft = mobileNormalizeRideDisplayPreferences(draft.copy(tiles = next))
                        refreshUi()
                    }
                }
                row.addView(check, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                if (enabled) {
                    val up = smallOrderButton(ui, "↑", context.getString(R.string.ride_display_tile_move_up, label)) {
                        if (readyToEdit && sceneReady && !saving && activeIndex > 0) {
                            val mutable = draft.tiles.toMutableList()
                            mutable.removeAt(activeIndex)
                            mutable.add(activeIndex - 1, tile)
                            draft = draft.copy(tiles = mutable)
                            refreshUi()
                        }
                    }.apply {
                        isEnabled = interactive && activeIndex > 0
                        alpha = if (isEnabled) 1f else 0.35f
                    }
                    val down = smallOrderButton(ui, "↓", context.getString(R.string.ride_display_tile_move_down, label)) {
                        if (readyToEdit && sceneReady && !saving && activeIndex in 0 until draft.tiles.lastIndex) {
                            val mutable = draft.tiles.toMutableList()
                            mutable.removeAt(activeIndex)
                            mutable.add(activeIndex + 1, tile)
                            draft = draft.copy(tiles = mutable)
                            refreshUi()
                        }
                    }.apply {
                        isEnabled = interactive && activeIndex in 0 until draft.tiles.lastIndex
                        alpha = if (isEnabled) 1f else 0.35f
                    }
                    row.addView(up, LinearLayout.LayoutParams(ui.dp(38), ui.dp(38)).apply { marginEnd = ui.dp(6) })
                    row.addView(down, LinearLayout.LayoutParams(ui.dp(38), ui.dp(38)))
                }
                tilesContainer.addView(
                    row,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
            }
        }

        private fun seasonLabel(season: MobileHorizonSeasonDto): String = when (season) {
            MobileHorizonSeasonDto.SPRING -> context.getString(R.string.ride_season_spring)
            MobileHorizonSeasonDto.SUMMER -> context.getString(R.string.ride_season_summer)
            MobileHorizonSeasonDto.AUTUMN -> context.getString(R.string.ride_season_autumn)
            MobileHorizonSeasonDto.WINTER -> context.getString(R.string.ride_season_winter)
        }

        private fun skyLabel(sky: MobileHorizonSkyTimeDto): String = when (sky) {
            MobileHorizonSkyTimeDto.DAWN -> context.getString(R.string.ride_sky_dawn)
            MobileHorizonSkyTimeDto.SUNRISE -> context.getString(R.string.ride_sky_sunrise)
            MobileHorizonSkyTimeDto.MORNING -> context.getString(R.string.ride_sky_morning)
            MobileHorizonSkyTimeDto.NOON -> context.getString(R.string.ride_sky_noon)
            MobileHorizonSkyTimeDto.AFTERNOON -> context.getString(R.string.ride_sky_afternoon)
            MobileHorizonSkyTimeDto.SUNSET -> context.getString(R.string.ride_sky_sunset)
            MobileHorizonSkyTimeDto.DUSK -> context.getString(R.string.ride_sky_dusk)
            MobileHorizonSkyTimeDto.NIGHT -> context.getString(R.string.ride_sky_night)
        }

        private fun seasonAccent(season: MobileHorizonSeasonDto): Int = when (season) {
            MobileHorizonSeasonDto.SPRING -> 0xFFFFADCA.toInt()
            MobileHorizonSeasonDto.SUMMER -> HorizonChromeColors.PEACH
            MobileHorizonSeasonDto.AUTUMN -> 0xFFFFC066.toInt()
            MobileHorizonSeasonDto.WINTER -> 0xFFA4E4FF.toInt()
        }

        private fun skyAccent(sky: MobileHorizonSkyTimeDto): Int = when (sky) {
            MobileHorizonSkyTimeDto.DAWN -> 0xFFE69CA7.toInt()
            MobileHorizonSkyTimeDto.SUNRISE -> 0xFFFFAC66.toInt()
            MobileHorizonSkyTimeDto.MORNING -> 0xFFA9DEF1.toInt()
            MobileHorizonSkyTimeDto.NOON -> 0xFF7DD4F9.toInt()
            MobileHorizonSkyTimeDto.AFTERNOON -> 0xFFFFCD78.toInt()
            MobileHorizonSkyTimeDto.SUNSET -> 0xFFFF966E.toInt()
            MobileHorizonSkyTimeDto.DUSK -> 0xFFA2539C.toInt()
            MobileHorizonSkyTimeDto.NIGHT -> 0xFF3D7399.toInt()
        }

    }

    private fun smallOrderButton(ui: CutoutUi, label: String, accessibility: String, onClick: () -> Unit): Button =
        Button(ui.context).apply {
            text = label
            textSize = 15f
            isAllCaps = false
            includeFontPadding = false
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setTextColor(HorizonChromeColors.INK)
            background = HorizonScreenChrome.clickableBackground(ui.context, HorizonChromeColors.SECONDARY_BUTTON_FILL, 10f)
            contentDescription = accessibility
            minWidth = 0
            minimumWidth = 0
            minHeight = 0
            minimumHeight = 0
            setPadding(0, 0, 0, 0)
            elevation = 0f
            stateListAnimator = null
            setOnClickListener { onClick() }
        }

    const val DEFAULT_DEVICE_IDENTITY = "default"
}
