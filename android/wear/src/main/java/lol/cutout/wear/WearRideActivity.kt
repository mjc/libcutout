package lol.cutout.wear

import android.app.Activity
import android.graphics.Color
import android.graphics.Typeface
import android.os.Bundle
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.TextView
import com.google.android.gms.wearable.DataEvent
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.DataMapItem
import com.google.android.gms.wearable.Wearable
import com.google.android.gms.wearable.DataClient

class WearRideActivity : Activity(), DataClient.OnDataChangedListener {
    private lateinit var content: LinearLayout
    private val refreshHandler = Handler(Looper.getMainLooper())
    private val refresh = object : Runnable {
        override fun run() {
            render()
            refreshHandler.postDelayed(this, 500L)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(20, 20, 20, 20)
            setBackgroundColor(Color.rgb(16, 24, 32))
        }
        setContentView(content)
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 1104)
        }
        render()
    }

    override fun onResume() {
        super.onResume()
        Wearable.getDataClient(this).addListener(this)
        refreshHandler.post(refresh)
        render()
    }

    override fun onPause() {
        Wearable.getDataClient(this).removeListener(this)
        refreshHandler.removeCallbacks(refresh)
        super.onPause()
    }

    override fun onDataChanged(events: DataEventBuffer) {
        events.filter { it.type == DataEvent.TYPE_CHANGED && it.dataItem.uri.path == "/cutout/ride/v1" }
            .forEach { WearRideState.write(this, DataMapItem.fromDataItem(it.dataItem).dataMap) }
        runOnUiThread(::render)
    }

    private fun render() {
        val ride = WearRideState.read(this)
        val live = ride.fresh()
        content.removeAllViews()
        content.addView(label(if (!ride.connected) "DISCONNECTED" else if (!live) "STALE" else "CUTOUT LIVE", 12, Color.LTGRAY))
        content.addView(label(if (live) "${ride.speedText()} mph" else "-- mph", 34, Color.WHITE, true))
        content.addView(label(
            "${if (live) ride.batteryPercent?.let { "$it%" } ?: "--" else "--"} battery",
            16,
            Color.rgb(114, 232, 180),
        ))
        content.addView(label(
            "${if (live) ride.headroomPermille?.let { "${it / 10}%" } ?: "--" else "--"} headroom",
            14,
            Color.LTGRAY,
        ))
        content.addView(label("Live readings expire after 2 seconds", 10, Color.DKGRAY))
    }

    private fun label(text: String, size: Int, color: Int, bold: Boolean = false) = TextView(this).apply {
        this.text = text
        textSize = size.toFloat()
        setTextColor(color)
        gravity = Gravity.CENTER
        if (bold) setTypeface(typeface, Typeface.BOLD)
        setPadding(0, 4, 0, 4)
    }
}
