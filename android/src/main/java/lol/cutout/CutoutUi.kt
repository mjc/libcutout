package lol.cutout

import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileRidePaletteDto
import org.json.JSONObject
import java.util.Locale
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

/** The app-wide Horizon palette used by Ride and supporting screens. */
data class RideCockpitPalette(
    val canvas: Int,
    val card: Int,
    val stroke: Int,
    val ink: Int,
    val muted: Int,
    val accent: Int,
    val safe: Int,
    val caution: Int,
    val alert: Int,
    val dark: Boolean,
) {
    companion object {
        private val HORIZON = RideCockpitPalette(
            canvas = HorizonTokens.CANVAS,
            card = HorizonTokens.CARD,
            stroke = HorizonTokens.STROKE,
            ink = HorizonTokens.INK,
            muted = HorizonTokens.MUTED,
            accent = HorizonTokens.PEACH,
            safe = HorizonTokens.MINT,
            caution = HorizonTokens.AMBER,
            alert = HorizonTokens.CORAL,
            dark = true,
        )

        fun resolve(palette: MobileRidePaletteDto): RideCockpitPalette = HORIZON
        fun resolve(palette: MobileRidePaletteDto, dark: Boolean): RideCockpitPalette = HORIZON
        fun resolve(palette: MobileRidePaletteDto, context: Context): RideCockpitPalette = HORIZON
        fun resolve(palette: MobileRidePaletteDto, ui: CutoutUi): RideCockpitPalette = HORIZON
    }
}

/** Native equivalents of PevDashboardColors and the shared SwiftUI surface treatment. */
class CutoutUi(val context: Context) {
    val dark: Boolean get() = true
    val background: Int get() = HorizonTokens.CANVAS
    val card: Int get() = HorizonTokens.CARD
    val stroke: Int get() = HorizonTokens.STROKE
    val foreground: Int get() = HorizonTokens.INK
    val muted: Int get() = HorizonTokens.MUTED
    val yellow: Int = HorizonTokens.AMBER
    val brand: Int get() = HorizonTokens.PEACH
    val green: Int = HorizonTokens.MINT
    val orange: Int = HorizonTokens.AMBER
    val red: Int = HorizonTokens.CORAL
    val cyan: Int = HorizonTokens.MINT
    val drawerFill: Int get() = HorizonTokens.CARD
    val drawerBorder: Int get() = HorizonTokens.STROKE
    val highContrastGreen: Int get() = HorizonTokens.MINT
    val highContrastCaution: Int get() = HorizonTokens.AMBER
    val highContrastRed: Int get() = HorizonTokens.CORAL

