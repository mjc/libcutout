package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.graphics.Canvas
import android.graphics.Outline
import android.graphics.Typeface
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.CheckBox
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import android.widget.Spinner
import android.widget.ArrayAdapter
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileRideDisplayPreferencesDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileHorizonSeasonDto
import uniffi.cutout_mobile_ffi.MobileHorizonSkyTimeDto
import uniffi.cutout_mobile_ffi.MobileHorizonScenePreferencesDto
import uniffi.cutout_mobile_ffi.mobileAllRideTelemetryTiles
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileNormalizeRideDisplayPreferences

/**
 * Native dialog for configuring per-vehicle Ride cockpit face style,
 * alarm headroom threshold, session strip, and telemetry tile order.
 */
object RideDisplaySettingsDialog {
    fun show(
        context: Context,
        app: CutoutApplication,
        deviceIdentity: String,
        vehicleKind: MobileVehicleKindDto,
        initialPreferences: MobileRideDisplayPreferencesDto? = null,
        persistChanges: Boolean = true,
        onPreferencesSaved: (MobileRideDisplayPreferencesDto) -> Unit,
        onScenePreferencesSaved: (MobileHorizonScenePreferencesDto) -> Unit = {},
    ): AlertDialog {
        val session = DialogSession(
            context = context,
            app = app,
            normalizedIdentity = deviceIdentity.ifBlank { DEFAULT_DEVICE_IDENTITY },
            vehicleKind = vehicleKind,
            initialPreferences = initialPreferences,
            persistChanges = persistChanges,
            onPreferencesSaved = onPreferencesSaved,
            onScenePreferencesSaved = onScenePreferencesSaved,
        )
        return session.show()
    }

