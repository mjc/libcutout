package lol.cutout

import android.content.Context
import android.text.InputType
import android.view.View
import android.view.ViewGroup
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
    private var editing = false

    private val wattHours = edit("watt-hours")
    private val ampHours = edit("amp-hours")
    private val nominalVolts = edit("nominal-volts")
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
    private val editButton = HorizonScreenChrome.buildSecondaryButton(
        context, label("battery.setup.edit", "Edit capacity"), "battery.setup.edit",
    ) { beginEdit(replace = false) }
    private val replaceButton = HorizonScreenChrome.buildSecondaryButton(
        context, label("battery.setup.replace", "Replace battery"), "battery.setup.replace",
    ) { beginEdit(replace = true) }
    private val setCapacityButton = HorizonScreenChrome.buildSecondaryButton(
        context, label("battery.setup.set_capacity", "Set capacity"), "battery.setup.set-capacity",
    ) { beginEdit(replace = true) }
    private val cancelButton = HorizonScreenChrome.buildSecondaryButton(
        context, context.getString(R.string.cancel), "battery.setup.cancel",
    ) { cancelEdit() }
    private val values = ui.column().apply { tag = "battery.setup.values" }
    private val actions = ui.row().apply { tag = "battery.setup.actions" }
    private val form = ui.column().apply { tag = "battery.setup.form" }
    private val modeRow = ui.row().apply { tag = "battery.setup.mode-choice" }
    private val whEntry = ui.column().apply { tag = "battery.setup.entry.wh" }
    private val ahEntry = ui.column().apply { tag = "battery.setup.entry.ah-voltage" }
    private val variants = ui.column().apply { tag = "battery.setup.variants" }
    private val variantTitle = ui.text(label("battery.setup.variants", "Pack configuration"), 15f, true)
    private val seriesValue = ui.text("", 15f, color = ui.muted).apply { tag = "battery.setup.series-value" }
    private val modeButtons = linkedMapOf<String, View>()

    init {
        orientation = VERTICAL
        tag = "battery.setup.editor"
        addView(ui.action("‹ ${context.getString(R.string.back)}") { cancelDraftAndClose() }.apply {
            tag = "battery.setup.back"
            contentDescription = context.getString(R.string.back)
        })
        addView(HorizonScreenChrome.buildHeader(context, label("battery.setup.title", "Battery capacity"), "", HorizonHeaderStyle.DETAIL))
        addView(ui.text(label("battery.setup.current", "Current battery"), 18f, true))
        addView(ui.text(label("battery.setup.source", "Battery source"), 14f, color = ui.muted))
        addView(values)
        actions.addView(editButton, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        actions.addView(replaceButton, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        actions.addView(setCapacityButton, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(actions, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(resetButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(ui.space(14))
        addView(ui.text(label("battery.setup.series", "BMS-reported series cells"), 15f, true))
        addView(seriesValue)
        addView(ui.space(14))
        addView(form)
        buildForm()
        addView(status)
    }

    fun bind(nextToken: MobileConnectionAttemptTokenDto?, nextSetup: MobileBatterySetupDto?) {
        val tokenChanged = token != nextToken
        if (tokenChanged) {
            token = nextToken
            setup = null
            selectedVariant = null
            busy = false
            errorText = null
            editing = false
            inputMode = "wh"
            clearDraft()
        }
        val setupChanged = setup != nextSetup
        setup = nextSetup
        if (tokenChanged || setupChanged) {
            if (selectedVariant == null) selectedVariant = nextSetup?.selectedVariantId
            if (nextSetup?.candidates.isNullOrEmpty() && inputMode == "variant") inputMode = "wh"
            if (nextSetup != null && nextSetup.canEdit &&
                (nextSetup.needsReview || (nextSetup.capacityWh == null && nextSetup.automaticWh == null))) {
                editing = true
                inputMode = if (nextSetup.candidates.isNotEmpty()) "variant" else "wh"
            }
            render()
        }
    }

    fun openForCurrentVehicle() {
        val current = setup ?: return
        if (current.canEdit && current.capacityWh == null && current.savedWh == null && current.automaticWh == null) {
            editing = true
            if (current.candidates.isEmpty()) inputMode = "wh"
        }
        render()
    }

    private fun beginEdit(replace: Boolean) {
        val current = setup ?: return
        if (!current.canEdit || busy) return
        editing = true
        errorText = null
        confirmConflict = false
        selectedVariant = null
        wattHours.setText("")
        ampHours.setText("")
        nominalVolts.setText("")
        if (!replace) {
            inputMode = "wh"
            (current.capacityWh ?: current.savedWh ?: current.automaticWh)?.let { wattHours.setText(it.toString()) }
        } else {
            inputMode = if (current.candidates.isNotEmpty()) "variant" else "wh"
        }
        render()
    }

    private fun cancelEdit() {
        editing = false
        clearDraft()
        errorText = null
        render()
    }

    fun cancelDraftAndClose() {
        cancelEdit()
        onClose()
    }

    private fun clearDraft() {
        wattHours.setText("")
        ampHours.setText("")
        nominalVolts.setText("")
        selectedVariant = setup?.selectedVariantId
        confirmConflict = false
    }

    private fun render() {
        val current = setup
        val available = token != null && current != null && current.canEdit && !busy
        val known = current?.capacityWh != null || current?.automaticWh != null || current?.savedWh != null
        actions.visibility = if (!editing && (known || current != null)) View.VISIBLE else View.GONE
        setCapacityButton.visibility = if (!known && current != null) View.VISIBLE else View.GONE
        setCapacityButton.layoutParams = if (known) LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f) else LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        editButton.visibility = if (known) View.VISIBLE else View.GONE
        replaceButton.visibility = if (known) View.VISIBLE else View.GONE
        editButton.isEnabled = available
        replaceButton.isEnabled = available
        setCapacityButton.isEnabled = available
        seriesValue.text = current?.seriesCells?.let { "${it}S" }
            ?: label("battery.setup.unavailable", "Not available")
        form.visibility = if (editing && current?.canEdit == true) View.VISIBLE else View.GONE
        whEntry.visibility = if (inputMode == "wh") View.VISIBLE else View.GONE
        ahEntry.visibility = if (inputMode == "ah_voltage") View.VISIBLE else View.GONE
        variants.visibility = if (inputMode == "variant" && current?.candidates?.isNotEmpty() == true) View.VISIBLE else View.GONE
        variantTitle.visibility = variants.visibility
        modeButtons.forEach { (mode, button) ->
            button.visibility = if (mode == "variant" && current?.candidates.isNullOrEmpty()) View.GONE else View.VISIBLE
            button.isSelected = mode == inputMode
            button.alpha = if (mode == inputMode) 1f else 0.72f
            button.isEnabled = available
        }
        wattHours.isEnabled = available
        ampHours.isEnabled = available
        nominalVolts.isEnabled = available
        val confirm = current?.needsReview == true
        saveButton.text = if (confirm) label("battery.setup.conflict.confirm_action", "Confirm battery")
            else label("battery.setup.save", "Save battery capacity")
        saveButton.isEnabled = available && (inputMode != "variant" || selectedVariant != null)
        resetButton.visibility = if (current?.savedWh != null) View.VISIBLE else View.GONE
        resetButton.isEnabled = available
        cancelButton.visibility = if (editing) View.VISIBLE else View.GONE
        status.text = when {
            !errorText.isNullOrBlank() -> errorText.orEmpty()
            token == null || current == null -> label("battery.setup.unavailable", "Unavailable")
            !current.canEdit -> label("battery.setup.error.moving", "Stop the vehicle before changing battery capacity.")
            else -> ""
        }
        status.visibility = if (status.text.isBlank()) View.GONE else View.VISIBLE

        values.removeAllViews()
        val sourceLabel = when (current?.source?.name?.lowercase(Locale.ROOT)) {
            "stock" -> label("battery.setup.source.stock", "Stock specification")
            "controller" -> label("battery.setup.source.controller", "Controller configuration")
            "rider" -> label("battery.setup.source.rider", "Rider entered")
            "variant" -> label("battery.setup.source.variant", "Selected pack variant")
            else -> label("battery.setup.source.unknown", "Unknown")
        }
        values.addView(ui.text(sourceLabel, 14f, color = ui.muted))
        (current?.capacityWh ?: current?.savedWh ?: current?.automaticWh)?.let {
            values.addView(ui.text("${it} Wh", 16f, true, HorizonChromeColors.PEACH))
        }
        if (current?.needsReview == true) {
            findViewWithTag<TextView>("battery.setup.conflict-explanation")?.visibility = View.VISIBLE
            current.savedWh?.let { values.addView(ui.text("${label("battery.setup.current", "Saved")}: ${it} Wh", 14f, color = ui.muted)) }
            current.confirmedSeriesCells?.let { values.addView(ui.text("${label("battery.setup.confirmed_series", "Confirmed pack series")}: ${it}S", 14f, color = ui.muted)) }
        } else {
            findViewWithTag<TextView>("battery.setup.conflict-explanation")?.visibility = View.GONE
        }

        variants.removeAllViews()
        val options = if (inputMode == "variant") current?.candidates.orEmpty() else emptyList()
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
    }

    private fun submit(variantId: String? = null) {
        val current = setup ?: return
        val currentToken = token ?: return
        if (!current.canEdit || busy) return
        errorText = null
        confirmConflict = current.needsReview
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
            onSuccess = { setup = it; selectedVariant = it.selectedVariantId; confirmConflict = false; editing = false; clearDraft() },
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
                onSuccess = { setup = it; editing = false; clearDraft() },
                onFailure = { errorText = errorLabel(it) },
            )
            render()
        }
    }

    private fun errorLabel(error: Throwable): String = when (error as? MobileBatterySetupException) {
        is MobileBatterySetupException.InvalidInput -> label("battery.setup.error.invalid", "Enter a valid positive battery capacity.")
        is MobileBatterySetupException.Conflict -> label("battery.setup.error.conflict", "Confirm the installed battery to resolve this mismatch.")
        is MobileBatterySetupException.Stale -> label("battery.setup.error.stale", "The vehicle or battery changed. Review the current values and try again.")
        is MobileBatterySetupException.Moving -> label("battery.setup.error.moving", "Stop the vehicle before changing battery capacity.")
        is MobileBatterySetupException.Storage, null -> label("battery.setup.error.storage", "Battery capacity could not be saved. Try again.")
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

    private fun buildForm() {
        form.addView(ui.text(label("battery.setup.capacity", "Battery capacity"), 18f, true))
        form.addView(ui.space(10))
        form.addView(ui.text(label("battery.setup.conflict.explanation", "Saved battery details differ from current device evidence. Check the installed battery."), 14f, color = ui.yellow).apply {
            tag = "battery.setup.conflict-explanation"
            visibility = View.GONE
        })
        form.addView(ui.text(label("battery.setup.entry_method", "Enter battery as"), 14f, color = ui.muted))
        form.addView(modeRow)
        addModeButton("variant", label("battery.setup.mode.variant", "Variant"))
        addModeButton("wh", label("battery.setup.mode.wh", "Watt-hours"))
        addModeButton("ah_voltage", label("battery.setup.mode.ah_voltage", "Ah × nominal V"))

        val whHint = ui.text(label("battery.setup.custom_hint", "Use the label on the installed battery when available."), 13f, color = ui.muted)
        whEntry.addView(ui.text(label("battery.setup.watt_hours", "Capacity (Wh)"), 14f, true))
        whEntry.addView(ui.space(5))
        whEntry.addView(wattHours, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        whEntry.addView(ui.space(6))
        whEntry.addView(whHint)
        form.addView(whEntry)

        addFieldInto(ahEntry, label("battery.setup.amp_hours", "Capacity (Ah)"), ampHours)
        addFieldInto(ahEntry, label("battery.setup.nominal_voltage", "Nominal voltage (V)"), nominalVolts)
        ahEntry.addView(ui.text(label("battery.setup.nominal_voltage.help", "Use nominal voltage for the complete battery pack."), 13f, color = ui.muted))
        form.addView(ahEntry)

        form.addView(variantTitle)
        form.addView(ui.space(6))
        form.addView(variants)
        form.addView(ui.space(14))
        form.addView(saveButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        form.addView(ui.space(8))
        form.addView(cancelButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun addFieldInto(container: LinearLayout, title: String, editor: EditText) {
        container.addView(ui.space(8))
        container.addView(ui.text(title, 14f, true))
        container.addView(ui.space(5))
        container.addView(editor, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun addModeButton(mode: String, title: String) {
        val button = HorizonScreenChrome.buildSecondaryButton(context, title, "battery.setup.mode.$mode") {
            inputMode = mode
            if (mode != "variant") selectedVariant = null
            render()
        }
        modeButtons[mode] = button
        modeRow.addView(button, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    }

    private fun label(key: String, fallback: String): String {
        val value = ui.label(key)
        return if (value == context.getString(R.string.setting_unknown)) fallback else value
    }
}