    fun dp(value: Int): Int = (value * context.resources.displayMetrics.density).toInt()
    fun column(): LinearLayout = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    fun row(): LinearLayout = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
    }
    fun text(value: String, size: Float = 17f, bold: Boolean = false, color: Int = foreground): TextView = TextView(context).apply {
        text = value
        textSize = size
        setTextColor(color)
        includeFontPadding = false
        if (bold) typeface = Typeface.create("sans-serif", Typeface.BOLD)
    }
    fun title(value: String): TextView = text(value, 34f, true).apply { isAccessibilityHeading = true }
    fun rounded(radius: Int = 22, fill: Int = card, outlined: Boolean = true): GradientDrawable = GradientDrawable().apply {
        setColor(fill)
        cornerRadius = dp(radius).toFloat()
        if (outlined) setStroke(dp(1).coerceAtLeast(1), stroke)
    }
    fun topRoundedDrawer(
        radiusDp: Int = 24,
        fill: Int = drawerFill,
        borderColor: Int = drawerBorder,
        borderWidthDp: Float = 1.5f,
    ): GradientDrawable = GradientDrawable().apply {
        val radiusPx = dp(radiusDp).toFloat()
        setColor(fill)
        cornerRadii = floatArrayOf(radiusPx, radiusPx, radiusPx, radiusPx, 0f, 0f, 0f, 0f)
        val strokePx = (borderWidthDp * context.resources.displayMetrics.density).toInt().coerceAtLeast(1)
        setStroke(strokePx, borderColor)
    }
    fun opaqueFloatingSurface(
        radiusDp: Int = 16,
        fill: Int = drawerFill,
        borderColor: Int = drawerBorder,
        borderWidthDp: Float = 2f,
    ): RippleDrawable {
        val base = GradientDrawable().apply {
            setColor(fill)
            cornerRadius = dp(radiusDp).toFloat()
            val strokePx = (borderWidthDp * context.resources.displayMetrics.density).toInt().coerceAtLeast(1)
            setStroke(strokePx, borderColor)
        }
        return RippleDrawable(ColorStateList.valueOf(if (dark) 0x33FFFFFF else 0x22000000), base, null)
    }
    fun gloveButton(
        title: String,
        fill: Int = card,
        textColor: Int = foreground,
        borderColor: Int? = drawerBorder,
        borderWidthDp: Float = 1.5f,
        minHeightDp: Int = 56,
        onClick: () -> Unit,
    ): Button = Button(context).apply {
        text = title
        textSize = 16f
        isAllCaps = false
        includeFontPadding = false
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        setTextColor(textColor)
        val targetHeight = dp(minHeightDp)
        minHeight = targetHeight
        minimumHeight = targetHeight
        minWidth = 0
        minimumWidth = 0
        setPadding(dp(16), dp(14), dp(16), dp(14))
        elevation = 0f
        stateListAnimator = null
        val surface = GradientDrawable().apply {
            setColor(fill)
            cornerRadius = dp(16).toFloat()
            if (borderColor != null) {
                val strokePx = (borderWidthDp * context.resources.displayMetrics.density).toInt().coerceAtLeast(1)
                setStroke(strokePx, borderColor)
            }
        }
        background = RippleDrawable(ColorStateList.valueOf(if (dark) 0x33FFFFFF else 0x22000000), surface, null)
        setOnClickListener { onClick() }
    }
    fun action(title: String, primary: Boolean = false, onClick: () -> Unit): Button = Button(context).apply {
        text = title
        textSize = 17f
        isAllCaps = false
        includeFontPadding = false
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        setTextColor(if (primary) HorizonTokens.BAND_INK else this@CutoutUi.foreground)
        minHeight = dp(48)
        minimumHeight = dp(48)
        minWidth = 0
        minimumWidth = 0
        setPadding(dp(16), dp(12), dp(16), dp(12))
        elevation = 0f
        stateListAnimator = null
        background = RippleDrawable(
            ColorStateList.valueOf(if (dark) 0x33FFFFFF else 0x22000000),
            rounded(14, if (primary) brand else card, !primary),
            null,
        )
        setOnClickListener { onClick() }
    }
    fun navigationRow(title: String, symbol: CutoutSymbol, onClick: () -> Unit): LinearLayout = row().apply {
        minimumHeight = dp(56)
        setPadding(dp(16), dp(12), dp(16), dp(12))
        background = RippleDrawable(ColorStateList.valueOf(if (dark) 0x22FFFFFF else 0x11000000), null, null)
        addView(icon(symbol, brand, 22))
        addView(
            text(title).apply { setPadding(dp(12), 0, dp(8), 0) },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        addView(icon(CutoutSymbol.CHEVRON, muted, 16))
        isClickable = true
        isFocusable = true
        contentDescription = title
        setOnClickListener { onClick() }
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
            }
        }
        descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
        for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    fun icon(symbol: CutoutSymbol, color: Int = foreground, size: Int = 24): ImageView = ImageView(context).apply {
        setImageDrawable(CutoutIcon(symbol, color))
        layoutParams = LinearLayout.LayoutParams(dp(size), dp(size))
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    fun space(height: Int): View = View(context).apply { layoutParams = LinearLayout.LayoutParams(1, dp(height)) }
    fun divider(): View = View(context).apply {
        setBackgroundColor(stroke)
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1).coerceAtLeast(1))
    }
    fun label(key: String): String {
        val labels = sharedLabels(context)
        val locale = Locale.getDefault()
        for (tag in listOf(locale.toLanguageTag(), locale.language, "en")) {
            val value = labels.optJSONObject(tag)?.optString(key).orEmpty()
            if (value.isNotEmpty()) return value
        }
        return context.getString(R.string.setting_unknown)
    }

    private companion object {
        const val CARD_DARK = 0xFF1C1C1E.toInt()
        const val CARD_LIGHT = 0xFFF2F2F7.toInt()
        const val STROKE_DARK = 0xFF38383A.toInt()
        const val STROKE_LIGHT = 0xFFD1D1D6.toInt()
        const val MUTED_DARK = 0xFFAEAEB2.toInt()
        const val MUTED_LIGHT = 0xFF636366.toInt()
        const val BRAND_LIGHT = 0xFF7A4A00.toInt()
        const val DRAWER_FILL_DARK = 0xFF141517.toInt()
        const val DRAWER_BORDER_DARK = 0xFF525258.toInt()
        const val DRAWER_BORDER_LIGHT = 0xFF8E8E93.toInt()
        const val HIGH_CONTRAST_GREEN_LIGHT = 0xFF126B36.toInt()
        const val HIGH_CONTRAST_CAUTION_LIGHT = 0xFFB46900.toInt()
        const val HIGH_CONTRAST_RED_LIGHT = 0xFFB81D24.toInt()

        val labelsLock = Any()
        @Volatile
        var cachedLabels: JSONObject? = null

        fun sharedLabels(context: Context): JSONObject {
            cachedLabels?.let { return it }
            return synchronized(labelsLock) {
                cachedLabels ?: context.applicationContext.resources
                    .openRawResource(R.raw.shared_labels)
                    .bufferedReader()
                    .use { JSONObject(it.readText()) }
                    .also { cachedLabels = it }
            }
        }
    }
}

