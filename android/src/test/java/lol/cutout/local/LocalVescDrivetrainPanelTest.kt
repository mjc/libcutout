package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import android.app.Activity
import android.os.Looper
import android.text.InputFilter
import android.text.InputType
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.TextView
import lol.cutout.AndroidBleClient
import lol.cutout.BlePresentation
import lol.cutout.CutoutApplication
import lol.cutout.CutoutUi
import lol.cutout.DrivetrainPanel
import lol.cutout.MainActivity
import lol.cutout.NativeReceipt
import lol.cutout.PevSession
import lol.cutout.R
import lol.cutout.RideDashboardView
import lol.cutout.SettingsPanel
import lol.cutout.wireBytes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowAlertDialog
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptSnapshotDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDeviceIdentityDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileSessionOutputDto
import uniffi.cutout_mobile_ffi.MobileSettingsDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationQueryStateDto
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainDraft
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainException
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.userSelectableVehicleKinds
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = LocalTestApplication::class)
class LocalVescDrivetrainPanelTest {
    @Test
    fun controllerGeometryArrivingAfterEmptyLoadOnlyFillsUntouchedFields() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val attempt = MobileConnectionAttemptTokenDto(platformIdentifier = "late-config", generation = 1UL)
        var finishLoad: ((Result<MobileVescDrivetrainDraft?>) -> Unit)? = null
        var saved = false
        try {
            val panel = DrivetrainPanel(
                activity,
                load = { _, done -> finishLoad = done },
                save = { _, _, done -> saved = true; done(Result.failure(IllegalStateException("unexpected save"))) },
            )
            activity.setContentView(panel)
            panel.bind(attempt)
            val initial = MobileVescDrivetrainDraft("90", "14", "2.5")
            panel.updateControllerSuggestion(attempt, initial)
            checkNotNull(finishLoad)(Result.success(null))
            awaitEnabled(panel, "vesc.drivetrain.review")
            assertEquals("90", field(panel, "wheel-diameter").text.toString())
            assertEquals("14", field(panel, "motor-pole-pairs").text.toString())

            field(panel, "wheel-diameter").setText("91")
            panel.updateControllerSuggestion(attempt, MobileVescDrivetrainDraft("95", "16", "3"))
            assertEquals("91", field(panel, "wheel-diameter").text.toString())
            assertEquals("16", field(panel, "motor-pole-pairs").text.toString())
            assertEquals("3", field(panel, "reduction").text.toString())
            assertFalse(saved)

            val nextAttempt = attempt.copy(generation = 2UL)
            panel.bind(nextAttempt)
            assertEquals("", field(panel, "wheel-diameter").text.toString())
            assertEquals("", field(panel, "motor-pole-pairs").text.toString())
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun fragmentedRefloatMotorConfigFromRustPrefillsStandardEditorWithoutSaving() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val state = CutoutSessionStateHandle()
        val id = "android-refloat-config-${UUID.randomUUID()}"
        val token = checkNotNull(state.beginConnectionAttempt(id, 0UL).token)
        state.connectionLinkEstablished(token)
        var clock = 1UL
        val outputs = mutableListOf<MobileSessionOutputDto>()
        val session = PevSession(state, token, { clock }, { outputs += it }) { _, _, _ -> }
        val identity = byteArrayOf(
            2, 20, 157.toByte(), 7, 1, 2, 97, 98, 99, 49, 50, 51, 0,
            117, 115, 101, 114, 104, 97, 115, 104, 0, 38, 208.toByte(), 3,
        )
        val channel = UUID.fromString("6e400003-b5a3-f393-e0a9-e50e24dcca9e").wireBytes()
        val service = UUID.fromString("6e400001-b5a3-f393-e0a9-e50e24dcca9e").wireBytes()
        session.notification(channel, service, identity)
        val query = checkNotNull(outputs.first { it.applicationQuery != null }.applicationQuery)
        session.applicationQueryReceipt(query, 0U, 1U, NativeReceipt.SUBMITTED)
        session.notification(channel, service, refloatInfoFrame())
        session.notification(channel, service, vescFrame(byteArrayOf(
            50, 0, 2, 161.toByte(), 138.toByte(), 0, 0, 0, 0, 0, 4, 0, 0, 3, 221.toByte(),
            1, 119, 255.toByte(), 255.toByte(), 170.toByte(), 43, 0, 7,
        )))
        assertEquals(MobileVescApplicationDiscoveryDto.REFLOAT, state.deviceSessionSnapshot().identity?.vescApplication)

        val motor = ByteArray(488)
        motor.putIntBE(0, 1_470_992_211)
        motor[452] = 30
        motor.putFloatBE(453, 1.25f)
        motor.putFloatBE(457, 0.279_125f)
        motor[461] = 0
        motor[462] = 20
        motor.putFloatBE(463, 10.5f)
        val response = byteArrayOf(14) + motor
        val framedResponse = vescFrame(response)
        framedResponse.asList().chunked(20).forEach { bytes ->
            clock += 1UL
            session.notification(channel, service, bytes.toByteArray())
        }
        assertEquals(1UL, state.deviceSessionSnapshot().vescMotorConfigurationRevision)
        framedResponse.asList().chunked(20).forEach { bytes ->
            clock += 1UL
            session.notification(channel, service, bytes.toByteArray())
        }
        assertEquals(1UL, state.deviceSessionSnapshot().vescMotorConfigurationRevision)
        val config = checkNotNull(state.connectionVescMotorConfiguration(token))
        assertEquals(20.toUByte(), config.seriesCells)
        assertEquals(10_500u, config.configuredCapacityMah)
        assertEquals(777u, config.ratedPackEnergyWh)
        assertEquals("279.125", config.drivetrainDraft?.wheelDiameterMm)

        val panel = DrivetrainPanel(
            activity,
            load = { attempt, done -> done(Result.success(state.connectionVescDrivetrain(attempt))) },
            save = { _, _, done -> done(Result.failure(IllegalStateException("unexpected save"))) },
        )
        try {
            activity.setContentView(panel)
            panel.bind(token)
            panel.updateControllerSuggestion(token, config.drivetrainDraft)
            awaitEnabled(panel, "vesc.drivetrain.review")
            assertEquals("279.125", field(panel, "wheel-diameter").text.toString())
            assertEquals("15", field(panel, "motor-pole-pairs").text.toString())
            assertEquals("1.25", field(panel, "reduction").text.toString())
            field(panel, "wheel-diameter").setText("280")
            panel.updateControllerSuggestion(token, config.drivetrainDraft)
            assertEquals("280", field(panel, "wheel-diameter").text.toString())
            assertNull(state.connectionVescDrivetrain(token))

            val ride = RideDashboardView(activity, {}, {})
            val sessionSnapshot = state.deviceSessionSnapshot()
            activity.setContentView(ride)
            ride.render(BlePresentation(
                link = fixtureLink(sessionSnapshot.copy(connection = sessionSnapshot.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED))),
                telemetry = state.connectionTelemetrySnapshot(token),
                vescMotorConfiguration = config,
            ))
            val details = ride.currentDetailsSnapshot().associate { it.label to it.value }
            val labels = CutoutUi(activity)
            assertEquals("20S", details[labels.label("vesc.configuration.mc.si_battery_cells")])
            assertEquals(labels.label("vesc.configuration.choice.mc.si_battery_type.0"), details[labels.label("vesc.configuration.mc.si_battery_type")])
            assertEquals("10.5 Ah · 777 Wh", details[labels.label("vesc.configuration.mc.si_battery_ah")])
            assertEquals("279.125 mm", details[labels.label("vesc.drivetrain.wheel_diameter")])
            ride.render(BlePresentation(
                link = fixtureLink(sessionSnapshot.copy(
                    connection = sessionSnapshot.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    identity = sessionSnapshot.identity?.copy(vescApplication = MobileVescApplicationDiscoveryDto.ABSENT),
                )),
                telemetry = state.connectionTelemetrySnapshot(token),
                vescMotorConfiguration = config,
            ))
            assertEquals("10.5 Ah · 777 Wh", ride.currentDetailsSnapshot().associate { it.label to it.value }[labels.label("vesc.configuration.mc.si_battery_ah")])
            state.beginConnectionAttempt("other-controller", clock + 1UL)
            assertEquals(0UL, state.deviceSessionSnapshot().vescMotorConfigurationRevision)
            assertNull(state.connectionVescMotorConfiguration(token))
        } finally {
            state.disconnectConnectionAttempt()
            host.pause().stop().destroy()
        }
    }

    /** Host UI proof with simulated BLE observations; selection and saves use production owners. */
    @Test
    @Config(qualifiers = "w430dp-h932dp-night-xhdpi")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun mainActivitySelectsEskateOpensTuneAndReopensTheDurableDrivetrain() {
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        var activity = host.get()
        val app = activity.application as CutoutApplication
        val client = app.bluetooth
        client.observe(null)
        client.stopScan()
        awaitResult<Boolean> { client.diagnosticRecordingEnabled(it) }.getOrThrow()
        val state = awaitResult<CutoutSessionStateHandle> { done ->
            app.rides.withDatabase({ app.sessionStateForNativeOwner() }, done)
        }.getOrThrow()
        val id = "android-main-flow-${UUID.randomUUID()}"
        val token = standardVesc(state, id)
        fun observeFixture() {
            val current = checkNotNull(state.deviceSessionSnapshot().connection.token)
            val frame = BlePresentation(
                link = fixtureLink(state.deviceSessionSnapshot()),
                telemetry = state.connectionTelemetrySnapshot(current),
                settings = state.settings(),
            )
            val owner = org.robolectric.util.ReflectionHelpers.getField<android.os.Handler>(client, "owner")
            awaitResult<Unit> { done ->
                check(owner.post {
                    done(runCatching {
                        org.robolectric.util.ReflectionHelpers.setField(client, "view", frame)
                        org.robolectric.util.ReflectionHelpers.setField(client, "latestPresentation", frame)
                    })
                })
            }.getOrThrow()
            activity.render(frame)
        }
        try {
            observeFixture()
            val candidate = state.connectionAdmissionCandidate(token.platformIdentifier, "VESC", false)
            assertNull(candidate.connectionRoute)
            assertEquals(MobileProtocolFamilyDto.VESC, candidate.protocolFamily)
            assertNull(candidate.electricUnicycleModel)
            clickNavigation(activity, R.string.ride)
            val choose = checkNotNull(activity.window.decorView.findViewWithTag<View>("ride.choose-vehicle-kind"))
            assertTrue(choose.isShown)
            assertTrue(choose.performClick())
            val dialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(dialog.isShowing)
            awaitCondition("Vehicle choices did not finish showing") { dialog.listView.tag == "device.type.selection" }
            assertEquals("device.type.selection", dialog.listView.tag)
            val index = userSelectableVehicleKinds().indexOf(MobileVehicleKindDto.ESKATE)
            assertTrue(index >= 0)
            val choices = dialog.listView.adapter
            val choice = choices.getView(index, null, dialog.listView)
            assertEquals("device.type.choice.eskate", choice.tag)
            assertTrue(dialog.listView.performItemClick(choice, index, choices.getItemId(index)))
            awaitCondition("Vehicle type was not committed by the dialog") {
                state.deviceSessionSnapshot().identity?.vehicleKind == MobileVehicleKindDto.ESKATE
            }
            assertEquals(MobileVehicleKindDto.ESKATE, awaitResult<MobileVehicleKindDto?> { done ->
                app.rides.withDatabase({ it.userVehicleKind(id) }, done)
            }.getOrThrow())
            observeFixture()
            val speed = checkNotNull(activity.window.decorView.findViewWithTag<TextView>("ride.hero.speed"))
            assertTrue(speed.isShown)
            assertEquals(activity.getString(R.string.unavailable), speed.text.toString())
            assertEquals("—", speed.text.toString())
            NativeSurfaceCapture.save(
                activity.window.decorView,
                "host-main-eskate-ride-missing-geometry",
                widthDp = 430,
                heightDp = 932,
            )
            clickNavigation(activity, R.string.configuration)
            val editor = checkNotNull(activity.window.decorView.findViewWithTag<View>("vesc.drivetrain.editor"))
            assertTrue(editor.isShown)
            awaitEnabled(editor, "vesc.drivetrain.review")
            field(editor, "wheel-diameter").setText("90.125")
            field(editor, "motor-pole-pairs").setText("7")
            field(editor, "reduction").setText("2.750")
            assertTrue(editor.findViewWithTag<View>("vesc.drivetrain.review").performClick())
            assertTrue(editor.findViewWithTag<View>("vesc.drivetrain.review-screen").isShown)
            assertTrue(editor.findViewWithTag<View>("vesc.drivetrain.save").performClick())
            awaitEnabled(editor, "vesc.drivetrain.review")
            val expected = MobileVescDrivetrainDraft("90.125", "7", "2.75")
            assertEquals(expected, state.connectionVescDrivetrain(token))
            assertEquals("2.75", field(editor, "reduction").text.toString())
            NativeSurfaceCapture.save(
                activity.window.decorView,
                "host-main-eskate-tune-saved",
                widthDp = 430,
                heightDp = 932,
            )

            val reconnected = standardVesc(state, id)
            assertNull(state.connectionVescDrivetrain(reconnected))
            awaitResult<Unit> { done ->
                app.rides.withDatabase({ database ->
                    val savedKind = checkNotNull(database.userVehicleKind(id))
                    check(state.restoreConnectionVehicleKind(reconnected, savedKind))
                }, done)
            }.getOrThrow()
            observeFixture()
            awaitEnabled(editor, "vesc.drivetrain.review")
            assertEquals(expected, state.connectionVescDrivetrain(reconnected))
            assertEquals("90.125", field(editor, "wheel-diameter").text.toString())
            assertEquals("2.75", field(editor, "reduction").text.toString())

            host.recreate()
            activity = host.get()
            assertSame(app, activity.application)
            client.observe(null)
            client.stopScan()
            awaitResult<Boolean> { client.diagnosticRecordingEnabled(it) }.getOrThrow()
            observeFixture()
            val recreated = checkNotNull(activity.window.decorView.findViewWithTag<View>("vesc.drivetrain.editor"))
            assertNotSame(editor, recreated)
            assertTrue(recreated.isShown)
            awaitEnabled(recreated, "vesc.drivetrain.review")
            assertEquals("90.125", field(recreated, "wheel-diameter").text.toString())
            assertEquals("7", field(recreated, "motor-pole-pairs").text.toString())
            assertEquals("2.75", field(recreated, "reduction").text.toString())
            clickNavigation(activity, R.string.ride)
            clickNavigation(activity, R.string.configuration)
            assertTrue(recreated.isShown)
            assertEquals(expected, state.connectionVescDrivetrain(reconnected))
        } finally {
            client.observe(null)
            state.disconnectConnectionAttempt()
            client.disconnect()
            awaitResult<Boolean> { client.diagnosticRecordingEnabled(it) }.getOrThrow()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun fractionalDraftUsesRustValidationAndReopensFromTheProductionDatabaseOwner() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val app = activity.application as CutoutApplication
        val client = AndroidBleClient(activity)
        val state = awaitResult<CutoutSessionStateHandle> { done ->
            app.rides.withDatabase({ app.sessionStateForNativeOwner() }, done)
        }.getOrThrow()
        val token = standardVesc(state, "android-drivetrain-${UUID.randomUUID()}")
        try {
            val panel = DrivetrainPanel(activity, client::loadVescDrivetrain, client::saveVescDrivetrain)
            activity.setContentView(panel)
            panel.bind(token)
            awaitEnabled(panel, "vesc.drivetrain.review")
            field(panel, "wheel-diameter").setText("90.125")
            field(panel, "motor-pole-pairs").setText("7")
            field(panel, "reduction").setText("2.750")
            panel.findViewWithTag<View>("vesc.drivetrain.review").performClick()
            assertEquals("90.125", panel.findViewWithTag<TextView>("vesc.drivetrain.review.wheel-diameter").text.toString())
            assertEquals("7", panel.findViewWithTag<TextView>("vesc.drivetrain.review.motor-pole-pairs").text.toString())
            assertEquals("2.750", panel.findViewWithTag<TextView>("vesc.drivetrain.review.reduction").text.toString())
            panel.findViewWithTag<View>("vesc.drivetrain.save").performClick()
            awaitEnabled(panel, "vesc.drivetrain.review")
            assertEquals("90.125", field(panel, "wheel-diameter").text.toString())
            assertEquals("2.75", field(panel, "reduction").text.toString())
            val saved = awaitResult<MobileVescDrivetrainDraft?> { client.loadVescDrivetrain(token, it) }.getOrThrow()
            assertEquals("90.125", saved?.wheelDiameterMm)
            field(panel, "reduction").setText("0")
            panel.findViewWithTag<View>("vesc.drivetrain.review").performClick()
            panel.findViewWithTag<View>("vesc.drivetrain.save").performClick()
            awaitEnabled(panel, "vesc.drivetrain.review")
            assertNotNull(field(panel, "reduction").error)
            // Typed values stay intact after validation failure so the user can correct them.
            assertEquals("0", field(panel, "reduction").text.toString())
            assertEquals(saved, awaitResult<MobileVescDrivetrainDraft?> { client.loadVescDrivetrain(token, it) }.getOrThrow())

            val reconnected = standardVesc(state, token.platformIdentifier)
            val reopened = DrivetrainPanel(activity, client::loadVescDrivetrain, client::saveVescDrivetrain)
            activity.setContentView(reopened)
            reopened.bind(reconnected)
            awaitEnabled(reopened, "vesc.drivetrain.review")
            assertEquals("90.125", field(reopened, "wheel-diameter").text.toString())
            assertEquals("2.75", field(reopened, "reduction").text.toString())
            assertTrue(awaitResult<MobileVescDrivetrainDraft> { done ->
                client.saveVescDrivetrain(token, MobileVescDrivetrainDraft("100", "7", "3"), done)
            }.exceptionOrNull() is MobileVescDrivetrainException.ConnectionUnavailable)
        } finally {
            state.disconnectConnectionAttempt()
            val closed = CountDownLatch(1)
            client.close { closed.countDown() }
            assertTrue(awaitWithMainLooper(closed, 10, TimeUnit.SECONDS))
            host.pause().stop().destroy()
        }
    }

    @Test
    fun reviewStepRetainsTypedValuesOnValidationFailureAndInvalidatesOnVehicleSwitch() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val first = MobileConnectionAttemptTokenDto(platformIdentifier = "first-board", generation = 1UL)
            val second = MobileConnectionAttemptTokenDto(platformIdentifier = "second-board", generation = 2UL)
            val savedAttempts = mutableListOf<MobileConnectionAttemptTokenDto>()
            val panel = DrivetrainPanel(
                activity,
                load = { token, done ->
                    val draft = if (token == first) {
                        MobileVescDrivetrainDraft("90", "7", "2.5")
                    } else {
                        MobileVescDrivetrainDraft("105", "10", "3.0")
                    }
                    done(Result.success(draft))
                },
                save = { token, draft, done ->
                    savedAttempts += token
                    if (draft.motorPolePairs == "0") {
                        done(Result.failure(MobileVescDrivetrainException.InvalidMotorPolePairs()))
                    } else {
                        done(Result.success(draft))
                    }
                },
            )
            activity.setContentView(panel)
            panel.bind(first)
            field(panel, "wheel-diameter").setText("95")
            field(panel, "motor-pole-pairs").setText("0")
            field(panel, "reduction").setText("2.8")
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.review").performClick())
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.review-screen").isShown)
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.edit").performClick())
            assertFalse(panel.findViewWithTag<View>("vesc.drivetrain.review-screen").isShown)
            assertEquals("95", field(panel, "wheel-diameter").text.toString())
            assertEquals("0", field(panel, "motor-pole-pairs").text.toString())

            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.review").performClick())
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.save").performClick())
            assertEquals(1, savedAttempts.size)
            assertFalse(panel.findViewWithTag<View>("vesc.drivetrain.review-screen").isShown)
            assertNotNull(field(panel, "motor-pole-pairs").error)
            assertEquals("95", field(panel, "wheel-diameter").text.toString())
            assertEquals("0", field(panel, "motor-pole-pairs").text.toString())
            assertEquals("2.8", field(panel, "reduction").text.toString())

            field(panel, "motor-pole-pairs").setText("7")
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.review").performClick())
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.review-screen").isShown)
            // Switching vehicles while reviewing must invalidate the stale review and load the replacement vehicle.
            panel.bind(second)
            assertFalse(panel.findViewWithTag<View>("vesc.drivetrain.review-screen").isShown)
            assertEquals("105", field(panel, "wheel-diameter").text.toString())
            assertEquals("10", field(panel, "motor-pole-pairs").text.toString())
            assertEquals("3.0", field(panel, "reduction").text.toString())
            assertEquals(1, savedAttempts.size)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun typeSelectionUsesRustChoicesAndPersistsOnlyTheRequestedDevice() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val app = host.get().application as CutoutApplication
        val client = AndroidBleClient(host.get())
        val state = awaitResult<CutoutSessionStateHandle> { done ->
            app.rides.withDatabase({ app.sessionStateForNativeOwner() }, done)
        }.getOrThrow()
        val id = "android-type-${UUID.randomUUID()}"
        val token = standardVesc(state, id)
        try {
            assertEquals(MobileVehicleKindDto.UNKNOWN, state.deviceSessionSnapshot().identity?.vehicleKind)
            assertTrue(userSelectableVehicleKinds().contains(MobileVehicleKindDto.ESKATE))
            val selected = awaitResult<MobileDeviceSessionSnapshotDto> {
                client.selectVehicleKind(token, MobileVehicleKindDto.ESKATE, it)
            }.getOrThrow()
            assertEquals(MobileVehicleKindDto.ESKATE, selected.identity?.vehicleKind)
            assertEquals(MobileVehicleClassificationProvenanceDto.USER_PROVIDED, selected.identity?.classificationProvenance)
            assertEquals(MobileVehicleKindDto.ESKATE, awaitResult<MobileVehicleKindDto?> { done ->
                app.rides.withDatabase({ it.userVehicleKind(id) }, done)
            }.getOrThrow())
            val replacement = standardVesc(state, "android-other-${UUID.randomUUID()}")
            assertTrue(awaitResult<MobileDeviceSessionSnapshotDto> {
                client.selectVehicleKind(token, MobileVehicleKindDto.EBIKE, it)
            }.isFailure)
            assertEquals(replacement, state.deviceSessionSnapshot().connection.token)
            assertEquals(MobileVehicleKindDto.UNKNOWN, state.deviceSessionSnapshot().identity?.vehicleKind)
            assertNull(awaitResult<MobileVehicleKindDto?> { done ->
                app.rides.withDatabase({ it.userVehicleKind(replacement.platformIdentifier) }, done)
            }.getOrThrow())
        } finally {
            state.disconnectConnectionAttempt()
            val closed = CountDownLatch(1)
            client.close { closed.countDown() }
            assertTrue(awaitWithMainLooper(closed, 10, TimeUnit.SECONDS))
            host.pause().stop().destroy()
        }
    }

    @Test
    fun tuneKeepsDrivetrainEditorsAndUserDraftWhenSpeedArrives() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        try {
            CutoutSessionStateHandle().use { state ->
                standardVesc(state, "tune-persistence")
                var choicesOpened = 0
                val panel = SettingsPanel(
                    host.get(),
                    "test-owner",
                    onChooseVehicleKind = { choicesOpened++ },
                    loadDrivetrain = { _, done -> done(Result.success(MobileVescDrivetrainDraft("90.125", "7", "2.75"))) },
                    saveDrivetrain = { _, draft, done -> done(Result.success(draft)) },
                    submit = { _, _, _, _ -> },
                )
                host.get().setContentView(panel)
                val value = BlePresentation(link = fixtureLink(state.deviceSessionSnapshot()))
                panel.renderVehicleSetup(value)
                val editor = checkNotNull(panel.findViewWithTag<View>("vesc.drivetrain.editor"))
                val diameter = field(editor, "wheel-diameter")
                diameter.setText("105.5")
                assertTrue(editor.isShown)
                assertTrue(panel.findViewWithTag<View>("settings.choose-vehicle-kind").performClick())
                assertEquals(1, choicesOpened)
                val measuredSpeed = lol.cutout.ffitest.productionReplayPresentation().telemetry
                assertNotNull(measuredSpeed?.speed)
                panel.renderVehicleSetup(value.copy(telemetry = measuredSpeed))
                assertSame(editor, panel.findViewWithTag<View>("vesc.drivetrain.editor"))
                assertTrue(editor.isShown)
                assertSame(diameter, field(editor, "wheel-diameter"))
                assertEquals("105.5", diameter.text.toString())
            }
        } finally { host.pause().stop().destroy() }
    }

    @Test
    fun loadFailureRequiresRetryAndLateCompletionCannotReplaceAnotherConnectionDraft() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val first = MobileConnectionAttemptTokenDto(platformIdentifier = "first", generation = 1UL)
            val second = MobileConnectionAttemptTokenDto(platformIdentifier = "second", generation = 2UL)
            val loads = mutableListOf<(Result<MobileVescDrivetrainDraft?>) -> Unit>()
            val saves = mutableListOf<(Result<MobileVescDrivetrainDraft>) -> Unit>()
            val panel = DrivetrainPanel(
                activity,
                load = { _, completed -> loads += completed },
                save = { _, _, completed -> saves += completed },
            )
            activity.setContentView(panel)
            panel.bind(first)
            loads.removeAt(0)(Result.failure(IllegalStateException("storage unavailable")))
            assertFalse(panel.findViewWithTag<View>("vesc.drivetrain.review").isEnabled)
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.retry-load").isShown)
            panel.findViewWithTag<View>("vesc.drivetrain.retry-load").performClick()
            loads.removeAt(0)(Result.success(null))
            field(panel, "wheel-diameter").setText("90.125")
            field(panel, "motor-pole-pairs").setText("7")
            field(panel, "reduction").setText("2.750")
            panel.findViewWithTag<View>("vesc.drivetrain.review").performClick()
            panel.findViewWithTag<View>("vesc.drivetrain.save").performClick()
            panel.bind(second)
            loads.removeAt(0)(Result.success(MobileVescDrivetrainDraft("105.5", "10", "1.125")))
            saves.removeAt(0)(Result.success(MobileVescDrivetrainDraft("90.125", "7", "2.750")))
            assertEquals("105.5", field(panel, "wheel-diameter").text.toString())
            assertEquals("1.125", field(panel, "reduction").text.toString())
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.review").isEnabled)
        } finally { host.pause().stop().destroy() }
    }

    @Test
    fun commaDecimalStaysInTheEditorAndSavesAsAPeriod() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = MobileConnectionAttemptTokenDto(platformIdentifier = "comma", generation = 1UL)
            var saved: MobileVescDrivetrainDraft? = null
            val panel = DrivetrainPanel(
                activity,
                load = { _, completed -> completed(Result.success(MobileVescDrivetrainDraft("90.125", "7", "2.75"))) },
                save = { _, draft, completed ->
                    saved = draft
                    completed(Result.success(draft))
                },
            )
            activity.setContentView(panel)
            panel.bind(token)
            val diameter = field(panel, "wheel-diameter")
            val reduction = field(panel, "reduction")
            assertEquals(InputType.TYPE_CLASS_NUMBER, reduction.inputType and InputType.TYPE_MASK_CLASS)
            assertNotEquals(0, reduction.inputType and InputType.TYPE_NUMBER_FLAG_DECIMAL)
            assertEquals("90.125", diameter.text.toString())
            assertEquals("2.75", reduction.text.toString())
            assertEquals("2,5", accepted(reduction, "2,5"))
            assertEquals("90.125", accepted(diameter, "90.125"))
            diameter.setText("210,5")
            reduction.setText("2,5")
            assertEquals("210,5", diameter.text.toString())
            assertEquals("2,5", reduction.text.toString())
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.review").performClick())
            assertTrue(panel.findViewWithTag<View>("vesc.drivetrain.save").performClick())
            assertEquals(MobileVescDrivetrainDraft("210.5", "7", "2.5"), saved)
            assertEquals("210.5", diameter.text.toString())
            assertEquals("2.5", reduction.text.toString())
        } finally { host.pause().stop().destroy() }
    }

    @Test
    fun unsavedDrivetrainDraftSurvivesActivityStateRestore() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val attempt = MobileConnectionAttemptTokenDto(platformIdentifier = "draft-wheel", generation = 1UL)
            val persisted = MobileVescDrivetrainDraft("90", "7", "2.5")
            var failNextLoad = false
            fun panel() = SettingsPanel(
                activity,
                "drivetrain-recreation",
                loadDrivetrain = { _, done ->
                    if (failNextLoad) {
                        failNextLoad = false
                        done(Result.failure(IllegalStateException("storage unavailable")))
                    } else {
                        done(Result.success(persisted))
                    }
                },
                saveDrivetrain = { _, draft, done -> done(Result.success(draft)) },
                submit = { _, _, _, _ -> },
            )
            fun show(panel: SettingsPanel, value: BlePresentation) {
                activity.setContentView(panel)
                panel.restoreUiState(null)
                panel.render(value.settings)
                panel.renderVehicleSetup(value)
            }
            val current = presentation(attempt)
            val original = panel()
            show(original, current)
            field(original, "wheel-diameter").setText("210,5")
            field(original, "motor-pole-pairs").setText("7")
            field(original, "reduction").setText("2,5")
            val saved = original.saveUiState()
            assertEquals("210,5", saved.getBundle("drivetrain")?.getBundle("diameter")?.getString("text"))
            assertEquals("2,5", saved.getBundle("drivetrain")?.getBundle("reduction")?.getString("text"))

            failNextLoad = true
            val recreated = panel()
            activity.setContentView(recreated)
            recreated.restoreUiState(saved)
            recreated.render(current.settings)
            recreated.renderVehicleSetup(current)
            assertEquals("", field(recreated, "wheel-diameter").text.toString())
            assertTrue(recreated.findViewWithTag<View>("vesc.drivetrain.retry-load").isShown)
            assertTrue(recreated.findViewWithTag<View>("vesc.drivetrain.retry-load").performClick())
            assertEquals("210,5", field(recreated, "wheel-diameter").text.toString())
            assertEquals("7", field(recreated, "motor-pole-pairs").text.toString())
            assertEquals("2,5", field(recreated, "reduction").text.toString())

            val other = presentation(attempt.copy(generation = 2UL))
            val replaced = panel()
            activity.setContentView(replaced)
            replaced.restoreUiState(saved)
            replaced.render(other.settings)
            replaced.renderVehicleSetup(other)
            assertEquals("90", field(replaced, "wheel-diameter").text.toString())
            assertEquals("7", field(replaced, "motor-pole-pairs").text.toString())
            assertEquals("2.5", field(replaced, "reduction").text.toString())
        } finally { host.pause().stop().destroy() }
    }

    private fun presentation(attempt: MobileConnectionAttemptTokenDto): BlePresentation {
        val connection = MobileConnectionAttemptSnapshotDto(
            generation = attempt.generation,
            revision = 1UL,
            token = attempt,
            readiness = MobileConnectionReadinessDto.VERIFIED,
            transport = MobileConnectionTransportStateDto.CONNECTED,
            deadlineMs = null,
        )
        val settings = MobileSettingsDto(
            connection = connection,
            validationAuthorized = false,
            atMs = 0UL,
            defaultChargeProfile = null,
            settingDescriptors = emptyList(),
            settings = emptyList(),
            actionDescriptors = emptyList(),
            actions = emptyList(),
        )
        val identity = MobileDeviceIdentityDto(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ESKATE,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
            model = null,
        )
        return BlePresentation(
            link = fixtureLink(MobileDeviceSessionSnapshotDto(connection = connection, identity = identity)),
            settings = settings,
        )
    }

    private fun accepted(editor: EditText, value: String): String {
        val filter = editor.keyListener as InputFilter
        val filtered = filter.filter(value, 0, value.length, editor.text, 0, editor.text.length)
        return filtered?.toString() ?: value
    }

    private fun clickNavigation(activity: Activity, label: Int) {
        fun descendants(view: View): Sequence<View> = sequence {
            yield(view)
            if (view is ViewGroup) for (index in 0 until view.childCount) yieldAll(descendants(view.getChildAt(index)))
        }
        val target = descendants(activity.window.decorView).single {
            it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(label)
        }
        assertTrue(target.performClick())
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

    private fun field(panel: View, name: String): EditText = checkNotNull(panel.findViewWithTag("vesc.drivetrain.$name"))

    private fun awaitEnabled(panel: View, tag: String) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
        val main = shadowOf(Looper.getMainLooper())
        val pause = CountDownLatch(1)
        while (!panel.findViewWithTag<View>(tag).isEnabled && System.nanoTime() < deadline) {
            main.idle()
            if (!panel.findViewWithTag<View>(tag).isEnabled) pause.await(10, TimeUnit.MILLISECONDS)
        }
        main.idle()
        assertTrue("Drivetrain callback did not complete", panel.findViewWithTag<View>(tag).isEnabled)
    }

    private fun <T> awaitResult(start: ((Result<T>) -> Unit) -> Unit): Result<T> {
        val complete = CountDownLatch(1)
        var result: Result<T>? = null
        start { result = it; complete.countDown() }
        check(awaitWithMainLooper(complete, 10, TimeUnit.SECONDS))
        return checkNotNull(result)
    }

    private fun standardVesc(state: CutoutSessionStateHandle, id: String): MobileConnectionAttemptTokenDto {
        var clock = 1UL
        val token = checkNotNull(state.beginConnectionAttempt(id, 0UL).token)
        state.connectionLinkEstablished(token)
        val outputs = mutableListOf<MobileSessionOutputDto>()
        val session = PevSession(state, token, { clock }, { outputs += it }) { _, _, _ -> }
        session.notification(
            byteArrayOf(),
            byteArrayOf(
                2, 20, 157.toByte(), 7, 1, 2, 97, 98, 99, 49, 50, 51, 0,
                117, 115, 101, 114, 104, 97, 115, 104, 0, 38, 208.toByte(), 3,
            ),
        )
        val query = outputs.first { it.applicationQuery != null }
        session.applicationQueryReceipt(checkNotNull(query.applicationQuery), 0U, 1U, NativeReceipt.SUBMITTED)
        val awaiting = state.deviceSessionSnapshot().identity?.vescApplicationQuery as MobileVescApplicationQueryStateDto.AwaitingResponse
        clock = awaiting.responseDeadlineMs
        session.tick()
        check(state.deviceSessionSnapshot().identity?.vescApplication == MobileVescApplicationDiscoveryDto.ABSENT)
        return token
    }
}

