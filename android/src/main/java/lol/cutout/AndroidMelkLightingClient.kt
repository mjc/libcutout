package lol.cutout

import android.Manifest
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.BluetoothStatusCodes
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.content.BroadcastReceiver
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.util.Base64
import android.util.Log
import uniffi.cutout_mobile_ffi.MobileBluetoothUuid
import uniffi.cutout_mobile_ffi.MobileLightingPlaybackDto
import uniffi.cutout_mobile_ffi.MobileMelkClockDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingCharacteristicEvidenceDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingCommandStatusDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingRestoreStateDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionActionDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionCandidateDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionCore
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionEventDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionStateDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingTimerDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingWriteDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingWriteModeDto
import uniffi.cutout_mobile_ffi.MobileMelkScheduleDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingAccessoryStore
import uniffi.cutout_mobile_ffi.MobileRgbLightingConfirmationStateDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingConnectionStateDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingIdentifierPolicy
import uniffi.cutout_mobile_ffi.MobileRgbLightingPartialStateDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingPresetDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingStorageReceipt
import uniffi.cutout_mobile_ffi.MobileRgbLightingStorageSnapshot
import uniffi.cutout_mobile_ffi.RideDatabaseHandle
import uniffi.cutout_mobile_ffi.mobileMelkCommandStatus
import uniffi.cutout_mobile_ffi.openRgbLightingAccessoryStore
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

data class LightingPresentation(
    val snapshot: MobileMelkLightingSessionSnapshotDto,
    val candidates: List<MobileMelkLightingSessionCandidateDto>,
    val pairedIdentifier: String?,
    val alias: String?,
    val associatedVehicle: String?,
    val restoreEnabled: Boolean,
    val requested: MobileMelkLightingRestoreStateDto?,
    val confirmed: MobileMelkLightingRestoreStateDto?,
    val presets: List<MobileRgbLightingPresetDto>,
    val error: String? = null,
    val permissionMissing: Boolean = false,
    /** Currently selected opaque PEV identity, supplied by the app's selected device token. */
    val selectedVehicle: String? = null,
)

