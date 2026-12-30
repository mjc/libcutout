package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.ContextWrapper
import android.content.DialogInterface
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.StateListDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.CheckedTextView
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import java.util.Locale
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

internal object HorizonChromeColors {
    const val CANVAS = HorizonTokens.CANVAS
    const val ELEVATED_SURFACE = HorizonTokens.CARD
    const val INPUT_FILL = 0xFF221C2D.toInt()
    const val INPUT_BORDER = 0xFF3B3147.toInt()
    const val SECONDARY_BUTTON_FILL = 0xFF211D2C.toInt()
    const val INFO_CARD_FILL = HorizonTokens.CARD
    const val SEGMENTED_TRACK = 0xFF1C1726.toInt()
    const val SEGMENTED_ACTIVE = 0xFF43374F.toInt()
    const val DIVIDER = HorizonTokens.DIVIDER
    const val INK = HorizonTokens.INK
    const val MUTED_INK = HorizonTokens.MUTED
    const val PEACH = HorizonTokens.PEACH
    const val BANNER_INK = HorizonTokens.BAND_INK
    const val MINT = HorizonTokens.MINT
}

internal enum class HorizonHeaderStyle { ROOT, DETAIL }

/** Header whose title and subtitle can be updated without rebuilding its children. */
internal class HorizonScreenHeaderView(
    context: Context,
    title: String,
    subtitle: String,
    private val style: HorizonHeaderStyle = HorizonHeaderStyle.ROOT,
    onBack: (() -> Unit)? = null,
    trailingAction: View? = null,
) : FrameLayout(context) {
    val titleView = TextView(context)
    val subtitleView = TextView(context)

    private val baseMinHeight = dp(if (style == HorizonHeaderStyle.ROOT) 172 else 132)
    private val baseTopPadding = dp(12)
    private val baseBottomPadding = dp(16)
    private val minBarTitleGap = dp(if (style == HorizonHeaderStyle.ROOT) 16 else 10)
    private var topInsetPx = 0
    private val topBar: LinearLayout
    private val topBarParams: LayoutParams
    private val textBlock: LinearLayout

    init {
        minimumHeight = baseMinHeight
        layoutParams = ViewGroup.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        )
        background = HorizonHeaderBannerDrawable(context, style)

        topBar = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(if (style == HorizonHeaderStyle.DETAIL) 44 else 32)
        }
        if (style == HorizonHeaderStyle.ROOT) {
            topBar.addView(ImageView(context).apply {
                setImageDrawable(HorizonLogoDrawable())
                contentDescription = "Cutout"
                layoutParams = LinearLayout.LayoutParams(dp(22), dp(21))
            })
            topBar.addView(TextView(context).apply {
                text = "Cutout"
                setTextColor(HorizonChromeColors.INK)
                textSize = 16.5f
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                setPadding(dp(8), 0, 0, 0)
            })
            topBar.addView(View(context), LinearLayout.LayoutParams(0, 1, 1f))
            trailingAction?.let { topBar.addView(it) }
        } else {
            val backAction = onBack ?: context.findMainActivity()?.let { activity -> { activity.backFromHorizonHeader() } }
            val backIconPad = dp(11)
            topBar.addView(ImageView(context).apply {
                setImageDrawable(CutoutIcon(CutoutSymbol.BACK, HorizonChromeColors.INK))
                scaleType = ImageView.ScaleType.FIT_CENTER
                setPadding(backIconPad, backIconPad, backIconPad, backIconPad)
                contentDescription = context.getString(R.string.back)
                tag = "nested.back"
                isClickable = true
                isFocusable = true
                accessibilityDelegate = HorizonScreenChrome.buttonRoleDelegate
                setOnClickListener { backAction?.invoke() }
                background = ripple(
                    context,
                    HorizonScreenChrome.roundedDrawable(context, 0x9414111D.toInt(), Color.TRANSPARENT, 22f, 0f),
                )
                layoutParams = LinearLayout.LayoutParams(dp(44), dp(44))
            })
        }
        topBarParams = LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.TOP,
        ).apply {
            marginStart = dp(20)
            marginEnd = dp(20)
            topMargin = baseTopPadding
        }
        addView(topBar, topBarParams)

        textBlock = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
        }
        titleView.apply {
            text = title
            setTextColor(HorizonChromeColors.INK)
            textSize = if (style == HorizonHeaderStyle.ROOT) 34f else 28f
            letterSpacing = if (style == HorizonHeaderStyle.ROOT) -0.054f else -0.045f
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setShadowLayer(dp(12).toFloat(), 0f, dp(1).toFloat(), 0x6B141021.toInt())
            includeFontPadding = false
        }
        textBlock.addView(
            titleView,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        subtitleView.apply {
            text = subtitle
            setTextColor(0xFFFFF0E6.toInt())
            textSize = 14.5f
            includeFontPadding = false
            visibility = if (subtitle.isEmpty()) View.GONE else View.VISIBLE
        }
        textBlock.addView(
            subtitleView,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(5)
            },
        )
        addView(
            textBlock,
            LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM,
            ).apply {
                marginStart = dp(20)
                marginEnd = dp(20)
                bottomMargin = baseBottomPadding
            },
        )
    }

    /** Extends the scenic backdrop behind the status bar while keeping header content below [px]. */
    fun setTopInset(px: Int) {
        val clamped = px.coerceAtLeast(0)
        if (topInsetPx == clamped) return
        topInsetPx = clamped
        minimumHeight = baseMinHeight + clamped
        topBarParams.topMargin = clamped + baseTopPadding
        topBar.layoutParams = topBarParams
        val lp = layoutParams
        if (lp != null && lp.height > 0) {
            lp.height = baseMinHeight + clamped
            layoutParams = lp
        }
        requestLayout()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
        if (MeasureSpec.getMode(heightMeasureSpec) != MeasureSpec.EXACTLY) {
            val needed = topInsetPx + baseTopPadding + topBar.measuredHeight + minBarTitleGap + textBlock.measuredHeight + baseBottomPadding
            val targetHeight = maxOf(measuredHeight, baseMinHeight + topInsetPx, needed)
            if (targetHeight != measuredHeight) {
                super.onMeasure(widthMeasureSpec, MeasureSpec.makeMeasureSpec(targetHeight, MeasureSpec.EXACTLY))
            }
        }
    }

    private fun Context.findMainActivity(): MainActivity? {
        var current: Context = this
        while (current is ContextWrapper) {
            if (current is MainActivity) return current
            current = current.baseContext
        }
        return current as? MainActivity
    }

    fun updateTitle(value: CharSequence) { titleView.text = value }
    fun updateSubtitle(value: CharSequence) {
        subtitleView.text = value
        subtitleView.visibility = if (value.isEmpty()) View.GONE else View.VISIBLE
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density).toInt()
}

