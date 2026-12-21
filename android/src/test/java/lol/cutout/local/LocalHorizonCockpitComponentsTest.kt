package lol.cutout.local

import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.view.View
import lol.cutout.HorizonWarningBadgeView
import lol.cutout.HorizonAlertLevel
import lol.cutout.HorizonBackdropDrawable
import lol.cutout.HorizonChargingArcView
import lol.cutout.HorizonHeadroomView
import lol.cutout.HorizonPowerFlowView
import lol.cutout.HorizonTokens
import lol.cutout.HorizonWarningBadge
import lol.cutout.HorizonWarningEdgeView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowFreshnessDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowStateDto
import uniffi.cutout_mobile_ffi.MobileHorizonWarningSeverityDto
import uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto
import java.util.Locale
import kotlin.math.roundToInt

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalHorizonCockpitComponentsTest {

    @Test
    fun warningBadgeWrapsFullGuidanceAtLargeTextSize() {
        val app = RuntimeEnvironment.getApplication()
        val config = Configuration(app.resources.configuration).apply { fontScale = 2f }
        val badge = HorizonWarningBadgeView(app.createConfigurationContext(config))
        val guidance = "Controller hot · Reduce acceleration and allow the controller to cool"
        badge.updateHorizon(guidance, MobileHorizonWarningSeverityDto.CRITICAL)
        badge.measure(
            View.MeasureSpec.makeMeasureSpec(320, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
        )
        badge.layout(0, 0, badge.measuredWidth, badge.measuredHeight)
        assertEquals(guidance, badge.text.toString())
        assertEquals(guidance, badge.contentDescription.toString())
        assertTrue("Warnings must wrap rather than truncate at large text sizes", badge.lineCount > 1)
        assertNull(badge.ellipsize)
    }

    @Test
    fun alarmOverridesDeviceCautionUntilTheMarginRecovers() {
        val context = RuntimeEnvironment.getApplication()
        fun badge(margin: HorizonAlertLevel, missing: Boolean = false) = HorizonWarningBadge.resolve(
            context, missing, margin, "Power limited", MobileHorizonWarningSeverityDto.CAUTION,
        )
        val alarm = checkNotNull(badge(HorizonAlertLevel.ALARM))
        assertEquals(HorizonAlertLevel.ALARM, alarm.level)
        assertEquals(context.getString(lol.cutout.R.string.ride_cockpit_headroom_alarm), alarm.message)
        assertEquals("Power limited", badge(HorizonAlertLevel.NONE)?.message)
        assertEquals(HorizonAlertLevel.CAUTION, badge(HorizonAlertLevel.STALE)?.level)
        assertNull(badge(HorizonAlertLevel.ALARM, missing = true))
    }

    @Test
    fun warningPlateAndEdgeKeepRoundedShapeAcrossSeverityAndRecovery() {
        val context = RuntimeEnvironment.getApplication()
        val banner = HorizonWarningBadgeView(context)

        banner.updateHorizon("Controller warm · 72°C", Color.rgb(255, 189, 96))
        assertPill(banner, 17f * context.resources.displayMetrics.density)
        banner.updateHorizon("Controller hot · 89°C", Color.rgb(255, 118, 107))
        assertPill(banner, 17f * context.resources.displayMetrics.density)
        banner.updateHorizon(null, Color.TRANSPARENT)
        assertEquals(View.GONE, banner.visibility)

        val edge = HorizonWarningEdgeView(context)
        edge.setAlertLevel(HorizonAlertLevel.CAUTION)
        assertRoundedEdge(edge, HorizonAlertLevel.CAUTION)
        edge.setAlertLevel(HorizonAlertLevel.ALARM)
        assertRoundedEdge(edge, HorizonAlertLevel.ALARM)
        edge.setAlertLevel(HorizonAlertLevel.NONE)
        assertEquals(View.GONE, edge.visibility)
    }

    @Test
    fun typedWarningSeveritySelectsHorizonColorAndMissingWarningHidesPlate() {
        val context = RuntimeEnvironment.getApplication()
        val banner = HorizonWarningBadgeView(context)

        banner.updateHorizon("Controller warm · 72°C", MobileHorizonWarningSeverityDto.CAUTION)
        assertEquals(HorizonTokens.WARNING_CAUTION, checkNotNull((banner.background as GradientDrawable).color).defaultColor)
        assertEquals(View.VISIBLE, banner.visibility)

        banner.updateHorizon("Controller hot · 89°C", MobileHorizonWarningSeverityDto.CRITICAL)
        assertEquals(HorizonTokens.WARNING_ALARM, checkNotNull((banner.background as GradientDrawable).color).defaultColor)
        assertEquals(View.VISIBLE, banner.visibility)

        banner.updateHorizon(null, MobileHorizonWarningSeverityDto.CAUTION)
        assertEquals(View.GONE, banner.visibility)
        banner.updateHorizon(" ", MobileHorizonWarningSeverityDto.CRITICAL)
        assertEquals(View.GONE, banner.visibility)
        banner.updateHorizon("Stale warning input", null)
        assertEquals(View.GONE, banner.visibility)
    }

    @Test
    fun warningAccessibilityAndEdgeDecorativeSemanticsAreExplicit() {
        val context = RuntimeEnvironment.getApplication()
        val banner = HorizonWarningBadgeView(context)

        assertEquals(View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE, banner.accessibilityLiveRegion)

        banner.updateHorizon("Controller hot · 89°C", MobileHorizonWarningSeverityDto.CRITICAL)
        assertEquals("Controller hot · 89°C", banner.contentDescription)
        assertEquals(View.VISIBLE, banner.visibility)

        banner.updateHorizon(null, MobileHorizonWarningSeverityDto.CRITICAL)
        assertNull(banner.contentDescription)
        assertEquals(View.GONE, banner.visibility)

        val edge = HorizonWarningEdgeView(context)
        assertFalse(edge.isClickable)
        assertFalse(edge.isFocusable)
        assertEquals(View.IMPORTANT_FOR_ACCESSIBILITY_NO, edge.importantForAccessibility)
        assertEquals(View.GONE, edge.visibility)

        edge.setAlertLevel(HorizonAlertLevel.CAUTION)
        assertEquals(View.VISIBLE, edge.visibility)
        assertEquals(View.IMPORTANT_FOR_ACCESSIBILITY_NO, edge.importantForAccessibility)
        edge.setAlertLevel(HorizonAlertLevel.NONE)
        assertEquals(View.GONE, edge.visibility)
    }

    @Test
    fun powerFlowHeadroomAndChargingAccessibilityUseSpanishResources() {
        val base = RuntimeEnvironment.getApplication()
        val configuration = Configuration(base.resources.configuration).apply { setLocale(Locale("es")) }
        val context = base.createConfigurationContext(configuration)

        val flow = HorizonPowerFlowView(context)
        flow.update(powerFlow(MobileHorizonPowerFlowStateDto.DRAW), "420 W")
        assertEquals("Potencia →, 420 W", flow.contentDescription.toString())
        flow.update(powerFlow(MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION), "—")
        assertEquals("Potencia, —, Flujo no disponible", flow.contentDescription.toString())
        flow.update(null, "—", signalLost = true)
        assertEquals("Potencia, —, Señal perdida", flow.contentDescription.toString())

        val headroom = HorizonHeadroomView(context)
        headroom.update(450, 200, HorizonAlertLevel.NONE, stale = false)
        assertEquals("Margen PWM 45%, alarma al 20%", headroom.contentDescription.toString())
        headroom.update(null, 200, HorizonAlertLevel.STALE, stale = true)
        assertEquals("Margen PWM no disponible", headroom.contentDescription.toString())

        val charging = HorizonChargingArcView(context)
        charging.setProgress(68, "Cargando")
        assertEquals("Cargando, 68%", charging.contentDescription.toString())
        assertEquals(View.IMPORTANT_FOR_ACCESSIBILITY_YES, charging.importantForAccessibility)
        charging.setProgress(null, "Cargando")
        assertEquals("Cargando, No disponible", charging.contentDescription.toString())
    }

    @Test
    fun decorativeAnimationsDoNotStartForDetachedComponentsAndLargeTextDrawsSafely() {
        val app = RuntimeEnvironment.getApplication()
        val configuration = Configuration(app.resources.configuration).apply { fontScale = 2f }
        val context = app.createConfigurationContext(configuration)

        val backdrop = HorizonBackdropDrawable(context)
        backdrop.setFootpadRidge(null, engaged = true)
        backdrop.setOperatingVisuals(
            moving = false,
            charging = false,
            percent = null,
            sparkActive = false,
            offline = false,
            restoredTrigger = true,
        )
        assertNull(privateField(backdrop, "padGlowAnimator"))
        assertNull(privateField(backdrop, "saturationAnimator"))

        val charging = HorizonChargingArcView(context)
        charging.setProgress(20, "Charging")
        charging.setProgress(68, "Charging")
        assertNull(privateField(charging, "progressAnimator"))
        charging.layout(0, 0, 100, 80)
        charging.draw(Canvas(Bitmap.createBitmap(100, 80, Bitmap.Config.ARGB_8888)))

        val flow = HorizonPowerFlowView(context)
        flow.update(
            powerFlow(MobileHorizonPowerFlowStateDto.DRAW).copy(normalizedMagnitudePermille = 500.toUShort()),
            "12345 W",
        )
        assertNull(privateField(flow, "flowAnimator"))
        flow.layout(0, 0, 72, 92)
        flow.draw(Canvas(Bitmap.createBitmap(72, 92, Bitmap.Config.ARGB_8888)))
        assertTrue(flow.contentDescription.toString().startsWith("Power →, 12345 W"))
        val numberPaint = privateField(flow, "numPaint") as android.graphics.Paint
        val unitPaint = privateField(flow, "unitPaint") as android.graphics.Paint
        val labelPaint = privateField(flow, "labelPaint") as android.graphics.Paint
        val summary = privateField(flow, "summary") as String
        assertTrue(numberPaint.measureText("12345") + unitPaint.measureText("W") <= flow.width)
        assertTrue(
            "Label should ellipsize to fit width",
            labelPaint.measureText(ellipsizedSummary(summary, labelPaint, flow.width.toFloat())) <= flow.width,
        )
    }

    @Test
    fun chargeAndRecoveryAdvanceThroughUpdatesAndStopOnLoss() {
        val host = org.robolectric.Robolectric.buildActivity(android.app.Activity::class.java).setup()
        val owner = View(host.get())
        val backdrop = HorizonBackdropDrawable(host.get())
        fun animator(name: String) = privateField(backdrop, name) as? android.animation.ValueAnimator
        fun update(percent: Int? = 68, offline: Boolean = false, restored: Boolean = false) {
            backdrop.setOperatingVisuals(
                moving = false, charging = !offline, percent = percent, sparkActive = !offline,
                offline = offline, restoredTrigger = restored,
            )
        }
        try {
            owner.background = backdrop
            host.get().setContentView(owner)
            host.visible()
            update()
            update(100)
            val charge = checkNotNull(animator("chargeAnimator"))
            assertEquals(450L, charge.duration)
            charge.currentPlayTime = 225
            assertEquals(0.899f, privateField(backdrop, "animatedChargeFrac") as Float, 0.002f)
            update(offline = true)
            assertNull(animator("chargeAnimator"))
            assertEquals(0.16f, privateField(backdrop, "colorSaturation") as Float, 0.001f)
            update(restored = true)
            val recovery = checkNotNull(animator("saturationAnimator"))
            assertEquals(450L, recovery.duration)
            recovery.currentPlayTime = 225
            update(restored = true)
            update()
            assertTrue(recovery === animator("saturationAnimator"))
            assertEquals(0.735f, privateField(backdrop, "colorSaturation") as Float, 0.002f)
            update(offline = true)
            assertNull(animator("saturationAnimator"))
        } finally {
            backdrop.release()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun powerPulseReachesPeakThenFadesAndStopsOnInvalidation() {
        val host = org.robolectric.Robolectric.buildActivity(android.app.Activity::class.java).setup()
        val flow = HorizonPowerFlowView(host.get())
        fun animator() = privateField(flow, "flowAnimator") as? android.animation.ValueAnimator
        try {
            host.get().setContentView(flow)
            host.visible()
            val draw = powerFlow(MobileHorizonPowerFlowStateDto.DRAW, 600)
            flow.update(draw, "1.8 kW")
            val pulse = checkNotNull(animator())
            assertEquals(1_700L, pulse.duration)
            pulse.currentPlayTime = 510L
            assertEquals(1f, privateField(flow, "flowPulseOpacity") as Float, 0.01f)
            pulse.currentPlayTime = 850L
            assertEquals(0.525f, privateField(flow, "flowPulseProgress") as Float, 0.01f)
            pulse.currentPlayTime = 1_650L
            assertTrue((privateField(flow, "flowPulseOpacity") as Float) < 0.03f)
            flow.update(draw, "1.7 kW")
            assertTrue(pulse === animator())
            flow.update(powerFlow(MobileHorizonPowerFlowStateDto.REGEN, 300), "−450 W")
            assertFalse(pulse.isStarted)
            assertTrue(checkNotNull(animator()) !== pulse)
            flow.update(draw, "1.8 kW", signalLost = true)
            assertNull(animator())
            flow.update(draw, "1.8 kW")
            assertTrue(checkNotNull(animator()).isStarted)
            flow.visibility = View.INVISIBLE
            assertNull(animator())
            flow.visibility = View.VISIBLE
            flow.update(powerFlow(MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION), "1.8 kW")
            assertNull(animator())
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun powerFlowAccessibilityKeepsEnglishLabels() {
        val context = RuntimeEnvironment.getApplication()
        val flow = HorizonPowerFlowView(context)
        flow.update(powerFlow(MobileHorizonPowerFlowStateDto.REGEN), "−640 W")
        assertEquals("← Regen, −640 W", flow.contentDescription.toString())
        flow.update(powerFlow(MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION), "2.84 kW")
        assertEquals("Power, 2.84 kW, Flow unavailable", flow.contentDescription.toString())
    }

    @Test
    fun powerFlowDrawIdleAndRegenExtendFromZeroInTheCorrectDirection() {
        val context = RuntimeEnvironment.getApplication()
        val density = context.resources.displayMetrics.density
        val width = (96 * density).roundToInt()
        val height = (96 * density).roundToInt()
        val trackY = trackCenterY(height, density)
        val leftX = (width * 0.25f).roundToInt()
        val rightX = (width * 0.75f).roundToInt()
        val centerX = width / 2

        val fillSampleY = trackY - (3f * density).roundToInt() // inside 4dp track, outside 3dp pulse stroke
        val drawFillX = (centerX + rightX) / 2
        val regenFillX = (leftX + centerX) / 2

        val draw = renderPowerFlow(
            context = context,
            width = width,
            height = height,
            value = powerFlow(MobileHorizonPowerFlowStateDto.DRAW, magnitudePermille = 700),
            text = "420 W",
        )
        assertColorAt(draw.bitmap, drawFillX, fillSampleY, DRAW_COLOR, "draw should extend right of zero")
        assertColorAt(draw.bitmap, leftX, trackY, HorizonTokens.TRACK, "draw should not fill left of zero")
        assertColorAt(draw.bitmap, centerX, trackY, HorizonTokens.INK, "draw should keep zero marker")

        val idle = renderPowerFlow(
            context = context,
            width = width,
            height = height,
            value = powerFlow(MobileHorizonPowerFlowStateDto.IDLE, magnitudePermille = 700),
            text = "120 W",
        )
        assertColorAt(idle.bitmap, drawFillX, fillSampleY, DRAW_COLOR, "idle draw should extend right of zero")
        assertColorAt(idle.bitmap, leftX, trackY, HorizonTokens.TRACK, "idle draw should not fill left of zero")
        assertColorAt(idle.bitmap, centerX, trackY, HorizonTokens.INK, "idle draw should keep zero marker")

        val regen = renderPowerFlow(
            context = context,
            width = width,
            height = height,
            value = powerFlow(MobileHorizonPowerFlowStateDto.REGEN, magnitudePermille = 700),
            text = "−640 W",
        )
        assertColorAt(regen.bitmap, regenFillX, fillSampleY, REGEN_COLOR, "regen should extend left of zero")
        assertColorAt(regen.bitmap, rightX, trackY, HorizonTokens.TRACK, "regen should not fill right of zero")
        assertColorAt(regen.bitmap, centerX, trackY, HorizonTokens.INK, "regen should keep zero marker")
    }

    @Test
    fun powerFlowMeasuredZeroShowsOnlyMarkerAndUnavailableStatesDoNotFakeZero() {
        val context = RuntimeEnvironment.getApplication()
        val density = context.resources.displayMetrics.density
        val width = (96 * density).roundToInt()
        val height = (96 * density).roundToInt()
        val trackY = trackCenterY(height, density)
        val leftX = (width * 0.25f).roundToInt()
        val rightX = (width * 0.75f).roundToInt()
        val centerX = width / 2

        val coasting = renderPowerFlow(
            context = context,
            width = width,
            height = height,
            value = powerFlow(MobileHorizonPowerFlowStateDto.COASTING, magnitudePermille = 0),
            text = "0 W",
        )
        assertColorAt(coasting.bitmap, centerX, trackY, HorizonTokens.INK, "coasting should keep zero marker")
        assertColorAt(coasting.bitmap, leftX, trackY, HorizonTokens.TRACK, "coasting should not fill left")
        assertColorAt(coasting.bitmap, rightX, trackY, HorizonTokens.TRACK, "coasting should not fill right")

        val stopped = renderPowerFlow(
            context = context,
            width = width,
            height = height,
            value = powerFlow(MobileHorizonPowerFlowStateDto.STOPPED_ZERO, magnitudePermille = 0),
            text = "0 W",
        )
        assertColorAt(stopped.bitmap, centerX, trackY, HorizonTokens.INK, "stopped should keep zero marker")
        assertColorAt(stopped.bitmap, leftX, trackY, HorizonTokens.TRACK, "stopped should not fill left")
        assertColorAt(stopped.bitmap, rightX, trackY, HorizonTokens.TRACK, "stopped should not fill right")

        val unknown = renderPowerFlow(
            context = context,
            width = width,
            height = height,
            value = powerFlow(MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION, magnitudePermille = 0),
            text = "—",
        )
        assertMeasuredRailAbsent(unknown.bitmap, centerX, leftX, rightX, trackY, "unknown direction")

        val unavailable = renderPowerFlow(
            context = context,
            width = width,
            height = height,
            value = powerFlow(MobileHorizonPowerFlowStateDto.UNAVAILABLE, magnitudePermille = 0),
            text = "—",
        )
        assertMeasuredRailAbsent(unavailable.bitmap, centerX, leftX, rightX, trackY, "unavailable")

        val lost = renderPowerFlow(
            context = context,
            width = width,
            height = height,
            value = null,
            text = "—",
            signalLost = true,
        )
        assertMeasuredRailAbsent(lost.bitmap, centerX, leftX, rightX, trackY, "signal lost")
        assertEquals("Power, —, Signal lost", lost.view.contentDescription.toString())
    }

    private fun assertPill(banner: HorizonWarningBadgeView, expectedRadius: Float) {
        assertEquals(View.VISIBLE, banner.visibility)
        assertTrue(banner.background is GradientDrawable)
        assertEquals(expectedRadius, (banner.background as GradientDrawable).cornerRadius, 0.1f)
        assertTrue(banner.text.toString().isNotBlank())
        assertTrue(banner.contentDescription.toString().isNotBlank())
    }

    private fun assertRoundedEdge(edge: HorizonWarningEdgeView, level: HorizonAlertLevel) {
        val bitmap = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888)
        edge.layout(0, 0, bitmap.width, bitmap.height)
        edge.setAlertLevel(level)
        edge.draw(Canvas(bitmap))
        assertEquals(Color.TRANSPARENT, bitmap.getPixel(0, 0))
        assertFalse("Expected the middle of the rounded top edge to be painted", bitmap.getPixel(50, 0) == Color.TRANSPARENT)
    }

    private fun assertMeasuredRailAbsent(
        bitmap: Bitmap,
        centerX: Int,
        leftX: Int,
        rightX: Int,
        trackY: Int,
        label: String,
    ) {
        val center = bitmap.getPixel(centerX, trackY)
        val left = bitmap.getPixel(leftX, trackY)
        val right = bitmap.getPixel(rightX, trackY)
        assertNotEquals("Expected $label to avoid measured-zero center tick", HorizonTokens.INK, center)
        assertNotEquals("Expected $label to avoid measured rail on left", HorizonTokens.TRACK, left)
        assertNotEquals("Expected $label to avoid measured rail on right", HorizonTokens.TRACK, right)
        assertNotEquals("Expected $label to avoid draw fill on right", DRAW_COLOR, right)
        assertNotEquals("Expected $label to avoid regen fill on left", REGEN_COLOR, left)
        assertNotEquals("Expected $label to avoid draw fill on left", DRAW_COLOR, left)
        assertNotEquals("Expected $label to avoid regen fill on right", REGEN_COLOR, right)
    }

    private fun assertColorAt(bitmap: Bitmap, x: Int, y: Int, expected: Int, message: String) {
        assertEquals(message, expected, bitmap.getPixel(x, y))
    }

    private fun ellipsizedSummary(text: String, paint: android.graphics.Paint, maxWidth: Float): String {
        if (paint.measureText(text) <= maxWidth) return text
        val ellipsis = "…"
        if (paint.measureText(ellipsis) >= maxWidth) return ""
        var end = text.length
        while (end > 0 && paint.measureText(text.substring(0, end) + ellipsis) > maxWidth) end--
        return text.substring(0, end).trimEnd() + ellipsis
    }

    private fun renderPowerFlow(
        context: android.content.Context,
        width: Int,
        height: Int,
        value: MobileHorizonPowerFlowDto?,
        text: String,
        signalLost: Boolean = false,
    ): RenderedPowerFlow {
        val view = HorizonPowerFlowView(context)
        view.update(value, text, signalLost = signalLost)
        view.layout(0, 0, width, height)
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        view.draw(Canvas(bitmap))
        return RenderedPowerFlow(view, bitmap)
    }

    private fun trackCenterY(height: Int, density: Float): Int {
        // The rail is centered on the 18dp zero tick at the bottom of the instrument.
        return (height - 9f * density).roundToInt()
    }

    private fun powerFlow(
        state: MobileHorizonPowerFlowStateDto,
        magnitudePermille: Int = 0,
    ) = MobileHorizonPowerFlowDto(
        powerMilliwatts = null,
        powerSource = null,
        powerDomain = MobilePowerMeasurementDomainDto.UNKNOWN,
        powerObservedAtMs = null,
        batteryCurrentObservedAtMs = null,
        batteryCurrent = null,
        voltageObservedAtMs = null,
        speedObservedAtMs = null,
        powerFreshness = MobileHorizonPowerFlowFreshnessDto.UNAVAILABLE,
        currentFreshness = MobileHorizonPowerFlowFreshnessDto.UNAVAILABLE,
        displayUnit = null,
        normalizedMagnitudePermille = magnitudePermille.toUShort(),
        scaleBasisMilliwatts = 0u,
        state = state,
    )

    private fun privateField(target: Any, name: String): Any? = target.javaClass.getDeclaredField(name).let { field ->
        field.isAccessible = true
        field.get(target)
    }

    private data class RenderedPowerFlow(
        val view: HorizonPowerFlowView,
        val bitmap: Bitmap,
    )

    private companion object {
        const val DRAW_COLOR = 0xFFFFAC76.toInt()
        const val REGEN_COLOR = 0xFF69E7D0.toInt()
    }
}
