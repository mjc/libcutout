package lol.cutout.wear

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.LinearGradient
import android.graphics.Shader
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.view.View
import com.google.android.gms.wearable.DataEvent
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.DataMapItem
import com.google.android.gms.wearable.Wearable
import com.google.android.gms.wearable.DataClient

class WearRideActivity : Activity(), DataClient.OnDataChangedListener {
    private lateinit var content: RideDial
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
        content = RideDial(this)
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
        Wearable.getDataClient(this).removeListener(this)
        resumed = false
        handler.removeCallbacks(expire)
        super.onPause()
    }

    override fun onDataChanged(events: DataEventBuffer) {
        events.filter { it.type == DataEvent.TYPE_CHANGED && it.dataItem.uri.path == "/cutout/ride/v1" }
            .forEach { WearRideState.write(this, DataMapItem.fromDataItem(it.dataItem).dataMap) }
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

/** A single accessible instrument, sized to the inscribed circle on round and square watches. */
private class RideDial(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.DEFAULT_BOLD
        textAlign = Paint.Align.CENTER
        strokeCap = Paint.Cap.ROUND
    }
    private val canvasColor = Color.rgb(18, 16, 25)
    private val ink = Color.rgb(255, 246, 236)
    private val muted = Color.rgb(196, 188, 207)
    private val peach = Color.rgb(255, 172, 118)
    private val blue = Color.rgb(145, 217, 255)
    private val amber = Color.rgb(255, 192, 99)
    private val coral = Color.rgb(255, 119, 109)
    private val mint = Color.rgb(105, 231, 208)
    private val track = Color.rgb(36, 29, 45)
    private var status = ""
    private var speed = ""
    private var margin = ""
    private var battery = ""
    private var fraction = 0f
    private var liveRide: WearRideState? = null

    init {
        setBackgroundColor(canvasColor)
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    fun show(ride: WearRideState, fresh: Boolean) {
        bind(ride, fresh)
        invalidate()
    }

    fun clearLivePresentation() {
        liveRide = null
        speed = "—"
        margin = "—"
        battery = "—"
        fraction = 0f
        status = context.getString(R.string.delayed)
        contentDescription = status + ". " + context.getString(R.string.open_phone)
        invalidate()
    }

    private fun bind(ride: WearRideState, fresh: Boolean) {
        liveRide = ride.takeIf { fresh }
        status = context.getString(when {
            !ride.connected -> R.string.offline
            !fresh -> R.string.delayed
            else -> R.string.live
        })
        val absent = "—"
        speed = if (fresh && ride.speedMmPerSecond != null) ride.speedText() else absent
        fraction = if (fresh) kotlin.math.abs((ride.speedMph ?: 0.0).toFloat() / 40f).coerceAtMost(1f) else 0f
        margin = if (fresh && ride.headroomPermille != null) "${ride.headroomPermille / 10}%" else absent
        battery = if (fresh && ride.batteryPercent != null) "${ride.batteryPercent}%" else absent
        contentDescription = if (fresh) context.getString(R.string.readings, status, "$speed mph", margin, battery)
            else status + ". " + context.getString(R.string.open_phone)
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        // The first frame after wake can precede the screen-on broadcast.
        liveRide?.let { if (it.remainingLifetimeMs() == 0L) bind(it, false) }
        val live = liveRide != null
        val side = minOf(width, height).toFloat()
        if (side <= 0f) return
        canvas.translate(width / 2f, height / 2f)
        canvas.scale(side / 200f, side / 200f)
        val headroomPercent = liveRide?.headroomPermille?.div(10f)?.coerceIn(0f, 100f)
        val warningColor = when {
            headroomPercent == null -> muted
            headroomPercent < 10f -> coral
            headroomPercent < 25f -> amber
            else -> blue
        }
        if (headroomPercent != null && headroomPercent < 15f) {
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 2f
            paint.color = warningColor
            canvas.drawCircle(0f, 0f, 96f, paint)
        }
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 7f
        paint.color = if (live) Color.rgb(70, 48, 41) else track
        canvas.drawArc(-89f, -89f, 89f, 89f, 146f, 248f, false, paint)
        if (fraction > 0f) {
            paint.color = peach
            canvas.drawArc(-89f, -89f, 89f, 89f, 146f, 248f * fraction, false, paint)
        }
        paint.style = Paint.Style.FILL
        label(canvas, status, 0f, -74f, 11f, 130f, if (live) mint else amber)
        if (!live) {
            label(canvas, speed, 0f, -4f, 46f, 130f, muted)
            label(canvas, context.getString(R.string.open_phone), 0f, 24f, 12f, 139f, ink)
            return
        }
        label(canvas, speed, 0f, -3f, 55f, 142f, ink)
        label(canvas, "mph", 0f, 13f, 12f, 60f, peach)
        label(canvas, margin, 0f, 37f, 15f, 60f, warningColor)
        label(canvas, context.getString(R.string.margin), 0f, 48f, 9f, 100f, muted)
        val barLeft = -72f
        val barRight = 72f
        val barTop = 55f
        val barBottom = 62f
        paint.style = Paint.Style.FILL
        paint.color = track
        canvas.drawRoundRect(barLeft, barTop, barRight, barBottom, 4f, 4f, paint)
        if (headroomPercent != null) {
            paint.shader = LinearGradient(barLeft, 0f, barRight, 0f,
                intArrayOf(coral, amber, peach), floatArrayOf(0f, 0.25f, 1f), Shader.TileMode.CLAMP)
            canvas.drawRoundRect(barLeft, barTop, barLeft + (barRight - barLeft) * headroomPercent / 100f,
                barBottom, 4f, 4f, paint)
            paint.shader = null
            paint.color = ink
            canvas.drawRect(barLeft + (barRight - barLeft) * 0.1f - 0.75f, barTop - 2f,
                barLeft + (barRight - barLeft) * 0.1f + 0.75f, barBottom + 2f, paint)
        }
        label(canvas, context.getString(R.string.battery).uppercase(), -72f, 82f, 9f, 65f, muted, Paint.Align.LEFT)
        label(canvas, battery, 72f, 82f, 15f, 60f, mint, Paint.Align.RIGHT)
        val batteryPercent = liveRide?.batteryPercent
        paint.color = track
        canvas.drawRoundRect(-72f, 89f, 72f, 96f, 4f, 4f, paint)
        if (batteryPercent != null) {
            paint.color = mint
            canvas.drawRoundRect(-72f, 89f, -72f + 144f * batteryPercent.coerceIn(0, 100) / 100f,
                96f, 4f, 4f, paint)
        }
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
}