enum class CutoutSymbol { WATCH, DEVICES, RIDE, SETTINGS, BLUETOOTH, CHEVRON, BACK, CLOSE, INFO, GEAR, SIGNAL, MAP, MORE, CAMERA, LIGHTING, PACK, MUSIC, POSITION, FIT_ROUTE, BELL, CHECK, PLAY, GARAGE }

/** Small native stroke icons keep navigation independent of a platform emoji/font. */
class CutoutIcon(private val symbol: CutoutSymbol, private val tint: Int) : Drawable() {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = tint
        style = Paint.Style.STROKE
        strokeWidth = 1.8f
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val drawPath = Path()

    private fun drawPolyline(canvas: Canvas, points: FloatArray) {
        drawPath.reset()
        drawPath.moveTo(points[0], points[1])
        var i = 2
        while (i < points.size) {
            drawPath.lineTo(points[i], points[i + 1])
            i += 2
        }
        canvas.drawPath(drawPath, paint)
    }

    override fun draw(canvas: Canvas) {
        val save = canvas.save()
        canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
        canvas.scale(bounds.width() / 24f, bounds.height() / 24f)
        when (symbol) {
            CutoutSymbol.WATCH -> {
                canvas.drawRoundRect(5f, 5f, 19f, 19f, 4f, 4f, paint)
                canvas.drawLine(9f, 2f, 15f, 2f, paint)
                canvas.drawLine(9f, 22f, 15f, 22f, paint)
                canvas.drawLine(12f, 9f, 12f, 12f, paint)
                canvas.drawLine(12f, 12f, 15f, 13f, paint)
            }
            CutoutSymbol.BELL -> {
                canvas.drawArc(6f, 3f, 18f, 15f, 180f, 180f, false, paint)
                drawPolyline(canvas, BELL_BODY)
                canvas.drawArc(9f, 18f, 15f, 22f, 0f, 180f, false, paint)
            }
            CutoutSymbol.CHECK -> {
                canvas.drawCircle(12f, 12f, 9f, paint)
                drawPolyline(canvas, CHECK_MARK)
            }
            CutoutSymbol.POSITION -> drawPolyline(canvas, POSITION_ARROW)
            CutoutSymbol.FIT_ROUTE -> {
                drawPolyline(canvas, FIT_TOP_LEFT)
                drawPolyline(canvas, FIT_TOP_RIGHT)
                drawPolyline(canvas, FIT_BOTTOM_RIGHT)
                drawPolyline(canvas, FIT_BOTTOM_LEFT)
            }
            CutoutSymbol.MAP -> {
                drawPolyline(canvas, MAP_OUTLINE)
                canvas.drawLine(9f, 3f, 9f, 19f, paint)
                canvas.drawLine(15f, 5f, 15f, 21f, paint)
            }
            CutoutSymbol.MORE -> {
                for (i in MORE_DOT_XS.indices) canvas.drawCircle(MORE_DOT_XS[i], 12f, 1.3f, paint)
            }
            CutoutSymbol.CAMERA -> {
                canvas.drawRoundRect(2f, 6f, 16f, 19f, 3f, 3f, paint)
                drawPolyline(canvas, CAMERA_LENS)
            }
            CutoutSymbol.LIGHTING -> {
                canvas.drawOval(6f, 2f, 18f, 16f, paint)
                drawPolyline(canvas, LIGHTING_BASE)
                canvas.drawLine(7f, 11f, 17f, 11f, paint)
            }
            CutoutSymbol.PACK -> {
                canvas.drawRoundRect(2f, 6f, 20f, 18f, 3f, 3f, paint)
                canvas.drawLine(23f, 10f, 23f, 14f, paint)
                canvas.drawLine(6f, 9f, 6f, 15f, paint)
                canvas.drawLine(10f, 9f, 10f, 15f, paint)
                canvas.drawLine(14f, 9f, 14f, 15f, paint)
            }
            CutoutSymbol.MUSIC -> {
                drawPolyline(canvas, MUSIC_STEM)
                canvas.drawOval(3f, 15f, 9f, 20f, paint)
                canvas.drawOval(14f, 12f, 20f, 17f, paint)
            }
            CutoutSymbol.CHEVRON -> drawPolyline(canvas, CHEVRON_ARROW)
            CutoutSymbol.BACK -> drawPolyline(canvas, BACK_ARROW)
            CutoutSymbol.PLAY -> {
                drawPath.reset()
                drawPath.moveTo(6f, 3f)
                drawPath.lineTo(6f, 21f)
                drawPath.lineTo(20f, 12f)
                drawPath.close()
                canvas.drawPath(drawPath, paint)
            }
            CutoutSymbol.GARAGE -> {
                drawPolyline(canvas, GARAGE_OUTLINE)
                drawPolyline(canvas, GARAGE_DOOR)
                canvas.drawLine(6f, 14f, 18f, 14f, paint)
                canvas.drawLine(6f, 17f, 18f, 17f, paint)
            }
            CutoutSymbol.CLOSE -> {
                canvas.drawLine(6f, 6f, 18f, 18f, paint)
                canvas.drawLine(18f, 6f, 6f, 18f, paint)
            }
            CutoutSymbol.BLUETOOTH -> {
                drawPolyline(canvas, BLUETOOTH_MAIN)
                drawPolyline(canvas, BLUETOOTH_CROSS)
            }
            CutoutSymbol.DEVICES -> {
                canvas.drawRoundRect(5f, 3f, 19f, 21f, 4f, 4f, paint)
                canvas.drawLine(9f, 17f, 15f, 17f, paint)
                canvas.drawLine(10f, 6f, 14f, 6f, paint)
            }
            CutoutSymbol.RIDE -> {
                canvas.drawCircle(12f, 12f, 9f, paint)
                canvas.drawLine(12f, 12f, 17f, 7f, paint)
                canvas.drawLine(5f, 13f, 7f, 13f, paint)
                canvas.drawLine(17f, 13f, 19f, 13f, paint)
                canvas.drawLine(12f, 5f, 12f, 7f, paint)
            }
            CutoutSymbol.SETTINGS -> {
                for (i in SETTINGS_SLIDER_YS.indices) {
                    val y = SETTINGS_SLIDER_YS[i]
                    val x = SETTINGS_SLIDER_XS[i]
                    canvas.drawLine(3f, y, x - 2f, y, paint)
                    canvas.drawLine(x + 2f, y, 21f, y, paint)
                    canvas.drawCircle(x, y, 2f, paint)
                }
            }
            CutoutSymbol.GEAR -> {
                canvas.drawCircle(12f, 12f, 4f, paint)
                for (i in 0..7) {
                    val a = i * Math.PI / 4
                    canvas.drawLine(
                        (12 + 7 * cos(a)).toFloat(),
                        (12 + 7 * sin(a)).toFloat(),
                        (12 + 10 * cos(a)).toFloat(),
                        (12 + 10 * sin(a)).toFloat(),
                        paint,
                    )
                }
                canvas.drawCircle(12f, 12f, 7f, paint)
            }
            CutoutSymbol.INFO -> {
                canvas.drawCircle(12f, 12f, 9f, paint)
                canvas.drawLine(12f, 11f, 12f, 17f, paint)
                canvas.drawPoint(12f, 7f, paint)
            }
            CutoutSymbol.SIGNAL -> {
                canvas.drawLine(5f, 20f, 5f, 16f, paint)
                canvas.drawLine(10f, 20f, 10f, 12f, paint)
                canvas.drawLine(15f, 20f, 15f, 8f, paint)
                canvas.drawLine(20f, 20f, 20f, 4f, paint)
            }
        }
        canvas.restoreToCount(save)
    }
    override fun setAlpha(alpha: Int) { paint.alpha = alpha }
    override fun setColorFilter(filter: ColorFilter?) { paint.colorFilter = filter }
    @Suppress("OVERRIDE_DEPRECATION", "DEPRECATION") // Required Drawable override on API 33+; platform replaces with PixelFormat.TRANSLUCENT.
    override fun getOpacity(): Int = PixelFormat.TRANSLUCENT

