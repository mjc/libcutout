package lol.cutout

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.media.Image
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import android.media.MediaExtractor
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.core.content.FileProvider
import uniffi.cutout_mobile_ffi.MobileRideDetailCursorDto
import uniffi.cutout_mobile_ffi.MobileShareRouteCursorIndex
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineHandle
import uniffi.cutout_mobile_ffi.MobileShareRoutePointDto
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import java.io.File
import java.util.UUID
import java.util.concurrent.atomic.AtomicBoolean

internal data class RideVideoGauges(
    val speed: Boolean,
    val headroom: Boolean,
    val battery: Boolean,
    val route: Boolean,
) {
    val hasTelemetry: Boolean get() = speed || headroom || battery
}

internal data class RideVideoRouteSample(
    val latitude: Double?,
    val longitude: Double?,
    val connectedToPrevious: Boolean,
)

internal fun rideVideoRouteSegments(samples: List<RideVideoRouteSample>): List<List<Pair<Double, Double>>> {
    val segments = mutableListOf<MutableList<Pair<Double, Double>>>()
    var previousAvailable = false
    samples.forEachIndexed { index, sample ->
        val point = sample.latitude?.let { lat -> sample.longitude?.let { lon -> lat to lon } }
        if (point == null) {
            previousAvailable = false
            return@forEachIndexed
        }
        val beginsSegment = index == 0 || !previousAvailable || !sample.connectedToPrevious || segments.isEmpty()
        val current = if (beginsSegment) mutableListOf<Pair<Double, Double>>().also(segments::add) else segments.last()
        current.add(point)
        previousAvailable = true
    }
    return segments.filter { it.size > 1 }
}

internal fun rideVideoShareRouteSegments(points: List<MobileShareRoutePointDto>): List<List<Pair<Double, Double>>> =
    rideVideoRouteSegments(points.map { RideVideoRouteSample(it.latitudeDegrees, it.longitudeDegrees, it.connectedToPrevious) })

internal fun rideVideoBoundedPresentationTimes(timesUs: List<Long>, maximum: Int): List<Long> {
    require(maximum > 0)
    // MediaExtractor can return B-frames in decode order. Align and write in display order.
    val ordered = timesUs.distinct().sorted()
    if (ordered.isEmpty()) return emptyList()
    if (maximum == 1) return listOf(ordered.first())
    if (ordered.size <= maximum) return ordered
    val lastIndex = ordered.lastIndex
    return (0 until maximum).map { index -> ordered[index * lastIndex / (maximum - 1)] }
}

internal fun rideVideoRelativePresentationUs(firstFrameUs: Long, frameUs: Long): Long =
    (frameUs - firstFrameUs).coerceAtLeast(0L)

/** Renders video-only telemetry from Rust-projected ride samples using Android's AVC encoder. */
internal class RideVideoExport(private val context: Context) {
    private data class SourceFrameSize(val width: Int, val height: Int)
    private val main = Handler(Looper.getMainLooper())

    fun generate(
        handle: MobileRideDetailTimelineHandle,
        timeline: MobileRideDetailTimelineDto,
        gauges: RideVideoGauges,
        canceled: AtomicBoolean,
        onProgress: (Int) -> Unit,
        sharedRoute: List<MobileShareRoutePointDto> = emptyList(),
        useMetricUnits: Boolean = false,
        onComplete: (File?) -> Unit,
    ) {
        Thread({
            val output = File(context.cacheDir, "ride-exports/${UUID.randomUUID()}.mp4")
            try {
                output.parentFile?.mkdirs()
                encode(
                    handle, timeline, gauges, canceled, output,
                    progress = { percent -> main.post { onProgress(percent) } },
                    sharedRoute = sharedRoute,
                    useMetricUnits = useMetricUnits,
                )
                if (canceled.get()) {
                    output.delete()
                    main.post { onComplete(null) }
                } else {
                    main.post { onComplete(output) }
                }
            } catch (_: Exception) {
                output.delete()
                main.post { onComplete(null) }
            }
        }, "ride-video-export").start()
    }

