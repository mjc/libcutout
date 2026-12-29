package lol.cutout.wear

import android.animation.ValueAnimator
import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PathMeasure
import android.graphics.Typeface
import android.graphics.LinearGradient
import android.graphics.RadialGradient
import android.graphics.Shader
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.view.View
import android.view.animation.LinearInterpolator
import com.google.android.gms.wearable.DataEvent
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.DataMap
import com.google.android.gms.wearable.DataMapItem
import com.google.android.gms.wearable.Wearable
import com.google.android.gms.wearable.DataClient

class WearRideActivity : Activity(), DataClient.OnDataChangedListener {
    private val content: RideDial by lazy(LazyThreadSafetyMode.NONE) { RideDial(this) }
    private val handler = Handler(Looper.getMainLooper())
    private val expire = Runnable { render() }
    // Clear before the display can retain the previous live frame during sleep.
    private val wakeReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == Intent.ACTION_SCREEN_OFF) {
                handler.removeCallbacks(expire)
                content.clearLivePresentation()
            } else {
                render()
            }
        }
    }
    private var resumed = false
    private val powerManager by lazy { getSystemService(PowerManager::class.java) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(content)
        if (checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) !=
            android.content.pm.PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 1104)
        }
    }

    override fun onResume() {
        super.onResume()
        registerReceiver(
            wakeReceiver,
            IntentFilter().apply {
                addAction(Intent.ACTION_SCREEN_OFF)
                addAction(Intent.ACTION_SCREEN_ON)
            },
            Context.RECEIVER_NOT_EXPORTED,
        )
        Wearable.getDataClient(this).addListener(this)
        resumed = true
        render()
    }

    override fun onPause() {
        unregisterReceiver(wakeReceiver)
        content.clearLivePresentation()
        content.stopMotion()
        Wearable.getDataClient(this).removeListener(this)
        resumed = false
        handler.removeCallbacks(expire)
        super.onPause()
    }

    override fun onDataChanged(events: DataEventBuffer) {
        events.filter {
            it.dataItem.uri.path == "/cutout/ride/v1" &&
                (it.type == DataEvent.TYPE_CHANGED || it.type == DataEvent.TYPE_DELETED)
        }.forEach {
            val frame = if (it.type == DataEvent.TYPE_CHANGED) DataMapItem.fromDataItem(it.dataItem).dataMap else DataMap()
            WearRideState.write(this, frame)
        }
        runOnUiThread(::render)
    }

    private fun render() {
        if (!resumed) return
        handler.removeCallbacks(expire)
        if (!powerManager.isInteractive) {
            content.clearLivePresentation()
            return
        }
        val ride = WearRideState.read(this)
        val remaining = ride.remainingLifetimeMs()
        val live = remaining > 0L
        content.show(ride, live)
        if (live) handler.postDelayed(expire, remaining)
    }
}