private fun refloatInfoFrame(): ByteArray {
    val app = ByteArray(60)
    app[0] = 101
    app[1] = 0
    app[2] = 2
    "Refloat".encodeToByteArray().copyInto(app, 4)
    app[24] = 1
    app[25] = 3
    app[26] = 0
    app.putIntBE(51, 1_000)
    return vescFrame(byteArrayOf(36) + app)
}

private fun vescFrame(payload: ByteArray): ByteArray {
    val header = if (payload.size <= 255) byteArrayOf(2, payload.size.toByte())
    else byteArrayOf(3, (payload.size shr 8).toByte(), payload.size.toByte())
    var crc = 0
    payload.forEach { byte ->
        crc = crc xor ((byte.toInt() and 0xff) shl 8)
        repeat(8) { crc = if ((crc and 0x8000) != 0) ((crc shl 1) xor 0x1021) and 0xffff else (crc shl 1) and 0xffff }
    }
    return header + payload + byteArrayOf((crc shr 8).toByte(), crc.toByte(), 3)
}

private fun ByteArray.putIntBE(offset: Int, value: Int) {
    this[offset] = (value shr 24).toByte()
    this[offset + 1] = (value shr 16).toByte()
    this[offset + 2] = (value shr 8).toByte()
    this[offset + 3] = value.toByte()
}

private fun ByteArray.putFloatBE(offset: Int, value: Float) = putIntBE(offset, value.toRawBits())
