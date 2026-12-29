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
import android.content.pm.PackageManager
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.util.UUID
import java.security.SecureRandom
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.DeviceConnectionIntentDto
import uniffi.cutout_mobile_ffi.DiscoveryCandidate
import uniffi.cutout_mobile_ffi.MobileApplicationQueryWriteDto
import uniffi.cutout_mobile_ffi.MobileBatteryDraftDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorObserver
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorProjectionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorPreferencesDto
import uniffi.cutout_mobile_ffi.MobileBatterySetupDto
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileCaptureOriginDto
import uniffi.cutout_mobile_ffi.MobileCaptureTransportOwnershipDto
import uniffi.cutout_mobile_ffi.MobileCaptureTransportReleaseDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimateStateDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionRetryDecisionDto
import uniffi.cutout_mobile_ffi.MobileConnectionRetryDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDetectionActionDto
import uniffi.cutout_mobile_ffi.MobileDetectionEventDto
import uniffi.cutout_mobile_ffi.MobileLinkEventDto
import uniffi.cutout_mobile_ffi.MobileLinkStageDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionIdDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileGattFingerprintDto
import uniffi.cutout_mobile_ffi.MobileGattRoleDto
import uniffi.cutout_mobile_ffi.MobileIdentificationProbeOutcomeDto
import uniffi.cutout_mobile_ffi.MobileIdentificationProbeWriteModeDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobilePevcapWriteDispositionDto
import uniffi.cutout_mobile_ffi.MobilePhoneControlException
import uniffi.cutout_mobile_ffi.MobilePhoneDriveSnapshotDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveWriteDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileSessionOutputDto
import uniffi.cutout_mobile_ffi.MobileSessionOutputKindDto
import uniffi.cutout_mobile_ffi.MobileSettingIdDto
import uniffi.cutout_mobile_ffi.MobileSettingValueDto
import uniffi.cutout_mobile_ffi.MobileSettingsDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileTransportWriteLimitDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainDraft
import uniffi.cutout_mobile_ffi.MobileVescMotorConfigurationDto
import uniffi.cutout_mobile_ffi.MobileWriteModeDto
import uniffi.cutout_mobile_ffi.vescIdentificationRequests
import uniffi.cutout_mobile_ffi.mobileDiscoveryReadPermitted
import uniffi.cutout_mobile_ffi.mobileDiscoverySubscriptionChannels
import uniffi.cutout_mobile_ffi.mobilePreferredSubscriptionService
import uniffi.cutout_mobile_ffi.mobileSubscriptionRequiresNotify
import uniffi.cutout_mobile_ffi.protocolDetectionResponseTimeoutMs

data class NearbyPev(val id: String, val name: String, val rssi: Int, val suggested: Boolean,
    val candidate: DiscoveryCandidate? = null, val advertisedName: String? = null,
    val advertisedServices: List<ByteArray> = emptyList())
enum class NativePhase { IDLE, CONNECTING, DISCOVERING, IDENTIFYING }
data class BlePresentation(
    val scanning: Boolean = false,
    val devices: List<NearbyPev> = emptyList(),
    val phase: NativePhase = NativePhase.IDLE,
    val session: MobileDeviceSessionSnapshotDto? = null,
    val telemetry: MobileTelemetrySnapshotDto? = null,
    val vescMotorConfiguration: MobileVescMotorConfigurationDto? = null,
    val batterySetup: MobileBatterySetupDto? = null,
    val batteryEstimatorPreferences: MobileBatteryEstimatorPreferencesDto? = null,
    val settings: MobileSettingsDto? = null,
    val bms: MobileBmsSnapshotDto? = null,
    val problem: Boolean = false,
    val selectedVehicleIdentifier: String? = null,
    val notificationCount: ULong = 0UL,
    val chargeEstimate: MobileChargeEstimateStateDto? = null,
    val phoneDrive: MobilePhoneDriveSnapshotDto? = null,
    val sessionBacked: Boolean = false,
)

