package lol.cutout.local

import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import lol.cutout.CockpitWarningBanner
import lol.cutout.HorizonAlertLevel
import lol.cutout.HorizonBackdropDrawable
import lol.cutout.HorizonChargingArcView
import lol.cutout.HorizonHeadroomView
import lol.cutout.HorizonPowerFlowView
import lol.cutout.HorizonTokens
import lol.cutout.HorizonWarningEdgeView
import lol.cutout.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalHorizonCockpitComponentsTest {

    @Test
    fun warningPlateAndEdgeKeepRoundedShapeAcrossSeverityAndRecovery() {
        val context = RuntimeEnvironment.getApplication()
        val banner = CockpitWarningBanner(context)

        banner.updateHorizon("Controller warm · 72°C", Color.rgb(255, 189, 96))
        assertPill(banner, 17f * context.resources.displayMetrics.density)
        banner.updateHorizon("Controller hot · 89°C", Color.rgb(255, 118, 107))
        assertPill(banner, 17f * context.resources.displayMetrics.density)
        banner.updateHorizon(null, Color.TRANSPARENT)
        assertEquals(android.view.View.GONE, banner.visibility)

        val edge = HorizonWarningEdgeView(context)
        edge.setAlertLevel(HorizonAlertLevel.CAUTION)
        assertRoundedEdge(edge, HorizonAlertLevel.CAUTION)
        edge.setAlertLevel(HorizonAlertLevel.ALARM)
        assertRoundedEdge(edge, HorizonAlertLevel.ALARM)
        edge.setAlertLevel(HorizonAlertLevel.NONE)
        assertEquals(android.view.View.GONE, edge.visibility)
    }

    @Test
    fun typedWarningSeveritySelectsHorizonColorAndMissingWarningHidesPlate() {
        val context = RuntimeEnvironment.getApplication()
        val banner = CockpitWarningBanner(context)

        banner.updateHorizon("Controller warm · 72°C", MobileHorizonWarningSeverityDto.CAUTION)
        assertEquals(HorizonTokens.AMBER, checkNotNull((banner.background as GradientDrawable).color).defaultColor)
        assertEquals(android.view.View.VISIBLE, banner.visibility)

        banner.updateHorizon("Controller hot · 89°C", MobileHorizonWarningSeverityDto.CRITICAL)
        assertEquals(HorizonTokens.CORAL, checkNotNull((banner.background as GradientDrawable).color).defaultColor)
        assertEquals(android.view.View.VISIBLE, banner.visibility)

        banner.updateHorizon(null, MobileHorizonWarningSeverityDto.CAUTION)
        assertEquals(android.view.View.GONE, banner.visibility)
        banner.updateHorizon(" ", MobileHorizonWarningSeverityDto.CRITICAL)
        assertEquals(android.view.View.GONE, banner.visibility)
        banner.updateHorizon("Stale warning input", null)
        assertEquals(android.view.View.GONE, banner.visibility)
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
        assertEquals(android.view.View.IMPORTANT_FOR_ACCESSIBILITY_YES, charging.importantForAccessibility)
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
        assertTrue(labelPaint.measureText(summary) <= flow.width)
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

    private fun assertPill(banner: CockpitWarningBanner, expectedRadius: Float) {
        assertEquals(android.view.View.VISIBLE, banner.visibility)
        assertTrue(banner.background is GradientDrawable)
        assertEquals(expectedRadius, (banner.background as GradientDrawable).cornerRadius, 0.1f)
        assertEquals(android.view.View.GONE, (banner.getChildAt(0)).visibility)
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

    private fun powerFlow(state: MobileHorizonPowerFlowStateDto) = MobileHorizonPowerFlowDto(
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
        normalizedMagnitudePermille = 0u.toUShort(),
        scaleBasisMilliwatts = 0u,
        state = state,
    )

    private fun privateField(target: Any, name: String): Any? = target.javaClass.getDeclaredField(name).let { field ->
        field.isAccessible = true
        field.get(target)
    }
}
