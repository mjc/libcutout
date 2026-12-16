package lol.cutout

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.graphics.Outline
import android.net.Uri
import android.provider.Settings
import android.text.TextUtils
import android.util.Log
import android.view.Gravity
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.core.content.FileProvider
import uniffi.cutout_mobile_ffi.MobileCameraOnboardRecordingStateDto
import uniffi.cutout_mobile_ffi.MobileCameraPreviewStateDto
import uniffi.cutout_mobile_ffi.MobileNovatekMediaEntryDto
import uniffi.cutout_mobile_ffi.MobileNovatekReadOnlySnapshotDto
import uniffi.cutout_mobile_ffi.mobileNovatekMediaThumbnailsSupported
import java.io.File

/** Native camera route. The Rust session owns camera identity, read evidence, and command authorization. */
class CameraPanel(
    context: Context,
    private val client: AndroidCameraClient,
    private val onOpenWifiSettings: () -> Unit = {
        try {
            context.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (error: ActivityNotFoundException) {
            Log.w(TAG, "Unable to open Android Wi-Fi settings", error)
        }
    },
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val content = ui.column()
    private val horizonHeader = HorizonScreenChrome.buildHeader(
        context,
        context.getString(R.string.camera),
        "Action camera",
        HorizonHeaderStyle.DETAIL,
    )
    private val statusCard = ui.column()
    private val captureCard = ui.column()
    private val statusTitle = ui.text("", 20f, true).apply { tag = "camera.connection.title" }
    private val statusDetail = ui.text("", 14f, color = HorizonChromeColors.MUTED_INK)
    private val offlineNotice = ui.column().apply {
        tag = "camera.offline.notice"
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
        addView(ui.text(context.getString(R.string.camera_offline_preview_stopped), 14f, color = HorizonChromeColors.MUTED_INK))
        visibility = View.GONE
    }
    private val error = ui.text("", 14f, color = HorizonTokens.CORAL)
    private val connect = ui.action("", true) { handleReconnectAction() }.apply {
        minHeight = ui.dp(52)
        minimumHeight = ui.dp(52)
    }
    private val captureTitle = ui.text(ui.label("camera.truth.title"), 13f, true, HorizonChromeColors.PEACH)
    private val truthRows = ui.column()
    private val mockupMetrics = ui.row()
    private val recordOnCamera = ui.action("Record on camera", primary = true) {
        val recording = currentState.preview?.onboardRecording == MobileCameraOnboardRecordingStateDto.RECORDING
        client.requestRecording(!recording)
    }.apply {
        tag = "camera.recording.mockup-action"
        minHeight = ui.dp(52)
        minimumHeight = ui.dp(52)
    }
    private val recordingControls = ui.row()
    private val recordingStatus = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
    private val stillButton = ui.action(ui.label("camera.still.request")) { client.requestStillCapture() }
    private val stillStatus = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
    private val previewFrame = AspectRatioFrameLayout(context, PREVIEW_ASPECT_RATIO).apply {
        tag = "camera.preview.frame"
        background = HorizonScreenChrome.roundedDrawable(
            context,
            HorizonChromeColors.ELEVATED_SURFACE,
            HorizonChromeColors.DIVIDER,
            radiusDp = 16f,
            strokeDp = 1f,
        )
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) {
                outline.setRoundRect(0, 0, view.width, view.height, ui.dp(16).toFloat())
            }
        }
        clipToOutline = true
    }
    private val previewSurface = SurfaceView(context)
    private val previewOverlayLabel = ui.text("Preview", 14f, color = HorizonChromeColors.INK).apply {
        setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
    }
    private val previewStatus = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
    private val previewLostBanner = ui.column().apply {
        tag = "camera.preview.lost_banner"
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
        addView(ui.text(context.getString(R.string.camera_offline_preview_stopped), 14f, color = HorizonChromeColors.MUTED_INK))
        addView(ui.space(12))
        addView(
            ui.action(context.getString(R.string.camera_reconnect), primary = true) {
                previewRequested = true
                previewStartIssued = false
                previewSurface.visibility = View.VISIBLE
                client.loadEvidence()
                launchPreviewIfReady()
            }.apply {
                tag = "camera.preview.reconnect"
                minHeight = ui.dp(50)
                minimumHeight = ui.dp(50)
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        visibility = View.GONE
    }
    private val previewControls = ui.row()
    private val mediaTitle = ui.text(context.getString(R.string.camera_media_title), 16f, false, HorizonChromeColors.INK)
    private val mediaSubtitle = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK).apply { tag = "camera.media.subtitle" }
    private val mediaRows = ui.column()
    private val loadMedia = ui.action(ui.label("camera.evidence.media_title")) { client.loadMedia() }
    private val loadMoreMedia = ui.action(ui.label("camera.evidence.media_load_more")) {
        mediaPage++
        (currentState.evidence ?: retainedLastEvidence)?.let(::renderMedia)
    }
    private val filesCard = ui.column()
    private val cameraMediaRow = ui.row().apply {
        tag = "camera.media.open"
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = ui.dp(56)
        setPadding(0, ui.dp(12), 0, ui.dp(12))
        background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        isClickable = true
        isFocusable = true
        setOnClickListener { client.loadMedia() }
    }
    private var active = false
    private var observation: AutoCloseable? = null
    private var previewRequested = false
    private var saveRequested = false
    private var previewStartIssued = false
    private var currentState = client.current()
    private var lastConnected = false
    private var hadSessionBefore = false
    private var mediaPage = 1
    private var retainedLastEvidence: MobileNovatekReadOnlySnapshotDto? = null
    private val retainedDownloaded = linkedMapOf<String, File>()
    private val retainedThumbnails = linkedMapOf<String, ByteArray>()
    private var retainedDownloadingPath: String? = null
    private var pausedDownloadPath: String? = null
    private val holderCallback = object : SurfaceHolder.Callback {
        override fun surfaceCreated(holder: SurfaceHolder) {
            client.setPreviewSurface(holder.surface)
            launchPreviewIfReady()
        }

        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
            client.setPreviewSurface(holder.surface)
        }

        override fun surfaceDestroyed(holder: SurfaceHolder) {
            client.setPreviewSurface(null)
        }
    }

    init {
        setBackgroundColor(HorizonChromeColors.CANVAS)
        clipToPadding = false
        content.setPadding(0, 0, 0, ui.dp(32))
        content.addView(horizonHeader)

        statusCard.setBackgroundColor(HorizonChromeColors.CANVAS)
        statusCard.tag = "camera.setup.card"
        statusCard.setPadding(ui.dp(20), ui.dp(8), ui.dp(20), ui.dp(8))
        statusCard.addView(statusTitle)
        statusCard.addView(ui.space(6))
        statusCard.addView(statusDetail)
        statusCard.addView(offlineNotice, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        statusCard.addView(
            connect,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
            },
        )
        statusCard.addView(
            error,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        content.addView(statusCard)

        captureCard.setBackgroundColor(HorizonChromeColors.CANVAS)
        captureCard.tag = "camera.truth.card"
        captureCard.setPadding(ui.dp(20), ui.dp(8), ui.dp(20), ui.dp(8))
        previewSurface.setBackgroundColor(HorizonChromeColors.ELEVATED_SURFACE)
        previewSurface.visibility = View.GONE
        previewSurface.setOnClickListener { /* Keep the preview surface passive, like SwiftUI. */ }
        previewSurface.holder.addCallback(holderCallback)
        previewFrame.addView(
            previewSurface,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
        )
        previewFrame.addView(
            previewOverlayLabel,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.START),
        )
        captureCard.addView(
            previewFrame,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        captureCard.addView(
            previewLostBanner,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(12)
            },
        )
        mockupMetrics.apply {
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            addView(cameraMetric("Mode", "Video", peach = true, endAligned = false), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(cameraMetric("Resolution", "4K", peach = false, endAligned = false), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(cameraMetric("Frame rate", "30 fps", peach = false, endAligned = true), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        captureCard.addView(
            mockupMetrics,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(6)
            },
        )
        captureCard.addView(
            recordOnCamera,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(16)
                bottomMargin = ui.dp(8)
            },
        )
        captureCard.addView(recordingControls)
        captureCard.addView(recordingStatus)
        captureCard.addView(
            stillButton,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(6)
            },
        )
        captureCard.addView(stillStatus)
        captureCard.addView(
            previewControls,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(8)
            },
        )
        captureCard.addView(previewStatus)
        captureCard.addView(
            captureTitle.apply {
                text = ui.label("camera.truth.title").uppercase()
                setPadding(0, ui.dp(18), 0, ui.dp(6))
            },
        )
        captureCard.addView(truthRows)
        content.addView(captureCard)

        filesCard.apply {
            tag = "camera.files.card"
            setBackgroundColor(HorizonChromeColors.CANVAS)
            setPadding(ui.dp(20), ui.dp(4), ui.dp(20), ui.dp(16))
        }
        loadMedia.tag = "camera.files.load"
        cameraMediaRow.addView(
            ui.icon(CutoutSymbol.CAMERA, HorizonChromeColors.PEACH, 22),
            LinearLayout.LayoutParams(ui.dp(24), ui.dp(24)).apply { marginEnd = ui.dp(14) },
        )
        cameraMediaRow.addView(
            ui.column().apply {
                addView(mediaTitle)
                addView(mediaSubtitle)
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        cameraMediaRow.addView(
            ui.text("›", 24f, color = HorizonChromeColors.MUTED_INK).apply {
                setPadding(ui.dp(10), 0, 0, 0)
            },
        )
        filesCard.addView(cameraMediaRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        filesCard.addView(
            loadMedia,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        filesCard.addView(mediaRows)
        content.addView(filesCard)
        addView(content, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        render(currentState)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (observation == null) observation = client.observe { render(it) }
    }

    override fun onDetachedFromWindow() {
        observation?.close()
        observation = null
        super.onDetachedFromWindow()
    }

    fun setActive(value: Boolean) {
        if (active == value) return
        active = value
        if (!value) {
            if (previewRequested) {
                previewRequested = false
                previewStartIssued = false
                client.stopPreview()
            }
            // Keep client active while a phone download is in progress so navigating away does not abort the transfer.
            if (currentState.downloadingPath == null && retainedDownloadingPath == null) {
                client.setActive(false)
            }
        } else {
            client.setActive(true)
            render(client.current())
        }
    }

    private fun handleReconnectAction() {
        if (!currentState.wifiReady) {
            client.setActive(true)
            onOpenWifiSettings()
        } else {
            client.loadEvidence()
        }
    }

    fun render(state: CameraPanelState) {
        currentState = state
        if (state.evidence != null) {
            retainedLastEvidence = if (state.evidence.media != null || retainedLastEvidence?.media == null) {
                state.evidence
            } else {
                state.evidence.copy(media = retainedLastEvidence?.media)
            }
            hadSessionBefore = true
        }
        if (state.downloaded.isNotEmpty()) retainedDownloaded.putAll(state.downloaded)
        if (state.thumbnails.isNotEmpty()) retainedThumbnails.putAll(state.thumbnails)
        if (state.downloadingPath != null) {
            retainedDownloadingPath = state.downloadingPath
            if (pausedDownloadPath == state.downloadingPath) pausedDownloadPath = null
        } else if (retainedDownloadingPath != null) {
            val previous = retainedDownloadingPath
            retainedDownloadingPath = null
            if (previous != null && !retainedDownloaded.containsKey(previous)) {
                pausedDownloadPath = previous
            }
        }

        val isConnected = state.connection == CameraConnectionState.CONNECTED && state.evidence != null
        val isLostOrFailed = !isConnected && (
            hadSessionBefore ||
                state.error != null ||
                state.connection == CameraConnectionState.WIFI_REQUIRED
            )

        statusTitle.text = when (state.connection) {
            CameraConnectionState.NOT_CONFIGURED -> ui.label(
                if (isLostOrFailed) "camera.connection.not_configured" else "camera.connection.not_configured",
            )
            CameraConnectionState.WIFI_REQUIRED -> ui.label("camera.connection.wifi_required")
            CameraConnectionState.DISCOVERING -> ui.label("camera.connection.discovering")
            CameraConnectionState.CONNECTED -> ui.label("camera.connection.connected")
            CameraConnectionState.UNSUPPORTED -> ui.label("camera.connection.unsupported")
        }
        if (isLostOrFailed && hadSessionBefore && state.connection != CameraConnectionState.DISCOVERING) {
            statusTitle.text = context.getString(R.string.camera_connection_lost)
        }
        horizonHeader.updateSubtitle("Action camera · ${statusTitle.text}")

        statusDetail.text = when (state.connection) {
            CameraConnectionState.NOT_CONFIGURED -> ui.label("camera.connection.detail.not_configured")
            CameraConnectionState.WIFI_REQUIRED -> ui.label("camera.connection.detail.wifi_required")
            CameraConnectionState.DISCOVERING -> ui.label("camera.connection.detail.discovering")
            CameraConnectionState.CONNECTED -> ui.label("camera.connection.detail.connected")
            CameraConnectionState.UNSUPPORTED -> ui.label("camera.connection.detail.unsupported")
        }

        offlineNotice.visibility = if (isLostOrFailed && state.connection != CameraConnectionState.DISCOVERING) {
            View.VISIBLE
        } else {
            View.GONE
        }

        error.text = state.error.orEmpty()
        error.visibility = if (state.error == null) View.GONE else View.VISIBLE

        connect.text = when {
            state.isReading -> ui.label("camera.origin.reading")
            isLostOrFailed -> context.getString(R.string.camera_reconnect)
            else -> ui.label("camera.origin.read")
        }
        connect.tag = "camera.connect"
        connect.isEnabled = !state.isReading && (isLostOrFailed || (active && state.wifiReady))
        connect.visibility = if (isConnected) View.GONE else View.VISIBLE
        statusTitle.visibility = if (isConnected || offlineNotice.visibility == View.VISIBLE) View.GONE else View.VISIBLE
        statusDetail.visibility = if (isConnected || offlineNotice.visibility == View.VISIBLE) View.GONE else View.VISIBLE
        statusCard.visibility = if (isConnected && state.error == null && state.operationError == null) {
            View.GONE
        } else {
            View.VISIBLE
        }

        captureCard.visibility = if (isConnected) View.VISIBLE else View.GONE
        val displayEvidence = state.evidence ?: retainedLastEvidence
        val hasOfflineMedia = displayEvidence?.media != null || retainedDownloaded.isNotEmpty() || pausedDownloadPath != null
        filesCard.visibility = if (isConnected || hasOfflineMedia) View.VISIBLE else View.GONE

        if (isConnected && !lastConnected) {
            previewSurface.visibility = View.VISIBLE
            previewRequested = true
            previewSurface.post(::launchPreviewIfReady)
        }
        lastConnected = isConnected

        if (!isConnected) {
            if (hasOfflineMedia && displayEvidence != null) {
                renderMedia(displayEvidence, offline = true)
            }
            return
        }

        val evidence = state.evidence ?: return
        truthRows.removeAllViews()
        truthRows.addView(truthRow(ui.label("camera.truth.preview"), previewLabel(state.preview?.preview)))
        truthRows.addView(truthRow(ui.label("camera.truth.recording"), recordingLabel(state.preview?.onboardRecording)))
        truthRows.addView(
            truthRow(
                ui.label("camera.truth.storage"),
                ui.label(if (evidence.storagePresent) "camera.storage.present" else "camera.storage.missing"),
            ),
        )
        truthRows.addView(truthRow(context.getString(R.string.camera_truth_phone_downloads), phoneDownloadsSummary()))
        captureTitle.contentDescription =
            "${ui.label("camera.truth.title")}, ${ui.label("camera.evidence.firmware")}: ${evidence.firmwareVersion}"

        val supportsRecording = evidence.configuration.any { it.commandId.toInt() == 2001 && it.status.toInt() == 0 }
        recordOnCamera.visibility = if (supportsRecording) View.VISIBLE else View.GONE
        recordOnCamera.text = if (state.preview?.onboardRecording == MobileCameraOnboardRecordingStateDto.RECORDING) {
            "Stop camera recording"
        } else {
            "Record on camera"
        }
        val commandInFlight = state.recordingRequest == CameraRequestState.IN_FLIGHT ||
            state.stillRequest == CameraRequestState.IN_FLIGHT
        recordOnCamera.isEnabled = !commandInFlight
        recordingControls.visibility = View.GONE
        recordingControls.removeAllViews()
        if (supportsRecording) {
            recordingControls.addView(
                ui.action(
                    ui.label(
                        if (state.recordingRequest == CameraRequestState.IN_FLIGHT) {
                            "camera.recording.requesting"
                        } else {
                            "camera.recording.request_start"
                        },
                    ),
                    true,
                ) { client.requestRecording(true) }.apply {
                    tag = "camera.recording.request-start"
                    isEnabled = !commandInFlight
                },
                LinearLayout.LayoutParams(0, ui.dp(48), 1f).apply { marginEnd = ui.dp(8) },
            )
            recordingControls.addView(
                ui.action(ui.label("camera.recording.request_stop")) { client.requestRecording(false) }.apply {
                    tag = "camera.recording.request-stop"
                    isEnabled = !commandInFlight
                },
                LinearLayout.LayoutParams(0, ui.dp(48), 1f),
            )
            recordingStatus.text = requestLabel(state.recordingRequest, "camera.recording.request_start_sent")
            recordingStatus.visibility = if (state.recordingRequest == null) View.GONE else View.VISIBLE
        } else {
            recordingControls.addView(ui.text(ui.label("camera.recording.unavailable"), 14f, color = ui.muted))
            recordingStatus.visibility = View.GONE
        }

        val supportsStill = evidence.configuration.any { it.commandId.toInt() == 1001 && it.status.toInt() == 0 }
        stillButton.visibility = if (supportsStill) View.VISIBLE else View.GONE
        stillButton.text = ui.label(
            if (state.stillRequest == CameraRequestState.IN_FLIGHT) "camera.still.requesting" else "camera.still.request",
        )
        stillButton.tag = "camera.still.request"
        stillButton.isEnabled = !commandInFlight
        stillStatus.text = requestLabel(state.stillRequest, "camera.still.request_sent", "camera.still.requesting")
        stillStatus.visibility = if (state.stillRequest == null) View.GONE else View.VISIBLE

        val preview = state.preview?.preview ?: MobileCameraPreviewStateDto.STOPPED
        previewStatus.text = previewLabel(preview)
        val previewLost = preview in setOf(
            MobileCameraPreviewStateDto.INTERRUPTED,
            MobileCameraPreviewStateDto.UNAVAILABLE,
            MobileCameraPreviewStateDto.STALE,
        ) || state.operationError != null
        previewLostBanner.visibility = if (previewLost) View.VISIBLE else View.GONE
        if (preview !in setOf(MobileCameraPreviewStateDto.STOPPED, MobileCameraPreviewStateDto.UNAVAILABLE)) {
            previewSurface.visibility = View.VISIBLE
        } else if (!previewRequested) {
            previewSurface.visibility = View.GONE
        }
        previewControls.removeAllViews()
        val previewStarted = preview !in setOf(
            MobileCameraPreviewStateDto.STOPPED,
            MobileCameraPreviewStateDto.INTERRUPTED,
        )
        if (previewStarted) {
            previewControls.addView(
                ui.action(ui.label("camera.preview.stop")) {
                    previewRequested = false
                    previewStartIssued = false
                    client.stopPreview()
                }.apply { tag = "camera.preview.stop" },
            )
        } else {
            previewControls.addView(
                ui.action(ui.label("camera.preview.start")) {
                    previewRequested = true
                    previewStartIssued = false
                    saveRequested = false
                    previewSurface.visibility = View.VISIBLE
                    launchPreviewIfReady()
                }.apply { tag = "camera.preview.start" },
            )
        }
        previewControls.addView(
            ui.action(ui.label("camera.preview.save"), true) {
                previewRequested = true
                previewStartIssued = false
                saveRequested = true
                previewSurface.visibility = View.VISIBLE
                launchPreviewIfReady()
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(48)).apply {
                marginStart = ui.dp(8)
            },
        )

        renderMedia(evidence, offline = false)
        state.savedPreviewFile?.let { file ->
            previewControls.addView(
                ui.action(ui.label("camera.preview.export")) { share(file) },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(48)).apply {
                    marginStart = ui.dp(8)
                },
            )
        }
        state.operationError?.let {
            error.text = it
            error.visibility = View.VISIBLE
            statusCard.visibility = View.VISIBLE
        }
    }

    private fun phoneDownloadsSummary(): String {
        val activeDownload = currentState.downloadingPath ?: retainedDownloadingPath
        val downloadedCount = retainedDownloaded.size
        return when {
            activeDownload != null -> context.getString(R.string.camera_media_downloading)
            downloadedCount > 0 -> context.getString(R.string.camera_phone_downloads_count, downloadedCount)
            pausedDownloadPath != null -> context.getString(R.string.camera_media_download_paused)
            else -> context.getString(R.string.camera_phone_downloads_none)
        }
    }

    private fun renderMedia(evidence: MobileNovatekReadOnlySnapshotDto, offline: Boolean = false) {
        val media = evidence.media.orEmpty()
        mediaRows.removeAllViews()
        mediaPage = mediaPage.coerceAtLeast(1)
        loadMedia.visibility = if (!offline && evidence.media == null) View.VISIBLE else View.GONE
        mediaSubtitle.text = when {
            offline && evidence.media != null -> context.getString(R.string.camera_media_last_known)
            evidence.media != null -> context.getString(R.string.camera_media_clips_count, media.size)
            else -> ""
        }
        mediaSubtitle.visibility = if (mediaSubtitle.text.isNullOrBlank()) View.GONE else View.VISIBLE

        if (evidence.media == null) return
        if (media.isEmpty()) {
            mediaRows.addView(ui.text(ui.label("camera.evidence.metadata_only"), 14f, color = ui.muted))
            return
        }
        mediaRows.addView(ui.space(8))
        media.take(mediaPage * 100).forEachIndexed { index, entry ->
            if (index > 0) mediaRows.addView(ui.divider())
            mediaRows.addView(mediaRow(evidence, entry, offline))
        }
        loadMoreMedia.visibility = if (mediaPage * 100 < media.size) View.VISIBLE else View.GONE
        if (loadMoreMedia.parent == null) mediaRows.addView(loadMoreMedia)
        mediaRows.addView(ui.space(8))
        mediaRows.addView(ui.text(ui.label("camera.evidence.media_local_only"), 12f, color = ui.muted))
    }

    private fun mediaRow(
        evidence: MobileNovatekReadOnlySnapshotDto,
        entry: MobileNovatekMediaEntryDto,
        offline: Boolean,
    ): View {
        val row = ui.column()
        row.setPadding(0, ui.dp(12), 0, ui.dp(12))
        val top = ui.row()
        val details = ui.column().apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        details.addView(
            ui.text(entry.name, 14f, true).apply {
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
            },
        )
        val locationState = when {
            stateIsDownloading(entry.path) -> context.getString(R.string.camera_media_downloading)
            stateDownloaded(entry.path) != null -> context.getString(R.string.camera_media_saved_phone)
            pausedDownloadPath == entry.path -> context.getString(R.string.camera_media_download_paused)
            else -> context.getString(R.string.camera_media_on_camera)
        }
        details.addView(ui.text("${entry.time} · $locationState", 12f, color = ui.muted))
        top.addView(details)

        val downloading = stateIsDownloading(entry.path)
        if (!offline || downloading) {
            top.addView(
                ui.action(
                    ui.label(if (downloading) "camera.evidence.media_cancel" else "camera.evidence.media_download"),
                ) {
                    if (downloading) {
                        pausedDownloadPath = entry.path
                        client.cancelDownload()
                    } else {
                        pausedDownloadPath = null
                        client.download(entry)
                    }
                }.apply { tag = "camera.media.action.${entry.path}" },
            )
        }
        row.addView(top)

        stateThumb(entry.path)?.let { bytes ->
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { bitmap ->
                row.addView(
                    ImageView(context).apply {
                        setImageBitmap(bitmap)
                        adjustViewBounds = true
                        maxHeight = ui.dp(110)
                    },
                )
            }
        }
        val buttons = ui.row()
        stateDownloaded(entry.path)?.let { file ->
            buttons.addView(ui.text(ui.label("camera.evidence.media_saved"), 12f, color = ui.muted))
            buttons.addView(
                ui.action(ui.label("camera.evidence.media_export")) { share(file) }.apply {
                    tag = "camera.media.export.${entry.path}"
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(44)).apply {
                    marginStart = ui.dp(8)
                },
            )
        }
        if (!offline && mobileNovatekMediaThumbnailsSupported(evidence.firmwareVersion, evidence.configuration)) {
            val thumbnailButton = ui.action(ui.label("camera.evidence.thumbnail_request")) {
                client.loadThumbnail(entry)
            }
            thumbnailButton.isEnabled = currentState.thumbnailPath == null || currentState.thumbnailPath == entry.path
            buttons.addView(
                thumbnailButton,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(44)).apply {
                    marginStart = ui.dp(8)
                },
            )
        }
        if (buttons.childCount > 0) row.addView(buttons)
        return row
    }

    private fun stateIsDownloading(path: String): Boolean =
        currentState.downloadingPath == path || retainedDownloadingPath == path

    private fun stateDownloaded(path: String): File? =
        currentState.downloaded[path] ?: retainedDownloaded[path]

    private fun stateThumb(path: String): ByteArray? =
        currentState.thumbnails[path] ?: retainedThumbnails[path]

    private fun launchPreviewIfReady() {
        if (!active || !previewRequested || previewStartIssued || !previewSurface.holder.surface.isValid) return
        previewStartIssued = true
        client.startPreview(saveRequested)
    }

    private fun cameraMetric(label: String, value: String, peach: Boolean = false, endAligned: Boolean = false): View = ui.column().apply {
        gravity = if (endAligned) Gravity.END else Gravity.START
        setPadding(0, ui.dp(14), 0, ui.dp(14))
        addView(ui.text(label, 12f, color = HorizonChromeColors.MUTED_INK))
        addView(
            ui.text(value, 20f, true, if (peach) HorizonChromeColors.PEACH else HorizonChromeColors.INK).apply {
                setPadding(0, ui.dp(4), 0, 0)
            },
        )
    }

    private fun truthRow(title: String, value: String): View = ui.row().apply {
        minimumHeight = ui.dp(46)
        setPadding(0, ui.dp(10), 0, ui.dp(10))
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        addView(ui.text(title, 15f, color = HorizonChromeColors.INK), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(
            ui.text(value, 14f, true, color = HorizonChromeColors.PEACH),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        contentDescription = "$title, $value"
    }

    private fun previewLabel(state: MobileCameraPreviewStateDto?): String = ui.label(
        when (state) {
            MobileCameraPreviewStateDto.BUFFERING -> "camera.preview.buffering"
            MobileCameraPreviewStateDto.LIVE -> "camera.preview.live"
            MobileCameraPreviewStateDto.STALE -> "camera.preview.stale"
            MobileCameraPreviewStateDto.INTERRUPTED -> "camera.preview.interrupted"
            MobileCameraPreviewStateDto.UNAVAILABLE -> "camera.preview.unavailable"
            MobileCameraPreviewStateDto.STOPPED, null -> "camera.preview.stopped"
        },
    )

    private fun recordingLabel(state: MobileCameraOnboardRecordingStateDto?): String = ui.label(
        when (state) {
            MobileCameraOnboardRecordingStateDto.STOPPED -> "camera.recording.stopped"
            MobileCameraOnboardRecordingStateDto.RECORDING -> "camera.recording.active"
            MobileCameraOnboardRecordingStateDto.UNKNOWN, null -> "camera.recording.unknown"
        },
    )

    private fun requestLabel(
        state: CameraRequestState?,
        acknowledged: String,
        requesting: String = "camera.recording.requesting",
    ): String = ui.label(
        when (state) {
            CameraRequestState.IN_FLIGHT -> requesting
            CameraRequestState.ACKNOWLEDGED -> acknowledged
            CameraRequestState.REFUSED -> "camera.command.refused"
            CameraRequestState.UNKNOWN -> "camera.command.unknown"
            CameraRequestState.TIMED_OUT -> "camera.command.timed_out"
            CameraRequestState.FAILED -> "camera.command.failed"
            null -> "camera.command.unknown"
        },
    )

    private fun share(file: File) {
        try {
            val uri: Uri = FileProvider.getUriForFile(context, "${context.packageName}.exports", file)
            context.startActivity(
                Intent.createChooser(
                    Intent(Intent.ACTION_SEND).apply {
                        type = "application/octet-stream"
                        putExtra(Intent.EXTRA_STREAM, uri)
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    },
                    ui.label("camera.evidence.media_export"),
                ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        } catch (error: Exception) {
            Log.w(TAG, "Unable to export camera media", error)
            currentState = currentState.copy(operationError = error.localizedMessage)
        }
    }

    private class AspectRatioFrameLayout(context: Context, private val aspectRatio: Float) : FrameLayout(context) {
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val width = MeasureSpec.getSize(widthMeasureSpec)
            if (width > 0) {
                val height = (width / aspectRatio).toInt().coerceAtLeast(1)
                super.onMeasure(
                    MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
                    MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY),
                )
            } else {
                super.onMeasure(widthMeasureSpec, heightMeasureSpec)
            }
        }
    }

    private companion object {
        const val TAG = "CutoutCameraPanel"
        const val PREVIEW_ASPECT_RATIO = 16f / 9f
    }
}
