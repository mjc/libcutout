package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import lol.cutout.BlePresentation
import lol.cutout.CutoutUi
import lol.cutout.VescDebugPanel
import lol.cutout.DemoModeController
import lol.cutout.HorizonBackdropDrawable
import lol.cutout.PevSession
import lol.cutout.R
import lol.cutout.RideDashboardView
import lol.cutout.ffitest.RideDashboardProjectionTest
import lol.cutout.resolveHorizonVehicleKind
import lol.cutout.smoke.eucReplayGatt
import lol.cutout.smoke.eucReplayInputs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.Distance
import uniffi.cutout_mobile_ffi.DistanceReading
import uniffi.cutout_mobile_ffi.EbikeAssistLevel
import uniffi.cutout_mobile_ffi.EbikeAssistLevelReading
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileFootpadAdcReadingDto
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryV2Dto
import uniffi.cutout_mobile_ffi.MobileGattFingerprintDto
import uniffi.cutout_mobile_ffi.MobileGattRoleDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTrendDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeModeDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadContactSummaryDto
import uniffi.cutout_mobile_ffi.MobileHorizonOperatingInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonOperatingLabelDto
import uniffi.cutout_mobile_ffi.MobileHorizonOperatingProjectionDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowFreshnessDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowStateDto
import uniffi.cutout_mobile_ffi.MobileHorizonRideLayoutProjectionDto
import uniffi.cutout_mobile_ffi.MobileHorizonRideModeDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyStatusDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyTrackerHandle
import uniffi.cutout_mobile_ffi.MobileRiderPowerSourceDto
import uniffi.cutout_mobile_ffi.MobileSessionInputKindDto
import uniffi.cutout_mobile_ffi.MobileSessionOutputDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescRideOperatingModeDto
import uniffi.cutout_mobile_ffi.MobileVescRideStopReasonDto
import uniffi.cutout_mobile_ffi.MobileVescRideWarningDto
import uniffi.cutout_mobile_ffi.Power
import uniffi.cutout_mobile_ffi.PowerReading
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading
import uniffi.cutout_mobile_ffi.Temperature
import uniffi.cutout_mobile_ffi.TemperatureReading
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageReading
import uniffi.cutout_mobile_ffi.rideTemperatureDisplay
import uniffi.cutout_mobile_ffi.mobileProjectHorizonFootpadRidgeTimed
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.time.Duration
import java.util.UUID

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideDashboardProjectionTest : RideDashboardProjectionTest()

private class SessionProjectionRecorder {
    var session: MobileDeviceSessionSnapshotDto? = null
    var telemetry: MobileTelemetrySnapshotDto? = null
    val outputs = mutableListOf<MobileSessionOutputDto>()
}

private class ManualSessionClock(var nowMs: ULong)

private data class PevSessionHarness(
    val session: PevSession,
    val token: MobileConnectionAttemptTokenDto,
    val characteristic: ByteArray,
    val service: ByteArray,
    val clock: ManualSessionClock,
    val projection: SessionProjectionRecorder,
)

private fun openVeteranSession(
    state: CutoutSessionStateHandle,
    platformIdentifier: String,
    gatt: List<MobileGattFingerprintDto> = eucReplayGatt(),
): PevSessionHarness {
    val token = state.beginConnectionAttempt(platformIdentifier, 0UL).token
        ?: throw AssertionError("Rust did not create a connection attempt")
    state.connectionLinkEstablished(token)
    state.observeConnectionGatt(token, gatt)
    val fingerprint = gatt.single()
    val projection = SessionProjectionRecorder()
    val clock = ManualSessionClock(0UL)
    val session = PevSession(state, token, { clock.nowMs }, { projection.outputs += it }) {
            snapshot, telemetry, _ ->
        projection.session = snapshot
        projection.telemetry = telemetry
    }
    return PevSessionHarness(
        session = session,
        token = token,
        characteristic = fingerprint.characteristic,
        service = fingerprint.service,
        clock = clock,
        projection = projection,
    )
}

private fun sourceVerifiedVeteranGatt(): List<MobileGattFingerprintDto> =
    eucReplayGatt().map { it.copy(verification = MobileVerificationStatusDto.SOURCE_VERIFIED) }

private fun replayAeroCapture(harness: PevSessionHarness) {
    eucReplayInputs()
        .filter { it.kind == MobileSessionInputKindDto.NOTIFICATION }
        .forEach { input ->
            harness.clock.nowMs = input.monotonicMs.milliseconds
            harness.session.notification(input.channel, input.bytes)
        }
}

private fun veteranModelFrame(modelId: Int): ByteArray = ByteArray(42).apply {
    byteArrayOf(0xdc.toByte(), 0x5a, 0x5c, 38).copyInto(this)
    val encodedModelId = modelId * 1_000
    this[28] = (encodedModelId shr 8).toByte()
    this[29] = encodedModelId.toByte()
}

private fun jbdFingerprint(): MobileGattFingerprintDto = MobileGattFingerprintDto(
    service = uuidBytes("0000ff00-0000-1000-8000-00805f9b34fb"),
    characteristic = uuidBytes("0000ff01-0000-1000-8000-00805f9b34fb"),
    roles = listOf(MobileGattRoleDto.NOTIFY),
    verification = MobileVerificationStatusDto.SOURCE_VERIFIED,
)

private fun uuidBytes(value: String): ByteArray {
    val uuid = UUID.fromString(value)
    return ByteBuffer.allocate(Long.SIZE_BYTES * 2)
        .order(ByteOrder.BIG_ENDIAN)
        .putLong(uuid.mostSignificantBits)
        .putLong(uuid.leastSignificantBits)
        .array()
}