/** Horizon watch instrument matching the 210x248 watch mockup scenery and split footer. */
private class RideDial(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.DEFAULT_BOLD
        textAlign = Paint.Align.CENTER
        strokeCap = Paint.Cap.ROUND
    }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val ridgePath = Path()
    private val roadPath = Path()
    private val roadMeasure = PathMeasure()
    private val riderSegment = Path()
    private var cachedWidth = 0
    private var cachedHeight = 0
    private var skyGradient: LinearGradient? = null
    private var haloGradient: RadialGradient? = null
    private var ridgeGradient: LinearGradient? = null
    private var footerGradient: LinearGradient? = null
    private var roadGlow: BlurMaskFilter? = null
    private var animator: ValueAnimator? = null
    private var phaseSeconds = 0f

    private val canvasColor = Color.rgb(18, 16, 25)
    private val ink = Color.rgb(255, 246, 236)
    private val muted = Color.rgb(196, 188, 207)
    private val peach = Color.rgb(255, 172, 118)
    private val blue = Color.rgb(145, 217, 255)
    private val amber = Color.rgb(255, 192, 99)
    private val coral = Color.rgb(255, 119, 109)
    private val mint = Color.rgb(105, 231, 208)
    private val offlineFilter by lazy {
        ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(0.1f) })
    }
    private var status = ""
    private var speed = ""
    private var margin = ""
    private var battery = ""
    private var liveRide: WearRideState? = null

    private fun ensureShaders(width: Int, height: Int) {
        if (cachedWidth == width && cachedHeight == height) return
        cachedWidth = width
        cachedHeight = height
        val sx = width / 210f
        val sy = height / 248f
        val u = minOf(sx, sy)
        skyGradient = LinearGradient(
            0f, 0f, 0f, 177f * sy,
            SKY_COLORS, SKY_STOPS, Shader.TileMode.CLAMP,
        )
        haloGradient = RadialGradient(
            147f * sx, 144f * sy, 67f * u,
            HALO_COLORS, null, Shader.TileMode.CLAMP,
        )
        ridgeGradient = LinearGradient(
            0f, 146f * sy, 0f, 248f * sy,
            RIDGE_COLORS, RIDGE_STOPS, Shader.TileMode.CLAMP,
        )
        footerGradient = LinearGradient(
            0f, 182f * sy, 0f, 248f * sy,
            FOOTER_COLORS, null, Shader.TileMode.CLAMP,
        )
        roadGlow = BlurMaskFilter(2.6f * u, BlurMaskFilter.Blur.NORMAL)
    }

    init {
        setBackgroundColor(canvasColor)
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    fun show(ride: WearRideState, fresh: Boolean) {
        bind(ride, fresh)
        syncMotion(fresh && (ride.speedMmPerSecond?.toLong()?.let { kotlin.math.abs(it) } ?: 0L) > 0L)
        invalidate()
    }

    fun stopMotion() {
        animator?.cancel()
        animator = null
    }

    fun clearLivePresentation() {
        liveRide = null
        speed = "—"
        margin = "—"
        battery = "—"
        status = context.getString(R.string.delayed)
        contentDescription = status + ". " + context.getString(R.string.open_phone)
        stopMotion()
        invalidate()
    }

    private fun syncMotion(active: Boolean) {
        if (active && ValueAnimator.areAnimatorsEnabled()) {
            if (animator == null) {
                animator = ValueAnimator.ofFloat(0f, 40f).apply {
                    duration = 40_000L
                    repeatCount = ValueAnimator.INFINITE
                    interpolator = LinearInterpolator()
                    addUpdateListener { anim ->
                        phaseSeconds = anim.animatedValue as Float
                        invalidate()
                    }
                    start()
                }
            }
        } else {
            stopMotion()
        }
    }

    private fun bind(ride: WearRideState, fresh: Boolean) {
        liveRide = ride.takeIf { fresh }
        status = context.getString(when {
            !ride.connected -> R.string.offline
            !fresh -> R.string.delayed
            else -> R.string.live
        })
        val absent = "—"
        speed = if (fresh && ride.speedDisplayText != null) {
            ride.speedDisplayText.toDoubleOrNull()?.let { String.format("%.0f", kotlin.math.abs(it)) }
                ?: ride.speedDisplayText
        } else absent
        margin = if (fresh && ride.headroomPermille != null) "${ride.headroomPermille / 10}%" else absent
        battery = if (fresh && ride.batteryPercent != null) {
            "${if (ride.batteryEstimated) "≈" else ""}${ride.batteryPercent}%"
        } else absent
        contentDescription = if (fresh) context.getString(R.string.readings, status, "$speed ${ride.speedUnit()}", margin, battery)
            else status + ". " + context.getString(R.string.open_phone)
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        liveRide?.let {
            if (it.remainingLifetimeMs() == 0L) {
                bind(it, false)
                stopMotion()
            }
        }
        val live = liveRide != null
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val sx = w / 210f
        val sy = h / 248f
        val u = minOf(sx, sy)
        ensureShaders(width, height)

        fillPaint.color = canvasColor
        fillPaint.shader = null
        fillPaint.colorFilter = if (live) null else offlineFilter
        strokePaint.colorFilter = if (live) null else offlineFilter
        canvas.drawRect(0f, 0f, w, h, fillPaint)

        // Sunset mountain backdrop (210x248 ref coords).
        fillPaint.shader = skyGradient
        canvas.drawRect(0f, 0f, w, 177f * sy, fillPaint)
        fillPaint.shader = haloGradient
        canvas.drawCircle(147f * sx, 144f * sy, 67f * u, fillPaint)
        fillPaint.shader = null
        fillPaint.color = 0xFFFFF3BF.toInt()
        canvas.drawCircle(147f * sx, 144f * sy, 17f * u, fillPaint)

        fun drawRidge(color: Int, shader: Shader?, pts: FloatArray) {
            ridgePath.reset()
            ridgePath.moveTo(-2f * sx, pts[1] * sy)
            var index = 0
            while (index < pts.size) {
                ridgePath.lineTo(pts[index] * sx, pts[index + 1] * sy)
                index += 2
            }
            ridgePath.lineTo(212f * sx, 249f * sy)
            ridgePath.lineTo(-2f * sx, 249f * sy)
            ridgePath.close()
            fillPaint.shader = shader
            fillPaint.color = color
            canvas.drawPath(ridgePath, fillPaint)
            fillPaint.shader = null
        }

        drawRidge(
            0xFFBA5369.toInt(), null,
            RIDGE_ONE,
        )
        drawRidge(
            0xFF743B58.toInt(), null,
            RIDGE_TWO,
        )
        drawRidge(
            0xFF402442.toInt(), null,
            RIDGE_THREE,
        )
        drawRidge(
            canvasColor,
            ridgeGradient,
            RIDGE_FOUR,
        )

        roadPath.reset()
        roadPath.moveTo(58f * sx, 196f * sy)
        roadPath.cubicTo(191f * sx, 176f * sy, 141f * sx, 178f * sy, 98f * sx, 174f * sy)
        roadPath.cubicTo(82f * sx, 168f * sy, 98f * sx, 167f * sy, 115f * sx, 166f * sy)
        roadPath.cubicTo(113f * sx, 162f * sy, 120f * sx, 160f * sy, 126f * sx, 158f * sy)
        roadMeasure.setPath(roadPath, false)
        val roadLength = roadMeasure.length
        strokePaint.color = 0xFF433955.toInt()
        strokePaint.strokeWidth = 2.9f * u
        canvas.drawPath(roadPath, strokePaint)
        if (live && roadLength > 0f) {
            strokePaint.color = 0xC2FF9D66.toInt()
            strokePaint.strokeWidth = 7f * u
            strokePaint.maskFilter = roadGlow
            canvas.drawPath(roadPath, strokePaint)
            strokePaint.maskFilter = null
            strokePaint.color = 0xFFFF9D66.toInt()
            strokePaint.strokeWidth = 2.4f * u
            canvas.drawPath(roadPath, strokePaint)
            if ((liveRide?.speedMmPerSecond?.toLong()?.let { kotlin.math.abs(it) } ?: 0L) > 0L && phaseSeconds > 0f && ValueAnimator.areAnimatorsEnabled()) {
                val p = (phaseSeconds % 4f) / 4f
                val start = ((p - 0.06f) * roadLength).coerceIn(0f, roadLength)
                val end = (p * roadLength).coerceIn(0f, roadLength)
                if (end > start) {
                    riderSegment.reset()
                    roadMeasure.getSegment(start, end, riderSegment, true)
                    strokePaint.color = 0xFFFFFDF7.toInt()
                    strokePaint.strokeWidth = 2.7f * u
                    canvas.drawPath(riderSegment, strokePaint)
                }
            }
        }

        fillPaint.colorFilter = null
        strokePaint.colorFilter = null
        fillPaint.shader = footerGradient
        canvas.drawRect(0f, 182f * sy, w, h, fillPaint)
        fillPaint.shader = null

        val marginSeverity = liveRide?.marginSeverity
        val warningColor = when (marginSeverity) {
            "ALARM" -> coral
            "CAUTION" -> amber
            "HEALTHY" -> blue
            "STALE", "UNAVAILABLE", null -> muted
            else -> muted
        }
        if (liveRide?.showsWarningRing == true) {
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 3f * u
            paint.color = warningColor
            canvas.drawRoundRect(2f * sx, 2f * sy, w - 2f * sx, h - 2f * sy, 46f * u, 46f * u, paint)
        }

        paint.style = Paint.Style.FILL
        paint.setShadowLayer(2f * u, 0f, 1f * u, 0x73160D2C)
        label(canvas, status, 105f * sx, 26f * sy, 13f * u, 130f * sx, if (live) mint else amber)
        if (!live) {
            label(canvas, "—", 105f * sx, 94f * sy, 52f * u, 130f * sx, muted)
            label(canvas, context.getString(R.string.open_phone), 105f * sx, 122f * sy, 13f * u, 150f * sx, ink)
            paint.setShadowLayer(0f, 0f, 0f, 0)
            return
        }

        label(canvas, speed, 105f * sx, 96f * sy, 68f * u, 145f * sx, ink)
        label(canvas, liveRide?.speedUnit().orEmpty(), 105f * sx, 117f * sy, 15f * u, 70f * sx, ink)
        paint.setShadowLayer(0f, 0f, 0f, 0)

        paint.color = 0x38FFFFFF
        paint.strokeWidth = 1f * u
        canvas.drawLine(105f * sx, 196f * sy, 105f * sx, 230f * sy, paint)

        label(canvas, margin, 58f * sx, 213f * sy, 21f * u, 76f * sx, warningColor)
        label(canvas, context.getString(R.string.margin), 58f * sx, 230f * sy, 11f * u, 80f * sx, muted)

        label(canvas, battery, 152f * sx, 213f * sy, 21f * u, 76f * sx, mint)
        label(canvas, context.getString(R.string.battery), 152f * sx, 230f * sy, 11f * u, 80f * sx, muted)
    }

    private fun label(canvas: Canvas, text: String, x: Float, baseline: Float, size: Float, maxWidth: Float,
        color: Int, alignment: Paint.Align = Paint.Align.CENTER) {
        paint.textSize = size
        paint.color = color
        paint.textAlign = alignment
        val measured = paint.measureText(text)
        if (measured > maxWidth) paint.textSize *= maxWidth / measured
        canvas.drawText(text, x, baseline, paint)
    }

    private companion object {
        val SKY_COLORS = intArrayOf(0xFF110F27.toInt(), 0xFF49305A.toInt(), 0xFFFD885B.toInt(), 0xFFFFE2A4.toInt())
        val SKY_STOPS = floatArrayOf(0f, 0.33f, 0.67f, 1f)
        val HALO_COLORS = intArrayOf(0xD9FFE2A4.toInt(), 0x00FFE2A4)
        val RIDGE_COLORS = intArrayOf(0xFF402442.toInt(), Color.rgb(18, 16, 25), 0xFF100E18.toInt())
        val RIDGE_STOPS = floatArrayOf(0f, 0.35f, 1f)
        val FOOTER_COLORS = intArrayOf(0x00100E18, 0xFF100E18.toInt())
        val RIDGE_ONE = floatArrayOf(13f, 134f, 18f, 135f, 37f, 124f, 53f, 136f, 59f, 135f, 81f, 147f, 105f, 139f, 133f, 131f, 157f, 144f, 176f, 128f, 206f, 120f, 212f, 125f)
        val RIDGE_TWO = floatArrayOf(18f, 141f, 26f, 138f, 57f, 148f, 71f, 145f, 97f, 154f, 125f, 148f, 161f, 147f, 194f, 137f, 212f, 143f)
        val RIDGE_THREE = floatArrayOf(25f, 151f, 51f, 150f, 73f, 157f, 98f, 160f, 139f, 155f, 157f, 155f, 193f, 145f, 213f, 138f)
        val RIDGE_FOUR = floatArrayOf(42f, 153f, 65f, 160f, 138f, 161f, 174f, 161f, 212f, 146f)
    }
}
