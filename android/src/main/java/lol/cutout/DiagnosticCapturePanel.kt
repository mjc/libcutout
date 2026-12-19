package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.drawable.ColorDrawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.text.format.Formatter
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.BaseAdapter
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.TextView
import android.widget.Toast
import java.io.File
import java.text.DateFormat
import java.util.Date
import java.util.Locale
import uniffi.cutout_mobile_ffi.CaptureSubmissionBatchPlanHandle
import uniffi.cutout_mobile_ffi.CaptureSubmissionClientHandle
import uniffi.cutout_mobile_ffi.MobileCaptureBatchEffect
import uniffi.cutout_mobile_ffi.MobileCaptureBatchRowDto
import uniffi.cutout_mobile_ffi.MobileCaptureBatchSession
import uniffi.cutout_mobile_ffi.MobileCaptureDisclosureCategory
import uniffi.cutout_mobile_ffi.MobileCaptureGenerationDto
import uniffi.cutout_mobile_ffi.MobileCaptureHistoryBadge
import uniffi.cutout_mobile_ffi.MobileCaptureIntegrityDto
import uniffi.cutout_mobile_ffi.MobileCaptureLifecycleSnapshotDto
import uniffi.cutout_mobile_ffi.MobileCaptureObservationSourceDto
import uniffi.cutout_mobile_ffi.MobileCaptureObservedValueDto
import uniffi.cutout_mobile_ffi.MobileCaptureOriginDto
import uniffi.cutout_mobile_ffi.MobileCaptureResearchCatalogDto
import uniffi.cutout_mobile_ffi.MobileCaptureResearchProfileDto
import uniffi.cutout_mobile_ffi.MobileCaptureResearchProfileSelectionDto
import uniffi.cutout_mobile_ffi.MobileCaptureSettingObservationValueDto
import uniffi.cutout_mobile_ffi.MobileCaptureSettingsDraftDto
import uniffi.cutout_mobile_ffi.MobileCaptureSettingsObservationDto
import uniffi.cutout_mobile_ffi.MobileCaptureStageDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionBatchCandidateDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionBatchEligibilityDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionBatchItemPhaseDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionBatchProgressDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionBatchProgressListener
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionBatchReviewListener
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionBatchSourceKindDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionException
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionOriginDto
import uniffi.cutout_mobile_ffi.MobileChargingIdentityDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileLiveCaptureHistoryEntryDto
import uniffi.cutout_mobile_ffi.captureBatchAdmission
import uniffi.cutout_mobile_ffi.captureHistorySendBadge
import uniffi.cutout_mobile_ffi.captureResearchCatalogs
import uniffi.cutout_mobile_ffi.captureSubmissionErrorMessage
import uniffi.cutout_mobile_ffi.captureSubmissionFailureMessage
import uniffi.cutout_mobile_ffi.includedCaptureCategories

internal fun projectReviewedCaptureCandidate(
    context: Context,
    value: MobileCaptureSubmissionBatchCandidateDto,
    sourceKind: (MobileCaptureSubmissionBatchSourceKindDto) -> String,
    eligibilityLabel: (MobileCaptureSubmissionBatchEligibilityDto) -> String,
): CaptureBatchCandidate {
    val admission = captureBatchAdmission(value.eligibility, value.skipReason)
    return CaptureBatchCandidate(
        sourceArtifactId = value.sourceArtifactId,
        sourceKind = sourceKind(value.sourceKind),
        displayName = value.displayName.takeIf(String::isNotBlank),
        eligible = admission.eligible,
        skipReason = admission.skipReason?.let(eligibilityLabel),
        origin = captureSubmissionOriginLabel(context, value.origin),
        integrity = captureSubmissionIntegrityLabel(context, value.integrity),
        sourceBytes = value.sourceBytes,
        sourceSha256 = value.sourceSha256,
        transferBytes = value.transferBytes,
        transferSha256 = value.transferSha256,
        categories = value.categories?.let {
            includedCaptureCategories(it).map { category -> batchCategoryLabel(context, category) }
        } ?: emptyList(),
        noteBytes = value.evidence?.noteBytes?.toULong() ?: 0uL,
        screenshotCount = value.evidence?.screenshots ?: 0u,
        receipt = value.status?.receipt?.operationId,
        checking = admission.checking,
    )
}

private fun batchCategoryLabel(context: Context, category: MobileCaptureDisclosureCategory): String = when (category) {
    MobileCaptureDisclosureCategory.DEVICE_IDENTIFIERS -> context.getString(R.string.capture_batch_category_identifiers)
    MobileCaptureDisclosureCategory.LOCATION -> context.getString(R.string.capture_batch_category_location)
    MobileCaptureDisclosureCategory.NOTES -> context.getString(R.string.capture_batch_category_notes)
    MobileCaptureDisclosureCategory.ANNOTATIONS -> context.getString(R.string.capture_batch_category_annotations)
    MobileCaptureDisclosureCategory.SETTINGS_OBSERVATIONS -> context.getString(R.string.capture_batch_category_settings)
}

