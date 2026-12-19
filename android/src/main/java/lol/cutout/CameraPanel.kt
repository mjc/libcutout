package lol.cutout

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Outline
import android.graphics.drawable.BitmapDrawable
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.text.TextUtils
import android.util.Log
import android.util.LruCache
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
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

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
) : ScrollView(context), HorizonTopInsetTarget {
    private val ui = CutoutUi(context)
    private val content = ui.column()
    private val horizonHeader: HorizonScreenHeaderView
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
    private val connect = HorizonScreenChrome.buildActionButton(
        context,
        "",
        primary = true,
        tag = "camera.connect",
        minHeightDp = 52,
    ) { handleReconnectAction() }
    private val captureTitle = ui.text(ui.label("camera.truth.title"), 13f, true, HorizonChromeColors.PEACH)
    private val truthRows = ui.column()
    private val recordOnCamera = HorizonScreenChrome.buildActionButton(
        context,
        "Record on camera",
        primary = true,
        tag = "camera.recording.mockup-action",
        minHeightDp = 52,
    ) {
        val recording = currentState.preview?.onboardRecording == MobileCameraOnboardRecordingStateDto.RECORDING
        client.requestRecording(!recording)
    }
    private val recordingControls = ui.row().apply { visibility = View.GONE }
    private val recordStartButton = HorizonScreenChrome.buildActionButton(
        context,
        ui.label("camera.recording.request_start"),
        primary = true,
        tag = "camera.recording.request-start",
        minHeightDp = 48,
    ) {
        client.requestRecording(true)
    }
    private val recordStopButton = HorizonScreenChrome.buildActionButton(
        context,
        ui.label("camera.recording.request_stop"),
        primary = false,
        tag = "camera.recording.request-stop",
        minHeightDp = 48,
    ) {
        client.requestRecording(false)
    }
    private val recordingUnavailableLabel = ui.text(ui.label("camera.recording.unavailable"), 14f, color = ui.muted)
    private val recordingStatus = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK)
    private val stillButton = HorizonScreenChrome.buildActionButton(
        context,
        ui.label("camera.still.request"),
        primary = false,
        tag = "camera.still.request",
        minHeightDp = 48,
    ) { client.requestStillCapture() }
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
            HorizonScreenChrome.buildActionButton(
                context,
                context.getString(R.string.camera_reconnect),
                primary = true,
                tag = "camera.preview.reconnect",
                minHeightDp = 50,
            ) {
                previewRequested = true
                previewStartIssued = false
                previewSurface.visibility = View.VISIBLE
                client.loadEvidence()
                launchPreviewIfReady()
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        visibility = View.GONE
    }
    private val previewControls = ui.row()
    private val mediaTitle = ui.text(context.getString(R.string.camera_media_title), 16f, false, HorizonChromeColors.INK)
    private val mediaSubtitle = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK).apply { tag = "camera.media.subtitle" }
    private val mediaRows = ui.column()
    private val loadMedia = HorizonScreenChrome.buildActionButton(
        context,
        ui.label("camera.evidence.media_title"),
        primary = false,
        tag = "camera.files.load",
        minHeightDp = 48,
    ) { client.loadMedia() }
    private val loadMoreMedia = HorizonScreenChrome.buildActionButton(
        context,
        ui.label("camera.evidence.media_load_more"),
        primary = false,
        minHeightDp = 48,
    ) {
        mediaPage++
        (currentState.evidence ?: retainedLastEvidence)?.let(::renderMedia)
    }
    private val filesCard = ui.column()
    private val cameraMediaChevron = ui.text("›", 24f, color = HorizonChromeColors.MUTED_INK).apply {
        setPadding(ui.dp(10), 0, 0, 0)
    }
    private val cameraMediaRow = ui.row().apply {
        tag = "camera.media.open"
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = ui.dp(56)
        setPadding(0, ui.dp(12), 0, ui.dp(12))
        background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        isClickable = false
        isFocusable = false
        isEnabled = false
        setOnClickListener {
            if (currentState.connection == CameraConnectionState.CONNECTED && currentState.evidence != null) {
                client.loadMedia()
            }
        }
    }
    private val mainHandler = Handler(Looper.getMainLooper())
    private var thumbnailExecutor: ThreadPoolExecutor? = null
    private var thumbnailGeneration = 0L
    private val inFlightThumbnails = mutableSetOf<String>()
    private val failedThumbnails = mutableMapOf<String, ByteArray>()
    private val activeThumbnailViews = mutableMapOf<String, ImageView>()
    private val thumbnailCache = object : LruCache<String, DecodedThumbnail>(MAX_THUMBNAIL_CACHE_BYTES) {
        override fun sizeOf(key: String, value: DecodedThumbnail): Int =
            value.bitmap.allocationByteCount.coerceAtLeast(1)

        override fun entryRemoved(
            evicted: Boolean,
            key: String,
            oldValue: DecodedThumbnail,
            newValue: DecodedThumbnail?,
        ) {
            if (oldValue.bitmap === newValue?.bitmap) return
            val boundView = activeThumbnailViews[key]
            if (boundView != null && (boundView.drawable as? BitmapDrawable)?.bitmap === oldValue.bitmap) {
                boundView.setImageDrawable(null)
                boundView.visibility = View.GONE
            }
            if (!oldValue.bitmap.isRecycled) {
                oldValue.bitmap.recycle()
            }
        }
    }
    private var active = false
    private var observation: AutoCloseable? = null
    private var downloadDrainObservation: AutoCloseable? = null
    private var deactivateWhenDownloadEnds = false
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
        val scaffold = HorizonScreenChrome.attachScreenScaffold(
            content,
            title = context.getString(R.string.camera),
            subtitle = "Action camera",
            style = HorizonHeaderStyle.DETAIL,
            bodyTopPaddingDp = 0,
            bottomPaddingDp = 32,
        )
        horizonHeader = scaffold.header
        val body = scaffold.body

        statusCard.setBackgroundColor(HorizonChromeColors.CANVAS)
        statusCard.tag = "camera.setup.card"
        statusCard.setPadding(0, ui.dp(8), 0, ui.dp(8))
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
        body.addView(statusCard)

        captureCard.setBackgroundColor(HorizonChromeColors.CANVAS)
        captureCard.tag = "camera.truth.card"
        captureCard.setPadding(0, ui.dp(8), 0, ui.dp(8))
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
        captureCard.addView(
            recordOnCamera,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(16)
                bottomMargin = ui.dp(8)
            },
        )
        recordingControls.addView(
            recordStartButton,
            LinearLayout.LayoutParams(0, ui.dp(48), 1f).apply { marginEnd = ui.dp(8) },
        )
        recordingControls.addView(
            recordStopButton,
            LinearLayout.LayoutParams(0, ui.dp(48), 1f),
        )
        recordingControls.addView(recordingUnavailableLabel)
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
        body.addView(captureCard)

        filesCard.apply {
            tag = "camera.files.card"
            setBackgroundColor(HorizonChromeColors.CANVAS)
            setPadding(0, ui.dp(4), 0, ui.dp(16))
        }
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
        cameraMediaRow.addView(cameraMediaChevron)
        filesCard.addView(cameraMediaRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        filesCard.addView(
            loadMedia,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        filesCard.addView(mediaRows)
        body.addView(filesCard)
        addView(content, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        render(currentState)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        clearDownloadDrainObserver()
        if (observation == null) observation = client.observe { render(it) }
    }

    override fun onDetachedFromWindow() {
        observation?.close()
        observation = null
        clearThumbnailCache()
        shutdownThumbnailExecutor()
        if (deactivateWhenDownloadEnds) {
            watchDownloadForDeactivation()
        }
        super.onDetachedFromWindow()
    }

    override fun setTopInset(px: Int) = horizonHeader.setTopInset(px)

    fun setActive(value: Boolean) {
        if (active == value) return
        active = value
        if (!value) {
            if (previewRequested) {
                previewRequested = false
                previewStartIssued = false
                client.stopPreview()
            }
            // Keep client active while a phone download is in progress so navigating away does not abort the transfer,
            // then deactivate once that transfer ends.
            if (currentState.downloadingPath == null && retainedDownloadingPath == null) {
                deactivateWhenDownloadEnds = false
                clearDownloadDrainObserver()
                client.setActive(false)
            } else {
                deactivateWhenDownloadEnds = true
                if (!isAttachedToWindow) {
                    watchDownloadForDeactivation()
                }
            }
        } else {
            deactivateWhenDownloadEnds = false
            clearDownloadDrainObserver()
            client.setActive(true)
            render(client.current())
        }
    }

    private fun watchDownloadForDeactivation() {
        if (downloadDrainObservation != null) return
        downloadDrainObservation = client.observe { observed ->
            if (active || !deactivateWhenDownloadEnds) {
                clearDownloadDrainObserver()
            } else if (observed.downloadingPath == null) {
                deactivateWhenDownloadEnds = false
                clearDownloadDrainObserver()
                client.setActive(false)
            }
        }
    }

    private fun clearDownloadDrainObserver() {
        downloadDrainObservation?.close()
        downloadDrainObservation = null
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
        val previousEvidence = retainedLastEvidence
        val cameraChanged = state.evidence != null && previousEvidence != null && (
            previousEvidence.movieRtspUri != state.evidence.movieRtspUri ||
                previousEvidence.firmwareVersion != state.evidence.firmwareVersion
            )
        if (cameraChanged || state.connection == CameraConnectionState.UNSUPPORTED) {
            clearRetainedCaches()
        }
        if (state.evidence != null) {
            retainedLastEvidence = if (state.evidence.media != null || retainedLastEvidence?.media == null) {
                state.evidence
            } else {
                state.evidence.copy(media = retainedLastEvidence?.media)
            }
            hadSessionBefore = true
        }
        if (state.downloaded.isNotEmpty()) retainedDownloaded.putAll(state.downloaded)
        if (state.thumbnails.isNotEmpty()) retainThumbnails(state.thumbnails)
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
        if (deactivateWhenDownloadEnds && !active && state.downloadingPath == null && retainedDownloadingPath == null) {
            deactivateWhenDownloadEnds = false
            clearDownloadDrainObserver()
            client.setActive(false)
        }

        val isConnected = state.connection == CameraConnectionState.CONNECTED && state.evidence != null
        if (!isConnected) {
            retainedThumbnails.clear()
            clearThumbnailCache()
        }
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

        val displayedError = state.error ?: state.operationError
        error.text = displayedError.orEmpty()
        error.visibility = if (displayedError == null) View.GONE else View.VISIBLE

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
        statusCard.visibility = if (isConnected && displayedError == null) {
            View.GONE
        } else {
            View.VISIBLE
        }

        cameraMediaRow.isEnabled = isConnected
        cameraMediaRow.isClickable = isConnected
        cameraMediaRow.isFocusable = isConnected
        cameraMediaRow.alpha = if (isConnected) 1f else 0.7f
        cameraMediaChevron.visibility = if (isConnected) View.VISIBLE else View.GONE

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
        // Kept hidden behind the unified recordOnCamera toggle; persistent tagged buttons avoid per-render rebuilds.
        recordingControls.visibility = View.GONE
        if (supportsRecording) {
            recordStartButton.visibility = View.VISIBLE
            recordStartButton.text = ui.label(
                if (state.recordingRequest == CameraRequestState.IN_FLIGHT) {
                    "camera.recording.requesting"
                } else {
                    "camera.recording.request_start"
                },
            )
            recordStartButton.isEnabled = !commandInFlight
            recordStopButton.visibility = View.VISIBLE
            recordStopButton.isEnabled = !commandInFlight
            recordingUnavailableLabel.visibility = View.GONE
            recordingStatus.text = requestLabel(state.recordingRequest, "camera.recording.request_start_sent")
            recordingStatus.visibility = if (state.recordingRequest == null) View.GONE else View.VISIBLE
        } else {
            recordStartButton.visibility = View.GONE
            recordStopButton.visibility = View.GONE
            recordingUnavailableLabel.visibility = View.VISIBLE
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
        ) || state.operationError == context.getString(R.string.camera_preview_failed)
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
            MobileCameraPreviewStateDto.UNAVAILABLE,
        )
        if (previewStarted) {
            previewControls.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    ui.label("camera.preview.stop"),
                    primary = false,
                    tag = "camera.preview.stop",
                    minHeightDp = 48,
                ) {
                    previewRequested = false
                    previewStartIssued = false
                    client.stopPreview()
                }.apply {
                    minWidth = 0
                    minimumWidth = 0
                },
            )
        } else {
            previewControls.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    ui.label("camera.preview.start"),
                    primary = false,
                    tag = "camera.preview.start",
                    minHeightDp = 48,
                ) {
                    previewRequested = true
                    previewStartIssued = false
                    saveRequested = false
                    previewSurface.visibility = View.VISIBLE
                    launchPreviewIfReady()
                }.apply {
                    minWidth = 0
                    minimumWidth = 0
                },
            )
        }
        previewControls.addView(
            HorizonScreenChrome.buildActionButton(
                context,
                ui.label("camera.preview.save"),
                primary = true,
                minHeightDp = 48,
            ) {
                previewRequested = true
                previewStartIssued = false
                saveRequested = true
                previewSurface.visibility = View.VISIBLE
                launchPreviewIfReady()
            }.apply {
                minWidth = 0
                minimumWidth = 0
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(48)).apply {
                marginStart = ui.dp(8)
            },
        )

        renderMedia(evidence, offline = false)
        state.savedPreviewFile?.let { file ->
            previewControls.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    ui.label("camera.preview.export"),
                    primary = false,
                    minHeightDp = 48,
                ) { share(file) }.apply {
                    minWidth = 0
                    minimumWidth = 0
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(48)).apply {
                    marginStart = ui.dp(8)
                },
            )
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
        activeThumbnailViews.clear()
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
                HorizonScreenChrome.buildActionButton(
                    context,
                    ui.label(if (downloading) "camera.evidence.media_cancel" else "camera.evidence.media_download"),
                    primary = false,
                    tag = "camera.media.action.${entry.path}",
                    minHeightDp = 44,
                ) {
                    if (downloading) {
                        pausedDownloadPath = entry.path
                        client.cancelDownload()
                    } else {
                        pausedDownloadPath = null
                        client.download(entry)
                    }
                }.apply {
                    minWidth = 0
                    minimumWidth = 0
                },
            )
        }
        row.addView(top)

        stateThumb(entry.path)?.let { bytes ->
            val thumbnailView = ImageView(context).apply {
                adjustViewBounds = true
                maxHeight = ui.dp(THUMBNAIL_MAX_HEIGHT_DP)
            }
            activeThumbnailViews[entry.path] = thumbnailView
            val cached = thumbnailCache.get(entry.path)
            if (cached != null && sameBytes(cached.bytes, bytes) && !cached.bitmap.isRecycled) {
                thumbnailView.setImageBitmap(cached.bitmap)
                thumbnailView.visibility = View.VISIBLE
            } else {
                thumbnailView.visibility = View.GONE
                requestThumbnailDecode(entry.path, bytes)
            }
            row.addView(thumbnailView)
        }
        val buttons = ui.row()
        stateDownloaded(entry.path)?.let { file ->
            buttons.addView(ui.text(ui.label("camera.evidence.media_saved"), 12f, color = ui.muted))
            buttons.addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    ui.label("camera.evidence.media_export"),
                    primary = false,
                    tag = "camera.media.export.${entry.path}",
                    minHeightDp = 44,
                ) { share(file) }.apply {
                    minWidth = 0
                    minimumWidth = 0
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(44)).apply {
                    marginStart = ui.dp(8)
                },
            )
        }
        if (!offline && mobileNovatekMediaThumbnailsSupported(evidence.firmwareVersion, evidence.configuration)) {
            val thumbnailButton = HorizonScreenChrome.buildActionButton(
                context,
                ui.label("camera.evidence.thumbnail_request"),
                primary = false,
                minHeightDp = 44,
            ) {
                client.loadThumbnail(entry)
            }.apply {
                minWidth = 0
                minimumWidth = 0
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

    private fun retainThumbnails(incoming: Map<String, ByteArray>) {
        incoming.forEach { (path, bytes) ->
            retainedThumbnails.remove(path)
            retainedThumbnails[path] = bytes
        }
        var totalBytes = retainedThumbnails.values.sumOf { it.size.toLong() }
        val iterator = retainedThumbnails.entries.iterator()
        while (totalBytes > MAX_THUMBNAIL_CACHE_BYTES && iterator.hasNext()) {
            totalBytes -= iterator.next().value.size.toLong()
            iterator.remove()
        }
    }

    private fun clearRetainedCaches() {
        retainedLastEvidence = null
        retainedDownloaded.clear()
        retainedThumbnails.clear()
        retainedDownloadingPath = null
        pausedDownloadPath = null
        hadSessionBefore = false
        mediaPage = 1
        clearThumbnailCache()
    }

    private fun clearThumbnailCache() {
        thumbnailGeneration++
        inFlightThumbnails.clear()
        failedThumbnails.clear()
        activeThumbnailViews.values.forEach { imageView ->
            imageView.setImageDrawable(null)
            imageView.visibility = View.GONE
        }
        activeThumbnailViews.clear()
        thumbnailCache.evictAll()
    }

    private fun ensureThumbnailExecutor(): ThreadPoolExecutor {
        thumbnailExecutor?.let { if (!it.isShutdown) return it }
        return ThreadPoolExecutor(
            1,
            1,
            0L,
            TimeUnit.MILLISECONDS,
            ArrayBlockingQueue(MAX_THUMBNAIL_QUEUE_SIZE),
            { runnable -> Thread(runnable, "CutoutCameraThumb").apply { isDaemon = true } },
            ThreadPoolExecutor.AbortPolicy(),
        ).also { thumbnailExecutor = it }
    }

    private fun shutdownThumbnailExecutor() {
        thumbnailExecutor?.shutdownNow()
        thumbnailExecutor = null
    }

    private fun requestThumbnailDecode(path: String, bytes: ByteArray) {
        if (path in inFlightThumbnails) return
        val failed = failedThumbnails[path]
        if (failed != null && sameBytes(failed, bytes)) return
        val token = thumbnailGeneration
        val maxWidthPx = resources.displayMetrics.widthPixels.coerceAtLeast(1)
        val maxHeightPx = ui.dp(THUMBNAIL_MAX_HEIGHT_DP).coerceAtLeast(1)
        inFlightThumbnails += path
        try {
            ensureThumbnailExecutor().execute {
                val decoded = decodeSampledBitmap(bytes, maxWidthPx, maxHeightPx)
                mainHandler.post {
                    if (token != thumbnailGeneration) {
                        if (decoded != null && !decoded.isRecycled) decoded.recycle()
                        return@post
                    }
                    inFlightThumbnails.remove(path)
                    if (decoded == null) {
                        failedThumbnails[path] = bytes
                        return@post
                    }
                    failedThumbnails.remove(path)
                    val currentBytes = stateThumb(path)
                    if (currentBytes == null || !sameBytes(currentBytes, bytes) ||
                        decoded.allocationByteCount > MAX_THUMBNAIL_CACHE_BYTES
                    ) {
                        if (!decoded.isRecycled) decoded.recycle()
                        return@post
                    }
                    thumbnailCache.put(path, DecodedThumbnail(bytes, decoded))
                    val cached = thumbnailCache.get(path)
                    val target = activeThumbnailViews[path]
                    if (target != null && cached != null && cached.bitmap === decoded && !decoded.isRecycled) {
                        target.setImageBitmap(decoded)
                        target.visibility = View.VISIBLE
                    }
                }
            }
        } catch (_: RejectedExecutionException) {
            inFlightThumbnails.remove(path)
        }
    }

    private fun sameBytes(left: ByteArray, right: ByteArray): Boolean =
        left === right || left.contentEquals(right)

    private fun launchPreviewIfReady() {
        if (!active || !previewRequested || previewStartIssued || !previewSurface.holder.surface.isValid) return
        previewStartIssued = true
        client.startPreview(saveRequested)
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
            render(
                currentState.copy(
                    operationError = error.localizedMessage ?: error.message ?: error.javaClass.simpleName,
                ),
            )
        }
    }

    private data class DecodedThumbnail(
        val bytes: ByteArray,
        val bitmap: Bitmap,
    )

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
        const val THUMBNAIL_MAX_HEIGHT_DP = 110
        const val MAX_THUMBNAIL_CACHE_BYTES = 4 * 1024 * 1024
        const val MAX_THUMBNAIL_QUEUE_SIZE = 32

        fun decodeSampledBitmap(bytes: ByteArray, maxWidth: Int, maxHeight: Int): Bitmap? {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
            val options = BitmapFactory.Options().apply {
                inSampleSize = computeSampleSize(bounds.outWidth, bounds.outHeight, maxWidth, maxHeight)
            }
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        }

        fun computeSampleSize(width: Int, height: Int, maxWidth: Int, maxHeight: Int): Int {
            var sample = 1
            while (width / (sample * 2) >= maxWidth || height / (sample * 2) >= maxHeight) {
                sample *= 2
            }
            return sample
        }
    }
}
