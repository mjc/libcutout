package lol.cutout.local

import android.app.Activity
import android.app.NotificationManager
import android.os.Looper
import android.view.View
import android.widget.Button
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import lol.cutout.AndroidPhoneAlarmAuthorization
import lol.cutout.AndroidPhoneAlarmClient
import lol.cutout.BlePresentation
import lol.cutout.CutoutApplication
import lol.cutout.PhoneAlarmPanel
import lol.cutout.PhoneAlarmPresentation
import lol.cutout.R
import lol.cutout.ffitest.PhoneAlarmPanelTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmPreferencesDto
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmTargetOwner
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalPhoneAlarmPanelTest : PhoneAlarmPanelTest() {
    @Test
    fun rustTargetOwnerSelectsPrecedenceAndRejectsStalePreferenceReceipts() {
        val target = MobilePhoneAlarmTargetOwner()
        val saved = target.selectSavedDevice("saved-wheel")
        assertEquals("saved-wheel", saved.deviceIdentity)
        val savedGeneration = requireNotNull(saved.loadGeneration)

        val selected = target.observe(
            "pending-candidate",
            MobileConnectionReadinessDto.PENDING,
            MobileConnectionTransportStateDto.CONNECTED,
            "selected-wheel",
        )
        assertEquals("selected-wheel", selected.deviceIdentity)
        assertFalse(selected.connected)
        assertTrue(selected.deactivate)
        assertFalse(target.completePreferenceLoad(savedGeneration, true))

        val selectedGeneration = requireNotNull(selected.loadGeneration)
        val connected = target.observe(
            "connected-wheel",
            MobileConnectionReadinessDto.VERIFIED,
            MobileConnectionTransportStateDto.CONNECTED,
            "selected-wheel",
        )
        assertEquals("connected-wheel", connected.deviceIdentity)
        assertTrue(connected.connected)
        assertTrue(connected.deactivate)
        assertFalse(target.completePreferenceLoad(selectedGeneration, true))

        val connectedGeneration = requireNotNull(connected.loadGeneration)
        assertTrue(target.completePreferenceLoad(connectedGeneration, true))
        assertEquals(
            null,
            target.observe(
                "connected-wheel",
                MobileConnectionReadinessDto.VERIFIED,
                MobileConnectionTransportStateDto.CONNECTED,
                "selected-wheel",
            ).loadGeneration,
        )

        target.rememberPendingEnable()
        assertEquals("connected-wheel", target.takePendingEnable())
        assertEquals(null, target.takePendingEnable())
        target.rememberPendingEnable()
        target.observe(null, null, null, "replacement-wheel")
        assertEquals(null, target.takePendingEnable())
    }

    @Test
    fun offlineSavedVehicleLoadsAndEditsPhoneAlarmPreferences() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val app = activity.application as CutoutApplication
        val client = AndroidPhoneAlarmClient(activity.applicationContext)
        val latch = CountDownLatch(1)
        var handle: CutoutSessionStateHandle? = null
        app.rides.withDatabase({ app.sessionStateForNativeOwner() }) { result ->
            handle = result.getOrNull()
            latch.countDown()
        }
        assertTrue(awaitWithMainLooper(latch, 10, TimeUnit.SECONDS))
        val state = requireNotNull(handle)
        val savedId = "saved-wheel-${UUID.randomUUID()}"
        try {
            val panel = PhoneAlarmPanel(activity, client) {}
            activity.setContentView(panel)

            state.setSavedLink(savedId)
            client.onSessionObservation(BlePresentation(link = state.linkView()), state)
            awaitCondition("Saved vehicle preferences did not load while disconnected") {
                client.currentPresentation().preferences?.deviceIdentity == savedId
            }

            val dutyValue = panel.findViewWithTag<TextView>("phone-alarm.pwm-duty.value")
            val headroomValue = panel.findViewWithTag<TextView>("phone-alarm.pwm-headroom.value")
            val initialDuty = requireNotNull(client.currentPresentation().preferences).pwmDutyPercent.toInt()
            assertEquals("$initialDuty%", dutyValue.text.toString())
            assertTrue(headroomValue.text.toString().contains("${100 - initialDuty}% headroom remaining"))

            val plus = panel.findViewWithTag<Button>("phone-alarm.pwm-duty.increase")
            assertTrue(plus.performClick())
            awaitCondition("Duty threshold change did not persist") {
                client.currentPresentation().preferences?.pwmDutyPercent?.toInt() == initialDuty + 1
            }
            assertEquals("${initialDuty + 1}%", dutyValue.text.toString())
            assertTrue(headroomValue.text.toString().contains("${99 - initialDuty}% headroom remaining"))

            val explanation = panel.findViewWithTag<TextView>("phone-alarm.source.explanation")
            assertEquals(
                "The phone uses ride data. Vehicle warnings are configured separately.",
                explanation.text.toString(),
            )
            assertTrue(panel.findViewWithTag<View>("phone-alarm.configured").isShown)
        } finally {
            client.close()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun previewAlarmShowsInAppPreviewWithoutSendingSystemNotificationOrControllerWrites() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val client = AndroidPhoneAlarmClient(activity.applicationContext)
        val notificationManager = activity.getSystemService(NotificationManager::class.java)
        try {
            val panel = PhoneAlarmPanel(activity, client) {}
            activity.setContentView(panel)
            panel.render(
                PhoneAlarmPresentation(
                    preferences = MobilePhoneAlarmPreferencesDto("vehicle-1", true, 80u.toUByte(), 20u.toUByte()),
                    deviceLabel = "EUC",
                    authorization = AndroidPhoneAlarmAuthorization.ALERTS_AND_SOUND,
                ),
            )
            assertEquals("80%", panel.findViewWithTag<TextView>("phone-alarm.pwm-duty.value").text.toString())
            assertEquals("20% headroom remaining", panel.findViewWithTag<TextView>("phone-alarm.pwm-headroom.value").text.toString())
            val slider = panel.findViewWithTag<SeekBar>("phone-alarm.pwm-duty.slider")
            assertEquals(79, slider.progress)
            assertTrue(panel.findViewWithTag<Switch>("phone-alarm.enabled").isChecked)

            val previewCard = panel.findViewWithTag<View>("phone-alarm.preview-card")
            assertFalse(previewCard.isShown)
            assertTrue(panel.findViewWithTag<View>("phone-alarm.preview").performClick())
            assertTrue(previewCard.isShown)
            assertEquals(0, shadowOf(notificationManager).allNotifications.size)

            assertTrue(panel.findViewWithTag<View>("phone-alarm.preview-close").performClick())
            assertFalse(previewCard.isShown)
            assertNotNull(panel.findViewWithTag<View>("phone-alarm.notifications.row"))
        } finally {
            client.close()
            host.pause().stop().destroy()
        }
    }

    private fun awaitCondition(message: String, condition: () -> Boolean) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
        val main = shadowOf(Looper.getMainLooper())
        val pause = CountDownLatch(1)
        while (!condition() && System.nanoTime() < deadline) {
            main.idle()
            if (!condition()) pause.await(10, TimeUnit.MILLISECONDS)
        }
        main.idle()
        assertTrue(message, condition())
    }
}
