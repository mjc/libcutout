package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Bundle
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.text.format.Formatter
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.CancellationException
import uniffi.cutout_mobile_ffi.CaptureSubmissionClientHandle
import uniffi.cutout_mobile_ffi.MobileCaptureEvidenceDto
import uniffi.cutout_mobile_ffi.MobileCaptureIntegrityDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionException
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionLocalPayloadStateDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionOriginDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionPhaseDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionProgressListener
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionSourceDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionStatusDto
import uniffi.cutout_mobile_ffi.MobileChargingException
import uniffi.cutout_mobile_ffi.RideDatabaseHandle
import uniffi.cutout_mobile_ffi.captureDisclosurePhrases
import uniffi.cutout_mobile_ffi.captureEvidenceIsEditable
import uniffi.cutout_mobile_ffi.captureNoteLimitBytes
import uniffi.cutout_mobile_ffi.captureRemovalResultMessage
import uniffi.cutout_mobile_ffi.captureScreenshotLimit
import uniffi.cutout_mobile_ffi.captureScreenshotLimitMessage
import uniffi.cutout_mobile_ffi.captureSubmissionCancelOffered
import uniffi.cutout_mobile_ffi.captureSubmissionErrorMessage
import uniffi.cutout_mobile_ffi.captureSubmissionEvidenceIsReviewable
import uniffi.cutout_mobile_ffi.captureSubmissionSendOffered
import uniffi.cutout_mobile_ffi.captureSubmissionUnexpectedErrorMessage
import uniffi.cutout_mobile_ffi.screenshotEvidenceJpegQuality
import uniffi.cutout_mobile_ffi.screenshotEvidenceMaxEdgePixels

internal fun captureSubmissionOriginLabel(context: Context, origin: MobileCaptureSubmissionOriginDto): String = when (origin) {
    MobileCaptureSubmissionOriginDto.AUTOMATIC -> context.getString(R.string.capture_send_origin_automatic)
    MobileCaptureSubmissionOriginDto.MANUAL -> context.getString(R.string.capture_send_origin_manual)
    MobileCaptureSubmissionOriginDto.UNKNOWN -> context.getString(R.string.capture_send_origin_unknown)
}

internal fun captureSubmissionIntegrityLabel(context: Context, integrity: MobileCaptureIntegrityDto): String = when (integrity) {
    MobileCaptureIntegrityDto.Complete -> context.getString(R.string.capture_complete)
    is MobileCaptureIntegrityDto.Incomplete -> context.getString(R.string.capture_incomplete)
    MobileCaptureIntegrityDto.Unknown -> context.getString(R.string.capture_integrity_unknown)
}

internal fun captureSubmissionThrowableMessage(error: Throwable): String = when (error) {
    is MobileCaptureSubmissionException -> captureSubmissionErrorMessage(error)
    is MobileChargingException.Unauthorized, is MobileChargingException.Unavailable ->
        captureSubmissionErrorMessage(MobileCaptureSubmissionException.Unauthorized())
    else -> captureSubmissionUnexpectedErrorMessage()
}