    private companion object {
        val MORE_DOT_XS = floatArrayOf(5f, 12f, 19f)
        val SETTINGS_SLIDER_YS = floatArrayOf(6f, 12f, 18f)
        val SETTINGS_SLIDER_XS = floatArrayOf(8f, 16f, 10f)
        val BELL_BODY = floatArrayOf(6f, 9f, 6f, 15f, 4f, 18f, 20f, 18f, 18f, 15f, 18f, 9f)
        val CHECK_MARK = floatArrayOf(7f, 12f, 10f, 15f, 17f, 8f)
        val POSITION_ARROW = floatArrayOf(3f, 11f, 21f, 3f, 13f, 21f, 11f, 13f, 3f, 11f)
        val FIT_TOP_LEFT = floatArrayOf(3f, 9f, 3f, 3f, 9f, 3f)
        val FIT_TOP_RIGHT = floatArrayOf(15f, 3f, 21f, 3f, 21f, 9f)
        val FIT_BOTTOM_RIGHT = floatArrayOf(21f, 15f, 21f, 21f, 15f, 21f)
        val FIT_BOTTOM_LEFT = floatArrayOf(9f, 21f, 3f, 21f, 3f, 15f)
        val MAP_OUTLINE = floatArrayOf(3f, 5f, 9f, 3f, 15f, 5f, 21f, 3f, 21f, 19f, 15f, 21f, 9f, 19f, 3f, 21f, 3f, 5f)
        val CAMERA_LENS = floatArrayOf(16f, 10f, 22f, 6f, 22f, 19f, 16f, 15f)
        val LIGHTING_BASE = floatArrayOf(8f, 15f, 10f, 21f, 14f, 21f, 16f, 15f)
        val MUSIC_STEM = floatArrayOf(9f, 17f, 9f, 5f, 20f, 2f, 20f, 14f)
        val CHEVRON_ARROW = floatArrayOf(9f, 5f, 16f, 12f, 9f, 19f)
        val BACK_ARROW = floatArrayOf(15f, 5f, 8f, 12f, 15f, 19f)
        val GARAGE_OUTLINE = floatArrayOf(2f, 20f, 2f, 9f, 12f, 3f, 22f, 9f, 22f, 20f, 2f, 20f)
        val GARAGE_DOOR = floatArrayOf(6f, 20f, 6f, 10f, 18f, 10f, 18f, 20f)
        val BLUETOOTH_MAIN = floatArrayOf(12f, 2f, 12f, 22f, 19f, 16f, 5f, 6f)
        val BLUETOOTH_CROSS = floatArrayOf(12f, 2f, 19f, 8f, 5f, 18f)
    }
}

