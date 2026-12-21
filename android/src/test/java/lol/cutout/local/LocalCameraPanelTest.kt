package lol.cutout.local

import android.app.Activity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.TextView
import lol.cutout.AndroidCameraClient
import lol.cutout.CameraConnectionState
import lol.cutout.CameraPanel
import lol.cutout.CameraPanelState
import lol.cutout.R
import lol.cutout.ffitest.CameraPanelTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileCameraOnboardRecordingStateDto
import uniffi.cutout_mobile_ffi.MobileCameraPreviewStateDto
import uniffi.cutout_mobile_ffi.MobileCameraSnapshotDto
import uniffi.cutout_mobile_ffi.MobileNovatekCommandStatusDto
import uniffi.cutout_mobile_ffi.MobileNovatekMediaEntryDto
import uniffi.cutout_mobile_ffi.MobileNovatekReadOnlySnapshotDto
import java.io.File

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalCameraPanelTest : CameraPanelTest() {
    @Test
    fun offlineAndFailedPreviewExposeReconnectCtaWithoutImplyingRecordingStopped() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val state = CutoutSessionStateHandle()
        val client = AndroidCameraClient(activity.applicationContext, { state })
        var wifiOpened = 0
        try {
            val panel = CameraPanel(activity, client, onOpenWifiSettings = { wifiOpened++ })
            val clip = MobileNovatekMediaEntryDto("Clip 01", "/DCIM/Clip01.MP4", 1024uL, 0uL, "12:00", 0u)
            val evidence = MobileNovatekReadOnlySnapshotDto(
                "R3",
                "rtsp://192.168.1.254/movie",
                "",
                listOf(MobileNovatekCommandStatusDto(2001u.toUShort(), 0u.toUShort())),
                true,
                listOf(clip),
            )
            panel.render(
                CameraPanelState(
                    wifiReady = true,
                    connection = CameraConnectionState.CONNECTED,
                    evidence = evidence,
                    preview = MobileCameraSnapshotDto(
                        MobileCameraPreviewStateDto.INTERRUPTED,
                        MobileCameraOnboardRecordingStateDto.RECORDING,
                    ),
                ),
            )
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("camera.preview.lost_banner")?.visibility)
            assertNotNull(panel.findViewWithTag<Button>("camera.preview.reconnect"))
            assertEquals("Stop camera recording", panel.findViewWithTag<Button>("camera.recording.mockup-action")?.text)
            assertTrue(panel.findViewWithTag<View>("camera.recording.request-start") == null)
            assertTrue(panel.findViewWithTag<View>("camera.recording.request-stop") == null)

            panel.render(
                CameraPanelState(
                    wifiReady = false,
                    connection = CameraConnectionState.WIFI_REQUIRED,
                    error = activity.getString(R.string.camera_read_failed),
                ),
            )
            val reconnect = checkNotNull(panel.findViewWithTag<Button>("camera.connect"))
            assertTrue(reconnect.isEnabled)
            assertEquals(activity.getString(R.string.camera_reconnect), reconnect.text.toString())
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("camera.offline.notice")?.visibility)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("camera.files.card")?.visibility)
            assertTrue(reconnect.performClick())
            assertEquals(1, wifiOpened)
        } finally {
            client.close()
            state.close()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun ongoingMediaDownloadAndSavedDownloadsSurviveNavigationAwayAndBack() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val state = CutoutSessionStateHandle()
        val client = AndroidCameraClient(activity.applicationContext, { state })
        try {
            val panel = CameraPanel(activity, client)
            val clip1 = MobileNovatekMediaEntryDto("Clip 01", "/DCIM/Clip01.MP4", 1024uL, 0uL, "12:00", 0u)
            val clip2 = MobileNovatekMediaEntryDto("Clip 02", "/DCIM/Clip02.MP4", 2048uL, 0uL, "12:05", 0u)
            val evidence = MobileNovatekReadOnlySnapshotDto(
                "R3",
                "rtsp://192.168.1.254/movie",
                "",
                emptyList(),
                true,
                listOf(clip1, clip2),
            )
            val localFile = File(activity.cacheDir, "clip1.mp4")
            panel.render(
                CameraPanelState(
                    wifiReady = true,
                    connection = CameraConnectionState.CONNECTED,
                    evidence = evidence,
                    downloadingPath = clip2.path,
                    downloaded = mapOf(clip1.path to localFile),
                ),
            )
            panel.setActive(true)
            panel.setActive(false)
            panel.render(CameraPanelState(wifiReady = false, connection = CameraConnectionState.WIFI_REQUIRED))
            panel.setActive(true)

            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("camera.files.card")?.visibility)
            assertNotNull(panel.findViewWithTag<View>("camera.media.export.${clip1.path}"))
            val texts = descendants(panel).filterIsInstance<TextView>().map { it.text.toString() }
            assertTrue(texts.any { it.contains(activity.getString(R.string.camera_media_download_paused)) })
            assertTrue(texts.any { it.contains(activity.getString(R.string.camera_media_saved_phone)) })
        } finally {
            client.close()
            state.close()
            host.pause().stop().destroy()
        }
    }

    private fun descendants(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) {
            for (index in 0 until view.childCount) {
                yieldAll(descendants(view.getChildAt(index)))
            }
        }
    }
}
