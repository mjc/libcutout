package lol.cutout

import android.app.Application
import android.content.Context
import android.os.Looper
import android.util.Log
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileMusicProviderLifecycle

/** Process-owned native adapters; every screen uses the same Rust recording and storage owners. */
open class CutoutApplication : Application() {
    /** Keep the native renderer replaceable without replacing Activity navigation or ride state. */
    open fun createRideMapSurface(context: Context): RideMapSurface = RideRouteMapView(context)

    private val rideOwner = lazy { RideMapRuntime(this) }
    val rides: RideMapRuntime get() = rideOwner.value
    private val locationOwner = lazy { RideLocationRuntime(this, rides) { rideServiceActive } }
    val locations: RideLocationRuntime get() = locationOwner.value
    private val sessionStateOwner = lazy {
        CutoutSessionStateHandle.withDatabase(rides.databaseForNativeOwner())
    }
    fun sessionStateForNativeOwner(): CutoutSessionStateHandle {
        check(Looper.myLooper() != Looper.getMainLooper()) { "Session storage must open off the main thread" }
        return sessionStateOwner.value
    }
    private val musicLifecycleOwner = lazy { MobileMusicProviderLifecycle() }
    private val musicOwner = lazy {
        AndroidMusicClient(this, musicLifecycleOwner.value, rides).also { client ->
            client.bindSoundCloudPlayer(soundCloudMusic)
            rides.setStopAdmissionFence(client)
            rides.bindMusicObservationLifecycle(musicLifecycleOwner.value) { result ->
                result.onSuccess { client.markObservationLifecycleReady() }
            }
        }
    }
    val music: AndroidMusicClient get() = musicOwner.value
    private val mediaAdmissionOwner = lazy { MediaPlaybackForegroundAdmission(this) }
    val mediaPlaybackAdmission: MediaPlaybackForegroundAdmission get() = mediaAdmissionOwner.value
    val existingMediaPlaybackAdmission: MediaPlaybackForegroundAdmission? get() = if (mediaAdmissionOwner.isInitialized()) mediaPlaybackAdmission else null
    private val soundCloudOwner = lazy {
        AndroidSoundCloudPlayer(this, beforePlayback = mediaPlaybackAdmission::request)
    }
    val soundCloudMusic: AndroidSoundCloudPlayer get() = soundCloudOwner.value
    val existingSoundCloudMusic: AndroidSoundCloudPlayer? get() = if (soundCloudOwner.isInitialized()) soundCloudMusic else null
    private val cameraOwner = lazy {
        AndroidCameraClient(this, ::sessionStateForNativeOwner,
            currentCaptureIdentity = { bluetooth.diagnostics.activeCameraCaptureIdentity() })
    }
    val camera: AndroidCameraClient get() = cameraOwner.value
    private val chargingOwner = lazy { AndroidChargingClient(this, rides) }
    val charging: AndroidChargingClient get() = chargingOwner.value
    private val bluetoothOwner = lazy {
        AndroidBleClient(this) { presentation, state ->
            phoneAlarms.onSessionObservation(presentation, state)
            rides.recordGarageSnapshot(presentation, state)
        }
    }
    val bluetooth: AndroidBleClient get() = bluetoothOwner.value
    private val phoneAlarmOwner = lazy { AndroidPhoneAlarmClient(this) }
    val phoneAlarms: AndroidPhoneAlarmClient get() = phoneAlarmOwner.value
    private val wearableBridgeOwner = lazy { WearablePhoneBridge(this, this) }
    val existingWearableBridge: WearablePhoneBridge? get() = if (wearableBridgeOwner.isInitialized()) wearableBridgeOwner.value else null
    internal val garminConnected: Boolean
        get() = wearableBridgeOwner.isInitialized() && wearableBridgeOwner.value.garminConnected
    fun refreshPhoneAlarmAuthorization() {
        if (!phoneAlarmOwner.isInitialized()) return
        rides.withDatabase({ phoneAlarms.refreshAuthorization(sessionStateForNativeOwner()) }) { }
    }
    private val lightingOwner = lazy {
        AndroidMelkLightingClient(this) { rides.databaseForNativeOwner() }
    }
    val lighting: AndroidMelkLightingClient get() = lightingOwner.value
    val existingLighting: AndroidMelkLightingClient? get() = if (lightingOwner.isInitialized()) lighting else null

    @Volatile var rideServiceActive = false
        private set
    @Volatile var latestRide = RideMapPresentation()
    @Volatile var foregroundServiceError: String? = null
    @Volatile private var nativeOwnersClosed = false

    fun foregroundServiceChanged(active: Boolean) {
        rideServiceActive = active
        if (locationOwner.isInitialized()) locations.refreshEnvironment()
    }

    override fun onCreate() {
        super.onCreate()
        RustTlsPlatformVerifier.initialize(applicationContext)
        wearableBridgeOwner.value.start()
    }

    override fun onTerminate() {
        if (locationOwner.isInitialized()) closeSafely("locations") { locations.close() }
        if (cameraOwner.isInitialized()) closeSafely("camera") { camera.close() }
        if (wearableBridgeOwner.isInitialized()) closeSafely("wearableBridge") { wearableBridgeOwner.value.close() }
        if (chargingOwner.isInitialized()) closeSafely("charging") { charging.close() }
        if (lightingOwner.isInitialized()) closeSafely("lighting") { lighting.close() }
        if (bluetoothOwner.isInitialized()) {
            try {
                bluetooth.close { closeNativeOwners() }
            } catch (error: Exception) {
                Log.w(TAG, "Failed to close bluetooth during application termination", error)
                closeNativeOwners()
            }
        } else {
            closeNativeOwners()
        }
        super.onTerminate()
    }

    private fun closeNativeOwners() {
        synchronized(this) {
            if (nativeOwnersClosed) return
            nativeOwnersClosed = true
        }
        if (phoneAlarmOwner.isInitialized()) closeSafely("phoneAlarms") { phoneAlarms.close() }
        if (musicOwner.isInitialized()) closeSafely("music") { music.close() }
        if (soundCloudOwner.isInitialized()) closeSafely("soundCloudMusic") { soundCloudMusic.close() }
        if (mediaAdmissionOwner.isInitialized()) closeSafely("mediaPlaybackAdmission") { mediaPlaybackAdmission.close() }
        if (rideOwner.isInitialized()) closeSafely("rides") { rides.close() }
        if (sessionStateOwner.isInitialized()) closeSafely("sessionState") { sessionStateOwner.value.close() }
        if (musicLifecycleOwner.isInitialized()) closeSafely("musicLifecycle") { musicLifecycleOwner.value.close() }
    }

    private inline fun closeSafely(label: String, block: () -> Unit) {
        try {
            block()
        } catch (error: Exception) {
            Log.w(TAG, "Failed to close $label during application termination", error)
        }
    }

    private companion object {
        const val TAG = "CutoutApplication"
    }
}
