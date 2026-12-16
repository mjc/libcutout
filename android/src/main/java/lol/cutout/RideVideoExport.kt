package lol.cutout

import android.content.Context
import android.content.Intent
import android.graphics.Canvas
import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.media.Image
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.core.content.FileProvider
import uniffi.cutout_mobile_ffi.MobileRideDetailCursorDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineHandle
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

/** Renders video-only telemetry from Rust-projected ride samples using Android's AVC encoder. */
internal class RideVideoExport(private val context: Context) {
    private val main = Handler(Looper.getMainLooper())

    fun generate(
        handle: MobileRideDetailTimelineHandle,
        timeline: MobileRideDetailTimelineDto,
        gauges: RideVideoGauges,
        canceled: AtomicBoolean,
        onProgress: (Int) -> Unit,
        onComplete: (File?) -> Unit,
    ) {
        Thread({
            val output = File(context.cacheDir, "ride-exports/${UUID.randomUUID()}.mp4")
            try {
                output.parentFile?.mkdirs()
                encode(handle, timeline, gauges, canceled, output) { percent -> main.post { onProgress(percent) } }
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

    private fun encode(
        handle: MobileRideDetailTimelineHandle,
        timeline: MobileRideDetailTimelineDto,
        gauges: RideVideoGauges,
        canceled: AtomicBoolean,
        output: File,
        progress: (Int) -> Unit,
    ) {
        val frameCount = handle.videoFrameCount().toInt()
        check(frameCount in 1..MAX_FRAME_COUNT) { "Ride has no exportable video frames" }
        val codec = MediaCodec.createEncoderByType(MIME)
        var muxer: MediaMuxer? = null
        var muxerStarted = false
        var bitmap: Bitmap? = null
        try {
            val format = MediaFormat.createVideoFormat(MIME, WIDTH, HEIGHT).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
                setInteger(MediaFormat.KEY_BIT_RATE, BIT_RATE)
                setInteger(MediaFormat.KEY_FRAME_RATE, FPS)
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2)
            }
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            codec.start()
            muxer = MediaMuxer(output.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            val info = MediaCodec.BufferInfo()
            var track = -1
            var encodedFrames = 0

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
            val canvas = Canvas(bitmap)
            val canvasPaint = Paint(Paint.ANTI_ALIAS_FLAG)
            val routeSegments = rideVideoRouteSegments(timeline.points.mapIndexed { index, point ->
                RideVideoRouteSample(
                    point.latitudeE7?.toDouble(), point.longitudeE7?.toDouble(),
                    index == 0 || point.connectedToPrevious,
                )
            })
            for (frame in 0 until frameCount) {
                check(!canceled.get()) { "Export canceled" }
                val presentationUs = handle.videoFrameTimeUs(frame.toUInt()) ?: continue
                val cursor = handle.videoFrame(presentationUs, 0) ?: continue
                drawFrame(canvas, canvasPaint, cursor, routeSegments, gauges)
                val inputIndex = nextInputBuffer()
                val image = checkNotNull(codec.getInputImage(inputIndex)) { "Video encoder image buffer unavailable" }
                try {
                    bitmapToYuv420(bitmap, image)
                } finally {
                    image.close()
                }
                codec.queueInputBuffer(inputIndex, 0, 0, frame.toLong() * 1_000_000L / FPS, 0)
                drain(false)
                progress(((frame + 1) * 100 / frameCount).coerceIn(0, 100))
            }
            val endIndex = nextInputBuffer()
            codec.queueInputBuffer(endIndex, 0, 0, frameCount.toLong() * 1_000_000L / FPS, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
            check(drain(true)) { "Video encoder did not finish" }
            check(encodedFrames > 0) { "Encoder produced no video frames" }
        } finally {
            try {
                if (muxerStarted) muxer?.stop()
            } finally {
                try {
                    muxer?.release()
                } finally {
                    try {
                        try { codec.stop() } catch (_: IllegalStateException) { }
                        codec.release()
                    } finally {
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
        gauges: RideVideoGauges,
    ) {
        canvas.drawColor(0xFF101820.toInt())
        paint.color = 0xFFFFD166.toInt()
        paint.textSize = 38f
        canvas.drawText(RideMetricFormatting.duration(cursor.cursorElapsedMs), 54f, 88f, paint)
        var y = 236f
        val values = buildList {
            if (gauges.speed) add(context.getString(R.string.ride_video_frame_speed).uppercase() to (cursor.speedMmPerS?.let { "${RideMetricFormatting.speed(kotlin.math.abs(it.toLong()))} ${RideMetricFormatting.speedUnit(context)}" } ?: "—"))
            if (gauges.headroom) add(context.getString(R.string.ride_video_frame_headroom).uppercase() to (cursor.headroomPermille?.let { "${it / 10}%" } ?: "—"))
            if (gauges.battery) add(context.getString(R.string.ride_video_frame_battery).uppercase() to (cursor.batteryPercent?.let { "${it.toInt()}%" } ?: "—"))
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
        if (gauges.route) drawRoute(canvas, paint, route, cursor)
        if (cursor.inGap) {
            paint.color = 0xFFFFD166.toInt()
            paint.textSize = 28f
            canvas.drawText(context.getString(R.string.ride_video_gap).uppercase(), 54f, 1180f, paint)
        }
    }

    private fun drawRoute(
        canvas: Canvas,
        paint: Paint,
        routeSegments: List<List<Pair<Double, Double>>>,
        cursor: MobileRideDetailCursorDto,
    ) {
        val routePoints = routeSegments.flatten()
        if (routePoints.size < 2) return
        val minLat = routePoints.minOf { it.first }
        val maxLat = routePoints.maxOf { it.first }
        val minLon = routePoints.minOf { it.second }
        val maxLon = routePoints.maxOf { it.second }
        val span = maxOf(maxLat - minLat, maxLon - minLon).coerceAtLeast(1.0)
        val path = Path()
        routeSegments.forEach { segment ->
            segment.forEachIndexed { index, point ->
                val x = 460f + ((point.second - minLon) / span * 150f).toFloat()
                val y = 1070f - ((point.first - minLat) / span * 150f).toFloat()
                if (index == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
        }
        paint.color = 0xFF42D6B5.toInt()
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 8f
        canvas.drawPath(path, paint)
        paint.style = Paint.Style.FILL
        val current = cursor.latitudeE7?.let { lat -> cursor.longitudeE7?.let { lon -> lat.toDouble() to lon.toDouble() } }
        current?.let { point ->
            val x = 460f + ((point.second - minLon) / span * 150f).toFloat()
            val y = 1070f - ((point.first - minLat) / span * 150f).toFloat()
            paint.color = 0xFFFFD166.toInt()
            canvas.drawCircle(x, y, 13f, paint)
        }
    }

    private fun bitmapToYuv420(bitmap: Bitmap, image: Image) {
        val argb = IntArray(WIDTH * HEIGHT)
        bitmap.getPixels(argb, 0, WIDTH, 0, 0, WIDTH, HEIGHT)
        val planes = image.planes
        val yPlane = planes[0]
        val uPlane = planes[1]
        val vPlane = planes[2]
        for (row in 0 until HEIGHT) {
            for (column in 0 until WIDTH) {
                val color = argb[row * WIDTH + column]
                val red = color shr 16 and 0xFF
                val green = color shr 8 and 0xFF
                val blue = color and 0xFF
                putPlane(yPlane, row, column, ((66 * red + 129 * green + 25 * blue + 128) shr 8) + 16)
                if (row % 2 == 0 && column % 2 == 0) {
                    putPlane(uPlane, row / 2, column / 2, ((-38 * red - 74 * green + 112 * blue + 128) shr 8) + 128)
                    putPlane(vPlane, row / 2, column / 2, ((112 * red - 94 * green - 18 * blue + 128) shr 8) + 128)
                }
            }
        }
    }

    private fun putPlane(plane: Image.Plane, row: Int, column: Int, value: Int) {
        val buffer = plane.buffer
        val index = row * plane.rowStride + column * plane.pixelStride
        if (index < buffer.limit()) buffer.put(index, value.coerceIn(0, 255).toByte())
    }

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
    }
}