/** Android presentation for Rust-owned capture admission, recording lifecycle, and history. */
class DiagnosticCapturePanel(
    context: Context,
    private val bluetooth: AndroidBleClient,
    private val onShare: (File) -> Unit,
    private val onRequestBluetooth: () -> Unit = {},
    private val charging: AndroidChargingClient? = null,
    private val pickScreenshots: (((List<android.net.Uri>) -> Unit) -> Unit)? = null,
    private val onRecordSettingsObservation: (
        (MobileCaptureSettingsDraftDto, (Result<MobileCaptureSettingsObservationDto>) -> Unit) -> Unit
    )? = null,
) : ScrollView(context) {
    internal var onEnsureBluetooth: ((action: () -> Unit) -> Unit)? = null

    private fun runWithBluetooth(action: () -> Unit) {
        val ensure = onEnsureBluetooth
        if (ensure != null) {
            ensure(action)
        } else if (!bluetooth.hasPermissions() || !bluetooth.isEnabled()) {
            onRequestBluetooth()
        } else {
            action()
        }
    }

    private enum class ScreenMode { HOME, NEW_CAPTURE_WORKSHEET, RECORD_SETTINGS_WORKSHEET, REPORT_FORM, REPORT_CAPTURE, REPORT_SAVED_CAPTURES, REPORT_REVIEW }

    private data class RecordedSettingEntry(
        val settingTitle: String,
        val observedValue: String,
        val notes: String,
        val source: MobileCaptureObservationSourceDto,
    )

    private data class RenderStructureKey(
        val mode: ScreenMode,
        val reportSupport: Boolean,
        val reportAttachedCaptureId: String?,
        val reportCaptureError: String?,
        val draftDeviceId: String?,
        val stagedObservationCount: Int,
        val worksheetError: String?,
        val startingCapture: Boolean,
        val settingsProfileIndex: Int,
        val settingsError: String?,
        val savingSettingsObservation: Boolean,
    )

    private val ui = CutoutUi(context)
    private val content = ui.column()
    private var lastTopInset = 0
    private val activeHeaders = mutableListOf<HorizonScreenHeaderView>()
    private val renderHandler = Handler(Looper.getMainLooper())
    private val queuedRender = Runnable { render(fromObserver = true) }
    private var captureState = bluetooth.diagnostics.current()
    private var bleState = bluetooth.latestPresentation
    private var disposed = false
    private var batchReview: CaptureSubmissionBatchDialog? = null
    private var lastRenderStructure: RenderStructureKey? = null

    private var screenMode = ScreenMode.HOME
    private var reportSupport = false
    private var reportCaptureRequested = false
    private var reportCaptureBaselineIds: Set<String> = emptySet()
    private var reportCaptureTargetGeneration: MobileCaptureGenerationDto? = null
    private var reportSavedObservationSnapshot: Int? = null
    private var reportCaptureAwaitingHistory = false
    private var reportCaptureStopping = false
    private var reportDescription = ""
    private var reportExpected = ""
    private var reportAttachedCapture: MobileLiveCaptureHistoryEntryDto? = null
    private var reportObservationCount = 0
    private var reportCaptureRequiredMessage: String? = null
    private var reportStatus: TextView? = null
    private val spectrumBuckets = LongArray(30)
    private var lastSpectrumNotifications = captureState.notificationCount
    private var settingsReturnMode = ScreenMode.HOME
    private var draftDevice: NearbyPev? = null
    private var draftNote = ""
    private var worksheetError: String? = null
    private var startingCapture = false
    private var activeStartedElapsedMs: Long? =
        if (captureState.lifecycle.attempt?.stage == MobileCaptureStageDto.RECORDING) {
            SystemClock.elapsedRealtime()
        } else {
            null
        }
    private val elapsedTicker = object : Runnable {
        override fun run() {
            if (disposed || screenMode !in setOf(ScreenMode.HOME, ScreenMode.REPORT_CAPTURE)) return
            val stage = captureState.lifecycle.attempt?.stage
            if (stage == MobileCaptureStageDto.RECORDING) {
                for (index in 0 until spectrumBuckets.lastIndex) spectrumBuckets[index] = spectrumBuckets[index + 1]
                spectrumBuckets[spectrumBuckets.lastIndex] = 0L
                activeTimeLabel?.text = formatElapsed(activeElapsedSeconds())
                activeSpectrumView?.setBuckets(spectrumBuckets)
                renderHandler.postDelayed(this, 1000L)
            }
        }
    }
    private var activeTimeLabel: TextView? = null
    private var activeSpectrumView: BluetoothSpectrumView? = null

    // Record settings worksheet draft retained across validation failures and screen transitions.
    private val catalogs: List<MobileCaptureResearchCatalogDto> = captureResearchCatalogs()
    private var settingsProfileIndex = 0
    private var settingsFieldIndex = 0
    private var settingsSource = MobileCaptureObservationSourceDto.MANUFACTURER_APP
    private var settingsObservedValue = ""
    private var settingsNotes = ""
    private var settingsError: String? = null
    private var savingSettingsObservation = false
    private val stagedObservations = mutableListOf<RecordedSettingEntry>()
    private val activeObservations = mutableListOf<RecordedSettingEntry>()

    private val captureObserver = bluetooth.diagnostics.observe { next ->
        if (!disposed) {
            val previousStage = captureState.lifecycle.attempt?.stage
            val previousGeneration = captureState.lifecycle.attempt?.generation
            val nextStage = next.lifecycle.attempt?.stage
            val nextGeneration = next.lifecycle.attempt?.generation
            if (nextStage == MobileCaptureStageDto.RECORDING &&
                (previousStage != MobileCaptureStageDto.RECORDING || activeStartedElapsedMs == null)
            ) {
                activeStartedElapsedMs = SystemClock.elapsedRealtime()
                spectrumBuckets.fill(0L)
                lastSpectrumNotifications = next.notificationCount
                if (reportCaptureRequested && reportCaptureTargetGeneration == null) {
                    reportCaptureTargetGeneration = nextGeneration
                    reportCaptureBaselineIds = next.captures.mapTo(HashSet()) { it.liveCaptureId }
                }
            } else if (nextStage == null || nextStage in setOf(MobileCaptureStageDto.SAVED, MobileCaptureStageDto.FAILED)) {
                val savedObservations = activeObservations.size
                val matchesTarget = reportCaptureTargetGeneration == null || reportCaptureTargetGeneration == nextGeneration
                val transitionedToSaved = nextStage == MobileCaptureStageDto.SAVED &&
                    (previousStage != MobileCaptureStageDto.SAVED ||
                        previousGeneration != nextGeneration ||
                        reportCaptureStopping ||
                        (reportCaptureTargetGeneration != null && reportCaptureTargetGeneration == nextGeneration))
                if (reportCaptureRequested && matchesTarget && transitionedToSaved) {
                    if (reportSavedObservationSnapshot == null) {
                        reportSavedObservationSnapshot = savedObservations
                    }
                    reportCaptureAwaitingHistory = true
                }
                activeStartedElapsedMs = null
                activeObservations.clear()
                if (nextStage == MobileCaptureStageDto.FAILED && reportCaptureRequested && matchesTarget) {
                    reportCaptureRequiredMessage = next.error ?: context.getString(R.string.capture_save_failed)
                    clearReportCaptureRequest()
                    screenMode = ScreenMode.REPORT_FORM
                }
            }
            val newNotifications = next.notificationCount
            if (newNotifications >= lastSpectrumNotifications) {
                spectrumBuckets[spectrumBuckets.lastIndex] += (newNotifications - lastSpectrumNotifications).toLong()
            }
            lastSpectrumNotifications = newNotifications
            captureState = next
            if (reportCaptureRequested && reportCaptureAwaitingHistory && !next.loading) {
                val newlySaved = next.captures.firstOrNull { it.liveCaptureId !in reportCaptureBaselineIds }
                if (newlySaved != null) {
                    reportAttachedCapture = newlySaved
                    reportObservationCount = reportSavedObservationSnapshot ?: 0
                    clearReportCaptureRequest()
                    screenMode = ScreenMode.REPORT_FORM
                } else if (next.historyError != null || next.error != null) {
                    reportCaptureRequiredMessage = next.historyError ?: next.error
                    clearReportCaptureRequest()
                    screenMode = ScreenMode.REPORT_FORM
                }
            }
            scheduleRender()
        }
    }
    private val bleObserver = bluetooth.addObserver { next ->
        val relevantChange = next.phase != bleState.phase || next.session?.connection != bleState.session?.connection ||
            next.devices.map { it.id to (it.advertisedName ?: it.name) } !=
            bleState.devices.map { it.id to (it.advertisedName ?: it.name) }
        if (!disposed) {
            bleState = next
            if (relevantChange) scheduleRender()
        }
    }

    init {
        setBackgroundColor(HorizonChromeColors.CANVAS)
        isFillViewport = true
        addView(content, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.tag = "captures.home"
        render()
        refresh()
    }

    /** Extends all rendered screen header backdrops into the status-bar inset. */
    fun setTopInset(px: Int) {
        val safePx = px.coerceAtLeast(0)
        if (lastTopInset == safePx) return
        lastTopInset = safePx
        activeHeaders.forEach { it.setTopInset(safePx) }
    }

    private fun trackHeader(header: HorizonScreenHeaderView): HorizonScreenHeaderView {
        header.setTopInset(lastTopInset)
        activeHeaders += header
        return header
    }

    fun refresh() {
        if (disposed) return
        bluetooth.diagnostics.refresh()
    }

    fun dispose() {
        disposed = true
        batchReview?.abandon()
        renderHandler.removeCallbacks(queuedRender)
        renderHandler.removeCallbacks(elapsedTicker)
        captureObserver.close()
        bleObserver.close()
    }

    private fun scheduleRender() {
        renderHandler.removeCallbacks(queuedRender)
        renderHandler.postDelayed(queuedRender, 150L)
    }

    private fun isFormScreen(mode: ScreenMode): Boolean =
        mode == ScreenMode.REPORT_FORM ||
            mode == ScreenMode.NEW_CAPTURE_WORKSHEET ||
            mode == ScreenMode.RECORD_SETTINGS_WORKSHEET

    private fun currentRenderStructure(): RenderStructureKey = RenderStructureKey(
        mode = screenMode,
        reportSupport = reportSupport,
        reportAttachedCaptureId = reportAttachedCapture?.liveCaptureId,
        reportCaptureError = reportCaptureRequiredMessage,
        draftDeviceId = draftDevice?.id,
        stagedObservationCount = stagedObservations.size,
        worksheetError = worksheetError,
        startingCapture = startingCapture,
        settingsProfileIndex = settingsProfileIndex,
        settingsError = settingsError,
        savingSettingsObservation = savingSettingsObservation,
    )

    private fun clearReportCaptureRequest() {
        reportCaptureRequested = false
        reportCaptureAwaitingHistory = false
        reportCaptureStopping = false
        reportCaptureTargetGeneration = null
        reportCaptureBaselineIds = emptySet()
        reportSavedObservationSnapshot = null
    }

    fun handleBack(): Boolean {
        return when (screenMode) {
            ScreenMode.HOME -> false
            ScreenMode.NEW_CAPTURE_WORKSHEET -> {
                worksheetError = null
                val returnToReport = reportCaptureRequested
                clearReportCaptureRequest()
                screenMode = if (returnToReport) ScreenMode.REPORT_FORM else ScreenMode.HOME
                render()
                true
            }
            ScreenMode.RECORD_SETTINGS_WORKSHEET -> {
                settingsError = null
                screenMode = settingsReturnMode
                render()
                true
            }
            ScreenMode.REPORT_REVIEW, ScreenMode.REPORT_SAVED_CAPTURES -> {
                screenMode = ScreenMode.REPORT_FORM
                render()
                true
            }
            ScreenMode.REPORT_CAPTURE -> {
                clearReportCaptureRequest()
                screenMode = ScreenMode.REPORT_FORM
                render()
                true
            }
            ScreenMode.REPORT_FORM -> {
                clearReportCaptureRequest()
                reportCaptureRequiredMessage = null
                screenMode = ScreenMode.HOME
                render()
                true
            }
        }
    }

    private fun render(fromObserver: Boolean = false) {
        if (disposed) return
        val nextStructure = currentRenderStructure()
        if (fromObserver && isFormScreen(screenMode) && nextStructure == lastRenderStructure && content.childCount > 0) {
            return
        }
        renderHandler.removeCallbacks(elapsedTicker)
        activeTimeLabel = null
        activeSpectrumView = null
        activeHeaders.clear()
        content.removeAllViews()
        content.setPadding(0, 0, 0, ui.dp(28))

        when (screenMode) {
            ScreenMode.HOME -> renderHome()
            ScreenMode.NEW_CAPTURE_WORKSHEET -> renderNewCaptureWorksheet()
            ScreenMode.RECORD_SETTINGS_WORKSHEET -> renderRecordSettingsWorksheet()
            ScreenMode.REPORT_FORM -> renderReportForm()
            ScreenMode.REPORT_CAPTURE -> renderReportCapture()
            ScreenMode.REPORT_SAVED_CAPTURES -> renderReportSavedCaptures()
            ScreenMode.REPORT_REVIEW -> renderReportReview()
        }
        lastRenderStructure = currentRenderStructure()
    }

    fun openReport() {
        reportSupport = false
        clearReportCaptureRequest()
        reportCaptureRequiredMessage = null
        screenMode = ScreenMode.REPORT_FORM
        render()
    }

    private fun renderReportForm() {
        content.tag = "reports.form"
        content.addView(
            trackHeader(
                HorizonScreenChrome.buildHeader(
                    context,
                    if (reportSupport) "Add device support" else "Report a bug",
                    "Private report to Cutout",
                    HorizonHeaderStyle.DETAIL,
                    onBack = { handleBack() },
                ),
            ),
        )
        val body = paddedBody()
        val segments = ui.row().apply {
            tag = "reports.type"
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.SEGMENTED_TRACK, radiusDp = 12f)
            setPadding(ui.dp(4), ui.dp(4), ui.dp(4), ui.dp(4))
        }
        listOf(false to "App bug", true to "Device support").forEach { (support, label) ->
            val selected = reportSupport == support
            segments.addView(ui.text(label, 14f, true, if (selected) HorizonChromeColors.INK else HorizonChromeColors.MUTED_INK).apply {
                gravity = Gravity.CENTER
                setPadding(ui.dp(8), ui.dp(11), ui.dp(8), ui.dp(11))
                background = if (selected) HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.SEGMENTED_ACTIVE, radiusDp = 10f) else null
                tag = if (support) "reports.type.device_support" else "reports.type.app_bug"
                isClickable = true
                setOnClickListener { reportSupport = support; render() }
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        body.addView(segments)
        body.addView(ui.space(12))
        body.addView(reportInput(if (reportSupport) "What device is it? (optional)" else "What happened?", "reports.description", reportDescription, multiLine = true) { reportDescription = it })
        if (!reportSupport) {
            body.addView(ui.space(10))
            body.addView(reportInput("What did you expect? (optional)", "reports.expected", reportExpected, multiLine = false) { reportExpected = it })
        }
        body.addView(HorizonScreenChrome.buildSectionLabel(context, if (reportSupport) "Bluetooth capture required" else "Bluetooth capture · Optional"))
        reportAttachedCapture?.let { entry ->
            body.addView(HorizonScreenChrome.buildFlatRow(context, entry.recording?.advertisedName ?: entry.platformIdentifier,
                "${entry.eventCount} notifications · ${Formatter.formatShortFileSize(context, entry.storedBytes.toLong())}",
                leadingIcon = CutoutIcon(CutoutSymbol.SIGNAL, HorizonChromeColors.PEACH),
                trailingText = "Remove", showBottomDivider = true, tag = "reports.capture.remove") {
                reportAttachedCapture = null; reportObservationCount = 0; render()
            }.apply { setPadding(0, ui.dp(11), 0, ui.dp(11)) })
        } ?: run {
            body.addView(HorizonScreenChrome.buildFlatRow(context, "Record a Bluetooth capture", "Works with unknown devices",
                leadingIcon = CutoutIcon(CutoutSymbol.BLUETOOTH, HorizonChromeColors.PEACH),
                showChevron = true, tag = "reports.capture.record") { beginReportCapture() }.apply {
                setPadding(0, ui.dp(11), 0, ui.dp(11))
            })
            body.addView(HorizonScreenChrome.buildFlatRow(context, "Choose a saved capture",
                leadingIcon = CutoutIcon(CutoutSymbol.SIGNAL, HorizonChromeColors.PEACH),
                showChevron = true, showBottomDivider = false, tag = "reports.capture.saved") {
                bluetooth.diagnostics.refreshHistory()
                screenMode = ScreenMode.REPORT_SAVED_CAPTURES
                render()
            }.apply { setPadding(0, ui.dp(11), 0, ui.dp(11)) })
        }
        reportCaptureRequiredMessage?.let { body.addView(ui.text(it, 13f, color = HorizonChromeColors.PEACH).apply { tag = "reports.error" }) }
        body.addView(ui.space(16))
        body.addView(HorizonScreenChrome.buildPrimaryButton(context, "Review report", tag = "reports.review") {
            if (reportSupport && reportAttachedCapture == null) {
                reportCaptureRequiredMessage = "Record or choose a capture to help identify this device."
                render()
                return@buildPrimaryButton
            }
            reportCaptureRequiredMessage = null
            screenMode = ScreenMode.REPORT_REVIEW
            render()
        })
        content.addView(body)
    }

    private fun reportInput(label: String, tagValue: String, value: String, multiLine: Boolean, onChanged: (String) -> Unit): LinearLayout {
        val column = ui.column()
        column.addView(ui.text(label, 14f, true))
        column.addView(ui.space(6))
        val input = EditText(context).apply {
            tag = tagValue
            hint = when (tagValue) {
                "reports.description" -> if (reportSupport) "Make, model or what you saw on the display" else "Describe what happened"
                else -> "I expected to see Ride."
            }
            setTextColor(HorizonChromeColors.INK)
            setHintTextColor(HorizonChromeColors.MUTED_INK)
            background = HorizonScreenChrome.roundedDrawable(context, 0xFF221C2D.toInt(), 0xFF3B3147.toInt(), 12f, 1f)
            setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or
                (if (multiLine) InputType.TYPE_TEXT_FLAG_MULTI_LINE else 0)
            minLines = if (multiLine) 3 else 1
            maxLines = if (multiLine) 5 else 2
            setText(value)
            setSelection(text.length)
        }
        column.addView(input)
        input.addTextChangedListener(reportWatcher(onChanged))
        return column
    }

    private fun reportWatcher(update: (String) -> Unit) = object : TextWatcher {
        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) { update(s?.toString().orEmpty()) }
        override fun afterTextChanged(s: Editable?) = Unit
    }

    private fun beginReportCapture() {
        reportCaptureRequiredMessage = null
        reportCaptureBaselineIds = captureState.captures.mapTo(HashSet()) { it.liveCaptureId }
        reportSavedObservationSnapshot = null
        reportCaptureAwaitingHistory = false
        reportCaptureStopping = false
        val active = captureState.lifecycle.attempt
        if (active?.stage == MobileCaptureStageDto.RECORDING) {
            reportCaptureTargetGeneration = active.generation
            reportCaptureRequested = true
            screenMode = ScreenMode.REPORT_CAPTURE
            render()
            return
        }
        reportCaptureTargetGeneration = null
        reportCaptureRequested = true
        runWithBluetooth { chooseDevice(captureState.lifecycle) }
    }

    private fun renderReportCapture() {
        content.tag = "reports.recording"
        val device = captureState.deviceName?.takeIf(String::isNotBlank) ?: "Unknown device"
        content.addView(
            trackHeader(
                HorizonScreenChrome.buildHeader(
                    context,
                    "Recording Bluetooth",
                    "$device · Read only",
                    HorizonHeaderStyle.DETAIL,
                    onBack = { handleBack() },
                ),
            ),
        )
        val body = paddedBody()
        val card = ui.column().apply {
            tag = "reports.recording.card"
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 16f)
            setPadding(ui.dp(16), ui.dp(16), ui.dp(16), ui.dp(14))
        }
        card.addView(ui.text("●  Recording on this phone", 14f, true, HorizonChromeColors.MINT))
        card.addView(ui.space(14))
        val metrics = ui.row().apply {
            setPadding(0, 0, 0, ui.dp(14))
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        }
        val elapsed = ui.text(formatElapsed(activeElapsedSeconds()), 24f, true, HorizonChromeColors.PEACH).apply { tag = "reports.recording.elapsed" }
        activeTimeLabel = elapsed
        metrics.addView(ui.column().apply { addView(ui.text("Elapsed", 12f, color = HorizonChromeColors.MUTED_INK)); addView(elapsed) }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        metrics.addView(ui.column().apply { gravity = Gravity.END; addView(ui.text("Notifications", 12f, color = HorizonChromeColors.MUTED_INK)); addView(ui.text(captureState.notificationCount.toString(), 24f, true, HorizonChromeColors.INK).apply { tag = "reports.recording.notifications" }) })
        card.addView(metrics)
        card.addView(ui.space(14))
        card.addView(BluetoothSpectrumView(context, spectrumBuckets.copyOf()).apply {
            tag = "reports.recording.spectrum"
            activeSpectrumView = this
        })
        card.addView(ui.space(4))
        card.addView(ui.text("Bluetooth activity · Last 30 seconds", 12f, color = HorizonChromeColors.MUTED_INK))
        body.addView(card)
        body.addView(ui.space(8))
        body.addView(HorizonScreenChrome.buildFlatRow(
            context,
            "Record settings",
            "Add an observation",
            leadingIcon = CutoutIcon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH),
            showChevron = true,
            tag = "reports.recording.settings",
        ) {
            settingsReturnMode = ScreenMode.REPORT_CAPTURE
            screenMode = ScreenMode.RECORD_SETTINGS_WORKSHEET
            render()
        }.apply { setPadding(0, ui.dp(11), 0, ui.dp(11)) })
        body.addView(ui.space(12))
        body.addView(HorizonScreenChrome.buildInfoBox(context, "Stop when you’ve captured the behavior. You can review the file before attaching it."))
        body.addView(ui.space(16))
        val isSaving = reportCaptureStopping ||
            captureState.lifecycle.attempt?.stage in setOf(MobileCaptureStageDto.SAVING, MobileCaptureStageDto.FINALIZING)
        body.addView(
            HorizonScreenChrome.buildPrimaryButton(
                context,
                if (isSaving) context.getString(R.string.capture_saving) else "Stop and save",
                tag = "reports.recording.stop",
            ) {
                if (reportCaptureStopping) return@buildPrimaryButton
                reportCaptureStopping = true
                if (reportSavedObservationSnapshot == null) {
                    reportSavedObservationSnapshot = activeObservations.size
                }
                render()
                bluetooth.finishManualCapture { saved ->
                    if (disposed) return@finishManualCapture
                    if (!saved) {
                        reportCaptureStopping = false
                        reportSavedObservationSnapshot = null
                        Toast.makeText(context, R.string.capture_save_failed, Toast.LENGTH_LONG).show()
                        refresh()
                    }
                    render()
                }
            }.apply { isEnabled = !isSaving },
        )
        content.addView(body)
        renderHandler.postDelayed(elapsedTicker, 1000L)
    }

    private fun renderReportSavedCaptures() {
        content.tag = "reports.saved_captures"
        content.addView(
            trackHeader(
                HorizonScreenChrome.buildHeader(
                    context,
                    "Saved captures",
                    "Select one PEVCAP to review",
                    HorizonHeaderStyle.DETAIL,
                    onBack = { handleBack() },
                ),
            ),
        )
        val body = paddedBody()
        if (captureState.loading) {
            body.addView(ProgressBar(context).apply {
                isIndeterminate = true
                tag = "reports.saved_captures.loading"
            })
        }
        captureState.historyError?.let { error ->
            body.addView(ui.text(error, 14f, color = HorizonTokens.CORAL).apply {
                tag = "reports.saved_captures.error"
            })
            body.addView(ui.space(8))
            body.addView(
                HorizonScreenChrome.buildSecondaryButton(context, "Retry", tag = "reports.saved_captures.retry") {
                    bluetooth.diagnostics.refreshHistory()
                },
            )
        }
        if (captureState.captures.isEmpty() && !captureState.loading && captureState.historyError == null) {
            body.addView(ui.text(context.getString(R.string.capture_empty), 15f, color = HorizonChromeColors.MUTED_INK).apply {
                tag = "reports.saved_captures.empty"
            })
        }
        captureState.captures.forEach { entry ->
            body.addView(HorizonScreenChrome.buildFlatRow(
                context,
                entry.recording?.advertisedName ?: entry.platformIdentifier,
                "${entry.eventCount} notifications · ${Formatter.formatShortFileSize(context, entry.storedBytes.toLong())}",
                leadingIcon = CutoutIcon(CutoutSymbol.SIGNAL, HorizonChromeColors.PEACH),
                showChevron = true,
                tag = "reports.saved_capture.${entry.liveCaptureId}",
            ) {
                reportAttachedCapture = entry
                reportObservationCount = 0
                screenMode = ScreenMode.REPORT_FORM
                render()
            }.apply {
                setPadding(0, ui.dp(11), 0, ui.dp(11))
            })
        }
        captureState.nextCursor?.let { cursor ->
            body.addView(ui.space(10))
            body.addView(
                ui.action(context.getString(R.string.capture_load_more)) {
                    bluetooth.diagnostics.refreshHistory(cursor)
                }.apply { isEnabled = !captureState.loading },
            )
        }
        content.addView(body)
    }

    private fun renderReportReview() {
        content.tag = "reports.review"
        content.addView(
            trackHeader(
                HorizonScreenChrome.buildHeader(
                    context,
                    "Review report",
                    if (reportSupport) "Device support · Private" else "App bug · Private",
                    HorizonHeaderStyle.DETAIL,
                    onBack = { handleBack() },
                ),
            ),
        )
        val body = paddedBody()
        body.addView(HorizonScreenChrome.buildSectionLabel(context, if (reportSupport) "Device notes" else "What happened"))
        body.addView(ui.text(reportDescription, 15f, color = HorizonChromeColors.INK).apply { tag = "reports.review.description" })
        if (reportExpected.isNotBlank() && !reportSupport) {
            body.addView(HorizonScreenChrome.buildSectionLabel(context, "Expected"))
            body.addView(ui.text(reportExpected, 15f, color = HorizonChromeColors.INK))
        }
        listOf("App and system" to "Included", "Bluetooth traffic" to if (reportAttachedCapture == null) "None" else "Included",
            "Location" to if (reportAttachedCapture == null) "Not included" else "See capture details",
            "Settings observations" to if (reportObservationCount == 0) "None" else "$reportObservationCount saved").forEach { (label, value) ->
            body.addView(HorizonScreenChrome.buildFlatRow(context, label, trailingText = value, trailingColor = HorizonChromeColors.PEACH, tag = "reports.review.${label.lowercase().replace(' ', '_')}").apply {
                setPadding(0, ui.dp(11), 0, ui.dp(11))
            })
        }
        reportAttachedCapture?.let { entry ->
            body.addView(ui.space(12))
            body.addView(ui.column().apply {
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
                setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
                addView(ui.text("Bluetooth capture · PEVCAP", 13f, true, HorizonChromeColors.PEACH))
                addView(ui.text("${entry.recording?.advertisedName ?: entry.platformIdentifier} · ${entry.eventCount} notifications · ${Formatter.formatShortFileSize(context, entry.storedBytes.toLong())}", 13f, color = HorizonChromeColors.MUTED_INK))
            })
        }
        body.addView(ui.space(12))
        body.addView(HorizonScreenChrome.buildInfoBox(context, "Cutout maintainers will see your report in a private ticket. The private capture may identify your device."))
        body.addView(ui.space(16))
        val sendLabel = if (reportAttachedCapture == null) "Send report" else "Send report and capture"
        body.addView(HorizonScreenChrome.buildPrimaryButton(context, sendLabel, tag = "reports.submit") {
            val entry = reportAttachedCapture
            if (entry != null) {
                val community = charging
                if (community != null) {
                    CaptureEvidenceDialog(
                        context,
                        community,
                        entry.submission.source,
                        pickScreenshots,
                        onReceiptConfirmed = {
                            bluetooth.diagnostics.deduplicateManagedCaptureFiles()
                            reportStatus?.text = context.getString(R.string.capture_sent_privately)
                        },
                        onStatusChanged = {
                            bluetooth.diagnostics.refreshHistory()
                        },
                    ).show()
                } else {
                    bluetooth.diagnostics.export(entry.liveCaptureId) { result ->
                        result.onSuccess { file ->
                            reportStatus?.text = ""
                            onShare(file)
                        }.onFailure { error ->
                            reportStatus?.text = error.message ?: context.getString(R.string.capture_error)
                        }
                    }
                }
            } else {
                reportStatus?.text = "Report submission is unavailable on this build. Your draft remains on this screen."
            }
        })
        body.addView(ui.text("Edit report", 14f, true, HorizonChromeColors.PEACH).apply {
            tag = "reports.edit"
            gravity = Gravity.CENTER
            setPadding(0, ui.dp(14), 0, ui.dp(8))
            isClickable = true
            setOnClickListener { screenMode = ScreenMode.REPORT_FORM; render() }
        })
        reportStatus = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
        body.addView(reportStatus)
        content.addView(body)
    }

    private class BluetoothSpectrumView(context: Context, private var buckets: LongArray) : View(context) {
        private val barPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = HorizonChromeColors.MINT }
        fun setBuckets(value: LongArray) {
            buckets = value.copyOf()
            invalidate()
        }
        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val width = width.toFloat()
            val height = height.toFloat()
            val gap = width / 120f
            val barWidth = (width - gap * 29f) / 30f
            val max = buckets.maxOrNull()?.coerceAtLeast(1L)?.toFloat() ?: 1f
            buckets.forEachIndexed { index, value ->
                val barHeight = height * .9f * value / max
                val left = index * (barWidth + gap)
                canvas.drawRoundRect(left, height - barHeight, left + barWidth, height, barWidth / 2f, barWidth / 2f, barPaint)
            }
        }
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), (24 * resources.displayMetrics.density).toInt())
        }
    }

    private fun renderHome() {
        content.tag = "captures.home"
        content.addView(
            trackHeader(
                HorizonScreenChrome.buildHeader(
                    context,
                    context.getString(R.string.captures),
                    context.getString(R.string.capture_subtitle),
                    HorizonHeaderStyle.DETAIL,
                ),
            ),
        )
        val body = paddedBody()

        val lifecycle = captureState.lifecycle
        val attempt = lifecycle.attempt
        val hasActiveAttempt = attempt != null && attempt.stage !in setOf(MobileCaptureStageDto.SAVED, MobileCaptureStageDto.FAILED)
        if (hasActiveAttempt && attempt != null) {
            val activeSheet = ui.column().apply {
                tag = "captures.active.card"
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 16f)
                setPadding(ui.dp(16), ui.dp(16), ui.dp(16), ui.dp(16))
            }
            val stage = stageLabel(attempt.stage)
            val isRecording = attempt.stage == MobileCaptureStageDto.RECORDING
            activeSheet.addView(
                ui.text(
                    "●  $stage",
                    14f,
                    true,
                    if (isRecording) HorizonChromeColors.MINT else HorizonChromeColors.PEACH,
                ).apply { tag = "captures.active.stage" },
            )
            activeSheet.addView(ui.space(12))
            val timeLabel = ui.text(formatElapsed(activeElapsedSeconds()), 24f, true, HorizonChromeColors.PEACH).apply {
                tag = "captures.active.time"
            }
            activeTimeLabel = timeLabel
            activeSheet.addView(
                ui.row().apply {
                    setPadding(0, 0, 0, ui.dp(14))
                    foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                    addView(
                        ui.column().apply {
                            addView(ui.text(context.getString(R.string.capture_time_label), 12f, color = HorizonChromeColors.MUTED_INK))
                            addView(timeLabel)
                        },
                        LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                    )
                    addView(
                        ui.column().apply {
                            gravity = Gravity.END
                            addView(ui.text("Notifications", 12f, color = HorizonChromeColors.MUTED_INK))
                            addView(ui.text(captureState.notificationCount.toString(), 24f, true, HorizonChromeColors.INK))
                        },
                    )
                },
            )
            if (isRecording) {
                activeSheet.addView(ui.space(12))
                activeSheet.addView(
                    BluetoothSpectrumView(context, spectrumBuckets.copyOf()).apply {
                        activeSpectrumView = this
                    },
                )
                activeSheet.addView(ui.space(4))
                activeSheet.addView(ui.text("Bluetooth activity · Last 30 seconds", 12f, color = HorizonChromeColors.MUTED_INK))
            }
            captureState.deviceName?.takeIf(String::isNotBlank)?.let {
                activeSheet.addView(ui.space(10))
                activeSheet.addView(ui.text(it, 15f, true, HorizonChromeColors.INK))
            }
            captureState.fileName?.let { activeSheet.addView(ui.text(it, 13f, color = HorizonChromeColors.MUTED_INK)) }
            captureState.note?.takeIf(String::isNotBlank)?.let { activeSheet.addView(ui.text(it, 14f, color = HorizonChromeColors.MUTED_INK)) }
            captureState.writerStatus?.let { status ->
                activeSheet.addView(
                    ui.text(
                        context.getString(
                            R.string.capture_writer_status,
                            status.queuedMessages.toString(),
                            Formatter.formatShortFileSize(context, status.bytesWritten.toLong()),
                        ),
                        13f,
                        color = HorizonChromeColors.MUTED_INK,
                    ),
                )
                activeSheet.addView(
                    ui.text(
                        context.getString(R.string.capture_notification_count, captureState.notificationCount.toString()),
                        13f,
                        color = HorizonChromeColors.MUTED_INK,
                    ),
                )
                status.lastError?.let { activeSheet.addView(ui.text(it, 14f, color = HorizonTokens.CORAL)) }
            }
            body.addView(activeSheet, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            body.addView(ui.space(8))
            body.addView(
                HorizonScreenChrome.buildFlatRow(
                    context = context,
                    title = context.getString(R.string.capture_settings_worksheet_title),
                    subtitle = if (activeObservations.isEmpty()) {
                        context.getString(R.string.capture_add_observation_hint)
                    } else {
                        context.getString(R.string.capture_observations_count, activeObservations.size)
                    },
                    leadingIcon = CutoutIcon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH),
                    showChevron = true,
                    showBottomDivider = true,
                    tag = "captures.active.record-settings",
                ) {
                    settingsReturnMode = ScreenMode.HOME
                    screenMode = ScreenMode.RECORD_SETTINGS_WORKSHEET
                    render()
                }.apply {
                    setPadding(0, ui.dp(12), 0, ui.dp(12))
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            if (activeObservations.isNotEmpty()) {
                body.addView(ui.space(6))
                activeObservations.forEach { entry ->
                    body.addView(
                        ui.text("${entry.settingTitle}: ${entry.observedValue}", 13f, color = HorizonChromeColors.MUTED_INK),
                    )
                }
            }
            if (attempt.origin == MobileCaptureOriginDto.MANUAL &&
                attempt.stage in setOf(MobileCaptureStageDto.RECORDING, MobileCaptureStageDto.SAVE_FAILED)
            ) {
                body.addView(ui.space(12))
                val actionLabel = if (attempt.stage == MobileCaptureStageDto.SAVE_FAILED) {
                    R.string.capture_retry_save
                } else {
                    R.string.capture_stop
                }
                body.addView(
                    ui.action(context.getString(actionLabel), primary = true) {
                        bluetooth.finishManualCapture { admitted ->
                            if (!admitted) Toast.makeText(context, R.string.capture_save_failed, Toast.LENGTH_LONG).show()
                            refresh()
                        }
                    }.apply {
                        tag = "captures.active.stop"
                        minHeight = ui.dp(52)
                        minimumHeight = ui.dp(52)
                    },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
            } else if (attempt.origin == MobileCaptureOriginDto.AUTOMATIC) {
                body.addView(ui.space(8))
                body.addView(ui.text(context.getString(R.string.capture_automatic_description), 13f, color = HorizonChromeColors.MUTED_INK))
            }
            body.addView(ui.space(10))
            body.addView(HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.capture_leave_note)))
            if (attempt.stage == MobileCaptureStageDto.RECORDING) {
                renderHandler.postDelayed(elapsedTicker, 1000L)
            }
        } else {
            body.addView(
                ui.action(context.getString(R.string.capture_manual_new), primary = true) {
                    runWithBluetooth { chooseDevice(lifecycle) }
                }.apply {
                    tag = "captures.manual.start"
                    minHeight = ui.dp(52)
                    minimumHeight = ui.dp(52)
                    isEnabled = canStartManual(lifecycle)
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            if (!lifecycle.canStart) {
                val statusText = attempt?.stage?.let(::stageLabel)
                    ?: context.getString(R.string.capture_not_admitted)
                body.addView(ui.space(6))
                body.addView(ui.text(statusText, 14f, color = HorizonChromeColors.MUTED_INK))
            }
        }

        (captureState.error ?: captureState.historyError ?: captureState.managedCaptureCleanupError)?.let { message ->
            body.addView(ui.space(12))
            body.addView(ui.text(message, 14f, color = HorizonTokens.CORAL))
        }

        sectionIn(body, context.getString(R.string.capture_saved_on_phone)) {
            charging?.let { community ->
                addView(
                    ui.action(context.getString(R.string.capture_batch_review), primary = false) {
                        val existing = batchReview?.takeIf { it.retainsReview }
                        if (existing != null) {
                            existing.show()
                        } else {
                            val dialog = CaptureSubmissionBatchDialog(
                                context = context,
                                charging = community,
                                directories = listOf(
                                    File(context.filesDir, "DiagnosticCaptures"),
                                    File(context.cacheDir, "diagnostic-exports"),
                                ),
                                onFinished = { receiptConfirmed ->
                                    if (receiptConfirmed) bluetooth.diagnostics.deduplicateManagedCaptureFiles()
                                    bluetooth.diagnostics.refreshHistory()
                                },
                            )
                            batchReview = dialog
                            dialog.show()
                        }
                    }.apply { tag = "captures.batch.review" },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        bottomMargin = ui.dp(8)
                    },
                )
            }
            if (captureState.loading) addView(ProgressBar(context).apply { isIndeterminate = true })
            if (captureState.captures.isEmpty() && !captureState.loading) {
                addView(ui.text(context.getString(R.string.capture_empty), 15f, color = HorizonChromeColors.MUTED_INK))
            }
            captureState.captures.forEach { entry ->
                addView(historyRow(entry))
            }
            captureState.nextCursor?.let {
                addView(
                    ui.action(context.getString(R.string.capture_load_more)) {
                        bluetooth.diagnostics.refreshHistory(it)
                    }.apply { isEnabled = !captureState.loading },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
            }
            addView(ui.space(14))
            addView(HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.capture_privacy_summary)))
        }
        if (captureState.sessionArtifacts.isNotEmpty()) {
            sectionIn(body, context.getString(R.string.capture_this_session)) {
                captureState.sessionArtifacts.asReversed().forEach { artifact ->
                    val artifactRow = ui.column().apply {
                        setPadding(0, ui.dp(12), 0, ui.dp(12))
                        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                    }
                    artifactRow.addView(
                        ui.text(
                            artifact.deviceName?.takeIf(String::isNotBlank)
                                ?: context.getString(R.string.capture_untitled),
                            16f,
                            true,
                            HorizonChromeColors.INK,
                        ),
                    )
                    artifact.description?.takeIf(String::isNotBlank)?.let {
                        artifactRow.addView(ui.text(it, 13f, color = HorizonChromeColors.MUTED_INK))
                    }
                    artifactRow.addView(
                        ui.text(
                            context.getString(
                                R.string.capture_writer_status,
                                artifact.status.queuedMessages.toString(),
                                Formatter.formatShortFileSize(context, artifact.status.bytesWritten.toLong()),
                            ),
                            13f,
                            color = HorizonChromeColors.MUTED_INK,
                        ),
                    )
                    artifactRow.addView(
                        ui.text(
                            context.getString(R.string.capture_notification_count, artifact.notificationCount.toString()),
                            13f,
                            color = HorizonChromeColors.MUTED_INK,
                        ),
                    )
                    artifact.error?.let { artifactRow.addView(ui.text(it, 13f, color = HorizonChromeColors.PEACH)) }
                    artifactRow.addView(
                        ui.action(context.getString(R.string.capture_share)) {
                            bluetooth.diagnostics.exportSessionArtifact(artifact) { result ->
                                result.onSuccess(onShare).onFailure {
                                    Toast.makeText(
                                        context,
                                        it.message ?: context.getString(R.string.capture_error),
                                        Toast.LENGTH_LONG,
                                    ).show()
                                }
                            }
                        }.apply { tag = "captures.session.${artifact.id}.share" },
                        LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            topMargin = ui.dp(8)
                        },
                    )
                    addView(artifactRow)
                }
            }
        }
        content.addView(body)
    }

    private fun renderNewCaptureWorksheet() {
        val device = draftDevice ?: run {
            screenMode = ScreenMode.HOME
            renderHome()
            return
        }
        val deviceTitle = device.advertisedName?.takeIf(String::isNotBlank) ?: device.name
        content.tag = "captures.worksheet"
        val worksheetHeader = trackHeader(
            HorizonScreenChrome.buildHeader(
                context,
                context.getString(R.string.capture_new_title),
                deviceTitle,
                HorizonHeaderStyle.DETAIL,
                onBack = {
                    worksheetError = null
                    val returnToReport = reportCaptureRequested
                    clearReportCaptureRequest()
                    screenMode = if (returnToReport) ScreenMode.REPORT_FORM else ScreenMode.HOME
                    render()
                },
            ),
        )
        worksheetHeader.subtitleView.tag = "captures.worksheet.device"
        content.addView(worksheetHeader)

        val body = paddedBody()
        body.addView(HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.capture_stay_on_phone_note)))
        body.addView(ui.space(8))
        body.addView(pairRow("Format", "PEVCAP"))
        body.addView(pairRow("Destination", "This phone"))
        body.addView(pairRow(context.getString(R.string.capture_status_label), context.getString(R.string.capture_ready_status)))

        val subtitlePrompt = if (stagedObservations.isEmpty()) {
            context.getString(R.string.capture_add_observation_hint)
        } else {
            context.getString(R.string.capture_observations_count, stagedObservations.size)
        }
        val recordSettingsRow = ui.row().apply {
            tag = "captures.worksheet.record_settings"
            minimumHeight = ui.dp(54)
            setPadding(0, ui.dp(12), 0, ui.dp(12))
            background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            isClickable = true
            isFocusable = true
            setOnClickListener {
                settingsReturnMode = ScreenMode.NEW_CAPTURE_WORKSHEET
                screenMode = ScreenMode.RECORD_SETTINGS_WORKSHEET
                render()
            }
            addView(
                ui.icon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH, 22),
                LinearLayout.LayoutParams(ui.dp(24), ui.dp(24)).apply { marginEnd = ui.dp(14) },
            )
            addView(
                ui.column().apply {
                    addView(ui.text(context.getString(R.string.capture_settings_worksheet_title), 16f, false, HorizonChromeColors.INK))
                    addView(
                        ui.text(subtitlePrompt, 13f, color = HorizonChromeColors.MUTED_INK).apply {
                            tag = "captures.worksheet.observations_count"
                            setPadding(0, ui.dp(3), 0, 0)
                        },
                    )
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            addView(ui.text("›", 24f, color = HorizonChromeColors.MUTED_INK).apply { setPadding(ui.dp(10), 0, 0, 0) })
        }
        body.addView(recordSettingsRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        if (stagedObservations.isNotEmpty()) {
            body.addView(ui.space(6))
            stagedObservations.forEach { entry ->
                body.addView(ui.text("${entry.settingTitle}: ${entry.observedValue}", 13f, color = HorizonChromeColors.MUTED_INK))
            }
        }
        body.addView(ui.space(14))

        val noteInput = EditText(context).apply {
            tag = "captures.worksheet.note"
            hint = context.getString(R.string.capture_description)
            setTextColor(HorizonChromeColors.INK)
            setHintTextColor(HorizonChromeColors.MUTED_INK)
            background = HorizonScreenChrome.roundedDrawable(
                context,
                HorizonChromeColors.INPUT_FILL,
                HorizonChromeColors.INPUT_BORDER,
                radiusDp = 12f,
                strokeDp = 1f,
            )
            setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            minLines = 2
            maxLines = 4
            setText(draftNote)
            setSelection(text.length)
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    draftNote = s?.toString().orEmpty()
                }

                override fun afterTextChanged(s: Editable?) = Unit
            })
        }
        body.addView(noteInput, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        worksheetError?.let { err ->
            body.addView(ui.space(10))
            body.addView(ui.text(err, 14f, color = HorizonTokens.CORAL).apply { tag = "captures.worksheet.error" })
        }
        body.addView(ui.space(16))
        body.addView(
            HorizonScreenChrome.buildPrimaryButton(context, context.getString(R.string.capture_start), tag = "captures.worksheet.start") {
                startWorksheetCapture()
            }.apply { isEnabled = !startingCapture },
        )
        body.addView(ui.space(10))
        body.addView(
            HorizonScreenChrome.buildSecondaryButton(context, context.getString(R.string.cancel), tag = "captures.worksheet.cancel") {
                worksheetError = null
                val returnToReport = reportCaptureRequested
                clearReportCaptureRequest()
                screenMode = if (returnToReport) ScreenMode.REPORT_FORM else ScreenMode.HOME
                render()
            },
        )
        content.addView(body)
    }

    private fun renderRecordSettingsWorksheet() {
        val deviceName = draftDevice?.let { it.advertisedName?.takeIf(String::isNotBlank) ?: it.name }
            ?: captureState.deviceName?.takeIf(String::isNotBlank)
            ?: context.getString(R.string.capture_untitled)

        content.tag = "captures.settings.worksheet"
        content.addView(
            trackHeader(
                HorizonScreenChrome.buildHeader(
                    context,
                    context.getString(R.string.capture_settings_worksheet_title),
                    deviceName,
                    HorizonHeaderStyle.DETAIL,
                    onBack = {
                        settingsError = null
                        screenMode = settingsReturnMode
                        render()
                    },
                ),
            ),
        )

        val body = paddedBody()

        if (catalogs.isNotEmpty()) {
            settingsProfileIndex = settingsProfileIndex.coerceIn(0, catalogs.lastIndex)
            body.addView(ui.text(context.getString(R.string.capture_settings_profile_label), 13f, color = HorizonChromeColors.MUTED_INK))
            body.addView(ui.space(6))
            val profileSpinner = Spinner(context).apply {
                tag = "captures.settings.profile"
                background = HorizonScreenChrome.roundedDrawable(
                    context,
                    HorizonChromeColors.INPUT_FILL,
                    HorizonChromeColors.INPUT_BORDER,
                    radiusDp = 12f,
                    strokeDp = 1f,
                )
                setPadding(ui.dp(10), ui.dp(6), ui.dp(10), ui.dp(6))
                adapter = ArrayAdapter(context, android.R.layout.simple_spinner_dropdown_item, catalogs.map { it.model })
                setSelection(settingsProfileIndex)
                onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                    override fun onNothingSelected(parent: AdapterView<*>?) = Unit
                    override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, id: Long) {
                        if (settingsProfileIndex != position) {
                            settingsProfileIndex = position
                            settingsFieldIndex = 0
                            render()
                        }
                    }
                }
            }
            body.addView(profileSpinner, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            body.addView(ui.space(12))

            val catalog = catalogs[settingsProfileIndex]
            val fieldLabels = catalog.fields.map { ui.label(it.labelKey) }
            if (fieldLabels.isNotEmpty()) {
                settingsFieldIndex = settingsFieldIndex.coerceIn(0, fieldLabels.lastIndex)
                body.addView(ui.text(context.getString(R.string.capture_settings_setting_label), 13f, color = HorizonChromeColors.MUTED_INK))
                body.addView(ui.space(6))
                val fieldSpinner = Spinner(context).apply {
                    tag = "captures.settings.field"
                    background = HorizonScreenChrome.roundedDrawable(
                        context,
                        HorizonChromeColors.INPUT_FILL,
                        HorizonChromeColors.INPUT_BORDER,
                        radiusDp = 12f,
                        strokeDp = 1f,
                    )
                    setPadding(ui.dp(10), ui.dp(6), ui.dp(10), ui.dp(6))
                    adapter = ArrayAdapter(context, android.R.layout.simple_spinner_dropdown_item, fieldLabels)
                    setSelection(settingsFieldIndex)
                    onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                        override fun onNothingSelected(parent: AdapterView<*>?) = Unit
                        override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, id: Long) {
                            settingsFieldIndex = position
                        }
                    }
                }
                body.addView(fieldSpinner, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                body.addView(ui.space(12))
            }
        }

        val sources = MobileCaptureObservationSourceDto.values().toList()
        body.addView(ui.text(context.getString(R.string.capture_settings_source_label), 13f, color = HorizonChromeColors.MUTED_INK))
        body.addView(ui.space(6))
        val sourceSpinner = Spinner(context).apply {
            tag = "captures.settings.source"
            background = HorizonScreenChrome.roundedDrawable(
                context,
                HorizonChromeColors.INPUT_FILL,
                HorizonChromeColors.INPUT_BORDER,
                radiusDp = 12f,
                strokeDp = 1f,
            )
            setPadding(ui.dp(10), ui.dp(6), ui.dp(10), ui.dp(6))
            adapter = ArrayAdapter(
                context,
                android.R.layout.simple_spinner_dropdown_item,
                sources.map(::observationSourceLabel),
            )
            setSelection(sources.indexOf(settingsSource).coerceAtLeast(0))
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onNothingSelected(parent: AdapterView<*>?) = Unit
                override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, id: Long) {
                    settingsSource = sources[position]
                }
            }
        }
        body.addView(sourceSpinner, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        body.addView(ui.space(12))

        body.addView(ui.text(context.getString(R.string.capture_settings_observed_value_label), 13f, color = HorizonChromeColors.MUTED_INK))
        body.addView(ui.space(6))
        body.addView(
            EditText(context).apply {
                tag = "captures.settings.value"
                hint = context.getString(R.string.capture_settings_observed_value_label)
                setTextColor(HorizonChromeColors.INK)
                setHintTextColor(HorizonChromeColors.MUTED_INK)
                background = HorizonScreenChrome.roundedDrawable(
                    context,
                    HorizonChromeColors.INPUT_FILL,
                    HorizonChromeColors.INPUT_BORDER,
                    radiusDp = 12f,
                    strokeDp = 1f,
                )
                setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
                setSingleLine(true)
                setText(settingsObservedValue)
                setSelection(text.length)
                addTextChangedListener(object : TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                        settingsObservedValue = s?.toString().orEmpty()
                    }

                    override fun afterTextChanged(s: Editable?) = Unit
                })
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        body.addView(ui.space(12))

        body.addView(ui.text(context.getString(R.string.capture_settings_notes_label), 13f, color = HorizonChromeColors.MUTED_INK))
        body.addView(ui.space(6))
        body.addView(
            EditText(context).apply {
                tag = "captures.settings.notes"
                hint = context.getString(R.string.capture_settings_notes_label)
                setTextColor(HorizonChromeColors.INK)
                setHintTextColor(HorizonChromeColors.MUTED_INK)
                background = HorizonScreenChrome.roundedDrawable(
                    context,
                    HorizonChromeColors.INPUT_FILL,
                    HorizonChromeColors.INPUT_BORDER,
                    radiusDp = 12f,
                    strokeDp = 1f,
                )
                setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
                minLines = 2
                maxLines = 4
                setText(settingsNotes)
                setSelection(text.length)
                addTextChangedListener(object : TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                        settingsNotes = s?.toString().orEmpty()
                    }

                    override fun afterTextChanged(s: Editable?) = Unit
                })
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        settingsError?.let { err ->
            body.addView(ui.space(10))
            body.addView(ui.text(err, 14f, color = HorizonTokens.CORAL).apply { tag = "captures.settings.error" })
        }
        body.addView(ui.space(16))
        body.addView(
            ui.action(context.getString(R.string.capture_settings_return), primary = true) {
                saveSettingsObservation()
            }.apply {
                tag = "captures.settings.save"
                minHeight = ui.dp(52)
                minimumHeight = ui.dp(52)
                isEnabled = !savingSettingsObservation
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        body.addView(ui.space(10))
        body.addView(
            HorizonScreenChrome.buildSecondaryButton(context, context.getString(R.string.cancel), tag = "captures.settings.cancel") {
                settingsError = null
                screenMode = settingsReturnMode
                render()
            },
        )
        content.addView(body)
    }

    internal fun startWorksheetCapture() {
        val device = draftDevice ?: return
        val lifecycle = captureState.lifecycle
        if (!canStartManual(lifecycle, device.id)) {
            worksheetError = context.getString(R.string.capture_start_failed)
            render()
            return
        }
        val ensure = onEnsureBluetooth
        if (ensure != null && (!bluetooth.hasPermissions() || !bluetooth.isEnabled())) {
            ensure { startWorksheetCapture() }
            return
        }
        startingCapture = true
        worksheetError = null
        render()
        bluetooth.startManualCapture(device.id, stagedObservationSummary(), draftNote) { started ->
            startingCapture = false
            if (!started) {
                // Keep typed notes and staged observations intact when starting fails.
                worksheetError = context.getString(R.string.capture_start_failed)
                render()
            } else {
                activeObservations.clear()
                activeObservations.addAll(stagedObservations)
                stagedObservations.clear()
                draftDevice = null
                draftNote = ""
                worksheetError = null
                if (reportCaptureRequested) {
                    reportCaptureBaselineIds = captureState.captures.mapTo(HashSet()) { it.liveCaptureId }
                    reportCaptureTargetGeneration = captureState.lifecycle.attempt?.generation
                    reportSavedObservationSnapshot = null
                    reportCaptureAwaitingHistory = false
                    reportCaptureStopping = false
                    screenMode = ScreenMode.REPORT_CAPTURE
                } else {
                    screenMode = ScreenMode.HOME
                }
                render()
            }
            refresh()
        }
    }

    internal fun saveSettingsObservation(): Boolean {
        val trimmedValue = settingsObservedValue.trim()
        if (trimmedValue.isEmpty()) {
            settingsError = context.getString(R.string.capture_settings_value_required)
            render()
            return false
        }
        val catalog = catalogs.getOrNull(settingsProfileIndex)
        val field = catalog?.fields?.getOrNull(settingsFieldIndex)
        val settingTitle = field?.let { ui.label(it.labelKey) }
            ?: context.getString(R.string.capture_settings_setting_label)
        val entry = RecordedSettingEntry(
            settingTitle = settingTitle,
            observedValue = trimmedValue,
            notes = settingsNotes.trim(),
            source = settingsSource,
        )

        val targetGeneration = captureState.lifecycle.attempt?.generation
        val recordingActive = captureState.lifecycle.attempt?.stage == MobileCaptureStageDto.RECORDING
        val recorder = onRecordSettingsObservation
        if (recordingActive && recorder != null && catalog != null && field != null) {
            val draft = MobileCaptureSettingsDraftDto(
                profile = MobileCaptureResearchProfileDto(
                    profileId = catalog.profileId,
                    pevCategory = catalog.pevCategory,
                    model = catalog.model,
                    firmware = null,
                    selection = MobileCaptureResearchProfileSelectionDto.MANUAL,
                ),
                observedAtMs = null,
                source = settingsSource,
                values = listOf(
                    MobileCaptureSettingObservationValueDto(
                        settingId = field.id,
                        value = MobileCaptureObservedValueDto.Entered(trimmedValue),
                        unit = field.unitHint,
                        note = settingsNotes.trim().takeIf(String::isNotEmpty),
                    ),
                ),
                note = settingsNotes.trim().takeIf(String::isNotEmpty),
            )
            savingSettingsObservation = true
            settingsError = null
            render()
            recorder(draft) { result ->
                if (disposed) return@recorder
                savingSettingsObservation = false
                result.onSuccess {
                    val currentAttempt = captureState.lifecycle.attempt
                    val sameActiveCapture =
                        currentAttempt?.stage == MobileCaptureStageDto.RECORDING &&
                            currentAttempt.generation == targetGeneration
                    if (sameActiveCapture) {
                        activeObservations += entry
                    }
                    settingsObservedValue = ""
                    settingsNotes = ""
                    settingsError = null
                    if (screenMode == ScreenMode.RECORD_SETTINGS_WORKSHEET) {
                        screenMode = if (settingsReturnMode == ScreenMode.REPORT_CAPTURE && !sameActiveCapture) {
                            ScreenMode.REPORT_FORM
                        } else {
                            settingsReturnMode
                        }
                    }
                    render()
                }.onFailure { err ->
                    settingsError = err.message ?: context.getString(R.string.capture_error)
                    render()
                }
            }
            return true
        }

        if (recordingActive) {
            activeObservations += entry
        } else {
            stagedObservations += entry
        }
        settingsObservedValue = ""
        settingsNotes = ""
        settingsError = null
        screenMode = settingsReturnMode
        render()
        return true
    }

    private fun stagedObservationSummary(): String? = stagedObservations.takeIf { it.isNotEmpty() }
        ?.joinToString("; ") { "${it.settingTitle}=${it.observedValue}" }

    private fun observationSourceLabel(source: MobileCaptureObservationSourceDto): String = when (source) {
        MobileCaptureObservationSourceDto.WHEEL_DISPLAY -> context.getString(R.string.capture_settings_source_wheel)
        MobileCaptureObservationSourceDto.MANUFACTURER_APP -> context.getString(R.string.capture_settings_source_app)
        MobileCaptureObservationSourceDto.OTHER -> context.getString(R.string.capture_settings_source_other)
    }

    private fun activeElapsedSeconds(): Long {
        val started = activeStartedElapsedMs ?: return 0L
        return ((SystemClock.elapsedRealtime() - started) / 1000L).coerceAtLeast(0L)
    }

    private fun formatElapsed(seconds: Long): String =
        String.format(Locale.getDefault(), "%02d:%02d", seconds / 60L, seconds % 60L)

    private fun paddedBody(): LinearLayout = ui.column().apply {
        setPadding(ui.dp(20), ui.dp(8), ui.dp(20), ui.dp(24))
    }

    private fun pairRow(label: String, value: String): View = ui.row().apply {
        minimumHeight = ui.dp(48)
        setPadding(0, ui.dp(10), 0, ui.dp(10))
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        addView(ui.text(label, 15f, color = HorizonChromeColors.INK), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(ui.text(value, 14f, true, HorizonChromeColors.PEACH))
    }

    private fun sectionIn(container: LinearLayout, title: String, build: LinearLayout.() -> Unit) {
        val block = ui.column().apply {
            addView(HorizonScreenChrome.buildSectionLabel(context, title).apply { isAccessibilityHeading = true })
            addView(
                ui.column().apply {
                    setBackgroundColor(HorizonChromeColors.CANVAS)
                    build()
                },
            )
        }
        container.addView(block)
    }

    private fun stageLabel(stage: MobileCaptureStageDto): String = when (stage) {
        MobileCaptureStageDto.STARTING -> context.getString(R.string.capture_starting)
        MobileCaptureStageDto.RECORDING -> context.getString(R.string.capture_recording)
        MobileCaptureStageDto.SAVING, MobileCaptureStageDto.FINALIZING -> context.getString(R.string.capture_saving)
        MobileCaptureStageDto.SAVE_FAILED, MobileCaptureStageDto.FAILED -> context.getString(R.string.capture_failed)
        MobileCaptureStageDto.SAVED -> context.getString(R.string.capture_recent)
    }

    internal fun historyRow(entry: MobileLiveCaptureHistoryEntryDto): View {
        val row = ui.column().apply {
            setPadding(0, ui.dp(12), 0, ui.dp(12))
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        }
        val started = Date(entry.startedAtMilliseconds.toLong())
        val formattedDate = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(started)
        val sizeText = Formatter.formatShortFileSize(context, entry.storedBytes.toLong())
        val header = ui.row().apply {
            gravity = Gravity.TOP
            addView(
                ui.icon(CutoutSymbol.SIGNAL, HorizonChromeColors.PEACH, 20),
                LinearLayout.LayoutParams(ui.dp(22), ui.dp(22)).apply {
                    topMargin = ui.dp(2)
                    marginEnd = ui.dp(12)
                },
            )
            addView(
                ui.column().apply {
                    addView(ui.text(entry.recording?.advertisedName ?: entry.platformIdentifier, 16f, true, HorizonChromeColors.INK))
                    addView(
                        ui.text(
                            "$formattedDate · ${entry.eventCount} events · $sizeText",
                            13f,
                            color = HorizonChromeColors.MUTED_INK,
                        ).apply { setPadding(0, ui.dp(3), 0, 0) },
                    )
                    if (entry.interrupted) {
                        addView(
                            ui.text(context.getString(R.string.capture_interrupted), 13f, true, HorizonTokens.AMBER).apply {
                                setPadding(0, ui.dp(3), 0, 0)
                            },
                        )
                    } else {
                        addView(
                            ui.text(
                                when (entry.integrity) {
                                    MobileCaptureIntegrityDto.Complete -> context.getString(R.string.capture_complete)
                                    is MobileCaptureIntegrityDto.Incomplete -> context.getString(R.string.capture_incomplete)
                                    MobileCaptureIntegrityDto.Unknown -> context.getString(R.string.capture_integrity_unknown)
                                },
                                13f,
                                color = HorizonChromeColors.MUTED_INK,
                            ).apply { setPadding(0, ui.dp(3), 0, 0) },
                        )
                    }
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
        }
        row.addView(header)

        val badge = captureHistorySendBadge(entry.submission.status)
        if (badge != null) {
            val sentLabel = when (badge) {
                MobileCaptureHistoryBadge.LOCAL_DELETED -> R.string.capture_sent_local_deleted
                MobileCaptureHistoryBadge.SENT -> R.string.capture_sent_privately
            }
            row.addView(
                ui.row().apply {
                    setPadding(ui.dp(34), ui.dp(8), 0, 0)
                    addView(
                        ui.icon(CutoutSymbol.CHECK, HorizonTokens.MINT, 16).apply {
                            tag = "captures.history.${entry.liveCaptureId}.sent.icon"
                            contentDescription = context.getString(sentLabel)
                        },
                        LinearLayout.LayoutParams(ui.dp(16), ui.dp(16)).apply { marginEnd = ui.dp(6) },
                    )
                    addView(
                        ui.text(context.getString(sentLabel), 13f, true, HorizonTokens.MINT)
                            .apply { tag = "captures.history.${entry.liveCaptureId}.sent" },
                    )
                },
            )
        }

        val actions = ui.row().apply {
            setPadding(ui.dp(34), ui.dp(10), 0, 0)
        }
        charging?.let { community ->
            actions.addView(
                ui.action(context.getString(R.string.capture_review_private_send), primary = true) {
                    CaptureEvidenceDialog(
                        context,
                        community,
                        entry.submission.source,
                        pickScreenshots,
                        onReceiptConfirmed = {
                            bluetooth.diagnostics.deduplicateManagedCaptureFiles()
                        },
                        onStatusChanged = {
                            bluetooth.diagnostics.refreshHistory()
                        },
                    ).show()
                }.apply {
                    tag = "captures.history.${entry.liveCaptureId}.notes"
                    textSize = 14f
                    minHeight = ui.dp(44)
                    minimumHeight = ui.dp(44)
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginEnd = ui.dp(8)
                },
            )
        }
        actions.addView(
            ui.action(context.getString(R.string.capture_share), primary = false) {
                bluetooth.diagnostics.export(entry.liveCaptureId) { result ->
                    result.onSuccess(onShare).onFailure {
                        Toast.makeText(
                            context,
                            it.message ?: context.getString(R.string.capture_error),
                            Toast.LENGTH_LONG,
                        ).show()
                    }
                }
            }.apply {
                tag = "captures.history.${entry.liveCaptureId}.share"
                textSize = 14f
                minHeight = ui.dp(44)
                minimumHeight = ui.dp(44)
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        row.addView(actions)
        return row
    }

    internal fun openNewCaptureWorksheet(device: NearbyPev) {
        draftDevice = device
        worksheetError = null
        screenMode = ScreenMode.NEW_CAPTURE_WORKSHEET
        render()
    }

    private fun chooseDevice(lifecycle: MobileCaptureLifecycleSnapshotDto) {
        if (!canStartManual(lifecycle)) return
        val connectedId = connectedCapturePlatformIdentifier()
        val connectedCandidate = connectedId?.let { id ->
            bleState.devices.firstOrNull { it.id == id } ?: NearbyPev(
                id = id,
                name = bleState.session?.identity?.model ?: context.getString(R.string.connected),
                rssi = 0,
                suggested = false,
                advertisedName = bleState.session?.identity?.model,
            )
        }
        val candidates = (bleState.devices + listOfNotNull(connectedCandidate)).distinctBy(NearbyPev::id).filter { item ->
            item.id.isNotBlank() && (connectedId == null || item.id == connectedId)
        }
        if (candidates.isEmpty()) {
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context)
                    .setMessage(R.string.capture_no_devices)
                    .setPositiveButton(R.string.capture_scan) { _, _ -> requestBluetoothOrScan() }
                    .setNegativeButton(android.R.string.cancel, null),
            )
            return
        }
        val labels = candidates.map { item ->
            val name = item.advertisedName?.takeIf(String::isNotBlank) ?: item.name
            "$name  ·  ${item.id.takeLast(8)}"
        }.toTypedArray()
        HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setTitle(R.string.capture_choose_device)
                .setItems(labels) { _, which -> openNewCaptureWorksheet(candidates[which]) }
                .setNegativeButton(android.R.string.cancel, null),
        )
    }

    private fun requestBluetoothOrScan() {
        runWithBluetooth { bluetooth.scan() }
    }

    private fun connectedCapturePlatformIdentifier(): String? =
        bleState.session?.connection?.takeIf {
            it.transport == MobileConnectionTransportStateDto.CONNECTED &&
                it.readiness == MobileConnectionReadinessDto.VERIFIED
        }?.token?.platformIdentifier

    private fun canStartManual(
        lifecycle: MobileCaptureLifecycleSnapshotDto,
        platformId: String? = null,
    ): Boolean {
        if (!captureState.ready || !lifecycle.canStart) return false
        val connectedId = connectedCapturePlatformIdentifier()
        return when {
            connectedId != null -> platformId == null || platformId == connectedId
            bleState.phase == NativePhase.IDLE -> true
            else -> false
        }
    }
}

internal data class CaptureBatchCandidate(
    val sourceArtifactId: String,
    val sourceKind: String,
    val displayName: String?,
    val eligible: Boolean,
    val skipReason: String?,
    val origin: String,
    val integrity: String,
    val sourceBytes: ULong,
    val sourceSha256: String?,
    val transferBytes: ULong?,
    val transferSha256: String?,
    val categories: List<String>,
    val noteBytes: ULong,
    val screenshotCount: UInt,
    val receipt: String?,
    val checking: Boolean = false,
)

internal data class CaptureBatchProgress(
    val sourceArtifactId: String,
    val phase: MobileCaptureSubmissionBatchItemPhaseDto,
    val message: String,
    val total: ULong,
    val sent: ULong,
    val cleaned: ULong,
    val failed: ULong,
    val skipped: ULong,
    val cancelled: ULong,
    val current: ULong,
)

internal data class CaptureBatchSummary(
    val sent: ULong,
    val cleaned: ULong,
    val failed: ULong,
    val skipped: ULong,
    val cancelled: ULong,
    val failedSourceArtifactIds: List<String>,
    val pendingCleanupSourceArtifactIds: List<String>,
)

/** The Rust adapter owns inventory, send ordering, receipt validation and cleanup. */
internal interface CaptureSubmissionBatchOperations {
    fun review(completed: (Result<List<CaptureBatchCandidate>>) -> Unit)
    fun reviewIncremental(
        onCandidate: (CaptureBatchCandidate) -> Unit,
        completed: (Result<List<CaptureBatchCandidate>>) -> Unit,
    ) {
        review(completed)
    }

    fun sendSelected(
        sourceArtifactIds: List<String>,
        progress: (CaptureBatchProgress) -> Unit,
        completed: (Result<CaptureBatchSummary>) -> Unit,
    )

    fun requestCancel()

    /** False when no review is running. The caller then sends the finished plan. */
    fun commitSendAll(progress: (CaptureBatchProgress) -> Unit): Boolean = false

    fun takeCommittedSummary(): CaptureBatchSummary? = null
}

internal class CaptureSubmissionBatchDialog(
    private val context: Context,
    private val charging: AndroidChargingClient,
    private val directories: List<File>,
    private val onFinished: (receiptConfirmed: Boolean) -> Unit,
    private val testOperations: CaptureSubmissionBatchOperations? = null,
) {
    private val main = Handler(Looper.getMainLooper())
    private val ui = CutoutUi(context)
    private val session = MobileCaptureBatchSession()
    private var candidates = emptyList<CaptureBatchCandidate>()
    private val itemResults = linkedMapOf<String, String>()
    private var reviewError: String? = null
    private var reviewContent: LinearLayout? = null
    internal var reviewDialog: AlertDialog? = null
        private set
    internal var confirmationDialog: AlertDialog? = null
        private set
    private var progressText: String? = null
    private var summary: CaptureBatchSummary? = null
    private var receiptConfirmed = false
    private var reviewHeader: LinearLayout? = null
    private var candidateAdapter: CaptureBatchCandidateAdapter? = null
    private val batchOperations by lazy {
        testOperations ?: RustCaptureSubmissionBatchOperations(
            context = context,
            charging = charging,
            directories = directories,
        )
    }

    internal val retainsReview: Boolean
        get() = reviewDialog != null && !session.didFinish()

    fun abandon() {
        operations().requestCancel()
    }

    fun show() {
        if (reviewDialog != null) {
            reviewDialog?.show()
            return
        }
        val body = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(HorizonChromeColors.CANVAS)
            setPadding(ui.dp(20), ui.dp(12), ui.dp(20), ui.dp(12))
        }
        val header = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
        }
        reviewHeader = header
        reviewContent = header
        candidateAdapter = CaptureBatchCandidateAdapter()
        val list = ListView(context).apply {
            adapter = candidateAdapter
            divider = ColorDrawable(HorizonChromeColors.DIVIDER)
            dividerHeight = ui.dp(1).coerceAtLeast(1)
            isFastScrollEnabled = true
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ui.dp(360),
            )
            tag = "captures.batch.candidates"
        }
        body.addView(header)
        body.addView(list)
        reviewDialog = AlertDialog.Builder(context)
            .setTitle(R.string.capture_batch_title)
            .setView(body)
            .setNegativeButton(R.string.capture_batch_close, null)
            .setPositiveButton(R.string.capture_batch_send, null)
            .create()
        reviewDialog?.setOnShowListener {
            reviewDialog?.let { HorizonScreenChrome.styleDialog(context, it) }
            reviewDialog?.getButton(AlertDialog.BUTTON_POSITIVE)?.setOnClickListener {
                if (canSend()) confirm()
            }
            render(header)
        }
        reviewDialog?.show()
        beginReview()
    }

    private fun beginReview(failedOnly: Boolean = false) {
        if (!session.beginReview(failedOnly)) return
        reviewError = null
        candidates = emptyList()
        progressText = null
        itemResults.clear()
        summary = null
        renderCurrent()
        operations().reviewIncremental({ row -> main.post { upsertCandidate(row) } }) { result ->
            main.post {
                result.onSuccess { rows ->
                    candidates = rows
                    session.finishReview(
                        rows.map {
                            MobileCaptureBatchRowDto(
                                sourceArtifactId = it.sourceArtifactId,
                                eligible = it.eligible,
                                checking = it.checking,
                            )
                        },
                        false,
                    )
                }.onFailure {
                    session.failReview()
                    reviewError = context.getString(R.string.capture_batch_review_failed)
                }
                if (session.isAwaitingCommit()) {
                    val committed = operations().takeCommittedSummary()
                    if (committed != null) showSummary(committed, session.attempt())
                    else drive(session.commitSummaryMissing(session.attempt()))
                } else {
                    drive(session.reviewSettled())
                }
            }
        }
    }

    private fun upsertCandidate(row: CaptureBatchCandidate) {
        if (!session.observe(row.sourceArtifactId, row.eligible, row.checking)) return
        val index = candidates.indexOfFirst { it.sourceArtifactId == row.sourceArtifactId }
        candidates = if (index >= 0) {
            candidates.toMutableList().also { it[index] = row }
        } else {
            candidates + row
        }
        renderCurrent()
    }

    private fun canSend(): Boolean = session.canSend()

    private fun confirm() {
        if (!canSend()) return
        val prompt = session.prompt()
        confirmationDialog = AlertDialog.Builder(context)
            .setTitle(R.string.capture_batch_confirm_title)
            .setMessage(
                if (prompt.confirmsPendingScan) {
                    context.getString(R.string.capture_batch_confirm_all)
                } else {
                    context.getString(R.string.capture_batch_confirm_message, session.selectedCount().toInt())
                },
            )
            .setNegativeButton(android.R.string.cancel, null)
            .setPositiveButton(
                if (prompt.coversEligible) {
                    R.string.capture_batch_send_local
                } else {
                    R.string.capture_batch_send_selected_local
                },
                null,
            )
            .create()
        confirmationDialog?.setOnShowListener {
            confirmationDialog?.let { HorizonScreenChrome.styleDialog(context, it) }
            confirmationDialog?.getButton(AlertDialog.BUTTON_POSITIVE)?.setOnClickListener {
                confirmationDialog?.dismiss()
                drive(session.requestSend())
            }
        }
        confirmationDialog?.show()
    }

    private fun drive(effect: MobileCaptureBatchEffect) {
        when (effect) {
            MobileCaptureBatchEffect.Idle,
            MobileCaptureBatchEffect.WaitForReview -> renderCurrent()
            MobileCaptureBatchEffect.CancelReview -> {
                operations().requestCancel()
                renderCurrent()
            }
            is MobileCaptureBatchEffect.CommitAll -> {
                val attempt = effect.attempt
                reviewError = null
                progressText = context.getString(R.string.capture_batch_starting)
                val accepted = operations().commitSendAll { event ->
                    main.post { noteProgress(event, attempt) }
                }
                if (accepted) {
                    session.noteCommitAccepted(attempt)
                    renderCurrent()
                } else {
                    drive(session.noteCommitRejected(attempt))
                }
            }
            is MobileCaptureBatchEffect.Send -> {
                val attempt = effect.attempt
                val ids = effect.sourceArtifactIds
                reviewError = null
                progressText = context.getString(R.string.capture_batch_starting)
                renderCurrent()
                operations().sendSelected(ids, { event -> main.post { noteProgress(event, attempt) } }) { result ->
                    main.post {
                        result.onSuccess { showSummary(it, attempt) }.onFailure {
                            if (session.noteSendFailure(ids, attempt)) {
                                reviewError = (it as? MobileCaptureSubmissionException)
                                    ?.let(::captureSubmissionErrorMessage)
                                    ?: context.getString(R.string.capture_batch_failed)
                                progressText = context.getString(R.string.capture_batch_retained)
                                onFinished(receiptConfirmed)
                            }
                            renderCurrent()
                        }
                    }
                }
            }
        }
    }

    private fun noteProgress(event: CaptureBatchProgress, attempt: ULong) {
        if (!session.noteItemPhase(event.sourceArtifactId, event.phase, attempt)) return
        receiptConfirmed = receiptConfirmed ||
            event.phase == MobileCaptureSubmissionBatchItemPhaseDto.SENT ||
            event.phase == MobileCaptureSubmissionBatchItemPhaseDto.CLEANED
        progressText = context.getString(
            R.string.capture_batch_progress,
            event.current.toLong(),
            event.total.toLong(),
            event.sent.toLong(),
            event.cleaned.toLong(),
            event.failed.toLong(),
            event.skipped.toLong(),
            event.cancelled.toLong(),
        )
        itemResults[event.sourceArtifactId] = event.message
        renderCurrent()
    }

    private fun showSummary(next: CaptureBatchSummary, attempt: ULong) {
        if (!session.noteSummary(next.failedSourceArtifactIds, next.cancelled, attempt)) return
        summary = next
        receiptConfirmed = receiptConfirmed || next.sent > 0uL || next.cleaned > 0uL
        progressText = context.getString(
            R.string.capture_batch_result,
            next.sent.toLong(),
            next.cleaned.toLong(),
            next.failed.toLong(),
            next.skipped.toLong(),
            next.cancelled.toLong(),
        )
        if (next.pendingCleanupSourceArtifactIds.isNotEmpty()) {
            progressText += " · " + context.getString(
                R.string.capture_batch_pending_cleanup,
                next.pendingCleanupSourceArtifactIds.size,
            )
        }
        onFinished(receiptConfirmed)
        renderCurrent()
    }

    private fun renderCurrent() {
        reviewContent?.let(::render)
    }

    private fun render(content: LinearLayout) {
        content.removeAllViews()
        candidateAdapter?.notifyDataSetChanged()
        reviewDialog?.getButton(AlertDialog.BUTTON_NEGATIVE)?.isEnabled = true
        reviewDialog?.getButton(AlertDialog.BUTTON_POSITIVE)?.apply {
            isEnabled = canSend()
            setText(
                if (session.prompt().coversEligible) {
                    R.string.capture_batch_send
                } else {
                    R.string.capture_batch_send_selected
                },
            )
        }
        content.addView(ui.text(context.getString(R.string.capture_batch_explanation), 14f, color = ui.muted))
        content.addView(ui.space(10))
        if (session.isReviewing()) {
            content.addView(ProgressBar(context).apply { isIndeterminate = true })
            content.addView(ui.text(context.getString(R.string.capture_batch_reviewing), 14f, color = ui.muted))
        }
        reviewError?.let { error ->
            content.addView(ui.text(error, 14f, color = ui.red))
            if (!session.isSending()) {
                content.addView(
                    ui.action(
                        context.getString(
                            if (session.failedIds().isEmpty()) {
                                R.string.capture_batch_retry_review
                            } else {
                                R.string.capture_batch_retry_failed
                            },
                        ),
                    ) {
                        if (session.failedIds().isEmpty()) beginReview() else retryFailedReview()
                    }.apply {
                        tag = if (session.failedIds().isEmpty()) {
                            "captures.batch.retryReview"
                        } else {
                            "captures.batch.reviewFailedAgain"
                        }
                    },
                )
            }
        }
        content.addView(
            ui.text(
                context.getString(
                    R.string.capture_batch_counts,
                    session.selectedCount().toInt(),
                    session.eligibleCount().toInt(),
                    session.skippedCount().toInt(),
                ),
                14f,
                true,
            ),
        )
        progressText?.let { content.addView(ui.text(it, 14f, color = ui.muted)) }
        if (session.isSending()) {
            content.addView(ui.space(8))
            content.addView(
                ui.action(context.getString(R.string.capture_batch_stop)) {
                    if (session.requestStop()) {
                        operations().requestCancel()
                        renderCurrent()
                    }
                }.apply {
                    isEnabled = !session.didRequestStop()
                    tag = "captures.batch.stop"
                },
            )
        } else if (summary != null && session.requiresFreshReview()) {
            content.addView(
                ui.action(context.getString(R.string.capture_batch_review_again)) { beginReview() }
                    .apply {
                        isEnabled = !session.isReviewing()
                        tag = "captures.batch.reviewAgain"
                    },
            )
        } else if (summary != null && session.failedIds().isNotEmpty()) {
            content.addView(
                ui.action(context.getString(R.string.capture_batch_retry_failed)) { retryFailedReview() }
                    .apply { tag = "captures.batch.reviewFailedAgain" },
            )
        }
    }

    private fun retryFailedReview() {
        beginReview(failedOnly = true)
    }

    private fun operations(): CaptureSubmissionBatchOperations = batchOperations

    private inner class CaptureBatchCandidateAdapter : BaseAdapter() {
        override fun getCount(): Int = candidates.size
        override fun getItem(position: Int): CaptureBatchCandidate = candidates[position]
        override fun getItemId(position: Int): Long = position.toLong()

        override fun getView(position: Int, recycled: View?, parent: ViewGroup): View {
            val candidate = getItem(position)
            val row = (recycled as? LinearLayout) ?: LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, ui.dp(8), 0, ui.dp(8))
            }
            row.removeAllViews()
            val title = candidate.displayName ?: candidate.sourceKind
            if (candidate.eligible) {
                row.addView(
                    CheckBox(context).apply {
                        text = title
                        setTextColor(HorizonChromeColors.INK)
                        buttonTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
                        tag = "captures.batch.candidate.${candidate.sourceArtifactId}"
                        setOnCheckedChangeListener(null)
                        isChecked = session.isSelected(candidate.sourceArtifactId)
                        isEnabled = !session.isSending() && !session.didFinish()
                        setOnCheckedChangeListener { _, checked ->
                            session.setSelected(candidate.sourceArtifactId, checked)
                            reviewHeader?.let(::render)
                        }
                    },
                )
            } else {
                row.addView(ui.text(title, 15f, true))
                row.addView(
                    ui.text(
                        candidate.skipReason ?: context.getString(R.string.capture_batch_skipped),
                        13f,
                        color = if (candidate.checking) HorizonChromeColors.MUTED_INK else HorizonChromeColors.PEACH,
                    ),
                )
            }
            row.addView(
                ui.text(
                    context.getString(R.string.capture_batch_origin_integrity, candidate.origin, candidate.integrity),
                    13f,
                    color = ui.muted,
                ),
            )
            row.addView(
                ui.text(
                    context.getString(
                        R.string.capture_batch_source,
                        candidate.sourceBytes.toLong(),
                        candidate.sourceSha256 ?: context.getString(R.string.capture_batch_unavailable),
                    ),
                    12f,
                    color = ui.muted,
                ),
            )
            val transfer = candidate.transferBytes?.let { bytes ->
                candidate.transferSha256?.let { sha ->
                    context.getString(R.string.capture_batch_transfer, bytes.toLong(), sha)
                }
            } ?: context.getString(R.string.capture_batch_transfer_unavailable)
            row.addView(ui.text(transfer, 12f, color = ui.muted))
            if (candidate.categories.isNotEmpty()) {
                row.addView(
                    ui.text(
                        context.getString(R.string.capture_batch_categories, candidate.categories.joinToString()),
                        12f,
                        color = ui.muted,
                    ),
                )
            }
            row.addView(
                ui.text(
                    context.getString(
                        R.string.capture_batch_evidence,
                        candidate.noteBytes.toLong(),
                        candidate.screenshotCount.toLong(),
                    ),
                    12f,
                    color = ui.muted,
                ),
            )
            candidate.receipt?.let { row.addView(ui.text(context.getString(R.string.capture_sent_privately), 13f, color = HorizonTokens.MINT)) }
            itemResults[candidate.sourceArtifactId]?.let {
                val failed = session.failedIds().contains(candidate.sourceArtifactId)
                row.addView(ui.text(it, 13f, color = if (failed) HorizonChromeColors.PEACH else HorizonChromeColors.MUTED_INK))
            }
            return row
        }
    }
}

