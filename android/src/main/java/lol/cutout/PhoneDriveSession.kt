package lol.cutout

import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import java.util.logging.Logger
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionStepDto
import uniffi.cutout_mobile_ffi.MobilePhoneControlException
import uniffi.cutout_mobile_ffi.MobilePhoneControlModeDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveCancelReasonDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveContactsDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveSnapshotDto
import uniffi.cutout_mobile_ffi.MobileSessionOutputDto

internal sealed interface DriveEvent {
    data object Open : DriveEvent
    data class Save(val mode: MobilePhoneControlModeDto, val throttle: String, val brake: String) : DriveEvent
    data object Dismiss : DriveEvent
    data class Activate(val generation: ULong) : DriveEvent
    data class Contact(val generation: ULong, val contacts: MobilePhoneDriveContactsDto, val at: ULong) : DriveEvent
    data class Cancel(val reason: MobilePhoneDriveCancelReasonDto) : DriveEvent
}

/** Confined to the connection owner. Only the Rust session can produce a transport effect. */
internal class PhoneDriveSession(
    private val state: CutoutSessionStateHandle,
    private val token: MobileConnectionAttemptTokenDto,
    private val now: () -> ULong,
    private val send: (MobileSessionOutputDto) -> Unit,
) {
    fun handle(event: DriveEvent): MobilePhoneDriveSnapshotDto {
        if (!state.connectionAttemptIsCurrent(token)) throw MobilePhoneControlException.DeviceChanged()
        when (event) {
            DriveEvent.Open -> {
                // Retire any held input and drain the release before loading preferences.
                cancel(MobilePhoneDriveCancelReasonDto.NAVIGATION)
                state.setPhoneDriveSettingsPresented(token, true)
                return state.loadPhoneDrivePreferences(token)
            }
            is DriveEvent.Save -> return state.savePhoneDrivePreferences(token, event.mode, event.throttle, event.brake)
            DriveEvent.Dismiss -> return state.setPhoneDriveSettingsPresented(token, false)
            is DriveEvent.Activate -> {
                // The UI sends Activate only after the sheet closes and all pointers are up.
                observe(event.generation, MobilePhoneDriveContactsDto.Released, now())
                val activated = state.activatePhoneDrive(token, event.generation, now())
                activated.generation?.let { observe(it, MobilePhoneDriveContactsDto.Released, now()) }
            }
            is DriveEvent.Contact -> observe(event.generation, event.contacts, event.at)
            is DriveEvent.Cancel -> cancel(event.reason)
        }
        return state.phoneDriveSnapshot()
    }

    private fun observe(generation: ULong, contacts: MobilePhoneDriveContactsDto, at: ULong) {
        emit(state.observePhoneDriveContactsAt(token, generation, contacts, at, now()))
    }

    private fun cancel(reason: MobilePhoneDriveCancelReasonDto) {
        state.cancelPhoneDriveAt(reason, now())
        tick(true)
    }

    fun tick(canSubmit: Boolean) {
        if (state.connectionAttemptIsCurrent(token)) emit(state.tickPhoneDrive(token, now(), canSubmit))
    }

    private fun emit(step: MobileDeviceSessionStepDto?) {
        if (step == null) return
        if (step.session.connection.token != token) {
            LOGGER.warning("Rust returned a phone-drive step for a different connection attempt")
            return
        }
        step.result.error?.let { error -> LOGGER.warning("Rust rejected phone-drive input: ${error.kind}") }
        step.result.outputs.forEach(send)
    }

    companion object {
        private val LOGGER = Logger.getLogger("CutoutPhoneDrive")
    }
}