    fun preview(uri: Uri, presentationUs: Long): Bitmap? {
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(context, uri)
            decodedFrame(retriever, presentationUs)
        } finally {
            retriever.release()
        }
    }

    fun durationMs(uri: Uri): Long {
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(context, uri)
            retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()
                ?: error("Selected clip duration is unavailable")
        } finally {
            retriever.release()
        }
    }

    fun previewAligned(
        uri: Uri,
        positionPermille: Int,
        offsetMs: Long,
        handle: MobileRideDetailTimelineHandle,
        gauges: RideVideoGauges,
        sharedRoute: List<MobileShareRoutePointDto> = emptyList(),
        useMetricUnits: Boolean = false,
    ): Bitmap? {
        val times = videoPresentationTimes(uri)
        if (times.isEmpty()) return null
        val timestampUs = times[(times.lastIndex * positionPermille.coerceIn(0, 1000)) / 1000]
        val source = preview(uri, timestampUs) ?: return null
        val result = Bitmap.createBitmap(WIDTH, HEIGHT, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(result)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG)
            drawSourceFrame(canvas, paint, source)
            val cursor = handle.videoFrame(rideVideoRelativePresentationUs(times.first(), timestampUs).toULong(), offsetMs)
            if (cursor != null) {
                (if (gauges.route) MobileShareRouteCursorIndex(sharedRoute) else null).use { cursorIndex ->
                    drawFrame(
                        canvas,
                        paint,
                        cursor,
                        rideVideoShareRouteSegments(sharedRoute),
                        cursorIndex,
                        gauges,
                        sourceBackground = true,
                        useMetricUnits = useMetricUnits,
                    )
                }
            } else {
                drawTelemetryGap(canvas, paint)
            }
            return result
        } catch (failure: Exception) {
            result.recycle()
            throw failure
        } finally {
            source.recycle()
        }
    }

    fun generateImported(
        uri: Uri,
        offsetMs: Long,
        handle: MobileRideDetailTimelineHandle,
        timeline: MobileRideDetailTimelineDto,
        gauges: RideVideoGauges,
        canceled: AtomicBoolean,
        onProgress: (Int) -> Unit,
        sharedRoute: List<MobileShareRoutePointDto> = emptyList(),
        useMetricUnits: Boolean = false,
        onComplete: (File?) -> Unit,
    ) {
        Thread({
            val output = File(context.cacheDir, "ride-exports/${UUID.randomUUID()}.mp4")
            try {
                output.parentFile?.mkdirs()
                encodeImported(
                    uri,
                    offsetMs,
                    handle,
                    timeline,
                    gauges,
                    canceled,
                    output,
                    sharedRoute,
                    useMetricUnits = useMetricUnits,
                ) { percent ->
                    main.post { onProgress(percent) }
                }
                if (canceled.get()) {
                    output.delete()
                    main.post { onComplete(null) }
                } else {
                    main.post { onComplete(output) }
                }
            } catch (_: Exception) {
                output.delete()
                main.post { onComplete(null) }
            }
        }, "ride-video-derivative").apply { isDaemon = true }.start()
    }

    private fun encodeImported(
        uri: Uri,
        offsetMs: Long,
        handle: MobileRideDetailTimelineHandle,
        timeline: MobileRideDetailTimelineDto,
        gauges: RideVideoGauges,
        canceled: AtomicBoolean,
        output: File,
        sharedRoute: List<MobileShareRoutePointDto>,
        useMetricUnits: Boolean = false,
        progress: (Int) -> Unit,
    ) {
        val frameTimes = videoPresentationTimes(uri)
        check(frameTimes.isNotEmpty()) { "Selected clip contains no video frames" }
        val firstFrameUs = frameTimes.first()
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(context, uri)
            val sourceSize = sourceFrameSize(retriever)
            val presentationTimes = frameTimes.map { rideVideoRelativePresentationUs(firstFrameUs, it) }
            val routeSegments = rideVideoShareRouteSegments(sharedRoute)
            encode(
                handle,
                timeline,
                gauges,
                canceled,
                output,
                progress,
                presentationTimes,
                sharedRoute,
                useMetricUnits = useMetricUnits,
            ) { index, canvas, paint, cursorIndex ->
                val frameUs = frameTimes[index]
                val source = checkNotNull(decodedFrame(retriever, frameUs, sourceSize)) {
                    "Could not decode selected video frame"
                }
                try {
                    drawSourceFrame(canvas, paint, source)
                } finally {
                    source.recycle()
                }
                val relativeUs = presentationTimes[index]
                val cursor = handle.videoFrame(relativeUs.toULong(), offsetMs)
                if (cursor != null) {
                    drawFrame(
                        canvas,
                        paint,
                        cursor,
                        routeSegments,
                        cursorIndex,
                        gauges,
                        sourceBackground = true,
                        useMetricUnits = useMetricUnits,
                    )
                } else {
                    drawTelemetryGap(canvas, paint)
                }
            }
        } finally {
            retriever.release()
        }
    }

    private fun videoPresentationTimes(uri: Uri): List<Long> {
        val extractor = MediaExtractor()
        val times = mutableListOf<Long>()
        try {
            val descriptor = context.contentResolver.openFileDescriptor(uri, "r")
                ?: error("Selected video is unavailable")
            descriptor.use { extractor.setDataSource(it.fileDescriptor) }
            val track = (0 until extractor.trackCount).firstOrNull { index ->
                extractor.getTrackFormat(index).getString(MediaFormat.KEY_MIME)?.startsWith("video/") == true
            } ?: error("Selected clip has no video track")
            extractor.selectTrack(track)
            while (times.size < MAX_EXTRACTED_TIMESTAMPS) {
                val time = extractor.sampleTime
                if (time < 0) break
                times += time
                if (!extractor.advance()) break
            }
            check(times.size < MAX_EXTRACTED_TIMESTAMPS || extractor.sampleTime < 0) {
                "Selected video exceeds the frame timestamp scan limit"
            }
            return rideVideoBoundedPresentationTimes(times, MAX_FRAME_COUNT)
        } finally {
            extractor.release()
        }
    }

    private fun decodedFrame(
        retriever: MediaMetadataRetriever,
        presentationUs: Long,
        sourceSize: SourceFrameSize = sourceFrameSize(retriever),
    ): Bitmap? {
        val scale = minOf(1f, MAX_SOURCE_DIMENSION.toFloat() / maxOf(sourceSize.width, sourceSize.height))
        val width = (sourceSize.width * scale).toInt().coerceAtLeast(1)
        val height = (sourceSize.height * scale).toInt().coerceAtLeast(1)
        return retriever.getScaledFrameAtTime(
            presentationUs, MediaMetadataRetriever.OPTION_CLOSEST, width, height,
        )
    }

    private fun sourceFrameSize(retriever: MediaMetadataRetriever): SourceFrameSize {
        val width = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull()
            ?: error("Selected video width is unavailable")
        val height = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull()
            ?: error("Selected video height is unavailable")
        require(width > 0 && height > 0) { "Selected video dimensions are invalid" }
        val rotation = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
        return if (kotlin.math.abs(rotation % 180) == 90) {
            SourceFrameSize(height, width)
        } else {
            SourceFrameSize(width, height)
        }
    }

    private fun encode(
        handle: MobileRideDetailTimelineHandle,
        timeline: MobileRideDetailTimelineDto,
        gauges: RideVideoGauges,
        canceled: AtomicBoolean,
        output: File,
        progress: (Int) -> Unit,
        presentationTimes: List<Long>? = null,
        sharedRoute: List<MobileShareRoutePointDto> = emptyList(),
        useMetricUnits: Boolean = false,
        customDraw: ((Int, Canvas, Paint, MobileShareRouteCursorIndex?) -> Unit)? = null,
    ) {
        val frameCount = presentationTimes?.size ?: handle.videoFrameCount().toInt()
        check(frameCount in 1..MAX_FRAME_COUNT) { "Ride has no exportable video frames" }
        val codec = MediaCodec.createEncoderByType(MIME)
        var muxer: MediaMuxer? = null
        var muxerStarted = false
        var encodedFrames = 0
        var bitmap: Bitmap? = null
        var retainedCursorIndex: MobileShareRouteCursorIndex? = null
        try {
            retainedCursorIndex = if (gauges.route) MobileShareRouteCursorIndex(sharedRoute) else null
            val format = MediaFormat.createVideoFormat(MIME, WIDTH, HEIGHT).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
                setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT601_NTSC)
                setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                setInteger(MediaFormat.KEY_BIT_RATE, BIT_RATE)
                setInteger(MediaFormat.KEY_FRAME_RATE, FPS)
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2)
            }
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            codec.start()
            muxer = MediaMuxer(output.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            val info = MediaCodec.BufferInfo()
            var track = -1

            fun drain(end: Boolean): Boolean {
                var eos = false
                var idlePolls = 0
                while (true) {
                    val index = codec.dequeueOutputBuffer(info, if (end) 10_000 else 0)
                    when {
                        index == MediaCodec.INFO_TRY_AGAIN_LATER -> {
                            if (!end || ++idlePolls >= MAX_EOS_POLLS) return eos
                            check(!canceled.get()) { "Export canceled" }
                        }
                        index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                            check(track < 0) { "Encoder changed format more than once" }
                            track = muxer.addTrack(codec.outputFormat)
                            muxer.start()
                            muxerStarted = true
                        }
                        index >= 0 -> {
                            val buffer = codec.getOutputBuffer(index)
                            if (buffer != null && info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                                check(muxerStarted) { "Encoder emitted a frame before its format" }
                                buffer.position(info.offset)
                                buffer.limit(info.offset + info.size)
                                muxer.writeSampleData(track, buffer, info)
                                encodedFrames += 1
                            }
                            val finished = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                            codec.releaseOutputBuffer(index, false)
                            if (finished) {
                                eos = true
                                return true
                            }
                        }
                    }
                }
            }

            fun nextInputBuffer(): Int {
                repeat(INPUT_RETRY_COUNT) {
                    check(!canceled.get()) { "Export canceled" }
                    val index = codec.dequeueInputBuffer(INPUT_TIMEOUT_US)
                    if (index >= 0) return index
                    drain(false)
                }
                error("Video encoder input buffer timed out")
            }

            bitmap = Bitmap.createBitmap(WIDTH, HEIGHT, Bitmap.Config.ARGB_8888)
            val pixels = IntArray(WIDTH * HEIGHT)
            val canvas = Canvas(bitmap)
            val canvasPaint = Paint(Paint.ANTI_ALIAS_FLAG)
            val routeSegments = if (gauges.route) rideVideoShareRouteSegments(sharedRoute) else {
                emptyList()
            }
            for (frame in 0 until frameCount) {
                check(!canceled.get()) { "Export canceled" }
                if (customDraw == null) {
                    val presentationUs = checkNotNull(handle.videoFrameTimeUs(frame.toUInt()))
                    val cursor = checkNotNull(handle.videoFrame(presentationUs, 0))
                    drawFrame(
                        canvas, canvasPaint, cursor, routeSegments, retainedCursorIndex, gauges,
                        useMetricUnits = useMetricUnits,
                    )
                } else {
                    customDraw(frame, canvas, canvasPaint, retainedCursorIndex)
                }
                val inputIndex = nextInputBuffer()
                // Capture capacity before getInputImage; AOSP MediaImage slices lose U/V offsets from the backing buffer.
                val inputBufferCapacity = codec.getInputBuffer(inputIndex)?.capacity()
                val image = checkNotNull(codec.getInputImage(inputIndex)) { "Video encoder image buffer unavailable" }
                try {
                    bitmap.getPixels(pixels, 0, WIDTH, 0, 0, WIDTH, HEIGHT)
                    val planes = image.planes
                    writeRideVideoPixels(
                        pixels, WIDTH, HEIGHT, planes[0].layout(), planes[1].layout(), planes[2].layout(),
                    )
                } finally {
                    image.close()
                }
                val timeUs = presentationTimes?.get(frame) ?: (frame.toLong() * 1_000_000L / FPS)
                codec.queueInputBuffer(inputIndex, 0, inputBufferCapacity ?: (WIDTH * HEIGHT * 3 / 2), timeUs, 0)
                drain(false)
                progress(((frame + 1) * 100 / frameCount).coerceIn(0, 100))
            }
            val endIndex = nextInputBuffer()
            val endUs = if (presentationTimes != null && frameCount > 1) {
                presentationTimes.last() + (presentationTimes.last() - presentationTimes[frameCount - 2])
            } else {
                frameCount.toLong() * 1_000_000L / FPS
            }
            codec.queueInputBuffer(endIndex, 0, 0, endUs, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
            check(drain(true)) { "Video encoder did not finish" }
            check(encodedFrames > 0) { "Encoder produced no video frames" }
        } finally {
            try {
                if (muxerStarted && encodedFrames > 0) {
                    try { muxer?.stop() } catch (_: IllegalStateException) { }
                }
            } finally {
                try {
                    muxer?.release()
                } finally {
                    try {
                        try { codec.stop() } catch (_: IllegalStateException) { }
                        codec.release()
                    } finally {
                        retainedCursorIndex?.close()
                        bitmap?.recycle()
                    }
                }
            }
        }
    }

    private fun drawFrame(
        canvas: Canvas,
        paint: Paint,
        cursor: MobileRideDetailCursorDto,
        route: List<List<Pair<Double, Double>>>,
        cursorIndex: MobileShareRouteCursorIndex?,
        gauges: RideVideoGauges,
        sourceBackground: Boolean = false,
        useMetricUnits: Boolean = false,
    ) {
        if (!sourceBackground) canvas.drawColor(0xFF101820.toInt())
        paint.color = 0xFFFFD166.toInt()
        paint.textSize = 38f
        canvas.drawText(RideMetricFormatting.duration(cursor.cursorElapsedMs), 54f, 88f, paint)
        var y = 236f
        val values = buildList {
            if (gauges.speed) {
                val speed = cursor.speedMmPerS?.let {
                    "${RideMetricFormatting.rideSpeed(kotlin.math.abs(it.toLong()), useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)}"
                }
                add(context.getString(R.string.ride_video_frame_speed).uppercase() to (speed ?: "—"))
            }
            if (gauges.headroom) {
                val headroom = cursor.headroomPermille?.let { "${ridePermillePercentLabel(it.toLong()).text}%" }
                add(context.getString(R.string.ride_video_frame_headroom).uppercase() to (headroom ?: "—"))
            }
            if (gauges.battery) {
                val battery = cursor.batteryPercent?.let { "${it.toInt()}%" }
                add(context.getString(R.string.ride_video_frame_battery).uppercase() to (battery ?: "—"))
            }
        }
        values.forEach { (label, value) ->
            paint.color = 0xFF172734.toInt()
            canvas.drawRoundRect(RectF(42f, y, 678f, y + 230f), 28f, 28f, paint)
            paint.color = 0xFFB9C8D5.toInt()
            paint.textSize = 30f
            canvas.drawText(label, 82f, y + 72f, paint)
            paint.color = 0xFFFFFFFF.toInt()
            paint.textSize = 68f
            canvas.drawText(value, 82f, y + 164f, paint)
            y += 260f
        }
        val routeBottom = if (gauges.route) {
            (y + ROUTE_MARKER_RADIUS + ROUTE_SIZE)
                .coerceAtMost(HEIGHT - ROUTE_BOTTOM_MARGIN - ROUTE_MARKER_RADIUS)
                .also { drawRoute(canvas, paint, route, cursor, cursorIndex, it) }
        } else {
            null
        }
        if (cursor.inGap) {
            paint.color = 0xFFFFD166.toInt()
            paint.textSize = 28f
            val gapY = if (routeBottom != null) {
                maxOf(GAP_LABEL_DEFAULT_Y, routeBottom + GAP_LABEL_ROUTE_CLEARANCE)
                    .coerceAtMost(HEIGHT - GAP_LABEL_BOTTOM_MARGIN)
            } else {
                GAP_LABEL_DEFAULT_Y
            }
            canvas.drawText(context.getString(R.string.ride_video_gap).uppercase(), 54f, gapY, paint)
        }
    }

    private fun drawSourceFrame(canvas: Canvas, paint: Paint, source: Bitmap) {
        canvas.drawColor(0xFF101820.toInt())
        val scale = maxOf(WIDTH.toFloat() / source.width, HEIGHT.toFloat() / source.height)
        val width = source.width * scale
        val height = source.height * scale
        val left = (WIDTH - width) / 2f
        val top = (HEIGHT - height) / 2f
        canvas.drawBitmap(source, null, RectF(left, top, left + width, top + height), paint)
        paint.color = 0x44101820
        canvas.drawRect(0f, 0f, WIDTH.toFloat(), HEIGHT.toFloat(), paint)
        paint.color = 0xFFFFFFFF.toInt()
    }

    private fun drawTelemetryGap(canvas: Canvas, paint: Paint) {
        paint.color = 0xDD101820.toInt()
        canvas.drawRoundRect(RectF(42f, HEIGHT - 160f, WIDTH - 42f, HEIGHT - 76f), 20f, 20f, paint)
        paint.color = 0xFFFFD166.toInt()
        paint.textSize = 28f
        canvas.drawText(context.getString(R.string.ride_video_gap).uppercase(), 64f, HEIGHT - 106f, paint)
    }

    private fun drawRoute(
        canvas: Canvas,
        paint: Paint,
        routeSegments: List<List<Pair<Double, Double>>>,
        cursor: MobileRideDetailCursorDto,
        cursorIndex: MobileShareRouteCursorIndex?,
        routeBottom: Float,
    ) {
        val routePoints = routeSegments.flatten()
        if (routePoints.size < 2) return
        val minLat = routePoints.minOf { it.first }
        val maxLat = routePoints.maxOf { it.first }
        val minLon = routePoints.minOf { it.second }
        val maxLon = routePoints.maxOf { it.second }
        val span = maxOf(maxLat - minLat, maxLon - minLon).coerceAtLeast(0.0000001)
        val path = Path()
        routeSegments.forEach { segment ->
            segment.forEachIndexed { index, point ->
                val x = ROUTE_LEFT + ((point.second - minLon) / span * ROUTE_SIZE).toFloat()
                val y = routeBottom - ((point.first - minLat) / span * ROUTE_SIZE).toFloat()
                if (index == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
        }
        paint.color = 0xFF42D6B5.toInt()
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 8f
        canvas.drawPath(path, paint)
        paint.style = Paint.Style.FILL
        if (cursorIndex?.containsCursor(cursor.latitudeE7, cursor.longitudeE7, cursor.inGap) != true) return
        val latitude = cursor.latitudeE7 ?: return
        val longitude = cursor.longitudeE7 ?: return
        val point = latitude.toDouble() / 10_000_000.0 to longitude.toDouble() / 10_000_000.0
        val x = ROUTE_LEFT + ((point.second - minLon) / span * ROUTE_SIZE).toFloat()
        val y = routeBottom - ((point.first - minLat) / span * ROUTE_SIZE).toFloat()
        paint.color = 0xFFFFD166.toInt()
        canvas.drawCircle(x, y, ROUTE_MARKER_RADIUS, paint)
    }

    private fun Image.Plane.layout() = RideVideoPlane(buffer, rowStride, pixelStride)

    fun share(file: File) {
        val uri: Uri = FileProvider.getUriForFile(context, "${context.packageName}.exports", file)
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "video/mp4"
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        context.startActivity(Intent.createChooser(send, context.getString(R.string.ride_video_share)))
    }

    companion object {
        private const val MIME = "video/avc"
        private const val WIDTH = 720
        private const val HEIGHT = 1280
        private const val FPS = 15
        private const val BIT_RATE = 2_500_000
        private const val INPUT_TIMEOUT_US = 10_000L
        private const val INPUT_RETRY_COUNT = 100
        private const val MAX_EOS_POLLS = 300
        private const val MAX_FRAME_COUNT = 450
        private const val MAX_EXTRACTED_TIMESTAMPS = 36_000
        private const val MAX_SOURCE_DIMENSION = 1_920
        private const val ROUTE_LEFT = 460f
        private const val ROUTE_SIZE = 150f
        private const val ROUTE_MARKER_RADIUS = 13f
        private const val ROUTE_BOTTOM_MARGIN = 48f
        private const val GAP_LABEL_DEFAULT_Y = 1180f
        private const val GAP_LABEL_ROUTE_CLEARANCE = 60f
        private const val GAP_LABEL_BOTTOM_MARGIN = 32f
    }
}
