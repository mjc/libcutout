package lol.cutout

import android.content.Context
import android.text.InputType
import android.view.View
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileBatteryDraftDto
import uniffi.cutout_mobile_ffi.MobileBatterySetupException
import uniffi.cutout_mobile_ffi.MobileBatterySetupDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import java.util.Locale

/** Device-local battery capacity editor. All validation and persistence belongs to Rust. */
class BatterySetupPanel(
    context: Context,
    private val save: (MobileConnectionAttemptTokenDto, MobileBatteryDraftDto, (Result<MobileBatterySetupDto>) -> Unit) -> Unit,
    private val reset: (MobileConnectionAttemptTokenDto, ULong, (Result<MobileBatterySetupDto>) -> Unit) -> Unit,
    private val onClose: () -> Unit,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private var token: MobileConnectionAttemptTokenDto? = null
    private var setup: MobileBatterySetupDto? = null
    private var selectedVariant: String? = null
    private var busy = false
    private var errorText: String? = null
    private var confirmConflict = false
    private var inputMode = "variant"

    private val wattHours = edit("watt-hours")
    private val ampHours = edit("amp-hours")
    private val nominalVolts = edit("nominal-volts")
    private val conflictCheck = CheckBox(context).apply {
        tag = "battery.setup.confirm-conflict"
        text = label("battery.setup.conflict.confirm", "I confirmed the installed battery")
        setTextColor(ui.foreground)
        setOnCheckedChangeListener { _, checked -> confirmConflict = checked }
    }
    private val status = ui.text("", 14f, color = ui.red).apply {
        tag = "battery.setup.status"
        visibility = View.GONE
    }
    private val saveButton = HorizonScreenChrome.buildPrimaryButton(
        context, label("battery.setup.save", "Save battery capacity"), "battery.setup.save",
    ) { submit() }
    private val resetButton = HorizonScreenChrome.buildSecondaryButton(
        context, label("battery.setup.reset", "Use automatic capacity"), "battery.setup.reset",
    ) { resetToAutomatic() }
    private val cancelButton = HorizonScreenChrome.buildSecondaryButton(
        context, context.getString(R.string.cancel), "battery.setup.cancel",
    ) { onClose() }
    private val values = ui.column().apply { tag = "battery.setup.values" }
    private val variants = ui.column().apply { tag = "battery.setup.variants" }
    private val seriesValue = ui.text("", 15f, color = ui.muted).apply { tag = "battery.setup.series-value" }
    private val modeButtons = linkedMapOf<String, View>()

    init {
        orientation = VERTICAL
        tag = "battery.setup.editor"
        addView(ui.action("‹ ${context.getString(R.string.back)}") { onClose() }.apply {
            tag = "battery.setup.back"
            contentDescription = context.getString(R.string.back)
        })
        addView(HorizonScreenChrome.buildHeader(context, label("battery.setup.title", "Battery capacity"), "", HorizonHeaderStyle.DETAIL))
        addView(ui.text(label("battery.setup.current", "Current battery"), 18f, true))
        addView(ui.text(label("battery.setup.source", "Battery source"), 14f, color = ui.muted))
        addView(values)
        addView(ui.space(8))
        addView(HorizonScreenChrome.buildSecondaryButton(context, label("battery.setup.edit", "Edit capacity"), "battery.setup.edit") {
            inputMode = if (setup?.candidates?.isNotEmpty() == true) "variant" else "wh"
            if (inputMode == "wh") setup?.savedWh?.let { wattHours.setText(it.toString()) }
            render()
        })
        addView(ui.space(14))
        addView(ui.text(label("battery.setup.capacity", "Battery capacity"), 18f, true))
        addView(ui.space(10))
        addModeButton("variant", label("battery.setup.mode.variant", "Pack variant"))
        addModeButton("wh", label("battery.setup.mode.wh", "Enter Wh"))
        addModeButton("ah_voltage", label("battery.setup.mode.ah_voltage", "Enter Ah and voltage"))
        addView(ui.space(8))
        addField(label("battery.setup.watt_hours", "Capacity (Wh)"), wattHours)
        addField(label("battery.setup.amp_hours", "Capacity (Ah)"), ampHours)
        addField(label("battery.setup.nominal_voltage", "Nominal voltage (V)"), nominalVolts)
        addView(ui.text(label("battery.setup.custom_hint", "Use the installed battery label when available."), 13f, color = ui.muted))
        addView(ui.text(label("battery.setup.nominal_voltage.help", "Enter pack nominal voltage, not full-charge voltage."), 13f, color = ui.muted))
        addView(ui.space(16))
        addView(ui.space(14))
        addView(ui.text(label("battery.setup.series", "BMS-reported series cells"), 15f, true))
        addView(seriesValue)
        addView(ui.space(14))
        addView(ui.text(label("battery.setup.variants", "Pack configuration"), 15f, true))
        addView(variants)
        addView(conflictCheck)
        addView(status)
        addView(ui.space(14))
        addView(saveButton, LayoutParams(-1, -2))
        addView(ui.space(8))
        addView(resetButton, LayoutParams(-1, -2))
        addView(ui.space(8))
        addView(cancelButton, LayoutParams(-1, -2))
    }

    fun bind(nextToken: MobileConnectionAttemptTokenDto?, nextSetup: MobileBatterySetupDto?) {
        if (token != nextToken) {
            token = nextToken
            setup = null
            selectedVariant = null
            busy = false
            errorText = null
            clearInputs()
        }
        val changed = setup != nextSetup
        setup = nextSetup
        if (changed) {
            if (selectedVariant == null) selectedVariant = nextSetup?.selectedVariantId
            if (inputMode == "variant" && nextSetup?.candidates.isNullOrEmpty()) inputMode = "wh"
            render()
        }
    }

    private fun render() {
        val current = setup
        val available = token != null && current != null && current.canEdit && !busy
        saveButton.isEnabled = available && (inputMode != "variant" || selectedVariant != null)
        resetButton.isEnabled = available && current?.savedWh != null
        wattHours.isEnabled = available
        ampHours.isEnabled = available
        nominalVolts.isEnabled = available
        conflictCheck.visibility = if (current?.needsReview == true) View.VISIBLE else View.GONE
        conflictCheck.isEnabled = available
        seriesValue.text = current?.seriesCells?.let { "${it}S" }
            ?: label("battery.setup.unavailable", "Not available")
        wattHours.visibility = if (inputMode == "wh") View.VISIBLE else View.GONE
        ampHours.visibility = if (inputMode == "ah_voltage") View.VISIBLE else View.GONE
        nominalVolts.visibility = if (inputMode == "ah_voltage") View.VISIBLE else View.GONE
        variants.visibility = if (inputMode == "variant") View.VISIBLE else View.GONE
        modeButtons.forEach { (mode, button) ->
            button.isSelected = mode == inputMode
            button.alpha = if (mode == inputMode) 1f else 0.72f
            button.isEnabled = available
        }
        saveButton.text = label(
            if (current?.savedWh != null) "battery.setup.replace" else "battery.setup.save",
            if (current?.savedWh != null) "Replace capacity" else "Save capacity",
        )

        values.removeAllViews()
        val sourceLabel = when (current?.source?.name?.lowercase(Locale.ROOT)) {
            "stock" -> label("battery.setup.source.stock", "Stock specification")
            "controller" -> label("battery.setup.source.controller", "Controller configuration")
            "rider" -> label("battery.setup.source.rider", "Rider entered")
            "variant" -> label("battery.setup.source.variant", "Selected pack variant")
            else -> label("battery.setup.source.unknown", "Unknown")
        }
        values.addView(ui.text(sourceLabel, 14f, color = ui.muted))
        current?.capacityWh?.let { values.addView(ui.text("${it} Wh", 16f, true, HorizonChromeColors.PEACH)) }
        if (current?.needsReview == true) {
            values.addView(ui.text(label("battery.setup.conflict.explanation", "The saved battery does not match the live BMS series report. Confirm the installed pack before saving."), 14f, color = ui.yellow))
            current.savedWh?.let { values.addView(ui.text("${label("battery.setup.current", "Saved")}: ${it} Wh", 14f, color = ui.muted)) }
            current.confirmedSeriesCells?.let { values.addView(ui.text("${label("battery.setup.confirmed_series", "Confirmed pack series")}: ${it}S", 14f, color = ui.muted)) }
        }

        variants.removeAllViews()
        val options = if (inputMode == "variant") current?.candidates.orEmpty() else emptyList()
        if (inputMode == "variant" && options.isEmpty()) variants.addView(ui.text(
            label("battery.setup.no_variants", "No stock variants are listed for this vehicle."), 13f, color = ui.muted,
        ))
        options.forEach { candidate ->
            val chosen = candidate.id == selectedVariant ||
                (selectedVariant == null && candidate.id == current?.selectedVariantId)
            variants.addView(HorizonScreenChrome.buildSecondaryButton(
                context,
                "${candidate.label} · ${candidate.wattHours} Wh" + (candidate.seriesCells?.let { " · ${it}S" } ?: ""),
                "battery.setup.variant.${candidate.id}",
            ) {
                selectedVariant = candidate.id
                render()
            }.apply { isEnabled = available; alpha = if (chosen) 1f else 0.85f })
        }
        status.text = errorText.orEmpty()
        status.visibility = if (errorText.isNullOrBlank()) View.GONE else View.VISIBLE
        status.text = when {
            !errorText.isNullOrBlank() -> errorText.orEmpty()
            token == null || current == null -> label("battery.setup.unavailable", "Unavailable")
            !current.canEdit -> label("battery.setup.read_only", "Battery capacity is read-only for this connection.")
            else -> ""
        }
        status.visibility = if (status.text.isBlank()) View.GONE else View.VISIBLE
        saveButton.isEnabled = available && (inputMode != "variant" || selectedVariant != null)
    }

    private fun submit(variantId: String? = null) {
        val current = setup ?: return
        val currentToken = token ?: return
        if (!current.canEdit || busy) return
        errorText = null
        busy = true
        render()
        val draft = MobileBatteryDraftDto(
            expectedRevision = current.revision,
            wattHours = if (variantId == null && inputMode == "wh") wattHours.text.toString().trim() else "",
            ampHours = if (variantId == null && inputMode == "ah_voltage") ampHours.text.toString().trim() else "",
            nominalVolts = if (variantId == null && inputMode == "ah_voltage") nominalVolts.text.toString().trim() else "",
            variantId = variantId ?: selectedVariant.takeIf { inputMode == "variant" },
            confirmConflict = confirmConflict,
        )
        save(currentToken, draft) { result ->
            if (token != currentToken) return@save
            busy = false
            result.fold(
                onSuccess = { setup = it; selectedVariant = it.selectedVariantId; confirmConflict = false; conflictCheck.isChecked = false },
                onFailure = { errorText = errorLabel(it) },
            )
            render()
        }
    }

    private fun resetToAutomatic() {
        val current = setup ?: return
        val currentToken = token ?: return
        if (!current.canEdit || busy) return
        busy = true
        errorText = null
        render()
        reset(currentToken, current.revision) { result ->
            if (token != currentToken) return@reset
            busy = false
            result.fold(
                onSuccess = { setup = it; clearInputs(); selectedVariant = null },
                onFailure = { errorText = errorLabel(it) },
            )
            render()
        }
    }

    private fun errorLabel(error: Throwable): String = when (error) {
        is MobileBatterySetupException.InvalidInput -> label("battery.setup.error.invalid", "Enter a valid positive battery capacity.")
        is MobileBatterySetupException.Conflict -> label("battery.setup.error.conflict", "Confirm the installed battery to resolve this mismatch.")
        is MobileBatterySetupException.Stale -> label("battery.setup.error.stale", "The vehicle or battery changed. Review the current values and try again.")
        is MobileBatterySetupException.Moving -> label("battery.setup.error.moving", "Stop the vehicle before changing battery capacity.")
        is MobileBatterySetupException.Storage -> label("battery.setup.error.storage", "Battery capacity could not be saved. Try again.")
        else -> label("battery.setup.error.storage", "Battery capacity could not be saved. Try again.")
    }

    private fun edit(name: String) = EditText(context).apply {
        tag = "battery.setup.input.$name"
        inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
        setSingleLine(true)
        textSize = 16f
        setTextColor(ui.foreground)
        setHintTextColor(ui.muted)
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
        setPadding(ui.dp(14), ui.dp(10), ui.dp(14), ui.dp(10))
        contentDescription = when (name) {
            "watt-hours" -> label("battery.setup.watt_hours", "Capacity in watt-hours")
            "amp-hours" -> label("battery.setup.amp_hours", "Capacity in amp-hours")
            else -> label("battery.setup.nominal_voltage", "Nominal voltage (V)")
        }
    }

    private fun addField(title: String, editor: EditText) {
        addView(ui.space(8))
        addView(ui.text(title, 14f, true))
        addView(ui.space(5))
        addView(editor, LayoutParams(-1, -2))
    }

    private fun addModeButton(mode: String, title: String) {
        val button = HorizonScreenChrome.buildSecondaryButton(context, title, "battery.setup.mode.$mode") {
            inputMode = mode
            if (mode != "variant") selectedVariant = null
            render()
        }
        modeButtons[mode] = button
        addView(button, LayoutParams(-1, -2))
        addView(ui.space(6))
    }

    private fun clearInputs() {
        wattHours.setText("")
        ampHours.setText("")
        nominalVolts.setText("")
        confirmConflict = false
        conflictCheck.isChecked = false
    }

    private fun label(key: String, fallback: String): String {
        val value = ui.label(key)
        return if (value == context.getString(R.string.setting_unknown)) fallback else value
    }
}
