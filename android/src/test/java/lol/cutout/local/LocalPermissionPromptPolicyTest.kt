package lol.cutout.local

import android.Manifest
import android.app.Activity
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.provider.Settings
import android.widget.Button
import androidx.test.core.app.ApplicationProvider
import lol.cutout.BlePresentation
import lol.cutout.CutoutApplication
import lol.cutout.DevicePickerPanel
import lol.cutout.MainActivity
import lol.cutout.R
import lol.cutout.RideMapPanel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowAlertDialog
import org.robolectric.util.ReflectionHelpers
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideIdDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMovingTimeDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRideSourceDto
import uniffi.cutout_mobile_ffi.MobileRideSummaryDto

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalPermissionPromptPolicyTest {
    private val btPermissions = arrayOf(
        Manifest.permission.BLUETOOTH_SCAN,
        Manifest.permission.BLUETOOTH_CONNECT,
    )
    private val locationPermissions = arrayOf(
        Manifest.permission.ACCESS_FINE_LOCATION,
        Manifest.permission.ACCESS_COARSE_LOCATION,
    )

    @Test
    fun bluetoothPermissionDenialSuppressesRepeatPromptsUntilExplicitRetryAndSurvivesRecreation() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).denyPermissions(*btPermissions)

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        val savedState = Bundle()
        try {
            val activity = host.get()
            val picker = ReflectionHelpers.getField<DevicePickerPanel>(activity, "picker")
            ShadowAlertDialog.reset()

            // First denial records session state and clears any pending action.
            val forbidden: () -> Unit = { error("must not run on denial") }
            ReflectionHelpers.setField(activity, "pendingBluetoothAction", forbidden)
            activity.onRequestPermissionsResult(
                BLUETOOTH_PERMISSION,
                btPermissions,
                intArrayOf(PackageManager.PERMISSION_DENIED, PackageManager.PERMISSION_DENIED),
            )
            assertTrue(ReflectionHelpers.getField<Boolean>(activity, "bluetoothDeniedThisSession"))
            assertNull(ReflectionHelpers.getField<Any?>(activity, "pendingBluetoothAction"))

            // Re-entering Nearby after denial must not re-prompt or show a Settings modal.
            val beforeNearby = shadowOf(activity).lastRequestedPermission
            picker.onScanFromFindAnother?.invoke()
            assertEquals(beforeNearby, shadowOf(activity).lastRequestedPermission)
            assertNull(ShadowAlertDialog.getLatestAlertDialog())

            // Tapping Connect after denial must not re-prompt.
            val onConnect = ReflectionHelpers.getField<(String) -> Unit>(picker, "onConnect")
            onConnect("AA:BB:CC:DD:EE:01")
            assertEquals(beforeNearby, shadowOf(activity).lastRequestedPermission)
            assertNull(ShadowAlertDialog.getLatestAlertDialog())

            // Explicit Allow nearby devices button (when not permanently denied) DOES re-prompt.
            picker.render(BlePresentation(), permitted = false, enabled = false, hasScanned = false)
            assertTrue(checkNotNull(picker.findViewWithTag<Button>("picker_recovery_primary")).performClick())
            val afterExplicit = shadowOf(activity).lastRequestedPermission
            assertNotNull(afterExplicit)
            assertEquals(BLUETOOTH_PERMISSION, afterExplicit.requestCode)

            // Save state across recreation; denial flag must survive.
            host.saveInstanceState(savedState)
        } finally {
            host.pause().stop().destroy()
        }

        val recreated = Robolectric.buildActivity(MainActivity::class.java).create(savedState).start().resume().visible()
        try {
            val activity = recreated.get()
            assertTrue(ReflectionHelpers.getField<Boolean>(activity, "bluetoothDeniedThisSession"))
            assertNull(shadowOf(activity).lastRequestedPermission)
        } finally {
            recreated.pause().stop().destroy()
        }
    }

    @Test
    fun bluetoothPermissionGrantRunsPendingActionExactlyOnceAndDoesNotAutoResumeWhenNull() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).grantPermissions(*btPermissions)
        setBluetoothEnabled(app, true)

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            ReflectionHelpers.setField(activity, "bluetoothDeniedThisSession", true)
            var invocations = 0
            val pending: () -> Unit = { invocations++ }
            ReflectionHelpers.setField(activity, "pendingBluetoothAction", pending)

            activity.onRequestPermissionsResult(
                BLUETOOTH_PERMISSION,
                btPermissions,
                intArrayOf(PackageManager.PERMISSION_GRANTED, PackageManager.PERMISSION_GRANTED),
            )
            assertFalse(ReflectionHelpers.getField<Boolean>(activity, "bluetoothDeniedThisSession"))
            assertEquals(1, invocations)
            assertNull(ReflectionHelpers.getField<Any?>(activity, "pendingBluetoothAction"))

            // Repeated callback with null pending action must not re-run or auto-start scanning.
            ReflectionHelpers.setField(activity, "scanned", false)
            activity.onRequestPermissionsResult(
                BLUETOOTH_PERMISSION,
                btPermissions,
                intArrayOf(PackageManager.PERMISSION_GRANTED, PackageManager.PERMISSION_GRANTED),
            )
            assertEquals(1, invocations)
            assertFalse(ReflectionHelpers.getField<Boolean>(activity, "scanned"))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun cancellingBluetoothEnableClearsPendingActionAndSuppressesRePromptUntilExplicitRetry() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).grantPermissions(*btPermissions)
        setBluetoothEnabled(app, false)

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            val picker = ReflectionHelpers.getField<DevicePickerPanel>(activity, "picker")
            val forbidden: () -> Unit = { error("must not run on cancel") }
            ReflectionHelpers.setField(activity, "pendingBluetoothAction", forbidden)

            ReflectionHelpers.callInstanceMethod<Any?>(
                activity,
                "onActivityResult",
                ReflectionHelpers.ClassParameter.from(Int::class.javaPrimitiveType!!, BLUETOOTH_ENABLE_REQUEST),
                ReflectionHelpers.ClassParameter.from(Int::class.javaPrimitiveType!!, Activity.RESULT_CANCELED),
                ReflectionHelpers.ClassParameter.from(Intent::class.java, null),
            )
            assertTrue(ReflectionHelpers.getField<Boolean>(activity, "bluetoothEnableDeclinedThisSession"))
            assertNull(ReflectionHelpers.getField<Any?>(activity, "pendingBluetoothAction"))

            // Non-explicit Nearby re-entry must NOT launch ACTION_REQUEST_ENABLE again.
            picker.onScanFromFindAnother?.invoke()
            assertNull(shadowOf(activity).nextStartedActivityForResult)

            // Explicit Turn on Bluetooth button DOES launch ACTION_REQUEST_ENABLE again.
            picker.render(BlePresentation(), permitted = true, enabled = false, hasScanned = false)
            assertTrue(checkNotNull(picker.findViewWithTag<Button>("picker_recovery_primary")).performClick())
            val enableLaunch = shadowOf(activity).nextStartedActivityForResult
            assertNotNull(enableLaunch)
            assertEquals(BLUETOOTH_ENABLE_REQUEST, enableLaunch.requestCode)
            assertEquals(BluetoothAdapter.ACTION_REQUEST_ENABLE, enableLaunch.intent.action)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun locationAndNotificationDenialsPersistAndSuppressNonExplicitRePrompts() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).denyPermissions(
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
            Manifest.permission.POST_NOTIFICATIONS,
        )

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        val savedState = Bundle()
        try {
            val activity = host.get()
            activity.onRequestPermissionsResult(
                LOCATION_PERMISSION,
                arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION),
                intArrayOf(PackageManager.PERMISSION_DENIED, PackageManager.PERMISSION_DENIED),
            )
            activity.onRequestPermissionsResult(
                NOTIFICATION_PERMISSION,
                arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                intArrayOf(PackageManager.PERMISSION_DENIED),
            )
            assertTrue(ReflectionHelpers.getField<Boolean>(activity, "locationDeniedThisSession"))
            assertTrue(ReflectionHelpers.getField<Boolean>(activity, "notificationsDeniedThisSession"))

            // Non-explicit requests must not launch requestPermissions after denial.
            ReflectionHelpers.callInstanceMethod<Any?>(
                activity,
                "requestLocation",
                ReflectionHelpers.ClassParameter.from(Boolean::class.javaPrimitiveType!!, false),
                ReflectionHelpers.ClassParameter.from(Boolean::class.javaPrimitiveType!!, false),
            )
            val notificationResult = ReflectionHelpers.callInstanceMethod<Boolean>(
                activity,
                "requestNotifications",
                ReflectionHelpers.ClassParameter.from(Boolean::class.javaPrimitiveType!!, false),
            )
            assertFalse(notificationResult)
            assertNull(shadowOf(activity).lastRequestedPermission)

            // Foreground location grant with allowBackgroundUpgrade = false must NOT chain background location.
            shadowOf(app).grantPermissions(
                Manifest.permission.ACCESS_FINE_LOCATION,
                Manifest.permission.ACCESS_COARSE_LOCATION,
            )
            shadowOf(app).denyPermissions(Manifest.permission.ACCESS_BACKGROUND_LOCATION)
            ReflectionHelpers.callInstanceMethod<Any?>(
                activity,
                "requestLocation",
                ReflectionHelpers.ClassParameter.from(Boolean::class.javaPrimitiveType!!, false),
                ReflectionHelpers.ClassParameter.from(Boolean::class.javaPrimitiveType!!, false),
            )
            assertFalse(ReflectionHelpers.getField<Boolean>(activity, "locationDeniedThisSession"))
            assertNull(shadowOf(activity).lastRequestedPermission)

            host.saveInstanceState(savedState)
        } finally {
            host.pause().stop().destroy()
        }

        val recreated = Robolectric.buildActivity(MainActivity::class.java).create(savedState).start().resume().visible()
        try {
            val activity = recreated.get()
            assertTrue(ReflectionHelpers.getField<Boolean>(activity, "notificationsDeniedThisSession"))
            assertNull(shadowOf(activity).lastRequestedPermission)
        } finally {
            recreated.pause().stop().destroy()
        }
    }

    @Test
    fun firstMapTabEntryPromptsForegroundLocationOnly() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).denyPermissions(
            *locationPermissions,
            Manifest.permission.ACCESS_BACKGROUND_LOCATION,
        )
        app.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)
            .edit()
            .remove(LOCATION_ASKED_KEY)
            .apply()

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            showPage(activity, R.string.map)
            shadowOf(activity.mainLooper).idle()

            val request = checkNotNull(shadowOf(activity).lastRequestedPermission)
            assertEquals(LOCATION_PERMISSION, request.requestCode)
            assertEquals(
                setOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION),
                request.requestedPermissions.toSet(),
            )
            assertFalse(request.requestedPermissions.contains(Manifest.permission.ACCESS_BACKGROUND_LOCATION))
            assertTrue(
                app.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)
                    .getBoolean(LOCATION_ASKED_KEY, false),
            )
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun locationDenialOrCancelClearsPendingActionAndSuppressesRePromptsWithoutSettingsModal() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).denyPermissions(*locationPermissions)

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            ShadowAlertDialog.reset()
            val forbidden: () -> Unit = { error("must not run on denial or cancel") }
            ReflectionHelpers.setField(activity, "pendingLocationAction", forbidden)

            // Empty grantResults represents a cancelled OS permission prompt.
            activity.onRequestPermissionsResult(LOCATION_PERMISSION, locationPermissions, intArrayOf())
            assertTrue(ReflectionHelpers.getField<Boolean>(activity, "locationDeniedThisSession"))
            assertNull(ReflectionHelpers.getField<Any?>(activity, "pendingLocationAction"))
            assertNull(ShadowAlertDialog.getLatestAlertDialog())

            // Re-entering Map or resuming must stay passive and not auto-open Settings.
            showPage(activity, R.string.map)
            showPage(activity, R.string.devices)
            showPage(activity, R.string.map)
            host.pause().resume()
            shadowOf(activity.mainLooper).idle()

            assertNull(shadowOf(activity).lastRequestedPermission)
            assertNull(ShadowAlertDialog.getLatestAlertDialog())
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun locationPermissionGrantRunsPendingActionExactlyOnce() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).grantPermissions(*locationPermissions)

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            ReflectionHelpers.setField(activity, "locationDeniedThisSession", true)
            var invocations = 0
            val pending: () -> Unit = { invocations++ }
            ReflectionHelpers.setField(activity, "pendingLocationAction", pending)

            activity.onRequestPermissionsResult(
                LOCATION_PERMISSION,
                locationPermissions,
                intArrayOf(PackageManager.PERMISSION_GRANTED, PackageManager.PERMISSION_GRANTED),
            )
            assertFalse(ReflectionHelpers.getField<Boolean>(activity, "locationDeniedThisSession"))
            assertEquals(1, invocations)
            assertNull(ReflectionHelpers.getField<Any?>(activity, "pendingLocationAction"))

            // Duplicate grant callback must not double-fire.
            activity.onRequestPermissionsResult(
                LOCATION_PERMISSION,
                locationPermissions,
                intArrayOf(PackageManager.PERMISSION_GRANTED, PackageManager.PERMISSION_GRANTED),
            )
            assertEquals(1, invocations)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun explicitLocationRetryRePromptsWhenAllowedAndRoutesToSettingsWhenPermanentlyDenied() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).denyPermissions(
            *locationPermissions,
            Manifest.permission.ACCESS_BACKGROUND_LOCATION,
        )
        val prefs = app.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)
        prefs.edit().remove(LOCATION_ASKED_KEY).apply()

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            ShadowAlertDialog.reset()

            showPage(activity, R.string.map)
            shadowOf(activity.mainLooper).idle()
            val firstRequest = checkNotNull(shadowOf(activity).lastRequestedPermission)
            assertEquals(LOCATION_PERMISSION, firstRequest.requestCode)

            // Denial after asking with rationale=false (Robolectric default) is permanently denied.
            activity.onRequestPermissionsResult(
                LOCATION_PERMISSION,
                locationPermissions,
                intArrayOf(PackageManager.PERMISSION_DENIED, PackageManager.PERMISSION_DENIED),
            )
            shadowOf(activity.mainLooper).idle()
            assertNull(ShadowAlertDialog.getLatestAlertDialog())

            val map = checkNotNull(ReflectionHelpers.getField<RideMapPanel?>(activity, "map"))
            val recoveryButton = checkNotNull(map.findViewWithTag<Button>("ride_map_location_review_permissions"))
            assertEquals(activity.getString(R.string.live_map_location_settings), recoveryButton.text.toString())
            assertTrue(recoveryButton.performClick())
            val settingsIntent = shadowOf(activity).nextStartedActivity
            assertNotNull(settingsIntent)
            assertEquals(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, settingsIntent.action)
            assertEquals(firstRequest, shadowOf(activity).lastRequestedPermission)

            // Explicit requestLocation while permanently denied opens Settings confirmation dialog.
            ReflectionHelpers.callInstanceMethod<Any?>(
                activity,
                "requestLocation",
                ReflectionHelpers.ClassParameter.from(Boolean::class.javaPrimitiveType!!, true),
                ReflectionHelpers.ClassParameter.from(Boolean::class.javaPrimitiveType!!, false),
            )
            val dialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(dialog.isShowing)
            dialog.dismiss()
            ShadowAlertDialog.reset()

            // When denied-in-session but NOT permanently denied, explicit retry re-prompts foreground-only.
            prefs.edit().putBoolean(LOCATION_ASKED_KEY, false).apply()
            map.onLocationPermissionStateChanged(deniedThisSession = true, permanentlyDenied = false)
            assertEquals(activity.getString(R.string.live_map_review_permissions), recoveryButton.text.toString())
            assertTrue(recoveryButton.performClick())
            val retryRequest = checkNotNull(shadowOf(activity).lastRequestedPermission)
            assertNotSame(firstRequest, retryRequest)
            assertEquals(LOCATION_PERMISSION, retryRequest.requestCode)
            assertEquals(
                setOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION),
                retryRequest.requestedPermissions.toSet(),
            )
            assertFalse(retryRequest.requestedPermissions.contains(Manifest.permission.ACCESS_BACKGROUND_LOCATION))
            assertNull(ShadowAlertDialog.getLatestAlertDialog())
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun openLastSavedRideDoesNotPromptForLocation() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        shadowOf(app).denyPermissions(*locationPermissions)
        app.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)
            .edit()
            .remove(LOCATION_ASKED_KEY)
            .apply()

        val ride = MobileRideRecordDto(
            id = MobileRideIdDto(ByteArray(16) { (it + 1).toByte() }),
            source = MobileRideSourceDto.LIVE,
            state = MobileRideLifecycleStateDto.SAVED,
            createdAtMilliseconds = 1_800_000_000_000uL,
            monotonicCreatedAtMilliseconds = 1_000uL,
            monotonicLastEventMilliseconds = 631_000uL,
            pausedAtMilliseconds = null,
            pausedDurationMilliseconds = 0uL,
            completedDurationMilliseconds = 630_000uL,
            updatedAtMilliseconds = 1_800_000_630_000uL,
            durationMilliseconds = 630_000uL,
            summary = MobileRideSummaryDto(
                pointCount = 120uL,
                distanceMillimetres = 4_828_000uL,
                averageSpeedMillimetresPerSecond = 7_663uL,
                movingTime = MobileRideMovingTimeDto.Complete(600_000uL, 630_000uL),
                elapsedTime = MobileRideElapsedTimeDto.Complete(630_000uL),
            ),
            segmentCount = 1uL,
            candidateVehicle = null,
            associatedVehicle = "AA:BB:CC:DD:EE:01",
            candidateVehicleName = null,
            associatedVehicleName = "Trail Rig",
            associatedAtMilliseconds = 1_800_000_000_000uL,
            lastTelemetryAtMilliseconds = 1_800_000_630_000uL,
        )

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            ShadowAlertDialog.reset()
            ReflectionHelpers.callInstanceMethod<Any?>(
                activity,
                "openLastSavedRide",
                ReflectionHelpers.ClassParameter.from(MobileRideRecordDto::class.java, ride),
            )
            shadowOf(activity.mainLooper).idle()

            assertNull(shadowOf(activity).lastRequestedPermission)
            assertNull(ShadowAlertDialog.getLatestAlertDialog())
            val map = checkNotNull(ReflectionHelpers.getField<RideMapPanel?>(activity, "map"))
            assertTrue(map.isHistoryMode)
        } finally {
            host.pause().stop().destroy()
        }
    }

    private fun showPage(activity: MainActivity, pageId: Int) {
        ReflectionHelpers.callInstanceMethod<Any?>(
            activity,
            "showPage",
            ReflectionHelpers.ClassParameter.from(Int::class.javaPrimitiveType!!, pageId),
        )
    }

    private fun setBluetoothEnabled(context: Context, enabled: Boolean) {
        val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter
        if (adapter != null) {
            shadowOf(adapter).setEnabled(enabled)
        }
    }

    private companion object {
        const val PREFERENCES_NAME = "cutout.presentation"
        const val LOCATION_ASKED_KEY = "location.asked"
        const val BLUETOOTH_PERMISSION = 1
        const val LOCATION_PERMISSION = 2
        const val NOTIFICATION_PERMISSION = 3
        const val BLUETOOTH_ENABLE_REQUEST = 7403
    }
}
