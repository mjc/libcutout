package lol.cutout

import android.content.Context
import android.os.Bundle
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.text.method.DigitsKeyListener
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainDraft
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainException

/** Text editors and review step for one captured attempt. Rust validates and persists every draft. */
class DrivetrainPanel(
    context: Context,
    private val load: (MobileConnectionAttemptTokenDto, (Result<MobileVescDrivetrainDraft?>) -> Unit) -> Unit,
    private val save: (MobileConnectionAttemptTokenDto, MobileVescDrivetrainDraft, (Result<MobileVescDrivetrainDraft>) -> Unit) -> Unit,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private var token: MobileConnectionAttemptTokenDto? = null
    private var pendingEditors: Bundle? = null
    private var pendingAttempt: MobileConnectionAttemptTokenDto? = null
    private var revision = 0L
    private var loaded = false
    private var busy = false
    private var reviewing = false
    private var reviewedToken: MobileConnectionAttemptTokenDto? = null
    private var reviewedDraft: MobileVescDrivetrainDraft? = null
    private var lastLoadedDraft: MobileVescDrivetrainDraft? = null
    private var controllerSuggestion: MobileVescDrivetrainDraft? = null
    private var applyingDraft = false
    private var diameterEdited = false
    private var polesEdited = false
    private var reductionEdited = false
    private var vehicleKindLabel: String? = null

    private val editContainer = ui.column().apply { tag = "vesc.drivetrain.edit-step" }
    private val reviewContainer = ui.column().apply {
        tag = "vesc.drivetrain.review-screen"
        visibility = View.GONE
    }
    private val subtitle = ui.text("", 14f, color = HorizonChromeColors.MUTED_INK).apply {
        tag = "vesc.drivetrain.subtitle"
    }
    private val diameter = field("wheel-diameter", "wheel_diameter", decimal = true)
    private val poles = field("motor-pole-pairs", "motor_pole_pairs", decimal = false)
    private val reduction = field("reduction", "reduction", decimal = true)
    private val phoneImpactText = resolveString(
        context,
        "vesc_drivetrain_phone_impact",
        "These values affect speed and distance on this phone.",
    )
    private val feedback = ui.text("", 14f, color = ui.red).apply {
        tag = "vesc.drivetrain.error"
        visibility = View.GONE
    }
    private val retry = translucentSecondaryButton(ui.label("vesc.drivetrain.retry_load"), "vesc.drivetrain.retry-load") {
        reload()
    }.apply {
        visibility = View.GONE
    }
    private val reviewButton = HorizonScreenChrome.buildPrimaryButton(
        context,
        resolveString(context, "vesc_drivetrain_review_changes", "Review changes"),
        "vesc.drivetrain.review",
    ) { beginReview() }.apply {
        isEnabled = false
    }
    private val cancelButton = translucentSecondaryButton(context.getString(R.string.cancel), "vesc.drivetrain.cancel") {
        cancelEdits()
    }

    private val reviewDiameterValue = ui.text("", 16f, true, HorizonChromeColors.PEACH).apply {
        tag = "vesc.drivetrain.review.wheel-diameter"
        gravity = Gravity.END
    }
    private val reviewPolesValue = ui.text("", 16f, true, HorizonChromeColors.PEACH).apply {
        tag = "vesc.drivetrain.review.motor-pole-pairs"
        gravity = Gravity.END
    }
    private val reviewReductionValue = ui.text("", 16f, true, HorizonChromeColors.PEACH).apply {
        tag = "vesc.drivetrain.review.reduction"
        gravity = Gravity.END
    }
    private val saveButton = HorizonScreenChrome.buildPrimaryButton(context, ui.label("vesc.drivetrain.save"), "vesc.drivetrain.save") {
        submit()
    }.apply {
        isEnabled = false
    }
    private val editValuesButton = translucentSecondaryButton(
        resolveString(context, "vesc_drivetrain_edit_values", "Edit values"),
        "vesc.drivetrain.edit",
    ) { exitReview() }

    init {
        orientation = VERTICAL
        tag = "vesc.drivetrain.editor"
        setBackgroundColor(HorizonChromeColors.CANVAS)
        setPadding(0, ui.dp(8), 0, ui.dp(12))

        buildEditStep()
        buildReviewStep()
        addView(editContainer, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(reviewContainer, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        updateSubtitle()
        updateStepVisibility()
        updateEnabled()
    }

    private fun buildFlatHeader(titleText: String, subtitleView: TextView): LinearLayout = ui.column().apply {
        setPadding(0, ui.dp(6), 0, ui.dp(12))
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        addView(ui.text(titleText, 24f, true, HorizonChromeColors.INK).apply {
            isAccessibilityHeading = true
        })
        addView(ui.space(4))
        addView(subtitleView)
    }

    private fun translucentSecondaryButton(label: String, tagValue: String, onClick: () -> Unit): TextView =
        HorizonScreenChrome.buildSecondaryButton(context, label, tagValue, minHeightDp = 50, onClick = onClick).apply {
            background = HorizonScreenChrome.clickableBackground(context, TRANSLUCENT_SECONDARY_FILL, 14f)
            setTextColor(HorizonChromeColors.INK)
        }

    private fun buildEditStep() {
        editContainer.addView(buildFlatHeader(ui.label("vesc.drivetrain.title"), subtitle), LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        for ((editor, key) in listOf(
            diameter to "wheel_diameter",
            poles to "motor_pole_pairs",
            reduction to "reduction",
        )) {
            editContainer.addView(ui.space(14))
            editContainer.addView(ui.text(ui.label("vesc.drivetrain.$key"), 14f, true, HorizonChromeColors.MUTED_INK))
            editContainer.addView(ui.space(6))
            editor.background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
            editor.setPadding(ui.dp(14), ui.dp(11), ui.dp(14), ui.dp(11))
            editContainer.addView(editor, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        editContainer.addView(ui.space(14))
        val noteCard = HorizonScreenChrome.buildInfoBox(context, phoneImpactText, "vesc.drivetrain.phone-note")
        editContainer.addView(noteCard, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        editContainer.addView(ui.space(8))
        editContainer.addView(feedback, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        editContainer.addView(retry, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) })
        editContainer.addView(ui.space(14))
        editContainer.addView(reviewButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        editContainer.addView(ui.space(8))
        editContainer.addView(cancelButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun buildReviewStep() {
        reviewContainer.addView(
            buildFlatHeader(
                resolveString(context, "vesc_drivetrain_review_changes", "Review changes"),
                ui.text(ui.label("vesc.drivetrain.title"), 14f, color = HorizonChromeColors.MUTED_INK),
            ),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        reviewContainer.addView(ui.space(4))
        val items = listOf(
            ui.label("vesc.drivetrain.wheel_diameter") to reviewDiameterValue,
            ui.label("vesc.drivetrain.motor_pole_pairs") to reviewPolesValue,
            ui.label("vesc.drivetrain.reduction") to reviewReductionValue,
        )
        items.forEach { (label, valueView) ->
            val row = ui.row().apply {
                minimumHeight = ui.dp(50)
                setPadding(0, ui.dp(12), 0, ui.dp(12))
                foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                addView(ui.text(label, 15.5f, color = HorizonChromeColors.INK), LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                addView(valueView, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
            }
            reviewContainer.addView(row, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        reviewContainer.addView(ui.space(14))
        reviewContainer.addView(HorizonScreenChrome.buildInfoBox(context, phoneImpactText), LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        reviewContainer.addView(ui.space(14))
        reviewContainer.addView(saveButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        reviewContainer.addView(ui.space(8))
        reviewContainer.addView(editValuesButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    /** Updates the subtitle with the active vehicle kind without disturbing editor drafts. */
    fun setVehicleKindLabel(label: String?) {
        val next = label?.takeIf(String::isNotBlank)
        if (vehicleKindLabel == next) return
        vehicleKindLabel = next
        updateSubtitle()
    }

    /** Returns from the review step to editing when Back is pressed. */
    fun handleBack(): Boolean {
        if (!reviewing) return false
        exitReview()
        return true
    }

    /** Unrelated telemetry updates leave the same editors and their drafts in place. */
    fun bind(attempt: MobileConnectionAttemptTokenDto?) {
        if (token == attempt) return
        if (attempt != null && pendingAttempt != null && attempt != pendingAttempt) {
            pendingEditors = null
            pendingAttempt = null
        }
        token = attempt
        revision++
        loaded = false
        busy = false
        reviewing = false
        reviewedToken = null
        reviewedDraft = null
        lastLoadedDraft = null
        controllerSuggestion = null
        diameterEdited = false
        polesEdited = false
        reductionEdited = false
        clearFailure()
        applyDraft(null)
        updateStepVisibility()
        updateEnabled()
        if (attempt != null) reload()
    }

    /** Editor text and review state for this attempt. Held across the reload that follows activity recreation. */
    fun saveUiState(attempt: MobileConnectionAttemptTokenDto): Bundle? {
        if (pendingAttempt == attempt && pendingEditors != null) return pendingEditors
        if (token == attempt && loaded) {
            return editorBundle().apply {
                putBoolean("reviewing", reviewing && reviewedToken == attempt)
            }
        }
        return null
    }

    /** Keep a restored draft until this attempt finishes loading. A stored draft must not replace it. */
    fun restoreUiState(attempt: MobileConnectionAttemptTokenDto, saved: Bundle?) {
        if (token != null && token != attempt) return
        pendingEditors = saved
        pendingAttempt = if (saved == null) null else attempt
        if (loaded && token == attempt) applyPendingEditors()
    }

    private fun reload() {
        val attempt = token ?: return
        if (busy) return
        val request = ++revision
        busy = true
        clearFailure()
        updateEnabled()
        load(attempt) { result ->
            if (request != revision || token != attempt) return@load
            busy = false
            result.onSuccess { draft ->
                loaded = true
                lastLoadedDraft = draft
                applyDraft(draft)
                if (draft == null) applyControllerSuggestion()
                updateStepVisibility()
                updateEnabled()
                applyPendingEditors()
                updateStepVisibility()
                updateEnabled()
            }.onFailure {
                updateStepVisibility()
                updateEnabled()
                showFailure(it, loading = true)
            }
        }
    }

    private fun beginReview() {
        val attempt = token ?: return
        if (busy || !loaded) return
        clearFailure()
        reviewedToken = attempt
        reviewedDraft = currentDraft()
        reviewing = true
        updateReviewValues()
        updateStepVisibility()
        updateEnabled()
    }

    private fun exitReview() {
        if (busy) return
        reviewing = false
        reviewedToken = null
        reviewedDraft = null
        updateStepVisibility()
        updateEnabled()
    }

    private fun cancelEdits() {
        if (busy) return
        reviewing = false
        reviewedToken = null
        reviewedDraft = null
        pendingEditors = null
        pendingAttempt = null
        clearFailure()
        diameterEdited = false
        polesEdited = false
        reductionEdited = false
        applyDraft(lastLoadedDraft)
        if (lastLoadedDraft == null) applyControllerSuggestion()
        updateStepVisibility()
        updateEnabled()
    }

    private fun submit() {
        val attempt = token ?: return
        if (busy || !loaded) return
        if (reviewedToken != attempt) {
            reviewing = false
            reviewedToken = null
            reviewedDraft = null
            feedback.text = ui.label("vesc.drivetrain.error.connection")
            feedback.visibility = View.VISIBLE
            updateStepVisibility()
            updateEnabled()
            return
        }
        val draft = reviewedDraft ?: currentDraft()
        pendingEditors = null
        pendingAttempt = null
        val request = ++revision
        busy = true
        clearFailure()
        updateEnabled()
        save(attempt, draft) { result ->
            if (request != revision || token != attempt) return@save
            busy = false
            result.onSuccess { saved ->
                lastLoadedDraft = saved
                reviewing = false
                reviewedToken = null
                reviewedDraft = null
                applyDraft(saved)
                updateStepVisibility()
                updateEnabled()
            }.onFailure { error ->
                // Return to the editor while keeping all typed inputs intact so the user can fix the offending field.
                reviewing = false
                reviewedToken = null
                reviewedDraft = null
                updateStepVisibility()
                updateEnabled()
                showFailure(error, loading = false)
            }
        }
    }

    private fun currentDraft() = MobileVescDrivetrainDraft(
        decimalText(diameter),
        poles.text.toString().trim(),
        decimalText(reduction),
    )

    private fun applyDraft(draft: MobileVescDrivetrainDraft?) {
        applyingDraft = true
        try {
            diameter.setText(draft?.wheelDiameterMm.orEmpty())
            poles.setText(draft?.motorPolePairs.orEmpty())
            reduction.setText(draft?.motorToWheelRatio.orEmpty())
        } finally {
            applyingDraft = false
        }
    }

    /** Controller values are suggestions for this attempt; they are never persisted implicitly. */
    fun updateControllerSuggestion(attempt: MobileConnectionAttemptTokenDto?, draft: MobileVescDrivetrainDraft?) {
        if (attempt == null || token != attempt) return
        val previous = controllerSuggestion
        controllerSuggestion = draft
        if (loaded && lastLoadedDraft == null) {
            applySuggestionField(diameter, previous?.wheelDiameterMm.orEmpty(), draft?.wheelDiameterMm.orEmpty(), diameterEdited)
            applySuggestionField(poles, previous?.motorPolePairs.orEmpty(), draft?.motorPolePairs.orEmpty(), polesEdited)
            applySuggestionField(reduction, previous?.motorToWheelRatio.orEmpty(), draft?.motorToWheelRatio.orEmpty(), reductionEdited)
        }
    }

    private fun applyControllerSuggestion() {
        val draft = controllerSuggestion ?: return
        applySuggestionField(diameter, "", draft.wheelDiameterMm, diameterEdited)
        applySuggestionField(poles, "", draft.motorPolePairs, polesEdited)
        applySuggestionField(reduction, "", draft.motorToWheelRatio, reductionEdited)
    }

    private fun applySuggestionField(editor: EditText, previous: String, next: String, edited: Boolean) {
        if (edited) return
        val current = editor.text.toString()
        if (current != previous && current.isNotBlank()) return
        applyingDraft = true
        try { editor.setText(next) } finally { applyingDraft = false }
    }

    private fun applyPendingEditors() {
        val saved = pendingEditors ?: return
        if (!loaded || token == null || token != pendingAttempt) return
        listOf("diameter" to diameter, "poles" to poles, "reduction" to reduction).forEach { (key, editor) ->
            val item = saved.getBundle(key) ?: return@forEach
            val text = item.getString("text") ?: return@forEach
            editor.setText(text)
            val length = editor.length()
            editor.setSelection(
                item.getInt("start").coerceIn(0, length),
                item.getInt("end").coerceIn(0, length),
            )
            if (item.getBoolean("focused")) editor.requestFocus()
        }
        diameterEdited = true
        polesEdited = true
        reductionEdited = true
        if (saved.getBoolean("reviewing", false)) {
            reviewedToken = token
            reviewedDraft = currentDraft()
            reviewing = true
            updateReviewValues()
        }
        pendingEditors = null
        pendingAttempt = null
    }

    private fun editorBundle() = Bundle().apply {
        putEditor("diameter", diameter)
        putEditor("poles", poles)
        putEditor("reduction", reduction)
    }

    private fun Bundle.putEditor(key: String, editor: EditText) {
        putBundle(key, Bundle().apply {
            putString("text", editor.text.toString())
            putInt("start", editor.selectionStart.coerceAtLeast(0))
            putInt("end", editor.selectionEnd.coerceAtLeast(0))
            putBoolean("focused", editor.hasFocus())
        })
    }

    private fun updateReviewValues() {
        val draft = reviewedDraft ?: currentDraft()
        reviewDiameterValue.text = draft.wheelDiameterMm.ifBlank { "—" }
        reviewPolesValue.text = draft.motorPolePairs.ifBlank { "—" }
        reviewReductionValue.text = draft.motorToWheelRatio.ifBlank { "—" }
    }

    private fun updateSubtitle() {
        val localProfile = resolveString(context, "vesc_drivetrain_local_profile", "Local profile")
        subtitle.text = vehicleKindLabel?.let { "$it · $localProfile" } ?: localProfile
    }

    private fun updateStepVisibility() {
        editContainer.visibility = if (reviewing) View.GONE else View.VISIBLE
        reviewContainer.visibility = if (reviewing) View.VISIBLE else View.GONE
    }

    private fun updateEnabled() {
        val enabled = loaded && !busy && token != null
        listOf(diameter, poles, reduction).forEach { it.isEnabled = enabled }
        reviewButton.isEnabled = enabled
        cancelButton.isEnabled = enabled
        saveButton.isEnabled = enabled && reviewing && reviewedToken == token
        saveButton.text = ui.label(if (busy && loaded) "vesc.drivetrain.saving" else "vesc.drivetrain.save")
        editValuesButton.isEnabled = !busy
        retry.isEnabled = !busy && token != null
    }

    private fun field(id: String, key: String, decimal: Boolean) = EditText(context).apply {
        tag = "vesc.drivetrain.$id"
        contentDescription = ui.label("vesc.drivetrain.$key")
        textSize = 17f
        setTextColor(HorizonChromeColors.INK)
        setHintTextColor(HorizonChromeColors.MUTED_INK)
        hint = "—"
        setSingleLine(true)
        minHeight = ui.dp(48)
        if (decimal) keyListener = DecimalKeyListener() else inputType = InputType.TYPE_CLASS_NUMBER
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                if (!applyingDraft && loaded) when (id) {
                    "wheel-diameter" -> diameterEdited = true
                    "motor-pole-pairs" -> polesEdited = true
                    "reduction" -> reductionEdited = true
                }
                if (loaded && !busy) clearFailure()
            }
            override fun afterTextChanged(s: Editable?) {}
        })
    }

    private fun decimalText(editor: EditText) = editor.text.toString().replace(',', '.')

    private fun clearFailure() {
        diameter.error = null
        poles.error = null
        reduction.error = null
        feedback.visibility = View.GONE
        retry.visibility = View.GONE
    }

    private fun showFailure(error: Throwable, loading: Boolean) {
        val drivetrainError = error as? MobileVescDrivetrainException
        val field = when (drivetrainError) {
            is MobileVescDrivetrainException.InvalidWheelDiameter -> diameter to "wheel_diameter"
            is MobileVescDrivetrainException.InvalidMotorPolePairs -> poles to "motor_pole_pairs"
            is MobileVescDrivetrainException.InvalidReduction -> reduction to "reduction"
            is MobileVescDrivetrainException.InvalidControllerTarget,
            is MobileVescDrivetrainException.ConnectionUnavailable,
            is MobileVescDrivetrainException.UnsupportedDevice,
            is MobileVescDrivetrainException.PersistenceUnavailable,
            is MobileVescDrivetrainException.Persistence,
            null,
            -> null
        }
        if (field != null) {
            field.first.error = ui.label("vesc.drivetrain.error.${field.second}")
            field.first.requestFocus()
        } else {
            val key = when (drivetrainError) {
                is MobileVescDrivetrainException.ConnectionUnavailable -> "connection"
                is MobileVescDrivetrainException.UnsupportedDevice -> "unsupported"
                is MobileVescDrivetrainException.InvalidControllerTarget,
                is MobileVescDrivetrainException.InvalidWheelDiameter,
                is MobileVescDrivetrainException.InvalidMotorPolePairs,
                is MobileVescDrivetrainException.InvalidReduction,
                is MobileVescDrivetrainException.PersistenceUnavailable,
                is MobileVescDrivetrainException.Persistence,
                null,
                -> if (loading) "load" else "persistence"
            }
            feedback.text = ui.label("vesc.drivetrain.error.$key")
            feedback.visibility = View.VISIBLE
        }
        retry.visibility = if (loading) View.VISIBLE else View.GONE
    }

    @Suppress("DiscouragedApi") // Resolves Wave 2 string keys until added to strings.xml.
    private fun resolveString(context: Context, name: String, fallback: String): String {
        val id = context.resources.getIdentifier(name, "string", context.packageName)
        return if (id != 0) context.getString(id) else fallback
    }

    private companion object {
        const val TRANSLUCENT_SECONDARY_FILL = 0x22FFF5E8
    }
}

/** Digits plus comma and period. A locale listener would drop the stored period when a draft reloads. */
@Suppress("DEPRECATION")
private class DecimalKeyListener : DigitsKeyListener(false, true) {
    override fun getAcceptedChars(): CharArray = ACCEPTED

    private companion object {
        val ACCEPTED = charArrayOf('0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '.', ',')
    }
}
