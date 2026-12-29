package lol.cutout.ffitest

import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import lol.cutout.ChargeEstimateRuntime
import lol.cutout.CutoutUi
import lol.cutout.RideDashboardView
import org.junit.Test
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.MobileChargeCapacitySourceDto
import uniffi.cutout_mobile_ffi.MobileChargeModeDto
import uniffi.cutout_mobile_ffi.MobileChargeModeReadingDto
import uniffi.cutout_mobile_ffi.MobileChargeProfileDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading
import uniffi.cutout_mobile_ffi.MobileRiderDashboardMetricDescriptorDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.mobileRiderDashboardProjection
import uniffi.cutout_mobile_ffi.MobileChargeEstimateUnavailableReasonDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimatePhaseDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.RideOperatingState

/** Exercises charge sampling and the dashboard using Rust replay telemetry only. */
open class ChargeEstimateRuntimeTest {
    @Test
    fun estimatorSamplesRustReplayAndDashboardDisplaysRustChargeState() {
        val replay = productionReplayPresentation()
        val runtime = ChargeEstimateRuntime()
        try {
            check(runtime.observe(null, null, null) == null) {
                "Disconnected sessions must not retain or publish a charge estimate"
            }
            val chargingTelemetry = checkNotNull(replay.telemetry).copy(operatingState = RideOperatingState.CHARGING)
            val originalSession = checkNotNull(replay.session)
            val verified = originalSession.copy(connection = originalSession.connection.copy(
                readiness = MobileConnectionReadinessDto.VERIFIED,
            ))
            val charging = replay.copy(link = fixtureLink(verified), telemetry = chargingTelemetry)
            val state = runtime.observe(charging.session, charging.settings, charging.telemetry)
            checkNotNull(state) { "Connected Rust replay telemetry should be sampled by the Rust estimator" }
            if (charging.settings?.defaultChargeProfile == null) {
                val phase = state.phase
                check(phase is MobileChargeEstimatePhaseDto.Unavailable)
                check(phase.reason == MobileChargeEstimateUnavailableReasonDto.CAPACITY_MISSING)
            }

            val context = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
            val dashboard = RideDashboardView(context, {}, {})
            dashboard.render(charging, state)
            val expected = when (state.phase) {
                MobileChargeEstimatePhaseDto.Full -> CutoutUi(context).label("charge.estimate.value.full")
                MobileChargeEstimatePhaseDto.Balancing -> CutoutUi(context).label("charge.estimate.value.balancing")
                is MobileChargeEstimatePhaseDto.Available -> null
                is MobileChargeEstimatePhaseDto.CollectingSamples,
                MobileChargeEstimatePhaseDto.Stale,
                is MobileChargeEstimatePhaseDto.Unavailable,
                is MobileChargeEstimatePhaseDto.Failed -> CutoutUi(context).label("euc.status.charging")
            }
            if (expected != null) {
                check(dashboard.currentDetailsSnapshot().any { it.value.contains(expected) || it.label == expected }) {
                    "Dashboard did not display the Rust charge state $expected"
                }
            }
        } finally {
            runtime.close()
        }
    }

    @Test
    fun fullSnapshotsClearAndRestoreEstimatedBatteryAndChargeProjection() {
        val replay = productionReplayPresentation()
        val original = checkNotNull(replay.session)
        val session = original.copy(connection = original.connection.copy(
            readiness = MobileConnectionReadinessDto.VERIFIED,
        ))
        val profile = MobileChargeProfileDto(
            sessionId = 1UL,
            profileId = 1U,
            capacityMilliampHours = 10_000U,
            capacitySource = MobileChargeCapacitySourceDto.PROTOCOL_PROFILE,
            verification = MobileVerificationStatusDto.SOURCE_VERIFIED,
            chargeFlowVerification = MobileVerificationStatusDto.SOURCE_VERIFIED,
        )
        val settings = checkNotNull(replay.settings).copy(
            connection = session.connection,
            defaultChargeProfile = profile,
        )
        val snapshot = checkNotNull(replay.telemetry).copy(
            atMs = null,
            speed = SpeedReading(Speed(0), MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.SOURCE_VERIFIED),
            powerFlow = null,
            batteryCurrent = null,
            batteryTemperature = null,
            operatingState = RideOperatingState.CHARGING,
            chargeMode = MobileChargeModeReadingDto(
                MobileChargeModeDto.CHARGING,
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.SOURCE_VERIFIED,
            ),
            batteryLevelReported = null,
        )
        val context = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
        val dashboard = RideDashboardView(context, {}, {})
        ChargeEstimateRuntime().use { runtime ->
            for (percent in listOf(71, null, 63)) {
                val level = percent?.let {
                    BatteryLevelReading(BatteryLevel(it.toUByte()), MobileValueSourceDto.ESTIMATED,
                        MobileValueQualityDto.INFERRED, MobileVerificationStatusDto.INFERRED)
                }
                val observedAt = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().toULong())
                val current = snapshot.copy(
                    atMs = observedAt,
                    speedObservedAtMs = observedAt,
                    batteryLevelEstimated = level,
                    batteryLevelEstimatedObservedAtMs = level?.let { observedAt },
                )
                val presentation = replay.copy(link = fixtureLink(session), settings = settings, telemetry = current)
                val state = checkNotNull(runtime.observe(session, settings, current))
                val evidence = "battery=$percent phase=${state.phase}"
                dashboard.render(presentation, state)
                val battery = mobileRiderDashboardProjection(current).dashboardMetrics
                    .filterIsInstance<MobileRiderDashboardMetricDescriptorDto.BatteryLevel>()
                    .firstOrNull()?.reading
                check(battery == level)
                if (percent == null) {
                    val phase = state.phase
                    check(phase is MobileChargeEstimatePhaseDto.Unavailable) { evidence }
                    check(phase.reason == MobileChargeEstimateUnavailableReasonDto.BATTERY_LEVEL_MISSING) { evidence }
                    check(!hasText(dashboard, "≈71")) { "The dashboard retained the previous estimate" }
                } else {
                    val phase = state.phase
                    check(phase is MobileChargeEstimatePhaseDto.CollectingSamples) { evidence }
                    check(hasText(dashboard, "≈$percent")) { "The dashboard did not replace the battery estimate" }
                }
            }
        }
    }

    @Test
    fun retainedConnectionTokenCannotKeepAnOfflineChargeEstimateAlive() {
        val replay = productionReplayPresentation()
        val session = checkNotNull(replay.session)
        ChargeEstimateRuntime().use { runtime ->
            val connected = session.copy(connection = session.connection.copy(
                readiness = MobileConnectionReadinessDto.VERIFIED,
                transport = MobileConnectionTransportStateDto.CONNECTED,
            ))
            checkNotNull(runtime.observe(connected, replay.settings, replay.telemetry))
            val offline = connected.copy(connection = connected.connection.copy(
                transport = MobileConnectionTransportStateDto.DISCONNECTED,
            ))
            check(runtime.observe(offline, replay.settings, replay.telemetry) == null)
        }
    }

    private fun hasText(view: View, expected: String): Boolean =
        (view is TextView && (view.text.toString() == expected || view.text.toString() == "$expected%")) ||
            (view is ViewGroup && (0 until view.childCount).any { hasText(view.getChildAt(it), expected) })
}
