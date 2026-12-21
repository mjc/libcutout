package lol.cutout

import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.drawable.Drawable
import uniffi.cutout_mobile_ffi.MobileHorizonSeasonDto
import kotlin.math.atan2
import kotlin.math.sqrt

/** Icon geometry matching the live Horizon Ride `tabs()` SVG (`viewBox="0 0 24 24"`). */
internal enum class RideHorizonTabKind(val strokeWidth: Float) {
    RIDE(1.9f),
    MAP(1.9f),
    TUNE(1.9f),
    MORE(4f),
}

/** Faithful native stroke outlines for the four Ride bottom navigation icons. */
internal class RideHorizonTabIcon(
    private val kind: RideHorizonTabKind,
    tint: Int = INACTIVE_INK,
) : Drawable() {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = tint
        style = Paint.Style.STROKE
        strokeWidth = kind.strokeWidth
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val path = Path()

    override fun draw(canvas: Canvas) {
        val width = bounds.width()
        val height = bounds.height()
        if (width <= 0 || height <= 0) return

        val save = canvas.save()
        canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
        canvas.scale(width / VIEW_BOX_SIZE, height / VIEW_BOX_SIZE)
        when (kind) {
            RideHorizonTabKind.RIDE -> drawRide(canvas)
            RideHorizonTabKind.MAP -> drawMap(canvas)
            RideHorizonTabKind.TUNE -> drawTune(canvas)
            RideHorizonTabKind.MORE -> drawMore(canvas)
        }
        canvas.restoreToCount(save)
    }

    /** `M3 18a10 10 0 1 1 18 0H3ZM12 13l5-6M5 12h1m6-7v1m6 6h1` */
    private fun drawRide(canvas: Canvas) {
        path.reset()
        path.arcTo(
            RIDE_ARC_LEFT,
            RIDE_ARC_TOP,
            RIDE_ARC_RIGHT,
            RIDE_ARC_BOTTOM,
            RIDE_ARC_START_DEG,
            RIDE_ARC_SWEEP_DEG,
            true,
        )
        path.lineTo(3f, 18f)
        path.close()
        canvas.drawPath(path, paint)

        canvas.drawLine(12f, 13f, 17f, 7f, paint)
        canvas.drawLine(5f, 12f, 6f, 12f, paint)
        canvas.drawLine(12f, 5f, 12f, 6f, paint)
        canvas.drawLine(18f, 12f, 19f, 12f, paint)
    }

    /** `M2 5l7-3 6 3 7-3v17l-7 3-6-3-7 3zM9 2v17m6-14v17` */
    private fun drawMap(canvas: Canvas) {
        path.reset()
        path.moveTo(2f, 5f)
        path.lineTo(9f, 2f)
        path.lineTo(15f, 5f)
        path.lineTo(22f, 2f)
        path.lineTo(22f, 19f)
        path.lineTo(15f, 22f)
        path.lineTo(9f, 19f)
        path.lineTo(2f, 22f)
        path.close()
        canvas.drawPath(path, paint)

        canvas.drawLine(9f, 2f, 9f, 19f, paint)
        canvas.drawLine(15f, 5f, 15f, 22f, paint)
    }

    /** `M4 2v6m0 5v9M12 2v11m0 5v4M20 2v3m0 5v12M2 8h4v5H2zM10 13h4v5h-4zM18 5h4v5h-4z` */
    private fun drawTune(canvas: Canvas) {
        canvas.drawLine(4f, 2f, 4f, 8f, paint)
        canvas.drawLine(4f, 13f, 4f, 22f, paint)
        canvas.drawLine(12f, 2f, 12f, 13f, paint)
        canvas.drawLine(12f, 18f, 12f, 22f, paint)
        canvas.drawLine(20f, 2f, 20f, 5f, paint)
        canvas.drawLine(20f, 10f, 20f, 22f, paint)

        drawRectPath(canvas, 2f, 8f, 6f, 13f)
        drawRectPath(canvas, 10f, 13f, 14f, 18f)
        drawRectPath(canvas, 18f, 5f, 22f, 10f)
    }

    /** `M4 12h.1m7.9 0h.1m7.9 0h.1` with stroke width 4. */
    private fun drawMore(canvas: Canvas) {
        canvas.drawLine(4f, 12f, 4.1f, 12f, paint)
        canvas.drawLine(12f, 12f, 12.1f, 12f, paint)
        canvas.drawLine(20f, 12f, 20.1f, 12f, paint)
    }

    private fun drawRectPath(canvas: Canvas, left: Float, top: Float, right: Float, bottom: Float) {
        path.reset()
        path.moveTo(left, top)
        path.lineTo(right, top)
        path.lineTo(right, bottom)
        path.lineTo(left, bottom)
        path.close()
        canvas.drawPath(path, paint)
    }

    override fun setAlpha(alpha: Int) {
        paint.alpha = alpha
    }

    override fun setColorFilter(filter: ColorFilter?) {
        paint.colorFilter = filter
    }

    override fun setTint(tintColor: Int) {
        paint.color = tintColor
        invalidateSelf()
    }

    @Suppress("OVERRIDE_DEPRECATION", "DEPRECATION")
    override fun getOpacity(): Int = PixelFormat.TRANSLUCENT

    companion object {
        private const val VIEW_BOX_SIZE = 24f

        // Dome arc for M3 18a10 10 0 1 1 18 0H3Z: chord = 18, r = 10, dy = sqrt(19).
        private val RIDE_ARC_DY = sqrt(19.0)
        private val RIDE_ARC_CY = 18f - RIDE_ARC_DY.toFloat()
        private const val RIDE_ARC_LEFT = 2f
        private const val RIDE_ARC_RIGHT = 22f
        private val RIDE_ARC_TOP = RIDE_ARC_CY - 10f
        private val RIDE_ARC_BOTTOM = RIDE_ARC_CY + 10f
        private val RIDE_ARC_START_DEG = Math.toDegrees(atan2(RIDE_ARC_DY, -9.0)).toFloat()
        private val RIDE_ARC_END_DEG = Math.toDegrees(atan2(RIDE_ARC_DY, 9.0)).toFloat()
        private val RIDE_ARC_SWEEP_DEG = 360f - (RIDE_ARC_START_DEG - RIDE_ARC_END_DEG)

        /** Inactive tab tint (`muted = "#c4bccf"`). */
        const val INACTIVE_INK: Int = 0xFFC4BCCF.toInt()

        /** Top divider tint (`#c4bccf` @ `0.25` opacity). */
        const val DIVIDER_COLOR: Int = 0x40C4BCCF

        /** Divider horizontal inset matching `line(22, 722, 368, 722)` on a 390dp canvas. */
        const val DIVIDER_INSET_DP: Int = 22

        /** Leading/trailing padding placing 4 equal columns at x = 56, 149, 242, 335 on 390dp. */
        const val LEADING_PADDING_DP: Float = 9.5f
        const val TRAILING_PADDING_DP: Float = 8.5f

        /** Vertical metrics relative to the 1dp divider centerline (y = 722). */
        const val ICON_TOP_BELOW_DIVIDER_DP: Float = 18.5f
        const val ICON_SIZE_DP: Int = 24
        const val ICON_BOTTOM_TO_BASELINE_DP: Float = 19f
        const val BAR_MIN_HEIGHT_DP: Int = 65

        /** Seasonal active tab tint matching `sceneColors(season, time).accent` in `horizon-drive.html`. */
        fun accentFor(season: MobileHorizonSeasonDto): Int = when (season) {
            MobileHorizonSeasonDto.SPRING -> 0xFFFFADCA.toInt()
            MobileHorizonSeasonDto.SUMMER -> 0xFFFFAD83.toInt()
            MobileHorizonSeasonDto.AUTUMN -> 0xFFFFC066.toInt()
            MobileHorizonSeasonDto.WINTER -> 0xFFA4E4FF.toInt()
        }

        fun kindForPage(pageId: Int): RideHorizonTabKind? = when (pageId) {
            R.string.ride -> RideHorizonTabKind.RIDE
            R.string.map -> RideHorizonTabKind.MAP
            R.string.configuration -> RideHorizonTabKind.TUNE
            R.string.more -> RideHorizonTabKind.MORE
            else -> null
        }
    }
}