/** Native BLE effects for the Rust-owned MELK session reducer. No MELK frames or retry policy live here. */
class AndroidMelkLightingClient(
    private val context: Context,
    databaseProvider: (() -> RideDatabaseHandle)? = null,
) : AutoCloseable {
    private val thread = HandlerThread("CutoutMelkLighting").apply {
        isDaemon = true
        start()
    }
    private val owner = Handler(thread.looper)
    private val main = Handler(Looper.getMainLooper())
    private val manager = context.getSystemService(BluetoothManager::class.java)
    private val core = MobileMelkLightingSessionCore()
    private val preferences = context.getSharedPreferences(LEGACY_PREFERENCES_NAME, Context.MODE_PRIVATE)
    private val databaseProvider: (() -> RideDatabaseHandle)? =
        databaseProvider ?: (context.applicationContext as? CutoutApplication)?.let { app ->
            { app.rides.databaseForNativeOwner() }
        }
    private val databaseRef = AtomicReference<RideDatabaseHandle?>(null)
    @Volatile private var store: MobileRgbLightingAccessoryStore = openRgbLightingAccessoryStore(
        MobileRgbLightingStorageSnapshot(
            storeBytes = null,
            legacyRecordBytes = null,
            legacyRestore = null,
            identifierPolicy = MobileRgbLightingIdentifierPolicy.PLATFORM_SCOPED,
        )
    ).store
    private val candidates = linkedMapOf<String, Pair<BluetoothDevice, MobileMelkLightingSessionCandidateDto>>()
    private var activeGatt: BluetoothGatt? = null
    private var activeId: String? = null
    private var scanCallback: ScanCallback? = null
    private val timers = mutableMapOf<MobileMelkLightingTimerDto, Runnable>()
    @Volatile private var listener: ((LightingPresentation) -> Unit)? = null
    private val observers = CopyOnWriteArrayList<(LightingPresentation) -> Unit>()
    @Volatile private var presentation = makePresentation()
    private var lastColorPreview = 0L
    private var restoreAttempted = false
    private var pendingScope: String? = null
    private var pendingState: MobileMelkLightingRestoreStateDto? = null
    private val closed = AtomicBoolean(false)

    private val adapterReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action != BluetoothAdapter.ACTION_STATE_CHANGED) return
            val state = intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR)
            postOnOwner {
                val poweredOn = state == BluetoothAdapter.STATE_ON
                if (!poweredOn) { stopScan(); closeGatt() }
                handle(MobileMelkLightingSessionEventDto.BluetoothState(poweredOn, state))
                if (!hasPermissions()) publish(permissionMissing = true)
            }
        }
    }

    init {
        context.applicationContext.registerReceiver(adapterReceiver, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED), Context.RECEIVER_NOT_EXPORTED)
        postOnOwner { loadStoreOnOwner() }
    }

    private fun resolveDatabaseOnOwner(): RideDatabaseHandle? {
        databaseRef.get()?.let { return it }
        val provider = databaseProvider ?: return null
        return provider.invoke().also { databaseRef.set(it) }
    }

    private fun loadStoreOnOwner() {
        val legacyEncoded = preferences.getString(LEGACY_STORE_KEY, null)
        val legacyBytes = legacyEncoded?.let { encoded ->
            runCatching { Base64.decode(encoded, Base64.NO_WRAP) }.getOrElse { ByteArray(0) }
        }
        val authoritativeBytes: ByteArray?
        val clearLegacy: Boolean
        if (databaseProvider != null) {
            val reconciled = try {
                val database = checkNotNull(resolveDatabaseOnOwner())
                database.reconcileRgbLightingAccessoryStore(legacyBytes)
            } catch (error: Exception) {
                Log.w(TAG, "Unable to load lighting accessory store from SQLite", error)
                publish(error = error.message ?: "Unable to load lighting accessory store")
                return
            }
            authoritativeBytes = reconciled.storeBytes
            clearLegacy = reconciled.clearLegacy
        } else {
            authoritativeBytes = legacyBytes
            clearLegacy = false
        }
        val opened = openRgbLightingAccessoryStore(
            MobileRgbLightingStorageSnapshot(
                storeBytes = authoritativeBytes,
                legacyRecordBytes = null,
                legacyRestore = null,
                identifierPolicy = MobileRgbLightingIdentifierPolicy.PLATFORM_SCOPED,
            )
        )
        store = opened.store
        opened.store.loadErrorMessage()?.let { Log.w(TAG, it) }
        val applied = applyReceipt(opened.receipt)
        if (clearLegacy && applied) {
            preferences.edit().remove(LEGACY_STORE_KEY).apply()
        }
        publish()
    }

    private fun postOnOwner(action: () -> Unit): Boolean {
        if (closed.get()) return false
        return owner.post {
            if (closed.get()) return@post
            action()
        }
    }

    fun observe(callback: ((LightingPresentation) -> Unit)?) {
        listener = callback
        main.post { callback?.invoke(presentation) }
    }

    fun addObserver(callback: (LightingPresentation) -> Unit): AutoCloseable {
        observers += callback
        main.post { if (callback in observers) callback(presentation) }
        return AutoCloseable { observers.remove(callback) }
    }

    fun currentPresentation(): LightingPresentation = presentation

    fun resume(preferredPlatformIdentifier: String? = null) {
        postOnOwner {
            if (!hasPermissions()) {
                publish(error = null, permissionMissing = true)
                return@postOnOwner
            }
            try {
                core.start(preferredPlatformIdentifier ?: store.activeRecord()?.platformIdentifier())
                val adapter = manager.adapter
                core.handle(MobileMelkLightingSessionEventDto.BluetoothState(adapter?.isEnabled == true, adapter?.state ?: BluetoothAdapter.ERROR))
                execute(core.drainActions())
                publish()
            } catch (error: Exception) { fail("Bluetooth lighting session could not start", error) }
        }
    }

    /** First-pairing scans belong to the route; a paired accessory reconnects across navigation. */
    fun stopIfUnpaired() {
        postOnOwner {
            if (store.activeRecord()?.platformIdentifier().isNullOrBlank()) stopOnOwner()
        }
    }

    fun stop() {
        postOnOwner { stopOnOwner() }
    }

    private fun stopOnOwner() {
        core.stop()
        execute(core.drainActions())
        stopScan()
        closeGatt()
        timers.values.forEach(owner::removeCallbacks); timers.clear()
        store.activeRecord()?.let { active ->
            runCatching { active.setConnection(MobileRgbLightingConnectionStateDto.DISCONNECTED) }
            persist()
        }
        publish()
    }

    fun selectVehicle(identifier: String?) {
        postOnOwner {
            if (store.selectedVehicle() == identifier) return@postOnOwner
            val state = core.snapshot().state
            val wasRunning = activeGatt != null || scanCallback != null || state == MobileMelkLightingSessionStateDto.Connecting ||
                state == MobileMelkLightingSessionStateDto.Discovering || state == MobileMelkLightingSessionStateDto.Ready ||
                state == MobileMelkLightingSessionStateDto.Scanning || state is MobileMelkLightingSessionStateDto.Retrying
            if (wasRunning) {
                core.stop(); execute(core.drainActions()); closeGatt(); stopScan()
                timers.values.forEach(owner::removeCallbacks); timers.clear()
            }
            applyReceipt(store.switchVehicle(identifier))
            restoreAttempted = false
            val activeIdentifier = store.activeRecord()?.platformIdentifier()
            if (wasRunning || activeIdentifier != null) {
                core.start(activeIdentifier)
                val adapter = manager.adapter
                core.handle(MobileMelkLightingSessionEventDto.BluetoothState(adapter?.isEnabled == true, adapter?.state ?: BluetoothAdapter.ERROR))
                execute(core.drainActions())
            }
            publish()
        }
    }

    fun selectCandidate(identifier: String) {
        postOnOwner { core.selectCandidate(identifier); execute(core.drainActions()); publish() }
    }

    fun setPower(value: Boolean) {
        postOnOwner {
            if (core.setPower(value)) {
                val next = currentRequested().copy(powerOn = value)
                pendingScope = "power"
                pendingState = next
                saveRequested(next)
                core.flushWrites(activeGatt != null)
                execute(core.drainActions())
                publish()
            }
            else publish(error = "Power command was not accepted")
        }
    }
    fun setBrightness(value: Int) {
        postOnOwner {
            val next = currentRequested().copy(brightness = value.coerceIn(0, 100).toUByte())
            if (core.setBrightness(next.brightness)) { pendingScope = "brightness"; pendingState = next; saveRequested(next); core.flushWrites(activeGatt != null); execute(core.drainActions()); publish() }
            else publish(error = "Brightness command was not accepted")
        }
    }
    fun setSolidColor(red: Int, green: Int, blue: Int, preview: Boolean = false) {
        postOnOwner {
            if (preview && SystemClock.elapsedRealtime() - lastColorPreview < 34) return@postOnOwner
            val requested = currentRequested()
            val state = requested.copy(red = red.coerceIn(0,255).toUByte(), green = green.coerceIn(0,255).toUByte(), blue = blue.coerceIn(0,255).toUByte(), playback = null)
            val wasSolid = requested.playback == null || requested.playback == MobileLightingPlaybackDto.Solid
            val accepted = if (wasSolid) core.setSolidColor(state.red, state.green, state.blue) else core.applyState(state)
            if (!accepted) { publish(error = "Color command was not accepted"); return@postOnOwner }
            if (!preview) { pendingScope = if (wasSolid) "color" else "state"; pendingState = state; saveRequested(state) }
            if (preview) lastColorPreview = SystemClock.elapsedRealtime()
            core.flushWrites(activeGatt != null); execute(core.drainActions()); if (!preview) publish()
        }
    }

    fun setEffectSpeed(value: Int) = mutate("Effect speed command was not accepted") {
        val old = currentRequested(); val playback = old.playback as? MobileLightingPlaybackDto.Effect ?: return@mutate false
        val accepted = core.setEffectSpeed(value.coerceIn(0,255).toUByte())
        if (accepted) {
            val next = old.copy(playback = MobileLightingPlaybackDto.Effect(playback.pattern, value.coerceIn(0, 255).toUByte()))
            pendingScope = "speed"
            pendingState = next
            saveRequested(next)
        }
        accepted
    }

    fun applyPlayback(playback: MobileLightingPlaybackDto) {
        postOnOwner {
            val old = currentRequested()
            val next = old.copy(playback = playback, powerOn = if (playback == MobileLightingPlaybackDto.Solid) old.powerOn else true)
            if (core.applyState(next)) { pendingScope = "state"; pendingState = next; saveRequested(next); core.flushWrites(activeGatt != null); execute(core.drainActions()); publish() }
            else publish(error = "Playback command was not accepted")
        }
    }

    fun stopMusic() = applyPlayback(MobileLightingPlaybackDto.Solid)
    fun setSchedule(schedule: MobileMelkScheduleDto, clock: MobileMelkClockDto): Boolean {
        if (closed.get()) return false
        val runOnOwner = {
            val accepted = core.setSchedule(schedule, clock)
            if (accepted) {
                core.flushWrites(activeGatt != null)
                execute(core.drainActions())
                publish()
            }
            accepted
        }
        if (Looper.myLooper() == thread.looper) return runOnOwner()
        val latch = CountDownLatch(1)
        val outcome = AtomicReference<Result<Boolean>>()
        val posted = owner.post {
            if (closed.get()) {
                outcome.set(Result.success(false))
                latch.countDown()
                return@post
            }
            outcome.set(
                try {
                    Result.success(runOnOwner())
                } catch (error: Exception) {
                    Result.failure(error)
                },
            )
            latch.countDown()
        }
        if (!posted) return false
        val completed = try {
            latch.await(SCHEDULE_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            return false
        }
        if (!completed) {
            Log.w(TAG, "Timed out waiting for lighting schedule command")
            return false
        }
        return outcome.get()?.getOrThrow() ?: false
    }
    fun savePreset(name: String) {
        postOnOwner {
            val selected = store.activeRecord() ?: return@postOnOwner publish(error = "Pair an accessory before saving scenes")
            try { selected.addPreset(name.trim(), currentRequested()); persist(); publish() }
            catch (error: Exception) { publish(error = error.message ?: "Scene could not be saved") }
        }
    }
    fun replacePreset(name: String) {
        postOnOwner {
            val selected = store.activeRecord() ?: return@postOnOwner
            try { selected.replacePreset(name, currentRequested()); persist(); publish() }
            catch (error: Exception) { publish(error = error.message ?: "Scene could not be updated") }
        }
    }
    fun removePreset(name: String) {
        postOnOwner { store.activeRecord()?.let { it.removePreset(name); persist(); publish() } }
    }
    fun applyPreset(preset: MobileRgbLightingPresetDto) {
        postOnOwner {
            if (core.applyState(preset.requested)) { pendingScope = "state"; pendingState = preset.requested; saveRequested(preset.requested); core.flushWrites(activeGatt != null); execute(core.drainActions()); publish() }
            else publish(error = "Scene command was not accepted")
        }
    }
    fun setRestoreEnabled(enabled: Boolean) {
        postOnOwner { store.activeRecord()?.let { it.setRestoreEnabled(enabled); persist(); publish() } }
    }
    fun setAlias(alias: String?) {
        postOnOwner {
            val selected = store.activeRecord() ?: return@postOnOwner
            try { selected.setAlias(alias?.trim()?.takeIf { it.isNotEmpty() }); persist(); publish() }
            catch (error: Exception) { publish(error = error.message ?: "Accessory name could not be saved") }
        }
    }
    fun setAssociatedVehicle(identifier: String?) {
        postOnOwner {
            val selected = store.activeRecord() ?: return@postOnOwner
            try { selected.setVehicleIdentifier(identifier); persist(); publish() }
            catch (error: Exception) { publish(error = error.message ?: "Vehicle association could not be saved") }
        }
    }
    fun forgetAccessory() {
        postOnOwner {
            stopOnOwner()
            applyReceipt(store.forgetSelected())
            publish()
        }
    }

    private fun mutate(failure: String, block: () -> Boolean) {
        postOnOwner {
            if (!block()) { publish(error = failure); return@postOnOwner }
            core.flushWrites(activeGatt != null); execute(core.drainActions()); publish()
        }
    }

    private fun currentRequested() = store.activeRecord()?.requestedState() ?: MobileMelkLightingRestoreStateDto(false, 255u, 0u, 0u, 100u, null)
    private fun ensureRecord(identifier: String) {
        val ensured = store.ensureRecord(identifier, MobileRgbLightingIdentifierPolicy.PLATFORM_SCOPED)
        ensured.errorMessage?.let { Log.w(TAG, "Could not save verified accessory identity: $it") }
        val selected = store.activeRecord() ?: run {
            applyReceipt(ensured.storage)
            return
        }
        runCatching { selected.setConnection(MobileRgbLightingConnectionStateDto.READY) }
        if (!restoreAttempted && selected.restoreEnabled() && store.isSelectedCompatibleWithCurrentProfile()) {
            val candidate = runCatching { store.selectedRestoreCandidate() }.getOrNull()
            if (candidate != null && candidate.platformIdentifier == identifier && core.applyState(candidate.requestedState)) {
                pendingScope = "state"; pendingState = candidate.requestedState; restoreAttempted = true
                selected.setRequestedState(candidate.requestedState); selected.setConfirmation(MobileRgbLightingConfirmationStateDto.UNKNOWN)
                core.flushWrites(activeGatt != null)
            }
        }
        persist()
    }
    private fun confirmPending() {
        val selected = store.activeRecord() ?: return
        val state = pendingState ?: return
        when (pendingScope) {
            "power" -> selected.confirmPartialState(state, MobileRgbLightingPartialStateDto.POWER)
            "color" -> selected.confirmPartialState(state, MobileRgbLightingPartialStateDto.COLOR)
            "brightness" -> selected.confirmPartialState(state, MobileRgbLightingPartialStateDto.BRIGHTNESS)
            "speed" -> selected.confirmPartialState(state, MobileRgbLightingPartialStateDto.EFFECT_SPEED)
            "state" -> selected.setConfirmedState(state)
            else -> return
        }
        selected.setConfirmation(MobileRgbLightingConfirmationStateDto.CONFIRMED)
        pendingState = null; pendingScope = null; persist()
    }
    private fun markUnconfirmed() {
        val selected = store.activeRecord()
        if (pendingState != null && selected != null) {
            selected.setConfirmation(MobileRgbLightingConfirmationStateDto.UNCONFIRMED)
            pendingState = null; pendingScope = null; persist()
        }
    }
    private fun saveRequested(state: MobileMelkLightingRestoreStateDto) {
        val selected = store.activeRecord() ?: return
        try { selected.setRequestedState(state); selected.setConfirmation(MobileRgbLightingConfirmationStateDto.UNKNOWN); persist() }
        catch (error: Exception) { Log.w(TAG, "Unable to persist requested light state", error) }
    }
    private fun applyReceipt(receipt: MobileRgbLightingStorageReceipt): Boolean {
        val bytes = receipt.storeBytesToWrite ?: return true
        if (databaseProvider == null) return true
        return try {
            val database = checkNotNull(resolveDatabaseOnOwner())
            database.saveRgbLightingAccessoryStoreBytes(bytes)
            true
        } catch (error: Exception) {
            Log.w(TAG, "Unable to persist lighting accessory store to SQLite", error)
            false
        }
    }
    private fun persist() {
        try {
            applyReceipt(
                MobileRgbLightingStorageReceipt(
                    storeBytesToWrite = store.encode(),
                    removeLegacyRecordKeys = false,
                    removeLegacyRestoreKeys = false,
                )
            )
        } catch (error: Exception) {
            Log.w(TAG, "Unable to persist lighting accessory store", error)
        }
    }

    private fun makePresentation(error: String? = null, permissionMissing: Boolean = !hasPermissions()): LightingPresentation {
        val active = store.activeRecord()
        return LightingPresentation(
            core.snapshot(), candidates.values.map { it.second }.sortedByDescending { it.rssi }, active?.platformIdentifier(),
            active?.alias(), active?.vehicleIdentifier(), active?.restoreEnabled() ?: false, active?.requestedState(), active?.confirmedState(),
            active?.presets() ?: emptyList(), error, permissionMissing, store.selectedVehicle(),
        )
    }
    private fun publish(error: String? = null, permissionMissing: Boolean = !hasPermissions()) {
        presentation = makePresentation(error, permissionMissing)
        val value = presentation
        main.post { listener?.invoke(value); observers.forEach { it(value) } }
    }
    private fun hasPermissions() = context.checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) == PackageManager.PERMISSION_GRANTED &&
        context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED
    private fun safeDeviceName(device: BluetoothDevice?): String? {
        if (device == null || !hasPermissions()) return null
        return try {
            device.name
        } catch (_: SecurityException) {
            null
        }
    }
    private fun adapterEnabled() = hasPermissions() && runCatching { manager.adapter?.isEnabled == true }.getOrDefault(false)

    private fun handle(event: MobileMelkLightingSessionEventDto) {
        try {
            core.handle(event)
            core.drainCandidates().forEach { candidate ->
                val device = candidates[candidate.platformIdentifier]?.first ?: resolveDevice(candidate.platformIdentifier)
                if (device != null) candidates[candidate.platformIdentifier] = device to candidate
            }
            core.drainCandidateRemovals().forEach(candidates::remove)
            val snapshot = core.snapshot()
            if (snapshot.state == MobileMelkLightingSessionStateDto.Ready) snapshot.platformIdentifier?.let(::ensureRecord)
            if (snapshot.state == MobileMelkLightingSessionStateDto.Disconnected || snapshot.state is MobileMelkLightingSessionStateDto.Failed || snapshot.state is MobileMelkLightingSessionStateDto.Retrying) {
                restoreAttempted = false
                when (mobileMelkCommandStatus(snapshot.commandStatus)) {
                    MobileMelkLightingCommandStatusDto.UNCONFIRMED -> markUnconfirmed()
                    MobileMelkLightingCommandStatusDto.IDLE,
                    MobileMelkLightingCommandStatusDto.REQUESTED,
                    MobileMelkLightingCommandStatusDto.CONFIRMED,
                    -> Unit
                }
                store.activeRecord()?.setConnection(MobileRgbLightingConnectionStateDto.DISCONNECTED)
            }
            if (event is MobileMelkLightingSessionEventDto.Notification) {
                core.drainNotifications().forEach { bytes -> Log.d(TAG, "FFF4 notification received (${bytes.size} bytes)") }
                when (mobileMelkCommandStatus(core.snapshot().commandStatus)) {
                    MobileMelkLightingCommandStatusDto.CONFIRMED -> confirmPending()
                    MobileMelkLightingCommandStatusDto.UNCONFIRMED -> markUnconfirmed()
                    MobileMelkLightingCommandStatusDto.IDLE,
                    MobileMelkLightingCommandStatusDto.REQUESTED,
                    -> Unit
                }
            }
            execute(core.drainActions()); publish()
        } catch (error: Exception) { fail("Rust lighting session rejected an event", error) }
    }
    private fun execute(actions: List<MobileMelkLightingSessionActionDto>) {
        for (action in actions) try {
            when (action) {
                MobileMelkLightingSessionActionDto.RestartTransport -> {
                    stopScan(); closeGatt(); candidates.clear()
                    timers.values.forEach(owner::removeCallbacks); timers.clear()
                }
                MobileMelkLightingSessionActionDto.Scan -> startScan()
                MobileMelkLightingSessionActionDto.StopScan -> stopScan()
                is MobileMelkLightingSessionActionDto.RestorePeripheral -> restore(action.platformIdentifier)
                is MobileMelkLightingSessionActionDto.Connect -> connect(action.platformIdentifier)
                is MobileMelkLightingSessionActionDto.CancelConnect -> if (activeId == action.platformIdentifier) closeGatt()
                is MobileMelkLightingSessionActionDto.DiscoverServices -> if (activeId == action.platformIdentifier && activeGatt?.discoverServices() != true) {
                    handle(MobileMelkLightingSessionEventDto.ServicesDiscovered(emptyList(), "Android refused service discovery"))
                }
                is MobileMelkLightingSessionActionDto.DiscoverCharacteristics -> if (activeId == action.platformIdentifier) {
                    val service = activeGatt?.getService(action.service.asUuid())
                    if (service == null) handle(MobileMelkLightingSessionEventDto.CharacteristicsDiscovered(null, action.service, emptyList(), "Verified service is unavailable"))
                    else {
                        val evidence = service.characteristics.map { characteristic ->
                            MobileMelkLightingCharacteristicEvidenceDto(characteristic.uuid.toDto(),
                                characteristic.properties and BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE != 0,
                                characteristic.properties and (BluetoothGattCharacteristic.PROPERTY_NOTIFY or BluetoothGattCharacteristic.PROPERTY_INDICATE) != 0)
                        }
                        handle(MobileMelkLightingSessionEventDto.CharacteristicsDiscovered(safeDeviceName(activeGatt?.device), action.service, evidence, null))
                    }
                }
                is MobileMelkLightingSessionActionDto.Subscribe -> subscribe(action.platformIdentifier, action.characteristic)
                is MobileMelkLightingSessionActionDto.Write -> write(action.platformIdentifier, action.write)
                is MobileMelkLightingSessionActionDto.ArmTimer -> arm(
                    action.timer,
                    action.delayMilliseconds.coerceAtMost(Long.MAX_VALUE.toULong()).toLong(),
                )
            }
        } catch (error: Exception) { fail("Bluetooth lighting operation failed", error) }
    }

    private fun startScan() {
        if (!adapterEnabled()) { handle(MobileMelkLightingSessionEventDto.BluetoothState(false, 0)); return }
        stopScan()
        val callback = object : ScanCallback() {
            override fun onScanResult(type: Int, result: ScanResult) = accept(result)
            override fun onBatchScanResults(results: MutableList<ScanResult>) = results.forEach(::accept)
            private fun accept(result: ScanResult) {
                val dev = result.device; val id = dev.address; val name = result.scanRecord?.deviceName ?: safeDeviceName(dev)
                postOnOwner {
                    if (scanCallback !== this || !hasPermissions()) return@postOnOwner
                    candidates[id] = dev to MobileMelkLightingSessionCandidateDto(id, name, result.rssi)
                    handle(MobileMelkLightingSessionEventDto.Discovered(name, id, result.rssi))
                }
            }
            override fun onScanFailed(errorCode: Int) { postOnOwner { if (scanCallback === this) fail("Bluetooth scan failed: $errorCode") } }
        }
        scanCallback = callback
        try { manager.adapter?.bluetoothLeScanner?.startScan(null, ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).setReportDelay(300).build(), callback) }
        catch (error: Exception) { fail("Bluetooth scan is unavailable", error) }
    }
    private fun stopScan() { val current = scanCallback; scanCallback = null; if (current != null) runCatching { manager.adapter?.bluetoothLeScanner?.stopScan(current) } }
    private fun restore(identifier: String) {
        if (!hasPermissions()) { handle(MobileMelkLightingSessionEventDto.RestoreUnavailable); return }
        val device = resolveDevice(identifier)
        if (device == null) { handle(MobileMelkLightingSessionEventDto.RestoreUnavailable); return }
        val deviceName = safeDeviceName(device)
        candidates[identifier] = device to MobileMelkLightingSessionCandidateDto(identifier, deviceName, Int.MIN_VALUE)
        handle(MobileMelkLightingSessionEventDto.Restored(deviceName, identifier, false, false))
    }
    private fun connect(identifier: String) {
        if (!hasPermissions()) { handle(MobileMelkLightingSessionEventDto.ConnectFailed("Bluetooth permission is unavailable")); return }
        val device = candidates[identifier]?.first ?: resolveDevice(identifier)
        if (device == null) { handle(MobileMelkLightingSessionEventDto.ConnectFailed("Lighting accessory is unavailable")); return }
        closeGatt(); activeId = identifier
        val callback = callbackFor(identifier)
        activeGatt = device.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE)
        if (activeGatt == null) handle(MobileMelkLightingSessionEventDto.ConnectFailed("Android refused the connection"))
    }

    private fun callbackFor(identifier: String) = object : BluetoothGattCallback() {
        private fun valid(gatt: BluetoothGatt) = activeGatt === gatt && activeId == identifier
        private fun deliver(gatt: BluetoothGatt, event: MobileMelkLightingSessionEventDto) {
            postOnOwner { if (valid(gatt)) handle(event) }
        }
        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
            if (status != BluetoothGatt.GATT_SUCCESS || newState == BluetoothProfile.STATE_DISCONNECTED) {
                postOnOwner {
                    if (valid(gatt)) {
                        val connecting = core.snapshot().state == MobileMelkLightingSessionStateDto.Connecting
                        activeGatt = null; activeId = null; runCatching { gatt.close() }
                        handle(if (connecting) MobileMelkLightingSessionEventDto.ConnectFailed("Bluetooth link disconnected: $status")
                            else MobileMelkLightingSessionEventDto.Disconnected("Bluetooth link disconnected: $status", adapterEnabled()))
                    }
                }
            } else if (newState == BluetoothProfile.STATE_CONNECTED) deliver(gatt,
                MobileMelkLightingSessionEventDto.Connected(safeDeviceName(gatt.device), identifier))
        }
        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
            val services = if (status == BluetoothGatt.GATT_SUCCESS) gatt.services.map { it.uuid.toDto() } else emptyList()
            deliver(gatt, MobileMelkLightingSessionEventDto.ServicesDiscovered(services, if (status == BluetoothGatt.GATT_SUCCESS) null else "GATT service discovery failed: $status"))
        }
        override fun onCharacteristicRead(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, value: ByteArray, status: Int) {
            if (status == BluetoothGatt.GATT_SUCCESS) deliver(gatt, MobileMelkLightingSessionEventDto.Notification(characteristic.uuid.toDto(), value.copyOf()))
        }
        override fun onCharacteristicChanged(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, value: ByteArray) {
            deliver(gatt, MobileMelkLightingSessionEventDto.Notification(characteristic.uuid.toDto(), value.copyOf()))
        }
        override fun onDescriptorWrite(gatt: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) {
            val c = descriptor.characteristic
            deliver(gatt, MobileMelkLightingSessionEventDto.NotificationState(c.uuid.toDto(), status == BluetoothGatt.GATT_SUCCESS, true, if (status == BluetoothGatt.GATT_SUCCESS) null else "Notification subscription failed: $status"))
        }
        override fun onCharacteristicWrite(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
            deliver(gatt, if (status == BluetoothGatt.GATT_SUCCESS) MobileMelkLightingSessionEventDto.WriteReady(true)
                else MobileMelkLightingSessionEventDto.Disconnected("Lighting write failed: $status", adapterEnabled()))
        }
    }

    private fun subscribe(identifier: String, uuid: MobileBluetoothUuid) {
        if (activeId != identifier) return
        val characteristic = activeGatt?.services?.flatMap { it.characteristics }?.singleOrNull { it.uuid == uuid.asUuid() }
        val gatt = activeGatt
        if (characteristic == null || gatt == null) {
            handle(MobileMelkLightingSessionEventDto.NotificationState(uuid, false, false, "Verified notification channel is unavailable")); return
        }
        if (!gatt.setCharacteristicNotification(characteristic, true)) {
            handle(MobileMelkLightingSessionEventDto.NotificationState(uuid, false, false, "Android refused notification subscription")); return
        }
        val descriptor = characteristic.getDescriptor(UUID.fromString("00002902-0000-1000-8000-00805f9b34fb"))
        val enabled = if (characteristic.properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0)
            BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE else BluetoothGattDescriptor.ENABLE_INDICATION_VALUE
        if (descriptor == null || gatt.writeDescriptor(descriptor, enabled) != BluetoothStatusCodes.SUCCESS)
            handle(MobileMelkLightingSessionEventDto.NotificationState(uuid, false, false, "Android refused notification descriptor"))
    }
    private fun write(identifier: String, write: MobileMelkLightingWriteDto) {
        if (activeId != identifier) return
        val characteristic = activeGatt?.services?.flatMap { it.characteristics }?.singleOrNull { it.uuid == write.characteristic.asUuid() }
        val gatt = activeGatt
        if (characteristic == null || gatt == null || write.mode != MobileMelkLightingWriteModeDto.WITHOUT_RESPONSE ||
            characteristic.properties and BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE == 0) {
            fail("Rust-requested lighting write is unavailable or unsupported"); return
        }
        if (gatt.writeCharacteristic(characteristic, write.payload, BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE) != BluetoothStatusCodes.SUCCESS)
            fail("Android refused a Rust-planned lighting write")
    }

    private fun arm(timer: MobileMelkLightingTimerDto, delay: Long) {
        timers.remove(timer)?.let(owner::removeCallbacks)
        val task = Runnable {
            if (closed.get()) return@Runnable
            handle(MobileMelkLightingSessionEventDto.TimerFired(timer, activeGatt != null))
        }
        timers[timer] = task
        owner.postDelayed(task, delay.coerceAtLeast(1))
    }
    private fun closeGatt() { val gatt = activeGatt; activeGatt = null; activeId = null; if (gatt != null) { runCatching { gatt.disconnect() }; runCatching { gatt.close() } } }

    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        val cleanupOnOwner = Runnable {
            try {
                stopOnOwner()
            } catch (error: Exception) {
                Log.w(TAG, "Lighting stop failed during close", error)
            } finally {
                releaseOwnerResources()
            }
        }
        if (Looper.myLooper() == thread.looper) {
            cleanupOnOwner.run()
            return
        }
        if (!owner.post(cleanupOnOwner)) {
            releaseOwnerResources()
        }
    }

    private fun releaseOwnerResources() {
        try {
            context.applicationContext.unregisterReceiver(adapterReceiver)
        } catch (error: IllegalArgumentException) {
            Log.w(TAG, "Lighting adapter receiver was already unregistered", error)
        } finally {
            try {
                core.close()
            } catch (error: Exception) {
                Log.w(TAG, "Lighting core close failed", error)
            } finally {
                thread.quitSafely()
            }
        }
    }
    private fun resolveDevice(identifier: String): BluetoothDevice? {
        return runCatching { manager.adapter?.getRemoteDevice(identifier) }.getOrNull()
    }
    private fun fail(message: String, error: Exception? = null) {
        Log.w(TAG, message, error)
        val hadConnection = core.snapshot().platformIdentifier != null
        closeGatt(); stopScan()
        if (hadConnection) {
            core.handle(MobileMelkLightingSessionEventDto.Disconnected(message, adapterEnabled()))
            execute(core.drainActions())
        }
        publish(error = error?.message?.takeIf { it.isNotBlank() } ?: message)
    }

    companion object {
        private const val TAG = "CutoutLighting"
        private const val SCHEDULE_TIMEOUT_SECONDS = 5L
        private const val LEGACY_PREFERENCES_NAME = "lighting.accessories"
        private const val LEGACY_STORE_KEY = "store"
    }
}

private fun UUID.toDto() = MobileBluetoothUuid(mostSignificantBits.toULong(), leastSignificantBits.toULong())
private fun MobileBluetoothUuid.asUuid() = UUID(mostSignificantBits.toLong(), leastSignificantBits.toLong())