/** Opaque, sunlight-legible bottom drawer with rounded top corners and a bounded max height. */
internal class OpaqueBottomDrawer(
    context: Context,
    private val ui: CutoutUi,
    tagValue: String,
    var maxHeightFraction: Float = 0.64f,
) : LinearLayout(context) {
    private val handle = View(context).apply {
        background = ui.rounded(2, ui.drawerBorder, outlined = false)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    init {
        orientation = VERTICAL
        tag = tagValue
        background = ui.topRoundedDrawer()
        elevation = ui.dp(8).toFloat()
        isClickable = true
        setPadding(ui.dp(18), ui.dp(10), ui.dp(18), ui.dp(14))
        addView(handle, LayoutParams(ui.dp(36), ui.dp(4)).apply {
            gravity = Gravity.CENTER_HORIZONTAL
            bottomMargin = ui.dp(10)
        })
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        background = ui.topRoundedDrawer()
        handle.background = ui.rounded(2, ui.drawerBorder, outlined = false)
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val mode = MeasureSpec.getMode(heightMeasureSpec)
        val size = MeasureSpec.getSize(heightMeasureSpec)
        val boundedSpec = if (mode == MeasureSpec.AT_MOST && size > 0 && maxHeightFraction in 0.1f..0.99f) {
            MeasureSpec.makeMeasureSpec(
                (size * maxHeightFraction).roundToInt().coerceAtLeast(ui.dp(120)),
                MeasureSpec.AT_MOST,
            )
        } else {
            heightMeasureSpec
        }
        super.onMeasure(widthMeasureSpec, boundedSpec)
    }
}