internal class HorizonHeaderBannerDrawable(
    context: Context,
    style: HorizonHeaderStyle = HorizonHeaderStyle.ROOT,
) : Drawable() {
    private val baseBackdropAlpha = if (style == HorizonHeaderStyle.DETAIL) 184 else 255
    private val backdrop = HorizonBackdropDrawable(context, showWarningWash = false, headerCrop = true).apply {
        alpha = baseBackdropAlpha
    }
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private var leftScrimShader: LinearGradient? = null
    private var verticalScrimShader: LinearGradient? = null
    private var fadeShader: LinearGradient? = null
    private var cacheLeft = 0
    private var cacheTop = 0
    private var cacheWidth = 0
    private var cacheHeight = 0

    fun setScene(scene: uniffi.cutout_mobile_ffi.MobileHorizonScenePreferencesDto) {
        backdrop.setScene(scene.season, scene.skyTime)
        invalidateSelf()
    }

    fun setPhase(seconds: Float) {
        backdrop.phaseSeconds = seconds
    }

    fun release() = backdrop.release()

    override fun onBoundsChange(bounds: android.graphics.Rect) {
        super.onBoundsChange(bounds)
        if (cacheLeft == bounds.left && cacheTop == bounds.top &&
            cacheWidth == bounds.width() && cacheHeight == bounds.height()
        ) return
        cacheLeft = bounds.left
        cacheTop = bounds.top
        cacheWidth = bounds.width()
        cacheHeight = bounds.height()
        if (bounds.isEmpty) {
            leftScrimShader = null
            verticalScrimShader = null
            fadeShader = null
            return
        }
        val w = bounds.width().toFloat()
        val h = bounds.height().toFloat()
        val rad = Math.toRadians(105.0)
        val dx = sin(rad).toFloat()
        val dy = -cos(rad).toFloat()
        val len = abs(w * dx) + abs(h * dy)
        val cx = bounds.left + w * 0.5f
        val cy = bounds.top + h * 0.5f
        val half = len * 0.5f
        leftScrimShader = LinearGradient(
            cx - dx * half, cy - dy * half,
            cx + dx * half, cy + dy * half,
            intArrayOf(0xBA100D20.toInt(), 0x00100D20),
            floatArrayOf(0f, 0.90f),
            Shader.TileMode.CLAMP,
        )
        verticalScrimShader = LinearGradient(
            0f, bounds.top.toFloat(), 0f, bounds.bottom.toFloat(),
            intArrayOf(0x66121019, 0x00121019, 0x33121019),
            floatArrayOf(0f, 0.52f, 1f),
            Shader.TileMode.CLAMP,
        )
        fadeShader = LinearGradient(
            0f, bounds.top + h * 0.75f, 0f, bounds.bottom.toFloat(),
            intArrayOf(0x00121019, HorizonChromeColors.CANVAS),
            null,
            Shader.TileMode.CLAMP,
        )
    }

    override fun draw(canvas: Canvas) {
        val h = bounds.height().toFloat()
        paint.shader = null
        paint.color = HorizonChromeColors.CANVAS
        canvas.drawRect(bounds, paint)
        backdrop.bounds = bounds
        backdrop.draw(canvas)
        leftScrimShader?.let {
            paint.shader = it
            canvas.drawRect(bounds, paint)
        }
        verticalScrimShader?.let {
            paint.shader = it
            canvas.drawRect(bounds, paint)
        }
        fadeShader?.let {
            paint.shader = it
            canvas.drawRect(bounds.left.toFloat(), bounds.top + h * 0.75f, bounds.right.toFloat(), bounds.bottom.toFloat(), paint)
        }
        paint.shader = null
    }

    override fun setAlpha(alpha: Int) {
        paint.alpha = alpha
        backdrop.alpha = ((alpha.coerceIn(0, 255) * baseBackdropAlpha) / 255f).roundToInt()
    }

    override fun setColorFilter(colorFilter: android.graphics.ColorFilter?) {
        paint.colorFilter = colorFilter
        backdrop.colorFilter = colorFilter
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.OPAQUE
}

internal object HorizonLayout {
    const val PAGE_HORIZONTAL_DP = 20
    const val PAGE_BOTTOM_DP = 28
    const val SECTION_GAP_DP = 20
    const val ITEM_GAP_DP = 12
    const val CARD_RADIUS_DP = 14f
    const val CARD_PADDING_H_DP = 16
    const val CARD_PADDING_V_DP = 14
    const val BUTTON_PRIMARY_HEIGHT_DP = 56
    const val BUTTON_SECONDARY_HEIGHT_DP = 52
}

internal interface HorizonTopInsetTarget {
    fun setTopInset(px: Int)
}

internal data class HorizonScreenScaffold(
    val header: HorizonScreenHeaderView,
    val body: LinearLayout,
)

internal data class HorizonToggleRow(
    val row: LinearLayout,
    val toggle: Switch,
)

internal abstract class HorizonPageView(
    context: Context,
    title: String,
    subtitle: String = "",
    style: HorizonHeaderStyle = HorizonHeaderStyle.DETAIL,
    onBack: (() -> Unit)? = null,
    trailingAction: View? = null,
    horizontalPaddingDp: Int = HorizonLayout.PAGE_HORIZONTAL_DP,
    bodyTopPaddingDp: Int = 0,
    bottomPaddingDp: Int = HorizonLayout.PAGE_BOTTOM_DP,
) : ScrollView(context), HorizonTopInsetTarget {
    protected val content = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
    }
    protected val scaffold: HorizonScreenScaffold
    protected val header: HorizonScreenHeaderView get() = scaffold.header
    protected val body: LinearLayout get() = scaffold.body

    init {
        isFillViewport = true
        setBackgroundColor(HorizonChromeColors.CANVAS)
        addView(
            content,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        scaffold = HorizonScreenChrome.attachScreenScaffold(
            content,
            title = title,
            subtitle = subtitle,
            style = style,
            onBack = onBack,
            trailingAction = trailingAction,
            horizontalPaddingDp = horizontalPaddingDp,
            bodyTopPaddingDp = bodyTopPaddingDp,
            bottomPaddingDp = bottomPaddingDp,
        )
    }

    override fun setTopInset(px: Int) = header.setTopInset(px)
}

internal class HorizonHeaderInsetTracker(
    private val onUpdate: ((Int) -> Unit)? = null,
) {
    var currentInsetPx: Int = 0
        private set
    private val headers = mutableListOf<HorizonScreenHeaderView>()

    fun clear() {
        headers.clear()
    }

    fun track(header: HorizonScreenHeaderView): HorizonScreenHeaderView {
        headers.add(header)
        header.setTopInset(currentInsetPx)
        return header
    }

    fun setTopInset(px: Int) {
        val safePx = px.coerceAtLeast(0)
        if (currentInsetPx == safePx) return
        currentInsetPx = safePx
        headers.forEach { it.setTopInset(safePx) }
        onUpdate?.invoke(safePx)
    }
}

internal object HorizonScreenChrome {
    fun roundedDrawable(context: Context, fillColor: Int, strokeColor: Int = Color.TRANSPARENT, radiusDp: Float = 14f, strokeDp: Float = 0f): GradientDrawable =
        GradientDrawable().apply {
            setColor(fillColor)
            cornerRadius = context.dp(radiusDp)
            if (strokeDp > 0f) setStroke(context.dp(strokeDp).toInt().coerceAtLeast(1), strokeColor)
        }

    fun clickableBackground(context: Context, fillColor: Int, radiusDp: Float = 14f, rippleColor: Int = 0x33FFF5E8): Drawable =
        ripple(context, roundedDrawable(context, fillColor, radiusDp = radiusDp), rippleColor)

    fun buildHeader(context: Context, title: String, subtitle: String, style: HorizonHeaderStyle = HorizonHeaderStyle.ROOT, onBack: (() -> Unit)? = null, trailingAction: View? = null) =
        HorizonScreenHeaderView(context, title, subtitle, style, onBack, trailingAction)

    fun attachScreenScaffold(
        root: LinearLayout,
        title: String,
        subtitle: String = "",
        style: HorizonHeaderStyle = HorizonHeaderStyle.DETAIL,
        onBack: (() -> Unit)? = null,
        trailingAction: View? = null,
        horizontalPaddingDp: Int = HorizonLayout.PAGE_HORIZONTAL_DP,
        bodyTopPaddingDp: Int = 0,
        bottomPaddingDp: Int = HorizonLayout.PAGE_BOTTOM_DP,
    ): HorizonScreenScaffold {
        val context = root.context
        root.setPadding(0, 0, 0, context.dp(bottomPaddingDp).roundToInt())
        val header = buildHeader(context, title, subtitle, style, onBack, trailingAction)
        root.addView(
            header,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        val body = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(
                context.dp(horizontalPaddingDp).roundToInt(),
                context.dp(bodyTopPaddingDp).roundToInt(),
                context.dp(horizontalPaddingDp).roundToInt(),
                0,
            )
        }
        root.addView(
            body,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        return HorizonScreenScaffold(header, body)
    }

    fun buildSwitch(
        context: Context,
        label: String? = null,
        tag: String? = null,
        checked: Boolean = false,
        minHeightDp: Int = 48,
    ): Switch = Switch(context).apply {
        if (label != null) {
            text = label
            setTextColor(HorizonChromeColors.INK)
        }
        if (tag != null) this.tag = tag
        isChecked = checked
        applyHorizonSwitchStyle(this, context)
        if (minHeightDp != 48) {
            val minH = context.dp(minHeightDp).roundToInt()
            minHeight = minH
            minimumHeight = minH
        }
    }

    fun buildPrimaryButton(context: Context, label: String, tag: String? = null, minHeightDp: Int = HorizonLayout.BUTTON_PRIMARY_HEIGHT_DP, onClick: () -> Unit): TextView = button(context, label, tag, minHeightDp, HorizonChromeColors.PEACH, HorizonChromeColors.BANNER_INK, onClick)
    fun buildSecondaryButton(context: Context, label: String, tag: String? = null, minHeightDp: Int = HorizonLayout.BUTTON_SECONDARY_HEIGHT_DP, onClick: () -> Unit): TextView = button(context, label, tag, minHeightDp, HorizonChromeColors.SECONDARY_BUTTON_FILL, HorizonChromeColors.INK, onClick)

    fun buildActionButton(
        context: Context,
        label: String,
        primary: Boolean,
        tag: String? = null,
        minHeightDp: Int = if (primary) HorizonLayout.BUTTON_PRIMARY_HEIGHT_DP else HorizonLayout.BUTTON_SECONDARY_HEIGHT_DP,
        onClick: () -> Unit,
    ): Button = Button(context).apply {
        text = label
        isAllCaps = false
        textSize = if (primary) 16f else 15f
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        setTextColor(if (primary) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
        val fill = if (primary) HorizonChromeColors.PEACH else HorizonChromeColors.SECONDARY_BUTTON_FILL
        background = clickableBackground(context, fill, radiusDp = HorizonLayout.CARD_RADIUS_DP)
        stateListAnimator = null
        minHeight = context.dp(minHeightDp).roundToInt()
        minimumHeight = minHeight
        setPadding(
            context.dp(HorizonLayout.CARD_PADDING_H_DP).roundToInt(),
            context.dp(10).roundToInt(),
            context.dp(HorizonLayout.CARD_PADDING_H_DP).roundToInt(),
            context.dp(10).roundToInt(),
        )
        this.tag = tag
        setOnClickListener { onClick() }
    }

    fun buildCard(
        context: Context,
        fillColor: Int = HorizonChromeColors.INFO_CARD_FILL,
        borderColor: Int? = null,
        radiusDp: Float = HorizonLayout.CARD_RADIUS_DP,
        horizontalPaddingDp: Int = HorizonLayout.CARD_PADDING_H_DP,
        verticalPaddingDp: Int = HorizonLayout.CARD_PADDING_V_DP,
        tag: String? = null,
    ): LinearLayout = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        background = roundedDrawable(
            context,
            fillColor,
            strokeColor = borderColor ?: Color.TRANSPARENT,
            radiusDp = radiusDp,
            strokeDp = if (borderColor != null) 1f else 0f,
        )
        setPadding(
            context.dp(horizontalPaddingDp).roundToInt(),
            context.dp(verticalPaddingDp).roundToInt(),
            context.dp(horizontalPaddingDp).roundToInt(),
            context.dp(verticalPaddingDp).roundToInt(),
        )
        if (tag != null) this.tag = tag
    }

    fun buildToggleRow(
        context: Context,
        title: String,
        subtitle: String? = null,
        leadingIcon: Drawable? = null,
        rowTag: String? = null,
        switchTag: String? = null,
        switchContentDescription: String? = null,
        checked: Boolean = false,
        titleBold: Boolean = false,
        minHeightDp: Int = 52,
        verticalPaddingDp: Int = 10,
        showBottomDivider: Boolean = true,
        onCheckedChange: ((Boolean) -> Unit)? = null,
    ): HorizonToggleRow {
        val row = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = context.dp(minHeightDp).roundToInt()
            setPadding(0, context.dp(verticalPaddingDp).roundToInt(), 0, context.dp(verticalPaddingDp).roundToInt())
            if (rowTag != null) tag = rowTag
            if (showBottomDivider) applyBottomHairline(this)
        }
        if (leadingIcon != null) {
            row.addView(ImageView(context).apply {
                setImageDrawable(leadingIcon)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                layoutParams = LinearLayout.LayoutParams(context.dp(22).roundToInt(), context.dp(22).roundToInt()).apply {
                    marginEnd = context.dp(12).roundToInt()
                }
            })
        }
        val labels = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                rightMargin = context.dp(12).roundToInt()
            }
        }
        labels.addView(TextView(context).apply {
            text = title
            textSize = 16f
            setTextColor(HorizonChromeColors.INK)
            if (titleBold) typeface = Typeface.create("sans-serif", Typeface.BOLD)
        })
        if (!subtitle.isNullOrEmpty()) {
            labels.addView(TextView(context).apply {
                text = subtitle
                textSize = 13f
                setTextColor(HorizonChromeColors.MUTED_INK)
                setPadding(0, context.dp(3).roundToInt(), 0, 0)
            })
        }
        val toggle = buildSwitch(context, tag = switchTag, checked = checked).apply {
            if (switchContentDescription != null) contentDescription = switchContentDescription
        }
        if (onCheckedChange != null) {
            toggle.setOnCheckedChangeListener { _, isChecked -> onCheckedChange(isChecked) }
        }
        row.addView(labels)
        row.addView(toggle)
        return HorizonToggleRow(row, toggle)
    }

    fun buildSectionLabel(context: Context, text: String): TextView = TextView(context).apply {
        this.text = text.uppercase(Locale.getDefault())
        setTextColor(HorizonChromeColors.PEACH)
        textSize = 13f
        typeface = android.graphics.Typeface.create("sans-serif", android.graphics.Typeface.BOLD)
        setPadding(0, context.dp(20).toInt(), 0, context.dp(8).toInt())
    }

    fun buildDivider(context: Context): View = View(context).apply {
        setBackgroundColor(HorizonChromeColors.DIVIDER)
        layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, context.dp(1f).toInt())
    }

    fun buildFlatRow(
        context: Context,
        title: String,
        subtitle: String? = null,
        leadingIcon: Drawable? = null,
        trailingText: String? = null,
        trailingColor: Int = HorizonChromeColors.PEACH,
        showChevron: Boolean = false,
        showBottomDivider: Boolean = true,
        tag: String? = null,
        horizontalPaddingDp: Int = 0,
        onClick: (() -> Unit)? = null,
    ): LinearLayout {
        val row = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(context.dp(horizontalPaddingDp).toInt(), context.dp(11).toInt(), context.dp(horizontalPaddingDp).toInt(), context.dp(11).toInt())
            minimumHeight = context.dp(52).toInt()
            setBackgroundColor(HorizonChromeColors.CANVAS)
            this.tag = tag
            if (onClick != null) {
                isClickable = true
                isFocusable = true
                accessibilityDelegate = buttonRoleDelegate
                setOnClickListener { onClick() }
                background = ripple(context, roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f))
            }
        }
        if (leadingIcon != null) {
            row.addView(ImageView(context).apply {
                setImageDrawable(leadingIcon)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                layoutParams = LinearLayout.LayoutParams(context.dp(24).toInt(), context.dp(24).toInt()).apply { rightMargin = context.dp(14).toInt() }
            })
        }
        val labels = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL; layoutParams = LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f) }
        labels.addView(TextView(context).apply { text = title; textSize = 16f; setTextColor(HorizonChromeColors.INK) })
        if (!subtitle.isNullOrEmpty()) labels.addView(TextView(context).apply { text = subtitle; textSize = 13f; setTextColor(HorizonChromeColors.MUTED_INK); setPadding(0, context.dp(3).toInt(), 0, 0) })
        row.addView(labels)
        trailingText?.let { row.addView(TextView(context).apply { text = it; textSize = 14f; setTextColor(trailingColor) }) }
        if (showChevron) {
            row.addView(ImageView(context).apply {
                setImageDrawable(CutoutIcon(CutoutSymbol.CHEVRON, 0xFF9D95AE.toInt()))
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                layoutParams = LinearLayout.LayoutParams(context.dp(16).toInt(), context.dp(16).toInt()).apply {
                    leftMargin = context.dp(10).toInt()
                }
            })
        }
        if (showBottomDivider) applyBottomHairline(row)
        return row
    }

    /** Styles a [Switch] to match the Horizon 43x26dp pill toggle while keeping a 48dp touch height. */
    fun applyHorizonSwitchStyle(toggle: Switch, context: Context) {
        val trackW = context.dp(43).roundToInt()
        val trackH = context.dp(26).roundToInt()
        val thumbSize = context.dp(20).roundToInt()
        val thumbInset = context.dp(3).roundToInt()
        val trackRadius = context.dp(13f)
        val checkedState = intArrayOf(android.R.attr.state_checked)
        val defaultState = intArrayOf()

        fun pillTrack(color: Int) = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = trackRadius
            setSize(trackW, trackH)
            setColor(color)
        }
        fun circleThumb(color: Int) = LayerDrawable(
            arrayOf(
                GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setSize(thumbSize, thumbSize)
                    setColor(color)
                },
            ),
        ).apply {
            setLayerInset(0, thumbInset, thumbInset, thumbInset, thumbInset)
        }

        toggle.trackDrawable = StateListDrawable().apply {
            addState(checkedState, pillTrack(HorizonChromeColors.PEACH))
            addState(defaultState, pillTrack(0xFF50495C.toInt()))
        }
        toggle.thumbDrawable = StateListDrawable().apply {
            addState(checkedState, circleThumb(0xFF221826.toInt()))
            addState(defaultState, circleThumb(Color.WHITE))
        }
        toggle.trackTintList = null
        toggle.thumbTintList = null
        toggle.background = null
        toggle.stateListAnimator = null
        toggle.showText = false
        toggle.splitTrack = false
        toggle.thumbTextPadding = 0
        toggle.switchMinWidth = trackW
        toggle.minWidth = trackW
        val touchH = context.dp(48).roundToInt()
        toggle.minHeight = touchH
        toggle.minimumHeight = touchH
        toggle.gravity = Gravity.CENTER_VERTICAL
    }

    fun buildInfoBox(context: Context, text: String, tag: String? = null): TextView = TextView(context).apply {
        this.text = text; this.tag = tag; textSize = 14f; setTextColor(HorizonChromeColors.MUTED_INK)
        setPadding(context.dp(14).toInt(), context.dp(14).toInt(), context.dp(14).toInt(), context.dp(14).toInt())
        background = roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
    }

    fun applyBottomHairline(
        view: View,
        color: Int = HorizonChromeColors.DIVIDER,
        thicknessDp: Float = 1f,
    ) {
        view.foreground = BottomHairlineDrawable(color, view.context.dp(thicknessDp))
    }

    fun applyChipStyle(
        view: TextView,
        fillColor: Int = HorizonChromeColors.INFO_CARD_FILL,
        textColor: Int = HorizonChromeColors.PEACH,
        radiusDp: Float = 18f,
        horizontalPaddingDp: Int = 12,
        verticalPaddingDp: Int = 8,
    ) {
        view.setTextColor(textColor)
        view.background = roundedDrawable(view.context, fillColor, radiusDp = radiusDp)
        view.setPadding(
            view.context.dp(horizontalPaddingDp).roundToInt(),
            view.context.dp(verticalPaddingDp).roundToInt(),
            view.context.dp(horizontalPaddingDp).roundToInt(),
            view.context.dp(verticalPaddingDp).roundToInt(),
        )
    }

    fun buildPairRow(
        context: Context,
        label: String,
        value: String,
        valueColor: Int = HorizonChromeColors.PEACH,
        valueBold: Boolean = true,
        minHeightDp: Int = 50,
        showBottomDivider: Boolean = true,
        tag: String? = null,
    ): LinearLayout = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = context.dp(minHeightDp).roundToInt()
        setPadding(0, context.dp(10).roundToInt(), 0, context.dp(10).roundToInt())
        if (tag != null) this.tag = tag
        if (showBottomDivider) applyBottomHairline(this)
        addView(
            TextView(context).apply {
                text = label
                textSize = 15f
                setTextColor(HorizonChromeColors.MUTED_INK)
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = context.dp(12).roundToInt()
            },
        )
        addView(
            TextView(context).apply {
                text = value
                textSize = 15f
                setTextColor(valueColor)
                if (valueBold) typeface = Typeface.create("sans-serif", Typeface.BOLD)
            },
        )
    }

    fun buildInputField(
        context: Context,
        hint: String,
        initialValue: String = "",
        tag: String? = null,
        verticalPaddingDp: Int = 0,
        singleLine: Boolean = true,
        radiusDp: Float = 12f,
    ): EditText = EditText(context).apply {
        this.hint = hint; setText(initialValue); this.tag = tag
        setTextColor(HorizonChromeColors.INK); setHintTextColor(0xFF9B8FA3.toInt()); textSize = 16f
        isSingleLine = singleLine
        minHeight = context.dp(48).toInt()
        val vp = context.dp(verticalPaddingDp).roundToInt()
        setPadding(context.dp(14).toInt(), vp, context.dp(14).toInt(), vp)
        background = roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, radiusDp, 1f)
    }

    fun buildSegmentedBar(context: Context, items: List<String>, selectedIndex: Int, onSelect: (Int) -> Unit): LinearLayout {
        val bar = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER; setPadding(context.dp(4).toInt(), context.dp(4).toInt(), context.dp(4).toInt(), context.dp(4).toInt()); background = roundedDrawable(context, HorizonChromeColors.SEGMENTED_TRACK, radiusDp = 24f) }
        items.forEachIndexed { index, label ->
            val item = TextView(context).apply {
                text = label; gravity = Gravity.CENTER; textSize = 14f; setTextColor(HorizonChromeColors.INK)
                minimumHeight = context.dp(44).toInt()
                setPadding(context.dp(12).toInt(), context.dp(10).toInt(), context.dp(12).toInt(), context.dp(10).toInt())
                if (index == selectedIndex) background = roundedDrawable(context, HorizonChromeColors.SEGMENTED_ACTIVE, radiusDp = 20f)
                isClickable = true; isFocusable = true; setOnClickListener { onSelect(index) }
                layoutParams = LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            bar.addView(item)
        }
        return bar
    }

    fun buildVehicleIllustration(context: Context, kind: HorizonVehicleKind, color: Int = HorizonChromeColors.PEACH): HorizonVehicleIllustrationDrawable = HorizonVehicleIllustrationDrawable(kind, color)

    /** Applies the `#121019` Horizon canvas, typography, and button styling to a shown AlertDialog. */
    fun styleDialog(
        context: Context,
        dialog: AlertDialog,
        positiveColor: Int = HorizonChromeColors.PEACH,
        negativeColor: Int = HorizonChromeColors.MUTED_INK,
        hideTitlePanel: Boolean = false,
        hideButtonPanel: Boolean = false,
    ) {
        dialog.window?.setBackgroundDrawable(
            roundedDrawable(
                context,
                HorizonChromeColors.CANVAS,
                HorizonChromeColors.DIVIDER,
                radiusDp = 18f,
                strokeDp = 1f,
            ),
        )
        val topPanelId = context.resources.getIdentifier("topPanel", "id", "android")
        if (topPanelId != 0) {
            dialog.findViewById<View>(topPanelId)?.apply {
                if (hideTitlePanel) visibility = View.GONE else setBackgroundColor(HorizonChromeColors.CANVAS)
            }
        }
        val titleDividerId = context.resources.getIdentifier("titleDividerNoCustom", "id", "android")
        if (titleDividerId != 0) {
            dialog.findViewById<View>(titleDividerId)?.setBackgroundColor(HorizonChromeColors.DIVIDER)
        }
        val alertTitleId = context.resources.getIdentifier("alertTitle", "id", "android")
        if (alertTitleId != 0) {
            dialog.findViewById<TextView>(alertTitleId)?.setTextColor(HorizonChromeColors.INK)
        }
        val contentPanelId = context.resources.getIdentifier("contentPanel", "id", "android")
        if (contentPanelId != 0) {
            dialog.findViewById<View>(contentPanelId)?.setBackgroundColor(HorizonChromeColors.CANVAS)
        }
        dialog.findViewById<TextView>(android.R.id.message)?.setTextColor(HorizonChromeColors.MUTED_INK)
        val buttonPanelId = context.resources.getIdentifier("buttonPanel", "id", "android")
        if (buttonPanelId != 0) {
            dialog.findViewById<View>(buttonPanelId)?.apply {
                if (hideButtonPanel) visibility = View.GONE else setBackgroundColor(HorizonChromeColors.CANVAS)
            }
        }
        dialog.getButton(DialogInterface.BUTTON_POSITIVE)?.apply {
            isAllCaps = false
            setTextColor(positiveColor)
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            textSize = 15f
        }
        dialog.getButton(DialogInterface.BUTTON_NEGATIVE)?.apply {
            isAllCaps = false
            setTextColor(negativeColor)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            textSize = 15f
        }
        dialog.getButton(DialogInterface.BUTTON_NEUTRAL)?.apply {
            isAllCaps = false
            setTextColor(HorizonChromeColors.PEACH)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            textSize = 15f
        }
        dialog.listView?.let(::styleDialogList)
    }

    /** Creates, shows, and applies Horizon styling to an AlertDialog built with [builder]. */
    fun showStyledDialog(
        context: Context,
        builder: AlertDialog.Builder,
        positiveColor: Int = HorizonChromeColors.PEACH,
        negativeColor: Int = HorizonChromeColors.MUTED_INK,
        hideTitlePanel: Boolean = false,
        hideButtonPanel: Boolean = false,
        onCreate: ((AlertDialog) -> Unit)? = null,
        onShow: ((AlertDialog) -> Unit)? = null,
    ): AlertDialog = builder.create().also { dialog ->
        onCreate?.invoke(dialog)
        dialog.show()
        styleDialog(context, dialog, positiveColor, negativeColor, hideTitlePanel, hideButtonPanel)
        onShow?.invoke(dialog)
    }

    @Suppress("DiscouragedApi")
    internal fun resolveString(context: Context, name: String, fallback: String): String {
        val id = context.resources.getIdentifier(name, "string", context.packageName)
        return if (id != 0) context.getString(id) else fallback
    }

    internal fun vehicleKindLabelKey(kind: uniffi.cutout_mobile_ffi.MobileVehicleKindDto): String = when (kind) {
        uniffi.cutout_mobile_ffi.MobileVehicleKindDto.ELECTRIC_UNICYCLE -> "vesc.vehicle.electric_unicycle"
        uniffi.cutout_mobile_ffi.MobileVehicleKindDto.ONEWHEEL -> "vesc.vehicle.float"
        uniffi.cutout_mobile_ffi.MobileVehicleKindDto.EBIKE -> "vesc.vehicle.bike"
        uniffi.cutout_mobile_ffi.MobileVehicleKindDto.ESKATE -> "vesc.vehicle.skateboard"
        uniffi.cutout_mobile_ffi.MobileVehicleKindDto.SCOOTER -> "device.type.scooter"
        uniffi.cutout_mobile_ffi.MobileVehicleKindDto.EMOTO -> "device.type.emoto"
        uniffi.cutout_mobile_ffi.MobileVehicleKindDto.UNKNOWN -> "vesc.vehicle.unknown"
    }

    private fun styleDialogList(list: ListView) {
        list.setBackgroundColor(HorizonChromeColors.CANVAS)
        list.divider = ColorDrawable(HorizonChromeColors.DIVIDER)
        list.dividerHeight = list.context.dp(1).toInt().coerceAtLeast(1)
        fun styleChild(view: View) {
            (view as? TextView)?.setTextColor(HorizonChromeColors.INK)
            (view as? CheckedTextView)?.let { checked ->
                checked.checkMarkTintList = ColorStateList(
                    arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
                    intArrayOf(HorizonChromeColors.PEACH, HorizonChromeColors.MUTED_INK),
                )
            }
            if (view is ViewGroup) {
                for (i in 0 until view.childCount) styleChild(view.getChildAt(i))
            }
        }
        for (i in 0 until list.childCount) styleChild(list.getChildAt(i))
        list.setOnHierarchyChangeListener(object : ViewGroup.OnHierarchyChangeListener {
            override fun onChildViewAdded(parent: View?, child: View?) {
                if (child != null) styleChild(child)
            }

            override fun onChildViewRemoved(parent: View?, child: View?) = Unit
        })
    }

    internal val buttonRoleDelegate = object : View.AccessibilityDelegate() {
        override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            info.className = Button::class.java.name
        }
    }

    internal fun buttonRoleDelegate(selected: Boolean): View.AccessibilityDelegate = object : View.AccessibilityDelegate() {
        override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            info.className = Button::class.java.name
            info.isSelected = selected
        }
    }

    private fun button(context: Context, label: String, tag: String?, minHeight: Int, fill: Int, ink: Int, onClick: () -> Unit) = TextView(context).apply {
        text = label; this.tag = tag; gravity = Gravity.CENTER; textSize = 16f
        typeface = android.graphics.Typeface.create("sans-serif", android.graphics.Typeface.BOLD)
        setTextColor(ink); minimumHeight = context.dp(minHeight).toInt(); setPadding(context.dp(18).toInt(), 0, context.dp(18).toInt(), 0)
        background = ripple(context, roundedDrawable(context, fill, radiusDp = 14f)); isClickable = true; isFocusable = true; accessibilityDelegate = buttonRoleDelegate; setOnClickListener { onClick() }
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
    }
}

