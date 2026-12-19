package lol.cutout.local

import android.Manifest
import android.app.Activity
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.widget.Button
import androidx.test.core.app.ApplicationProvider
import lol.cutout.BlePresentation
import lol.cutout.CutoutApplication
import lol.cutout.DevicePickerPanel
import lol.cutout.MainActivity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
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

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalPermissionPromptPolicyTest {
    private val btPermissions = arrayOf(
        Manifest.permission.BLUETOOTH_SCAN,
        Manifest.permission.BLUETOOTH_CONNECT,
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

    private fun setBluetoothEnabled(context: Context, enabled: Boolean) {
        val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter
        if (adapter != null) {
            shadowOf(adapter).setEnabled(enabled)
        }
    }

    private companion object {
        const val BLUETOOTH_PERMISSION = 1
        const val LOCATION_PERMISSION = 2
        const val NOTIFICATION_PERMISSION = 3
        const val BLUETOOTH_ENABLE_REQUEST = 7403
    }
}
