package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.ContextWrapper
import android.content.DialogInterface
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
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
import android.widget.TextView
import java.util.Locale

internal object HorizonChromeColors {
    const val CANVAS = HorizonTokens.CANVAS
    const val ELEVATED_SURFACE = HorizonTokens.CARD
    const val INPUT_FILL = 0xFF221C2D.toInt()
    const val INPUT_BORDER = 0xFF3B3147.toInt()
    const val SECONDARY_BUTTON_FILL = 0xFF261F33.toInt()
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
    style: HorizonHeaderStyle = HorizonHeaderStyle.ROOT,
    onBack: (() -> Unit)? = null,
    trailingAction: View? = null,
) : FrameLayout(context) {
    val titleView = TextView(context)
    val subtitleView = TextView(context)

    init {
        val minH = dp(if (style == HorizonHeaderStyle.ROOT) 168 else 124)
        minimumHeight = minH
        layoutParams = ViewGroup.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            if (style == HorizonHeaderStyle.ROOT) minH else ViewGroup.LayoutParams.WRAP_CONTENT,
        )
        val backdrop = HorizonHeaderBannerDrawable(context, style)
        background = backdrop

        val content = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(if (style == HorizonHeaderStyle.ROOT) 13 else 14), dp(20), dp(16))
        }
        val top = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(if (style == HorizonHeaderStyle.DETAIL) 48 else 34)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                if (style == HorizonHeaderStyle.DETAIL) ViewGroup.LayoutParams.WRAP_CONTENT else dp(34),
            )
        }
        if (style == HorizonHeaderStyle.ROOT) {
            top.addView(ImageView(context).apply {
                setImageDrawable(HorizonLogoDrawable())
                contentDescription = "Cutout"
                layoutParams = LinearLayout.LayoutParams(dp(27), dp(26))
            })
            top.addView(TextView(context).apply {
                text = "Cutout"
                setTextColor(HorizonChromeColors.INK)
                textSize = 15f
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                setPadding(dp(9), 0, 0, 0)
            })
            top.addView(View(context), LinearLayout.LayoutParams(0, 1, 1f))
            trailingAction?.let { top.addView(it) }
        } else if (style == HorizonHeaderStyle.DETAIL) {
            val backAction = onBack ?: context.findMainActivity()?.let { activity -> { activity.backFromHorizonHeader() } }
            top.addView(TextView(context).apply {
                text = "‹"
                textSize = 32f
                gravity = Gravity.CENTER
                setTextColor(HorizonChromeColors.MUTED_INK)
                contentDescription = context.getString(R.string.back)
                tag = "nested.back"
                isClickable = true
                isFocusable = true
                setOnClickListener { backAction?.invoke() }
                background = ripple(context, HorizonScreenChrome.roundedDrawable(context, Color.TRANSPARENT, Color.TRANSPARENT, 24f, 0f))
                layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
            })
        }
        content.addView(top)
        titleView.apply {
            text = title
            setTextColor(HorizonChromeColors.INK)
            textSize = if (style == HorizonHeaderStyle.ROOT) 30f else 28f
            typeface = android.graphics.Typeface.create("sans-serif", android.graphics.Typeface.BOLD)
            includeFontPadding = false
        }
        content.addView(titleView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(if (style == HorizonHeaderStyle.ROOT) 18 else 13)
        })
        subtitleView.apply {
            text = subtitle
            setTextColor(HorizonChromeColors.MUTED_INK)
            textSize = 14f
            includeFontPadding = false
        }
        content.addView(subtitleView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(5) })
        addView(content, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP))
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
    fun updateSubtitle(value: CharSequence) { subtitleView.text = value }

    private fun dp(value: Int) = (value * resources.displayMetrics.density).toInt()
}

