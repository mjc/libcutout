package lol.cutout.ffitest

import android.os.SystemClock
import lol.cutout.BlePresentation
import lol.cutout.PevSession
import lol.cutout.smoke.eucReplayGatt
import lol.cutout.smoke.eucReplayInputs
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileLinkViewDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileSessionInputKindDto

/** The existing public capture through the production adapter; no Bluetooth effects execute. */
internal fun productionReplayPresentation(): BlePresentation = CutoutSessionStateHandle().use { state ->
    var clock = 0UL
    val token = checkNotNull(state.beginConnectionAttempt("ui-replay", clock).token)
    state.connectionLinkEstablished(token)
    state.observeConnectionGatt(token, eucReplayGatt())
    var latest = BlePresentation()
    val session = PevSession(state, token, { clock }, {}) { _, telemetry, settings ->
        latest = BlePresentation(link = state.linkView(),
            telemetry = telemetry, settings = settings)
    }
    for (input in eucReplayInputs().filter { it.kind == MobileSessionInputKindDto.NOTIFICATION }) {
        clock = input.monotonicMs.milliseconds
        session.notification(input.channel, input.bytes)
    }
    check(latest.telemetry?.voltage != null)
    val now = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().toULong())
    latest.copy(
        telemetry = latest.telemetry?.copy(
            atMs = now,
            speedObservedAtMs = latest.telemetry?.speedObservedAtMs?.let { now },
        ),
    )
}

private val emptyFixtureLink by lazy { CutoutSessionStateHandle().use { it.linkView() } }

/** Preserve the supplied session verbatim, including stale or unverified test attempts. */
internal fun fixtureLink(
    session: MobileDeviceSessionSnapshotDto?,
    template: MobileLinkViewDto? = null,
): MobileLinkViewDto? {
    session ?: return null
    val id = session.connection.token?.platformIdentifier
    return (template ?: emptyFixtureLink).copy(platformIdentifier = id, selectedIdentifier = id, session = session)
}
