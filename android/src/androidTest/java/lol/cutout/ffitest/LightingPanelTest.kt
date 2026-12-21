package lol.cutout.ffitest

import android.view.View
import android.view.ViewGroup
import android.widget.Switch
import android.widget.TextView
import android.app.Activity
import android.content.Intent
import android.content.res.Configuration
import lol.cutout.MainActivity
import lol.cutout.R
import androidx.test.platform.app.InstrumentationRegistry
import lol.cutout.AndroidMelkLightingClient
import lol.cutout.CutoutUi
import lol.cutout.LightingPanel
import lol.cutout.LightingPresentation
import org.junit.Test
import uniffi.cutout_mobile_ffi.MobileLightingPlaybackDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingRestoreStateDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionStateDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingPresetDto
import uniffi.cutout_mobile_ffi.mobileMelkLightingPatternCatalog

/** Native presentation checks for the separate MELK controller route. No device writes are made. */
open class LightingPanelTest {
    @Test
    fun presetSummariesDescribeSolidEffectAndAccessoryMusicPlayback() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val activity = instrumentation.startActivitySync(Intent(instrumentation.targetContext, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as Activity
        val client = AndroidMelkLightingClient(activity.applicationContext)
        try {
            instrumentation.runOnMainSync {
                val solid = MobileMelkLightingRestoreStateDto(false, 255u, 0u, 0u, 64u, MobileLightingPlaybackDto.Solid)
                val effect = MobileMelkLightingRestoreStateDto(false, 0u, 0u, 0u, 100u, MobileLightingPlaybackDto.Effect(1u, 91u))
                val music = MobileMelkLightingRestoreStateDto(false, 0u, 0u, 0u, 100u, MobileLightingPlaybackDto.Music(2u, 73u))
                val presets = listOf(
                    MobileRgbLightingPresetDto("Desk", solid),
                    MobileRgbLightingPresetDto("Wave", effect),
                    MobileRgbLightingPresetDto("Ride", music),
                )
                val panel = LightingPanel(activity, client) {}
                panel.render(LightingPresentation(
                    MobileMelkLightingSessionSnapshotDto(MobileMelkLightingSessionStateDto.Idle, null, null, 0u, false),
                    emptyList(), "accessory-id", null, "ride-id", false, solid, null, presets,
                    permissionMissing = false, selectedVehicle = "ride-id",
                ))
                activity.setContentView(panel)
                val labels = CutoutUi(activity)
                val summaries = descendants(panel).filterIsInstance<TextView>().map { it.text.toString() }.toSet()
                check(summaries.contains(activity.getString(R.string.lighting_preset_solid_summary, 64)))
                check(summaries.contains(activity.getString(R.string.lighting_preset_effect_summary,
                    mobileMelkLightingPatternCatalog().first { it.id.toInt() == 1 }.name, 91)))
                check(summaries.contains(activity.getString(R.string.lighting_preset_music_summary, 73)))
                check(labels.label("lighting.preset.scenes").isNotBlank())
            }
        } finally { client.stop(); instrumentation.runOnMainSync { activity.finish() } }
    }

    @Test
    fun controlsAreNativeAndRemainUnavailableUntilRustReportsReady() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val client = AndroidMelkLightingClient(context.applicationContext)
        try {
            lateinit var panel: LightingPanel
            instrumentation.runOnMainSync {
                panel = LightingPanel(context, client, onRequestBluetooth = {})
                panel.render(
                    LightingPresentation(
                        MobileMelkLightingSessionSnapshotDto(
                            MobileMelkLightingSessionStateDto.Idle, null, null, 0u, false,
                        ),
                        emptyList(), null, null, null, false, null, null, emptyList(),
                        permissionMissing = false,
                    ),
                )
                check(panel.findViewWithTag<View>("lighting.find_strip") != null) {
                    "Unconfigured lighting screen must offer Find LED strip"
                }
                check(panel.findViewWithTag<View>("lighting.cancel") != null) {
                    "Unconfigured lighting screen must offer Cancel"
                }
                check(panel.findViewWithTag<View>("lighting.power") == null) {
                    "Unconfigured lighting state must not expose ready power controls"
                }
                check(panel.findViewWithTag<View>("lighting.brightness") == null) {
                    "Unconfigured lighting state must not expose ready brightness controls"
                }
            }
        } finally { client.stop() }
    }

