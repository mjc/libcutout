package lol.cutout

import android.content.Context
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.Spinner
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileBatteryDraftDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorChemistryDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorModeDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorDetailsDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorPreferencesDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorProjectionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorSummaryDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorSubsystemStatusDto
import uniffi.cutout_mobile_ffi.MobileBatterySetupDto
import uniffi.cutout_mobile_ffi.MobileBatterySetupException
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.rideEnergyWhDisplay
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import uniffi.cutout_mobile_ffi.rideVoltageDisplay
import java.util.Locale

/** Device-local battery capacity and estimator editor. All validation, statuses, and persistence belong to Rust. */
class BatterySetupPanel(
    context: Context,
    private val save: (MobileConnectionAttemptTokenDto, MobileBatteryDraftDto, (Result<MobileBatterySetupDto>) -> Unit) -> Unit,
    private val reset: (MobileConnectionAttemptTokenDto, ULong, (Result<MobileBatterySetupDto>) -> Unit) -> Unit,
    private val onClose: () -> Unit,
    private val saveEstimatorPreferences: (MobileBatteryEstimatorPreferencesDto, (Result<Unit>) -> Unit) -> Unit = { _, done ->
        done(Result.failure(IllegalStateException("Battery estimator storage unavailable")))
    },
    private val observeEstimator: (
        MobileConnectionAttemptTokenDto,
        (MobileBatteryEstimatorProjectionSnapshotDto) -> Unit,
    ) -> AutoCloseable = { _, _ -> AutoCloseable {} },
) : LinearLayout(context), HorizonTopInsetTarget {
    private val ui = CutoutUi(context)
    private var token: MobileConnectionAttemptTokenDto? = null
    private var setup: MobileBatterySetupDto? = null
    private var estimatorSummary: MobileBatteryEstimatorSummaryDto? = null
    private var estimatorDetails: MobileBatteryEstimatorDetailsDto? = null
    private var estimatorPreferences: MobileBatteryEstimatorPreferencesDto? = null
    private var estimatorObservationToken: MobileConnectionAttemptTokenDto? = null
    private var estimatorObservation: AutoCloseable? = null
    private var estimatorObservationId = 0L
    private var estimatorGeneration: ULong? = null
    private var estimatorSummaryRevision: ULong? = null
    private var estimatorDetailsRevision: ULong? = null
    private var selectedVariant: String? = null
    private var busy = false
    private var estimatorBusy = false
    private var errorText: String? = null
    private var estimatorErrorText: String? = null
    private var confirmConflict = false
    private var inputMode = "variant"
    private var editing = false
    private var userInitiatedEdit = false
    private var replacingPack = false
    private var draftReplaceChemistry: MobileBatteryEstimatorChemistryDto? = null
    private var estimatorMutationGeneration = 0L
    private var howItWorksExpanded = false
    private var suppressToggleListener = false
    private var suppressChemistryListener = false
    private var lastAppliedChemistryIndex = 0
    private var lastRenderedVariantsKey: String? = null
    private var pendingUiState: Bundle? = null

    private val chemistryChoices: List<Pair<MobileBatteryEstimatorChemistryDto?, Int>> = listOf(
        null to R.string.battery_estimator_chemistry_unknown,
        MobileBatteryEstimatorChemistryDto.LI_ION to R.string.battery_estimator_chemistry_li_ion,
        MobileBatteryEstimatorChemistryDto.LI_PO to R.string.battery_estimator_chemistry_li_po,
        MobileBatteryEstimatorChemistryDto.LI_FE_PO4 to R.string.battery_estimator_chemistry_lifepo4,
        MobileBatteryEstimatorChemistryDto.LEAD_ACID to R.string.battery_estimator_chemistry_lead_acid,
    )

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

    private val estimatorContainer = ui.column().apply {
        tag = "battery.estimator.container"
        visibility = View.GONE
    }
    private val estimatorToggle = HorizonScreenChrome.buildSwitch(
        context,
        tag = "battery.estimator.toggle",
    ).apply {
        contentDescription = context.getString(R.string.battery_estimator_title)
    }
    private val estimatorOffHint = ui.text(
        context.getString(R.string.battery_estimator_off_hint),
        14f,
        color = ui.muted,
    ).apply {
        tag = "battery.estimator.off-hint"
        visibility = View.GONE
    }
    private val estimatorPausedBanner = ui.text("", 14f, color = HorizonChromeColors.PEACH).apply {
        tag = "battery.estimator.paused-banner"
        background = HorizonScreenChrome.roundedDrawable(
            context,
            HorizonChromeColors.INFO_CARD_FILL,
            HorizonChromeColors.INPUT_BORDER,
            12f,
            1f,
        )
        setPadding(ui.dp(14), ui.dp(10), ui.dp(14), ui.dp(10))
        visibility = View.GONE
    }
    private val estimatorErrorView = ui.text("", 14f, color = ui.red).apply {
        tag = "battery.estimator.error"
        visibility = View.GONE
    }
    private val estimatorActiveBody = ui.column().apply {
        tag = "battery.estimator.active-body"
        visibility = View.GONE
    }
    private val summaryCard = ui.row().apply {
        tag = "battery.estimator.summary"
        background = GradientDrawable(
            GradientDrawable.Orientation.TL_BR,
            intArrayOf(0xFF302333.toInt(), 0xFF1B1A2A.toInt()),
        ).apply {
            cornerRadius = ui.dp(16).toFloat()
            setStroke(ui.dp(1).coerceAtLeast(1), HorizonChromeColors.INPUT_BORDER)
        }
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
    }
    private val summaryReportedValue = ui.text("—", 28f, true, HorizonChromeColors.PEACH).apply {
        tag = "battery.estimator.summary.reported"
    }
    private val summaryEstimatedValue = ui.text("—", 28f, true, HorizonChromeColors.MINT).apply {
        tag = "battery.estimator.summary.estimated"
        gravity = Gravity.END
    }
    private val esrStatusValue = ui.text("", 14f, true, HorizonChromeColors.MUTED_INK)
    private val coulombStatusValue = ui.text("", 14f, true, HorizonChromeColors.MUTED_INK)
    private val ocvStatusValue = ui.text("", 14f, true, HorizonChromeColors.MUTED_INK)
    private val estimatorChemistryHint = ui.text("", 13.5f, color = HorizonChromeColors.MUTED_INK).apply {
        tag = "battery.estimator.chemistry-hint"
        visibility = View.GONE
    }
    private val howItWorksToggle = ui.row().apply {
        tag = "battery.estimator.how-it-works"
        isClickable = true
        isFocusable = true
        minimumHeight = ui.dp(44)
        setPadding(0, ui.dp(6), 0, ui.dp(6))
    }
    private val howItWorksLabel = ui.text(
        "▸ ${context.getString(R.string.battery_estimator_how_it_works)}",
        15f,
        true,
        HorizonChromeColors.PEACH,
    )
    private val howItWorksBody = ui.column().apply {
        tag = "battery.estimator.how-it-works.body"
        visibility = View.GONE
    }
    private val detailMeasuredVoltage = ui.text("—", 14f, true, HorizonChromeColors.INK)
    private val detailCorrectedVoltage = ui.text("—", 14f, true, HorizonChromeColors.INK)
    private val detailReportedCharge = ui.text("—", 14f, true, HorizonChromeColors.INK)
    private val detailSagAdjustedCharge = ui.text("—", 14f, true, HorizonChromeColors.INK)
    private val detailCountedCharge = ui.text("—", 14f, true, HorizonChromeColors.INK)
    private val detailRemainingEnergy = ui.text("—", 14f, true, HorizonChromeColors.INK)
    private val detailEstimatedOcvRow = ui.row()
    private val detailEstimatedOcv = ui.text("—", 14f, true, HorizonChromeColors.INK)

    private val detailsHeader = ui.text(
        context.getString(R.string.battery_estimator_details_header),
        18f,
        true,
    ).apply {
        tag = "battery.estimator.details-header"
        isAccessibilityHeading = true
    }
    private val chemistryRow = ui.row().apply {
        tag = "battery.estimator.chemistry-row"
        minimumHeight = ui.dp(48)
    }
    private val chemistrySpinner = Spinner(context).apply {
        tag = "battery.estimator.chemistry"
        contentDescription = context.getString(R.string.battery_estimator_chemistry_label)
        background = HorizonScreenChrome.roundedDrawable(
            context,
            HorizonChromeColors.INPUT_FILL,
            HorizonChromeColors.INPUT_BORDER,
            12f,
            1f,
        )
        minimumHeight = ui.dp(44)
        adapter = chemistrySpinnerAdapter()
    }
    private val currentCapacityHeader = ui.text(label("battery.setup.current", "Current battery"), 18f, true)
    private val currentSourceHeader = ui.text(label("battery.setup.source", "Battery source"), 14f, color = ui.muted)
    private val seriesHeader = ui.text(label("battery.setup.series", "BMS-reported series cells"), 15f, true)

    private val header: HorizonScreenHeaderView

    init {
        orientation = VERTICAL
        tag = "battery.setup.editor"
        val scaffold = HorizonScreenChrome.attachScreenScaffold(
            this,
            title = label("battery.setup.title", "Battery capacity"),
            style = HorizonHeaderStyle.DETAIL,
            onBack = ::cancelDraftAndClose,
            bodyTopPaddingDp = HorizonLayout.ITEM_GAP_DP,
            bottomPaddingDp = 0,
        )
        header = scaffold.header
        header.findViewWithTag<View>("nested.back")?.apply {
            tag = "battery.setup.back"
            contentDescription = context.getString(R.string.back)
        }

        val content = scaffold.body
        buildEstimatorSection()
        content.addView(estimatorContainer, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(estimatorErrorView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(ui.space(10))
        content.addView(detailsHeader, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(ui.space(8))
        chemistryRow.addView(
            ui.text(context.getString(R.string.battery_estimator_chemistry_label), 15f, color = HorizonChromeColors.MUTED_INK),
            LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        chemistryRow.addView(chemistrySpinner, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(chemistryRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(ui.space(10))
        content.addView(currentCapacityHeader)
        content.addView(currentSourceHeader)
        content.addView(values)
        actions.addView(editButton, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        actions.addView(replaceButton, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        actions.addView(setCapacityButton, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        content.addView(actions, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(resetButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(ui.space(14))
        content.addView(seriesHeader)
        content.addView(seriesValue)
        content.addView(ui.space(14))
        content.addView(form)
        buildForm()
        content.addView(status)
        wireEstimatorListeners()
    }

    /** Extends the detail header backdrop into the status-bar inset. */
    public override fun setTopInset(px: Int) = header.setTopInset(px)

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        synchronizeEstimatorObservation()
    }

    override fun onDetachedFromWindow() {
        stopEstimatorObservation()
        super.onDetachedFromWindow()
    }

    fun bind(
        nextToken: MobileConnectionAttemptTokenDto?,
        nextSetup: MobileBatterySetupDto?,
        nextEstimatorSnapshot: MobileBatteryEstimatorProjectionSnapshotDto? = null,
        nextEstimatorPreferences: MobileBatteryEstimatorPreferencesDto? = estimatorPreferences,
    ) {
        val tokenChanged = token != nextToken
        val previousSetup = setup
        if (tokenChanged) {
            stopEstimatorObservation()
            token = nextToken
            setup = null
            estimatorSummary = null
            estimatorDetails = null
            estimatorGeneration = null
            estimatorSummaryRevision = null
            estimatorDetailsRevision = null
            estimatorPreferences = nextEstimatorPreferences
            selectedVariant = null
            busy = false
            estimatorBusy = false
            estimatorMutationGeneration += 1
            errorText = null
            estimatorErrorText = null
            editing = false
            userInitiatedEdit = false
            replacingPack = false
            draftReplaceChemistry = null
            howItWorksExpanded = false
            inputMode = "wh"
            clearDraft()
        }
        val setupChanged = previousSetup != nextSetup
        val preferencesChanged = estimatorPreferences != nextEstimatorPreferences
        setup = nextSetup
        estimatorPreferences = nextEstimatorPreferences
        if (tokenChanged || setupChanged || preferencesChanged) {
            val ns = nextSetup
            if (selectedVariant == null) selectedVariant = ns?.selectedVariantId
            if ((ns == null || ns.candidates.isEmpty()) && inputMode == "variant") inputMode = "wh"
            val needsAutoOpen = ns != null && ns.canEdit &&
                (ns.needsReview || (ns.capacityWh == null && ns.automaticWh == null))
            val transitionedIntoAutoOpen = if (ns == null) {
                tokenChanged ||
                    previousSetup == null ||
                    !previousSetup.canEdit ||
                    (previousSetup.capacityWh != null || previousSetup.automaticWh != null)
            } else {
                tokenChanged ||
                    previousSetup == null ||
                    !previousSetup.canEdit ||
                    previousSetup.needsReview != ns.needsReview ||
                    ((previousSetup.capacityWh != null || previousSetup.automaticWh != null) &&
                        ns.capacityWh == null && ns.automaticWh == null)
            }
            if (ns != null && needsAutoOpen && transitionedIntoAutoOpen) {
                editing = true
                userInitiatedEdit = false
                inputMode = if (ns.candidates.isNotEmpty()) "variant" else "wh"
            }
            render()
        }
        nextEstimatorSnapshot?.let(::acceptEstimatorSnapshot)
        synchronizeEstimatorObservation()
        if (nextToken != null && nextSetup != null) {
            applyPendingUiState(nextToken)
        }
    }

    private fun synchronizeEstimatorObservation() {
        if (!isAttachedToWindow) return
        val nextToken = token
        if (estimatorObservationToken == nextToken && estimatorObservation != null) return
        stopEstimatorObservation()
        if (nextToken == null) return
        val observationId = ++estimatorObservationId
        estimatorObservationToken = nextToken
        estimatorObservation = observeEstimator(nextToken) { snapshot ->
            if (observationId != estimatorObservationId ||
                token != nextToken ||
                estimatorObservationToken != nextToken
            ) return@observeEstimator
            acceptEstimatorSnapshot(snapshot)
        }
    }

    private fun acceptEstimatorSnapshot(snapshot: MobileBatteryEstimatorProjectionSnapshotDto) {
        val currentToken = token ?: return
        if (snapshot.generation != currentToken.generation) return
        val previousGeneration = estimatorGeneration
        if (previousGeneration != null && snapshot.generation < previousGeneration) return
        if (previousGeneration != snapshot.generation) {
            estimatorGeneration = snapshot.generation
            estimatorSummaryRevision = null
            estimatorDetailsRevision = null
            estimatorSummary = null
            estimatorDetails = null
        }
        val previousSummaryRevision = estimatorSummaryRevision
        if (previousSummaryRevision == null || snapshot.summaryRevision > previousSummaryRevision) {
            estimatorSummaryRevision = snapshot.summaryRevision
            estimatorSummary = snapshot.summary
            val current = setup
            val known = current?.capacityWh != null || current?.automaticWh != null || current?.savedWh != null
            renderEstimatorSummary(current, known, current?.canEdit == true)
        }
        val previousDetailsRevision = estimatorDetailsRevision
        if (previousDetailsRevision == null || snapshot.detailsRevision > previousDetailsRevision) {
            estimatorDetailsRevision = snapshot.detailsRevision
            estimatorDetails = snapshot.details
            renderEstimatorDetails()
        }
    }

    private fun stopEstimatorObservation() {
        estimatorObservationId += 1
        estimatorObservation?.close()
        estimatorObservation = null
        estimatorObservationToken = null
        estimatorGeneration = null
        estimatorSummaryRevision = null
        estimatorDetailsRevision = null
    }

    /** Persist edit/replace mode and unsent draft fields for same-attempt recreation. */
    fun saveUiState(): Bundle? {
        val currentToken = token ?: return null
        val hasLocalState = editing ||
            replacingPack ||
            draftReplaceChemistry != null ||
            selectedVariant != setup?.selectedVariantId ||
            wattHours.text.isNotEmpty() ||
            ampHours.text.isNotEmpty() ||
            nominalVolts.text.isNotEmpty() ||
            howItWorksExpanded
        if (!hasLocalState) return null
        return Bundle().apply {
            putString("attempt.generation", currentToken.generation.toString())
            putString("attempt.platform", currentToken.platformIdentifier)
            putBoolean("editing", editing)
            putBoolean("userInitiatedEdit", userInitiatedEdit)
            putBoolean("replacingPack", replacingPack)
            putString("inputMode", inputMode)
            putString("selectedVariant", selectedVariant)
            putString("wattHours", wattHours.text.toString())
            putString("ampHours", ampHours.text.toString())
            putString("nominalVolts", nominalVolts.text.toString())
            putString("draftReplaceChemistry", draftReplaceChemistry?.name)
            putBoolean("howItWorksExpanded", howItWorksExpanded)
        }
    }

    /** Restore edit/replace mode and draft fields only when the matching attempt is bound. */
    fun restoreUiState(saved: Bundle?) {
        if (saved == null) return
        pendingUiState = saved
        val currentToken = token ?: return
        if (setup != null) {
            applyPendingUiState(currentToken)
        }
    }

    private fun applyPendingUiState(currentToken: MobileConnectionAttemptTokenDto) {
        val saved = pendingUiState ?: return
        val matches = saved.getString("attempt.generation") == currentToken.generation.toString() &&
            saved.getString("attempt.platform") == currentToken.platformIdentifier
        pendingUiState = null
        if (!matches) return
        editing = saved.getBoolean("editing", editing)
        userInitiatedEdit = saved.getBoolean("userInitiatedEdit", userInitiatedEdit)
        replacingPack = saved.getBoolean("replacingPack", replacingPack)
        saved.getString("inputMode")?.takeIf { it in setOf("variant", "wh", "ah_voltage") }?.let { inputMode = it }
        selectedVariant = saved.getString("selectedVariant")
        wattHours.setText(saved.getString("wattHours").orEmpty())
        ampHours.setText(saved.getString("ampHours").orEmpty())
        nominalVolts.setText(saved.getString("nominalVolts").orEmpty())
        draftReplaceChemistry = saved.getString("draftReplaceChemistry")?.let { name ->
            runCatching { MobileBatteryEstimatorChemistryDto.valueOf(name) }.getOrNull()
        }
        howItWorksExpanded = saved.getBoolean("howItWorksExpanded", howItWorksExpanded)
        if (setup?.candidates.isNullOrEmpty() && inputMode == "variant") inputMode = "wh"
        render()
    }

    fun openForCurrentVehicle() {
        val current = setup ?: return
        if (current.canEdit && current.capacityWh == null && current.savedWh == null && current.automaticWh == null) {
            editing = true
            userInitiatedEdit = false
            if (current.candidates.isEmpty()) inputMode = "wh"
        }
        render()
    }

    private fun beginEdit(replace: Boolean) {
        val current = setup ?: return
        if (!current.canEdit || busy) return
        editing = true
        userInitiatedEdit = true
        replacingPack = replace
        draftReplaceChemistry = null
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
        userInitiatedEdit = false
        replacingPack = false
        draftReplaceChemistry = null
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
        val canEdit = current?.canEdit == true
        val moving = current != null && !canEdit
        val available = token != null && canEdit && !busy
        val known = current?.capacityWh != null || current?.automaticWh != null || current?.savedWh != null
        actions.visibility = if (!editing && canEdit) View.VISIBLE else View.GONE
        setCapacityButton.visibility = if (!known && current != null) View.VISIBLE else View.GONE
        setCapacityButton.layoutParams = if (known) LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f) else LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        editButton.visibility = if (known) View.VISIBLE else View.GONE
        replaceButton.visibility = if (known) View.VISIBLE else View.GONE
        editButton.isEnabled = available
        replaceButton.isEnabled = available
        setCapacityButton.isEnabled = available
        seriesValue.text = current?.seriesCells?.let { "${it}S" }
            ?: label("battery.setup.unavailable", "Not available")
        form.visibility = if (editing && canEdit) View.VISIBLE else View.GONE
        detailsHeader.visibility = if (canEdit) View.VISIBLE else View.GONE
        chemistryRow.visibility = if (canEdit) View.VISIBLE else View.GONE
        chemistrySpinner.isEnabled = token != null && canEdit && !estimatorBusy && !busy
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
        resetButton.visibility = if (current != null && canEdit && current.savedWh != null) View.VISIBLE else View.GONE
        resetButton.isEnabled = available
        cancelButton.visibility = if (editing) View.VISIBLE else View.GONE
        status.text = when {
            !errorText.isNullOrBlank() -> errorText.orEmpty()
            token == null || current == null -> label("battery.setup.unavailable", "Unavailable")
            moving -> context.getString(R.string.battery_estimator_moving_hint)
            else -> ""
        }
        status.setTextColor(
            when {
                !errorText.isNullOrBlank() -> ui.red
                moving || token == null || current == null -> HorizonChromeColors.MUTED_INK
                else -> ui.red
            },
        )
        status.visibility = if (status.text.isBlank()) View.GONE else View.VISIBLE

        renderEstimator(current, known, canEdit)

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

        val options = if (inputMode == "variant") current?.candidates.orEmpty() else emptyList()
        val effectiveSelectedVariant = selectedVariant ?: current?.selectedVariantId
        val variantsKey = buildString {
            append(available)
            append('|')
            append(effectiveSelectedVariant.orEmpty())
            options.forEach { candidate ->
                append('|')
                append(candidate.id)
                append(':')
                append(candidate.label)
                append(':')
                append(candidate.wattHours)
                append(':')
                append(candidate.seriesCells?.toString().orEmpty())
            }
        }
        if (variantsKey != lastRenderedVariantsKey) {
            lastRenderedVariantsKey = variantsKey
            variants.removeAllViews()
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
    }

    private fun submit(variantId: String? = null) {
        val current = setup ?: return
        val currentToken = token ?: return
        if (!current.canEdit || busy) return
        val wasReplacing = replacingPack
        val nextReplaceChemistry = draftReplaceChemistry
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
                onSuccess = {
                    setup = it
                    selectedVariant = it.selectedVariantId
                    confirmConflict = false
                    editing = false
                    userInitiatedEdit = false
                    clearDraft()
                    val base = basePreferences()
                    val shouldResetChemistry = wasReplacing &&
                        base.chemistryOverride != nextReplaceChemistry &&
                        (estimatorSummary?.eligibility?.showInSettings == true || estimatorPreferences?.chemistryOverride != null || nextReplaceChemistry != null)
                    if (shouldResetChemistry) {
                        persistEstimatorPreferences(
                            currentToken,
                            base.copy(chemistryOverride = nextReplaceChemistry),
                            onFailureRevert = {
                                replacingPack = false
                                draftReplaceChemistry = null
                            },
                            onSuccess = {
                                replacingPack = false
                                draftReplaceChemistry = null
                            },
                        )
                    } else {
                        replacingPack = false
                        draftReplaceChemistry = null
                    }
                },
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
                onSuccess = {
                    setup = it
                    editing = false
                    userInitiatedEdit = false
                    replacingPack = false
                    draftReplaceChemistry = null
                    clearDraft()
                },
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
        inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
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

    private fun renderEstimator(current: MobileBatterySetupDto?, hasCapacity: Boolean, canEdit: Boolean) {
        renderEstimatorSummary(current, hasCapacity, canEdit)
        renderEstimatorDetails()
    }

    private fun renderEstimatorSummary(current: MobileBatterySetupDto?, hasCapacity: Boolean, canEdit: Boolean) {
        val displayedChemistry = if (replacingPack) {
            draftReplaceChemistry
        } else {
            estimatorPreferences?.chemistryOverride ?: estimatorSummary?.eligibility?.resolvedChemistry
        }
        val targetChemistryIndex = chemistrySelectionIndex(displayedChemistry)
        if (chemistrySpinner.selectedItemPosition != targetChemistryIndex || lastAppliedChemistryIndex != targetChemistryIndex) {
            suppressChemistryListener = true
            lastAppliedChemistryIndex = targetChemistryIndex
            chemistrySpinner.setSelection(targetChemistryIndex, false)
            suppressChemistryListener = false
        }

        val showError = canEdit && !estimatorErrorText.isNullOrBlank()
        estimatorErrorView.text = if (showError) estimatorErrorText.orEmpty() else ""
        estimatorErrorView.visibility = if (showError) View.VISIBLE else View.GONE

        val chevron = if (howItWorksExpanded) "▾" else "▸"
        howItWorksLabel.text = "$chevron ${context.getString(R.string.battery_estimator_how_it_works)}"
        howItWorksBody.visibility = if (howItWorksExpanded) View.VISIBLE else View.GONE

        val summary = estimatorSummary
        if (summary == null || !summary.eligibility.showInSettings || userInitiatedEdit || !canEdit) {
            estimatorToggle.isEnabled = false
            estimatorContainer.visibility = View.GONE
            return
        }

        estimatorContainer.visibility = View.VISIBLE
        if (estimatorToggle.isChecked != summary.enabled) {
            suppressToggleListener = true
            estimatorToggle.isChecked = summary.enabled
            suppressToggleListener = false
        }
        estimatorToggle.isEnabled = token != null && canEdit && !estimatorBusy && !busy

        if (!summary.enabled) {
            estimatorOffHint.visibility = View.VISIBLE
            estimatorPausedBanner.visibility = View.GONE
            estimatorActiveBody.visibility = View.GONE
            return
        }

        estimatorOffHint.visibility = View.GONE
        val pausedForReview = summary.needsPackReview
        val pausedForStale = summary.esrStatus == MobileBatteryEstimatorSubsystemStatusDto.PAUSED
        if (pausedForReview || pausedForStale) {
            estimatorPausedBanner.text = context.getString(
                if (pausedForReview) R.string.battery_estimator_paused_confirm_pack
                else R.string.battery_estimator_paused_stale,
            )
            estimatorPausedBanner.visibility = View.VISIBLE
            estimatorActiveBody.visibility = View.GONE
            return
        }

        estimatorPausedBanner.visibility = View.GONE
        estimatorActiveBody.visibility = View.VISIBLE

        val hasSummaryValues = summary.reportedSocPercent != null || summary.selectedSocPercent != null
        summaryCard.visibility = if (hasSummaryValues) View.VISIBLE else View.GONE
        summaryReportedValue.text = formatPercent(summary.reportedSocPercent)
        summaryEstimatedValue.text = formatPercent(summary.selectedSocPercent)
        detailReportedCharge.text = formatPercent(summary.reportedSocPercent)

        bindStatusView(esrStatusValue, summary.esrStatus)
        bindStatusView(coulombStatusValue, summary.coulombStatus)
        bindStatusView(ocvStatusValue, summary.ocvStatus)

        if (summary.coulombStatus == MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CHEMISTRY) {
            estimatorChemistryHint.text = context.getString(
                if (hasCapacity) R.string.battery_estimator_hint_choose_chemistry
                else R.string.battery_estimator_hint_choose_chemistry_and_wh,
            )
            estimatorChemistryHint.visibility = View.VISIBLE
        } else {
            estimatorChemistryHint.visibility = View.GONE
        }

    }

    private fun renderEstimatorDetails() {
        val details = estimatorDetails ?: return
        val summary = estimatorSummary ?: return
        detailMeasuredVoltage.text = formatVoltageMv(details.observedVoltageMv)
        detailCorrectedVoltage.text = formatVoltageMv(details.compensatedVoltageMv)
        val voltageSocInputsReady = !summary.eligibility.missingForVoltageSoc.chemistry &&
            !summary.eligibility.missingForVoltageSoc.seriesCells
        detailSagAdjustedCharge.text = details.esrVoltageSocPercent?.let { "${it}%" }
            ?: if (voltageSocInputsReady && details.esrStatus == MobileBatteryEstimatorSubsystemStatusDto.COLLECTING_DATA) {
                context.getString(R.string.battery_estimator_status_collecting)
            } else "—"
        detailCountedCharge.text = formatPercent(details.coulombSocPercent)
        detailRemainingEnergy.text = formatEnergyMwh(details.coulombWhRemainingMilliwattHours)
        val showEstimatedOcv = details.ocvStatus == MobileBatteryEstimatorSubsystemStatusDto.LEARNING ||
            details.ocvStatus == MobileBatteryEstimatorSubsystemStatusDto.ACTIVE
        detailEstimatedOcvRow.visibility = if (showEstimatedOcv) View.VISIBLE else View.GONE
        if (showEstimatedOcv) {
            val coverage = "${ridePermillePercentLabel(details.ocvCoveragePermille.toLong()).text}%"
            detailEstimatedOcv.text = if (details.ocvCurveActive) {
                "${context.getString(R.string.battery_estimator_status_active)} · $coverage"
            } else {
                coverage
            }
        }
    }

    private fun buildEstimatorSection() {
        val toggleRow = ui.row().apply {
            tag = "battery.estimator.toggle-row"
            minimumHeight = ui.dp(48)
        }
        toggleRow.addView(
            ui.text(context.getString(R.string.battery_estimator_title), 16f, true),
            LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        toggleRow.addView(
            estimatorToggle,
            LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorContainer.addView(
            toggleRow,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorContainer.addView(ui.space(6))
        estimatorContainer.addView(
            estimatorOffHint,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorContainer.addView(
            estimatorPausedBanner,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        val reportedColumn = ui.column().apply {
            addView(ui.text(context.getString(R.string.battery_estimator_summary_reported), 13f, color = ui.muted))
            addView(ui.space(2))
            addView(summaryReportedValue)
        }
        val estimatedColumn = ui.column().apply {
            gravity = Gravity.END
            addView(
                ui.text(context.getString(R.string.battery_estimator_summary_estimated), 13f, color = ui.muted).apply {
                    gravity = Gravity.END
                },
            )
            addView(ui.space(2))
            addView(summaryEstimatedValue)
        }
        summaryCard.addView(reportedColumn, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        summaryCard.addView(estimatedColumn, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        estimatorActiveBody.addView(
            summaryCard,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorActiveBody.addView(ui.space(10))

        estimatorActiveBody.addView(
            statusRow(
                context.getString(R.string.battery_estimator_phase_esr),
                esrStatusValue,
                "battery.estimator.phase.esr",
            ),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorActiveBody.addView(
            estimatorChemistryHint,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(4)
                bottomMargin = ui.dp(4)
            },
        )
        estimatorActiveBody.addView(
            statusRow(
                context.getString(R.string.battery_estimator_phase_coulomb),
                coulombStatusValue,
                "battery.estimator.phase.coulomb",
            ),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorActiveBody.addView(
            statusRow(
                context.getString(R.string.battery_estimator_phase_ocv),
                ocvStatusValue,
                "battery.estimator.phase.ocv",
            ),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorActiveBody.addView(ui.space(8))

        howItWorksToggle.addView(
            howItWorksLabel,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorActiveBody.addView(
            howItWorksToggle,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        howItWorksBody.addView(
            ui.text(context.getString(R.string.battery_estimator_how_it_works_esr_coulomb), 13.5f, color = ui.muted),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        howItWorksBody.addView(ui.space(6))
        howItWorksBody.addView(
            detailPairRow(context.getString(R.string.battery_estimator_detail_measured_voltage), detailMeasuredVoltage),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        howItWorksBody.addView(
            detailPairRow(context.getString(R.string.battery_estimator_detail_corrected_voltage), detailCorrectedVoltage),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        howItWorksBody.addView(
            detailPairRow(context.getString(R.string.battery_estimator_detail_reported_charge), detailReportedCharge),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        howItWorksBody.addView(
            detailPairRow(context.getString(R.string.battery_estimator_detail_sag_adjusted_charge), detailSagAdjustedCharge),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        howItWorksBody.addView(
            detailPairRow(context.getString(R.string.battery_estimator_detail_counted_charge), detailCountedCharge),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        howItWorksBody.addView(
            detailPairRow(context.getString(R.string.battery_estimator_detail_remaining_energy), detailRemainingEnergy),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        howItWorksBody.addView(ui.space(8))
        howItWorksBody.addView(
            ui.text(context.getString(R.string.battery_estimator_how_it_works_ocv), 13.5f, color = ui.muted),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        howItWorksBody.addView(ui.space(4))
        detailEstimatedOcvRow.addView(
            ui.text(context.getString(R.string.battery_estimator_detail_estimated_ocv), 14f, color = ui.muted),
            LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        detailEstimatedOcvRow.addView(
            detailEstimatedOcv,
            LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        detailEstimatedOcvRow.setPadding(0, ui.dp(4), 0, ui.dp(4))
        howItWorksBody.addView(
            detailEstimatedOcvRow,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        estimatorActiveBody.addView(
            howItWorksBody,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        estimatorContainer.addView(
            estimatorActiveBody,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }

    private fun statusRow(labelText: String, valueView: TextView, tagValue: String): LinearLayout = ui.row().apply {
        tag = tagValue
        setPadding(0, ui.dp(5), 0, ui.dp(5))
        addView(ui.text(labelText, 14.5f, color = HorizonChromeColors.INK), LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(valueView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun detailPairRow(labelText: String, valueView: TextView): LinearLayout = ui.row().apply {
        setPadding(0, ui.dp(4), 0, ui.dp(4))
        addView(ui.text(labelText, 14f, color = ui.muted), LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(valueView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun wireEstimatorListeners() {
        estimatorToggle.setOnCheckedChangeListener { _, isChecked ->
            if (suppressToggleListener) return@setOnCheckedChangeListener
            val currentToken = token ?: run {
                revertToggle(expected = false)
                return@setOnCheckedChangeListener
            }
            val current = estimatorSummary
            val canEdit = setup?.canEdit == true
            if (current == null || !current.eligibility.showInSettings || !canEdit || estimatorBusy) {
                revertToggle(expected = current?.enabled ?: false)
                return@setOnCheckedChangeListener
            }
            if (isChecked == current.enabled) return@setOnCheckedChangeListener
            persistEstimatorPreferences(
                currentToken,
                basePreferences().copy(enabled = isChecked),
                onFailureRevert = { revertToggle(expected = !isChecked) },
            )
        }
        howItWorksToggle.setOnClickListener {
            howItWorksExpanded = !howItWorksExpanded
            render()
        }
        chemistrySpinner.onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
            override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, id: Long) {
                if (suppressChemistryListener || position == lastAppliedChemistryIndex) return
                val chosen = chemistryChoices.getOrNull(position)?.first
                if (replacingPack) {
                    if (estimatorBusy || busy || setup?.canEdit != true) {
                        suppressChemistryListener = true
                        chemistrySpinner.setSelection(lastAppliedChemistryIndex, false)
                        suppressChemistryListener = false
                        return
                    }
                    lastAppliedChemistryIndex = position
                    draftReplaceChemistry = chosen
                    return
                }
                val currentToken = token ?: return
                if (estimatorBusy || busy || setup?.canEdit != true) {
                    suppressChemistryListener = true
                    chemistrySpinner.setSelection(lastAppliedChemistryIndex, false)
                    suppressChemistryListener = false
                    return
                }
                val previousIndex = lastAppliedChemistryIndex
                lastAppliedChemistryIndex = position
                persistEstimatorPreferences(
                    currentToken,
                    basePreferences().copy(chemistryOverride = chosen),
                    onFailureRevert = {
                        lastAppliedChemistryIndex = previousIndex
                        suppressChemistryListener = true
                        chemistrySpinner.setSelection(previousIndex, false)
                        suppressChemistryListener = false
                    },
                )
            }

            override fun onNothingSelected(parent: AdapterView<*>?) = Unit
        }
    }

    private fun revertToggle(expected: Boolean) {
        suppressToggleListener = true
        estimatorToggle.isChecked = expected
        suppressToggleListener = false
    }

    private fun basePreferences(): MobileBatteryEstimatorPreferencesDto {
        val current = estimatorPreferences
        if (current != null) {
            return if (current.chemistryOverride == MobileBatteryEstimatorChemistryDto.UNKNOWN) {
                current.copy(chemistryOverride = null)
            } else {
                current
            }
        }
        return MobileBatteryEstimatorPreferencesDto(
            enabled = estimatorSummary?.enabled ?: false,
            mode = estimatorSummary?.activeMode ?: MobileBatteryEstimatorModeDto.ESR,
            chemistryOverride = null,
            esrOverrideMilliohms = null,
            ocvLearningEnabled = true,
            updatedAtMs = 0UL,
        )
    }

    private fun persistEstimatorPreferences(
        currentToken: MobileConnectionAttemptTokenDto,
        updatedPreferences: MobileBatteryEstimatorPreferencesDto,
        onFailureRevert: () -> Unit,
        onSuccess: () -> Unit = {},
    ) {
        val normalized = if (updatedPreferences.chemistryOverride == MobileBatteryEstimatorChemistryDto.UNKNOWN) {
            updatedPreferences.copy(chemistryOverride = null)
        } else {
            updatedPreferences
        }
        val generation = ++estimatorMutationGeneration
        estimatorBusy = true
        estimatorErrorText = null
        render()
        saveEstimatorPreferences(normalized) { result ->
            if (token != currentToken || generation != estimatorMutationGeneration) return@saveEstimatorPreferences
            estimatorBusy = false
            result.fold(
                onSuccess = {
                    estimatorPreferences = normalized
                    estimatorErrorText = null
                    onSuccess()
                },
                onFailure = {
                    estimatorErrorText = context.getString(R.string.battery_estimator_save_error)
                    onFailureRevert()
                },
            )
            render()
        }
    }

    private fun bindStatusView(view: TextView, status: MobileBatteryEstimatorSubsystemStatusDto) {
        view.text = statusLabel(status)
        view.setTextColor(
            when (status) {
                MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                MobileBatteryEstimatorSubsystemStatusDto.LEARNING -> HorizonChromeColors.MINT
                MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CHEMISTRY,
                MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CAPACITY,
                MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CELL_COUNT,
                MobileBatteryEstimatorSubsystemStatusDto.NEEDS_PACK_PROFILE,
                MobileBatteryEstimatorSubsystemStatusDto.PAUSED -> HorizonChromeColors.PEACH
                MobileBatteryEstimatorSubsystemStatusDto.COLLECTING_DATA,
                MobileBatteryEstimatorSubsystemStatusDto.INACTIVE,
                MobileBatteryEstimatorSubsystemStatusDto.UNSUPPORTED -> HorizonChromeColors.MUTED_INK
            },
        )
    }

    private fun statusLabel(status: MobileBatteryEstimatorSubsystemStatusDto): String = when (status) {
        MobileBatteryEstimatorSubsystemStatusDto.ACTIVE -> context.getString(R.string.battery_estimator_status_active)
        MobileBatteryEstimatorSubsystemStatusDto.COLLECTING_DATA -> context.getString(R.string.battery_estimator_status_collecting)
        MobileBatteryEstimatorSubsystemStatusDto.LEARNING -> context.getString(R.string.battery_estimator_status_learning)
        MobileBatteryEstimatorSubsystemStatusDto.INACTIVE -> context.getString(R.string.battery_estimator_status_inactive)
        MobileBatteryEstimatorSubsystemStatusDto.UNSUPPORTED -> label("battery.setup.unavailable", "Not available")
        MobileBatteryEstimatorSubsystemStatusDto.PAUSED -> context.getString(R.string.battery_estimator_status_paused)
        MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CELL_COUNT -> context.getString(R.string.battery_estimator_status_needs_cells)
        MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CAPACITY -> context.getString(R.string.battery_estimator_status_needs_capacity)
        MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CHEMISTRY -> context.getString(R.string.battery_estimator_status_needs_chemistry)
        MobileBatteryEstimatorSubsystemStatusDto.NEEDS_PACK_PROFILE -> context.getString(R.string.battery_estimator_status_needs_profile)
    }

    private fun chemistrySelectionIndex(chemistry: MobileBatteryEstimatorChemistryDto?): Int = when (chemistry) {
        null, MobileBatteryEstimatorChemistryDto.UNKNOWN -> 0
        MobileBatteryEstimatorChemistryDto.LI_ION -> 1
        MobileBatteryEstimatorChemistryDto.LI_PO -> 2
        MobileBatteryEstimatorChemistryDto.LI_FE_PO4 -> 3
        MobileBatteryEstimatorChemistryDto.LEAD_ACID -> 4
    }

    private fun chemistrySpinnerAdapter(): ArrayAdapter<String> {
        val labels = chemistryChoices.map { (_, stringRes) -> context.getString(stringRes) }
        return object : ArrayAdapter<String>(context, android.R.layout.simple_spinner_item, labels) {
            override fun getView(position: Int, convertView: View?, parent: ViewGroup): View =
                (super.getView(position, convertView, parent) as TextView).apply {
                    setTextColor(HorizonChromeColors.INK)
                    textSize = 15f
                    typeface = Typeface.create("sans-serif", Typeface.BOLD)
                    setPadding(ui.dp(12), ui.dp(8), ui.dp(24), ui.dp(8))
                }

            override fun getDropDownView(position: Int, convertView: View?, parent: ViewGroup): View =
                (super.getDropDownView(position, convertView, parent) as TextView).apply {
                    setTextColor(HorizonChromeColors.INK)
                    setBackgroundColor(HorizonChromeColors.INPUT_FILL)
                    textSize = 15f
                    setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
                }
        }.apply {
            setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item)
        }
    }

    private fun formatPercent(value: UByte?): String = value?.let { "${it}%" } ?: "—"

    private fun formatVoltageMv(millivolts: UInt?): String =
        millivolts?.takeIf { it <= Int.MAX_VALUE.toUInt() }?.let { mv ->
            rideVoltageDisplay(mv.toInt()).let { "${it.text} ${it.unitSymbol}" }
        } ?: "—"

    private fun formatEnergyMwh(milliwattHours: ULong?): String =
        milliwattHours?.takeIf { it <= ULong.MAX_VALUE / 1_000UL }?.let { mwh ->
            rideEnergyWhDisplay(mwh * 1_000UL).let { "${it.text} ${it.unitSymbol}" }
        } ?: "—"

    private fun label(key: String, fallback: String): String {
        val value = ui.label(key)
        return if (value == context.getString(R.string.setting_unknown)) fallback else value
    }
}
