package lol.cutout.local

import android.app.Activity
import android.content.DialogInterface
import android.view.View
import android.widget.Button
import android.widget.Switch
import android.widget.TextView
import java.nio.ByteBuffer
import java.util.UUID
import lol.cutout.BlePresentation
import lol.cutout.CutoutUi
import lol.cutout.DevicePickerPanel
import lol.cutout.NativePhase
import lol.cutout.NearbyPev
import lol.cutout.R
import lol.cutout.ffitest.DevicePickerPanelTest
import lol.cutout.ffitest.productionReplayPresentation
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
import org.robolectric.shadows.ShadowPopupMenu
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.DiscoveryServiceUuid
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideIdDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMovingTimeDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRideSourceDto
import uniffi.cutout_mobile_ffi.MobileRideSummaryDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.mobileDiscoveryCandidateFromAdvertisement

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalDevicePickerPanelTest : DevicePickerPanelTest() {
    @Test
    fun activityCanReadTheGarageRowsCurrentVehicleWithoutKeepingACopy() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        try {
            val panel = DevicePickerPanel(host.get(), onScan = {}, onOpenSettings = {}, onConnect = {})
            val saved = MobileGarageVehicleDto(
                platformIdentifier = "AA:BB:CC:DD:EE:02",
                displayName = "Commuter board",
                nickname = "Daily",
                vehicleKind = MobileVehicleKindDto.ESKATE,
                lastConnectedAtMs = null,
                lastBatteryPercent = null,
                lastVoltageMv = null,
                lastOdometerMm = null,
                batteryObservedAtMs = null,
            )

            panel.setGarageVehicles(listOf(saved))
            assertEquals(saved, panel.garageVehicle("aa:bb:cc:dd:ee:02"))

            panel.setGarageVehicles(emptyList())
            assertNull(panel.garageVehicle(saved.platformIdentifier))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun recordingPreferenceUsesPersistedReadbackAndNeverConnects() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        try {
            val writes = mutableListOf<Boolean>()
            var connections = 0
            val panel = DevicePickerPanel(host.get(), onScan = {}, onOpenSettings = {},
                onConnect = { connections++ }, onToggleRecordOnConnect = { writes += it })
            host.get().setContentView(panel)
            panel.render(BlePresentation(), permitted = false, enabled = false, hasScanned = false)
            val toggle = checkNotNull(panel.findViewWithTag<Switch>("picker_record_on_connect"))
            assertFalse(toggle.isEnabled)
            panel.setRecordOnConnect(false)
            assertTrue(writes.isEmpty())
            toggle.performClick()
            assertEquals(listOf(true), writes)
            assertFalse(toggle.isEnabled)
            // Failed persistence restores the prior value; a retry remains available.
            panel.setRecordOnConnect(false)
            assertFalse(toggle.isChecked)
            assertTrue(toggle.isEnabled)
            toggle.performClick()
            panel.setRecordOnConnect(true)
            assertTrue(toggle.isChecked)
            assertEquals(listOf(true, true), writes)
            assertEquals(0, connections)
            panel.openMode(DevicePickerPanel.PageMode.GARAGE)
            assertEquals(View.GONE, panel.findViewWithTag<View>("picker_record_on_connect_row").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    override fun recoveryActionsRequestPermissionAndOpenSettingsSeparately() {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        var scans = 0
        var settings = 0
        var mapOpens = 0
        try {
            val panel = DevicePickerPanel(activity, onScan = { scans++ }, onOpenSettings = { settings++ }, onConnect = {})
            panel.onOpenMap = { mapOpens++ }
            panel.render(BlePresentation(), permitted = false, enabled = false, hasScanned = false)

            assertNull(panel.findViewWithTag<View>("picker_setup"))
            assertEquals(View.VISIBLE, checkNotNull(panel.findViewWithTag<View>("picker_recovery")).visibility)
            assertTrue(checkNotNull(panel.findViewWithTag<Button>("picker_recovery_primary")).performClick())
            assertEquals(1, scans)
            assertEquals(0, settings)
            assertEquals(View.VISIBLE, checkNotNull(panel.findViewWithTag<View>("picker_recovery_settings")).visibility)
            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_recovery_settings")).performClick())
            assertEquals(1, settings)
            val openMap = checkNotNull(panel.findViewWithTag<View>("picker_open_map"))
            assertEquals(View.VISIBLE, openMap.visibility)
            assertTrue(openMap.performClick())
            assertEquals(1, mapOpens)

            panel.render(BlePresentation(), permitted = true, enabled = false, hasScanned = false)
            assertEquals(View.VISIBLE, checkNotNull(panel.findViewWithTag<View>("picker_recovery")).visibility)
            assertEquals(View.GONE, checkNotNull(panel.findViewWithTag<View>("picker_recovery_settings")).visibility)
            assertEquals(View.VISIBLE, openMap.visibility)

            panel.render(BlePresentation(), permitted = true, enabled = true, hasScanned = false)
            assertEquals(View.GONE, checkNotNull(panel.findViewWithTag<View>("picker_recovery")).visibility)
            assertEquals(View.GONE, openMap.visibility)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun lastConnectedHeroCardShowsNearbyPresenceAndStable56dpButtonAcrossStates() {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val connectedIds = mutableListOf<String>()
        try {
            val ui = CutoutUi(activity)
            val panel = DevicePickerPanel(
                context = activity,
                onScan = {},
                onOpenSettings = {},
                onConnect = { connectedIds += it },
                nowWallClockMs = { 1_800_000_000_000L },
            )
            activity.setContentView(panel)

            val vehicleId = "AA:BB:CC:DD:EE:01"
            val heroVehicle = MobileGarageVehicleDto(
                platformIdentifier = vehicleId,
                displayName = "InMotion V14",
                nickname = "Trail Rig",
                vehicleKind = MobileVehicleKindDto.ELECTRIC_UNICYCLE,
                lastConnectedAtMs = 1_800_000_000_000uL,
                lastBatteryPercent = 84u,
                lastVoltageMv = 119_200u,
                lastOdometerMm = 123_000_000u,
                batteryObservedAtMs = 1_800_000_000_000uL,
            )
            panel.setGarageVehicles(listOf(heroVehicle))
            panel.render(BlePresentation(), permitted = true, enabled = true, hasScanned = true)
            layoutAtPhoneSize(activity, panel)

            val heroCard = checkNotNull(panel.findViewWithTag<View>("picker_last_vehicle_card"))
            assertEquals(View.VISIBLE, heroCard.visibility)
            assertEquals("Trail Rig", panel.findViewWithTag<TextView>("picker_last_name")?.text?.toString())
            panel.setGarageVehicles(listOf(heroVehicle.copy(nickname = null)))
            assertEquals(View.VISIBLE, panel.findViewWithTag<TextView>("picker_last_subtitle").visibility)
            assertTrue(panel.findViewWithTag<TextView>("picker_last_subtitle").text.isNotBlank())
            panel.setGarageVehicles(listOf(heroVehicle))
            assertEquals(
                activity.getString(R.string.picker_out_of_reach_status),
                panel.findViewWithTag<TextView>("picker_last_presence")?.text?.toString(),
            )

            val connectButton = checkNotNull(panel.findViewWithTag<Button>("picker_last_connect"))
            assertEquals(activity.getString(R.string.picker_connect), connectButton.text.toString())
            assertEquals(ui.dp(56), connectButton.height)
            val widthBefore = connectButton.width
            val topBefore = connectButton.top

            val nearbyCandidate = mobileDiscoveryCandidateFromAdvertisement(
                vehicleId,
                "InMotion V14",
                listOf(DiscoveryServiceUuid(uuidBytes("6E400001-B5A3-F393-E0A9-E50E24DCCA9E"))),
            )
            panel.render(
                BlePresentation(
                    devices = listOf(
                        NearbyPev(
                            id = vehicleId,
                            name = nearbyCandidate.displayName,
                            rssi = -52,
                            suggested = true,
                            candidate = nearbyCandidate,
                            advertisedName = "InMotion V14",
                        ),
                    ),
                ),
                permitted = true,
                enabled = true,
                hasScanned = true,
            )
            layoutAtPhoneSize(activity, panel)
            assertEquals(
                activity.getString(R.string.picker_nearby_status),
                panel.findViewWithTag<TextView>("picker_last_presence")?.text?.toString(),
            )

            assertTrue(connectButton.performClick())
            assertEquals(listOf(vehicleId), connectedIds)
            // A tap is only a request. A pending Rust attempt drives every row.
            assertTrue(connectButton.isEnabled)
            CutoutSessionStateHandle().use { state ->
                state.beginConnectionAttempt(vehicleId, 1uL)
                panel.render(
                    BlePresentation(phase = NativePhase.CONNECTING, session = state.linkView().session),
                    permitted = true, enabled = true, hasScanned = true,
                )
            }
            assertEquals(activity.getString(R.string.garage_connecting), connectButton.text.toString())
            assertFalse(connectButton.isEnabled)
            layoutAtPhoneSize(activity, panel)
            assertEquals(widthBefore, connectButton.width)
            assertEquals(ui.dp(56), connectButton.height)
            assertEquals(topBefore, connectButton.top)

            val replay = productionReplayPresentation()
            val replaySession = checkNotNull(replay.session)
            panel.render(
                replay.copy(
                    phase = NativePhase.IDLE,
                    problem = true,
                    session = replaySession.copy(
                        connection = replaySession.connection.copy(
                            token = replaySession.connection.token?.copy(platformIdentifier = vehicleId),
                            readiness = MobileConnectionReadinessDto.FAILED,
                        ),
                    ),
                ),
                permitted = true,
                enabled = true,
                hasScanned = true,
            )
            layoutAtPhoneSize(activity, panel)
            assertEquals(activity.getString(R.string.garage_retry), connectButton.text.toString())
            assertTrue(connectButton.isEnabled)
            assertEquals(widthBefore, connectButton.width)
            assertEquals(ui.dp(56), connectButton.height)
            assertEquals(topBefore, connectButton.top)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun autoConnectAndLastSavedRideWorkEvenWhenBluetoothIsDenied() {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val toggles = mutableListOf<Boolean>()
        val openedRides = mutableListOf<MobileRideRecordDto>()
        try {
            val panel = DevicePickerPanel(
                context = activity,
                onScan = {},
                onOpenSettings = {},
                onConnect = {},
                onToggleAutoConnect = { enabled -> toggles += enabled },
                onOpenLastRide = { openedRides += it },
            )
            activity.setContentView(panel)

            val lastRideCard = checkNotNull(panel.findViewWithTag<View>("picker_last_ride_card"))
            assertEquals(View.GONE, lastRideCard.visibility)

            assertNotNull(panel.findViewWithTag<Switch>("picker_record_on_connect"))
            panel.setAutoConnect(false)
            val switch = checkNotNull(panel.findViewWithTag<Switch>("picker_auto_connect"))
            assertTrue(switch.isEnabled)
            assertFalse(switch.isChecked)
            assertTrue(toggles.isEmpty())
            switch.isChecked = true
            assertEquals(listOf(true), toggles)
            switch.isChecked = false
            assertEquals(listOf(true, false), toggles)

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
            panel.setLastSavedRide(ride)
            panel.render(BlePresentation(), permitted = false, enabled = false, hasScanned = false)
            assertEquals(View.VISIBLE, lastRideCard.visibility)
            assertTrue(panel.findViewWithTag<TextView>("picker_last_ride_title")?.text?.toString()?.contains("Trail Rig") == true)
            assertTrue(lastRideCard.performClick())
            assertEquals(1, openedRides.size)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun garageRowBodyConnectsAndDeviceRowButtonIs56dpAndRemoveDialogShowsTitle() {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val connects = mutableListOf<String>()
        val removed = mutableListOf<String>()
        try {
            val ui = CutoutUi(activity)
            val panel = DevicePickerPanel(
                context = activity,
                onScan = {},
                onOpenSettings = {},
                onConnect = { connects += it },
                onRemoveGarageVehicle = { removed += it },
            )
            activity.setContentView(panel)

            val savedId = "AA:BB:CC:DD:EE:11"
            val nearbyId = "AA:BB:CC:DD:EE:22"
            panel.setGarageVehicles(
                listOf(
                    MobileGarageVehicleDto(
                        platformIdentifier = savedId,
                        displayName = "Veteran Lynx",
                        nickname = null,
                        vehicleKind = MobileVehicleKindDto.ELECTRIC_UNICYCLE,
                        lastConnectedAtMs = 1_800_000_000_000uL,
                        lastBatteryPercent = 70u,
                        lastVoltageMv = null,
                        lastOdometerMm = null,
                        batteryObservedAtMs = 1_800_000_000_000uL,
                    ),
                ),
            )
            val nearbyCandidate = mobileDiscoveryCandidateFromAdvertisement(
                nearbyId,
                "VESC",
                listOf(DiscoveryServiceUuid(uuidBytes("6E400001-B5A3-F393-E0A9-E50E24DCCA9E"))),
            )
            panel.render(
                BlePresentation(
                    devices = listOf(
                        NearbyPev(nearbyId, nearbyCandidate.displayName, -55, true, nearbyCandidate, "VESC"),
                    ),
                ),
                permitted = true,
                enabled = true,
                hasScanned = true,
            )
            layoutAtPhoneSize(activity, panel)

            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_scan_nav")).performClick())
            layoutAtPhoneSize(activity, panel)
            val nearbyRow = checkNotNull(panel.findViewWithTag<View>("picker_row:$nearbyId"))
            assertTrue(nearbyRow.isClickable)
            assertTrue(nearbyRow.minimumHeight >= ui.dp(56))

            assertTrue(checkNotNull(panel.findViewWithTag<View>("nested.back")).performClick())
            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_garage_nav")).performClick())
            layoutAtPhoneSize(activity, panel)

            val garageRow = checkNotNull(panel.findViewWithTag<View>("picker_garage_row:$savedId"))
            assertTrue(garageRow.performClick())
            assertEquals(listOf(savedId), connects)

            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_garage_menu:$savedId")).performClick())
            val editDialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(editDialog.isShowing)
            val editWindow = checkNotNull(editDialog.window)
            assertTrue(checkNotNull(editWindow.decorView.findViewWithTag<View>("picker_garage_edit_remove")).performClick())
            val dialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(dialog.isShowing)
            val dialogTitle = shadowOf(dialog).title.toString()
            assertEquals(activity.getString(R.string.picker_remove_vehicle_title), dialogTitle)
            dialog.getButton(DialogInterface.BUTTON_POSITIVE).performClick()
            shadowOf(activity.mainLooper).idle()
            assertEquals(listOf(savedId), removed)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun findAnotherVehicleEntersScanModeAndStartsScanningWhenIdle() {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        var scans = 0
        var findAnotherCalls = 0
        try {
            val panel = DevicePickerPanel(
                context = activity,
                onScan = { scans++ },
                onOpenSettings = {},
                onConnect = {},
                onFindAnother = { findAnotherCalls++ },
            )
            activity.setContentView(panel)
            panel.setGarageVehicles(
                listOf(
                    MobileGarageVehicleDto(
                        platformIdentifier = "AA:BB:CC:DD:EE:11",
                        displayName = "Veteran Lynx",
                        nickname = null,
                        vehicleKind = MobileVehicleKindDto.ELECTRIC_UNICYCLE,
                        lastConnectedAtMs = 1_800_000_000_000uL,
                        lastBatteryPercent = 70u,
                        lastVoltageMv = null,
                        lastOdometerMm = null,
                        batteryObservedAtMs = 1_800_000_000_000uL,
                    ),
                ),
            )
            panel.render(BlePresentation(scanning = false), permitted = true, enabled = true, hasScanned = false)
            layoutAtPhoneSize(activity, panel)

            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_scan_nav")).performClick())
            assertEquals(View.VISIBLE, checkNotNull(panel.findViewWithTag<View>("picker_scan_footer")).visibility)
            assertEquals(1, findAnotherCalls)
            assertEquals(1, scans)

            // Back to Devices, then Garage -> Find another vehicle when already scanning should not re-trigger onScan.
            assertTrue(checkNotNull(panel.findViewWithTag<View>("nested.back")).performClick())
            panel.render(BlePresentation(scanning = true), permitted = true, enabled = true, hasScanned = false)
            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_garage_nav")).performClick())
            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_garage_find_another")).performClick())
            assertEquals(View.VISIBLE, checkNotNull(panel.findViewWithTag<View>("picker_scan_footer")).visibility)
            assertEquals(2, findAnotherCalls)
            assertEquals(1, scans)

            // When scanning stops, tapping Find another vehicle from Garage starts a fresh scan.
            assertTrue(checkNotNull(panel.findViewWithTag<View>("nested.back")).performClick())
            panel.render(BlePresentation(scanning = false), permitted = true, enabled = true, hasScanned = true)
            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_garage_nav")).performClick())
            assertTrue(checkNotNull(panel.findViewWithTag<View>("picker_garage_find_another")).performClick())
            assertEquals(3, findAnotherCalls)
            assertEquals(2, scans)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun emptyGarageDevicesShowsInlineNearbyScanWhenBluetoothIsReady() {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        var scans = 0
        var stops = 0
        val connects = mutableListOf<String>()
        try {
            val panel = DevicePickerPanel(
                context = activity,
                onScan = { scans++ },
                onStopScan = { stops++ },
                onOpenSettings = {},
                onConnect = { connects += it },
            )
            activity.setContentView(panel)
            panel.setGarageVehicles(emptyList())

            // When Bluetooth is blocked, keep recovery card and hide inline scan stream.
            panel.render(BlePresentation(), permitted = false, enabled = false, hasScanned = false)
            layoutAtPhoneSize(activity, panel)
            assertEquals(View.VISIBLE, checkNotNull(panel.findViewWithTag<View>("picker_recovery")).visibility)
            assertEquals(View.GONE, checkNotNull(panel.findViewWithTag<View>("picker_nearby_header")).visibility)
            assertEquals(View.GONE, checkNotNull(panel.findViewWithTag<View>("picker_scan_footer")).visibility)

            // The empty Devices root keeps discovery compact; scan controls belong to Nearby.
            val nearbyId = "AA:BB:CC:DD:EE:33"
            val candidate = mobileDiscoveryCandidateFromAdvertisement(
                nearbyId,
                "InMotion V14",
                listOf(DiscoveryServiceUuid(uuidBytes("6E400001-B5A3-F393-E0A9-E50E24DCCA9E"))),
            )
            panel.render(
                BlePresentation(
                    scanning = true,
                    devices = listOf(NearbyPev(nearbyId, candidate.displayName, -50, true, candidate, "InMotion V14")),
                ),
                permitted = true,
                enabled = true,
                hasScanned = false,
            )
            layoutAtPhoneSize(activity, panel)

            val garageNav = checkNotNull(panel.findViewWithTag<View>("picker_garage_nav"))
            val scanNav = checkNotNull(panel.findViewWithTag<View>("picker_scan_nav"))
            val nearbyHeader = checkNotNull(panel.findViewWithTag<TextView>("picker_nearby_header"))
            val statusText = checkNotNull(panel.findViewWithTag<TextView>("picker_status_text"))
            val spinner = checkNotNull(panel.findViewWithTag<View>("picker_spinner"))
            val row = checkNotNull(panel.findViewWithTag<View>("picker_row:$nearbyId"))
            val scanFooter = checkNotNull(panel.findViewWithTag<View>("picker_scan_footer"))
            val scanToggle = checkNotNull(panel.findViewWithTag<TextView>("picker_scan_stop"))
            val demoNav = checkNotNull(panel.findViewWithTag<View>("picker_demo_nav"))

            assertEquals(View.VISIBLE, garageNav.visibility)
            assertEquals(View.VISIBLE, scanNav.visibility)
            assertEquals(View.GONE, nearbyHeader.visibility)
            assertEquals(View.VISIBLE, statusText.visibility)
            assertEquals(activity.getString(R.string.picker_status_scanning), statusText.text.toString())
            assertEquals(View.VISIBLE, spinner.visibility)
            assertEquals(View.VISIBLE, row.visibility)
            assertEquals(View.GONE, scanFooter.visibility)
            assertEquals(View.GONE, checkNotNull(panel.findViewWithTag<View>("picker_recovery")).visibility)
            assertTrue(garageNav.top < scanNav.top)
            assertTrue(scanNav.top < demoNav.top)

            assertTrue(row.performClick())
            assertEquals(listOf(nearbyId), connects)
            assertFalse(scanToggle.isShown)

            assertTrue(scanNav.performClick())
            assertEquals(View.VISIBLE, scanFooter.visibility)
            assertTrue(scanToggle.performClick())
            assertEquals(1, stops)

            panel.render(
                BlePresentation(
                    scanning = false,
                    devices = listOf(NearbyPev(nearbyId, candidate.displayName, -50, true, candidate, "InMotion V14")),
                ),
                permitted = true,
                enabled = true,
                hasScanned = true,
            )
            layoutAtPhoneSize(activity, panel)
            assertEquals(View.GONE, scanFooter.visibility)
            assertTrue(scanNav.performClick())
            assertEquals(View.VISIBLE, scanFooter.visibility)
            assertEquals(activity.getString(R.string.picker_scan_again), scanToggle.text.toString())
            assertTrue(scanToggle.performClick())
            assertEquals(2, scans)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    private fun layoutAtPhoneSize(activity: Activity, view: View) {
        val density = activity.resources.displayMetrics.density
        val width = (393 * density).toInt()
        val height = (852 * density).toInt()
        view.measure(
            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, width, height)
    }

    private fun uuidBytes(id: String): ByteArray {
        val uuid = UUID.fromString(id)
        return ByteBuffer.allocate(16)
            .putLong(uuid.mostSignificantBits)
            .putLong(uuid.leastSignificantBits)
            .array()
    }
}