private class RustCaptureSubmissionBatchOperations(
    private val context: Context,
    private val charging: AndroidChargingClient,
    private val directories: List<File>,
) : CaptureSubmissionBatchOperations {
    private data class PreparedSend(
        val client: CaptureSubmissionClientHandle,
        val plan: CaptureSubmissionBatchPlanHandle,
        val credential: MobileChargingIdentityDto,
    )

    private val handleLock = Any()
    @Volatile private var client: CaptureSubmissionClientHandle? = null
    @Volatile private var plan: CaptureSubmissionBatchPlanHandle? = null

    private fun replaceClient(next: CaptureSubmissionClientHandle) {
        synchronized(handleLock) {
            val previous = client
            client = next
            if (previous !== next) previous?.close()
        }
    }

    private fun replacePlan(next: CaptureSubmissionBatchPlanHandle?) {
        synchronized(handleLock) {
            val previous = plan
            plan = next
            if (previous !== next) previous?.close()
        }
    }

    override fun review(completed: (Result<List<CaptureBatchCandidate>>) -> Unit) {
        reviewIncremental({}, completed)
    }

    override fun reviewIncremental(
        onCandidate: (CaptureBatchCandidate) -> Unit,
        completed: (Result<List<CaptureBatchCandidate>>) -> Unit,
    ) {
        charging.runCaptureReview({ database ->
            replacePlan(null)
            val nextClient = CaptureSubmissionClientHandle(database)
            replaceClient(nextClient)
            val listener = object : MobileCaptureSubmissionBatchReviewListener {
                override fun onCandidate(candidate: MobileCaptureSubmissionBatchCandidateDto) {
                    onCandidate(projectCandidate(candidate))
                }
            }
            val nextPlan = nextClient.reviewAll(
                managedCaptureDirectories = directories.map { it.absolutePath },
                listener = listener,
            )
            replacePlan(nextPlan)
            nextPlan.candidates().map(::projectCandidate)
        }, completed)
    }

    override fun sendSelected(
        sourceArtifactIds: List<String>,
        progress: (CaptureBatchProgress) -> Unit,
        completed: (Result<CaptureBatchSummary>) -> Unit,
    ) {
        charging.withDatabase({ database ->
            val reviewedPlan = synchronized(handleLock) {
                checkNotNull(plan) { "Review the captures before sending." }
            }
            val activeClient = synchronized(handleLock) { client }
                ?: CaptureSubmissionClientHandle(database).also(::replaceClient)
            val credential = charging.captureCredential()
            PreparedSend(activeClient, reviewedPlan, credential)
        }) { prepared ->
            prepared.onFailure { completed(Result.failure(it)) }
            prepared.onSuccess { (client, reviewedPlan, credential) ->
                val publishProgress = progress
                charging.runCaptureBatch({
                    val listener = object : MobileCaptureSubmissionBatchProgressListener {
                        override fun onProgress(progress: MobileCaptureSubmissionBatchProgressDto) {
                            publishProgress(projectProgress(progress))
                        }
                    }
                    val summary = client.sendSelected(
                        plan = reviewedPlan,
                        selectedSourceArtifactIds = sourceArtifactIds,
                        accountId = credential.identityId,
                        token = credential.token,
                        listener = listener,
                    )
                    CaptureBatchSummary(
                        sent = summary.sent,
                        cleaned = summary.cleaned,
                        failed = summary.failed,
                        skipped = summary.skipped,
                        cancelled = summary.cancelled,
                        failedSourceArtifactIds = summary.failedSourceArtifactIds,
                        pendingCleanupSourceArtifactIds = summary.pendingCleanupSourceArtifactIds,
                    )
                }, completed)
            }
        }
    }

    override fun commitSendAll(progress: (CaptureBatchProgress) -> Unit): Boolean {
        val client = client ?: return false
        // The review already occupies the single capture worker. Read the stored identity here.
        val credential = try {
            charging.existingCaptureCredential()
        } catch (_: Exception) {
            null
        } ?: return false
        val publishProgress = progress
        val listener = object : MobileCaptureSubmissionBatchProgressListener {
            override fun onProgress(progress: MobileCaptureSubmissionBatchProgressDto) {
                publishProgress(projectProgress(progress))
            }
        }
        return client.commitSendAll(
            accountId = credential.identityId,
            token = credential.token,
            listener = listener,
        )
    }

    override fun takeCommittedSummary(): CaptureBatchSummary? {
        val summary = client?.takeCommittedSendSummary() ?: return null
        return CaptureBatchSummary(
            sent = summary.sent,
            cleaned = summary.cleaned,
            failed = summary.failed,
            skipped = summary.skipped,
            cancelled = summary.cancelled,
            failedSourceArtifactIds = summary.failedSourceArtifactIds,
            pendingCleanupSourceArtifactIds = summary.pendingCleanupSourceArtifactIds,
        )
    }

    override fun requestCancel() {
        synchronized(handleLock) {
            client?.cancelReview()
            plan?.requestCancel()
        }
    }

    private fun projectCandidate(value: MobileCaptureSubmissionBatchCandidateDto): CaptureBatchCandidate =
        projectReviewedCaptureCandidate(context, value, this::sourceKindLabel, this::eligibilityLabel)

    private fun projectProgress(value: MobileCaptureSubmissionBatchProgressDto): CaptureBatchProgress {
        val reason = value.reason?.let(::eligibilityLabel)
        val message = when (value.phase) {
            MobileCaptureSubmissionBatchItemPhaseDto.CURRENT -> {
                val sent = value.bytesSent
                val total = value.totalBytes
                if (sent != null && total != null) {
                    context.getString(
                        R.string.capture_batch_bytes_progress,
                        Formatter.formatShortFileSize(context, sent.toLong()),
                        Formatter.formatShortFileSize(context, total.toLong()),
                    )
                } else {
                    context.getString(R.string.capture_batch_preparing)
                }
            }
            MobileCaptureSubmissionBatchItemPhaseDto.SENT -> context.getString(R.string.capture_batch_receipt_saved)
            MobileCaptureSubmissionBatchItemPhaseDto.CLEANED -> context.getString(R.string.capture_batch_cleaned)
            MobileCaptureSubmissionBatchItemPhaseDto.FAILED -> {
                val retained = context.getString(R.string.capture_batch_failed_retained)
                val failure = value.status?.failure?.let { captureSubmissionFailureMessage(it) }
                when {
                    failure != null -> "$failure $retained"
                    reason != null -> context.getString(R.string.capture_batch_failed_reason, reason, retained)
                    else -> retained
                }
            }
            MobileCaptureSubmissionBatchItemPhaseDto.SKIPPED -> reason ?: context.getString(R.string.capture_batch_skipped)
            MobileCaptureSubmissionBatchItemPhaseDto.CANCELLED -> context.getString(R.string.capture_batch_cancelled_item)
        }
        return CaptureBatchProgress(
            sourceArtifactId = value.sourceArtifactId,
            phase = value.phase,
            message = message,
            total = value.total,
            sent = value.sent,
            cleaned = value.cleaned,
            failed = value.failed,
            skipped = value.skipped,
            cancelled = value.cancelled,
            current = value.current,
        )
    }

    private fun sourceKindLabel(kind: MobileCaptureSubmissionBatchSourceKindDto): String = when (kind) {
        MobileCaptureSubmissionBatchSourceKindDto.LIVE_CAPTURE -> context.getString(R.string.capture_batch_kind_live)
        MobileCaptureSubmissionBatchSourceKindDto.RECORDED_ARTIFACT -> context.getString(R.string.capture_batch_kind_imported)
        MobileCaptureSubmissionBatchSourceKindDto.MANAGED_FILE -> context.getString(R.string.capture_batch_kind_file)
    }

    private fun eligibilityLabel(eligibility: MobileCaptureSubmissionBatchEligibilityDto): String = when (eligibility) {
        MobileCaptureSubmissionBatchEligibilityDto.ELIGIBLE -> context.getString(R.string.capture_batch_select)
        MobileCaptureSubmissionBatchEligibilityDto.ALREADY_SUBMITTED -> context.getString(R.string.capture_batch_reason_already_sent)
        MobileCaptureSubmissionBatchEligibilityDto.ACTIVE -> context.getString(R.string.capture_batch_reason_active)
        MobileCaptureSubmissionBatchEligibilityDto.EMPTY -> context.getString(R.string.capture_batch_reason_empty)
        MobileCaptureSubmissionBatchEligibilityDto.TOO_LARGE -> context.getString(R.string.capture_batch_reason_too_large)
        MobileCaptureSubmissionBatchEligibilityDto.CORRUPT -> context.getString(R.string.capture_batch_reason_corrupt)
        MobileCaptureSubmissionBatchEligibilityDto.UNAVAILABLE -> context.getString(R.string.capture_batch_reason_unavailable)
        MobileCaptureSubmissionBatchEligibilityDto.CHECKING -> context.getString(R.string.capture_batch_reason_checking)
    }
}