internal enum class HorizonVehicleKind { EUC, ONEWHEEL, SKATEBOARD, SCOOTER, E_BIKE, E_MOTO }

/** Simple scalable vehicle silhouette for picker and connection surfaces. */
internal class HorizonVehicleIllustrationDrawable(
    private val kind: HorizonVehicleKind,
    private val accent: Int = HorizonChromeColors.PEACH,
) : Drawable() {
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; color = accent }
    private val dark = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; color = HorizonChromeColors.ELEVATED_SURFACE }
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = 3f; strokeCap = Paint.Cap.ROUND; color = accent }
    private val framePath = Path()
    private val shapeRect = RectF()
    override fun draw(canvas: Canvas) {
        val b = bounds
        if (b.isEmpty) return
        val sx = b.width() / 100f; val sy = b.height() / 70f
        canvas.save(); canvas.translate(b.left.toFloat(), b.top.toFloat()); canvas.scale(sx, sy)
        fun wheel(x: Float, y: Float, r: Float) { canvas.drawCircle(x, y, r, dark); canvas.drawCircle(x, y, r - 3f, stroke) }
        when (kind) {
            HorizonVehicleKind.EUC -> { wheel(50f, 51f, 15f); shapeRect.set(35f, 8f, 65f, 48f); canvas.drawRoundRect(shapeRect, 12f, 12f, fill); shapeRect.set(40f, 14f, 60f, 37f); canvas.drawRoundRect(shapeRect, 8f, 8f, dark) }
            HorizonVehicleKind.ONEWHEEL -> { wheel(50f, 49f, 18f); shapeRect.set(13f, 34f, 87f, 43f); canvas.drawRoundRect(shapeRect, 5f, 5f, fill) }
            HorizonVehicleKind.SKATEBOARD -> { wheel(26f, 47f, 7f); wheel(74f, 47f, 7f); shapeRect.set(12f, 30f, 88f, 38f); canvas.drawRoundRect(shapeRect, 5f, 5f, fill) }
            HorizonVehicleKind.SCOOTER -> { wheel(28f, 54f, 9f); wheel(73f, 54f, 9f); shapeRect.set(23f, 43f, 77f, 48f); canvas.drawRoundRect(shapeRect, 2f, 2f, fill); canvas.drawLine(68f, 45f, 61f, 17f, stroke); canvas.drawLine(52f, 17f, 66f, 17f, stroke) }
            HorizonVehicleKind.E_BIKE, HorizonVehicleKind.E_MOTO -> {
                wheel(25f, 49f, 17f); wheel(76f, 49f, 17f)
                framePath.reset(); framePath.moveTo(25f,49f); framePath.lineTo(43f,27f); framePath.lineTo(57f,49f); framePath.lineTo(76f,49f); framePath.lineTo(57f,27f); framePath.lineTo(43f,27f)
                canvas.drawPath(framePath, stroke); canvas.drawLine(43f,27f,38f,19f,stroke); canvas.drawLine(33f,19f,43f,19f,stroke)
                if (kind == HorizonVehicleKind.E_MOTO) { shapeRect.set(47f, 24f, 63f, 38f); canvas.drawRoundRect(shapeRect, 5f, 5f, fill) }
            }
        }
        canvas.restore()
    }
    override fun setAlpha(alpha: Int) { fill.alpha = alpha; dark.alpha = alpha; stroke.alpha = alpha }
    override fun setColorFilter(colorFilter: android.graphics.ColorFilter?) { fill.colorFilter = colorFilter; dark.colorFilter = colorFilter; stroke.colorFilter = colorFilter }
    @Deprecated("Deprecated in Java") override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
}

internal class BottomHairlineDrawable(private val color: Int, private val thickness: Float) : Drawable() {
    private val paint = Paint()
    override fun draw(canvas: Canvas) { paint.color = color; canvas.drawRect(bounds.left.toFloat(), bounds.bottom - thickness, bounds.right.toFloat(), bounds.bottom.toFloat(), paint) }
    override fun setAlpha(alpha: Int) { paint.alpha = alpha }
    override fun setColorFilter(colorFilter: android.graphics.ColorFilter?) { paint.colorFilter = colorFilter }
    @Deprecated("Deprecated in Java") override fun getOpacity() = PixelFormat.TRANSLUCENT
}

private fun ripple(context: Context, content: Drawable, color: Int = 0x33FFF5E8): RippleDrawable = RippleDrawable(ColorStateList.valueOf(color), content, null)
private fun Context.dp(value: Int): Float = value * resources.displayMetrics.density
private fun Context.dp(value: Float): Float = value * resources.displayMetrics.density
