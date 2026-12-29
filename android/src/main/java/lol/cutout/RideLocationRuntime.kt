package lol.cutout

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import uniffi.cutout_mobile_ffi.MobilePhoneLocationFreshnessDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationReadbackDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationState
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreOutcomeDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationAcquisitionDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationAuthorizationDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationDemandDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationDemandReceipt
import uniffi.cutout_mobile_ffi.MobileRideMapLocationEnvironmentDto
import uniffi.cutout_mobile_ffi.locationAcquisitionMinimumIntervalMs
import java.util.concurrent.CopyOnWriteArrayList

/** Applies Rust-selected location acquisition to Android's native provider. */
class RideLocationRuntime(
    context: Context,
    private val rideMap: RideMapRuntime,
    private val isForegroundServiceActive: () -> Boolean,
) : AutoCloseable {
    private val appContext = context.applicationContext
    private val locationManager = appContext.getSystemService(LocationManager::class.java)
    private val thread = HandlerThread("CutoutRideLocation").apply {
        isDaemon = true
        start()
    }
    private val main = Handler(Looper.getMainLooper())
    private val phoneLocationState = MobilePhoneLocationState()
    private val stateLock = Any()
    private val acquisitionLock = Any()
    private val phoneSpeedObservers = CopyOnWriteArrayList<(MobilePhoneLocationReadbackDto) -> Unit>()
    @Volatile private var phoneSpeedReadback = phoneLocationState.currentReadbackAt(elapsedRealtimeMillis())
    private var cancelPhoneSpeedStaleTimer: Runnable? = null
    @Volatile private var nativeProviderUnavailable = false
    @Volatile private var lastAcquisition: MobileRideMapLocationAcquisitionDto? = null
    @Volatile private var nativeAuthorizationEvidence: MobileRideMapLocationAuthorizationDto? = null
    private var rideOpen = false
    private var active = false
    private val registeredProviders = mutableSetOf<String>()
    private var fineGranted = false
    private var coarseGranted = false
    private var closed = false
    private val presentationObservation = rideMap.observe { value ->
        val openNow = when (value.snapshot?.state) {
            MobileRideLifecycleStateDto.ACTIVE,
            MobileRideLifecycleStateDto.PAUSED,
            MobileRideLifecycleStateDto.INTERRUPTED -> true
            MobileRideLifecycleStateDto.DRAFT,
            MobileRideLifecycleStateDto.STOPPED,
            MobileRideLifecycleStateDto.DISCARDED,
            MobileRideLifecycleStateDto.SAVED,
            MobileRideLifecycleStateDto.IMPORTED,
            null -> false
        }
        val opened = synchronized(stateLock) {
            if (closed) return@observe
            val wasOpen = rideOpen
            rideOpen = openNow
            if (openNow && !wasOpen) {
                phoneLocationState.clear()
                true
            } else {
                false
            }
        }
        if (opened) {
            publishPhoneSpeedReadback()
        }
    }

    private val listener = object : LocationListener {
        override fun onLocationChanged(location: Location) {
            onLocationCallback(listOf(location))
        }

        override fun onProviderEnabled(provider: String) {
            nativeProviderUnavailable = false
            refreshEnvironment()
        }

        override fun onProviderDisabled(provider: String) {
            refreshEnvironment()
        }
    }

    /**
     * Supplies native permission history when Android reports no grant. The OS grant remains
     * authoritative whenever fine or coarse location access is actually present.
     */
    fun setAuthorizationEvidence(value: MobileRideMapLocationAuthorizationDto) {
        require(
            value == MobileRideMapLocationAuthorizationDto.NOT_DETERMINED ||
                value == MobileRideMapLocationAuthorizationDto.DENIED ||
                value == MobileRideMapLocationAuthorizationDto.RESTRICTED,
        ) { "Authorization evidence without an Android grant must be denied, restricted, or not determined" }
        nativeAuthorizationEvidence = value
        refreshEnvironment()
    }

    /** Read current OS evidence, ask Rust for the acquisition decision, then apply that decision. */
    fun refreshEnvironment(completed: ((Result<MobileRideMapLocationAcquisitionDto>) -> Unit)? = null) {
        val fine = hasPermission(Manifest.permission.ACCESS_FINE_LOCATION)
        val coarse = hasPermission(Manifest.permission.ACCESS_COARSE_LOCATION)
        val openRide = synchronized(stateLock) {
            if (closed) {
                completed?.invoke(Result.failure(IllegalStateException("Location runtime is closed")))
                return
            }
            fineGranted = fine
            coarseGranted = coarse
            rideOpen
        }
        val authorization = when {
            fine || coarse -> MobileRideMapLocationAuthorizationDto.WHEN_IN_USE
            else -> nativeAuthorizationEvidence ?: MobileRideMapLocationAuthorizationDto.NOT_DETERMINED
        }
        val servicesEnabled = try {
            locationManager?.isLocationEnabled == true
        } catch (_: SecurityException) {
            false
        }
        val serviceUnavailable = !isForegroundServiceActive() &&
            (openRide || lastAcquisition?.demand == MobileRideMapLocationDemandDto.RECORD)
        rideMap.refreshLocationDemand(
            MobileRideMapLocationEnvironmentDto(
                authorization, servicesEnabled, nativeProviderUnavailable || serviceUnavailable,
            ),
        ) { result ->
            result.onSuccess { acquisition ->
                if (acquisition.isCurrent()) {
                    lastAcquisition = acquisition.acquisition()
                    applyAcquisition(acquisition)
                }
            }
            completed?.invoke(result.map { it.acquisition() })
        }
    }

    /**
     * Platform callback adapter. No location is synthesized or dropped here; Rust receives the
     * original timestamp, coordinates, accuracy, speed and course evidence and owns admission.
     */
    fun onLocationCallback(
        locations: List<Location>,
        completed: ((Result<List<MobileRideMapCoreOutcomeDto>>) -> Unit)? = null,
    ) {
        val receiptMonotonic = elapsedRealtimeMillis()
        val receiptWallClock = System.currentTimeMillis().coerceAtLeast(0L).toULong()
        val samples = locations.map { location ->
            MobilePhoneLocationSampleDto(
                wallClockUnixMs = if (location.time > 0L) location.time.toULong() else 0UL,
                sourceTimestampUnixSeconds = location.time.toDouble() / 1_000.0,
                latitudeDegrees = location.latitude,
                longitudeDegrees = location.longitude,
                altitudeMeters = location.altitude,
                horizontalAccuracyMeters = location.accuracy.toDouble().takeIf { location.hasAccuracy() },
                verticalAccuracyMeters = if (location.hasVerticalAccuracy()) location.verticalAccuracyMeters.toDouble() else null,
                speedMetersPerSecond = location.speed.toDouble().takeIf { location.hasSpeed() },
                speedAccuracyMetersPerSecond = if (location.hasSpeedAccuracy()) location.speedAccuracyMetersPerSecond.toDouble() else null,
                courseDegrees = location.bearing.toDouble().takeIf { location.hasBearing() },
                courseAccuracyDegrees = if (location.hasBearingAccuracy()) location.bearingAccuracyDegrees.toDouble() else null,
            )
        }
        // Keep the dashboard readback independent from route-point admission. A stationary
        // sample may be useful as a GPS speed readout even when Rust records no distance point.
        val acceptedSamples = synchronized(stateLock) {
            if (closed) return@synchronized false
            samples.forEach { phoneLocationState.ingestAt(it, receiptMonotonic) }
            true
        }
        if (!acceptedSamples) {
            completed?.invoke(Result.failure(IllegalStateException("Location runtime is closed")))
            return
        }
        if (samples.isNotEmpty()) publishPhoneSpeedReadback()
        rideMap.submitLocationCallback(samples, receiptMonotonic, receiptWallClock) { result ->
            if (result.isFailure) rideMap.reportLocationFailure(result.exceptionOrNull()?.message ?: "Location sample was not recorded")
            completed?.invoke(result)
        }
    }

    /** Observe normalized phone speed without substituting the wheel-selected Ride speed. */
    fun observePhoneSpeed(observer: (MobilePhoneLocationReadbackDto) -> Unit): AutoCloseable {
        phoneSpeedObservers += observer
        main.post {
            if (!synchronized(stateLock) { closed } && observer in phoneSpeedObservers) observer(phoneSpeedReadback)
        }
        return AutoCloseable { phoneSpeedObservers -= observer }
    }

    private fun publishPhoneSpeedReadback() {
        main.post {
            val readback = synchronized(stateLock) {
                if (closed) return@post
                cancelPhoneSpeedStaleTimer?.let(main::removeCallbacks)
                cancelPhoneSpeedStaleTimer = null
                val nextReadback = phoneLocationState.currentReadbackAt(elapsedRealtimeMillis())
                phoneSpeedReadback = nextReadback
                val receivedAt = nextReadback.receivedAtMonotonicMs
                if (nextReadback.freshness == MobilePhoneLocationFreshnessDto.FRESH && receivedAt != null) {
                    val staleAt = receivedAt + nextReadback.staleAfterMs + 1UL
                    val now = elapsedRealtimeMillis()
                    val delay = (staleAt - minOf(staleAt, now)).coerceAtLeast(1UL)
                        .coerceAtMost(Long.MAX_VALUE.toULong())
                        .toLong()
                    val timer = Runnable { publishPhoneSpeedReadback() }
                    cancelPhoneSpeedStaleTimer = timer
                    main.postDelayed(timer, delay)
                }
                nextReadback
            }
            phoneSpeedObservers.forEach { it(readback) }
        }
    }

    private fun applyAcquisition(receipt: MobileRideMapLocationDemandReceipt) {
        synchronized(acquisitionLock) {
            if (!receipt.isCurrent()) return
            val acquisition = receipt.acquisition()
            val (isClosed, isActive, grants) = synchronized(stateLock) {
                Triple(closed, active, fineGranted to coarseGranted)
            }
            if (isClosed) return
            val shouldRun = acquisition.demand == MobileRideMapLocationDemandDto.RECORD &&
                isForegroundServiceActive() && (grants.first || grants.second)
            if (!shouldRun) {
                stopProvidersLocked()
                return
            }
            try {
                val manager = locationManager ?: throw IllegalArgumentException("Android location service is unavailable")
                val desiredProviders = buildSet {
                    if (grants.first && manager.isProviderEnabled(LocationManager.GPS_PROVIDER)) {
                        add(LocationManager.GPS_PROVIDER)
                    }
                    if (manager.isProviderEnabled(LocationManager.NETWORK_PROVIDER)) {
                        add(LocationManager.NETWORK_PROVIDER)
                    }
                }
                if (desiredProviders.isEmpty()) throw IllegalArgumentException("No Android location provider is enabled")
                if ((registeredProviders - desiredProviders).isNotEmpty()) {
                    stopProvidersLocked()
                }
                val toRegister = desiredProviders - registeredProviders
                if (toRegister.isEmpty() && isActive) return
                for (provider in toRegister) {
                    manager.requestLocationUpdates(provider, locationIntervalMs(), 0f, listener, thread.looper)
                    registeredProviders += provider
                    synchronized(stateLock) { active = true }
                }
                nativeProviderUnavailable = false
                rideMap.reportLocationFailure(null)
            } catch (error: SecurityException) {
                stopProvidersLocked()
                nativeProviderUnavailable = true
                rideMap.reportLocationFailure(error.message ?: "Location permission is unavailable")
                forwardUnavailableEnvironment()
            } catch (error: IllegalArgumentException) {
                stopProvidersLocked()
                nativeProviderUnavailable = true
                rideMap.reportLocationFailure(error.message ?: "Android location provider is unavailable")
                forwardUnavailableEnvironment()
            }
        }
    }

    private fun stopProviders() {
        synchronized(acquisitionLock) {
            stopProvidersLocked()
        }
    }

    private fun stopProvidersLocked() {
        if (!synchronized(stateLock) { active }) return
        try {
            locationManager?.removeUpdates(listener)
        } catch (error: SecurityException) {
            rideMap.reportLocationFailure(error.message ?: "Location updates could not be stopped")
        }
        registeredProviders.clear()
        synchronized(stateLock) { active = false }
    }

    private fun hasPermission(permission: String): Boolean =
        appContext.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    private fun forwardUnavailableEnvironment() {
        if (synchronized(stateLock) { closed }) return
        val authorization = when {
            hasPermission(Manifest.permission.ACCESS_FINE_LOCATION) ||
                hasPermission(Manifest.permission.ACCESS_COARSE_LOCATION) ->
                MobileRideMapLocationAuthorizationDto.WHEN_IN_USE
            else -> nativeAuthorizationEvidence ?: MobileRideMapLocationAuthorizationDto.NOT_DETERMINED
        }
        val servicesEnabled = try {
            locationManager?.isLocationEnabled == true
        } catch (_: SecurityException) {
            false
        }
        rideMap.refreshLocationDemand(
            MobileRideMapLocationEnvironmentDto(authorization, servicesEnabled, true),
        ) { result ->
            result.onSuccess { receipt ->
                if (receipt.isCurrent()) lastAcquisition = receipt.acquisition()
            }
        }
    }

    private fun elapsedRealtimeMillis(): ULong =
        SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()

    override fun close() {
        synchronized(stateLock) {
            if (closed) return
            closed = true
            cancelPhoneSpeedStaleTimer?.let(main::removeCallbacks)
            cancelPhoneSpeedStaleTimer = null
        }
        main.removeCallbacksAndMessages(null)
        phoneSpeedObservers.clear()
        stopProviders()
        presentationObservation.close()
        synchronized(stateLock) {
            phoneLocationState.close()
        }
        thread.quitSafely()
    }

    private fun locationIntervalMs(): Long = locationAcquisitionMinimumIntervalMs().toLong()
}
