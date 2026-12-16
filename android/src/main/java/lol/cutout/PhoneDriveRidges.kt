package lol.cutout

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.graphics.Typeface
import android.os.SystemClock
import uniffi.cutout_mobile_ffi.MobilePhoneDriveActionDto

/** The foreground of horizon-app.html#app/skateboard. The touch targets remain full halves. */
internal class PhoneDriveRidges(context: Context, private val nextFrame: () -> Unit) {
    private val crest = Path().apply {
        moveTo(-2f, 354f)
        cubicTo(45f, 360f, 62f, 382f, 99f, 395f)
        cubicTo(136f, 408f, 149f, 421f, 190f, 468f)
    }
    private val bank = Path(crest).apply { lineTo(-2f, 468f); close() }
    private val contours = Path().apply {
        moveTo(-2f, 367f)
        quadTo(52f, 374f, 83f, 395f)
        moveTo(-2f, 374f)
        quadTo(32f, 378f, 54f, 389f)
    }
    private val arrow = Path().apply {
        moveTo(30f, 414f)
        lineTo(30f, 396f)
        moveTo(22f, 404f)
        lineTo(30f, 396f)
        lineTo(38f, 404f)
    }
    private val bars = Path().apply {
        moveTo(23f, 401f)
        lineTo(37f, 401f)
        moveTo(23f, 409f)
        lineTo(37f, 409f)
    }
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val title = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.DEFAULT_BOLD }
    private val caption = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.create("sans-serif-medium", 0) }
    private val hold = context.getString(R.string.drive_hold)
    private val held = context.getString(R.string.drive_held)
    private val brake = context.getString(R.string.drive_brake)
    private val throttle = context.getString(R.string.drive_throttle)
    private fun wash(color: Int) = LinearGradient(0f, 354f, 0f, 454f, color, color and 0x00FFFFFF, Shader.TileMode.CLAMP)
    private val mint = wash(MINT)
    private val peach = wash(PEACH)
    private var pressed: MobilePhoneDriveActionDto? = null
    private var heldSince = 0L

    fun feedback(action: MobilePhoneDriveActionDto?) {
        if (action == pressed) return
        pressed = action
        heldSince = SystemClock.uptimeMillis()
    }

    private fun intensity(): Float {
        val duration = 110f * ValueAnimator.getDurationScale()
        if (duration <= 0f) return 1f
        val remaining = (1f - (SystemClock.uptimeMillis() - heldSince) / duration).coerceIn(0f, 1f)
        if (remaining > 0f) nextFrame()
        return 1f - .76f * remaining * remaining
    }

    fun draw(canvas: Canvas, width: Int, height: Int) {
        if (width <= 0 || height <= 0) return
        val save = canvas.save()
        // Leave text and symbols undistorted when the available sky is shorter or taller.
        val scale = minOf(width / 390f, height / 390f)
        canvas.translate(0f, height - scale * 470f)
        canvas.scale(scale, scale)
        side(canvas, false, pressed == MobilePhoneDriveActionDto.BRAKE)
        canvas.translate(width / scale, 0f)
        canvas.scale(-1f, 1f)
        side(canvas, true, pressed == MobilePhoneDriveActionDto.THROTTLE)
        canvas.restoreToCount(save)
    }

    private fun side(canvas: Canvas, right: Boolean, active: Boolean) {
        val accent = if (right) PEACH else MINT
        val intensity = if (active) intensity() else .24f
        fill.color = 0xFF121019.toInt()
        canvas.drawPath(bank, fill)
        fill.shader = if (right) peach else mint
        fill.alpha = (214 * intensity).toInt()
        canvas.drawPath(bank, fill)
        fill.shader = null
        stroke.color = accent
        stroke.strokeWidth = 13f
        stroke.alpha = (46 * intensity).toInt()
        canvas.drawPath(crest, stroke)
        stroke.strokeWidth = 1f
        stroke.alpha = (166 * intensity).toInt()
        canvas.drawPath(contours, stroke)
        stroke.color = if (active) INK else accent
        stroke.strokeWidth = if (active) 3f else 1.5f
        canvas.drawPath(crest, stroke)
        stroke.color = accent
        stroke.strokeWidth = 2.8f
        canvas.drawPath(if (right) arrow else bars, stroke)

        val save = canvas.save()
        if (right) canvas.scale(-1f, 1f)
        fun label(text: String, paint: Paint, size: Float, y: Float) {
            paint.textAlign = if (right) Paint.Align.RIGHT else Paint.Align.LEFT
            paint.color = if (active) INK else accent
            paint.textSize = size
            val width = paint.measureText(text)
            if (width > 118f) paint.textSize = size * 118f / width
            canvas.drawText(text, if (right) -22f else 22f, y, paint)
        }
        label(if (right) throttle else brake, title, 20f, 435f)
        label(if (active) held else hold, caption, 14f, 454f)
        canvas.restoreToCount(save)
    }

    private companion object {
        const val MINT = 0xFF94E2D0.toInt()
        const val PEACH = 0xFFFFAC76.toInt()
        const val INK = 0xFFFFF6EC.toInt()
    }
}
