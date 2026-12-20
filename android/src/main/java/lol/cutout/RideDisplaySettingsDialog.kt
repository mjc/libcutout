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
import android.widget.ImageView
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
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.mobileAllRideTelemetryTiles
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileHorizonRideMode
import uniffi.cutout_mobile_ffi.mobileNormalizeRideDisplayPreferences

/**
 * Native dialog for configuring per-vehicle Ride cockpit face style,
 * Horizon scene, alarm headroom threshold, session strip, and telemetry tile order.
 */
object RideDisplaySettingsDialog {
    fun show(
        context: Context,
        app: CutoutApplication,
        deviceIdentity: String,
        vehicleKind: MobileVehicleKindDto,
        initialPreferences: MobileRideDisplayPreferencesDto? = null,
        originalPreferences: MobileRideDisplayPreferencesDto? = null,
        initialScenePreferences: MobileHorizonScenePreferencesDto? = null,
        originalScenePreferences: MobileHorizonScenePreferencesDto? = null,
        persistChanges: Boolean = true,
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
            initialPreferences = initialPreferences,
            initialOriginalPreferences = originalPreferences,
            initialScenePreferences = initialScenePreferences,
            initialOriginalScenePreferences = originalScenePreferences,
            persistChanges = persistChanges,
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

    private class FaceRowBinding(
        val container: LinearLayout,
        val titleView: TextView,
        val descriptionView: TextView,
        val checkView: ImageView,
    )

    private class ChipBinding(
        val container: LinearLayout,
        val labelView: TextView,
    )

    private class HorizonPreviewSwatch(context: Context) : View(context) {
        private val backdrop = HorizonBackdropDrawable()
        private val cornerPx = 16f * context.resources.displayMetrics.density

        init {
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            clipToOutline = true
            outlineProvider = object : ViewOutlineProvider() {
                override fun getOutline(view: View, outline: Outline) {
                    outline.setRoundRect(0, 0, view.width, view.height, cornerPx)
                }
            }
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            backdrop.setBounds(0, 0, width, height)
            backdrop.draw(canvas)
        }

        override fun onDetachedFromWindow() {
            backdrop.release()
            super.onDetachedFromWindow()
        }

        fun setScene(season: MobileHorizonSeasonDto, skyTime: MobileHorizonSkyTimeDto) {
            backdrop.setScene(season, skyTime)
            invalidate()
        }

        fun sceneInk(): Int = backdrop.sceneInk()
    }

    private class DialogSession(
        private val context: Context,
        private val app: CutoutApplication,
        private val normalizedIdentity: String,
        private val vehicleKind: MobileVehicleKindDto,
        private val initialPreferences: MobileRideDisplayPreferencesDto?,
        initialOriginalPreferences: MobileRideDisplayPreferencesDto?,
        private val initialScenePreferences: MobileHorizonScenePreferencesDto?,
        initialOriginalScenePreferences: MobileHorizonScenePreferencesDto?,
        private val persistChanges: Boolean,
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
        private var previewSwatch: HorizonPreviewSwatch? = null
        private val facePreviewSwatches = mutableListOf<HorizonPreviewSwatch>()
        private var previewSpeed: TextView? = null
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
        private val faceRows = linkedMapOf<MobileRideFaceStyleDto, FaceRowBinding>()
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
            val vehicleSubtitle = "${vehicleLabel(vehicleKind)} · Horizon"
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

            val horizonPreview = FrameLayout(context).apply {
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 16f)
                clipToOutline = true
                outlineProvider = object : ViewOutlineProvider() {
                    override fun getOutline(view: View, outline: Outline) {
                        outline.setRoundRect(0, 0, view.width, view.height, ui.dp(16).toFloat())
                    }
                }
                previewSwatch = HorizonPreviewSwatch(context).also { addView(it, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)) }
                previewSpeed = ui.text(
                    "${RideMetricFormatting.rideSpeed(12_700L, draft.useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, draft.useMetricUnits)}",
                    34f,
                    true,
                    HorizonChromeColors.INK,
                ).apply {
                    setShadowLayer(ui.dp(4).toFloat(), 0f, ui.dp(1).toFloat(), 0x990A0710.toInt())
                }.also {
                    addView(it, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.START).apply {
                        leftMargin = ui.dp(14)
                        topMargin = ui.dp(12)
                    })
                }
            }
            body.addView(horizonPreview, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(152)).apply { bottomMargin = ui.dp(8) })

            body.addView(statusMessage, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(8) })

            body.addView(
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
            body.addView(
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

            body.addView(HorizonScreenChrome.buildSectionLabel(context, context.getString(R.string.ride_display_face_style)))
            MobileRideFaceStyleDto.entries.forEach { face ->
                val label = faceLabel(face)
                val description = faceDescription(face)
                val swatch = HorizonPreviewSwatch(context).also { facePreviewSwatches += it }
                val titleView = ui.text(label, 15.5f, true, HorizonChromeColors.INK)
                val descriptionView = ui.text(description, 12.5f, false, HorizonChromeColors.MUTED_INK).apply {
                    maxLines = 2
                }
                val checkView = ui.icon(CutoutSymbol.CHECK, HorizonChromeColors.PEACH, 20)
                val textCol = ui.column().apply {
                    addView(titleView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                    addView(
                        descriptionView,
                        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            topMargin = ui.dp(2)
                        },
                    )
                }
                val row = ui.row().apply {
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(0, ui.dp(10), 0, ui.dp(10))
                    minimumHeight = ui.dp(58)
                    setBackgroundColor(HorizonChromeColors.CANVAS)
                    HorizonScreenChrome.applyBottomHairline(this)
                    tag = "ride.display.face.${face.name.lowercase()}"
                    contentDescription = "$label, $description"
                    isClickable = true
                    isFocusable = true
                    accessibilityDelegate = HorizonScreenChrome.buttonRoleDelegate
                    setOnClickListener {
                        if (!readyToEdit || saving) return@setOnClickListener
                        draft = draft.copy(faceStyle = face)
                        refreshUi()
                    }
                    addView(swatch, LinearLayout.LayoutParams(ui.dp(52), ui.dp(38)).apply { marginEnd = ui.dp(12) })
                    addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    addView(checkView, LinearLayout.LayoutParams(ui.dp(20), ui.dp(20)).apply { marginStart = ui.dp(10) })
                }
                faceRows[face] = FaceRowBinding(row, titleView, descriptionView, checkView)
                body.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }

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
            val isBalanceVehicle = mobileHorizonRideMode(vehicleKind) == MobileHorizonRideModeDto.BALANCE
            alarmSection.visibility = if (isBalanceVehicle) View.VISIBLE else View.GONE
            body.addView(alarmSection, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            if (mobileHorizonRideMode(vehicleKind) == MobileHorizonRideModeDto.DRIVE) {
                body.addView(
                    HorizonScreenChrome.buildInfoBox(
                        context,
                        "Power flow shows when you draw power, coast or regenerate.",
                    ).apply { tag = "ride.display.drive_note" },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(12)
                        bottomMargin = ui.dp(6)
                    },
                )
            }

            sessionStripSwitch = horizonToggle(
                context.getString(R.string.ride_display_session_strip),
                "ride.display.session_strip",
            ) { checked ->
                if (!binding && readyToEdit && !saving) {
                    draft = draft.copy(showSessionStrip = checked)
                }
            }
            body.addView(sessionStripSwitch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            estimatedRangeSwitch = horizonToggle(
                context.getString(R.string.ride_display_estimated_range),
                "ride.display.estimated_range",
            ) { checked ->
                if (!binding && readyToEdit && !saving) {
                    draft = draft.copy(showEstimatedRange = checked)
                }
            }
            body.addView(estimatedRangeSwitch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            metricUnitsSwitch = horizonToggle(
                context.getString(R.string.ride_display_metric_units),
                "ride.display.metric_units",
            ) { checked ->
                if (!binding && readyToEdit && !saving) {
                    draft = draft.copy(useMetricUnits = checked)
                    refreshPreviewSpeed()
                }
            }
            body.addView(metricUnitsSwitch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            body.addView(HorizonScreenChrome.buildSectionLabel(context, context.getString(R.string.ride_display_tiles)))
            body.addView(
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
            body.addView(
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
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.ride_display_preview_ride, null)
                .create()
            activeDialog = dialog

            dialog.setOnDismissListener { dismissed = true }
            dialog.setOnShowListener {
                HorizonScreenChrome.styleDialog(context, dialog, hideTitlePanel = true)
                val negative = dialog.getButton(AlertDialog.BUTTON_NEGATIVE)
                val positive = dialog.getButton(AlertDialog.BUTTON_POSITIVE)
                previewButton = positive
                (positive?.parent as? View)?.setBackgroundColor(HorizonChromeColors.CANVAS)
                ((positive?.parent as? View)?.parent as? View)?.setBackgroundColor(HorizonChromeColors.CANVAS)
                negative?.apply {
                    isAllCaps = false
                    typeface = Typeface.create("sans-serif", Typeface.BOLD)
                    setTextColor(HorizonChromeColors.INK)
                    background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.SECONDARY_BUTTON_FILL, 12f)
                    setPadding(ui.dp(16), ui.dp(10), ui.dp(16), ui.dp(10))
                    (layoutParams as? ViewGroup.MarginLayoutParams)?.marginEnd = ui.dp(8)
                }
                positive?.apply {
                    isAllCaps = false
                    typeface = Typeface.create("sans-serif", Typeface.BOLD)
                    setTextColor(HorizonChromeColors.BANNER_INK)
                    background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.PEACH, 12f)
                    setPadding(ui.dp(20), ui.dp(10), ui.dp(20), ui.dp(10))
                    tag = "ride.display.preview"
                    isEnabled = RideDisplaySettingsDialog.rideDisplaySettingsActionEnabled(
                        hasPreviewHandler = onPreviewRide != null,
                        readyToEdit = readyToEdit,
                        sceneReady = sceneReady,
                        saving = saving,
                        originalPreferencesKnown = originalPreferencesKnown,
                    )
                    setOnClickListener { preview(dialog) }
                }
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
            val preview = onPreviewRide
            if (preview == null) {
                save(dialog)
                return
            }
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
            faceRows.forEach { (face, row) ->
                val selected = face == draft.faceStyle
                row.container.isSelected = selected
                row.container.isEnabled = interactive
                row.container.alpha = if (interactive) 1f else 0.45f
                row.container.background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, 0f, 0x22FFF5E8)
                row.titleView.setTextColor(if (selected) HorizonChromeColors.PEACH else HorizonChromeColors.INK)
                row.descriptionView.setTextColor(HorizonChromeColors.MUTED_INK)
                row.checkView.visibility = if (selected) View.VISIBLE else View.INVISIBLE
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
            saveButton?.isEnabled = interactive
            saveButton?.alpha = if (interactive) 1f else 0.45f
            resetButton.isEnabled = !saving && (readyToEdit || loadFailed)
            retryButton.visibility = if (loadFailed && !saving) View.VISIBLE else View.GONE
            rebuildTileRows()
            binding = false
        }

        private fun alarmIndicatorLabel(pct: Int): String =
            "${context.getString(R.string.ride_display_alarm_headroom)} · ${context.getString(R.string.ride_display_alarm_headroom_value, pct)}"

        private fun refreshPreviewScene() {
            val season = sceneDraft.season
            val sky = sceneDraft.skyTime
            previewSwatch?.setScene(season, sky)
            previewSpeed?.setTextColor(previewSwatch?.sceneInk() ?: HorizonChromeColors.INK)
            facePreviewSwatches.forEach { it.setScene(season, sky) }
        }

        private fun refreshPreviewSpeed() {
            val unit = RideMetricFormatting.rideSpeedUnit(context, draft.useMetricUnits)
            previewSpeed?.text = "${RideMetricFormatting.rideSpeed(12_700L, draft.useMetricUnits)} $unit"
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

        private fun faceLabel(face: MobileRideFaceStyleDto): String = when (face) {
            MobileRideFaceStyleDto.HORIZON -> context.getString(R.string.ride_face_horizon)
        }

        private fun faceDescription(face: MobileRideFaceStyleDto): String = when (face) {
            MobileRideFaceStyleDto.HORIZON -> context.getString(R.string.ride_face_horizon_description)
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
