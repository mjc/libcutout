package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.util.concurrent.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.cutout_mobile_ffi.MobileRideIdDto
import uniffi.cutout_mobile_ffi.MobileRidePhotoDto
import uniffi.cutout_mobile_ffi.RideDatabaseHandle
import uniffi.cutout_mobile_ffi.mobileRidePhotoLimits
import kotlin.math.roundToInt

/** Local, normalized photo attachments belonging to one selected ride. */
internal class RidePhotoSection(
    context: Context,
    private val rideId: MobileRideIdDto,
    private val database: () -> RideDatabaseHandle,
    private val pick: ((Uri?) -> Unit) -> Unit,
) : LinearLayout(context) {
    private data class PhotoThumbnail(
        val photo: MobileRidePhotoDto,
        val bitmap: Bitmap?,
    )

    private class PhotoSizeLimitException : IOException()

    private val ui = CutoutUi(context)
    private val workerScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mainHandler = Handler(Looper.getMainLooper())
    private val title = ui.text(context.getString(R.string.ride_photo_title), 18f, true).apply {
        isAccessibilityHeading = true
    }
    private val count = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK)
    private val status = ui.text("", 14f, false, HorizonChromeColors.MUTED_INK)
    private val progress = ProgressBar(context).apply {
        isIndeterminate = true
        visibility = View.GONE
        contentDescription = context.getString(R.string.ride_photo_loading)
    }
    private val addButton = ui.gloveButton(
        title = context.getString(R.string.ride_photo_add),
        fill = HorizonChromeColors.PEACH,
        textColor = HorizonChromeColors.BANNER_INK,
        borderColor = null,
        minHeightDp = 48,
    ) { requestPhoto() }.apply {
        tag = "ride_photo_add"
        contentDescription = context.getString(R.string.ride_photo_add)
    }
    private val thumbnailRow = ui.row().apply {
        gravity = Gravity.CENTER_VERTICAL
        tag = "ride_photo_thumbnails"
    }
    private val thumbnailScroller = HorizontalScrollView(context).apply {
        isHorizontalScrollBarEnabled = false
        addView(
            thumbnailRow,
            ViewGroup.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }
    private var thumbnails: List<PhotoThumbnail> = emptyList()
    private var readJob: Job? = null
    private var operationJob: Job? = null
    private var readGeneration = 0L
    private var lifetimeGeneration = 0L
    private var pickerGeneration = 0L
    private var maximumPhotos = 0
    private var maximumBytes = 0
    private var busy = false
    private var disposed = false
    private var statusAfterRead: String? = null
    private var previewDialog: AlertDialog? = null
    private var removeDialog: AlertDialog? = null
    private var previewBitmap: Bitmap? = null
    private var previewFallbackBitmap: Bitmap? = null
    private val deferredPreviewBitmaps = mutableSetOf<Bitmap>()
    private var previewJob: Job? = null
    private var previewImage: ImageView? = null
    private var previewMessage: TextView? = null
    private val detachDisposeRunnable = Runnable {
        if (!isAttachedToWindow) dispose()
    }

    init {
        orientation = VERTICAL
        tag = "ride_photo_section"
        background = HorizonScreenChrome.roundedDrawable(
            context,
            HorizonChromeColors.ELEVATED_SURFACE,
            HorizonChromeColors.DIVIDER,
            radiusDp = 18f,
            strokeDp = 1f,
        )
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
        addView(title, matchWrap())
        addView(count, spaced(2))
        addView(
            ui.text(context.getString(R.string.ride_photo_privacy), 13f, false, HorizonChromeColors.MUTED_INK),
            spaced(4),
        )
        val statusRow = ui.row()
        statusRow.addView(progress, LinearLayout.LayoutParams(ui.dp(20), ui.dp(20)))
        statusRow.addView(status, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
            leftMargin = ui.dp(8)
        })
        addView(statusRow, spaced(8))
        addView(thumbnailScroller, spaced(4))
        addView(addButton, spaced(10))
        refresh()
    }

    /** Reloads photos after the host reuses this section for the same ride. */
    fun refresh() {
        if (disposed) return
        val lifeToken = lifetimeGeneration
        val token = ++readGeneration
        readJob?.cancel()
        setBusy(true)
        status.text = context.getString(R.string.ride_photo_loading)
        readJob = workerScope.launch {
            val decoded = ArrayList<PhotoThumbnail>()
            var posted = false
            try {
                val limits = mobileRidePhotoLimits()
                val photos = database().ridePhotos(rideId)
                for (photo in photos) {
                    currentCoroutineContext().ensureActive()
                    decoded.add(PhotoThumbnail(photo, decodeThumbnail(photo.jpeg)))
                }
                posted = mainHandler.post {
                    if (!isCurrentRead(lifeToken, token)) {
                        recycle(decoded.mapNotNull(PhotoThumbnail::bitmap))
                        return@post
                    }
                    replaceThumbnails(decoded)
                    maximumPhotos = limits.count.toInt()
                    maximumBytes = limits.bytesPerPhoto.toInt()
                    setBusy(false)
                    val afterRead = statusAfterRead
                    statusAfterRead = null
                    status.text = afterRead ?: when {
                        maximumPhotos > 0 && decoded.size >= maximumPhotos ->
                            context.getString(R.string.ride_photo_limit_reached, maximumPhotos)
                        decoded.isEmpty() -> context.getString(R.string.ride_photo_empty)
                        else -> ""
                    }
                    updateCount()
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                Log.w(TAG, "Could not load ride photo attachments", failure)
                mainHandler.post {
                    if (!isCurrentRead(lifeToken, token)) return@post
                    statusAfterRead = null
                    setBusy(false)
                    status.text = context.getString(R.string.ride_photo_load_failed)
                    updateCount()
                }
            } finally {
                if (!posted && decoded.isNotEmpty()) {
                    recycle(decoded.mapNotNull(PhotoThumbnail::bitmap))
                }
            }
        }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        mainHandler.removeCallbacks(detachDisposeRunnable)
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        mainHandler.post(detachDisposeRunnable)
    }

    /** Cancels background work and retires callbacks and dialogs owned by this section. */
    fun dispose() {
        if (Looper.myLooper() != Looper.getMainLooper()) {
            mainHandler.post { dispose() }
            return
        }
        if (disposed) return
        disposed = true
        lifetimeGeneration += 1
        pickerGeneration += 1
        readGeneration += 1
        readJob?.cancel()
        operationJob?.cancel()
        previewJob?.cancel()
        workerScope.cancel()
        mainHandler.removeCallbacks(detachDisposeRunnable)
        previewImage?.setImageDrawable(null)
        previewDialog?.dismiss()
        removeDialog?.dismiss()
        previewDialog = null
        removeDialog = null
        previewBitmap?.takeUnless(Bitmap::isRecycled)?.recycle()
        previewBitmap = null
        previewFallbackBitmap = null
        recycle(deferredPreviewBitmaps.toList())
        deferredPreviewBitmaps.clear()
        previewImage = null
        previewMessage = null
        releaseThumbnails()
    }

    private fun requestPhoto() {
        if (disposed || busy || (maximumPhotos > 0 && thumbnails.size >= maximumPhotos)) return
        if (maximumPhotos == 0) {
            refresh()
            return
        }
        val token = lifetimeGeneration
        val pickerToken = ++pickerGeneration
        try {
            pick { uri ->
                mainHandler.post {
                    if (!isCurrentLifetime(token) || pickerToken != pickerGeneration) return@post
                    if (uri != null) normalizeAndStore(uri, token)
                }
            }
        } catch (failure: Exception) {
            Log.w(TAG, "Could not open ride photo picker", failure)
            status.text = context.getString(R.string.ride_photo_picker_failed)
        }
    }

    private fun normalizeAndStore(uri: Uri, token: Long) {
        val byteLimit = maximumBytes.takeIf { it > 0 } ?: FALLBACK_MAX_BYTES
        setBusy(true)
        status.text = context.getString(R.string.ride_photo_saving)
        operationJob?.cancel()
        operationJob = workerScope.launch {
            try {
                val jpeg = normalizePhoto(uri, byteLimit)
                currentCoroutineContext().ensureActive()
                database().addRidePhoto(rideId, directRidePhotoBytes(jpeg))
                mainHandler.post {
                    if (!isCurrentLifetime(token)) return@post
                    setBusy(false)
                    statusAfterRead = context.getString(R.string.ride_photo_saved)
                    refresh()
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                Log.w(TAG, "Could not save ride photo attachment", failure)
                mainHandler.post {
                    if (!isCurrentLifetime(token)) return@post
                    setBusy(false)
                    status.text = when {
                        thumbnails.size >= maximumPhotos && maximumPhotos > 0 ->
                            context.getString(R.string.ride_photo_limit_reached, maximumPhotos)
                        failure is PhotoSizeLimitException ->
                            context.getString(R.string.ride_photo_too_large)
                        failure is IOException || failure is IllegalArgumentException ->
                            context.getString(R.string.ride_photo_decode_failed)
                        else -> context.getString(R.string.ride_photo_save_failed)
                    }
                    refreshAfterError()
                }
            }
        }
    }

    private fun showPreview(item: PhotoThumbnail, index: Int) {
        if (disposed) return
        val token = lifetimeGeneration
        previewFallbackBitmap = item.bitmap
        val dialog = HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setTitle(context.getString(R.string.ride_photo_preview_title, index + 1))
                .setView(previewContent(item))
                .setPositiveButton(R.string.ride_photo_remove, null)
                .setNegativeButton(R.string.ride_photo_close, null),
            positiveColor = HorizonTokens.CORAL,
            onCreate = { created ->
                previewDialog = created
                created.setOnDismissListener {
                    if (previewDialog === created) {
                        previewDialog = null
                        previewJob?.cancel()
                        previewImage?.setImageDrawable(null)
                        previewImage = null
                        previewMessage = null
                        val thumbnailBitmaps = thumbnails.mapNotNull(PhotoThumbnail::bitmap).toSet()
                        val toRecycle = buildList {
                            previewBitmap?.let { if (it !in thumbnailBitmaps) add(it) }
                            deferredPreviewBitmaps.forEach { if (it !in thumbnailBitmaps) add(it) }
                        }
                        previewBitmap = null
                        previewFallbackBitmap = null
                        deferredPreviewBitmaps.clear()
                        recycle(toRecycle)
                    }
                }
            },
            onShow = { created ->
                created.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                    if (isCurrentLifetime(token)) confirmRemoval(item.photo)
                }
            },
        )
        loadPreview(item, token, dialog)
    }

    private fun previewContent(item: PhotoThumbnail): View {
        val content = ui.column().apply { gravity = Gravity.CENTER }
        previewMessage = ui.text(
            context.getString(R.string.ride_photo_loading),
            15f,
            false,
            HorizonChromeColors.MUTED_INK,
        ).apply { gravity = Gravity.CENTER }
        content.addView(
            previewMessage,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(180)),
        )
        previewImage = ImageView(context).apply {
            adjustViewBounds = true
            scaleType = ImageView.ScaleType.FIT_CENTER
            contentDescription = context.getString(R.string.ride_photo_preview_image)
            item.bitmap?.let(::setImageBitmap)
        }
        content.addView(
            previewImage,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(320)),
        )
        return content
    }

    private fun loadPreview(item: PhotoThumbnail, token: Long, dialog: AlertDialog) {
        previewJob?.cancel()
        previewJob = workerScope.launch {
            val bitmap = decodePreview(item.photo.jpeg)
            if (!currentCoroutineContext().isActive) {
                bitmap?.recycle()
                return@launch
            }
            mainHandler.post {
                val isActivePreview = isCurrentLifetime(token) && previewDialog === dialog && dialog.isShowing
                if (!isActivePreview) {
                    bitmap?.recycle()
                    return@post
                }
                if (bitmap == null) {
                    previewMessage?.text = context.getString(R.string.ride_photo_damaged)
                    return@post
                }
                previewMessage?.visibility = View.GONE
                val previous = previewBitmap
                previewImage?.setImageBitmap(bitmap)
                previewBitmap = bitmap
                previewFallbackBitmap = null
                val thumbnailBitmaps = thumbnails.mapNotNull(PhotoThumbnail::bitmap).toSet()
                val toRecycle = buildList {
                    if (previous != null && previous !== bitmap && previous !in thumbnailBitmaps) add(previous)
                    deferredPreviewBitmaps.forEach { if (it !== bitmap && it !in thumbnailBitmaps) add(it) }
                }
                deferredPreviewBitmaps.clear()
                recycle(toRecycle)
            }
        }
    }

    private fun confirmRemoval(photo: MobileRidePhotoDto) {
        if (disposed) return
        val token = lifetimeGeneration
        removeDialog = HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setTitle(R.string.ride_photo_remove_title)
                .setMessage(R.string.ride_photo_remove_message)
                .setPositiveButton(R.string.ride_photo_remove) { _, _ -> removePhoto(photo, token) }
                .setNegativeButton(R.string.ride_photo_cancel, null),
            positiveColor = HorizonTokens.CORAL,
            onCreate = { dialog ->
                dialog.setOnDismissListener { if (removeDialog === dialog) removeDialog = null }
            },
        )
    }

    private fun removePhoto(photo: MobileRidePhotoDto, token: Long) {
        setBusy(true)
        status.text = context.getString(R.string.ride_photo_removing)
        operationJob?.cancel()
        operationJob = workerScope.launch {
            try {
                currentCoroutineContext().ensureActive()
                val removed = database().removeRidePhoto(rideId, photo.id)
                mainHandler.post {
                    if (!isCurrentLifetime(token)) return@post
                    previewDialog?.dismiss()
                    removeDialog?.dismiss()
                    setBusy(false)
                    statusAfterRead = if (removed) {
                        context.getString(R.string.ride_photo_removed)
                    } else {
                        context.getString(R.string.ride_photo_remove_missing)
                    }
                    refresh()
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                Log.w(TAG, "Could not remove ride photo attachment", failure)
                mainHandler.post {
                    if (!isCurrentLifetime(token)) return@post
                    previewDialog?.dismiss()
                    removeDialog?.dismiss()
                    setBusy(false)
                    status.text = context.getString(R.string.ride_photo_remove_failed)
                }
            }
        }
    }

    private fun refreshAfterError() {
        statusAfterRead = status.text.toString()
        refresh()
    }

    private fun replaceThumbnails(updated: List<PhotoThumbnail>) {
        thumbnailRow.removeAllViews()
        releaseThumbnails()
        thumbnails = updated
        updated.forEachIndexed { index, item ->
            val card = ui.column().apply {
                gravity = Gravity.CENTER
                background = HorizonScreenChrome.roundedDrawable(
                    context,
                    HorizonChromeColors.CANVAS,
                    HorizonChromeColors.DIVIDER,
                    radiusDp = 12f,
                    strokeDp = 1f,
                )
                setPadding(ui.dp(6), ui.dp(6), ui.dp(6), ui.dp(6))
            }
            val image = if (item.bitmap != null) {
                ImageView(context).apply {
                    setImageBitmap(item.bitmap)
                    scaleType = ImageView.ScaleType.CENTER_CROP
                    contentDescription = context.getString(R.string.ride_photo_preview_title, index + 1)
                    isClickable = true
                    isFocusable = true
                    setOnClickListener { showPreview(item, index) }
                    tag = "ride_photo_preview_$index"
                }
            } else {
                ui.text(context.getString(R.string.ride_photo_damaged), 12f, false, HorizonChromeColors.MUTED_INK).apply {
                    gravity = Gravity.CENTER
                    contentDescription = context.getString(R.string.ride_photo_damaged)
                    isClickable = true
                    isFocusable = true
                    setOnClickListener { showPreview(item, index) }
                    tag = "ride_photo_preview_$index"
                }
            }
            card.addView(image, LinearLayout.LayoutParams(ui.dp(104), ui.dp(104)))
            card.addView(
                ui.action(context.getString(R.string.ride_photo_preview), false) { showPreview(item, index) }.apply {
                    textSize = 13f
                    minHeight = ui.dp(48)
                    minimumHeight = ui.dp(48)
                    contentDescription = context.getString(R.string.ride_photo_preview_title, index + 1)
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(48)),
            )
            thumbnailRow.addView(
                card,
                LinearLayout.LayoutParams(ui.dp(124), ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    if (index > 0) leftMargin = ui.dp(8)
                },
            )
        }
        updateCount()
    }

    private fun updateCount() {
        count.text = if (maximumPhotos > 0) {
            context.getString(R.string.ride_photo_count, thumbnails.size, maximumPhotos)
        } else {
            ""
        }
        addButton.text = context.getString(
            if (maximumPhotos == 0) R.string.ride_photo_retry_load else R.string.ride_photo_add,
        )
        addButton.isEnabled = !busy && (maximumPhotos == 0 || thumbnails.size < maximumPhotos)
        addButton.alpha = if (addButton.isEnabled) 1f else .55f
    }

    private fun setBusy(value: Boolean) {
        busy = value
        progress.visibility = if (value) View.VISIBLE else View.GONE
        updateCount()
    }

    private fun releaseThumbnails() {
        val activeFallback = previewFallbackBitmap?.takeIf { previewDialog != null }
        val toRecycle = ArrayList<Bitmap>(thumbnails.size)
        for (item in thumbnails) {
            val bm = item.bitmap ?: continue
            if (bm === activeFallback) {
                deferredPreviewBitmaps.add(bm)
            } else {
                toRecycle.add(bm)
            }
        }
        recycle(toRecycle)
        thumbnails = emptyList()
    }

    private fun recycle(bitmaps: List<Bitmap>) {
        bitmaps.distinct().filterNot(Bitmap::isRecycled).forEach(Bitmap::recycle)
    }

    private fun decodeThumbnail(jpeg: ByteArray): Bitmap? =
        decodeStoredPhoto(jpeg, THUMBNAIL_SIZE)

    private fun decodePreview(jpeg: ByteArray): Bitmap? =
        decodeStoredPhoto(jpeg, PREVIEW_SIZE)

    private fun decodeStoredPhoto(jpeg: ByteArray, maximumDimension: Int): Bitmap? {
        return try {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
            val sample = photoSampleSize(bounds.outWidth, bounds.outHeight, maximumDimension)
            BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size, BitmapFactory.Options().apply {
                inSampleSize = sample
                inPreferredConfig = Bitmap.Config.ARGB_8888
            })
        } catch (failure: RuntimeException) {
            Log.w(TAG, "Could not decode stored ride photo preview", failure)
            null
        }
    }

    private fun normalizePhoto(uri: Uri, byteLimit: Int): ByteArray {
        val imageSource = ImageDecoder.createSource(context.contentResolver, uri)
        val decoded = ImageDecoder.decodeBitmap(imageSource) { decoder, info, _ ->
            val target = ridePhotoTargetSize(info.size.width, info.size.height, NORMALIZED_LONG_EDGE)
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            decoder.setTargetSize(target.width, target.height)
        }
        return try {
            encodePhoto(decoded, byteLimit)
        } finally {
            decoded.recycle()
        }
    }

    private fun encodePhoto(source: Bitmap, maximumBytes: Int): ByteArray {
        val qualityPasses = intArrayOf(88, 80, 72, 64, 56)
        qualityPasses.forEach { quality ->
            compressJpeg(source, quality)?.let { encoded -> if (encoded.size <= maximumBytes) return encoded }
        }
        var factor = .85f
        while (factor >= .45f) {
            val width = (source.width * factor).roundToInt().coerceAtLeast(1)
            val height = (source.height * factor).roundToInt().coerceAtLeast(1)
            val resized = Bitmap.createScaledBitmap(source, width, height, true)
            try {
                for (quality in intArrayOf(78, 68, 58)) {
                    compressJpeg(resized, quality)?.let { encoded -> if (encoded.size <= maximumBytes) return encoded }
                }
            } finally {
                if (resized !== source && !resized.isRecycled) resized.recycle()
            }
            factor *= .85f
        }
        throw PhotoSizeLimitException()
    }

    private fun compressJpeg(bitmap: Bitmap, quality: Int): ByteArray? = ByteArrayOutputStream().use { output ->
        if (!bitmap.compress(Bitmap.CompressFormat.JPEG, quality, output)) null else output.toByteArray()
    }

    private fun isCurrentLifetime(token: Long): Boolean = !disposed && token == lifetimeGeneration

    private fun isCurrentRead(lifeToken: Long, readToken: Long): Boolean =
        isCurrentLifetime(lifeToken) && readToken == readGeneration

    private fun spaced(topDp: Int): LinearLayout.LayoutParams = matchWrap().apply {
        topMargin = ui.dp(topDp)
    }

    private fun matchWrap() = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
    )

    private companion object {
        const val TAG = "RidePhotoSection"
        const val NORMALIZED_LONG_EDGE = 1600
        const val THUMBNAIL_SIZE = 320
        const val PREVIEW_SIZE = 1_200
        const val FALLBACK_MAX_BYTES = 1_048_576
    }
}

internal data class RidePhotoTargetSize(val width: Int, val height: Int)

internal fun ridePhotoTargetSize(width: Int, height: Int, maximumDimension: Int): RidePhotoTargetSize {
    require(width > 0 && height > 0 && maximumDimension > 0)
    val scale = minOf(1f, maximumDimension.toFloat() / maxOf(width, height))
    return RidePhotoTargetSize(
        width = (width * scale).roundToInt().coerceAtLeast(1),
        height = (height * scale).roundToInt().coerceAtLeast(1),
    )
}

internal fun photoSampleSize(width: Int, height: Int, maximumDimension: Int): Int {
    require(width > 0 && height > 0 && maximumDimension > 0)
    var sample = 1
    while (maxOf(width / sample, height / sample) / 2 >= maximumDimension) sample *= 2
    return sample
}

internal fun directRidePhotoBytes(jpeg: ByteArray): ByteBuffer =
    ByteBuffer.allocateDirect(jpeg.size).apply {
        put(jpeg)
        flip()
    }