    private class FaceRowBinding(
        val container: LinearLayout,
        val titleView: TextView,
        val descriptionView: TextView,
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
        private val persistChanges: Boolean,
        private val onPreferencesSaved: (MobileRideDisplayPreferencesDto) -> Unit,
        private val onScenePreferencesSaved: (MobileHorizonScenePreferencesDto) -> Unit,
    ) {
        private val ui = CutoutUi(context)
        private var draft: MobileRideDisplayPreferencesDto =
            initialPreferences ?: mobileDefaultRideDisplayPreferences(vehicleKind)
        private var dismissed = false
        private var saving = false
        private var readyToEdit = initialPreferences != null
        private var loadFailed = false
        private var loadGeneration = 0
        private var binding = false
        private var sceneReady = false
        private var sceneDraft = MobileHorizonScenePreferencesDto(MobileHorizonSeasonDto.SUMMER, MobileHorizonSkyTimeDto.SUNSET)
        private var originalScenePreferences = sceneDraft
        private var previewSwatch: HorizonPreviewSwatch? = null
        private var previewSpeed: TextView? = null
        private lateinit var seasonPicker: Spinner
        private lateinit var skyPicker: Spinner

        private val root = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(14), ui.dp(20), ui.dp(14))
        }
        private val statusMessage = ui.text("", 13f, color = ui.highContrastCaution).apply {
            visibility = View.GONE
            setPadding(0, 0, 0, ui.dp(8))
        }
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
            root.addView(HorizonScreenChrome.buildHeader(context, context.getString(R.string.ride_display_settings), "${vehicleKind.name.replace('_', ' ').lowercase().replaceFirstChar { it.uppercase() }} · Horizon", HorizonHeaderStyle.DETAIL))
            val horizonPreview = FrameLayout(context).apply {
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 16f)
                clipToOutline = true
                outlineProvider = object : ViewOutlineProvider() {
                    override fun getOutline(view: View, outline: Outline) {
                        outline.setRoundRect(0, 0, view.width, view.height, ui.dp(16).toFloat())
                    }
                }
                previewSwatch = HorizonPreviewSwatch(context).also { addView(it, FrameLayout.LayoutParams(-1, -1)) }
                previewSpeed = ui.text("28.4 mph", 34f, true, HorizonChromeColors.INK).apply {
                    setShadowLayer(ui.dp(4).toFloat(), 0f, ui.dp(1).toFloat(), 0x990A0710.toInt())
                }.also { addView(it, FrameLayout.LayoutParams(-2, -2, Gravity.TOP or Gravity.START).apply {
                    leftMargin = ui.dp(14); topMargin = ui.dp(12)
                }) }
            }
            root.addView(horizonPreview, LinearLayout.LayoutParams(-1, ui.dp(155)).apply { bottomMargin = ui.dp(14) })
            root.addView(ui.text("Season", 13f, true, ui.muted))
            seasonPicker = scenePicker(MobileHorizonSeasonDto.entries.map { it.name.lowercase().replaceFirstChar(Char::uppercase) }) { index ->
                sceneDraft = MobileHorizonScenePreferencesDto(MobileHorizonSeasonDto.entries[index], sceneDraft.skyTime)
                previewSwatch?.setScene(sceneDraft.season, sceneDraft.skyTime)
                previewSpeed?.setTextColor(previewSwatch?.sceneInk() ?: HorizonChromeColors.INK)
            }.apply { tag = "ride.display.horizon.season"; contentDescription = "Season" }
            root.addView(seasonPicker, LinearLayout.LayoutParams(-1, ui.dp(48)))
            root.addView(ui.text("Sky", 13f, true, ui.muted))
            skyPicker = scenePicker(MobileHorizonSkyTimeDto.entries.map { it.name.lowercase().replaceFirstChar(Char::uppercase) }) { index ->
                sceneDraft = MobileHorizonScenePreferencesDto(sceneDraft.season, MobileHorizonSkyTimeDto.entries[index])
                previewSwatch?.setScene(sceneDraft.season, sceneDraft.skyTime)
                previewSpeed?.setTextColor(previewSwatch?.sceneInk() ?: HorizonChromeColors.INK)
            }.apply { tag = "ride.display.horizon.sky_time"; contentDescription = "Sky time" }
            root.addView(skyPicker, LinearLayout.LayoutParams(-1, ui.dp(48)))
            root.addView(statusMessage)

            root.addView(HorizonScreenChrome.buildSectionLabel(context, context.getString(R.string.ride_display_face_style)))
            root.addView(ui.space(6))
            MobileRideFaceStyleDto.entries.forEach { face ->
                val label = faceLabel(face)
                val description = faceDescription(face)
                val swatch = HorizonPreviewSwatch(context)
                val titleView = ui.text(label, 15f, true, ui.foreground)
                val descriptionView = ui.text(description, 12.5f, false, ui.muted).apply {
                    maxLines = 2
                }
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
                    setPadding(ui.dp(10), ui.dp(8), ui.dp(12), ui.dp(8))
                    minimumHeight = ui.dp(56)
                    tag = "ride.display.face.${face.name.lowercase()}"
                    contentDescription = "$label, $description"
                    isClickable = true
                    isFocusable = true
                    accessibilityDelegate = object : View.AccessibilityDelegate() {
                        override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                            super.onInitializeAccessibilityNodeInfo(host, info)
                            info.className = Button::class.java.name
                        }
                    }
                    setOnClickListener {
                        if (!readyToEdit || saving) return@setOnClickListener
                        draft = draft.copy(faceStyle = face)
                        refreshUi()
                    }
                    addView(swatch, LinearLayout.LayoutParams(ui.dp(52), ui.dp(40)).apply { marginEnd = ui.dp(12) })
                    addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                }
                faceRows[face] = FaceRowBinding(row, titleView, descriptionView)
                root.addView(
                    row,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        bottomMargin = ui.dp(6)
                    },
                )
            }

            root.addView(ui.space(8))
            val alarmHeader = ui.row()
            alarmHeader.addView(
                ui.text(ui.label("ride_display_alarm_headroom"), 14f, true, HorizonChromeColors.PEACH),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            alarmValueLabel = ui.text("", 15f, true, HorizonChromeColors.PEACH).also(alarmHeader::addView)
            root.addView(alarmHeader)
            alarmSeekBar = SeekBar(context).apply {
                max = 45
                tag = "ride.display.alarm_seekbar"
                contentDescription = context.getString(R.string.ride_display_alarm_headroom)
                progressTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
                thumbTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
                setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                    override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                        if (binding || !readyToEdit || saving) return
                        val pct = (progress + 5).coerceIn(5, 50)
                        draft = draft.copy(alarmHeadroomPermille = (pct * 10).toUShort())
                        alarmValueLabel.text = context.getString(R.string.ride_display_alarm_headroom_value, pct)
                    }
                    override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
                    override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
                })
            }
            root.addView(
                alarmSeekBar,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(4)
                    bottomMargin = ui.dp(8)
                },
            )

            sessionStripSwitch = Switch(context).apply {
                text = context.getString(R.string.ride_display_session_strip)
                textSize = 15f
                setTextColor(ui.foreground)
                minHeight = ui.dp(44)
                tag = "ride.display.session_strip"
                thumbTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
                trackTintList = android.content.res.ColorStateList(
                    arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
                    intArrayOf(HorizonChromeColors.PEACH, HorizonChromeColors.DIVIDER),
                )
                setOnCheckedChangeListener { _, checked ->
                    if (!binding && readyToEdit && !saving) {
                        draft = draft.copy(showSessionStrip = checked)
                    }
                }
            }
            root.addView(
                sessionStripSwitch,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            estimatedRangeSwitch = Switch(context).apply {
                text = context.getString(R.string.ride_display_estimated_range)
                textSize = 15f
                setTextColor(ui.foreground)
                minHeight = ui.dp(44)
                tag = "ride.display.estimated_range"
                thumbTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
                trackTintList = android.content.res.ColorStateList(
                    arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
                    intArrayOf(HorizonChromeColors.PEACH, HorizonChromeColors.DIVIDER),
                )
                setOnCheckedChangeListener { _, checked ->
                    if (!binding && readyToEdit && !saving) {
                        draft = draft.copy(showEstimatedRange = checked)
                    }
                }
            }
            root.addView(
                estimatedRangeSwitch,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            metricUnitsSwitch = Switch(context).apply {
                text = context.getString(R.string.ride_display_metric_units)
                textSize = 15f
                setTextColor(ui.foreground)
                minHeight = ui.dp(44)
                tag = "ride.display.metric_units"
                thumbTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
                trackTintList = android.content.res.ColorStateList(
                    arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
                    intArrayOf(HorizonChromeColors.PEACH, HorizonChromeColors.DIVIDER),
                )
                setOnCheckedChangeListener { _, checked ->
                    if (!binding && readyToEdit && !saving) {
                        draft = draft.copy(useMetricUnits = checked)
                        refreshPreviewSpeed()
                    }
                }
            }
            root.addView(
                metricUnitsSwitch,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            root.addView(HorizonScreenChrome.buildDivider(context))

            root.addView(ui.space(10))
            root.addView(ui.text(context.getString(R.string.ride_display_tiles), 14f, true, ui.muted))
            root.addView(ui.space(4))
            root.addView(
                tilesContainer,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )

            retryButton = ui.action(context.getString(R.string.garage_retry), false, ::startLoad).apply {
                tag = "ride.display.retry"
                visibility = View.GONE
            }
            root.addView(
                retryButton,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(8)
                },
            )

            root.addView(ui.space(12))
            resetButton = ui.action(context.getString(R.string.ride_display_reset_defaults), false, ::resetToDefaults).apply {
                tag = "ride.display.reset"
            }
            root.addView(
                resetButton,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }

        fun show(): AlertDialog {
            refreshUi()
            val scroll = ScrollView(context).apply { addView(root) }
            val dialog = AlertDialog.Builder(context)
                .setTitle(R.string.ride_display_settings)
                .setView(scroll)
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.ride_display_save, null)
                .create()

            dialog.setOnDismissListener { dismissed = true }
            dialog.setOnShowListener {
                dialog.window?.setBackgroundDrawable(ui.rounded(20, HorizonChromeColors.CANVAS, outlined = false))
                dialog.getButton(AlertDialog.BUTTON_NEGATIVE)?.setTextColor(HorizonChromeColors.MUTED_INK)
                val positive = dialog.getButton(AlertDialog.BUTTON_POSITIVE)
                positive?.setTextColor(HorizonChromeColors.PEACH)
                saveButton = positive
                positive.tag = "ride.display.save"
                positive.isEnabled = readyToEdit && !saving
                positive.setOnClickListener { save(dialog) }
            }
            dialog.show()

            if (initialPreferences == null) {
                startLoad()
            }
            startLoadScene()
            return dialog
        }

        private fun scenePicker(labels: List<String>, selected: (Int) -> Unit) = Spinner(context).apply {
            adapter = ArrayAdapter(context, android.R.layout.simple_spinner_dropdown_item, labels)
            setOnItemSelectedListener(object : android.widget.AdapterView.OnItemSelectedListener {
                override fun onNothingSelected(parent: android.widget.AdapterView<*>?) = Unit
                override fun onItemSelected(parent: android.widget.AdapterView<*>?, view: View?, position: Int, id: Long) {
                    if (!binding && position >= 0) selected(position)
                }
            })
        }

        private fun startLoadScene() {
            app.rides.withDatabase({ db -> db.horizonScenePreferences(normalizedIdentity) }) { result ->
                if (dismissed) return@withDatabase
                result.onSuccess { loaded ->
                    sceneDraft = loaded
                    originalScenePreferences = loaded
                    binding = true
                    seasonPicker.setSelection(loaded.season.ordinal)
                    skyPicker.setSelection(loaded.skyTime.ordinal)
                    binding = false
                    previewSwatch?.setScene(loaded.season, loaded.skyTime)
                    previewSpeed?.setTextColor(previewSwatch?.sceneInk() ?: HorizonChromeColors.INK)
                    sceneReady = true
                    refreshUi()
                }.onFailure {
                    sceneReady = true
                    refreshUi()
                }
            }
        }

        private fun resetToDefaults() {
            if (saving) return
            loadGeneration += 1
            readyToEdit = true
            loadFailed = false
            statusMessage.visibility = View.GONE
            draft = mobileDefaultRideDisplayPreferences(vehicleKind)
            refreshUi()
        }

        private fun startLoad() {
            loadGeneration += 1
            val currentGen = loadGeneration
            readyToEdit = false
            loadFailed = false
            statusMessage.visibility = View.GONE
            refreshUi()
            app.rides.withDatabase({ db ->
                db.rideDisplayPreferences(normalizedIdentity, vehicleKind)
            }) { result ->
                if (dismissed || currentGen != loadGeneration) return@withDatabase
                result.onSuccess { loaded ->
                    draft = loaded
                    readyToEdit = true
                    loadFailed = false
                    statusMessage.visibility = View.GONE
                    refreshUi()
                }.onFailure {
                    readyToEdit = false
                    loadFailed = true
                    statusMessage.text = context.getString(R.string.ride_display_load_failed)
                    statusMessage.visibility = View.VISIBLE
                    refreshUi()
                }
            }
        }

        private fun save(dialog: AlertDialog) {
            if (saving || !readyToEdit || !sceneReady) return
            saving = true
            statusMessage.visibility = View.GONE
            val toSave = mobileNormalizeRideDisplayPreferences(draft)
            if (!persistChanges) {
                saving = false
                onPreferencesSaved(toSave)
                onScenePreferencesSaved(sceneDraft)
                if (!dismissed) {
                    dialog.dismiss()
                }
                return
            }
            refreshUi()
            app.rides.withDatabase({ db ->
                db.saveRideDisplayPreferences(normalizedIdentity, toSave)
            }) { result ->
                result.onSuccess { saved ->
                    if (sceneDraft == originalScenePreferences) {
                        completeSave(dialog, saved, sceneDraft)
                    } else app.rides.withDatabase({ db -> db.saveHorizonScenePreferences(normalizedIdentity, sceneDraft) }) { sceneResult ->
                        sceneResult.onSuccess { sceneSaved -> completeSave(dialog, saved, sceneSaved) }
                            .onFailure { failSave() }
                    }
                }.onFailure {
                    failSave()
                }
            }
        }

        private fun completeSave(dialog: AlertDialog, saved: MobileRideDisplayPreferencesDto, sceneSaved: MobileHorizonScenePreferencesDto) {
            saving = false
            onPreferencesSaved(saved)
            onScenePreferencesSaved(sceneSaved)
            refreshUi()
            if (!dismissed) dialog.dismiss()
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
            faceRows.forEach { (face, row) ->
                val selected = face == draft.faceStyle
                row.container.isSelected = selected
                row.container.isEnabled = interactive
                row.container.alpha = if (interactive) 1f else 0.45f
                row.container.background = ui.rounded(12, if (selected) HorizonChromeColors.PEACH else HorizonChromeColors.INFO_CARD_FILL, !selected)
                val titleInk = if (selected) cockpitContrastInk(HorizonChromeColors.PEACH) else ui.foreground
                val detailInk = if (selected) cockpitColorWithAlpha(titleInk, 0.8f) else ui.muted
                row.titleView.setTextColor(titleInk)
                row.descriptionView.setTextColor(detailInk)
            }
            val alarmPct = ((draft.alarmHeadroomPermille.toInt() + 5) / 10).coerceIn(5, 50)
            alarmValueLabel.text = context.getString(R.string.ride_display_alarm_headroom_value, alarmPct)
            alarmSeekBar.progress = alarmPct - 5
            alarmSeekBar.isEnabled = interactive
            sessionStripSwitch.isChecked = draft.showSessionStrip
            sessionStripSwitch.isEnabled = interactive
            estimatedRangeSwitch.isChecked = draft.showEstimatedRange
            estimatedRangeSwitch.isEnabled = interactive
            metricUnitsSwitch.isChecked = draft.useMetricUnits
            metricUnitsSwitch.isEnabled = interactive
            refreshPreviewSpeed()
            seasonPicker.isEnabled = interactive
            skyPicker.isEnabled = interactive
            saveButton?.isEnabled = interactive
            resetButton.isEnabled = !saving && (readyToEdit || loadFailed)
            retryButton.visibility = if (loadFailed && !saving) View.VISIBLE else View.GONE
            rebuildTileRows()
            binding = false
        }

        private fun refreshPreviewSpeed() {
            val unit = RideMetricFormatting.rideSpeedUnit(context, draft.useMetricUnits)
            previewSpeed?.text = "${RideMetricFormatting.rideSpeed(12_700L, draft.useMetricUnits)} $unit"
        }

        private fun rebuildTileRows() {
            tilesContainer.removeAllViews()
            val allTiles = mobileAllRideTelemetryTiles()
            val orderedTiles = draft.tiles + allTiles.filterNot { it in draft.tiles }
            orderedTiles.forEach { tile ->
                val enabled = tile in draft.tiles
                val activeIndex = draft.tiles.indexOf(tile)
                val label = cockpitTileLabel(context, ui, tile)
                val row = ui.row().apply {
                    setPadding(0, ui.dp(4), 0, ui.dp(4))
                }
                val check = CheckBox(context).apply {
                    text = label
                    textSize = 15f
                    setTextColor(ui.foreground)
                    isChecked = enabled
                    isEnabled = readyToEdit && !saving
                    tag = "ride.display.tile.${tile.name.lowercase()}"
                    setOnCheckedChangeListener { _, checked ->
                        if (binding || !readyToEdit || saving) return@setOnCheckedChangeListener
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
                        if (readyToEdit && !saving && activeIndex > 0) {
                            val mutable = draft.tiles.toMutableList()
                            mutable.removeAt(activeIndex)
                            mutable.add(activeIndex - 1, tile)
                            draft = draft.copy(tiles = mutable)
                            refreshUi()
                        }
                    }.apply {
                        isEnabled = readyToEdit && !saving && activeIndex > 0
                        alpha = if (isEnabled) 1f else 0.35f
                    }
                    val down = smallOrderButton(ui, "↓", context.getString(R.string.ride_display_tile_move_down, label)) {
                        if (readyToEdit && !saving && activeIndex in 0 until draft.tiles.lastIndex) {
                            val mutable = draft.tiles.toMutableList()
                            mutable.removeAt(activeIndex)
                            mutable.add(activeIndex + 1, tile)
                            draft = draft.copy(tiles = mutable)
                            refreshUi()
                        }
                    }.apply {
                        isEnabled = readyToEdit && !saving && activeIndex in 0 until draft.tiles.lastIndex
                        alpha = if (isEnabled) 1f else 0.35f
                    }
                    row.addView(up, LinearLayout.LayoutParams(ui.dp(40), ui.dp(40)).apply { marginEnd = ui.dp(4) })
                    row.addView(down, LinearLayout.LayoutParams(ui.dp(40), ui.dp(40)))
                }
                tilesContainer.addView(
                    row,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
            }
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
            setTextColor(ui.foreground)
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 12f)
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