    @Test
    fun accessoryDetailsStaysACompactButtonAndPreservesNameWidthAtLargeFontScale() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val activity = instrumentation.startActivitySync(Intent(instrumentation.targetContext, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as Activity
        val client = AndroidMelkLightingClient(activity.applicationContext)
        try {
            instrumentation.runOnMainSync {
                val base = activity.resources.configuration
                listOf(1f, 2f).forEach { fontScale ->
                    val configuration = Configuration(base).apply { this.fontScale = fontScale }
                    val context = activity.createConfigurationContext(configuration)
                    val panel = LightingPanel(context, client) {}
                    panel.render(LightingPresentation(
                        MobileMelkLightingSessionSnapshotDto(
                            MobileMelkLightingSessionStateDto.Idle, null, null, 0u, false,
                        ),
                        emptyList(), null, null, null, false, null, null, emptyList(),
                        permissionMissing = false,
                    ))
                    activity.setContentView(panel)
                    val width = (393 * context.resources.displayMetrics.density).toInt()
                    val heightLimit = (1600 * context.resources.displayMetrics.density).toInt()
                    panel.measure(
                        View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                        View.MeasureSpec.makeMeasureSpec(heightLimit, View.MeasureSpec.AT_MOST),
                    )
                    panel.layout(0, 0, width, panel.measuredHeight)

                    val details = checkNotNull(panel.findViewWithTag<View>("lighting.accessory.details"))
                    val name = checkNotNull(panel.findViewWithTag<TextView>("lighting.accessory.name"))
                    val status = checkNotNull(panel.findViewWithTag<TextView>("lighting.accessory.status"))
                    val minNameWidth = (100 * context.resources.displayMetrics.density).toInt()
                    check(details.measuredWidth == (44 * context.resources.displayMetrics.density).toInt()) {
                        "Details action should stay a 44dp icon target at font scale $fontScale, got ${details.measuredWidth}px"
                    }
                    check(name.measuredWidth >= minNameWidth && status.measuredWidth >= minNameWidth) {
                        "Accessory name/status were squeezed by the details action at font scale $fontScale: ${name.measuredWidth}/${status.measuredWidth}px"
                    }
                    val node = details.createAccessibilityNodeInfo()
                    check(node.className == android.widget.ImageButton::class.java.name &&
                        node.contentDescription == CutoutUi(context).label("lighting.accessory.details")) {
                        "The compact details icon must remain a named button for accessibility: ${node.className}/${node.contentDescription}"
                    }
                }
            }
        } finally { client.stop(); instrumentation.runOnMainSync { activity.finish() } }
    }

    @Test
    fun readyControlsFitNarrowLargeTextAndRetainViewsAcrossSnapshots() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val activity = instrumentation.startActivitySync(Intent(instrumentation.targetContext, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as Activity
        val client = AndroidMelkLightingClient(activity.applicationContext)
        try {
            instrumentation.runOnMainSync {
                val base = activity.resources.configuration
                listOf(1f, 1.5f, 2f).forEach { fontScale ->
                    val configuration = Configuration(base).apply { this.fontScale = fontScale }
                    val context = activity.createConfigurationContext(configuration)
                    val panel = LightingPanel(context, client, onRequestBluetooth = {})
                    val state = MobileMelkLightingRestoreStateDto(true, 255u, 138u, 80u, 85u, MobileLightingPlaybackDto.Solid)
                    val snapshot = LightingPresentation(
                        MobileMelkLightingSessionSnapshotDto(
                            MobileMelkLightingSessionStateDto.Ready, "melk-1", "LED strip", 2u, true,
                        ),
                        emptyList(), "melk-1", "LED strip", null, true, state, state, emptyList(),
                        permissionMissing = false,
                    )
                    panel.render(snapshot)
                    activity.setContentView(panel)

                    val density = context.resources.displayMetrics.density
                    val width = (353 * density).toInt()
                    val heightLimit = (1800 * density).toInt()
                    panel.measure(
                        View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                        View.MeasureSpec.makeMeasureSpec(heightLimit, View.MeasureSpec.AT_MOST),
                    )
                    panel.layout(0, 0, width, panel.measuredHeight)

                    val power = checkNotNull(panel.findViewWithTag<Switch>("lighting.power"))
                    check(power.isChecked && power.isEnabled)
                    check(panel.findViewWithTag<View>("lighting.swatches") != null)
                    check(panel.findViewWithTag<View>("lighting.brightness") != null)
                    check(panel.findViewWithTag<View>("lighting.mode.selector") != null)
                    check(panel.findViewWithTag<View>("lighting.effect.selector") == null) {
                        "Initial solid-color mode must not show effect controls"
                    }
                    check(panel.findViewWithTag<View>("lighting.schedule.row") != null)

                    val effect = MobileMelkLightingRestoreStateDto(
                        true, 255u, 138u, 80u, 85u, MobileLightingPlaybackDto.Effect(1u, 0u),
                    )
                    panel.render(snapshot.copy(requested = effect, confirmed = effect))
                    check(panel.findViewWithTag<View>("lighting.effect.selector") != null) {
                        "Effect controls must appear when the requested playback is an effect"
                    }
                    check(panel.findViewWithTag<View>("lighting.effect.quick.1") == null)
                    check(panel.findViewWithTag<View>("lighting.effect.quick.16") == null)
                    check(panel.findViewWithTag<View>("lighting.effect.quick.22") == null)
                    check(panel.findViewWithTag<View>("lighting.effect.quick.75") == null)
                    check(panel.findViewWithTag<View>("lighting.effect.speed") != null)

                    panel.render(snapshot.copy(alias = "Updated accessory"))
                    check(panel.findViewWithTag<TextView>("lighting.accessory.name")?.text?.toString() == "Updated accessory")
                }
            }
        } finally { client.stop(); instrumentation.runOnMainSync { activity.finish() } }
    }

    private fun children(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (index in 0 until view.childCount) yieldAll(children(view.getChildAt(index)))
    }

    private fun descendants(view: View): Sequence<View> = children(view)
}