/** Application-owned Android effects. Every Rust call and GATT operation uses one owner. */
class AndroidBleClient(
    private val context: Context,
    private val onSessionObservation: (BlePresentation, CutoutSessionStateHandle) -> Unit = { _, _ -> },
) {
    private val ownerThread = HandlerThread("CutoutBluetooth").apply {
        isDaemon = true
        start()
    }
    private val owner = Handler(ownerThread.looper)
    private val chargeEstimatesOwner = lazy(LazyThreadSafetyMode.NONE) { ChargeEstimateRuntime() }
    private val chargeEstimates by chargeEstimatesOwner
    private val main = Handler(Looper.getMainLooper())
    private val manager = context.getSystemService(BluetoothManager::class.java)
    private val preferences by lazy { context.getSharedPreferences("cutout.presentation", Context.MODE_PRIVATE) }
    val autoConnectEnabled: Boolean get() = preferences.getBoolean("auto_connect_enabled", true)
    private val stateOwner = lazy {
        (context.applicationContext as CutoutApplication).sessionStateForNativeOwner().also {
            it.configureLink(autoConnectEnabled, true)
            it.applyLinkEvent(MobileLinkEventDto.RestorationFinished)
        }
    }

    fun setAutoConnect(enabled: Boolean) {
        preferences.edit().putBoolean("auto_connect_enabled", enabled).apply()
        postOnOwner {
            state.setLinkAutoConnect(enabled)
            if (enabled) {
                state.applyLinkEvent(MobileLinkEventDto.RestorationFinished)
                tryRestoreSelectedDeviceOnOwner()
            }
        }
    }

    fun browseNearby() = postOnOwner {
        state.applyLinkEvent(MobileLinkEventDto.RestorationStarted)
    }
    private data class BatteryEstimatorObservation(
        val token: MobileConnectionAttemptTokenDto,
        val callback: (MobileBatteryEstimatorProjectionSnapshotDto) -> Unit,
        val active: AtomicBoolean = AtomicBoolean(true),
        @Volatile var observer: MobileBatteryEstimatorObserver? = null,
        @Volatile var job: Job? = null,
    )
    private val batteryEstimatorObserverScope = CoroutineScope(
        SupervisorJob() + Dispatchers.IO.limitedParallelism(1),
    )
    private val batteryEstimatorObservationIds = AtomicLong()
    private val batteryEstimatorObservations = mutableMapOf<Long, BatteryEstimatorObservation>()
    private val state by stateOwner
    private val diagnosticsOwner = lazy {
        AndroidDiagnosticCaptureClient(
            context = context,
            state = { state },
            database = { (context.applicationContext as CutoutApplication).rides.databaseForNativeOwner() },
            postOwner = ::postOnOwner,
            onFinishManual = { disposition ->
                when (disposition) {
                    is MobileCaptureTransportReleaseDto.ReleaseOwnedTransport -> {
                        val token = disposition.connectionAttempt
                        val active = connection?.takeIf {
                            it.token == token && state.connectionAttemptSnapshot().token == token
                        }
                        if (active == null) false
                        else {
                            active.finishTransport(failed = false)
                            true
                        }
                    }
                    MobileCaptureTransportReleaseDto.Rejected,
                    MobileCaptureTransportReleaseDto.WriterOnly -> false
                }
            },
        )
    }
    val diagnostics by diagnosticsOwner
    // Saved editor drafts belong to this native owner, not merely a reusable attempt number.
    val settingsDraftOwnerId: String = UUID.randomUUID().toString()
    private val found = linkedMapOf<String, Pair<BluetoothDevice, NearbyPev>>()
    private var connection: Connection? = null
    // Post-drain transport handoff target while an existing GATT connection drains.
    private var pendingConnectId: String? = null
    private var cancelRetryTimer: (() -> Unit)? = null
    private var selectionLoaded = false
    private var selectionLoadInFlight = false
    private var selectionRevision = 0L
    private var batteryEstimatorPreferenceRevision = 0L
    private var scanCallback: ScanCallback? = null
    private var stopScanTimer: (() -> Unit)? = null
    // Callback counters are per-scan and atomic; forwarding/candidate counts belong to the owner.
    private var scanCallbackCount = AtomicInteger()
    private var scanResultCount = AtomicInteger()
    private var scanForwardedCount = 0
    private var scanCandidateCount = 0
    private var publishTimer: (() -> Unit)? = null
    private var view = BlePresentation()
    private val listenerGeneration = AtomicLong()
    private var publishedListenerGeneration = 0L
    @Volatile private var listener: ((BlePresentation) -> Unit)? = null
    private val additionalObservers = CopyOnWriteArrayList<(BlePresentation) -> Unit>()
    @Volatile var latestPresentation: BlePresentation = view
        private set
    @Volatile private var closed = false
    private var closing = false
    private var closeCompleted = false
    private val closeWaiters = mutableListOf<() -> Unit>()
    private val pendingCallbacks = AtomicInteger()
    private val timers = NativeTimer { delay, action ->
        val runnable = Runnable {
            if (!closing && !closed) action()
        }
        owner.postDelayed(runnable, delay.coerceAtLeast(1))
        val cancel: () -> Unit = { owner.removeCallbacks(runnable) }
        cancel
    }

    private fun postOnOwner(action: () -> Unit): Boolean {
        if (closed) return false
        return owner.post {
            if (closed) return@post
            try { action() } catch (error: Exception) {
                Log.w("CutoutBle", "Bluetooth operation could not complete", error)
                val active = connection
                if (active != null) active.finishTransport(failed = true)
                else view = view.copy(scanning = false, phase = NativePhase.IDLE, session = null,
                    telemetry = null, vescMotorConfiguration = null, batterySetup = null,
                    batteryEstimatorPreferences = null,
                    settings = null, bms = null, problem = true)
                stopScanOnOwner()
                publish()
            }
        }
    }

    fun hasPermissions(): Boolean = arrayOf(Manifest.permission.BLUETOOTH_SCAN,
        Manifest.permission.BLUETOOTH_CONNECT).all {
        context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED
    }

    fun isEnabled(): Boolean = hasPermissions() && try { manager.adapter?.isEnabled == true }
        catch (_: SecurityException) { false }

    fun observe(callback: ((BlePresentation) -> Unit)?) {
        val generation = listenerGeneration.incrementAndGet()
        listener = callback
        postOnOwner {
            if (closing) return@postOnOwner
            if (callback == null || generation != publishedListenerGeneration) {
                publishTimer?.invoke()
                publishTimer = null
            }
            if (!hasPermissions()) connection?.fail("Bluetooth permission was revoked")
            else if (callback != null) {
                val link = state.linkView()
                val retry = link.retry
                if (retry != null && link.stage == MobileLinkStageDto.RETRYING && isEnabled()) {
                    armRetryTimer(retry)
                } else {
                    loadSavedSelectionOnOwner()
                    tryRestoreSelectedDeviceOnOwner()
                }
            }
            if (callback != null) publish()
        }
    }

    fun addObserver(callback: (BlePresentation) -> Unit): AutoCloseable {
        additionalObservers += callback
        main.post { if (callback in additionalObservers) callback(latestPresentation) }
        return AutoCloseable { additionalObservers -= callback }
    }

    /** Observes Rust's battery-estimator projection while a verified session token is current. */
    fun observeBatteryEstimatorProjection(
        token: MobileConnectionAttemptTokenDto,
        callback: (MobileBatteryEstimatorProjectionSnapshotDto) -> Unit,
    ): AutoCloseable {
        val id = batteryEstimatorObservationIds.incrementAndGet()
        val observation = BatteryEstimatorObservation(token, callback)
        val accepted = postOnOwner {
            if (!observation.active.get() || !state.connectionAttemptIsCurrent(token)) {
                observation.active.set(false)
                return@postOnOwner
            }
            val observer = state.createBatteryEstimatorObserver()
            observation.observer = observer
            batteryEstimatorObservations[id] = observation
            observation.job = batteryEstimatorObserverScope.launch {
                var cursor: MobileBatteryEstimatorProjectionSnapshotDto? = null
                try {
                    while (isActive && observation.active.get()) {
                        val snapshot = observer.next(
                            afterGeneration = cursor?.generation,
                            afterSummaryRevision = cursor?.summaryRevision,
                            afterDetailsRevision = cursor?.detailsRevision,
                            nowMs = now(),
                        ) ?: break
                        if (!observation.active.get() ||
                            !state.connectionAttemptIsCurrent(token) ||
                            snapshot.generation != token.generation
                        ) {
                            break
                        }
                        cursor = snapshot
                        main.post {
                            if (observation.active.get()) callback(snapshot)
                        }
                    }
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    if (observation.active.get()) {
                        Log.w("CutoutBle", "Battery estimator observation ended", error)
                    }
                } finally {
                    observer.cancel()
                    observation.active.set(false)
                    owner.post { batteryEstimatorObservations.remove(id) }
                }
            }
        }
        if (!accepted) observation.active.set(false)
        return AutoCloseable {
            if (observation.active.compareAndSet(true, false)) {
                observation.observer?.cancel()
                postOnOwner {
                    batteryEstimatorObservations.remove(id)?.let {
                        it.observer?.cancel()
                        it.job?.cancel()
                    }
                }
            }
        }
    }

    private fun cancelBatteryEstimatorObservationsOnOwner(token: MobileConnectionAttemptTokenDto? = null) {
        val cancelled = batteryEstimatorObservations.filterValues { token == null || it.token == token }
        cancelled.forEach { (id, observation) ->
            observation.active.set(false)
            observation.observer?.cancel()
            observation.job?.cancel()
            batteryEstimatorObservations.remove(id)
        }
    }

    fun diagnosticRecordingEnabled(completed: (Result<Boolean>) -> Unit) = postOnOwner {
        val result = runCatching { state.automaticDiagnosticRecordingEnabled() }
        main.post { completed(result) }
    }

    fun setDiagnosticRecordingEnabled(enabled: Boolean, completed: (Result<Unit>) -> Unit) = postOnOwner {
        val result = runCatching { state.setAutomaticDiagnosticRecordingEnabled(enabled) }
        result.getOrNull()?.let(diagnostics::finishWithdrawn)
        main.post { completed(result.map { Unit }) }
    }

    fun scan() = postOnOwner {
        if (closing) return@postOnOwner
        if (!hasPermissions()) {
            Log.i("CutoutBle", "scan request blocked: Bluetooth permission unavailable")
            view = view.copy(problem = true); publish(); return@postOnOwner
        }
        if (!isEnabled()) {
            Log.i("CutoutBle", "scan request blocked: Bluetooth adapter unavailable")
            view = view.copy(problem = true); publish(); return@postOnOwner
        }
        if (tryRestoreSelectedDeviceOnOwner()) {
            Log.i("CutoutBle", "scan bypassed: restoring saved device")
            publish(); return@postOnOwner
        }
        stopScanOnOwner()
        val callbackCount = AtomicInteger()
        val resultCount = AtomicInteger()
        scanCallbackCount = callbackCount
        scanResultCount = resultCount
        scanForwardedCount = 0
        scanCandidateCount = 0
        found.clear()
        val callback = object : ScanCallback() {
            override fun onScanResult(type: Int, result: ScanResult) = accept(listOf(result))
            override fun onBatchScanResults(results: MutableList<ScanResult>) = accept(results.toList())
            private fun accept(results: List<ScanResult>) {
                // Count delivery before queueing; a later stop may reject owner work.
                callbackCount.incrementAndGet()
                resultCount.addAndGet(results.size)
                // ScanResult payloads are native observations. Do not retain mutable callback buffers.
                val observations = results.map(::androidBleScanObservation)
                postOnOwner {
                    if (scanCallback !== this) return@postOnOwner
                    if (!hasPermissions()) return@postOnOwner
                    var forwardedNow = 0
                    observations.forEach { observation ->
                        val id = observation.platformIdentifier
                        state.observeDiscovery(observation.toRustObservation())
                        found[id] = observation.device to observation.toNearbyPev(
                            context.getString(R.string.device_fallback),
                        )
                        forwardedNow++
                    }
                    scanForwardedCount += forwardedNow
                    // Rust owns candidate admission and ordering; signal changes do not
                    // independently reorder the native rows or promote Bluetooth noise.
                    val candidates = state.discoverySnapshot().pickerCandidates.mapNotNull { candidate ->
                        found[candidate.platformIdentifier]?.second?.copy(name = candidate.displayName,
                            suggested = candidate.isPickerCandidate, candidate = candidate)
                    }
                    scanCandidateCount = candidates.size
                    view = view.copy(devices = candidates)
                    publish()
                }
            }
            override fun onScanFailed(code: Int) { postOnOwner {
                if (scanCallback === this) {
                    stopScanOnOwner(outcome = "failed code=$code")
                    view = view.copy(problem = true)
                    publish()
                }
            } }
        }
        try {
            val scanner = manager.adapter?.bluetoothLeScanner ?: error("No Bluetooth scanner")
            scanCallback = callback
            scanner.startScan(null, ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
                .setReportDelay(500).build(), callback)
            view = view.copy(scanning = true, devices = emptyList(), problem = false)
            Log.i("CutoutBle", "scan started")
            stopScanTimer = timers.after(20_000) { stopScanOnOwner(outcome = "timed out"); publish() }
        } catch (error: Exception) {
            stopScanOnOwner(outcome = "start failed (${error.javaClass.simpleName})")
            view = view.copy(problem = true)
            Log.w("CutoutBle", "scan unavailable (${error.javaClass.simpleName})")
        }
        publish()
    }

    fun stopScan() = postOnOwner { stopScanOnOwner(); publish() }

    fun connect(id: String) = postOnOwner {
        if (closing) return@postOnOwner
        val canResolveSavedAddress = found[id] != null || BluetoothAdapter.checkBluetoothAddress(id)
        if (!canResolveSavedAddress) {
            view = if (connection == null) view.copy(phase = NativePhase.IDLE, problem = true)
                else view.copy(problem = true)
            publish()
            return@postOnOwner
        }
        val previousRetry = state.linkView().retry
        if (!selectTarget(id)) return@postOnOwner
        cancelPendingRetryOnOwner(previousRetry)
        state.setSavedLink(id)
        selectionRevision += 1
        val revision = selectionRevision
        (context.applicationContext as CutoutApplication).rides.withDatabase({ database ->
            database.saveSelectedDevice(id, System.currentTimeMillis().coerceAtLeast(0L).toULong())
        }) { result ->
            owner.post {
                if (closed) return@post
                if (revision == selectionRevision && result.isFailure) {
                    Log.w("CutoutBle", "Saved Bluetooth selection could not be persisted", result.exceptionOrNull())
                    view = view.copy(problem = true)
                    publish()
                }
            }
        }
        val existing = connection
        if (existing == null) {
            pendingConnectId = null
            startTargetConnection(id, DeviceConnectionIntentDto.USE)
        } else {
            pendingConnectId = id
            existing.finishTransport(failed = false)
        }
    }

    private fun selectTarget(id: String): Boolean =
        state.applyLinkEvent(MobileLinkEventDto.Select(id)).accepted

    private fun resolveBluetoothDevice(id: String): BluetoothDevice? = found[id]?.first ?: run {
        if (!BluetoothAdapter.checkBluetoothAddress(id)) return null
        runCatching { manager.adapter?.getRemoteDevice(id) }.getOrNull()
    }

    private fun connectPendingOnOwner(intent: DeviceConnectionIntentDto = DeviceConnectionIntentDto.USE) {
        if (closing) return
        val id = pendingConnectId ?: return
        pendingConnectId = null
        startTargetConnection(id, intent)
    }

    private fun startTargetConnection(id: String, intent: DeviceConnectionIntentDto) {
        if (closing) return
        val selected = found[id]
        val device = resolveBluetoothDevice(id) ?: run {
            rejectPendingTransport()
            return
        }
        if (!isEnabled()) { rejectPendingTransport(); return }
        stopScanOnOwner()
        state.setDeviceConnectionIntent(intent)
        state.selectDiscoveredPlatform(id)
        val token = checkNotNull(state.beginConnectionAttempt(id, now()).token)
        selected?.second?.advertisedName?.encodeToByteArray()?.let {
            state.observeConnectionAdvertisement(token, it)
        }
        startConnection(device, token)
    }

    private fun rejectPendingTransport() {
        state.applyLinkEvent(MobileLinkEventDto.Progress(state.connectionAttemptSnapshot(), MobileLinkStageDto.FAILED))
        view = view.copy(problem = true)
        publish()
    }

    private fun startConnection(device: BluetoothDevice, token: MobileConnectionAttemptTokenDto, recordOnly: Boolean = false) {
        cancelBatteryEstimatorObservationsOnOwner()
        batteryEstimatorPreferenceRevision += 1
        view = view.copy(telemetry = null, vescMotorConfiguration = null, batterySetup = null,
            batteryEstimatorPreferences = null, settings = null, bms = null,
            session = state.deviceSessionSnapshot(), problem = false, notificationCount = 0UL)
        val next = Connection(token, device, recordOnly)
        connection = next
        if (!recordOnly) restoreStoredVehicleKind(token)
        try {
            next.gatt = device.connectGatt(context, false, next.callback, BluetoothDevice.TRANSPORT_LE)
            if (next.gatt == null) next.fail("Android refused the connection")
            else next.armDeadline()
        } catch (error: Exception) { next.fail("Bluetooth connect failed", error) }
        publish()
    }

    fun disconnect() = postOnOwner {
        pendingConnectId = null
        cancelPendingRetryOnOwner()
        state.setDeviceConnectionIntent(DeviceConnectionIntentDto.USE)
        val existing = connection
        if (existing != null) {
            existing.suppressRecovery()
            existing.finishTransport(failed = false)
        } else {
            cancelBatteryEstimatorObservationsOnOwner()
            state.disconnectConnectionAttempt()
            view = view.copy(phase = NativePhase.IDLE, session = state.deviceSessionSnapshot(),
                telemetry = null, vescMotorConfiguration = null, batterySetup = null,
                batteryEstimatorPreferences = null, settings = null, bms = null)
            publish()
        }
    }

    /** Starts a manual diagnostic capture, borrowing any current connected attempt when available. */
    fun startManualCapture(
        platformId: String,
        note: String?,
        description: String?,
        completed: (Boolean) -> Unit,
    ) = postOnOwner {
        if (closing) {
            main.post { completed(false) }
            return@postOnOwner
        }
        val selected = found[platformId]
        if (!state.captureLifecycleSnapshot().canStart) {
            main.post { completed(false) }
            return@postOnOwner
        }
        val active = connection
        if (active != null) {
            val currentConnection = state.connectionAttemptSnapshot()
            if (active.device.address != platformId ||
                currentConnection.token != active.token ||
                currentConnection.transport != MobileConnectionTransportStateDto.CONNECTED) {
                main.post { completed(false) }
                return@postOnOwner
            }
            val annotation = listOfNotNull(note?.takeIf(String::isNotBlank), description?.takeIf(String::isNotBlank))
                .joinToString(" — ").ifBlank { null }
            val generation = diagnostics.start(
                origin = MobileCaptureOriginDto.MANUAL,
                platformId = platformId,
                advertisedServices = selected?.second?.advertisedServices ?: emptyList(),
                advertisedName = selected?.second?.advertisedName
                    ?: view.session?.identity?.model
                    ?: runCatching { active.device.name }.getOrNull(),
                description = annotation,
                connectionToken = active.token,
                transportOwnership = MobileCaptureTransportOwnershipDto.BORROWED,
            )
            if (generation != null) {
                diagnostics.linkUp(active.token, active.session.writeLimit.toInt())
                active.captureLinkUp = diagnostics.hasWriter(active.token)
            }
            main.post { completed(generation != null) }
            return@postOnOwner
        }
        if (selected == null) {
            main.post { completed(false) }
            return@postOnOwner
        }
        cancelPendingRetryOnOwner()
        pendingConnectId = null
        stopScanOnOwner()
        state.setDeviceConnectionIntent(DeviceConnectionIntentDto.RECORD_ONLY)
        state.selectDiscoveredPlatform(platformId)
        val token = state.beginConnectionAttempt(platformId, now()).token
        if (token == null) {
            state.setDeviceConnectionIntent(DeviceConnectionIntentDto.USE)
            main.post { completed(false) }
            return@postOnOwner
        }
        state.observeConnectionAdvertisement(token, selected.second.advertisedName?.encodeToByteArray())
        val annotation = listOfNotNull(note?.takeIf(String::isNotBlank), description?.takeIf(String::isNotBlank))
            .joinToString(" — ").ifBlank { null }
        val generation = diagnostics.start(
            origin = MobileCaptureOriginDto.MANUAL,
            platformId = platformId,
            advertisedServices = selected.second.advertisedServices,
            advertisedName = selected.second.advertisedName,
            description = annotation,
            connectionToken = token,
            transportOwnership = MobileCaptureTransportOwnershipDto.CAPTURE_OWNED,
        )
        if (generation == null) {
            state.disconnectConnectionAttempt()
            state.setDeviceConnectionIntent(DeviceConnectionIntentDto.USE)
            main.post { completed(false) }
            return@postOnOwner
        }
        startConnection(selected.first, token, recordOnly = true)
        main.post { completed(true) }
    }

    fun finishManualCapture(completed: (Boolean) -> Unit) = diagnostics.beginManualFinish(completed)

    /** Drain the current transport and finalize any capture before closing the capture worker. */
    fun close(completed: () -> Unit = {}) {
        if (closed) {
            completed()
            return
        }
        val posted = owner.post {
            if (closeCompleted) {
                completed()
                return@post
            }
            closeWaiters += completed
            if (closing) return@post
            closing = true
            cancelBatteryEstimatorObservationsOnOwner()
            batteryEstimatorObserverScope.cancel()
            pendingConnectId = null
            try {
                cancelPendingRetryOnOwner()
            } catch (error: Exception) {
                Log.w("CutoutBle", "Failed to cancel pending Bluetooth retry during shutdown", error)
            }
            try {
                stopScanOnOwner()
            } catch (error: Exception) {
                Log.w("CutoutBle", "Failed to stop Bluetooth scan during shutdown", error)
            }
            val finishClose: () -> Unit = {
                publishTimer?.invoke()
                publishTimer = null
                if (chargeEstimatesOwner.isInitialized()) {
                    try {
                        chargeEstimates.close()
                    } catch (error: Exception) {
                        Log.w("CutoutBle", "Failed to close charge estimator during shutdown", error)
                    }
                }
                val finalizeOwner: () -> Unit = {
                    closed = true
                    closeCompleted = true
                    ownerThread.quitSafely()
                    val waiters = closeWaiters.toList()
                    closeWaiters.clear()
                    waiters.forEach { waiter ->
                        try {
                            waiter()
                        } catch (error: Exception) {
                            Log.w("CutoutBle", "Bluetooth shutdown callback failed", error)
                        }
                    }
                }
                if (diagnosticsOwner.isInitialized()) {
                    diagnostics.close(finalizeOwner)
                } else {
                    finalizeOwner()
                }
            }
            val active = connection
            if (active == null || !active.beginShutdownDrain(finishClose)) {
                finishClose()
            }
        }
        if (!posted) completed()
    }

    /** Restore only the exact platform identifier explicitly selected by the user. The new
     * transport still passes through fresh service discovery, GATT validation, and Rust detection. */
    private fun tryRestoreSelectedDeviceOnOwner(): Boolean {
        if (closing || closed || connection != null || pendingConnectId != null || !isEnabled()) return false
        val link = state.linkView()
        if (link.retry != null || link.stage == MobileLinkStageDto.RETRYING) return false
        val saved = link.savedIdentifier ?: return false
        val id = state.automaticLinkTarget(listOf(saved)) ?: return false
        if (!selectTarget(id)) return false
        startTargetConnection(id, DeviceConnectionIntentDto.RECONNECT)
        return connection != null
    }

    /** Load the exact persisted platform identifier from the shared Rust database owner. */
    private fun loadSavedSelectionOnOwner() {
        if (selectionLoaded || selectionLoadInFlight) return
        selectionLoadInFlight = true
        val revision = selectionRevision
        (context.applicationContext as CutoutApplication).rides.withDatabase(
            work = { database -> database.selectedDevice() },
        ) { result ->
            owner.post {
                if (closed) return@post
                selectionLoadInFlight = false
                if (revision != selectionRevision) return@post
                selectionLoaded = result.isSuccess
                result.fold(
                    onSuccess = { state.setSavedLink(it) },
                    onFailure = {
                        Log.w("CutoutBle", "Saved Bluetooth selection could not be loaded", it)
                        view = view.copy(problem = true)
                    },
                )
                tryRestoreSelectedDeviceOnOwner()
                publish()
            }
        }
    }

    private fun scheduleRustRetry(token: MobileConnectionAttemptTokenDto) {
        if (closing || closed) return
        val decision = state.requestConnectionRetry(token, now(), secureRandom.nextInt(1001).toUShort())
        when (decision) {
            is MobileConnectionRetryDecisionDto.Scheduled -> {
                val link = state.linkView()
                val retry = link.retry
                if (retry != null && link.stage == MobileLinkStageDto.RETRYING) {
                    armRetryTimer(retry)
                }
            }
            is MobileConnectionRetryDecisionDto.Exhausted,
            MobileConnectionRetryDecisionDto.Rejected -> {
                if (state.linkView().retry == null) {
                    cancelRetryTimer?.invoke()
                    cancelRetryTimer = null
                }
                view = view.copy(phase = NativePhase.IDLE, session = state.deviceSessionSnapshot(), telemetry = null,
                    vescMotorConfiguration = null, batterySetup = null,
                    batteryEstimatorPreferences = null, settings = null, bms = null, problem = true)
            }
        }
    }

    private fun armRetryTimer(retry: MobileConnectionRetryDto) {
        cancelRetryTimer?.invoke()
        cancelRetryTimer = null
        if (closing || closed || connection != null || !hasPermissions() || !isEnabled()) return
        val remaining = retry.deadlineMs - minOf(retry.deadlineMs, now())
        cancelRetryTimer = timers.after(remaining.toLong()) {
            cancelRetryTimer = null
            if (closing || closed || connection != null || !hasPermissions() || !isEnabled()) return@after
            val link = state.linkView()
            val activeRetry = link.retry ?: return@after
            if (link.stage != MobileLinkStageDto.RETRYING || activeRetry.token != retry.token) return@after
            val device = resolveBluetoothDevice(activeRetry.platformIdentifier)
            if (device == null) {
                state.cancelConnectionRetry(activeRetry.token)
                state.applyLinkEvent(
                    MobileLinkEventDto.Progress(state.connectionAttemptSnapshot(), MobileLinkStageDto.FAILED),
                )
                view = view.copy(phase = NativePhase.IDLE, session = state.deviceSessionSnapshot(),
                    telemetry = null, vescMotorConfiguration = null, batterySetup = null,
                    batteryEstimatorPreferences = null, settings = null, bms = null, problem = true)
                publish()
                return@after
            }
            val admitted = state.admitConnectionRetry(activeRetry.token, now())
            if (admitted == null) {
                val refreshed = state.linkView()
                val remainingRetry = refreshed.retry
                if (refreshed.stage == MobileLinkStageDto.RETRYING && remainingRetry?.token == retry.token) {
                    armRetryTimer(remainingRetry)
                }
                return@after
            }
            val nextToken = admitted.token ?: return@after
            stopScanOnOwner()
            startConnection(device, nextToken)
        }
    }

    private fun cancelPendingRetryOnOwner(captured: MobileConnectionRetryDto? = null) {
        cancelRetryTimer?.invoke(); cancelRetryTimer = null
        val retry = captured ?: state.linkView().retry
        retry?.let { state.cancelConnectionRetry(it.token) }
    }

    fun submit(token: MobileConnectionAttemptTokenDto, id: MobileSettingIdDto,
        value: MobileSettingValueDto, refused: () -> Unit) = postOnOwner {
        val active = connection
        if (active == null || active.token != token) { main.post(refused); return@postOnOwner }
        try { active.session.submit(id, value); active.reschedule() }
        catch (error: Exception) {
            Log.w("CutoutBle", "setting refused", error)
            active.session.publish()
            main.post(refused)
        }
    }

    /** Invoke the next Rust-selected action step for this exact connection token. */
    fun submitAction(token: MobileConnectionAttemptTokenDto, id: MobileDeviceActionIdDto,
        refused: () -> Unit) = postOnOwner {
        val active = connection
        if (active == null || active.token != token) { main.post(refused); return@postOnOwner }
        try { active.session.submitAction(id); active.reschedule() }
        catch (error: Exception) {
            Log.w("CutoutBle", "device action refused", error)
            active.session.publish()
            main.post(refused)
        }
    }

    /** All portable decisions and persistence are committed by the shared Rust owner. */
    internal fun phoneDrive(
        token: MobileConnectionAttemptTokenDto,
        event: DriveEvent,
        reply: (Result<MobilePhoneDriveSnapshotDto>) -> Unit,
    ) {
        val accepted = postOnOwner {
            val link = connection
            val result = try {
                if (link == null || link.token != token || !link.acceptsDrive()) {
                    throw MobilePhoneControlException.DeviceChanged()
                }
                Result.success(link.session.phoneDrive.handle(event))
            } catch (error: MobilePhoneControlException) {
                Result.failure(error)
            }
            if (link?.token == token) link.reschedule()
            main.post { reply(result) }
            if (event !is DriveEvent.Contact) publish()
        }
        if (!accepted) main.post { reply(Result.failure(MobilePhoneControlException.DeviceChanged())) }
    }

    fun selectVehicleKind(token: MobileConnectionAttemptTokenDto, kind: MobileVehicleKindDto,
        completed: (Result<MobileDeviceSessionSnapshotDto>) -> Unit) = withSessionStorage(token, {
        it.selectConnectionVehicleKind(token, kind, System.currentTimeMillis().coerceAtLeast(0L).toULong())
    }, completed)

    fun loadVescDrivetrain(token: MobileConnectionAttemptTokenDto,
        completed: (Result<MobileVescDrivetrainDraft?>) -> Unit) = withSessionStorage(token, {
        it.restoreConnectionVescDrivetrain(token)
    }, completed)

    fun saveVescDrivetrain(token: MobileConnectionAttemptTokenDto, draft: MobileVescDrivetrainDraft,
        completed: (Result<MobileVescDrivetrainDraft>) -> Unit) = withSessionStorage(token, {
        it.saveConnectionVescDrivetrain(token, draft, System.currentTimeMillis().coerceAtLeast(0L).toULong())
    }, completed)

    fun restoreBatterySetup(token: MobileConnectionAttemptTokenDto,
        completed: (Result<MobileBatterySetupDto>) -> Unit = {}) = withSessionStorage(token, {
        it.restoreConnectionBatterySetup(token)
    }, completed)

    fun saveBatterySetup(token: MobileConnectionAttemptTokenDto, draft: MobileBatteryDraftDto,
        completed: (Result<MobileBatterySetupDto>) -> Unit) = withSessionStorage(token, {
        it.saveConnectionBatterySetup(token, draft)
    }, completed)

    fun resetBatterySetup(token: MobileConnectionAttemptTokenDto, expectedRevision: ULong,
        completed: (Result<MobileBatterySetupDto>) -> Unit) = withSessionStorage(token, {
        it.resetConnectionBatterySetup(token, expectedRevision)
    }, completed)

    /** Saves per-device battery estimator preferences off the main thread and republishes on success. */
    fun saveBatteryEstimatorPreferences(
        preferences: MobileBatteryEstimatorPreferencesDto,
        onDone: (Result<Unit>) -> Unit,
    ) {
        val posted = postOnOwner {
            val active = connection
            val token = active?.token
            val sessionSnapshot = state.deviceSessionSnapshot()
            if (token == null ||
                sessionSnapshot.connection.token != token ||
                sessionSnapshot.connection.readiness != MobileConnectionReadinessDto.VERIFIED
            ) {
                main.post { onDone(Result.failure(IllegalStateException("No verified vehicle connected"))) }
                return@postOnOwner
            }
            val deviceIdentity = token.platformIdentifier
            val sessionState = state
            val revision = ++batteryEstimatorPreferenceRevision
            val stamped = preferences.copy(
                updatedAtMs = System.currentTimeMillis().coerceAtLeast(0L).toULong(),
            )
            (context.applicationContext as CutoutApplication).rides.withDatabase({ _ ->
                runCatching { sessionState.saveDeviceBatteryEstimatorPreferences(deviceIdentity, stamped) }
            }) { storage ->
                val result = storage.fold(onSuccess = { it }, onFailure = { Result.failure(it) })
                owner.post {
                    if (closed) return@post
                    if (state.connectionAttemptIsCurrent(token) && revision == batteryEstimatorPreferenceRevision) {
                        result.fold(
                            onSuccess = {
                                connection?.takeIf { it.token == token }?.let { conn ->
                                    conn.batteryEstimatorSyncCompleted = true
                                    conn.schedulePeriodicBatteryEstimatorPersist()
                                }
                                view = view.copy(
                                    batteryEstimatorPreferences = state.deviceBatteryEstimatorPreferences(),
                                )
                                publish()
                                main.post { onDone(Result.success(Unit)) }
                                return@post
                            },
                            onFailure = { error ->
                                Log.w("CutoutBle", "Battery estimator preferences could not be saved", error)
                                main.post { onDone(Result.failure(error)) }
                                return@post
                            },
                        )
                    }
                    main.post { onDone(result) }
                }
            }
        }
        if (!posted) main.post { onDone(Result.failure(IllegalStateException("Bluetooth client is closed"))) }
    }

    private fun syncBatteryEstimator(
        token: MobileConnectionAttemptTokenDto,
        packRevision: ULong?,
        vescConfigRevision: ULong,
    ) {
        val sessionState = state
        val deviceIdentity = token.platformIdentifier
        val revision = ++batteryEstimatorPreferenceRevision
        (context.applicationContext as CutoutApplication).rides.withDatabase({ _ ->
            runCatching { sessionState.syncDeviceBatteryEstimatorFromDatabase(deviceIdentity) }
        }) { storage ->
            val result = storage.fold(onSuccess = { it }, onFailure = { Result.failure(it) })
            owner.post {
                if (closed || !state.connectionAttemptIsCurrent(token) || revision != batteryEstimatorPreferenceRevision) return@post
                result.fold(
                    onSuccess = {
                        connection?.takeIf { it.token == token }?.let { conn ->
                            conn.markBatteryEstimatorSyncCompleted(packRevision, vescConfigRevision)
                            conn.schedulePeriodicBatteryEstimatorPersist()
                        }
                        view = view.copy(
                            batteryEstimatorPreferences = state.deviceBatteryEstimatorPreferences(),
                        )
                        publish()
                    },
                    onFailure = { error ->
                        Log.w("CutoutBle", "Battery estimator state could not be loaded", error)
                    },
                )
            }
        }
    }

    /** Storage runs on the existing database worker; GATT keeps its serialized callback owner. */
    private fun <T> withSessionStorage(token: MobileConnectionAttemptTokenDto,
        work: (CutoutSessionStateHandle) -> T, completed: (Result<T>) -> Unit) {
        postOnOwner {
            val sessionState = state
            (context.applicationContext as CutoutApplication).rides.withDatabase({ _ -> runCatching { work(sessionState) } }) { storage ->
                val result = storage.fold(onSuccess = { it }, onFailure = { Result.failure(it) })
                owner.post {
                    if (closed) return@post
                    refreshAfterStorage(token)
                    main.post { completed(result) }
                }
            }
        }
    }

    private fun refreshAfterStorage(token: MobileConnectionAttemptTokenDto) {
        if (!state.connectionAttemptIsCurrent(token)) return
        val sessionSnapshot = state.deviceSessionSnapshot()
        val telemetry = state.connectionTelemetrySnapshot(token)
        val verified = sessionSnapshot.connection.readiness == MobileConnectionReadinessDto.VERIFIED
        view = view.copy(
            session = sessionSnapshot,
            telemetry = telemetry,
            settings = state.settings(),
            vescMotorConfiguration = state.connectionVescMotorConfiguration(token),
            batterySetup = state.connectionBatterySetup(token),
            batteryEstimatorPreferences = if (verified) {
                state.deviceBatteryEstimatorPreferences()
            } else null,
        )
        connection?.takeIf { it.token == token }?.let { conn ->
            val packRevision = view.batterySetup?.packRevision
            val vescConfigRevision = view.session?.vescMotorConfigurationRevision ?: 0UL
            conn.observedMotorConfigurationRevision = view.session?.vescMotorConfigurationRevision
            if (verified && conn.needsBatteryEstimatorSync(packRevision, vescConfigRevision)) {
                conn.markBatteryEstimatorSyncRequested(packRevision, vescConfigRevision)
                syncBatteryEstimator(token, packRevision, vescConfigRevision)
            }
        }
        publish()
    }

    private fun restoreStoredVehicleKind(token: MobileConnectionAttemptTokenDto) {
        val sessionState = state
        (context.applicationContext as CutoutApplication).rides.withDatabase({ database ->
            database.userVehicleKind(token.platformIdentifier)?.let {
                sessionState.restoreConnectionVehicleKind(token, it)
            }
        }) { result ->
            owner.post {
                if (closed) return@post
                if (result.isFailure && state.connectionAttemptIsCurrent(token)) {
                    Log.w("CutoutBle", "Saved vehicle type could not be loaded", result.exceptionOrNull())
                    view = view.copy(problem = true)
                }
                refreshAfterStorage(token)
            }
        }
    }

    private fun now(): ULong = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()

    private fun stopScanOnOwner(outcome: String = "stopped") {
        stopScanTimer?.invoke(); stopScanTimer = null
        val callback = scanCallback
        scanCallback = null
        if (callback != null) try { manager.adapter?.bluetoothLeScanner?.stopScan(callback) }
            catch (_: SecurityException) { }
        if (callback != null) Log.i(
            "CutoutBle",
            "scan $outcome: callbacks=${scanCallbackCount.get()} results=${scanResultCount.get()} forwarded=$scanForwardedCount rust_candidates=$scanCandidateCount",
        )
        view = view.copy(scanning = false)
    }

    private fun publish() {
        if (closing || closed || publishTimer != null) return
        val scheduledListenerGeneration = listenerGeneration.get()
        publishedListenerGeneration = scheduledListenerGeneration
        publishTimer = timers.after(100) {
            publishTimer = null
            if (closing || closed) return@after
            if (listener == null && scheduledListenerGeneration != listenerGeneration.get() && additionalObservers.isEmpty()) {
                return@after
            }
            val link = if (stateOwner.isInitialized()) state.linkView() else null
            val session = link?.session ?: view.session
            val owned = view.copy(
                phase = link?.stage?.nativePhase() ?: view.phase,
                session = session,
                phoneDrive = connection?.takeIf {
                    it.token == session?.connection?.token && it.acceptsDrive()
                }?.let { state.phoneDriveSnapshot() },
                selectedVehicleIdentifier = link?.platformIdentifier ?: link?.savedIdentifier,
                chargeEstimate = chargeEstimates.observe(session, view.settings, view.telemetry),
                sessionBacked = stateOwner.isInitialized(),
            )
            latestPresentation = owned
            if (stateOwner.isInitialized()) onSessionObservation(owned, state)
            main.post {
                if (closed) return@post
                if (scheduledListenerGeneration == listenerGeneration.get()) {
                    listener?.invoke(owned)
                }
                additionalObservers.forEach { it(owned) }
            }
        }
    }

    private inner class Connection(val token: MobileConnectionAttemptTokenDto, val device: BluetoothDevice, private val recordOnly: Boolean = false) {
        var gatt: BluetoothGatt? = null
        private var nativeNotificationCount = 0UL
        private var captureWriteId = 0UL
        var captureLinkUp = false
        var observedMotorConfigurationRevision: ULong? = null
        private var drivetrainRestoreStarted = false
        private var batteryRestoreStarted = false
        private var batteryEstimatorSyncStarted = false
        private var syncedBatteryPackRevision: ULong? = null
        private var syncedVescConfigRevision: ULong? = null
        private var cancelBatteryEstimatorPersistTimer: (() -> Unit)? = null
        var batteryEstimatorSyncCompleted = false

        fun needsBatteryEstimatorSync(packRevision: ULong?, vescConfigRevision: ULong): Boolean =
            !batteryEstimatorSyncStarted
                || syncedBatteryPackRevision != packRevision
                || syncedVescConfigRevision != vescConfigRevision

        fun markBatteryEstimatorSyncRequested(packRevision: ULong?, vescConfigRevision: ULong) {
            batteryEstimatorSyncStarted = true
            syncedBatteryPackRevision = packRevision
            syncedVescConfigRevision = vescConfigRevision
        }

        fun markBatteryEstimatorSyncCompleted(packRevision: ULong?, vescConfigRevision: ULong) {
            batteryEstimatorSyncCompleted = true
            syncedBatteryPackRevision = packRevision
            syncedVescConfigRevision = vescConfigRevision
        }

        fun schedulePeriodicBatteryEstimatorPersist() {
            cancelBatteryEstimatorPersistTimer?.invoke()
            cancelBatteryEstimatorPersistTimer = null
            if (!current() || draining || !batteryEstimatorSyncCompleted) return
            if (!state.deviceBatteryEstimatorPreferences().enabled) return
            cancelBatteryEstimatorPersistTimer = timers.after(BATTERY_ESTIMATOR_PERSIST_INTERVAL_MS) {
                cancelBatteryEstimatorPersistTimer = null
                if (!current() || draining || !batteryEstimatorSyncCompleted) return@after
                if (state.deviceSessionSnapshot().connection.readiness != MobileConnectionReadinessDto.VERIFIED) return@after
                if (!state.deviceBatteryEstimatorPreferences().enabled) return@after
                val deviceIdentity = token.platformIdentifier
                val updatedAtMs = System.currentTimeMillis().coerceAtLeast(0L).toULong()
                (context.applicationContext as CutoutApplication).rides.withDatabase({ _ ->
                    runCatching { state.persistDeviceBatteryEstimatorState(deviceIdentity, updatedAtMs) }
                }) { storage ->
                    storage.fold(onSuccess = { it }, onFailure = { Result.failure(it) }).onFailure { error ->
                        Log.w("CutoutBle", "Periodic battery estimator state save failed", error)
                    }
                    owner.post {
                        if (!closed && current() && !draining) {
                            schedulePeriodicBatteryEstimatorPersist()
                        }
                    }
                }
            }
        }
        private var retired = false
        private var ending = false
        private var draining = false
        // Drain-time fence set when disconnect/close supersedes this specific transport handle.
        private var recoverySuppressed = false
        fun suppressRecovery() { recoverySuppressed = true }
        private val afterDrainCallbacks = mutableListOf<() -> Unit>()
        private val callbackOverflow = AtomicBoolean()
        private var cancelWakeup: (() -> Unit)? = null
        private var cancelDeadline: (() -> Unit)? = null
        private var cancelProbeExpiry: (() -> Unit)? = null
        private var cancelDetectionSilence: (() -> Unit)? = null
        private var protocolSilenceArmed = false
        private val characteristics = mutableListOf<BluetoothGattCharacteristic>()
        private val subscribed = mutableSetOf<Pair<UUID, UUID>>()
        val session = PevSession(state, token, ::now, ::effect,
            onRideTelemetry = { attempt, receivedAtMs, speed ->
                (context.applicationContext as CutoutApplication).rides.observeRideTelemetry(
                    state, attempt, receivedAtMs, speed,
                )
            },
            onCaptureNotification = { channel, service, bytes, semantic, evidence, atMs ->
                diagnostics.notification(token, channel, service, bytes, semantic, evidence, atMs)
            },
            onProtocolFailure = { failure ->
                Log.w("CutoutBle", "Rust rejected a device session input: ${failure.kind}")
                view = view.copy(problem = true)
                publish()
            }, onDetectionAction = ::handleDetectionAction) { snapshot, telemetry, settings ->
            if (current()) {
                diagnostics.updateIdentity(token)
                if (snapshot.connection.deadlineMs == null) {
                    cancelDeadline?.invoke(); cancelDeadline = null
                }
                val motorConfiguration = if (observedMotorConfigurationRevision != snapshot.vescMotorConfigurationRevision) {
                    observedMotorConfigurationRevision = snapshot.vescMotorConfigurationRevision
                    state.connectionVescMotorConfiguration(token)
                } else view.vescMotorConfiguration
                val batterySetup = state.connectionBatterySetup(token)
                val verified = snapshot.connection.readiness == MobileConnectionReadinessDto.VERIFIED
                if (!verified) cancelBatteryEstimatorObservationsOnOwner(token)
                view = view.copy(
                    session = snapshot,
                    telemetry = telemetry,
                    settings = settings,
                    vescMotorConfiguration = motorConfiguration,
                    batterySetup = batterySetup,
                    batteryEstimatorPreferences = if (verified) {
                        state.deviceBatteryEstimatorPreferences()
                    } else null,
                )
                val identity = snapshot.identity
                if (!drivetrainRestoreStarted && identity?.protocol == MobileProtocolFamilyDto.VESC &&
                    identity.vescApplication == MobileVescApplicationDiscoveryDto.ABSENT) {
                    drivetrainRestoreStarted = true
                    loadVescDrivetrain(token) { result ->
                        if (result.isFailure) Log.w("CutoutBle", "Saved drivetrain could not be loaded", result.exceptionOrNull())
                    }
                }
                if (!batteryRestoreStarted && verified) {
                    batteryRestoreStarted = true
                    restoreBatterySetup(token) { result ->
                        if (result.isFailure) Log.w("CutoutBle", "Saved battery capacity could not be loaded", result.exceptionOrNull())
                    }
                }
                val packRevision = batterySetup?.packRevision
                val vescConfigRevision = snapshot.vescMotorConfigurationRevision
                if (verified && needsBatteryEstimatorSync(packRevision, vescConfigRevision)) {
                    markBatteryEstimatorSyncRequested(packRevision, vescConfigRevision)
                    syncBatteryEstimator(token, packRevision, vescConfigRevision)
                }
                publish()
            }
        }
        private val queue = GattOperationQueue(::current, timers, { fail(it) }, capacity = 128)
        fun acceptsDrive(): Boolean = !recordOnly && current()
        private fun current(): Boolean = !retired && !ending && connection === this && session.isCurrent

        private fun callback(gatt: BluetoothGatt, action: () -> Unit) {
            if (callbackOverflow.get()) return
            if (pendingCallbacks.incrementAndGet() > 256) {
                pendingCallbacks.decrementAndGet()
                if (callbackOverflow.compareAndSet(false, true))
                    postOnOwner { if (current()) fail("Bluetooth callback queue is full") }
                return
            }
            postOnOwner {
                pendingCallbacks.decrementAndGet()
                if (this.gatt !== gatt || !current()) return@postOnOwner
                try { action() } catch (error: Exception) { fail("Bluetooth callback failed", error) }
            }
        }

        val callback = object : BluetoothGattCallback() {
            override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) = callback(gatt) {
                if (status != BluetoothGatt.GATT_SUCCESS || newState == BluetoothProfile.STATE_DISCONNECTED) {
                    fail("Bluetooth link disconnected: $status")
                } else if (newState == BluetoothProfile.STATE_CONNECTED) {
                    state.connectionLinkEstablished(token)
                    if (diagnostics.hasWriter(token)) {
                        diagnostics.linkUp(token, session.writeLimit.toInt())
                        captureLinkUp = diagnostics.hasWriter(token)
                    }
                    queue.enqueue(GattOperationQueue.Operation("mtu", {
                        if (gatt.requestMtu(517)) NativeStart.PENDING else NativeStart.COMPLETE
                    }))
                    queue.enqueue(GattOperationQueue.Operation("services", {
                        if (gatt.discoverServices()) NativeStart.PENDING else NativeStart.REJECTED
                    }))
                    publish()
                }
            }
            override fun onMtuChanged(gatt: BluetoothGatt, mtu: Int, status: Int) = callback(gatt) {
                if (status == BluetoothGatt.GATT_SUCCESS && mtu in 23..517) session.negotiatedMtu(mtu)
                queue.complete("mtu", true) // A rejected negotiation retains ATT's default 20-byte payload.
            }
            override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) = callback(gatt) {
                if (status != BluetoothGatt.GATT_SUCCESS) { queue.complete("services", false); return@callback }
                characteristics.clear()
                characteristics.addAll(gatt.services.flatMap { it.characteristics })
                val inventory = characteristics.map { characteristic ->
                    val properties = characteristic.properties
                    val roles = mutableListOf<MobileGattRoleDto>()
                    if (properties and BluetoothGattCharacteristic.PROPERTY_READ != 0) roles += MobileGattRoleDto.READ
                    if (properties and BluetoothGattCharacteristic.PROPERTY_WRITE != 0) roles += MobileGattRoleDto.WRITE
                    if (properties and BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE != 0) roles += MobileGattRoleDto.WRITE_WITHOUT_RESPONSE
                    if (properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0) roles += MobileGattRoleDto.NOTIFY
                    if (properties and BluetoothGattCharacteristic.PROPERTY_INDICATE != 0) roles += MobileGattRoleDto.INDICATE
                    MobileGattFingerprintDto(characteristic.service.uuid.wireBytes(), characteristic.uuid.wireBytes(),
                        roles, MobileVerificationStatusDto.HARDWARE_VERIFIED)
                }
                state.observeConnectionGatt(token, inventory)
                if (diagnostics.hasWriter(token)) {
                    inventory.forEach { diagnostics.recordFingerprint(token, it) }
                }
                state.applyLinkEvent(MobileLinkEventDto.Progress(
                    state.connectionAttemptSnapshot(), MobileLinkStageDto.SUBSCRIBING,
                ))
                val discoveryChannels = mobileDiscoverySubscriptionChannels(inventory)
                hasDiscoverySubscriptions = discoveryChannels.isNotEmpty()
                discoveryChannels.forEach { subscribe(it) }
                characteristics.zip(inventory).filter { (characteristic, fingerprint) ->
                    characteristic.properties and BluetoothGattCharacteristic.PROPERTY_READ != 0
                        && mobileDiscoveryReadPermitted(fingerprint)
                }.forEach { (characteristic, _) ->
                    queue.enqueue(GattOperationQueue.Operation(key("read", characteristic), {
                        if (gatt.readCharacteristic(characteristic)) NativeStart.PENDING else NativeStart.COMPLETE
                    }))
                }
                queue.complete("services", true)
                session.identify()
                armProtocolDetectionSilence()
                armBegodeProbeExpiry()
                reschedule()
                publish()
            }
            override fun onDescriptorWrite(gatt: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) = callback(gatt) {
                if (status == BluetoothGatt.GATT_SUCCESS) {
                    subscribed += descriptor.characteristic.service.uuid to descriptor.characteristic.uuid
                }
                queue.complete(key("subscribe", descriptor.characteristic), status == BluetoothGatt.GATT_SUCCESS)
                probe()
                if (descriptor.characteristic.uuid == VESC_NOTIFY) requestVescIdentification()
                reschedule()
            }
            override fun onCharacteristicWrite(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) = callback(gatt) {
                queue.complete(key("write", characteristic), status == BluetoothGatt.GATT_SUCCESS)
                reschedule()
            }
            override fun onCharacteristicRead(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic,
                value: ByteArray, status: Int) {
                val owned = value.copyOf()
                callback(gatt) {
                    if (status == BluetoothGatt.GATT_SUCCESS &&
                        state.connectionAttemptSnapshot().readiness == MobileConnectionReadinessDto.VERIFIED) {
                        session.notification(characteristic.uuid.wireBytes(), characteristic.service.uuid.wireBytes(), owned, capture = false)
                    }
                    // Protected/unreadable metadata is an observation gap, not a failed BLE link.
                    // A discovery read is not identification evidence until the attempt is verified.
                    queue.complete(key("read", characteristic), true)
                    probe(); reschedule()
                }
            }
            override fun onCharacteristicChanged(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, value: ByteArray) {
                val owned = value.copyOf()
                callback(gatt) {
                    recordNativeNotification(characteristic)
                    session.notification(characteristic.uuid.wireBytes(), characteristic.service.uuid.wireBytes(), owned)
                    probe(); reschedule()
                }
            }
        }

        private fun characteristic(channel: ByteArray): BluetoothGattCharacteristic? {
            val matches = characteristics.filter { it.uuid == wireUuid(channel) }
            val preferred = mobilePreferredSubscriptionService(channel)
            if (preferred != null) return matches.singleOrNull { it.service.uuid == wireUuid(preferred) }
            return matches.singleOrNull()
        }

        private fun key(kind: String, characteristic: BluetoothGattCharacteristic): String =
            "$kind:${characteristic.service.uuid}:${characteristic.uuid}"

        private fun recordNativeNotification(characteristic: BluetoothGattCharacteristic) {
            nativeNotificationCount++
            view = view.copy(notificationCount = nativeNotificationCount)
            publish()
        }

        private fun BluetoothGattCharacteristic.rolesForCapture(): List<MobileGattRoleDto> = buildList {
            val properties = properties
            if (properties and BluetoothGattCharacteristic.PROPERTY_READ != 0) add(MobileGattRoleDto.READ)
            if (properties and BluetoothGattCharacteristic.PROPERTY_WRITE != 0) add(MobileGattRoleDto.WRITE)
            if (properties and BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE != 0) add(MobileGattRoleDto.WRITE_WITHOUT_RESPONSE)
            if (properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0) add(MobileGattRoleDto.NOTIFY)
            if (properties and BluetoothGattCharacteristic.PROPERTY_INDICATE != 0) add(MobileGattRoleDto.INDICATE)
        }

        private fun subscribe(channel: ByteArray) {
            val characteristic = characteristic(channel) ?: run { fail("Missing or ambiguous Bluetooth channel"); return }
            queue.enqueue(GattOperationQueue.Operation(key("subscribe", characteristic), {
                if ((characteristic.service.uuid to characteristic.uuid) in subscribed) NativeStart.COMPLETE else {
                    val native = checkNotNull(gatt)
                    val descriptor = characteristic.getDescriptor(UUID.fromString("00002902-0000-1000-8000-00805f9b34fb"))
                    val notifies = characteristic.properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0
                    val indicates = characteristic.properties and BluetoothGattCharacteristic.PROPERTY_INDICATE != 0
                    val permitIndication = indicates && !mobileSubscriptionRequiresNotify(channel)
                    if (descriptor == null || (!notifies && !permitIndication)
                        || !native.setCharacteristicNotification(characteristic, true)) NativeStart.REJECTED
                    else {
                        val value = if (notifies) BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
                            else BluetoothGattDescriptor.ENABLE_INDICATION_VALUE
                        if (native.writeDescriptor(descriptor, value) == BluetoothStatusCodes.SUCCESS)
                            NativeStart.PENDING else NativeStart.REJECTED
                    }
                }
            }))
        }

        private fun effect(output: MobileSessionOutputDto) {
            if (!current()) return
            output.bmsSnapshot?.let { view = view.copy(bms = it) }
            when (output.kind) {
                MobileSessionOutputKindDto.SUBSCRIBE -> subscribe(output.channel)
                MobileSessionOutputKindDto.WRITE -> {
                    val mode = when (output.writeMode) {
                        MobileWriteModeDto.WITH_RESPONSE -> BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
                        MobileWriteModeDto.WITHOUT_RESPONSE -> BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE
                        null -> null
                    }
                    write(
                        output.channel,
                        output.bytes,
                        output.operationId,
                        mode = mode,
                        applicationQuery = output.applicationQuery,
                        drive = output.phoneDrive,
                    )
                }
                MobileSessionOutputKindDto.DISCONNECT -> fail("Device requested disconnect")
                MobileSessionOutputKindDto.EVENT,
                MobileSessionOutputKindDto.NOTIFICATION_INGEST,
                MobileSessionOutputKindDto.FAULT_HISTORY_READBACK,
                MobileSessionOutputKindDto.BMS_SNAPSHOT -> Unit // Projected in the paired Rust snapshot.
            }
        }

        private fun write(channel: ByteArray, bytes: ByteArray, operationId: ULong?, mode: Int? = null,
            applicationQuery: MobileApplicationQueryWriteDto? = null,
            drive: MobilePhoneDriveWriteDto? = null) {
            val characteristic = characteristic(channel)
            if (characteristic == null || bytes.isEmpty()) {
                applicationQuery?.let { session.applicationQueryReceipt(it, 0U, 0U, NativeReceipt.REJECTED) }
                if (drive != null) session.driveReceipt(drive, NativeReceipt.REJECTED)
                else session.writeReceipt(operationId, NativeReceipt.REJECTED)
                fail("Missing or ambiguous Bluetooth write channel"); return
            }
            val chunks = attChunks(bytes, session.writeLimit.toInt())
            val writeType = mode ?: if (characteristic.properties and BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE != 0)
                BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE else BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
            val isWithoutResponse = writeType == BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE
            val captureId = if (isWithoutResponse && diagnostics.hasWriter(token)) ++captureWriteId else null
            session.enqueueWrite(queue, key("write", characteristic), chunks, operationId, applicationQuery, drive = drive,
                start = { chunk ->
                    val required = if (isWithoutResponse) BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE
                        else BluetoothGattCharacteristic.PROPERTY_WRITE
                    if (characteristic.properties and required == 0) NativeStart.REJECTED
                    else if (checkNotNull(gatt).writeCharacteristic(characteristic, chunk, writeType) == BluetoothStatusCodes.SUCCESS)
                        NativeStart.PENDING else NativeStart.REJECTED
                }, receipt = { result ->
                if (captureId != null) {
                    val disposition = when (result) {
                        NativeReceipt.QUEUED -> MobilePevcapWriteDispositionDto.QUEUED
                        NativeReceipt.SUBMITTED -> MobilePevcapWriteDispositionDto.SUBMITTED
                        NativeReceipt.REJECTED -> MobilePevcapWriteDispositionDto.REJECTED
                        NativeReceipt.CANCELLED -> MobilePevcapWriteDispositionDto.CANCELLED
                    }
                    diagnostics.writeReceipt(token, channel, bytes, captureId, disposition, now())
                }
            })
        }

        private var vescIdentificationRequested = false
        private var hasDiscoverySubscriptions = false

        private fun requestVescIdentification() {
            if (vescIdentificationRequested || !current()) return
            if (state.connectionAttemptSnapshot().readiness != MobileConnectionReadinessDto.PENDING) return
            if (subscribed.none { it.second == VESC_NOTIFY }) return
            vescIdentificationRequested = true
            vescIdentificationRequests(
                MobileMonotonicMillisDto(now()),
                MobileTransportWriteLimitDto(session.writeLimit),
            ).forEach { output ->
                if (output.kind != MobileSessionOutputKindDto.WRITE) return@forEach
                // The live attempt does not admit this request's query id.
                write(output.channel, output.bytes, null)
            }
        }

        private fun probe() {
            if (!current() || subscribed.isEmpty()) return
            when (val plan = state.beginIdentificationProbeForAttemptAt(token, now())) {
                is MobileIdentificationProbeOutcomeDto.Writes -> plan.writes.forEach {
                    val mode = if (it.mode == MobileIdentificationProbeWriteModeDto.WITHOUT_RESPONSE)
                        BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE else BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
                    write(it.characteristic, it.payload, null, mode)
                }
                MobileIdentificationProbeOutcomeDto.NoProbeNeeded,
                MobileIdentificationProbeOutcomeDto.Unsupported,
                MobileIdentificationProbeOutcomeDto.AlreadyPending,
                null -> Unit
            }
            armBegodeProbeExpiry()
        }

        private fun armBegodeProbeExpiry() {
            cancelProbeExpiry?.invoke()
            cancelProbeExpiry = null
            if (!current()) return
            val deadline = state.nextBegodeProbeExpiry() ?: return
            cancelProbeExpiry = timers.after((deadline - minOf(deadline, now())).toLong()) {
                if (!current()) return@after
                val expired = state.expireBegodeProbeResponsesForAttempt(token, now())
                probe()
                if (expired.isNotEmpty() && state.nextBegodeProbeExpiry() == null) {
                    session.advanceConnectionDetection(MobileDetectionEventDto.PROBE_FINISHED)
                }
            }
        }

        private fun armProtocolDetectionSilence() {
            if (protocolSilenceArmed || !current()) return
            if (state.connectionAttemptSnapshot().readiness != MobileConnectionReadinessDto.PENDING) return
            if (characteristics.none { it.uuid == VESC_NOTIFY } && !hasDiscoverySubscriptions) return
            protocolSilenceArmed = true
            cancelDetectionSilence = timers.after(protocolDetectionResponseTimeoutMs().toLong()) {
                cancelDetectionSilence = null
                session.advanceConnectionDetection(MobileDetectionEventDto.PROBE_FINISHED)
            }
        }

        private fun handleDetectionAction(
            action: MobileDetectionActionDto,
            snapshot: MobileDeviceSessionSnapshotDto,
        ) {
            if (!current()) return
            when (action) {
                MobileDetectionActionDto.IGNORED,
                MobileDetectionActionDto.PENDING,
                MobileDetectionActionDto.VERIFIED -> Unit
                MobileDetectionActionDto.RETRY -> retryIdentification()
                MobileDetectionActionDto.RECORD_ONLY -> {
                    if (snapshot.connection.transport == MobileConnectionTransportStateDto.CONNECTED) {
                        Unit
                    } else {
                        state.disconnectConnectionAttempt()
                        retire(invalidate = false)
                        connection = null
                        view = view.copy(phase = NativePhase.IDLE, session = state.deviceSessionSnapshot(),
                            telemetry = null, vescMotorConfiguration = null, batterySetup = null,
                            batteryEstimatorPreferences = null, settings = null, bms = null, problem = true)
                        publish()
                        connectPendingOnOwner()
                    }
                }
            }
        }

        private fun retryIdentification() {
            if (!current() || draining) return
            ending = true
            draining = true
            queue.close()
            cancelBatteryEstimatorPersistTimer?.invoke(); cancelBatteryEstimatorPersistTimer = null
            cancelWakeup?.invoke()
            cancelDeadline?.invoke()
            cancelIdentificationTimers()
            val endedAt = now()
            val retryToken = token
            (context.applicationContext as CutoutApplication).rides.prepareForTransportEnd(state, token, endedAt) { result ->
                postOnOwner {
                    if (retired || connection !== this) return@postOnOwner
                    // The operation queue is already closed, so a failed ride drain cannot
                    // leave this attempt connected. Finish the capture and release the link.
                    if (result.isFailure) {
                        Log.w("CutoutBle", "Ride drain failed before identification retry", result.exceptionOrNull())
                    }
                    val schedule = {
                        // connect, disconnect, and close during the drain store their
                        // follow-up here. A retry must not replace that request.
                        val replaced = pendingConnectId != null || recoverySuppressed || closing
                        if (replaced) state.disconnectConnectionAttempt() else state.connectionLinkDown(retryToken)
                        retire(invalidate = false)
                        connection = null
                        view = view.copy(phase = NativePhase.IDLE, session = state.deviceSessionSnapshot(),
                            telemetry = null, vescMotorConfiguration = null, batterySetup = null,
                            batteryEstimatorPreferences = null,
                            settings = null, bms = null, problem = !replaced)
                        if (!replaced) scheduleRustRetry(retryToken)
                        publish()
                        connectPendingOnOwner()
                        runAfterDrainCallbacks()
                    }
                    if (diagnostics.hasWriter(retryToken)) {
                        if (captureLinkUp) diagnostics.linkDown(retryToken)
                        captureLinkUp = false
                        diagnostics.finishAfterLinkDown(retryToken, schedule)
                    } else {
                        schedule()
                    }
                }
            }
        }

        private fun cancelIdentificationTimers() {
            cancelProbeExpiry?.invoke(); cancelProbeExpiry = null
            cancelDetectionSilence?.invoke(); cancelDetectionSilence = null
        }

        fun armDeadline() {
            cancelDeadline?.invoke()
            state.connectionAttemptSnapshot().deadlineMs?.let { deadline ->
                cancelDeadline = timers.after((deadline - minOf(deadline, now())).toLong()) {
                    if (!current()) return@after
                    if (state.connectionAttemptSnapshot().readiness != MobileConnectionReadinessDto.PENDING) return@after
                    session.advanceConnectionDetection(MobileDetectionEventDto.DEADLINE)
                }
            }
        }

        fun reschedule() {
            cancelWakeup?.invoke(); cancelWakeup = null
            if (!current()) return
            session.nextWakeup(queue.isIdle)?.let { deadline ->
                cancelWakeup = timers.after((deadline - minOf(deadline, now())).toLong()) {
                    if (current()) {
                        session.phoneDrive.tick(queue.isIdle)
                        if (current()) session.tick(queue.isIdle)
                        reschedule()
                    }
                }
            }
        }

        fun fail(message: String, error: Exception? = null) {
            if (!current()) return
            Log.w("CutoutBle", message, error)
            finishTransport(failed = true)
        }

        fun beginShutdownDrain(afterDrain: () -> Unit): Boolean {
            if (retired) return false
            suppressRecovery()
            finishTransport(failed = false, afterDrain = afterDrain)
            return true
        }

        /** Preserve admitted callback order until Rust has settled the recording prefix. */
    fun finishTransport(failed: Boolean, afterDrain: (() -> Unit)? = null) {
            if (afterDrain != null) afterDrainCallbacks += afterDrain
            if (retired || draining) return
            ending = true
            draining = true
            queue.close()
            cancelBatteryEstimatorPersistTimer?.invoke(); cancelBatteryEstimatorPersistTimer = null
            cancelWakeup?.invoke(); cancelDeadline?.invoke()
            cancelIdentificationTimers()
            val endedAt = now()
            (context.applicationContext as CutoutApplication).rides.prepareForTransportEnd(state, token, endedAt) { result ->
                postOnOwner {
                    if (retired || connection !== this) return@postOnOwner
                    // Completion of the ride drain is the barrier. A failed drain still has
                    // to finish the capture and release the link; the queue is already closed.
                    if (result.isFailure) {
                        Log.w("CutoutBle", "Ride drain failed before transport teardown", result.exceptionOrNull())
                    }
                    val shouldPersistEstimator = batteryEstimatorSyncCompleted &&
                        state.deviceSessionSnapshot().connection.readiness == MobileConnectionReadinessDto.VERIFIED &&
                        state.deviceBatteryEstimatorPreferences().enabled
                    if (shouldPersistEstimator) {
                        val deviceIdentity = token.platformIdentifier
                        val updatedAtMs = System.currentTimeMillis().coerceAtLeast(0L).toULong()
                        (context.applicationContext as CutoutApplication).rides.withDatabase({ _ ->
                            runCatching { state.persistDeviceBatteryEstimatorState(deviceIdentity, updatedAtMs) }
                        }) { storage ->
                            storage.fold(onSuccess = { it }, onFailure = { Result.failure(it) }).onFailure { error ->
                                Log.w("CutoutBle", "Battery estimator state could not be persisted", error)
                            }
                            owner.post {
                                if (closed || retired || connection !== this) return@post
                                finishTransportAfterRideDrain(failed)
                            }
                        }
                    } else {
                        finishTransportAfterRideDrain(failed)
                    }
                }
            }
        }

        private fun finishTransportAfterRideDrain(failed: Boolean) {
            if (diagnostics.hasWriter(token)) {
                if (captureLinkUp) diagnostics.linkDown(token)
                captureLinkUp = false
                diagnostics.finishAfterLinkDown(token) {
                    completeTransportOnOwner(failed)
                }
            } else {
                completeTransportOnOwner(failed)
            }
        }

        private fun completeTransportOnOwner(failed: Boolean) {
            if (retired || connection !== this) return
            draining = false
            val wasVerified = state.deviceSessionSnapshot().connection.readiness == MobileConnectionReadinessDto.VERIFIED
            val replaced = pendingConnectId != null || recoverySuppressed || closing
            if (failed && wasVerified && !replaced) {
                state.connectionLinkDown(token)
                retire(invalidate = false)
                connection = null
                view = view.copy(phase = NativePhase.IDLE, session = state.deviceSessionSnapshot(),
                    telemetry = null, vescMotorConfiguration = null, batterySetup = null,
                    batteryEstimatorPreferences = null,
                    settings = null, bms = null, problem = true)
                scheduleRustRetry(token)
            } else {
                if (failed && !replaced) state.connectionTransportFailed(token) else state.disconnectConnectionAttempt()
                retire(invalidate = false)
                connection = null
                view = view.copy(phase = NativePhase.IDLE, session = state.deviceSessionSnapshot(),
                    telemetry = null, vescMotorConfiguration = null, batterySetup = null,
                    batteryEstimatorPreferences = null,
                    settings = null, bms = null, problem = failed && !replaced)
            }
            publish()
            connectPendingOnOwner()
            runAfterDrainCallbacks()
        }

        private fun runAfterDrainCallbacks() {
            val callbacks = afterDrainCallbacks.toList()
            afterDrainCallbacks.clear()
            callbacks.forEach { callback ->
                try {
                    callback()
                } catch (error: Exception) {
                    Log.w("CutoutBle", "Bluetooth shutdown callback failed", error)
                }
            }
        }

        fun retire(invalidate: Boolean = true) {
            if (retired) return
            cancelBatteryEstimatorObservationsOnOwner(token)
            queue.close()
            if (invalidate) state.disconnectConnectionAttempt()
            retired = true
            cancelBatteryEstimatorPersistTimer?.invoke(); cancelBatteryEstimatorPersistTimer = null
            cancelWakeup?.invoke(); cancelDeadline?.invoke()
            cancelIdentificationTimers()
            try { gatt?.disconnect() } catch (_: SecurityException) { }
            gatt?.close(); gatt = null
        }
    }

    companion object {
        private const val BATTERY_ESTIMATOR_PERSIST_INTERVAL_MS = 60_000L
        private val secureRandom = SecureRandom()
        private val VESC_NOTIFY: UUID = UUID.fromString("6e400003-b5a3-f393-e0a9-e50e24dcca9e")
    }
}

private fun MobileLinkStageDto.nativePhase(): NativePhase = when (this) {
    MobileLinkStageDto.CONNECTING, MobileLinkStageDto.RETRYING -> NativePhase.CONNECTING
    MobileLinkStageDto.DISCOVERING -> NativePhase.DISCOVERING
    MobileLinkStageDto.IDENTIFIED,
    MobileLinkStageDto.SUBSCRIBING,
    MobileLinkStageDto.LIVE -> NativePhase.IDENTIFYING
    MobileLinkStageDto.STARTING,
    MobileLinkStageDto.SCANNING,
    MobileLinkStageDto.PERMISSION_DENIED,
    MobileLinkStageDto.UNAVAILABLE,
    MobileLinkStageDto.FAILED,
    MobileLinkStageDto.CAPTURING -> NativePhase.IDLE
}