internal class HorizonHeaderBannerDrawable(
    context: Context,
    style: HorizonHeaderStyle = HorizonHeaderStyle.ROOT,
) : Drawable() {
    private val backdrop = HorizonBackdropDrawable(context, showWarningWash = false)
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val bottomFade = Paint(Paint.ANTI_ALIAS_FLAG)
    private val dimmer = if (style == HorizonHeaderStyle.DETAIL) 0x440A0710 else 0x1A0A0710
    private var fadeShader: android.graphics.LinearGradient? = null
    private var fadeLeft = 0
    private var fadeTop = 0
    private var fadeWidth = 0
    private var fadeHeight = 0

    override fun onBoundsChange(bounds: android.graphics.Rect) {
        super.onBoundsChange(bounds)
        if (fadeLeft == bounds.left && fadeTop == bounds.top &&
            fadeWidth == bounds.width() && fadeHeight == bounds.height()
        ) return
        fadeLeft = bounds.left
        fadeTop = bounds.top
        fadeWidth = bounds.width()
        fadeHeight = bounds.height()
        val height = bounds.height().toFloat()
        fadeShader = if (bounds.isEmpty) null else android.graphics.LinearGradient(
            0f, bounds.top + height * .48f, 0f, bounds.bottom.toFloat(),
            intArrayOf(0x00121019, HorizonChromeColors.CANVAS), null, android.graphics.Shader.TileMode.CLAMP,
        )
    }

    override fun draw(canvas: Canvas) {
        backdrop.bounds = bounds
        backdrop.draw(canvas)
        val h = bounds.height().toFloat()
        paint.color = dimmer
        canvas.drawRect(bounds, paint)
        bottomFade.shader = fadeShader
        canvas.drawRect(bounds.left.toFloat(), bounds.top + h * .48f, bounds.right.toFloat(), bounds.bottom.toFloat(), bottomFade)
        bottomFade.shader = null
    }
    override fun setAlpha(alpha: Int) { paint.alpha = alpha }
    override fun setColorFilter(colorFilter: android.graphics.ColorFilter?) { paint.colorFilter = colorFilter }
    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.OPAQUE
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

    fun buildPrimaryButton(context: Context, label: String, tag: String? = null, minHeightDp: Int = 56, onClick: () -> Unit): TextView = button(context, label, tag, minHeightDp, HorizonChromeColors.PEACH, HorizonChromeColors.BANNER_INK, onClick)
    fun buildSecondaryButton(context: Context, label: String, tag: String? = null, minHeightDp: Int = 52, onClick: () -> Unit): TextView = button(context, label, tag, minHeightDp, HorizonChromeColors.SECONDARY_BUTTON_FILL, HorizonChromeColors.INK, onClick)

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

    fun buildFlatRow(context: Context, title: String, subtitle: String? = null, leadingIcon: Drawable? = null, trailingText: String? = null, trailingColor: Int = HorizonChromeColors.PEACH, showChevron: Boolean = false, showBottomDivider: Boolean = true, tag: String? = null, onClick: (() -> Unit)? = null): LinearLayout {
        val row = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(context.dp(16).toInt(), context.dp(11).toInt(), context.dp(16).toInt(), context.dp(11).toInt())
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
            row.addView(TextView(context).apply {
                text = "›"
                textSize = 24f
                setTextColor(HorizonChromeColors.MUTED_INK)
                setPadding(context.dp(10).toInt(), 0, 0, 0)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            })
        }
        if (showBottomDivider) row.foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, context.dp(1f))
        return row
    }

    fun buildInfoBox(context: Context, text: String, tag: String? = null): TextView = TextView(context).apply {
        this.text = text; this.tag = tag; textSize = 14f; setTextColor(HorizonChromeColors.MUTED_INK)
        setPadding(context.dp(14).toInt(), context.dp(14).toInt(), context.dp(14).toInt(), context.dp(14).toInt())
        background = roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
    }

    fun buildInputField(context: Context, hint: String, initialValue: String = "", tag: String? = null): EditText = EditText(context).apply {
        this.hint = hint; setText(initialValue); this.tag = tag
        setTextColor(HorizonChromeColors.INK); setHintTextColor(0xFF9B8FA3.toInt()); textSize = 16f
        minHeight = context.dp(48).toInt(); setPadding(context.dp(14).toInt(), 0, context.dp(14).toInt(), 0)
        background = roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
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
            dialog.findViewById<View>(buttonPanelId)?.setBackgroundColor(HorizonChromeColors.CANVAS)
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
    ): AlertDialog = builder.create().also { dialog ->
        dialog.show()
        styleDialog(context, dialog, positiveColor, negativeColor, hideTitlePanel)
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

    private val buttonRoleDelegate = object : View.AccessibilityDelegate() {
        override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            info.className = Button::class.java.name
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
