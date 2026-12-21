package lol.cutout.local

import android.app.Activity
import android.app.AlertDialog
import android.net.Uri
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.TextView
import lol.cutout.CaptureEvidenceDialog
import lol.cutout.CutoutApplication
import lol.cutout.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileCaptureEvidenceDto
import uniffi.cutout_mobile_ffi.MobileCaptureIntegrityDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionCategoriesDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionException
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionLocalPayloadStateDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionOriginDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionPhaseDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionReceiptDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionSourceDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionStatusDto
import uniffi.cutout_mobile_ffi.captureSubmissionErrorMessage
import java.io.ByteArrayInputStream
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalCaptureEvidenceDialogTest {
    @Test
    fun sentCaptureDoesNotOfferServerDeletion() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val receipt = MobileCaptureSubmissionReceiptDto(
            operationId = "fixed-operation",
            sha256 = "a".repeat(64),
            bytes = 100uL,
            receivedAtMilliseconds = 1_700_000_000_000uL,
        )
        fun status(phase: MobileCaptureSubmissionPhaseDto) = MobileCaptureSubmissionStatusDto(
            operationId = "fixed-operation",
            phase = phase,
            origin = MobileCaptureSubmissionOriginDto.UNKNOWN,
            integrity = MobileCaptureIntegrityDto.Unknown,
            localPayloadState = MobileCaptureSubmissionLocalPayloadStateDto.RETAINED,
            categories = MobileCaptureSubmissionCategoriesDto(
                deviceIdentifiers = true,
                location = false,
                notes = false,
                annotations = false,
                settingsObservations = false,
            ),
            droppedMessages = 0uL,
            byteCount = 100uL,
            receipt = receipt,
            failure = null,
        )
        val evidence = MobileCaptureEvidenceDto(
            note = "",
            screenshots = emptyList(),
            noteLimitBytes = 1_024u,
            screenshotLimit = 4u,
            screenshotLimitBytes = 5uL * 1_024uL * 1_024uL,
        )
        val dialog = CaptureEvidenceDialog(
            context = activity,
            charging = (activity.application as CutoutApplication).charging,
            source = MobileCaptureSubmissionSourceDto.LiveCapture("live-id"),
            pickImages = null,
            onReceiptConfirmed = {},
            onStatusChanged = {},
            testOperations = CaptureEvidenceDialog.TestOperations(
                load = { status(MobileCaptureSubmissionPhaseDto.SENT) to evidence },
                prepare = { error("A sent capture cannot be prepared again") },
                send = { _, _ -> error("No send expected") },
                remove = { _, _ -> error("A sent capture is not deleted from the server") },
            ),
        )

        try {
            dialog.show()
            val remove = find(dialog.currentDialog, "captures.send.remove")
            assertEquals(View.GONE, remove.visibility)
            assertEquals(View.VISIBLE, find(dialog.currentDialog, "captures.send.receipt").visibility)
        } finally {
            dialog.removalConfirmationDialog?.dismiss()
            dialog.currentDialog?.dismiss()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun evidenceFailureShowsRetryAndOnlyExplicitConfirmationInvokesSend() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        var loads = 0
        var prepares = 0
        var sends = 0
        val prepared = MobileCaptureSubmissionStatusDto(
            operationId = "fixed-operation",
            phase = MobileCaptureSubmissionPhaseDto.PREPARED,
            origin = MobileCaptureSubmissionOriginDto.UNKNOWN,
            integrity = MobileCaptureIntegrityDto.Unknown,
            localPayloadState = MobileCaptureSubmissionLocalPayloadStateDto.RETAINED,
            categories = MobileCaptureSubmissionCategoriesDto(
                deviceIdentifiers = true,
                location = false,
                notes = true,
                annotations = false,
                settingsObservations = false,
            ),
            droppedMessages = 0uL,
            byteCount = 100uL,
            receipt = null,
            failure = null,
        )
        val evidence = MobileCaptureEvidenceDto(
            note = "private note must not be copied into the confirmation",
            screenshots = emptyList(),
            noteLimitBytes = 1_024u,
            screenshotLimit = 4u,
            screenshotLimitBytes = 5uL * 1_024uL * 1_024uL,
        )
        val dialog = CaptureEvidenceDialog(
            context = activity,
            charging = (activity.application as CutoutApplication).charging,
            source = MobileCaptureSubmissionSourceDto.LiveCapture("live-id"),
            pickImages = null,
            testOperations = CaptureEvidenceDialog.TestOperations(
                load = {
                    loads += 1
                    if (loads == 1) error("evidence unavailable")
                    null to evidence
                },
                prepare = { prepares += 1; prepared },
                send = { operationID, _ ->
                    assertEquals("fixed-operation", operationID)
                    sends += 1
                    prepared
                },
            ),
        )

        try {
            dialog.show()
            val review = find(dialog.currentDialog, "captures.send.review")
            val retry = find(dialog.currentDialog, "captures.evidence.retry")
            assertTrue(retry.isShown)
            assertFalse(review.isEnabled)
            assertEquals(0, prepares)
            assertEquals(0, sends)

            assertTrue(retry.performClick())
            assertEquals(2, loads)
            assertFalse(retry.isShown)
            assertTrue(review.isEnabled)
            assertEquals(0, sends)

            assertTrue(review.performClick())
            val confirmation = checkNotNull(dialog.confirmationDialog)
            assertTrue(confirmation.isShowing)
            val disclosure = confirmation.findViewById<TextView>(android.R.id.message).text.toString()
            assertTrue(disclosure.contains("Origin unknown"))
            assertTrue(disclosure.contains("Integrity unknown"))
            assertFalse(disclosure.contains(evidence.note))
            assertEquals(1, prepares)
            assertEquals(0, sends)

            shadowOf(Looper.getMainLooper()).idle()
            confirmation.getButton(AlertDialog.BUTTON_POSITIVE).performClick()
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, sends)
        } finally {
            dialog.confirmationDialog?.dismiss()
            dialog.currentDialog?.dismiss()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun unsavedDraftTextSurvivesValidationFailureAndRecreation() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val evidence = MobileCaptureEvidenceDto(
            note = "saved server note",
            screenshots = emptyList(),
            noteLimitBytes = 10u,
            screenshotLimit = 4u,
            screenshotLimitBytes = 5uL * 1_024uL * 1_024uL,
        )
        var dismissedDraft: android.os.Bundle? = null
        val dialog = CaptureEvidenceDialog(
            context = activity,
            charging = (activity.application as CutoutApplication).charging,
            source = MobileCaptureSubmissionSourceDto.LiveCapture("live-id"),
            pickImages = null,
            onDismissedDraft = { dismissedDraft = it },
            testOperations = CaptureEvidenceDialog.TestOperations(
                load = { null to evidence },
                prepare = { error("not used") },
                send = { _, _ -> error("not used") },
                save = { _, _ -> error("validation should block save before transport") },
            ),
        )
        try {
            dialog.show()
            val note = find(dialog.currentDialog, "captures.evidence.note") as EditText
            note.setText("This draft note exceeds ten bytes")
            dialog.save()
            assertEquals("This draft note exceeds ten bytes", note.text.toString())
            assertEquals(
                activity.getString(R.string.capture_evidence_note_too_long, 10),
                (find(dialog.currentDialog, "captures.send.error") as TextView).text.toString(),
            )
            dialog.currentDialog?.dismiss()
            shadowOf(Looper.getMainLooper()).idle()
            val savedDraft = checkNotNull(dismissedDraft)

            val recreated = CaptureEvidenceDialog(
                context = activity,
                charging = (activity.application as CutoutApplication).charging,
                source = MobileCaptureSubmissionSourceDto.LiveCapture("live-id"),
                pickImages = null,
                testOperations = CaptureEvidenceDialog.TestOperations(
                    load = { null to evidence },
                    prepare = { error("not used") },
                    send = { _, _ -> error("not used") },
                ),
            )
            recreated.show()
            recreated.restoreDraftState(savedDraft)
            assertEquals(
                "This draft note exceeds ten bytes",
                (find(recreated.currentDialog, "captures.evidence.note") as EditText).text.toString(),
            )
            recreated.currentDialog?.dismiss()
        } finally {
            dialog.currentDialog?.dismiss()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun cancelledCaptureOffersPrivateSendAgain() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val evidence = MobileCaptureEvidenceDto(
            note = "",
            screenshots = emptyList(),
            noteLimitBytes = 1_024u,
            screenshotLimit = 4u,
            screenshotLimitBytes = 5uL * 1_024uL * 1_024uL,
        )
        val cancelled = MobileCaptureSubmissionStatusDto(
            operationId = "cancelled-operation",
            phase = MobileCaptureSubmissionPhaseDto.CANCELLED,
            origin = MobileCaptureSubmissionOriginDto.UNKNOWN,
            integrity = MobileCaptureIntegrityDto.Unknown,
            localPayloadState = MobileCaptureSubmissionLocalPayloadStateDto.RETAINED,
            categories = MobileCaptureSubmissionCategoriesDto(
                deviceIdentifiers = true,
                location = false,
                notes = false,
                annotations = false,
                settingsObservations = false,
            ),
            droppedMessages = 0uL,
            byteCount = 100uL,
            receipt = null,
            failure = null,
        )
        val dialog = CaptureEvidenceDialog(
            context = activity,
            charging = (activity.application as CutoutApplication).charging,
            source = MobileCaptureSubmissionSourceDto.LiveCapture("live-id"),
            pickImages = null,
            testOperations = CaptureEvidenceDialog.TestOperations(
                load = { cancelled to evidence },
                prepare = { cancelled },
                send = { _, _ -> error("This test only checks that Send is offered") },
            ),
        )

        try {
            dialog.show()
            val review = find(dialog.currentDialog, "captures.send.review")
            val message = find(dialog.currentDialog, "captures.send.error") as TextView
            assertTrue(review.isEnabled)
            assertEquals("Send cancelled", message.text.toString())
            assertEquals(View.GONE, find(dialog.currentDialog, "captures.send.remove").visibility)
        } finally {
            dialog.currentDialog?.dismiss()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun unreadableScreenshotUsesTheInvalidScreenshotSentence() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val uri = Uri.parse("content://lol.cutout/unreadable-screenshot")
        shadowOf(activity.contentResolver).registerInputStream(uri, ByteArrayInputStream(ByteArray(0)))
        val evidence = MobileCaptureEvidenceDto(
            note = "",
            screenshots = emptyList(),
            noteLimitBytes = 1_024u,
            screenshotLimit = 4u,
            screenshotLimitBytes = 5uL * 1_024uL * 1_024uL,
        )
        val dialog = CaptureEvidenceDialog(
            context = activity,
            charging = (activity.application as CutoutApplication).charging,
            source = MobileCaptureSubmissionSourceDto.LiveCapture("live-id"),
            pickImages = { importImages -> importImages(listOf(uri)) },
            testOperations = CaptureEvidenceDialog.TestOperations(
                load = { null to evidence },
                prepare = { error("This test does not prepare a transfer") },
                send = { _, _ -> error("This test does not send") },
            ),
        )

        try {
            dialog.show()
            val add = findText(dialog.currentDialog, "Add screenshots")
            assertTrue(add.isEnabled)
            assertTrue(add.performClick())
            val message = find(dialog.currentDialog, "captures.send.error") as TextView
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (message.text.isEmpty() && System.nanoTime() < deadline) {
                shadowOf(Looper.getMainLooper()).idle()
                Thread.sleep(10)
            }
            val expected = captureSubmissionErrorMessage(MobileCaptureSubmissionException.InvalidScreenshot())
            assertEquals("The screenshot could not be read.", expected)
            assertEquals(expected, message.text.toString())
        } finally {
            dialog.currentDialog?.dismiss()
            host.pause().stop().destroy()
        }
    }

    private fun find(dialog: AlertDialog?, tag: String): View {
        val root = checkNotNull(dialog?.window?.decorView)
        return checkNotNull(root.findViewWithTag(tag))
    }

    private fun findText(dialog: AlertDialog?, prefix: String): View {
        val root = checkNotNull(dialog?.window?.decorView)
        return checkNotNull(findText(root, prefix))
    }

    private fun findText(view: View, prefix: String): View? {
        if (view is TextView && view.text?.startsWith(prefix) == true) return view
        if (view is ViewGroup) {
            for (index in 0 until view.childCount) {
                findText(view.getChildAt(index), prefix)?.let { return it }
            }
        }
        return null
    }
}
