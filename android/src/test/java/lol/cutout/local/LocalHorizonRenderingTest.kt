package lol.cutout.local

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import lol.cutout.HorizonAlertLevel
import lol.cutout.HorizonBackdropDrawable
import lol.cutout.HorizonWarningWashDrawable
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadContactSummaryDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeModeDto

/** Rendering invariants from horizon-drive.html#pads, #pressure and #alerts. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalHorizonRenderingTest {
    private fun projection(left: Int, right: Int) = MobileHorizonFootpadRidgeDto(
        mode = MobileHorizonFootpadRidgeModeDto.ANALOG,
        contactSummary = MobileHorizonFootpadContactSummaryDto.BOTH_ACTIVE,
        leftContact = true,
        rightContact = true,
        leftGlowPermille = left.toUShort(),
        rightGlowPermille = right.toUShort(),
    )

    private fun render(projection: MobileHorizonFootpadRidgeDto): Bitmap {
        val bitmap = Bitmap.createBitmap(390, 470, Bitmap.Config.ARGB_8888)
        HorizonBackdropDrawable(RuntimeEnvironment.getApplication()).apply {
            setBounds(0, 0, 390, 470)
            setFootpadRidge(projection, false, "Both active")
            draw(Canvas(bitmap))
            release()
        }
        return bitmap
    }

    @Test
    fun chargeSparkAndTravelerPaintOnlyDuringTheirActiveCycles() {
        fun road(time: Float, moving: Boolean = false, charging: Boolean = false, spark: Boolean = false): IntArray {
            val pixels = IntArray(390 * 130)
            val bitmap = Bitmap.createBitmap(390, 470, Bitmap.Config.ARGB_8888)
            val scene = HorizonBackdropDrawable(RuntimeEnvironment.getApplication())
            try {
                scene.setBounds(0, 0, 390, 470)
                scene.phaseSeconds = time
                scene.setOperatingVisuals(moving, charging, 68, spark, offline = false, restoredTrigger = false)
                scene.draw(Canvas(bitmap))
                bitmap.getPixels(pixels, 0, 390, 0, 340, 390, 130)
                return pixels
            } finally {
                scene.release()
                bitmap.recycle()
            }
        }
        // Compare equal sky phases to isolate the moving road strokes.
        assertTrue(!road(3.5f, moving = true).contentEquals(road(3.5f)))
        assertTrue(!road(1.8f, charging = true, spark = true).contentEquals(road(1.8f, charging = true)))
        assertTrue(road(3.6f, charging = true, spark = true).contentEquals(road(3.6f, charging = true)))
    }

    @Test
    fun changingLeftSignalLeavesRightRidgeFixedAndProducesDistinctContinuousLevels() {
        val frames = listOf(0, 1, 200, 550, 950, 1000).map { render(projection(it, 500)) }
        try {
            frames.zipWithNext().forEach { (before, after) ->
                var changed = 0
                for (y in 360 until 470) {
                    for (x in 0 until 160) {
                        if (before.getPixel(x, y) != after.getPixel(x, y)) changed++
                    }
                    for (x in 240 until 390) {
                        assertEquals("Independent right ridge at $x,$y", before.getPixel(x, y), after.getPixel(x, y))
                    }
                }
                assertTrue("Every independent signal level must produce a different ridge", changed > 0)
            }
        } finally {
            frames.forEach { it.recycle() }
        }
    }

    @Test
    fun contactOnlyAndAnalogKeepIdenticalFilledContactMarkers() {
        val analog = render(projection(1000, 1000))
        val digital = render(projection(0, 0).copy(mode = MobileHorizonFootpadRidgeModeDto.CONTACT_ONLY))
        try {
            for (cx in listOf(35, 355)) {
                for (dy in -12..12) for (dx in -12..12) {
                    if (dx * dx + dy * dy < 169) {
                        assertEquals(analog.getPixel(cx + dx, 436 + dy), digital.getPixel(cx + dx, 436 + dy))
                    }
                }
            }
        } finally {
            analog.recycle()
            digital.recycle()
        }
    }

    @Test
    fun warningWashPreservesStopOpacityAndScalesWithViewport() {
        val context = RuntimeEnvironment.getApplication()
        fun wash(width: Int, height: Int): Bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also {
            HorizonWarningWashDrawable(context).apply {
                setBounds(0, 0, width, height)
                setAlertLevel(HorizonAlertLevel.ALARM)
                draw(Canvas(it))
            }
        }
        val normal = wash(390, 814)
        val doubled = wash(780, 1628)
        try {
            val middle = Color.alpha(normal.getPixel(195, 407))
            val edge = Color.alpha(normal.getPixel(1, 407))
            assertTrue("Flat alarm wash is 10.5%", middle in 25..28)
            assertTrue("52% edge stops must not be multiplied by the flat wash alpha", edge > 130)
            for (x in listOf(16, 31, 62, 93, 195)) {
                val a = Color.alpha(normal.getPixel(x, 407))
                val b = Color.alpha(doubled.getPixel(x * 2, 814))
                assertTrue("Proportional falloff at $x", kotlin.math.abs(a - b) <= 2)
            }
        } finally {
            normal.recycle()
            doubled.recycle()
        }
    }
}
