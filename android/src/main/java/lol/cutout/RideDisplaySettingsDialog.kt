package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.graphics.Typeface
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileRideDisplayPreferencesDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileRidePaletteDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.mobileAllRideTelemetryTiles
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileNormalizeRideDisplayPreferences

/**
 * Native dialog for configuring per-vehicle Ride cockpit face style, palette,
 * alarm headroom threshold, session strip, envelope ribbon, and telemetry tile order.
 */
object RideDisplaySettingsDialog {
    fun show(
        context: Context,
        app: CutoutApplication,
        deviceIdentity: String,
        vehicleKind: MobileVehicleKindDto,
        initialPreferences: MobileRideDisplayPreferencesDto? = null,
        onPreferencesSaved: (MobileRideDisplayPreferencesDto) -> Unit,
    ): AlertDialog {
        val ui = CutoutUi(context)
        val normalizedIdentity = deviceIdentity.ifBlank { DEFAULT_DEVICE_IDENTITY }
        var draft = initialPreferences ?: mobileDefaultRideDisplayPreferences(vehicleKind)
        var dismissed = false
        var saving = false
        var userEdited = false

        val root = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(14), ui.dp(20), ui.dp(14))
        }
        val statusMessage = ui.text("", 13f, color = ui.orange).apply {
            visibility = View.GONE
            setPadding(0, 0, 0, ui.dp(8))
        }
        root.addView(statusMessage)

        val faceButtons = linkedMapOf<MobileRideFaceStyleDto, Button>()
        val paletteButtons = linkedMapOf<MobileRidePaletteDto, Button>()
        var alarmValueLabel: TextView? = null
        var alarmSeekBar: SeekBar? = null
        var sessionStripSwitch: Switch? = null
        var envelopeRibbonSwitch: Switch? = null
        val tilesContainer = ui.column()
        var binding = false

        fun faceLabel(face: MobileRideFaceStyleDto): String = when (face) {
            MobileRideFaceStyleDto.FUSED -> context.getString(R.string.ride_face_fused)
            MobileRideFaceStyleDto.TRAIL_MAP -> context.getString(R.string.ride_face_trail_map)
            MobileRideFaceStyleDto.ENVELOPE_RIBBON -> context.getString(R.string.ride_face_envelope_ribbon)
            MobileRideFaceStyleDto.ROAD_SIGN -> context.getString(R.string.ride_face_road_sign)
            MobileRideFaceStyleDto.MECHANICAL_COUNTER -> context.getString(R.string.ride_face_mechanical_counter)
        }

        fun paletteLabel(palette: MobileRidePaletteDto): String = when (palette) {
            MobileRidePaletteDto.TRAIL_PINE -> context.getString(R.string.ride_palette_trail_pine)
            MobileRidePaletteDto.GRAPHITE_SIGNAL -> context.getString(R.string.ride_palette_graphite_signal)
            MobileRidePaletteDto.SYSTEM_ADAPTIVE -> context.getString(R.string.ride_palette_system_adaptive)
        }

        lateinit var refreshUi: () -> Unit

        fun rebuildTileRows() {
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
                    tag = "ride.display.tile.${tile.name.lowercase()}"
                    setOnCheckedChangeListener { _, checked ->
                        if (binding) return@setOnCheckedChangeListener
                        userEdited = true
                        val next = if (checked) {
                            (draft.tiles + tile).distinct()
                        } else {
                            draft.tiles.filterNot { it == tile }
                        }
                        draft = mobileNormalizeRideDisplayPreferences(draft.copy(tiles = next))
                        refreshUi()
                    }
                }
                row.addView(check, LinearLayout.LayoutParams(0, -2, 1f))
                if (enabled) {
                    val up = smallOrderButton(ui, "↑", context.getString(R.string.ride_display_tile_move_up, label)) {
                        if (activeIndex > 0) {
                            userEdited = true
                            val mutable = draft.tiles.toMutableList()
                            mutable.removeAt(activeIndex)
                            mutable.add(activeIndex - 1, tile)
                            draft = draft.copy(tiles = mutable)
                            refreshUi()
                        }
                    }.apply {
                        isEnabled = activeIndex > 0
                        alpha = if (isEnabled) 1f else 0.35f
                    }
                    val down = smallOrderButton(ui, "↓", context.getString(R.string.ride_display_tile_move_down, label)) {
                        if (activeIndex in 0 until draft.tiles.lastIndex) {
                            userEdited = true
                            val mutable = draft.tiles.toMutableList()
                            mutable.removeAt(activeIndex)
                            mutable.add(activeIndex + 1, tile)
                            draft = draft.copy(tiles = mutable)
                            refreshUi()
                        }
                    }.apply {
                        isEnabled = activeIndex in 0 until draft.tiles.lastIndex
                        alpha = if (isEnabled) 1f else 0.35f
                    }
                    row.addView(up, LinearLayout.LayoutParams(ui.dp(40), ui.dp(40)).apply { marginEnd = ui.dp(4) })
                    row.addView(down, LinearLayout.LayoutParams(ui.dp(40), ui.dp(40)))
                }
                tilesContainer.addView(row, LinearLayout.LayoutParams(-1, -2))
            }
        }

        refreshUi = {
            binding = true
            faceButtons.forEach { (face, button) ->
                val selected = face == draft.faceStyle
                button.isSelected = selected
                button.background = ui.rounded(12, if (selected) ui.brand else ui.card, !selected)
                button.setTextColor(if (selected) cockpitContrastInk(ui.brand) else ui.foreground)
            }
            paletteButtons.forEach { (palette, button) ->
                val selected = palette == draft.palette
                button.isSelected = selected
                button.background = ui.rounded(12, if (selected) ui.brand else ui.card, !selected)
                button.setTextColor(if (selected) cockpitContrastInk(ui.brand) else ui.foreground)
            }
            val alarmPct = ((draft.alarmHeadroomPermille.toInt() + 5) / 10).coerceIn(5, 50)
            alarmValueLabel?.text = context.getString(R.string.ride_display_alarm_headroom_value, alarmPct)
            alarmSeekBar?.progress = alarmPct - 5
            sessionStripSwitch?.isChecked = draft.showSessionStrip
            envelopeRibbonSwitch?.isChecked = draft.showEnvelopeRibbon
            envelopeRibbonSwitch?.isEnabled = draft.faceStyle == MobileRideFaceStyleDto.FUSED
            envelopeRibbonSwitch?.alpha = if (draft.faceStyle == MobileRideFaceStyleDto.FUSED) 1f else 0.45f
            rebuildTileRows()
            binding = false
        }

        // Face style section
        root.addView(ui.text(context.getString(R.string.ride_display_face_style), 14f, true, ui.muted))
        root.addView(ui.space(6))
        MobileRideFaceStyleDto.entries.forEach { face ->
            val btn = ui.action(faceLabel(face), false) {
                userEdited = true
                draft = draft.copy(faceStyle = face)
                refreshUi()
            }.apply {
                tag = "ride.display.face.${face.name.lowercase()}"
                textSize = 14f
                minHeight = ui.dp(42)
                minimumHeight = ui.dp(42)
            }
            faceButtons[face] = btn
            root.addView(btn, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(6) })
        }

        root.addView(ui.space(8))
        root.addView(ui.text(context.getString(R.string.ride_display_palette), 14f, true, ui.muted))
        root.addView(ui.space(6))
        MobileRidePaletteDto.entries.forEach { palette ->
            val btn = ui.action(paletteLabel(palette), false) {
                userEdited = true
                draft = draft.copy(palette = palette)
                refreshUi()
            }.apply {
                tag = "ride.display.palette.${palette.name.lowercase()}"
                textSize = 14f
                minHeight = ui.dp(42)
                minimumHeight = ui.dp(42)
            }
            paletteButtons[palette] = btn
            root.addView(btn, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(6) })
        }

        root.addView(ui.space(8))
        val alarmHeader = ui.row()
        alarmHeader.addView(
            ui.text(context.getString(R.string.ride_display_alarm_headroom), 14f, true, ui.muted),
            LinearLayout.LayoutParams(0, -2, 1f),
        )
        alarmValueLabel = ui.text("", 15f, true).also {
            alarmHeader.addView(it)
        }
        root.addView(alarmHeader)
        alarmSeekBar = SeekBar(context).apply {
            max = 45
            tag = "ride.display.alarm_seekbar"
            contentDescription = context.getString(R.string.ride_display_alarm_headroom)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                    if (binding) return
                    userEdited = true
                    val pct = (progress + 5).coerceIn(5, 50)
                    draft = draft.copy(alarmHeadroomPermille = (pct * 10).toUShort())
                    alarmValueLabel?.text = context.getString(R.string.ride_display_alarm_headroom_value, pct)
                }
                override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
                override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
            })
        }.also {
            root.addView(it, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(4); bottomMargin = ui.dp(8) })
        }

        sessionStripSwitch = Switch(context).apply {
            text = context.getString(R.string.ride_display_session_strip)
            textSize = 15f
            setTextColor(ui.foreground)
            minHeight = ui.dp(44)
            tag = "ride.display.session_strip"
            setOnCheckedChangeListener { _, checked ->
                if (!binding) {
                    userEdited = true
                    draft = draft.copy(showSessionStrip = checked)
                }
            }
        }.also { root.addView(it, LinearLayout.LayoutParams(-1, -2)) }

        envelopeRibbonSwitch = Switch(context).apply {
            text = context.getString(R.string.ride_display_envelope_ribbon)
            textSize = 15f
            setTextColor(ui.foreground)
            minHeight = ui.dp(44)
            tag = "ride.display.envelope_ribbon"
            setOnCheckedChangeListener { _, checked ->
                if (!binding) {
                    userEdited = true
                    draft = draft.copy(showEnvelopeRibbon = checked)
                }
            }
        }.also { root.addView(it, LinearLayout.LayoutParams(-1, -2)) }

        root.addView(ui.space(10))
        root.addView(ui.text(context.getString(R.string.ride_display_tiles), 14f, true, ui.muted))
        root.addView(ui.space(4))
        root.addView(tilesContainer, LinearLayout.LayoutParams(-1, -2))

        root.addView(ui.space(12))
        val resetButton = ui.action(context.getString(R.string.ride_display_reset_defaults), false) {
            userEdited = true
            draft = mobileDefaultRideDisplayPreferences(vehicleKind)
            refreshUi()
        }.apply {
            tag = "ride.display.reset"
        }
        root.addView(resetButton, LinearLayout.LayoutParams(-1, -2))

        refreshUi()

        val scroll = ScrollView(context).apply {
            addView(root)
        }

        val dialog = AlertDialog.Builder(context)
            .setTitle(R.string.ride_display_settings)
            .setView(scroll)
            .setNegativeButton(R.string.cancel, null)
            .setPositiveButton(R.string.ride_display_save, null)
            .create()

        dialog.setOnDismissListener { dismissed = true }
        dialog.setOnShowListener {
            val saveButton = dialog.getButton(AlertDialog.BUTTON_POSITIVE)
            saveButton.tag = "ride.display.save"
            saveButton.setOnClickListener {
                if (saving) return@setOnClickListener
                saving = true
                saveButton.isEnabled = false
                statusMessage.visibility = View.GONE
                val toSave = mobileNormalizeRideDisplayPreferences(draft)
                app.rides.withDatabase({ db ->
                    db.saveRideDisplayPreferences(normalizedIdentity, toSave)
                }) { result ->
                    if (dismissed) return@withDatabase
                    saving = false
                    saveButton.isEnabled = true
                    result.onSuccess { saved ->
                        onPreferencesSaved(saved)
                        dialog.dismiss()
                    }.onFailure {
                        statusMessage.text = context.getString(R.string.ride_display_save_failed)
                        statusMessage.visibility = View.VISIBLE
                    }
                }
            }
        }
        dialog.show()

        if (initialPreferences == null) {
            app.rides.withDatabase({ db ->
                db.rideDisplayPreferences(normalizedIdentity, vehicleKind)
            }) { result ->
                if (dismissed || userEdited) return@withDatabase
                result.onSuccess { loaded ->
                    draft = loaded
                    refreshUi()
                }.onFailure {
                    statusMessage.text = context.getString(R.string.ride_display_load_failed)
                    statusMessage.visibility = View.VISIBLE
                }
            }
        }
        return dialog
    }

    private fun smallOrderButton(ui: CutoutUi, label: String, accessibility: String, onClick: () -> Unit): Button =
        Button(ui.context).apply {
            text = label
            textSize = 15f
            isAllCaps = false
            includeFontPadding = false
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setTextColor(ui.foreground)
            background = ui.rounded(10, ui.card, true)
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