/** Native editing and image effects; Rust owns limits, persistence and immutable Send. */
internal class CaptureEvidenceDialog(
    private val context: Context,
    private val charging: AndroidChargingClient,
    private val source: MobileCaptureSubmissionSourceDto,
    private val pickImages: (((List<Uri>) -> Unit) -> Unit)?,
    private val onReceiptConfirmed: () -> Unit = {},
    private val onStatusChanged: () -> Unit = {},
    private val testOperations: TestOperations? = null,
    private val onDismissedDraft: (Bundle) -> Unit = {},
) {
    internal class TestOperations(
        val load: () -> Pair<MobileCaptureSubmissionStatusDto?, MobileCaptureEvidenceDto>,
        val prepare: () -> MobileCaptureSubmissionStatusDto,
        val send: (String, MobileCaptureSubmissionProgressListener) -> MobileCaptureSubmissionStatusDto,
        val remove: ((String, Boolean) -> MobileCaptureSubmissionStatusDto)? = null,
        val save: ((String, List<ByteArray>) -> Pair<MobileCaptureSubmissionStatusDto?, MobileCaptureEvidenceDto>)? = null,
    )

    private val ui = CutoutUi(context)
    private val content = ui.column()
    private val sizeHeroValue = ui.text("PEVCAP 1.5", 20f, true, HorizonChromeColors.PEACH)
    private val integrityHeroValue = ui.text(context.getString(R.string.capture_evidence_saved), 20f, true, HorizonChromeColors.INK)
    private val heroStats = ui.row().apply {
        setPadding(0, ui.dp(4), 0, ui.dp(14))
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        addView(
            ui.column().apply {
                addView(ui.text("Size", 12f, color = HorizonChromeColors.MUTED_INK))
                addView(sizeHeroValue)
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        addView(
            ui.column().apply {
                gravity = Gravity.END
                addView(ui.text("Status", 12f, color = HorizonChromeColors.MUTED_INK))
                addView(integrityHeroValue)
            },
        )
    }
    private val localStatusCard = ui.column().apply {
        tag = "captures.evidence.local_status"
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
    }
    private val localFormatRow = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
    private val localPayloadRow = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK).apply {
        tag = "captures.evidence.local_payload"
    }
    private val includedDataRow = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK).apply {
        tag = "captures.evidence.included_data"
    }
    private val note = EditText(context).apply {
        hint = context.getString(R.string.capture_evidence_note_hint)
        minLines = 3
        maxLines = 6
        setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
        tag = "captures.evidence.note"
    }
    private var noteLimit = captureNoteLimitBytes().toInt()
    private var screenshotLimit = captureScreenshotLimit().toInt()
    private val count = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK).apply {
        tag = "captures.evidence.count"
    }
    private val images = ui.column()
    private val message = ui.text("", 14f, color = HorizonChromeColors.MUTED_INK).apply { tag = "captures.send.error" }
    private val receiptSummary = ui.text("", 13f, true, HorizonChromeColors.MINT).apply {
        tag = "captures.send.receipt"
        visibility = View.GONE
    }
    private val sendProgress = CaptureSendProgressView(context)
    private var screenshots = listOf<ByteArray>()
    private var renderedScreenshots = emptyList<ByteArray>()
    private var renderedEditable: Boolean? = null
    private val screenshotRemoveButtons = mutableListOf<View>()
    private var status: MobileCaptureSubmissionStatusDto? = null
    private var working = false
    private var noteDirty = false
    private var screenshotsDirty = false
    private val dirty: Boolean
        get() = noteDirty || screenshotsDirty
    private var loaded = false
    private var dismissed = false
    private var suppressedProgrammaticTextChange = false
    internal var currentDialog: AlertDialog? = null
        private set
    internal var confirmationDialog: AlertDialog? = null
        private set
    internal var removalConfirmationDialog: AlertDialog? = null
        private set
    private val add = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.capture_evidence_add_screenshots_empty), primary = false, minHeightDp = 48) {
        pickImages?.invoke(::importImages)
    }
    private val save = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.capture_evidence_save), primary = false, tag = "captures.evidence.save", minHeightDp = 48) { save() }
    private val retryLoad = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.capture_retry_notes), primary = false, tag = "captures.evidence.retry", minHeightDp = 48) { refresh() }
    private val send = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.capture_review_private_send), primary = true, tag = "captures.send.review", minHeightDp = 52) { review() }
    private val retrySend = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.capture_submission_retry_send), primary = true, tag = "captures.send.retry", minHeightDp = 52) { review() }.apply {
        visibility = View.GONE
    }
    private val remove = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.capture_evidence_cancel_send), primary = false, tag = "captures.send.remove", minHeightDp = 48) { removeSent(false) }

    init {
        note.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                if (!suppressedProgrammaticTextChange && !working && loaded) noteDirty = true
                update()
            }

            override fun afterTextChanged(s: Editable?) = Unit
        })
    }

    fun saveDraftState(): Bundle = Bundle().apply {
        putString(KEY_DRAFT_NOTE, note.text.toString())
        putBoolean(KEY_DRAFT_DIRTY, noteDirty)
    }

    fun restoreDraftState(savedState: Bundle?) {
        if (savedState == null) return
        val restoredNote = savedState.getString(KEY_DRAFT_NOTE)
        val restoredDirty = savedState.getBoolean(KEY_DRAFT_DIRTY, false)
        if (restoredDirty && restoredNote != null) {
            noteDirty = true
            setNoteTextPreservingCursor(restoredNote)
            update()
        }
    }

    fun show() {
        dismissed = false
        content.removeAllViews()
        content.setPadding(ui.dp(20), ui.dp(12), ui.dp(20), ui.dp(20))
        content.setBackgroundColor(HorizonChromeColors.CANVAS)
        note.setTextColor(HorizonChromeColors.INK)
        note.setHintTextColor(HorizonChromeColors.MUTED_INK)
        note.background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
        content.addView(heroStats, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(ui.space(12))
        localStatusCard.removeAllViews()
        localStatusCard.addView(
            ui.text(context.getString(R.string.capture_evidence_local_section).uppercase(), 12f, true, HorizonChromeColors.PEACH),
        )
        localStatusCard.addView(ui.space(6))
        localStatusCard.addView(localFormatRow)
        localStatusCard.addView(ui.space(3))
        localStatusCard.addView(localPayloadRow)
        localStatusCard.addView(ui.space(3))
        localStatusCard.addView(includedDataRow)
        content.addView(localStatusCard, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(ui.space(14))
        content.addView(note, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(
            count,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(6)
            },
        )
        content.addView(images)
        content.addView(
            add,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(12)
            },
        )
        content.addView(
            save,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(8)
            },
        )
        content.addView(
            retryLoad,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(8)
            },
        )
        content.addView(
            send,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
            },
        )
        content.addView(
            retrySend,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
            },
        )
        content.addView(
            sendProgress,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(12)
            },
        )
        content.addView(
            receiptSummary,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        content.addView(
            remove,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        content.addView(
            message,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )

        val dialog = AlertDialog.Builder(context)
            .setTitle(R.string.capture_evidence_dialog_title)
            .setView(ScrollView(context).apply { addView(content) })
            .setNegativeButton(R.string.capture_evidence_close, null)
            .create()
        currentDialog = dialog
        dialog.setOnDismissListener {
            onDismissedDraft(saveDraftState())
            dismissed = true
            confirmationDialog?.dismiss()
            confirmationDialog = null
            removalConfirmationDialog?.dismiss()
            removalConfirmationDialog = null
            sendProgress.clear()
        }
        dialog.show()
        HorizonScreenChrome.styleDialog(context, dialog)
        update()
        refresh()
    }

    private fun editable(): Boolean = captureEvidenceIsEditable(status?.phase)

    private fun setNoteTextPreservingCursor(value: String) {
        suppressedProgrammaticTextChange = true
        try {
            note.setText(value)
            note.setSelection(value.length)
        } finally {
            suppressedProgrammaticTextChange = false
        }
    }

    private fun update() {
        val bytes = note.text.toString().toByteArray(Charsets.UTF_8).size
        count.text = context.getString(R.string.capture_evidence_byte_count, bytes, noteLimit)
        count.setTextColor(if (bytes > noteLimit) HorizonTokens.CORAL else HorizonChromeColors.MUTED_INK)
        note.isEnabled = loaded && !working && editable()
        add.text = context.getString(R.string.capture_evidence_add_screenshots, screenshots.size, screenshotLimit)
        add.isEnabled = loaded && !working && editable() && screenshots.size < screenshotLimit && pickImages != null
        save.isEnabled = loaded && !working && editable() && dirty && bytes <= noteLimit
        retryLoad.visibility = if (!loaded && !working) View.VISIBLE else View.GONE
        retryLoad.isEnabled = !working

        val currentStatus = status
        sizeHeroValue.text = if (currentStatus != null) {
            Formatter.formatShortFileSize(context, currentStatus.byteCount.toLong())
        } else {
            "PEVCAP 1.5"
        }
        integrityHeroValue.text = if (currentStatus != null) {
            captureSubmissionIntegrityLabel(context, currentStatus.integrity)
        } else {
            context.getString(R.string.capture_evidence_saved)
        }
        localFormatRow.text = if (currentStatus != null) {
            context.getString(
                R.string.capture_evidence_format_origin,
                captureSubmissionOriginLabel(context, currentStatus.origin),
                captureSubmissionIntegrityLabel(context, currentStatus.integrity),
            )
        } else {
            context.getString(R.string.capture_evidence_format_default)
        }
        localPayloadRow.text = when (currentStatus?.localPayloadState) {
            MobileCaptureSubmissionLocalPayloadStateDto.REMOVAL_PENDING ->
                context.getString(R.string.capture_evidence_local_removal_pending)
            MobileCaptureSubmissionLocalPayloadStateDto.REMOVED ->
                context.getString(R.string.capture_sent_local_deleted)
            MobileCaptureSubmissionLocalPayloadStateDto.RETAINED, null ->
                context.getString(R.string.capture_evidence_local_retained)
        }
        includedDataRow.text = if (currentStatus != null) {
            val disclosures = buildList {
                add(context.getString(R.string.capture_evidence_raw_bluetooth))
                addAll(captureDisclosurePhrases(currentStatus.categories, screenshots.size.toUInt()))
            }
            context.getString(R.string.capture_batch_categories, disclosures.joinToString(", "))
        } else {
            context.getString(R.string.capture_evidence_included_default)
        }

        val canReview = captureSubmissionEvidenceIsReviewable(loaded, working, dirty) &&
            captureSubmissionSendOffered(currentStatus?.phase)
        val isFailedSend = currentStatus?.phase == MobileCaptureSubmissionPhaseDto.FAILED
        send.visibility = if (isFailedSend) View.GONE else View.VISIBLE
        send.isEnabled = canReview
        retrySend.visibility = if (isFailedSend) View.VISIBLE else View.GONE
        retrySend.isEnabled = canReview

        remove.visibility = if (captureSubmissionCancelOffered(currentStatus?.phase)) {
            View.VISIBLE
        } else {
            View.GONE
        }
        remove.text = context.getString(R.string.capture_evidence_cancel_send)
        remove.isEnabled = !working
        screenshotRemoveButtons.forEach { it.isEnabled = !working }

        val receiptId = currentStatus?.receipt?.operationId
        if (currentStatus?.phase == MobileCaptureSubmissionPhaseDto.SENT && !receiptId.isNullOrBlank()) {
            receiptSummary.visibility = View.VISIBLE
            receiptSummary.text = context.getString(R.string.capture_evidence_receipt_confirmed, receiptId)
        } else {
            receiptSummary.visibility = View.GONE
        }
    }

    private fun screenshotsMatch(left: List<ByteArray>, right: List<ByteArray>): Boolean {
        if (left === right) return true
        if (left.size != right.size) return false
        return left.indices.all { index -> left[index] === right[index] || left[index].contentEquals(right[index]) }
    }

    private fun renderImagesIfNeeded() {
        val isEditable = editable()
        if (!screenshotsMatch(renderedScreenshots, screenshots) || renderedEditable != isEditable) {
            renderImages()
        } else {
            screenshotRemoveButtons.forEach { it.isEnabled = !working }
        }
    }

    private fun renderImages() {
        images.removeAllViews()
        screenshotRemoveButtons.clear()
        val isEditable = editable()
        screenshots.forEachIndexed { index, data ->
            images.addView(
                ImageView(context).apply {
                    setImageBitmap(
                        BitmapFactory.decodeByteArray(
                            data,
                            0,
                            data.size,
                            BitmapFactory.Options().apply { inSampleSize = 4 },
                        ),
                    )
                    adjustViewBounds = true
                    maxHeight = ui.dp(160)
                    contentDescription = context.getString(R.string.capture_evidence_screenshot_description, index + 1)
                },
            )
            if (isEditable) {
                val removeButton = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.capture_evidence_remove_screenshot, index + 1), primary = false, minHeightDp = 48) {
                    screenshots = screenshots.filterIndexed { i, _ -> i != index }
                    screenshotsDirty = true
                    renderImages()
                    update()
                }.apply { isEnabled = !working }
                screenshotRemoveButtons += removeButton
                images.addView(removeButton)
            }
        }
        renderedScreenshots = screenshots
        renderedEditable = isEditable
    }

    private fun <T> run(
        operation: suspend (RideDatabaseHandle) -> T,
        onFinished: () -> Unit = {},
        done: (T) -> Unit,
    ) {
        if (working || dismissed) return
        working = true
        update()
        charging.withDatabase(operation) { result ->
            if (dismissed) return@withDatabase
            onFinished()
            result.onSuccess(done).onFailure { message.text = captureSubmissionThrowableMessage(it) }
            working = false
            renderImagesIfNeeded()
            update()
        }
    }

    private fun <T> runOnCaptureBatch(
        operation: suspend () -> T,
        onFinished: () -> Unit = {},
        done: (T) -> Unit,
    ) {
        if (working || dismissed) return
        working = true
        update()
        charging.runCaptureBatch(operation) { result ->
            if (dismissed) return@runCaptureBatch
            onFinished()
            result.onSuccess(done).onFailure { message.text = captureSubmissionThrowableMessage(it) }
            working = false
            renderImagesIfNeeded()
            update()
        }
    }

    private fun refresh() {
        val test = testOperations
        if (test != null) {
            runTestOperation(test.load) { (next, evidence) -> applyEvidence(next, evidence) }
        } else {
            run({ database ->
                CaptureSubmissionClientHandle(database).use { client -> client.status(source) to client.evidence(source) }
            }) { (next, evidence) -> applyEvidence(next, evidence) }
        }
    }

    private fun applyEvidence(next: MobileCaptureSubmissionStatusDto?, evidence: MobileCaptureEvidenceDto) {
        status = next
        if (!noteDirty) {
            setNoteTextPreservingCursor(evidence.note)
        }
        if (!screenshotsDirty) {
            screenshots = evidence.screenshots
        }
        noteLimit = evidence.noteLimitBytes.toInt()
        screenshotLimit = evidence.screenshotLimit.toInt()
        loaded = true
        message.text = when (next?.localPayloadState) {
            MobileCaptureSubmissionLocalPayloadStateDto.REMOVAL_PENDING ->
                context.getString(
                    R.string.capture_evidence_received_removing,
                    next.receipt?.operationId.orEmpty(),
                )
            MobileCaptureSubmissionLocalPayloadStateDto.REMOVED ->
                context.getString(R.string.capture_sent_local_deleted)
            MobileCaptureSubmissionLocalPayloadStateDto.RETAINED, null -> when (next?.phase) {
                MobileCaptureSubmissionPhaseDto.SENT ->
                    context.getString(R.string.capture_evidence_received, next.receipt?.operationId.orEmpty())
                MobileCaptureSubmissionPhaseDto.CANCELLED ->
                    captureRemovalResultMessage(MobileCaptureSubmissionPhaseDto.CANCELLED)
                else -> ""
            }
        }
    }

    internal fun save() {
        val text = note.text.toString()
        val bytes = text.toByteArray(Charsets.UTF_8).size
        if (bytes > noteLimit) {
            // Preserve unsaved draft text when validation rejects oversized input.
            message.text = context.getString(R.string.capture_evidence_note_too_long, noteLimit)
            update()
            return
        }
        val selected = screenshots
        val testSave = testOperations?.save
        if (testSave != null) {
            runTestOperation({ testSave(text, selected) }) { (next, evidence) ->
                status = next
                setNoteTextPreservingCursor(evidence.note)
                screenshots = evidence.screenshots
                noteDirty = false
                screenshotsDirty = false
                message.text = context.getString(R.string.capture_evidence_saved)
            }
            return
        }
        run({ database ->
            CaptureSubmissionClientHandle(database).use { client ->
                val evidence = client.saveEvidence(source, text, selected)
                client.status(source) to evidence
            }
        }) { (next, evidence) ->
            status = next
            setNoteTextPreservingCursor(evidence.note)
            screenshots = evidence.screenshots
            noteDirty = false
            screenshotsDirty = false
            message.text = context.getString(R.string.capture_evidence_saved)
        }
    }

    private fun review() {
        val test = testOperations
        if (test != null) {
            runTestOperation(test.prepare) { showSendConfirmation(it) }
        } else {
            run({ database -> CaptureSubmissionClientHandle(database).use { it.prepare(source) } }) {
                showSendConfirmation(it)
            }
        }
    }

    private fun showSendConfirmation(prepared: MobileCaptureSubmissionStatusDto) {
        status = prepared
        val categories = buildList {
            add(context.getString(R.string.capture_evidence_raw_bluetooth))
            addAll(captureDisclosurePhrases(prepared.categories, screenshots.size.toUInt()))
        }
        val confirmation = AlertDialog.Builder(context)
            .setTitle(R.string.capture_evidence_send_confirm_title)
            .setMessage(
                context.getString(
                    R.string.capture_evidence_send_confirm_message,
                    captureSubmissionOriginLabel(context, prepared.origin),
                    captureSubmissionIntegrityLabel(context, prepared.integrity),
                    categories.joinToString(", "),
                ),
            )
            .setNegativeButton(R.string.capture_evidence_not_now, null)
            .setPositiveButton(R.string.capture_evidence_send_privately, null)
            .create()
        confirmationDialog = confirmation
        confirmation.setOnDismissListener {
            if (confirmationDialog === confirmation) confirmationDialog = null
        }
        confirmation.setOnShowListener {
            HorizonScreenChrome.styleDialog(context, confirmation)
            confirmation.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                confirmation.dismiss()
                message.text = ""
                val listener = sendProgress.begin(prepared.operationId)
                val test = testOperations
                if (test != null) {
                    runTestOperation(
                        { test.send(prepared.operationId, listener) },
                        onFinished = { sendProgress.clear() },
                    ) { publishSendResult(it) }
                } else {
                    sendPrepared(prepared, listener)
                }
            }
        }
        confirmation.show()
    }

    private fun sendPrepared(
        prepared: MobileCaptureSubmissionStatusDto,
        listener: MobileCaptureSubmissionProgressListener,
    ) {
        if (working || dismissed) return
        working = true
        update()
        charging.withDatabase({ database ->
            database to charging.captureCredential()
        }) { preparedResult ->
            if (dismissed) return@withDatabase
            preparedResult.onFailure { error ->
                sendProgress.clear()
                message.text = captureSubmissionThrowableMessage(error)
                working = false
                renderImagesIfNeeded()
                update()
            }.onSuccess { (database, credential) ->
                charging.runCaptureBatch({
                    CaptureSubmissionClientHandle(database).use { client ->
                        try {
                            Result.success(
                                client.sendWithProgress(
                                    prepared.operationId,
                                    credential.identityId,
                                    credential.token,
                                    listener,
                                ),
                            ) to null
                        } catch (error: CancellationException) {
                            throw error
                        } catch (error: Exception) {
                            val refreshed = try {
                                client.status(source)
                            } catch (statusError: CancellationException) {
                                throw statusError
                            } catch (_: Exception) {
                                null
                            }
                            Result.failure<MobileCaptureSubmissionStatusDto>(error) to refreshed
                        }
                    }
                }) { batchResult ->
                    if (dismissed) return@runCaptureBatch
                    sendProgress.clear()
                    batchResult.onSuccess { (sendResult, refreshedStatus) ->
                        sendResult.onSuccess(::publishSendResult).onFailure { error ->
                            if (refreshedStatus != null) {
                                status = refreshedStatus
                                onStatusChanged()
                            }
                            message.text = captureSubmissionThrowableMessage(error)
                        }
                    }.onFailure { error ->
                        message.text = captureSubmissionThrowableMessage(error)
                    }
                    working = false
                    renderImagesIfNeeded()
                    update()
                }
            }
        }
    }

    private fun publishSendResult(next: MobileCaptureSubmissionStatusDto) {
        status = next
        val receipt = next.receipt
        if (next.phase == MobileCaptureSubmissionPhaseDto.SENT && receipt != null) {
            onReceiptConfirmed()
            message.text = context.getString(R.string.capture_evidence_received_removing, receipt.operationId)
        } else {
            message.text = context.getString(R.string.capture_evidence_send_incomplete)
        }
        onStatusChanged()
    }

    private fun <T> runTestOperation(operation: () -> T, done: (T) -> Unit) =
        runTestOperation(operation, onFinished = {}, done = done)

    private fun <T> runTestOperation(operation: () -> T, onFinished: () -> Unit, done: (T) -> Unit) {
        if (working || dismissed) return
        working = true
        update()
        try {
            val result = operation()
            done(result)
        } catch (error: Exception) {
            message.text = captureSubmissionThrowableMessage(error)
        } finally {
            onFinished()
            working = false
            renderImagesIfNeeded()
            update()
        }
    }

    private fun removeSent(deleting: Boolean) {
        val operation = status?.operationId ?: return
        val testRemove = testOperations?.remove
        if (testRemove != null) {
            runTestOperation({ testRemove(operation, deleting) }) { next ->
                status = next
                onStatusChanged()
                message.text = captureRemovalResultMessage(next.phase)
            }
            return
        }
        run({ database ->
            val credential = charging.existingCaptureCredential()
            CaptureSubmissionClientHandle(database).use { client ->
                if (deleting) {
                    check(credential != null) { context.getString(R.string.capture_evidence_account_required) }
                    client.delete(operation, credential.identityId, credential.token)
                } else {
                    client.cancel(operation, credential?.identityId, credential?.token)
                }
            }
        }) { next ->
            status = next
            onStatusChanged()
            message.text = captureRemovalResultMessage(next.phase)
        }
    }

    private fun importImages(uris: List<Uri>) {
        if (uris.size > screenshotLimit - screenshots.size) {
            message.text = captureScreenshotLimitMessage()
            return
        }
        runOnCaptureBatch({
            uris.map { uri ->
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                context.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it, null, bounds) }
                if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
                    throw MobileCaptureSubmissionException.InvalidScreenshot()
                }
                val options = BitmapFactory.Options().apply {
                    inSampleSize = 1
                    val maxEdge = screenshotEvidenceMaxEdgePixels().toInt()
                    while (maxOf(bounds.outWidth, bounds.outHeight) / inSampleSize > maxEdge) inSampleSize *= 2
                }
                val bitmap = context.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it, null, options) }
                    ?: throw MobileCaptureSubmissionException.InvalidScreenshot()
                try {
                    ByteArrayOutputStream().use { output ->
                        if (!bitmap.compress(Bitmap.CompressFormat.JPEG, screenshotEvidenceJpegQuality().toInt(), output)) {
                            throw MobileCaptureSubmissionException.InvalidScreenshot()
                        }
                        output.toByteArray()
                    }
                } finally {
                    bitmap.recycle()
                }
            }
        }) { imported ->
            if (screenshots.size + imported.size > screenshotLimit) {
                message.text = captureScreenshotLimitMessage()
            } else {
                screenshots += imported
                screenshotsDirty = true
                message.text = ""
            }
        }
    }

    private companion object {
        const val KEY_DRAFT_NOTE = "capture.evidence.draft_note"
        const val KEY_DRAFT_DIRTY = "capture.evidence.draft_dirty"
    }
}
