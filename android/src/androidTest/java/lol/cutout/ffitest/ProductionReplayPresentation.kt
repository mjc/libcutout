package lol.cutout.ffitest

import android.os.SystemClock
import lol.cutout.BlePresentation
import lol.cutout.PevSession
import lol.cutout.smoke.eucReplayGatt
import lol.cutout.smoke.eucReplayInputs
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileLinkEventDto
import uniffi.cutout_mobile_ffi.MobileLinkStageDto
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

/** Give synthetic replay snapshots the same single link container as production. */
internal fun fixtureLink(session: MobileDeviceSessionSnapshotDto?): MobileLinkViewDto? {
    session ?: return null
    val recordedToken = checkNotNull(session.connection.token) {
        "A connected replay fixture must carry its Rust connection attempt token"
    }
    check(session.connection.readiness == MobileConnectionReadinessDto.VERIFIED)
    check(session.connection.transport == MobileConnectionTransportStateDto.CONNECTED)
    return CutoutSessionStateHandle().use { state ->
        var attempt = state.connectionAttemptSnapshot()
        while (attempt.generation < recordedToken.generation) {
            attempt = state.beginConnectionAttempt(recordedToken.platformIdentifier, attempt.generation)
        }
        check(attempt.generation == recordedToken.generation) {
            "Replay attempt generation ${recordedToken.generation} cannot be represented by the Rust link owner"
        }
        val token = checkNotNull(attempt.token)
        check(token.platformIdentifier == recordedToken.platformIdentifier)
        state.connectionLinkEstablished(token)
        val connectedAttempt = state.connectionAttemptSnapshot()
        check(connectedAttempt.token == token)
        val published = state.applyLinkEvent(
            MobileLinkEventDto.Progress(connectedAttempt, MobileLinkStageDto.LIVE),
        )
        check(published.accepted && published.stage == MobileLinkStageDto.LIVE)
        check(published.platformIdentifier == token.platformIdentifier)
        check(published.session.connection.token == token)
        check(published.session.connection.generation == token.generation)

        val fixtureSession = session.copy(
            connection = session.connection.copy(
                generation = connectedAttempt.generation,
                token = token,
                readiness = session.connection.readiness,
                transport = connectedAttempt.transport,
            ),
        )
        check(fixtureSession.connection.token == published.session.connection.token)
        check(fixtureSession.connection.generation == published.session.connection.generation)
        check(fixtureSession.connection.readiness == MobileConnectionReadinessDto.VERIFIED)
        check(fixtureSession.connection.transport == MobileConnectionTransportStateDto.CONNECTED)
        published.copy(session = fixtureSession)
    }
}