private fun jbdSummaryFrame(): ByteArray {
    val frame = ByteArray(34)
    frame[0] = 0xdd.toByte()
    frame[1] = 0x03
    frame[2] = 0
    frame[3] = 27
    frame[4] = (5_040 shr 8).toByte()
    frame[5] = 5_040.toByte()
    frame[23] = 85.toByte()
    frame[25] = 14
    val sum = frame.slice(2 until 31).sumOf { it.toUByte().toInt() }
    val checksum = (0x1_0000 - sum) and 0xffff
    frame[31] = (checksum shr 8).toByte()
    frame[32] = checksum.toByte()
    frame[33] = 0x77
    return frame
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalPackCapacitySessionTest {
    @Test
    fun verifiedAeroCaptureProjectsAdvertisedCapacityThroughProductionPevSession() {
        CutoutSessionStateHandle().use { state ->
            val harness = openVeteranSession(state, "NF2557")
            replayAeroCapture(harness)

            assertTrue(harness.session.isCurrent)
            assertEquals("NOSFET Aero", harness.projection.session?.identity?.model)
            assertEquals(1_110u, harness.projection.telemetry?.packCapacityWh)
        }
    }

    @Test
    fun conflatedShermanModelIdsKeepDifferentAdvertisedGenerationsUnavailable() {
        CutoutSessionStateHandle().use { state ->
            val harness = openVeteranSession(state, "sherman", sourceVerifiedVeteranGatt())
            val frame = veteranModelFrame(0)
            harness.clock.nowMs = 1UL
            harness.session.notification(harness.characteristic, harness.service, frame)
            harness.session.identify(complete = true)
            harness.clock.nowMs = 2UL
            harness.session.notification(harness.characteristic, harness.service, frame)

            assertEquals(
                MobileConnectionReadinessDto.VERIFIED,
                harness.projection.session?.connection?.readiness,
            )
            assertEquals(null, harness.projection.telemetry?.packCapacityWh)
        }
    }

    @Test
    fun unsupportedFirmwareAndRetiredAttemptCannotCarryAeroCapacityAcrossSwitch() {
        CutoutSessionStateHandle().use { state ->
            val aero = openVeteranSession(state, "NF2557")
            replayAeroCapture(aero)
            assertEquals(1_110u, aero.projection.telemetry?.packCapacityWh)

            state.disconnectConnectionAttempt()
            assertFalse(aero.session.isCurrent)
            val unsupported = openVeteranSession(
                state,
                "unknown-veteran",
                sourceVerifiedVeteranGatt(),
            )
            val frame = veteranModelFrame(41)
            unsupported.clock.nowMs = 1UL
            unsupported.session.notification(unsupported.characteristic, unsupported.service, frame)
            unsupported.session.identify(complete = true)
            unsupported.clock.nowMs = 2UL
            unsupported.session.notification(unsupported.characteristic, unsupported.service, frame)

            val priorNotification = eucReplayInputs().first {
                it.kind == MobileSessionInputKindDto.NOTIFICATION
            }
            aero.session.notification(
                priorNotification.channel,
                priorNotification.bytes,
            )

            assertTrue(unsupported.session.isCurrent)
            assertEquals(null, unsupported.projection.telemetry?.packCapacityWh)
        }
    }

    @Test
    fun standaloneBmsSeriesReportDoesNotCreateVehiclePackCapacity() {
        CutoutSessionStateHandle().use { state ->
            val token = state.beginConnectionAttempt("standalone-jbd", 0UL).token
                ?: throw AssertionError("Rust did not create a connection attempt")
            state.connectionLinkEstablished(token)
            val fingerprint = jbdFingerprint()
            state.observeConnectionGatt(token, listOf(fingerprint))
            val clock = ManualSessionClock(1UL)
            val projection = SessionProjectionRecorder()
            val session = PevSession(state, token, { clock.nowMs }, { projection.outputs += it }) {
                    snapshot, telemetry, _ ->
                projection.session = snapshot
                projection.telemetry = telemetry
            }
            session.notification(
                fingerprint.characteristic,
                fingerprint.service,
                jbdSummaryFrame(),
            )

            val bms = projection.outputs.mapNotNull { it.bmsSnapshot }.lastOrNull()
            assertNotNull(bms)
            assertEquals(14.toUShort(), bms?.topology?.seriesGroupCount)
            assertEquals(null, projection.telemetry?.packCapacityWh)
        }
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalHorizonClassificationAndInvalidationTest {
    private fun freshAeroPresentation(
        platformIdentifier: String = "ui-replay",
        generation: ULong = 1UL,
    ): BlePresentation = CutoutSessionStateHandle().use { state ->
        val harness = openVeteranSession(state, platformIdentifier)
        replayAeroCapture(harness)
        val now = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong())
        val baseSession = checkNotNull(harness.projection.session)
        val token = MobileConnectionAttemptTokenDto(generation = generation, platformIdentifier = platformIdentifier)
        val baseTelemetry = checkNotNull(harness.projection.telemetry)
        BlePresentation(
            link = fixtureLink(baseSession.copy(
                connection = baseSession.connection.copy(
                    generation = generation,
                    token = token,
                    readiness = MobileConnectionReadinessDto.VERIFIED,
                    transport = MobileConnectionTransportStateDto.CONNECTED,
                ),
            )),
            telemetry = baseTelemetry.copy(
                atMs = now,
                speedObservedAtMs = baseTelemetry.speed?.let { now },
                batteryCurrentObservedAtMs = baseTelemetry.batteryCurrent?.let { now },
                voltageObservedAtMs = baseTelemetry.voltage?.let { now },
                powerObservedAtMs = baseTelemetry.power?.let { now },
            ),
        )
    }

    private fun reportedPowerTelemetry(
        snapshot: MobileTelemetrySnapshotDto,
        nowMs: ULong,
        powerMilliwatts: Long,
        powerObservedAtMs: ULong? = nowMs,
    ): MobileTelemetrySnapshotDto = snapshot.copy(
        atMs = MobileMonotonicMillisDto(nowMs),
        speedObservedAtMs = snapshot.speed?.let { MobileMonotonicMillisDto(nowMs) },
        voltage = null,
        voltageObservedAtMs = null,
        batteryCurrent = null,
        batteryCurrentObservedAtMs = null,
        power = PowerReading(
            Power(powerMilliwatts),
            MobileValueSourceDto.REPORTED,
            MobileValueQualityDto.KNOWN,
            MobileVerificationStatusDto.HARDWARE_VERIFIED,
        ),
        powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
        powerObservedAtMs = powerObservedAtMs?.let(::MobileMonotonicMillisDto),
    )

    private fun layoutRide(ride: RideDashboardView, width: Int = 1080, height: Int = 2200) {
        ride.measure(
            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
        )
        ride.layout(0, 0, width, height)
    }

    private fun footpadBothActive(): MobileFootpadTelemetryDto = MobileFootpadTelemetryDto(
        state = 3u,
        contactState = MobileFootpadContactState.BOTH,
        adc1Milliunits = 3_100,
        adc2Milliunits = 3_100,
    )

    private fun distanceMm(millimetres: ULong): DistanceReading = DistanceReading(
        Distance(millimetres),
        MobileValueSourceDto.REPORTED,
        MobileValueQualityDto.KNOWN,
        MobileVerificationStatusDto.SOURCE_VERIFIED,
    )

    @Suppress("UNCHECKED_CAST")
    private fun <T> privateField(target: Any, name: String): T =
        target.javaClass.getDeclaredField(name).apply { isAccessible = true }.get(target) as T

    private fun findTag(root: View, tag: String): View? {
        if (root.tag == tag) return root
        if (root is ViewGroup) {
            for (index in 0 until root.childCount) {
                findTag(root.getChildAt(index), tag)?.let { return it }
            }
        }
        return null
    }

    private fun withRide(block: (Activity, RideDashboardView) -> Unit) {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val ride = RideDashboardView(activity, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()
            block(activity, ride)
        } finally {
            (ride.parent as? ViewGroup)?.removeView(ride)
            Shadows.shadowOf(Looper.getMainLooper()).idle()
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun landscapeKeepsIndependentTimeAcrossTravelerLoopsAndPausesWhenHidden() = withRide { _, ride ->
        ride.render(freshAeroPresentation())
        layoutRide(ride)
        val clock = checkNotNull(privateField<android.animation.ValueAnimator?>(ride, "horizonAnimator"))
        val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
        for (ms in listOf(1_750L, 6_995L, 7_005L, 14_000L, 27_500L, clock.duration - 5, clock.duration + 5)) {
            clock.currentPlayTime = ms
            assertEquals(ms / 1_000f, backdrop.phaseSeconds, 0.002f)
        }
        ride.visibility = View.INVISIBLE
        assertTrue(clock.isPaused)
        ride.visibility = View.VISIBLE
        assertFalse(clock.isPaused)

        val frame = freshAeroPresentation()
        val session = checkNotNull(frame.session)
        ride.render(frame.copy(link = fixtureLink(session.copy(
            connection = session.connection.copy(readiness = MobileConnectionReadinessDto.PENDING),
        ))))
        assertTrue("A recent sample cannot keep an unverified connection moving", clock.isPaused)
        ride.render(frame)
        assertFalse(clock.isPaused)
    }

    @Test
    fun unresolvedVehicleShowsUnavailableInstrumentBesideBattery() = withRide { activity, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.UNKNOWN,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.UNKNOWN,
            classificationRequirement = MobileVehicleClassificationRequirementDto.PENDING,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
            model = null,
        )

        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity))))
        layoutRide(ride)

        val layout = checkNotNull(privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection"))
        assertEquals(MobileHorizonRideModeDto.UNAVAILABLE, layout.mode)
        assertFalse(layout.showsPowerFlow)
        assertFalse(layout.showsHeadroom)

        val pending = checkNotNull(privateField<View?>(ride, "horizonPendingInstrumentView"))
        val battery = checkNotNull(privateField<View?>(ride, "horizonBatteryView"))
        val summary = checkNotNull(privateField<View?>(ride, "horizonStandardSummaryRow")) as ViewGroup
        assertEquals(View.VISIBLE, pending.visibility)
        assertEquals(View.VISIBLE, battery.visibility)
        assertEquals(2, summary.childCount)
        assertSame(pending, summary.getChildAt(0))
        assertSame(battery, summary.getChildAt(1))
        assertSame(pending, findTag(ride, "ride.horizon.pending.instrument"))
        assertEquals(
            listOf(
                activity.getString(R.string.ride_horizon_pending_controls),
                activity.getString(R.string.ride_horizon_instrument_unavailable),
                activity.getString(R.string.ride_horizon_pending_vehicle_type),
            ).joinToString(", "),
            pending.contentDescription,
        )
        assertEquals(
            activity.getString(R.string.ride_horizon_pending_controls),
            checkNotNull(findTag(ride, "ride.horizon.pending.label")).let { (it as TextView).text.toString() },
        )
        assertEquals(
            activity.getString(R.string.ride_horizon_instrument_unavailable),
            checkNotNull(findTag(ride, "ride.horizon.pending.value")).let { (it as TextView).text.toString() },
        )
        assertEquals(
            activity.getString(R.string.ride_horizon_pending_vehicle_type),
            checkNotNull(findTag(ride, "ride.horizon.pending.detail")).let { (it as TextView).text.toString() },
        )
        assertNotNull(findTag(ride, "device.type.application-check"))
        assertNull(findTag(ride, "device.type.selection"))

        val selectionIdentity = identity.copy(
            classificationRequirement = MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED,
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = selectionIdentity))))
        layoutRide(ride)

        val selectionLayout = checkNotNull(
            privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection"),
        )
        assertEquals(MobileHorizonRideModeDto.UNAVAILABLE, selectionLayout.mode)
        assertFalse(selectionLayout.showsPowerFlow)
        assertFalse(selectionLayout.showsHeadroom)
        val selectionInstrument = checkNotNull(privateField<View?>(ride, "horizonPendingInstrumentView"))
        val selectionBattery = checkNotNull(privateField<View?>(ride, "horizonBatteryView"))
        val selectionSummary = checkNotNull(privateField<View?>(ride, "horizonStandardSummaryRow")) as ViewGroup
        assertEquals(View.VISIBLE, selectionInstrument.visibility)
        assertEquals(View.VISIBLE, selectionBattery.visibility)
        assertSame(selectionInstrument, selectionSummary.getChildAt(0))
        assertSame(selectionBattery, selectionSummary.getChildAt(1))
        assertEquals(
            listOf(
                activity.getString(R.string.ride_horizon_pending_controls),
                activity.getString(R.string.ride_horizon_instrument_unavailable),
                activity.getString(R.string.ride_horizon_pending_vehicle_type),
            ).joinToString(", "),
            selectionInstrument.contentDescription,
        )
        assertNotNull(findTag(ride, "device.type.selection"))
        assertNull(findTag(ride, "device.type.application-check"))
    }

    @Test
    fun unknownVehicleWithFootpadWithoutRefloatStaysUnavailable() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.UNKNOWN,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.UNKNOWN,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
            model = null,
        )
        assertEquals(MobileVehicleKindDto.UNKNOWN, resolveHorizonVehicleKind(identity))

        ride.render(
            base.copy(
                link = fixtureLink(session.copy(identity = identity)),
                telemetry = checkNotNull(base.telemetry).copy(
                    operatingState = RideOperatingState.RIDING,
                    vescOperatingMode = MobileVescRideOperatingModeDto.NORMAL,
                    vescWarning = MobileVescRideWarningDto.NONE,
                    vescStopReason = MobileVescRideStopReasonDto.NONE,
                    footpad = footpadBothActive(),
                ),
            ),
        )
        layoutRide(ride)

        assertEquals(MobileHorizonRideModeDto.UNAVAILABLE, privateField<MobileHorizonRideModeDto>(ride, "horizonRideMode"))
        assertEquals(MobileVehicleKindDto.UNKNOWN, privateField<MobileVehicleKindDto>(ride, "resolvedVehicleKind"))
        val layout = privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection")
        assertEquals(session.connection.token?.generation, layout?.connectionGeneration)
        assertEquals(MobileHorizonRideModeDto.UNAVAILABLE, layout?.mode)
        assertFalse(layout?.showsHeadroom == true)
        assertFalse(layout?.showsPowerFlow == true)
        assertTrue(layout?.showsTrip == true)
        val opInput = privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")
        assertEquals(MobileVehicleKindDto.UNKNOWN, opInput?.vehicleKind)
        val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
        val ridge = privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge")
        assertEquals(MobileHorizonFootpadRidgeModeDto.HIDDEN, ridge?.mode)
        assertNotNull(findTag(ride, "ride.hero.speed"))
        assertNotNull(findTag(ride, "ride.readings.open"))
        assertNull(privateField<View?>(ride, "horizonHeadroomView"))
        assertNull(privateField<View?>(ride, "horizonPowerFlowView"))
        assertNull(privateField<View?>(ride, "horizonPendingInstrumentView"))
    }

    @Test
    fun speedWithoutItsOwnFreshObservationIsUnavailableForLayoutAndOperatingState() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val telemetry = checkNotNull(base.telemetry).copy(
            speedObservedAtMs = null,
        )

        ride.render(base.copy(telemetry = telemetry))
        layoutRide(ride)

        val layout = privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection")
        assertFalse(layout?.speedAvailable == true)
        assertEquals("—", (findTag(ride, "ride.hero.speed") as? TextView)?.text?.toString())
        assertNull(privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")?.speedMmPerS)
    }

    private fun refloatPresentation(): BlePresentation {
        val base = freshAeroPresentation(platformIdentifier = "refloat-board")
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        return base.copy(link = fixtureLink(session.copy(identity = identity)))
    }

    @Test
    fun skateboardDropsFootpadDetailsAccessibilityAndDiagnosticsAfterOnewheel() = withRide { activity, ride ->
        val base = refloatPresentation()
        val telemetry = checkNotNull(base.telemetry).copy(
            footpad = footpadBothActive(),
            footpadContactObservedAtMs = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().toULong()),
            vescWarning = MobileVescRideWarningDto.NONE,
            vescStopReason = MobileVescRideStopReasonDto.SWITCH_HALF,
        )
        val debug = VescDebugPanel(activity)
        val label = CutoutUi(activity).label("footpad.title")
        fun render(presentation: BlePresentation) {
            ride.render(presentation)
            layoutRide(ride)
            debug.render(presentation)
        }

        render(base.copy(telemetry = telemetry))
        val debugRow = checkNotNull(findTag(debug, "vesc.debug.row.footpad")).parent as View
        assertEquals(View.VISIBLE, debugRow.visibility)
        assertTrue(ride.currentDetailsSnapshot().any { it.label == label })

        val skate = freshAeroPresentation(platformIdentifier = "standard-skateboard", generation = 2UL)
        val session = checkNotNull(skate.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ESKATE,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        render(skate.copy(link = fixtureLink(session.copy(identity = identity))))
        assertEquals(View.GONE, debugRow.visibility)
        assertFalse(ride.currentDetailsSnapshot().any { it.label == label })
        assertNull(privateField<View?>(ride, "horizonBackdropAccessibilityHost")?.contentDescription)
        assertFalse(privateField<MobileHorizonRideLayoutProjectionDto>(ride, "horizonRideLayoutProjection").showsFootpad)
        assertFalse(privateField<MobileHorizonOperatingInputDto>(ride, "lastOperatingInput").footpadActive)
    }

    @Test
    fun freshAmbiguousFootpadContactDoesNotExposeRawStateInDetails() = withRide { activity, ride ->
        val base = refloatPresentation()
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val telemetry = checkNotNull(base.telemetry).copy(
            footpad = MobileFootpadTelemetryDto(
                state = 7u,
                contactState = null,
                adc1Milliunits = null,
                adc2Milliunits = null,
            ),
            footpadContactObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )

        ride.render(base.copy(telemetry = telemetry))
        layoutRide(ride)

        val unavailable = activity.getString(R.string.ride_footpad_contact_unavailable)
        val footpad = ride.currentDetailsSnapshot().firstOrNull { it.value == unavailable }
        assertNotNull(footpad)
        assertEquals(unavailable, footpad?.value)
        assertFalse(footpad?.value == "7")
    }

    @Test
    fun unverifiedPendingIdentityKeepsCommonRideInstrumentsMounted() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.UNKNOWN,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.UNKNOWN,
            classificationRequirement = MobileVehicleClassificationRequirementDto.PENDING,
            vescApplication = MobileVescApplicationDiscoveryDto.PENDING,
            vescApplicationQuery = null,
            model = null,
        )
        ride.render(
            base.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.PENDING),
                    identity = identity,
                )),
            ),
        )
        layoutRide(ride)

        val layout = privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection")
        assertEquals(MobileHorizonRideModeDto.UNAVAILABLE, layout?.mode)
        assertFalse(layout?.speedAvailable == true)
        assertFalse(layout?.batteryAvailable == true)
        assertNotNull(findTag(ride, "ride.hero.speed"))
        assertNotNull(findTag(ride, "ride.readings.open"))
        assertNotNull(privateField<View?>(ride, "horizonBatteryView"))
        assertNull(privateField<View?>(ride, "horizonHeadroomView"))
        assertNull(privateField<View?>(ride, "horizonPowerFlowView"))
    }

    @Test
    fun unknownVehicleWithRefloatResolvesConsistentlyToOnewheelBalance() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.UNKNOWN,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
            model = null,
        )
        assertEquals(MobileVehicleKindDto.ONEWHEEL, resolveHorizonVehicleKind(identity))

        ride.render(
            base.copy(
                link = fixtureLink(session.copy(identity = identity)),
                telemetry = checkNotNull(base.telemetry).copy(
                    operatingState = RideOperatingState.RIDING,
                    vescOperatingMode = MobileVescRideOperatingModeDto.NORMAL,
                    vescWarning = MobileVescRideWarningDto.NONE,
                    vescStopReason = MobileVescRideStopReasonDto.NONE,
                    footpad = footpadBothActive(),
                ),
            ),
        )
        layoutRide(ride)

        assertEquals(MobileHorizonRideModeDto.BALANCE, privateField<MobileHorizonRideModeDto>(ride, "horizonRideMode"))
        assertEquals(MobileVehicleKindDto.ONEWHEEL, privateField<MobileVehicleKindDto>(ride, "resolvedVehicleKind"))
        val layout = privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection")
        assertEquals(session.connection.token?.generation, layout?.connectionGeneration)
        assertEquals(MobileVehicleKindDto.ONEWHEEL, layout?.resolvedVehicleKind)
        assertTrue(layout?.allowsHeadroomWarnings == true)
        assertFalse(layout?.showsPowerFlow == true)
        assertTrue(layout?.showsFootpad == true)
        val opInput = privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")
        assertEquals(MobileVehicleKindDto.ONEWHEEL, opInput?.vehicleKind)
        assertEquals(true, opInput?.isRefloatPackage)
        assertNotNull(privateField<View?>(ride, "horizonHeadroomView"))
        val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
        val ridge = privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge")
        assertNotNull(ridge)
        assertTrue(ridge?.mode != MobileHorizonFootpadRidgeModeDto.HIDDEN)
    }

    @Test
    fun horizonFootpadRidgeUsesIndependentObservationTimesAndTrustedScales() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        ShadowSystemClock.advanceBy(Duration.ofSeconds(3))
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val staleAtMs = nowMs - 2_001UL
        val footpad = MobileFootpadTelemetryDto(
            state = 3u,
            contactState = MobileFootpadContactState.BOTH,
            adc1Milliunits = 1_500,
            adc2Milliunits = 2_000,
            adc1ScaleMaxMilliunits = 3_000u.toUShort(),
            adc2ScaleMaxMilliunits = 8_000u.toUShort(),
        )
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            operatingState = RideOperatingState.RIDING,
            footpad = footpad,
            footpadContactObservedAtMs = MobileMonotonicMillisDto(nowMs),
            footpadAdc1ObservedAtMs = MobileMonotonicMillisDto(nowMs),
            footpadAdc2ObservedAtMs = MobileMonotonicMillisDto(staleAtMs),
        )
        val presentation = base.copy(
            link = fixtureLink(session.copy(identity = identity)),
            telemetry = telemetry,
        )

        ride.render(presentation)
        layoutRide(ride)

        val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
        val freshContactAndStaleAdc2 = checkNotNull(
            privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"),
        )
        assertEquals(MobileHorizonFootpadRidgeModeDto.ANALOG, freshContactAndStaleAdc2.mode)
        assertTrue(freshContactAndStaleAdc2.leftContact)
        assertTrue(freshContactAndStaleAdc2.rightContact)
        assertEquals(500.toUShort(), freshContactAndStaleAdc2.leftGlowPermille)
        assertEquals(0.toUShort(), freshContactAndStaleAdc2.rightGlowPermille)

        ride.render(
            presentation.copy(
                telemetry = telemetry.copy(
                    footpadContactObservedAtMs = MobileMonotonicMillisDto(staleAtMs),
                    footpadAdc2ObservedAtMs = MobileMonotonicMillisDto(nowMs),
                ),
            ),
        )
        layoutRide(ride)

        val staleContact = checkNotNull(privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"))
        assertEquals(MobileHorizonFootpadContactSummaryDto.UNAVAILABLE, staleContact.contactSummary)
        assertFalse(staleContact.leftContact)
        assertFalse(staleContact.rightContact)
        assertEquals(500.toUShort(), staleContact.leftGlowPermille)
        assertEquals(250.toUShort(), staleContact.rightGlowPermille)
    }

    @Test
    fun footpadContactAndAdcChannelsExpireOnPhoneClockIndependently() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        val firstAtMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val footpad = MobileFootpadTelemetryDto(
            state = 3u,
            contactState = MobileFootpadContactState.BOTH,
            adc1Milliunits = 1_500,
            adc2Milliunits = 2_000,
            adc1ScaleMaxMilliunits = 3_000u.toUShort(),
            adc2ScaleMaxMilliunits = 8_000u.toUShort(),
        )
        val firstTelemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(firstAtMs),
            speedObservedAtMs = base.telemetry?.speed?.let { MobileMonotonicMillisDto(firstAtMs) },
            operatingState = RideOperatingState.RIDING,
            footpad = footpad,
            footpadContactObservedAtMs = MobileMonotonicMillisDto(firstAtMs),
            footpadAdc1ObservedAtMs = MobileMonotonicMillisDto(firstAtMs),
            footpadAdc2ObservedAtMs = MobileMonotonicMillisDto(firstAtMs),
        )
        var presentation = base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = firstTelemetry)
        ride.render(presentation)
        layoutRide(ride)
        val initialProjection = checkNotNull(
            privateField<MobileHorizonFootpadRidgeDto?>(
                checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable")),
                "footpadRidge",
            ),
        )
        assertEquals(MobileHorizonFootpadRidgeModeDto.ANALOG, initialProjection.mode)
        assertEquals(500.toUShort(), initialProjection.leftGlowPermille)
        assertEquals(250.toUShort(), initialProjection.rightGlowPermille)

        ShadowSystemClock.advanceBy(Duration.ofMillis(1_000))
        val secondAtMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val secondTelemetry = firstTelemetry.copy(
            atMs = MobileMonotonicMillisDto(secondAtMs),
            speedObservedAtMs = firstTelemetry.speed?.let { MobileMonotonicMillisDto(secondAtMs) },
            footpadAdc2ObservedAtMs = MobileMonotonicMillisDto(secondAtMs),
        )
        presentation = presentation.copy(telemetry = secondTelemetry)
        ride.render(presentation)
        layoutRide(ride)
        val refreshedProjection = checkNotNull(
            privateField<MobileHorizonFootpadRidgeDto?>(
                checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable")),
                "footpadRidge",
            ),
        )
        assertEquals(MobileHorizonFootpadRidgeModeDto.ANALOG, refreshedProjection.mode)
        assertEquals(250.toUShort(), refreshedProjection.rightGlowPermille)

        ShadowSystemClock.advanceBy(Duration.ofMillis(1_001))
        ride.render(presentation)
        layoutRide(ride)

        val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
        val contactAndLeftExpired = checkNotNull(privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"))
        val actualNowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val independentlyProjected = mobileProjectHorizonFootpadRidgeTimed(
            MobileHorizonFootpadRidgeInputDto(
                vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                footpad = MobileFootpadTelemetryV2Dto(
                    state = footpad.state,
                    contactState = footpad.contactState,
                    adc1 = footpad.adc1Milliunits?.let {
                        MobileFootpadAdcReadingDto(it, footpad.adc1ScaleMaxMilliunits)
                    },
                    adc2 = footpad.adc2Milliunits?.let {
                        MobileFootpadAdcReadingDto(it, footpad.adc2ScaleMaxMilliunits)
                    },
                ),
                contactObservedAtMs = firstAtMs,
                adc1ObservedAtMs = firstAtMs,
                adc2ObservedAtMs = secondAtMs,
                nowMs = actualNowMs,
            ),
        )
        assertEquals(MobileHorizonFootpadContactSummaryDto.UNAVAILABLE, contactAndLeftExpired.contactSummary)
        assertEquals(0.toUShort(), contactAndLeftExpired.leftGlowPermille)
        assertEquals(
            "now=$actualNowMs adc2ObservedAt=$secondAtMs",
            250.toUShort(),
            independentlyProjected.rightGlowPermille,
        )
        val layoutProjection = privateField<Any?>(ride, "horizonRideLayoutProjection")
        val latestTelemetry = privateField<BlePresentation?>(ride, "latestPresentation")?.telemetry
        assertTrue(
            "drawable=$contactAndLeftExpired; direct=$independentlyProjected; now=$actualNowMs; " +
                "layout=$layoutProjection; latest=$latestTelemetry",
            contactAndLeftExpired.rightGlowPermille > 0.toUShort(),
        )
        assertFalse(checkNotNull(privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")).footpadActive)

        ShadowSystemClock.advanceBy(Duration.ofMillis(499))
        val thirdAtMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val thirdTelemetry = secondTelemetry.copy(
            atMs = MobileMonotonicMillisDto(thirdAtMs),
            speedObservedAtMs = secondTelemetry.speed?.let { MobileMonotonicMillisDto(thirdAtMs) },
        )
        presentation = presentation.copy(telemetry = thirdTelemetry)
        ride.render(presentation)
        layoutRide(ride)

        ShadowSystemClock.advanceBy(Duration.ofMillis(502))
        ride.render(presentation)
        layoutRide(ride)

        val rightExpired = checkNotNull(privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"))
        assertEquals(MobileHorizonFootpadContactSummaryDto.UNAVAILABLE, rightExpired.contactSummary)
        assertEquals(0.toUShort(), rightExpired.leftGlowPermille)
        assertEquals(0.toUShort(), rightExpired.rightGlowPermille)
    }

    @Test
    fun analogRidgesWithUnknownContactDrawUnknownMarkers() = withRide { activity, _ ->
        val unknown = MobileHorizonFootpadRidgeDto(
            mode = MobileHorizonFootpadRidgeModeDto.ANALOG,
            contactSummary = MobileHorizonFootpadContactSummaryDto.UNAVAILABLE,
            leftContact = false,
            rightContact = false,
            leftGlowPermille = 500.toUShort(),
            rightGlowPermille = 250.toUShort(),
        )
        val noContact = unknown.copy(contactSummary = MobileHorizonFootpadContactSummaryDto.NO_CONTACT)
        val unknownDrawable = HorizonBackdropDrawable(activity).apply {
            setBounds(0, 0, 390, 470)
            setFootpadRidge(unknown, false, activity.getString(R.string.ride_footpad_contact_unavailable))
        }
        val noContactDrawable = HorizonBackdropDrawable(activity).apply {
            setBounds(0, 0, 390, 470)
            setFootpadRidge(noContact, false, "No contact")
        }
        val unknownBitmap = Bitmap.createBitmap(390, 470, Bitmap.Config.ARGB_8888)
        val noContactBitmap = Bitmap.createBitmap(390, 470, Bitmap.Config.ARGB_8888)
        try {
            unknownDrawable.draw(Canvas(unknownBitmap))
            noContactDrawable.draw(Canvas(noContactBitmap))

            var changedMarkerPixels = 0
            for (y in 414 until 457) {
                for (x in 14 until 57) {
                    if (unknownBitmap.getPixel(x, y) != noContactBitmap.getPixel(x, y)) {
                        changedMarkerPixels += 1
                    }
                }
            }
            assertTrue("Analog + unavailable contact must use the unknown marker treatment", changedMarkerPixels > 0)
        } finally {
            unknownDrawable.release()
            noContactDrawable.release()
            unknownBitmap.recycle()
            noContactBitmap.recycle()
        }
    }

    @Test
    fun horizonFootpadRidgeKeepsUntrustedAdcValuesContactOnly() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            operatingState = RideOperatingState.RIDING,
            footpad = footpadBothActive(),
            footpadContactObservedAtMs = MobileMonotonicMillisDto(nowMs),
            footpadAdc1ObservedAtMs = MobileMonotonicMillisDto(nowMs),
            footpadAdc2ObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
        layoutRide(ride)

        val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
        val ridge = checkNotNull(privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"))
        assertEquals(MobileHorizonFootpadRidgeModeDto.CONTACT_ONLY, ridge.mode)
        assertTrue(ridge.leftContact)
        assertTrue(ridge.rightContact)
        assertEquals(0.toUShort(), ridge.leftGlowPermille)
        assertEquals(0.toUShort(), ridge.rightGlowPermille)
    }

    @Test
    fun balanceKeepsFreshPowerSummaryWithoutDrivePowerFlow() = withRide { activity, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val telemetry = reportedPowerTelemetry(
            snapshot = checkNotNull(base.telemetry),
            nowMs = nowMs,
            powerMilliwatts = 680_000L,
        ).copy(
            operatingState = RideOperatingState.RIDING,
            footpad = footpadBothActive(),
        )

        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
        layoutRide(ride)

        val layout = privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection")
        assertEquals(MobileHorizonRideModeDto.BALANCE, layout?.mode)
        assertFalse(layout?.showsPowerFlow == true)
        assertFalse(layout?.powerAvailable == true)
        val powerValue = checkNotNull(privateField<TextView?>(ride, "horizonPowerValueView"))
        assertTrue(powerValue.text.toString() != activity.getString(R.string.unavailable))
        assertNull(privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")?.powerMilliwatts)
    }

    @Test
    fun staleOrUntimestampedReportedNegativePowerDoesNotShowAsAvailableOrRegen() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        ShadowSystemClock.advanceBy(Duration.ofSeconds(6))
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val staleObservedAtMs = nowMs - 6_000UL
        val staleAndMissingPowerTimes = listOf(staleObservedAtMs, null)

        staleAndMissingPowerTimes.forEach { powerObservedAtMs ->
            val telemetry = reportedPowerTelemetry(
                snapshot = checkNotNull(base.telemetry),
                nowMs = nowMs,
                powerMilliwatts = -640_000L,
                powerObservedAtMs = powerObservedAtMs,
            ).copy(operatingState = RideOperatingState.RIDING)
            ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
            layoutRide(ride)

            val layout = privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection")
            assertFalse(layout?.powerAvailable == true)
            assertNull(privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")?.powerMilliwatts)
            val operating = privateField<MobileHorizonOperatingProjectionDto?>(ride, "lastOperatingProjection")
            assertNotNull(operating)
            assertFalse(operating?.label == MobileHorizonOperatingLabelDto.REGEN)
            val flow = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
            assertFalse(flow.contentDescription?.toString()?.contains("Regen") == true)
            assertEquals("Power, —, Flow unavailable", flow.contentDescription?.toString())
        }
    }

    @Test
    fun staleCalculatedPowerUsesFreshReportedFallbackWithoutInferringFlowDirection() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        ShadowSystemClock.advanceBy(Duration.ofSeconds(3))
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            batteryCurrent = BatteryCurrentReading(
                value = BatteryCurrent.CurrentOut(100u),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(nowMs - 8_000UL),
            voltage = VoltageReading(
                value = Voltage(50_000),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            voltageObservedAtMs = MobileMonotonicMillisDto(nowMs),
            power = PowerReading(
                value = Power(-640_000L),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
            powerObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
        layoutRide(ride)

        val flowView = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
        val flow = checkNotNull(privateField<MobileHorizonPowerFlowDto?>(flowView, "projection"))
        assertEquals(MobileRiderPowerSourceDto.REPORTED, flow.powerSource)
        assertEquals(-640_000L, flow.powerMilliwatts)
        assertEquals(nowMs, flow.powerObservedAtMs)
        assertEquals(MobileHorizonPowerFlowFreshnessDto.FRESH, flow.powerFreshness)
        assertEquals(MobileHorizonPowerFlowFreshnessDto.STALE, flow.currentFreshness)
        assertEquals(MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION, flow.state)
        assertNull(privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")?.powerMilliwatts)
        assertFalse(
            privateField<MobileHorizonOperatingProjectionDto?>(ride, "lastOperatingProjection")?.label ==
                MobileHorizonOperatingLabelDto.REGEN,
        )
    }

    @Test
    fun operatingTrackerUsesOnlyTrustedPowerFlowDirection() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val currentCases: List<Pair<BatteryCurrent?, ULong?>> = listOf(
            null to null,
            BatteryCurrent.CurrentOut(100u) to nowMs,
            BatteryCurrent.CurrentIn(100u) to nowMs,
        )

        currentCases.forEach { (current, currentAtMs) ->
            val telemetry = reportedPowerTelemetry(
                snapshot = checkNotNull(base.telemetry),
                nowMs = nowMs,
                powerMilliwatts = -640_000L,
            ).copy(
                operatingState = RideOperatingState.RIDING,
                powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
                speed = SpeedReading(
                    value = Speed(5_000),
                    source = MobileValueSourceDto.REPORTED,
                    quality = MobileValueQualityDto.KNOWN,
                    verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                speedObservedAtMs = MobileMonotonicMillisDto(nowMs),
                batteryCurrent = current?.let {
                    BatteryCurrentReading(
                        value = it,
                        source = MobileValueSourceDto.REPORTED,
                        quality = MobileValueQualityDto.KNOWN,
                        verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    )
                },
                batteryCurrentObservedAtMs = currentAtMs?.let(::MobileMonotonicMillisDto),
            )
            ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
            layoutRide(ride)

            val flowView = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
            val flow = checkNotNull(privateField<MobileHorizonPowerFlowDto?>(flowView, "projection"))
            val expectedState = if (current is BatteryCurrent.CurrentIn) {
                MobileHorizonPowerFlowStateDto.REGEN
            } else {
                MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION
            }
            assertEquals(MobileRiderPowerSourceDto.REPORTED, flow.powerSource)
            assertEquals(-640_000L, flow.powerMilliwatts)
            assertEquals(expectedState, flow.state)
            assertEquals(
                if (current == null) MobileHorizonPowerFlowFreshnessDto.UNAVAILABLE
                else MobileHorizonPowerFlowFreshnessDto.FRESH,
                flow.currentFreshness,
            )

            val operatingInput = privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")
            val operating = privateField<MobileHorizonOperatingProjectionDto?>(ride, "lastOperatingProjection")
            if (expectedState == MobileHorizonPowerFlowStateDto.REGEN) {
                assertEquals(-640_000L, operatingInput?.powerMilliwatts)
                assertEquals(MobileHorizonOperatingLabelDto.REGEN, operating?.label)
            } else {
                assertNull(operatingInput?.powerMilliwatts)
                assertFalse(operating?.label == MobileHorizonOperatingLabelDto.REGEN)
            }
        }
    }

    @Test
    fun rollingEfficiencyRequiresPackPowerEvidence() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        var nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        for (domain in listOf(
            MobilePowerMeasurementDomainDto.UNKNOWN,
            MobilePowerMeasurementDomainDto.MOTOR,
            MobilePowerMeasurementDomainDto.RIDER,
        )) {
            val telemetry = reportedPowerTelemetry(
                snapshot = checkNotNull(base.telemetry),
                nowMs = nowMs,
                powerMilliwatts = 720_000L,
            ).copy(
                operatingState = RideOperatingState.RIDING,
                speed = efficiencySpeed(),
                powerDomain = domain,
            )
            ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
            layoutRide(ride)

            val viewTracker = checkNotNull(
                privateField<MobileRideEfficiencyTrackerHandle?>(ride, "efficiencyTracker"),
            )
            assertEquals(
                "Reported power in $domain must pause efficiency integration",
                MobileRideEfficiencyStatusDto.UNAVAILABLE,
                viewTracker.projection(nowMs, false).status,
            )
            ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
            nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        }

        val packPower = reportedPowerTelemetry(
            snapshot = checkNotNull(base.telemetry),
            nowMs = nowMs,
            powerMilliwatts = 720_000L,
        ).copy(
            operatingState = RideOperatingState.RIDING,
            speed = efficiencySpeed(),
            powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = packPower))
        layoutRide(ride)
        val viewTracker = checkNotNull(
            privateField<MobileRideEfficiencyTrackerHandle?>(ride, "efficiencyTracker"),
        )
        assertEquals(MobileRideEfficiencyStatusDto.UNAVAILABLE, viewTracker.projection(nowMs, false).status)

        val trustedPackPower = packPower.copy(
            batteryCurrent = BatteryCurrentReading(
                value = BatteryCurrent.CurrentOut(100u),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = trustedPackPower))
        layoutRide(ride)
        assertEquals(MobileRideEfficiencyStatusDto.LEARNING, viewTracker.projection(nowMs, false).status)

        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val calculatedPackPower = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            operatingState = RideOperatingState.RIDING,
            speed = efficiencySpeed(),
            speedObservedAtMs = MobileMonotonicMillisDto(nowMs),
            batteryCurrent = BatteryCurrentReading(
                value = BatteryCurrent.CurrentOut(100u),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(nowMs),
            voltage = VoltageReading(
                value = Voltage(50_000),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            voltageObservedAtMs = MobileMonotonicMillisDto(nowMs),
            power = null,
            powerDomain = MobilePowerMeasurementDomainDto.UNKNOWN,
            powerObservedAtMs = null,
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = calculatedPackPower))
        layoutRide(ride)

        assertEquals(
            MobileRideEfficiencyStatusDto.LEARNING,
            viewTracker.projection(nowMs, false).status,
        )
    }

    @Test
    fun calculatedPackEfficiencyUsesRustEffectivePowerTimestamp() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        val firstAtMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val firstTelemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(firstAtMs),
            operatingState = RideOperatingState.RIDING,
            speed = efficiencySpeed(),
            speedObservedAtMs = MobileMonotonicMillisDto(firstAtMs),
            batteryCurrent = BatteryCurrentReading(
                value = BatteryCurrent.CurrentOut(100u),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(firstAtMs),
            voltage = VoltageReading(
                value = Voltage(50_000),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            voltageObservedAtMs = MobileMonotonicMillisDto(firstAtMs),
            power = null,
            powerDomain = MobilePowerMeasurementDomainDto.UNKNOWN,
            powerObservedAtMs = null,
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = firstTelemetry))
        layoutRide(ride)

        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        val secondAtMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val staggeredTelemetry = firstTelemetry.copy(
            atMs = MobileMonotonicMillisDto(secondAtMs),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(secondAtMs),
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = staggeredTelemetry))
        layoutRide(ride)

        val flowView = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
        val flow = checkNotNull(privateField<MobileHorizonPowerFlowDto?>(flowView, "projection"))
        assertEquals(MobileRiderPowerSourceDto.CALCULATED_PACK_CURRENT, flow.powerSource)
        assertEquals(firstAtMs, flow.powerObservedAtMs)
        assertEquals(secondAtMs, flow.batteryCurrentObservedAtMs)
        assertEquals(firstAtMs, flow.speedObservedAtMs)
        val viewTracker = checkNotNull(
            privateField<MobileRideEfficiencyTrackerHandle?>(ride, "efficiencyTracker"),
        )
        assertEquals(MobileRideEfficiencyStatusDto.LEARNING, viewTracker.projection(firstAtMs + 500UL, false).status)
    }

    @Test
    fun efficiencyRequiresFreshPowerCurrentAndMatchingFlowDirection() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        ShadowSystemClock.advanceBy(Duration.ofSeconds(7))
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(6_001L).toULong()
        val cases = listOf(
            Triple(720_000L, null, null),
            Triple(720_000L, BatteryCurrent.CurrentOut(100u), nowMs - 6_000UL),
            Triple(-720_000L, BatteryCurrent.CurrentOut(100u), nowMs),
        )

        cases.forEach { (powerMw, current, currentAtMs) ->
            val telemetry = reportedPowerTelemetry(
                snapshot = checkNotNull(base.telemetry),
                nowMs = nowMs,
                powerMilliwatts = powerMw,
            ).copy(
                operatingState = RideOperatingState.RIDING,
                speed = efficiencySpeed(),
                powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
                batteryCurrent = current?.let {
                    BatteryCurrentReading(
                        value = it,
                        source = MobileValueSourceDto.REPORTED,
                        quality = MobileValueQualityDto.KNOWN,
                        verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    )
                },
                batteryCurrentObservedAtMs = currentAtMs?.let(::MobileMonotonicMillisDto),
            )
            ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
            layoutRide(ride)

            val flowView = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
            val flow = checkNotNull(privateField<MobileHorizonPowerFlowDto?>(flowView, "projection"))
            assertTrue(flow.state == MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION)
            val tracker = checkNotNull(
                privateField<MobileRideEfficiencyTrackerHandle?>(ride, "efficiencyTracker"),
            )
            assertEquals(MobileRideEfficiencyStatusDto.UNAVAILABLE, tracker.projection(nowMs, false).status)
        }

        val trusted = reportedPowerTelemetry(
            snapshot = checkNotNull(base.telemetry),
            nowMs = nowMs,
            powerMilliwatts = 720_000L,
        ).copy(
            operatingState = RideOperatingState.RIDING,
            speed = efficiencySpeed(),
            powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
            batteryCurrent = BatteryCurrentReading(
                value = BatteryCurrent.CurrentOut(100u),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = trusted))
        layoutRide(ride)
        val tracker = checkNotNull(
            privateField<MobileRideEfficiencyTrackerHandle?>(ride, "efficiencyTracker"),
        )
        assertEquals(MobileRideEfficiencyStatusDto.LEARNING, tracker.projection(nowMs, false).status)
    }

    @Test
    fun nonPackReportedPowerDoesNotBecomePackFallback() = withRide { _, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()

        listOf(MobilePowerMeasurementDomainDto.UNKNOWN, MobilePowerMeasurementDomainDto.MOTOR).forEach { domain ->
            val telemetry = checkNotNull(base.telemetry).copy(
                atMs = MobileMonotonicMillisDto(nowMs),
                speedObservedAtMs = MobileMonotonicMillisDto(nowMs),
                voltage = null,
                voltageObservedAtMs = null,
                batteryCurrent = BatteryCurrentReading(
                    value = BatteryCurrent.CurrentOut(100u),
                    source = MobileValueSourceDto.REPORTED,
                    quality = MobileValueQualityDto.KNOWN,
                    verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                batteryCurrentObservedAtMs = MobileMonotonicMillisDto(nowMs),
                power = PowerReading(
                    value = Power(640_000L),
                    source = MobileValueSourceDto.REPORTED,
                    quality = MobileValueQualityDto.KNOWN,
                    verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                powerDomain = domain,
                powerObservedAtMs = MobileMonotonicMillisDto(nowMs),
            )
            ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
            layoutRide(ride)

            val view = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
            val flow = checkNotNull(privateField<MobileHorizonPowerFlowDto?>(view, "projection"))
            assertEquals(MobileHorizonPowerFlowStateDto.UNAVAILABLE, flow.state)
            assertEquals(MobileHorizonPowerFlowFreshnessDto.UNAVAILABLE, flow.powerFreshness)
        }
    }

    @Test
    fun powerFlowViewClearsWhenAggregateTelemetryExpiresAcrossReattachment() = withRide { activity, ride ->
        val base = freshAeroPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val telemetry = reportedPowerTelemetry(
            snapshot = checkNotNull(base.telemetry),
            nowMs = nowMs,
            powerMilliwatts = 640_000L,
        ).copy(
            operatingState = RideOperatingState.RIDING,
            powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
            batteryCurrent = BatteryCurrentReading(
                value = BatteryCurrent.CurrentOut(100u),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry))
        layoutRide(ride)

        ShadowSystemClock.advanceBy(Duration.ofSeconds(2))
        val currentAtMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val refreshedCurrent = telemetry.copy(
            atMs = MobileMonotonicMillisDto(currentAtMs),
            speedObservedAtMs = MobileMonotonicMillisDto(currentAtMs),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(currentAtMs),
        )
        ride.render(base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = refreshedCurrent))
        layoutRide(ride)
        val flowView = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
        val flow = checkNotNull(privateField<MobileHorizonPowerFlowDto?>(flowView, "projection"))
        assertEquals(MobileHorizonPowerFlowFreshnessDto.FRESH, flow.powerFreshness)
        assertEquals(MobileHorizonPowerFlowFreshnessDto.FRESH, flow.currentFreshness)

        ShadowSystemClock.advanceBy(Duration.ofMillis(2_001))
        Shadows.shadowOf(Looper.getMainLooper()).idle()
        assertNull(privateField<MobileHorizonPowerFlowDto?>(flowView, "projection"))

        activity.setContentView(android.widget.FrameLayout(activity))
        activity.setContentView(ride)
        layoutRide(ride)
        ShadowSystemClock.advanceBy(Duration.ofMillis(2_001))
        Shadows.shadowOf(Looper.getMainLooper()).idle()
        val reattachedFlowView = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
        assertNull(privateField<MobileHorizonPowerFlowDto?>(reattachedFlowView, "projection"))
    }

    @Test
    fun driveAndUnavailableDoNotEmitLowHeadroomWarningFromTrace() = withRide { _, ride ->
        val demoController = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demoController.start(MobileDemoVehicleProfileDto.ELECTRIC_SCOOTER)
            val baseDemo = checkNotNull(demoController.currentState())
            val lowDippingTrace = baseDemo.traceProjection.copy(
                latestHeadroomPermille = 150u,
                trend = MobileHeadroomTrendDto.DIPPING,
                isStale = false,
                alarmThresholdPermille = 200u,
            )
            val session = checkNotNull(baseDemo.presentation.session)
            val identity = checkNotNull(session.identity)
            val cleanFrame = baseDemo.frame.copy(warningActive = false, warningMessage = null)

            // DRIVE mode ignores low/dipping headroom trace when there is no explicit warning.
            val driveState = baseDemo.copy(
                frame = cleanFrame,
                traceProjection = lowDippingTrace,
                inDropout = false,
                presentation = baseDemo.presentation.copy(
                    link = fixtureLink(session.copy(
                        identity = identity.copy(
                            vehicleKind = MobileVehicleKindDto.SCOOTER,
                            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
                            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                        ),
                    )),
                    telemetry = baseDemo.presentation.telemetry?.copy(
                        vescWarning = MobileVescRideWarningDto.NONE,
                        vescStopReason = MobileVescRideStopReasonDto.NONE,
                    ),
                ),
            )
            ride.renderDemo(driveState)
            layoutRide(ride)
            assertEquals(MobileHorizonRideModeDto.DRIVE, privateField<MobileHorizonRideModeDto>(ride, "horizonRideMode"))
            val driveBanner = checkNotNull(privateField<View?>(ride, "warningBanner"))
            assertTrue(driveBanner.visibility != View.VISIBLE)

            // Explicit controller/frame warning remains intact on DRIVE.
            ride.renderDemo(driveState.copy(frame = cleanFrame.copy(warningActive = true, warningMessage = "Controller fault")))
            layoutRide(ride)
            val faultBanner = checkNotNull(privateField<View?>(ride, "warningBanner"))
            assertEquals(View.VISIBLE, faultBanner.visibility)
            assertTrue(faultBanner.contentDescription?.toString()?.contains("Controller fault") == true)

            // UNAVAILABLE mode with pending classification ignores headroom trace and keeps common instruments mounted.
            val unavailableState = driveState.copy(
                presentation = driveState.presentation.copy(
                    link = fixtureLink(session.copy(
                        identity = identity.copy(
                            vehicleKind = MobileVehicleKindDto.UNKNOWN,
                            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
                            classificationRequirement = MobileVehicleClassificationRequirementDto.PENDING,
                        ),
                    )),
                ),
            )
            ride.renderDemo(unavailableState)
            layoutRide(ride)
            assertEquals(MobileHorizonRideModeDto.UNAVAILABLE, privateField<MobileHorizonRideModeDto>(ride, "horizonRideMode"))
            val unavailableBanner = checkNotNull(privateField<View?>(ride, "warningBanner"))
            assertTrue(unavailableBanner.visibility != View.VISIBLE)
            assertNotNull(findTag(ride, "ride.hero.speed"))
            assertNotNull(findTag(ride, "ride.readings.open"))
        } finally {
            demoController.close()
        }
    }

    @Test
    fun generatedLowHeadroomWarningSuppressesVehicleContext() = withRide { _, ride ->
        val demoController = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demoController.start(MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE)
            demoController.pauseTicker()
            val base = checkNotNull(demoController.currentState())
            val warningState = base.copy(
                frame = base.frame.copy(warningActive = false, warningMessage = null),
                traceProjection = base.traceProjection.copy(
                    latestHeadroomPermille = 150u,
                    trend = MobileHeadroomTrendDto.DIPPING,
                    isStale = false,
                    alarmThresholdPermille = 200u,
                ),
                presentation = base.presentation.copy(
                    telemetry = base.presentation.telemetry?.copy(
                        vescWarning = MobileVescRideWarningDto.NONE,
                        vescStopReason = MobileVescRideStopReasonDto.NONE,
                    ),
                ),
            )

            ride.renderDemo(warningState)
            layoutRide(ride)

            val warningBanner = checkNotNull(privateField<View?>(ride, "warningBanner"))
            val contextPill = checkNotNull(findTag(ride, "ride.hero.context"))
            assertEquals(View.VISIBLE, warningBanner.visibility)
            assertEquals(View.GONE, contextPill.visibility)
        } finally {
            demoController.close()
        }
    }

    @Test
    fun fakeDeviceMonotonicClockDrivesDemoEfficiencyAndDropoutState() = withRide { _, ride ->
        val demoController = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demoController.start(MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD)
            demoController.pauseTicker()
            demoController.stepTo(2_000uL)
            demoController.stepTo(4_000uL)
            val state = checkNotNull(demoController.currentState())

            ride.renderDemo(state)
            layoutRide(ride)

            val tracker = checkNotNull(
                privateField<MobileRideEfficiencyTrackerHandle?>(ride, "demoEfficiencyTracker"),
            )
            val efficiency = tracker.projection(state.monotonicNowMs, false)
            assertTrue(efficiency.status != MobileRideEfficiencyStatusDto.UNAVAILABLE)
            val flowView = checkNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
            val flow = checkNotNull(privateField<MobileHorizonPowerFlowDto?>(flowView, "projection"))
            assertEquals(MobileHorizonPowerFlowFreshnessDto.FRESH, flow.powerFreshness)
            assertNotNull(flow.powerObservedAtMs)

            demoController.triggerDropout()
            val dropout = checkNotNull(demoController.currentState())
            ride.renderDemo(dropout)
            layoutRide(ride)
            assertEquals(
                "Power, —, Signal lost",
                flowView.contentDescription?.toString(),
            )
        } finally {
            demoController.close()
        }
    }

    @Test
    fun tokenChangeOnSamePlatformClearsTripCacheAndRestoredBanner() = withRide { activity, ride ->
        val gen1 = freshAeroPresentation(platformIdentifier = "same-board", generation = 1UL)
        val gen1Session = checkNotNull(gen1.session)
        val gen1Telemetry = checkNotNull(gen1.telemetry).copy(tripDistance = distanceMm(5_000UL))

        // Populate trip cache on generation 1.
        ride.render(gen1.copy(telemetry = gen1Telemetry))
        layoutRide(ride)
        assertEquals(5_000UL, privateField<ULong?>(ride, "lastKnownHorizonTripMm"))
        val speedBefore = checkNotNull(findTag(ride, "ride.hero.speed"))

        // Trigger signal loss (Disconnected/SignalLost) then restoration on generation 1 so restored banner becomes visible.
        ride.render(
            gen1.copy(
                link = fixtureLink(gen1Session.copy(
                    connection = gen1Session.connection.copy(
                        readiness = MobileConnectionReadinessDto.DISCONNECTED,
                        transport = MobileConnectionTransportStateDto.DISCONNECTED,
                    ),
                )),
                telemetry = gen1Telemetry,
            ),
        )
        layoutRide(ride)
        ride.render(gen1.copy(telemetry = gen1Telemetry))
        layoutRide(ride)
        assertTrue(privateField(ride, "restoredBannerVisible"))
        assertEquals("Signal restored", (findTag(ride, "ride.hero.context") as? TextView)?.text?.toString())

        // Switch to generation 2 on the same platform identifier without trip distance.
        val gen2Token = MobileConnectionAttemptTokenDto(generation = 2UL, platformIdentifier = "same-board")
        val now = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong())
        ride.render(
            gen1.copy(
                link = fixtureLink(gen1Session.copy(
                    connection = gen1Session.connection.copy(
                        generation = 2UL,
                        token = gen2Token,
                        readiness = MobileConnectionReadinessDto.VERIFIED,
                        transport = MobileConnectionTransportStateDto.CONNECTED,
                    ),
                )),
                telemetry = gen1Telemetry.copy(
                    atMs = now,
                    speedObservedAtMs = gen1Telemetry.speedObservedAtMs?.let { now },
                    tripDistance = null,
                ),
            ),
        )
        layoutRide(ride)

        assertNull(privateField<ULong?>(ride, "lastKnownHorizonTripMm"))
        assertFalse(privateField(ride, "restoredBannerVisible"))
        val speedAfter = checkNotNull(findTag(ride, "ride.hero.speed"))
        assertNotSame(speedBefore, speedAfter)
        val tripText = (findTag(ride, "ride.horizon.metric.trip") as? TextView)?.text?.toString()
        assertEquals(activity.getString(R.string.unavailable), tripText)
        assertTrue((findTag(ride, "ride.hero.context") as? TextView)?.text?.toString() != "Signal restored")
    }

    @Test
    fun sameTokenUnknownToScooterTransitionsHorizonRideModeFromUnavailableToDrive() = withRide { _, ride ->
        val base = freshAeroPresentation(platformIdentifier = "vesc-1", generation = 1UL)
        val session = checkNotNull(base.session)
        val baseIdentity = checkNotNull(session.identity)
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val telemetryWithTrip = reportedPowerTelemetry(
            snapshot = checkNotNull(base.telemetry),
            nowMs = nowMs,
            powerMilliwatts = -350_000L,
        ).copy(tripDistance = distanceMm(2_000UL))
        val chargingTelemetry = telemetryWithTrip.copy(
            operatingState = RideOperatingState.CHARGING,
            speed = SpeedReading(
                Speed(0),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            speedObservedAtMs = MobileMonotonicMillisDto(nowMs),
            tripDistance = null,
            batteryCurrent = BatteryCurrentReading(
                BatteryCurrent.CurrentIn(100u),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )

        ride.render(
            base.copy(
                link = fixtureLink(session.copy(
                    identity = baseIdentity.copy(
                        protocol = MobileProtocolFamilyDto.VESC,
                        vehicleKind = MobileVehicleKindDto.UNKNOWN,
                        classificationProvenance = MobileVehicleClassificationProvenanceDto.UNKNOWN,
                        classificationRequirement = MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED,
                        vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
                        vescApplicationQuery = null,
                    ),
                )),
                telemetry = telemetryWithTrip,
            ),
        )
        layoutRide(ride)

        assertEquals(MobileHorizonRideModeDto.UNAVAILABLE, privateField<MobileHorizonRideModeDto>(ride, "horizonRideMode"))
        val unknownLayout = privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection")
        assertEquals(1UL, unknownLayout?.connectionGeneration)
        assertEquals(MobileHorizonRideModeDto.UNAVAILABLE, unknownLayout?.mode)
        assertEquals(2_000UL, privateField<ULong?>(ride, "lastKnownHorizonTripMm"))
        assertNotNull(findTag(ride, "ride.hero.speed"))
        assertNotNull(findTag(ride, "ride.readings.open"))

        // Resolve classification on the exact same connection token/generation.
        ride.render(
            base.copy(
                link = fixtureLink(session.copy(
                    identity = baseIdentity.copy(
                        protocol = MobileProtocolFamilyDto.VESC,
                        vehicleKind = MobileVehicleKindDto.SCOOTER,
                        classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
                        classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                        vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
                        vescApplicationQuery = null,
                    ),
                )),
                telemetry = chargingTelemetry,
            ),
        )
        layoutRide(ride)

        assertEquals(MobileHorizonRideModeDto.DRIVE, privateField<MobileHorizonRideModeDto>(ride, "horizonRideMode"))
        val scooterLayout = privateField<MobileHorizonRideLayoutProjectionDto?>(ride, "horizonRideLayoutProjection")
        assertEquals(1UL, scooterLayout?.connectionGeneration)
        assertEquals(MobileHorizonRideModeDto.DRIVE, scooterLayout?.mode)
        assertTrue(scooterLayout?.powerAvailable == true)
        assertNotNull(privateField<View?>(ride, "horizonPowerFlowView"))
        assertNull(privateField<View?>(ride, "horizonHeadroomView"))
        assertEquals(2_000UL, privateField<ULong?>(ride, "lastKnownHorizonTripMm"))
        assertNull(privateField<MobileHorizonOperatingInputDto?>(ride, "lastOperatingInput")?.powerMilliwatts)
        assertTrue(privateField<MobileHorizonOperatingProjectionDto?>(ride, "lastOperatingProjection")?.usesChargeHero == true)
        assertEquals(
            "Charging, −350 W, External power",
            privateField<View?>(ride, "horizonPowerFlowView")?.contentDescription?.toString(),
        )

        val scooterSurfaceKey = privateField<Any?>(ride, "surfaceKey")
        val ebikeIdentity = baseIdentity.copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.EBIKE,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        ride.render(
            base.copy(
                link = fixtureLink(session.copy(identity = ebikeIdentity)),
                telemetry = telemetryWithTrip,
            ),
        )
        layoutRide(ride)
        assertEquals(MobileHorizonRideModeDto.DRIVE, privateField<MobileHorizonRideModeDto>(ride, "horizonRideMode"))
        assertEquals(MobileVehicleKindDto.EBIKE, privateField<MobileVehicleKindDto>(ride, "resolvedVehicleKind"))
        assertFalse(scooterSurfaceKey == privateField<Any?>(ride, "surfaceKey"))
    }

    @Test
    fun ebikeAssistCueRequiresFreshReportedValueFromCurrentResolvedSession() = withRide { activity, ride ->
        ShadowSystemClock.advanceBy(Duration.ofSeconds(3))
        val base = freshAeroPresentation(platformIdentifier = "ebike-assist", generation = 1UL)
        val session = checkNotNull(base.session)
        val baseIdentity = checkNotNull(session.identity)
        val identity = baseIdentity.copy(
            protocol = MobileProtocolFamilyDto.CATALOG,
            vehicleKind = MobileVehicleKindDto.EBIKE,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
        )
        val assistReading = EbikeAssistLevelReading(
            value = EbikeAssistLevel(value = 7u.toUByte()),
            source = MobileValueSourceDto.REPORTED,
            quality = MobileValueQualityDto.KNOWN,
            verification = MobileVerificationStatusDto.SOURCE_VERIFIED,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            ebikeAssistLevel = assistReading,
            ebikeAssistLevelObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        val presentation = base.copy(
            link = fixtureLink(session.copy(identity = identity)),
            telemetry = telemetry,
        )
        fun contextPill(): TextView = checkNotNull(findTag(ride, "ride.hero.context") as? TextView)

        ride.render(presentation)
        layoutRide(ride)
        assertEquals(View.VISIBLE, contextPill().visibility)
        assertEquals(
            activity.getString(R.string.ride_horizon_ebike_assist_level, 7),
            contextPill().text.toString(),
        )
        assertFalse(contextPill().text.toString().contains('/'))

        ride.render(
            presentation.copy(
                telemetry = telemetry.copy(
                    ebikeAssistLevel = null,
                    ebikeAssistLevelObservedAtMs = null,
                ),
            ),
        )
        layoutRide(ride)
        assertEquals(View.GONE, contextPill().visibility)

        ride.render(
            presentation.copy(
                telemetry = telemetry.copy(ebikeAssistLevelObservedAtMs = null),
            ),
        )
        layoutRide(ride)
        assertEquals(View.GONE, contextPill().visibility)

        val staleAssist = telemetry.copy(
            ebikeAssistLevelObservedAtMs = MobileMonotonicMillisDto(nowMs - 3_000UL),
        )
        ride.render(presentation.copy(telemetry = staleAssist))
        layoutRide(ride)
        assertEquals(View.GONE, contextPill().visibility)

        ride.render(
            presentation.copy(
                telemetry = telemetry.copy(
                    ebikeAssistLevel = assistReading.copy(source = MobileValueSourceDto.CALCULATED),
                ),
            ),
        )
        layoutRide(ride)
        assertEquals(View.GONE, contextPill().visibility)

        ride.render(
            presentation.copy(
                link = fixtureLink(session.copy(
                    identity = identity.copy(vehicleKind = MobileVehicleKindDto.SCOOTER),
                )),
                telemetry = telemetry,
            ),
        )
        layoutRide(ride)
        assertEquals(View.GONE, contextPill().visibility)

        ride.render(
            presentation.copy(
                link = fixtureLink(session.copy(
                    identity = identity.copy(
                        vehicleKind = MobileVehicleKindDto.UNKNOWN,
                        classificationProvenance = MobileVehicleClassificationProvenanceDto.UNKNOWN,
                        classificationRequirement = MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED,
                    ),
                )),
                telemetry = telemetry,
            ),
        )
        layoutRide(ride)
        assertEquals(View.GONE, contextPill().visibility)

        ride.render(
            presentation.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(generation = 2UL),
                )),
                telemetry = telemetry,
            ),
        )
        layoutRide(ride)
        assertEquals(View.GONE, contextPill().visibility)

        val replacementToken = MobileConnectionAttemptTokenDto(
            generation = 2UL,
            platformIdentifier = "ebike-assist",
        )
        ride.render(
            presentation.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(
                        generation = 2UL,
                        token = replacementToken,
                    ),
                )),
                telemetry = telemetry.copy(
                    atMs = MobileMonotonicMillisDto(nowMs),
                    ebikeAssistLevel = null,
                    ebikeAssistLevelObservedAtMs = null,
                ),
            ),
        )
        layoutRide(ride)
        assertEquals(View.GONE, contextPill().visibility)
    }

    @Test
    fun explicitDeviceWarningHidesEbikeAssistContext() = withRide { _, ride ->
        ShadowSystemClock.advanceBy(Duration.ofSeconds(3))
        val base = freshAeroPresentation(platformIdentifier = "ebike-warning", generation = 1UL)
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.EBIKE,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val assistReading = EbikeAssistLevelReading(
            value = EbikeAssistLevel(value = 7u.toUByte()),
            source = MobileValueSourceDto.REPORTED,
            quality = MobileValueQualityDto.KNOWN,
            verification = MobileVerificationStatusDto.SOURCE_VERIFIED,
        )
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            ebikeAssistLevel = assistReading,
            ebikeAssistLevelObservedAtMs = MobileMonotonicMillisDto(nowMs),
            vescWarning = MobileVescRideWarningDto.MOTOR_TEMPERATURE,
        )
        val ridePresentation = base.copy(
            link = fixtureLink(session.copy(identity = identity)),
            telemetry = telemetry,
        )

        ride.render(ridePresentation)
        layoutRide(ride)

        val contextPill = checkNotNull(findTag(ride, "ride.hero.context") as? TextView)
        assertEquals(View.GONE, contextPill.visibility)
        val warningBanner = checkNotNull(privateField<View?>(ride, "warningBanner"))
        assertEquals(View.VISIBLE, warningBanner.visibility)
    }

    @Test
    fun componentTemperatureWarningPromotesOnlyItsFreshSensor() = withRide { activity, ride ->
        val base = freshAeroPresentation(platformIdentifier = "vesc-temperature", generation = 1UL)
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.EMOTO,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        fun temperature(celsius: Int) = TemperatureReading(
            Temperature(celsius * 1_000),
            MobileValueSourceDto.REPORTED,
            MobileValueQualityDto.KNOWN,
            MobileVerificationStatusDto.HARDWARE_VERIFIED,
        )
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            speedObservedAtMs = MobileMonotonicMillisDto(nowMs),
            vescWarning = MobileVescRideWarningDto.MOTOR_TEMPERATURE,
            controllerTemperature = temperature(95),
            controllerTemperatureObservedAtMs = MobileMonotonicMillisDto(nowMs),
            motorTemperature = temperature(89),
            motorTemperatureObservedAtMs = MobileMonotonicMillisDto(nowMs),
            batteryTemperature = temperature(100),
            batteryTemperatureObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        val presentation = base.copy(link = fixtureLink(session.copy(identity = identity)), telemetry = telemetry)

        ride.render(presentation)
        layoutRide(ride)
        val rangeLabel = checkNotNull(privateField<TextView?>(ride, "horizonRangeLabelView"))
        val rangeValue = checkNotNull(privateField<TextView?>(ride, "horizonRangeValueView"))
        val motorDisplay = rideTemperatureDisplay(89_000)
        assertEquals("${motorDisplay.text} ${motorDisplay.unitSymbol}", rangeValue.text.toString())
        assertFalse(rangeLabel.text.toString() == activity.getString(R.string.temperature))

        val staleMotor = telemetry.copy(
            motorTemperatureObservedAtMs = MobileMonotonicMillisDto(nowMs - 3_000UL),
        )
        ride.render(presentation.copy(telemetry = staleMotor))
        layoutRide(ride)
        assertEquals(activity.getString(R.string.unavailable), rangeValue.text.toString())

        val mosfet = telemetry.copy(vescWarning = MobileVescRideWarningDto.MOSFET_TEMPERATURE)
        ride.render(presentation.copy(telemetry = mosfet))
        layoutRide(ride)
        val controllerDisplay = rideTemperatureDisplay(95_000)
        assertEquals("${controllerDisplay.text} ${controllerDisplay.unitSymbol}", rangeValue.text.toString())
        assertFalse(rangeLabel.text.toString() == activity.getString(R.string.temperature))

        val staleController = mosfet.copy(
            controllerTemperatureObservedAtMs = MobileMonotonicMillisDto(nowMs - 3_000UL),
        )
        ride.render(presentation.copy(telemetry = staleController))
        layoutRide(ride)
        assertEquals(activity.getString(R.string.unavailable), rangeValue.text.toString())
    }
}
