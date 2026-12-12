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
    private val gold = Color.rgb(255, 218, 57)
    private val mint = Color.rgb(98, 229, 184)
    private val cyan = Color.rgb(100, 207, 255)
    private val muted = Color.rgb(187, 193, 203)
    private var status = ""
    private var speed = ""
    private var margin = ""
    private var battery = ""
    private var fraction = 0f
    private var liveRide: WearRideState? = null

    init {
        setBackgroundColor(Color.BLACK)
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
        contentDescription = if (fresh) context.getString(R.string.readings, status, speed, margin, battery)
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
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 7f
        paint.color = if (live) Color.rgb(68, 58, 22) else Color.DKGRAY
        canvas.drawArc(-89f, -89f, 89f, 89f, 146f, 248f, false, paint)
        if (fraction > 0f) {
            paint.color = gold
            canvas.drawArc(-89f, -89f, 89f, 89f, 146f, 248f * fraction, false, paint)
        }
        paint.style = Paint.Style.FILL
        label(canvas, status, 0f, -46f, 12f, 116f, if (live) mint else gold)
        if (!live) {
            label(canvas, speed, 0f, 11f, 50f, 110f, muted)
            label(canvas, context.getString(R.string.open_phone), 0f, 39f, 13f, 139f, Color.WHITE)
            return
        }
        label(canvas, speed, 0f, 7f, 55f, 142f, Color.WHITE)
        label(canvas, "mph", 0f, 26f, 14f, 60f, gold)
        label(canvas, margin, -35f, 51f, 21f, 61f, cyan)
        label(canvas, battery, 35f, 51f, 21f, 61f, mint)
        label(canvas, context.getString(R.string.margin), -35f, 65f, 11f, 55f, muted)
        label(canvas, context.getString(R.string.battery), 35f, 65f, 11f, 55f, muted)
    }

    private fun label(canvas: Canvas, text: String, x: Float, baseline: Float, size: Float, maxWidth: Float, color: Int) {
        paint.textSize = size
        paint.color = color
        val measured = paint.measureText(text)
        if (measured > maxWidth) paint.textSize *= maxWidth / measured
        canvas.drawText(text, x, baseline, paint)
    }
}
