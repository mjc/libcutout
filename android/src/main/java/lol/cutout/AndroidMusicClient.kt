package lol.cutout

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.net.Uri
import uniffi.cutout_mobile_ffi.MobileMusicCapabilitiesDto
import uniffi.cutout_mobile_ffi.MobileMusicCommandDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto
import uniffi.cutout_mobile_ffi.MobileMusicItemDto
import uniffi.cutout_mobile_ffi.MobileMusicMonitorId
import uniffi.cutout_mobile_ffi.MobileMusicObservationAdmission
import uniffi.cutout_mobile_ffi.MobileMusicObservationContext
import uniffi.cutout_mobile_ffi.MobileMusicObservationLease
import uniffi.cutout_mobile_ffi.MobileMusicObservationLeaseState
import uniffi.cutout_mobile_ffi.MobileMusicObservationRequest
import uniffi.cutout_mobile_ffi.MobileMusicPlaybackStateDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderLifecycle
import uniffi.cutout_mobile_ffi.MobileMusicProviderMonitorRequest
import uniffi.cutout_mobile_ffi.MobileMusicProviderMonitorStart
import uniffi.cutout_mobile_ffi.MobileMusicProviderSessionId
import uniffi.cutout_mobile_ffi.MobileMusicSnapshotDto
import uniffi.cutout_mobile_ffi.MobileMusicTimelineOutcomeDto
import uniffi.cutout_mobile_ffi.MobileMusicTimelineRecordResultDto
import uniffi.cutout_mobile_ffi.MobileMusicTransportOutcome
import uniffi.cutout_mobile_ffi.MobileMusicTransportOwner
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCore
import uniffi.cutout_mobile_ffi.MobileRideMapMusicCommand
import uniffi.cutout_mobile_ffi.MobileRideMapMusicHistoryCommand
import uniffi.cutout_mobile_ffi.MobileRideMapMusicHistoryPollDto
import uniffi.cutout_mobile_ffi.MobileRideMapMusicPollDto
import uniffi.cutout_mobile_ffi.MobileRideMapMusicWriteCommand
import uniffi.cutout_mobile_ffi.MobileRideMapMusicWritePollDto
import uniffi.cutout_mobile_ffi.MobileSoundCloudCommand
import uniffi.cutout_mobile_ffi.MobileSoundCloudCommandAdmission
import uniffi.cutout_mobile_ffi.androidMediaPlaybackState
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyOwner
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyCommitStatus
import uniffi.cutout_mobile_ffi.musicObservationGapSnapshot
import uniffi.cutout_mobile_ffi.musicPreferencesFromStorage
import uniffi.cutout_mobile_ffi.musicSpotifyMonitoringOptOutFromStorage
import java.io.Closeable
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicReference
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.ConcurrentHashMap

data class AndroidMusicPresentation(
    val selectedProvider: MobileMusicProviderDto = MobileMusicProviderDto.APPLE_MUSIC,
    val snapshot: MobileMusicSnapshotDto? = null,
    val listenerAccessGranted: Boolean = false,
    val error: String? = null,
    val artwork: Bitmap? = null,
    val historyPolicy: MobileMusicHistoryPolicyDto = MobileMusicHistoryPolicyDto.DISABLED,
    val history: MobileMusicHistoryDto? = null,
    val historyError: String? = null,
    val lastRecordedSequence: ULong? = null,
    val spotifyDisconnectPending: Boolean = false,
    val spotifyDisconnectError: String? = null,
)

/** Receives lifecycle notifications from the OS-managed notification-listener service. */
object AndroidMusicSessionBridge {
    private val listeners = CopyOnWriteArrayList<() -> Unit>()
    fun addListener(listener: () -> Unit): Closeable {
        listeners += listener
        return Closeable { listeners -= listener }
    }
    internal fun notifySessionsChanged() = listeners.forEach { it() }
}

/**
 * Platform media-session adapter. It consumes only sessions exposed by Android after the user
 * enables notification-listener access. Rust canonicalizes observations and admits commands.
 */
class AndroidMusicClient(
    context: Context,
    private val lifecycle: MobileMusicProviderLifecycle,
    private val rides: RideMapRuntime,
    private val onPresentation: (AndroidMusicPresentation) -> Unit = {},
) : Closeable, RideMapStopAdmissionFence {
    private val appContext = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val artworkWorker = ThreadPoolExecutor(
        1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(1),
        { task -> Thread(task, "CutoutMusicArtwork").apply { isDaemon = true } },
        ThreadPoolExecutor.DiscardOldestPolicy(),
    )
    private val artworkRequest = AtomicLong(0)
    // Native callbacks are admitted before entering this FIFO. Core work is serialized through
    // RideMapRuntime; this worker only waits for each lease and polls asynchronous receipts.
    private val observationWorker = ThreadPoolExecutor(
        1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(32),
        { task -> Thread(task, "CutoutMusicObservation").apply { isDaemon = true } },
        ThreadPoolExecutor.AbortPolicy(),
    )
    private val historyWorker = ThreadPoolExecutor(
        1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(8),
        { task -> Thread(task, "CutoutMusicHistory").apply { isDaemon = true } },
        ThreadPoolExecutor.AbortPolicy(),
    )
    private val queuedObservations = AtomicLong(0)
    private val observationLeases = ConcurrentHashMap<MobileMusicObservationRequest, MobileMusicObservationLease>()
    private val manager = appContext.getSystemService(MediaSessionManager::class.java)
    private val notificationListener = ComponentName(appContext, AndroidMusicNotificationListenerService::class.java)
    private val preferences = appContext.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)
    private val observers = CopyOnWriteArrayList<(AndroidMusicPresentation) -> Unit>()
    private val bridgeObservation = AndroidMusicSessionBridge.addListener { main.post { refreshSessions() } }
    private var activeSessionListener: MediaSessionManager.OnActiveSessionsChangedListener? = null
    private var currentController: MediaController? = null
    private var currentControllerCallback: MediaController.Callback? = null
    private var providerGeneration: MobileMusicProviderSessionId? = null
    private var soundCloudCommand: ((MobileSoundCloudCommand, (Result<Unit>) -> Unit) -> Unit)? = null
    private var soundCloudStop: (() -> Unit)? = null
    private var soundCloudObservation: Closeable? = null
    private var soundCloudSnapshot: (() -> MobileMusicSnapshotDto)? = null
    private var soundCloudError: (() -> String?)? = null
    private var monitorGeneration: MobileMusicMonitorId? = null
    private val initialLegacyProvider = preferences.getString(PROVIDER_KEY, null)
    private val initialLegacySpotifyOptOut = if (preferences.contains(SPOTIFY_MONITORING_OPT_OUT_KEY)) {
        preferences.getBoolean(SPOTIFY_MONITORING_OPT_OUT_KEY, false)
    } else {
        null
    }
    private val initialPreferences = musicPreferencesFromStorage(initialLegacyProvider, null)
    private var selectedProvider = initialPreferences.provider
    private var selectedProviderRevision = 0L
    private var spotifyMonitoringOptOut = musicSpotifyMonitoringOptOutFromStorage(initialLegacySpotifyOptOut)
    private var spotifyOptOutRevision = 0L
    private var spotifyOptOutLoaded = false
    @Volatile private var historyPolicyOwner: MobileMusicHistoryPolicyOwner? = null
    @Volatile private var latestHistoryPolicyRequestId = 0uL
    private var spotifyHistoryReadbackRevision = 0L
    @Volatile var latestPresentation = AndroidMusicPresentation(
        selectedProvider = selectedProvider,
        historyPolicy = MobileMusicHistoryPolicyDto.DISABLED,
    )
        private set
    @Volatile private var closed = false
    @Volatile private var acceptingObservations = true
    @Volatile private var observationLifecycleReady = false

    init {
        val legacyHistoryPolicy = preferences.getString(HISTORY_POLICY_KEY, null)
        val initProviderRevision = selectedProviderRevision
        val initOptOutRevision = spotifyOptOutRevision
        rides.withDatabase({ database ->
            val owner = MobileMusicHistoryPolicyOwner(database, legacyHistoryPolicy)
            val providerPref = database.resolveMusicSelectedProvider(initialLegacyProvider)
            val optOutPref = database.resolveSpotifyMonitoringOptOut(initialLegacySpotifyOptOut)
            Triple(owner, providerPref, optOutPref)
        }) { result ->
            result.onSuccess { (owner, providerPref, optOutPref) ->
                historyPolicyOwner = owner
                val editor = preferences.edit().remove(HISTORY_POLICY_KEY)
                if (providerPref.clearLegacyKey) editor.remove(PROVIDER_KEY)
                if (optOutPref.clearLegacyKey) editor.remove(SPOTIFY_MONITORING_OPT_OUT_KEY)
                editor.apply()
                rides.setMusicHistoryPolicyOwner(owner)
                if (selectedProviderRevision == initProviderRevision) {
                    selectedProvider = providerPref.provider
                }
                if (spotifyOptOutRevision == initOptOutRevision) {
                    spotifyMonitoringOptOut = optOutPref.optedOut
                }
                spotifyOptOutLoaded = true
                publish(latestPresentation.copy(
                    selectedProvider = selectedProvider,
                    historyPolicy = owner.snapshot().policy,
                ))
                if (!closed && observationLifecycleReady) refreshSessions()
            }.onFailure { error ->
                publish(latestPresentation.copy(historyError = error.message ?: error.toString()))
            }
        }
    }

    fun observe(observer: (AndroidMusicPresentation) -> Unit): Closeable {
        observers += observer
        main.post { if (observer in observers) observer(latestPresentation) }
        return Closeable { observers -= observer }
    }

    /** Opens Android's system page only after an explicit user action. */
    fun notificationListenerSettingsIntent(): Intent =
        Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    fun hasNotificationListenerAccess(): Boolean {
        val enabled = Settings.Secure.getString(appContext.contentResolver, "enabled_notification_listeners")
            ?: return false
        return enabled.split(':').any { flattened ->
            val component = ComponentName.unflattenFromString(flattened)
            component == notificationListener
        }
    }

    /** Provider choice is an explicit app preference; it never launches that provider. */
    fun selectProvider(provider: MobileMusicProviderDto) {
        if (selectedProvider == provider) return
        val previousProvider = selectedProvider
        selectedProvider = provider
        val revision = ++selectedProviderRevision
        rides.withDatabase({ database ->
            database.saveMusicSelectedProvider(provider)
        }) { result ->
            result.onFailure { error ->
                if (revision == selectedProviderRevision) {
                    publish(latestPresentation.copy(historyError = error.message ?: error.toString()))
                }
            }
        }
        if (previousProvider == MobileMusicProviderDto.SOUND_CLOUD && provider != MobileMusicProviderDto.SOUND_CLOUD) {
            soundCloudStop?.invoke()
        }
        if (previousProvider == MobileMusicProviderDto.SPOTIFY && provider != MobileMusicProviderDto.SPOTIFY) {
            acceptingObservations = true
        }
        retireProvider()
        publish(latestPresentation.copy(selectedProvider = provider, snapshot = null, artwork = null, error = null,
            listenerAccessGranted = hasNotificationListenerAccess()))
        if (provider == MobileMusicProviderDto.SOUND_CLOUD || hasNotificationListenerAccess()) refreshSessions()
    }

    /** Re-enables Android media-session observation for the chosen provider. This does not
     * authorize a provider account; Android exposes its own authenticated MediaSession. */
    fun connectOrRetrySelectedProvider() {
        main.post {
            if (selectedProvider == MobileMusicProviderDto.SPOTIFY) {
                spotifyMonitoringOptOut = false
                val revision = ++spotifyOptOutRevision
                rides.withDatabase({ database ->
                    database.saveSpotifyMonitoringOptOut(false)
                }) { result ->
                    result.onFailure { error ->
                        if (revision == spotifyOptOutRevision) {
                            publish(latestPresentation.copy(spotifyDisconnectError = error.message ?: error.toString()))
                        }
                    }
                }
                resumeObservations()
            }
            publish(latestPresentation.copy(error = null, spotifyDisconnectError = null))
            refreshSessions()
            refreshHistory()
        }
    }

    /** Explicit Android equivalent of Swift's provider open action. */
    fun openProviderFromSettings(completed: (Result<Unit>) -> Unit = {}) = openSelectedProvider(completed)

    /** Publishes SoundCloud's Rust presentation projection to the shared compact player only. */
    fun presentSoundCloudSnapshot(snapshot: MobileMusicSnapshotDto, error: String? = null) {
        main.post {
            if (selectedProvider == MobileMusicProviderDto.SOUND_CLOUD && !closed) {
                publish(latestPresentation.copy(snapshot = snapshot, artwork = null, error = error))
            }
        }
    }

    /** Joins the app-owned native SoundCloud player to the existing compact presentation. */
    fun bindSoundCloudPlayer(player: AndroidSoundCloudPlayer) {
        soundCloudObservation?.close()
        soundCloudSnapshot = player::musicSnapshot
        soundCloudError = { player.latest.error }
        soundCloudStop = player::stop
        soundCloudCommand = { command, completed ->
            player.command(command, completed)
        }
        soundCloudObservation = player.observe { value ->
            presentSoundCloudSnapshot(player.musicSnapshot(), value.error)
        }
    }

    /** Opts out of Spotify observation, retires its callbacks, then deletes Spotify ride history
     * through the shared Rust database owner. A failed deletion remains visible and retryable. */
    fun disconnectSpotify(completed: (Result<Unit>) -> Unit = {}) {
        main.post {
            val optingOut = selectedProvider == MobileMusicProviderDto.SPOTIFY
            if (optingOut) {
                spotifyMonitoringOptOut = true
                ++spotifyOptOutRevision
                spotifyHistoryReadbackRevision++
                stopMonitoring()
                retireProvider()
                publish(latestPresentation.copy(
                    snapshot = null,
                    artwork = null,
                    error = null,
                    spotifyDisconnectPending = true,
                    spotifyDisconnectError = null,
                ))
                acceptingObservations = false
            }
            val deleteHistory: () -> Unit = {
                drainObservations { drained ->
                    if (drained.isFailure) {
                        finishSpotifyDisconnect(drained, completed)
                        return@drainObservations
                    }
                    rides.withCore({ core -> core.deleteSpotifyMusicHistory() }) { result ->
                        finishSpotifyDisconnect(result, completed)
                    }
                }
            }
            if (optingOut) {
                rides.withDatabase({ database ->
                    database.saveSpotifyMonitoringOptOut(true)
                }) { optOutResult ->
                    if (optOutResult.isFailure) {
                        finishSpotifyDisconnect(optOutResult.map { }, completed)
                    } else {
                        deleteHistory()
                    }
                }
            } else {
                deleteHistory()
            }
        }
    }

    private fun finishSpotifyDisconnect(result: Result<Unit>, completed: (Result<Unit>) -> Unit) {
        result.onSuccess {
            spotifyHistoryReadbackRevision++
            publish(latestPresentation.copy(
                spotifyDisconnectPending = false,
                spotifyDisconnectError = null,
                historyError = null,
                history = latestPresentation.history?.copy(events = latestPresentation.history?.events.orEmpty().filter {
                    it.provider != MobileMusicProviderDto.SPOTIFY
                }),
            ))
            if (selectedProvider != MobileMusicProviderDto.SPOTIFY) {
                acceptingObservations = true
                refreshHistory()
            }
            completed(Result.success(Unit))
        }.onFailure { error ->
            if (selectedProvider != MobileMusicProviderDto.SPOTIFY) acceptingObservations = true
            publish(latestPresentation.copy(
                spotifyDisconnectPending = false,
                spotifyDisconnectError = error.message ?: error.toString(),
                historyError = error.message ?: error.toString(),
            ))
            completed(Result.failure(error))
        }
    }

    /** The persisted Swift-equivalent preference used for rides created in the future. */
    fun historyPolicyForNewRide(): MobileMusicHistoryPolicyDto =
        historyPolicyOwner?.snapshot()?.policy ?: MobileMusicHistoryPolicyDto.DISABLED

    /** Call only after RideMapRuntime.bindMusicObservationLifecycle has completed successfully. */
    fun markObservationLifecycleReady() {
        val ready = {
            observationLifecycleReady = true
            refreshSessions()
        }
        if (Looper.myLooper() == main.looper) ready() else main.post(ready)
    }

    /** Refreshes active-ride privacy policy and its authoritative timeline from Rust/SQLite. */
    fun refreshHistory() {
        val revision = ++spotifyHistoryReadbackRevision
        rides.withCore({ core ->
            val snapshot = core.currentSnapshot(SystemClock.elapsedRealtime().toULong())
            val active = snapshot?.state == MobileRideLifecycleStateDto.ACTIVE ||
                snapshot?.state == MobileRideLifecycleStateDto.PAUSED
            val policy = if (active) core.currentMusicHistoryPolicy() else historyPolicyForNewRide()
            val command = if (active) core.beginCurrentMusicHistory() else null
            policy to command
        }) { result ->
            result.onSuccess { (policy, command) ->
                if (command == null) {
                    if (revision == spotifyHistoryReadbackRevision) publish(latestPresentation.copy(historyPolicy = policy, history = null, historyError = null))
                } else pollHistory(command, policy, revision)
            }.onFailure { error ->
                if (revision == spotifyHistoryReadbackRevision) publish(latestPresentation.copy(historyError = error.message ?: error.toString()))
            }
        }
    }

    /** Persists the default for future rides; if a ride is open, Rust commits its active policy. */
    fun setHistoryPolicy(policy: MobileMusicHistoryPolicyDto, completed: (Result<Unit>) -> Unit = {}) {
        main.post {
            if (closed) {
                completed(Result.failure(IllegalStateException("Music client is closed")))
                return@post
            }
            val owner = historyPolicyOwner
            if (owner == null) {
                completed(Result.failure(IllegalStateException("Music history preference is not ready")))
                return@post
            }
            val request = owner.beginUpdate(policy)
            latestHistoryPolicyRequestId = request.requestId
            publish(latestPresentation.copy(historyPolicy = policy, historyError = null))
            rides.withDatabase({ owner.commitUpdate(request.requestId) }) { result ->
                result.onSuccess { reconciliation ->
                    if (request.requestId != latestHistoryPolicyRequestId) {
                        completed(Result.success(Unit))
                        return@onSuccess
                    }
                    val current = reconciliation.current.policy
                    when (val status = reconciliation.status) {
                        MobileMusicHistoryPolicyCommitStatus.Committed -> {
                            rides.setMusicHistoryPolicyOwner(owner)
                            rides.withCore({ core ->
                                val snapshot = core.currentSnapshot(SystemClock.elapsedRealtime().toULong())
                                if (snapshot == null || snapshot.state != MobileRideLifecycleStateDto.ACTIVE &&
                                    snapshot.state != MobileRideLifecycleStateDto.PAUSED
                                ) null else core.beginSetMusicHistoryPolicy(policy)
                            }) { activeResult ->
                                activeResult.onSuccess { command ->
                                    if (command == null) {
                                        if (request.requestId == latestHistoryPolicyRequestId) {
                                            publish(latestPresentation.copy(historyPolicy = current, historyError = null))
                                        }
                                        completed(Result.success(Unit))
                                    } else pollWrite(command) { write ->
                                        write.onSuccess {
                                            if (request.requestId == latestHistoryPolicyRequestId) {
                                                publish(latestPresentation.copy(historyPolicy = current, historyError = null))
                                                refreshHistory()
                                            }
                                            completed(Result.success(Unit))
                                        }.onFailure { error ->
                                            if (request.requestId == latestHistoryPolicyRequestId) {
                                                publish(latestPresentation.copy(historyPolicy = current, historyError = error.message ?: error.toString()))
                                            }
                                            completed(Result.failure(error))
                                        }
                                    }
                                }.onFailure { error ->
                                    if (request.requestId == latestHistoryPolicyRequestId) {
                                        publish(latestPresentation.copy(historyPolicy = current, historyError = error.message ?: error.toString()))
                                    }
                                    completed(Result.failure(error))
                                }
                            }
                        }
                        MobileMusicHistoryPolicyCommitStatus.Superseded -> {
                            publish(latestPresentation.copy(historyPolicy = current))
                            completed(Result.success(Unit))
                        }
                        is MobileMusicHistoryPolicyCommitStatus.Failed -> {
                            publish(latestPresentation.copy(historyPolicy = current, historyError = status.message))
                            completed(Result.failure(IllegalStateException(status.message)))
                        }
                    }
                }.onFailure { error ->
                    if (request.requestId == latestHistoryPolicyRequestId) {
                        publish(latestPresentation.copy(historyPolicy = owner.snapshot().policy, historyError = error.message ?: error.toString()))
                    }
                    completed(Result.failure(error))
                }
            }
        }
    }

    /** Deletes active-ride music history only after Rust reports durable completion. */
    fun deleteCurrentHistory(completed: (Result<Unit>) -> Unit = {}) {
        rides.withCore({ it.beginDeleteCurrentMusicHistory() }) { result ->
            result.onSuccess { command ->
                pollWrite(command) { write ->
                    write.onSuccess {
                        refreshHistory()
                        completed(Result.success(Unit))
                    }.onFailure { error ->
                        publish(latestPresentation.copy(historyError = error.message ?: error.toString()))
                        completed(Result.failure(error))
                    }
                }
            }.onFailure { error ->
                publish(latestPresentation.copy(historyError = error.message ?: error.toString()))
                completed(Result.failure(error))
            }
        }
    }

    /** Runs [completed] after every callback admitted before this call has settled in Rust. */
    fun drainObservations(completed: () -> Unit) {
        drainObservations { result -> if (result.isSuccess) completed() }
    }

    fun drainObservations(completed: (Result<Unit>) -> Unit) {
        try {
            observationWorker.execute { main.post { completed(Result.success(Unit)) } }
        } catch (_: RuntimeException) {
            // A rejected barrier means the owner is closing; do not claim pending work settled.
            main.post {
                val error = IllegalStateException(appContext.getString(R.string.music_observation_failed))
                publish(latestPresentation.copy(error = error.message))
                completed(Result.failure(error))
            }
        }
    }

    /** Freezes callback admission and drains the accepted FIFO before a ride Stop is submitted. */
    fun prepareStopAfterObservations(completed: () -> Unit) {
        val prepare = {
            acceptingObservations = false
            drainObservations(completed)
        }
        if (Looper.myLooper() == main.looper) prepare() else main.post(prepare)
    }

    override fun beforeRideStop(proceed: () -> Unit) = prepareStopAfterObservations(proceed)

    override fun onRideStopFailed() = resumeObservations()

    override fun onRideRecordingActive() = resumeObservations()

    /** Reopens callback admission after a failed Stop or a new/resumed recording. */
    fun resumeObservations() {
        if (Looper.myLooper() == main.looper) acceptingObservations = true
        else main.post { acceptingObservations = true }
    }

    /**
     * Suspends provider work when the activity is no longer visible.
     * An active session records the shared disconnected observation before the session detaches.
     * Call [sceneDidBecomeActive] before [refreshSessions] once the activity is visible again.
     */
    fun sceneDidEnterBackground() {
        val enter = {
            if (!closed) {
                val lastItem = latestPresentation.snapshot?.item
                val suspension = lifecycle.suspend()
                activeSessionListener?.let { listener ->
                    runCatching { manager?.removeOnActiveSessionsChangedListener(listener) }
                }
                activeSessionListener = null
                monitorGeneration = null
                detachSession()
                if (suspension.observationGap) {
                    musicObservationGapSnapshot(
                        selectedProvider,
                        lastItem,
                        SystemClock.elapsedRealtime().toULong(),
                    )?.let { snapshot -> enqueueObservation(snapshot, null) }
                }
            }
        }
        if (Looper.myLooper() == main.looper) enter() else main.post(enter)
    }

    /** Restores foreground monitoring intent after the activity is visible again. */
    fun sceneDidBecomeActive() {
        val resumeScene = {
            if (!closed) lifecycle.resume()
        }
        if (Looper.myLooper() == main.looper) resumeScene() else main.post(resumeScene)
    }

    /** Called after the user enables access or returns from system Settings. */
    fun refreshSessions() {
        if (closed) return
        if (selectedProvider == MobileMusicProviderDto.SOUND_CLOUD) {
            if (monitorGeneration != null) stopMonitoring()
            detachSession()
            publish(newPresentation(null, hasNotificationListenerAccess()).copy(
                snapshot = soundCloudSnapshot?.invoke(),
                error = soundCloudError?.invoke(),
            ))
            return
        }
        if (!observationLifecycleReady) return
        val hasAccess = hasNotificationListenerAccess()
        if (!hasAccess) {
            stopMonitoring()
            detachSession()
            publish(newPresentation(null, false, appContext.getString(R.string.music_access_required)))
            return
        }
        if (selectedProvider == MobileMusicProviderDto.SPOTIFY) {
            if (!spotifyOptOutLoaded && spotifyOptOutRevision == 0L) return
            if (spotifyMonitoringOptOut) {
                stopMonitoring()
                detachSession()
                publish(newPresentation(null, true))
                return
            }
        }
        if (monitorGeneration == null) startMonitoring()
        try {
            val sessions = manager?.getActiveSessions(notificationListener).orEmpty()
            val matching = sessions.firstOrNull { providerForPackage(it.packageName) == selectedProvider }
            attachSession(matching)
        } catch (error: SecurityException) {
            detachSession()
            publish(newPresentation(null, false, error.message ?: appContext.getString(R.string.music_access_required)))
        } catch (error: RuntimeException) {
            detachSession()
            publish(newPresentation(null, true, error.message ?: appContext.getString(R.string.music_session_unavailable)))
        }
    }

    private fun startMonitoring() {
        if (!observationLifecycleReady || monitorGeneration != null || !hasNotificationListenerAccess()) return
        lifecycle.requestMonitor(MobileMusicProviderMonitorRequest.OBSERVE)
        val effect = lifecycle.beginMonitor() ?: return
        if (effect.start != MobileMusicProviderMonitorStart.OBSERVE) {
            lifecycle.finishMonitor(effect.generation)
            return
        }
        monitorGeneration = effect.generation
        val listener = MediaSessionManager.OnActiveSessionsChangedListener { main.post { refreshSessions() } }
        activeSessionListener = listener
        try {
            manager?.addOnActiveSessionsChangedListener(listener, notificationListener, Handler(main.looper))
            refreshSessionsWithoutStarting()
        } catch (_: SecurityException) {
            lifecycle.finishMonitor(effect.generation)
            monitorGeneration = null
            publish(newPresentation(null, false, appContext.getString(R.string.music_access_required)))
        }
    }

    private fun refreshSessionsWithoutStarting() {
        try {
            val sessions = manager?.getActiveSessions(notificationListener).orEmpty()
            attachSession(sessions.firstOrNull { providerForPackage(it.packageName) == selectedProvider })
        } catch (_: SecurityException) {
            publish(newPresentation(null, false, appContext.getString(R.string.music_access_required)))
        }
    }

    private fun attachSession(controller: MediaController?) {
        if (currentController?.sessionToken == controller?.sessionToken) {
            controller?.let(::observeController)
            return
        }
        detachSession()
        if (controller == null) {
            publish(newPresentation(unavailableSnapshot(), true, appContext.getString(R.string.music_no_active_session)))
            return
        }
        currentController = controller
        providerGeneration = lifecycle.beginProviderSession()
        val callback = object : MediaController.Callback() {
            override fun onMetadataChanged(metadata: MediaMetadata?) = observeController(controller)
            override fun onPlaybackStateChanged(state: PlaybackState?) = observeController(controller)
            override fun onSessionDestroyed() {
                main.post { if (currentController === controller) refreshSessions() }
            }
        }
        currentControllerCallback = callback
        try {
            controller.registerCallback(callback, Handler(main.looper))
            observeController(controller)
        } catch (error: RuntimeException) {
            detachSession()
            publish(newPresentation(null, true, error.message ?: appContext.getString(R.string.music_session_unavailable)))
        }
    }

    private fun observeController(controller: MediaController) {
        if (!acceptingObservations || currentController !== controller || providerForPackage(controller.packageName) != selectedProvider) return
        val snapshot = project(controller)
        val metadata = controller.metadata
        val immediateArtwork = boundedArtwork(metadata)
        enqueueObservation(snapshot, immediateArtwork) {
            if (immediateArtwork == null) loadArtworkUri(controller, metadata)
        }
    }

    private fun enqueueObservation(
        snapshot: MobileMusicSnapshotDto,
        artwork: Bitmap?,
        onAdmitted: () -> Unit = {},
    ) {
        if (closed || !acceptingObservations) return
        val wallClockAtMs = System.currentTimeMillis().toULong()
        val request = lifecycle.beginMusicObservation()
        when (val admission = request.admission()) {
            is MobileMusicObservationAdmission.Admitted -> {
                queuedObservations.incrementAndGet()
                observationLeases[request] = admission.lease
                try {
                    observationWorker.execute {
                        try {
                            processObservation(request, admission.lease, snapshot, artwork, wallClockAtMs)
                        } catch (error: Exception) {
                            request.failRequiredEffects()
                            main.post {
                                publish(latestPresentation.copy(
                                    error = error.message ?: appContext.getString(R.string.music_observation_failed),
                                ))
                            }
                        } finally {
                            observationLeases.remove(request)
                            admission.lease.release()
                            request.release()
                            request.close()
                            queuedObservations.decrementAndGet()
                        }
                    }
                } catch (error: RuntimeException) {
                    observationLeases.remove(request)
                    admission.lease.release()
                    request.failRequiredEffects()
                    request.release()
                    request.close()
                    queuedObservations.decrementAndGet()
                    publish(latestPresentation.copy(error = appContext.getString(R.string.music_observation_failed)))
                }
                onAdmitted()
            }
            MobileMusicObservationAdmission.Full -> {
                request.close()
                publish(latestPresentation.copy(error = appContext.getString(R.string.music_observation_queue_full)))
            }
            MobileMusicObservationAdmission.Exhausted -> {
                request.close()
                publish(latestPresentation.copy(error = appContext.getString(R.string.music_observation_failed)))
            }
        }
    }

    /** Performs Swift's admitted-player, ride-context, classified-history and receipt sequence. */
    private fun processObservation(
        request: MobileMusicObservationRequest,
        lease: MobileMusicObservationLease,
        source: MobileMusicSnapshotDto,
        artwork: Bitmap?,
        wallClockAtMs: ULong,
    ) {
        while (request.isCurrent() && lease.state() == MobileMusicObservationLeaseState.PENDING) {
            Thread.sleep(OBSERVATION_POLL_INTERVAL_MS)
        }
        if (!request.isCurrent() || lease.state() != MobileMusicObservationLeaseState.READY) return
        val canonical = lifecycle.observeAdmittedPlayer(lease, source)
        if (canonical != null) {
            main.post {
                if (!closed && request.isCurrent()) {
                    publish(latestPresentation.copy(
                        snapshot = canonical,
                        listenerAccessGranted = true,
                        error = null,
                        artwork = artwork,
                    ))
                }
            }
        }

        val observationContext = withCoreBlocking { core ->
            val previousFailure = core.retireClosedMusicHistory(lifecycle, lease)
            val current = core.currentSnapshot(SystemClock.elapsedRealtime().toULong())
            val context = current?.rideId?.let { rideId ->
                core.musicObservationContextForObservation(lease, rideId, source.observedAtMs)
            }
            previousFailure to context
        }
        val (previousFailure, context) = observationContext
        if (previousFailure != null) {
            main.post {
                if (!closed && request.isCurrent()) publish(latestPresentation.copy(
                    historyError = appContext.getString(R.string.music_previous_history_incomplete),
                ))
            }
        }
        val recording = when (context) {
            is MobileMusicObservationContext.Ready -> context.recording
            MobileMusicObservationContext.RideNotOpen, MobileMusicObservationContext.OutOfOrder, null -> null
        }
        if (context == MobileMusicObservationContext.OutOfOrder) {
            request.settle()
            return
        }

        val decision = lifecycle.observeAdmittedMusic(
            lease,
            recording,
            source,
            wallClockAtMs,
            0uL,
        ) ?: run {
            request.settle()
            return
        }
        val transition = decision.historyTransition
        if (transition == null) {
            request.settle()
            return
        }
        if (recording == null) {
            lifecycle.acknowledgeHistoryTransition(transition.id)
            request.settle()
            return
        }

        val command = withCoreBlocking { core -> core.beginRecordMusicObservation(lease) }
        val result = pollMusicCommand(command)
        when (result.outcome) {
            MobileMusicTimelineOutcomeDto.RECORDED,
            MobileMusicTimelineOutcomeDto.DUPLICATE,
            MobileMusicTimelineOutcomeDto.DISABLED -> lifecycle.acknowledgeHistoryTransition(transition.id)
            MobileMusicTimelineOutcomeDto.FULL,
            MobileMusicTimelineOutcomeDto.OUT_OF_ORDER,
            MobileMusicTimelineOutcomeDto.RIDE_NOT_OPEN -> Unit
        }
        request.settle()
        main.post {
            if (!closed && request.isCurrent()) {
                publish(latestPresentation.copy(
                    lastRecordedSequence = result.sequence ?: latestPresentation.lastRecordedSequence,
                    historyPolicy = result.effectivePolicy ?: latestPresentation.historyPolicy,
                    error = null,
                ))
            }
        }
    }

    private fun <T> withCoreBlocking(block: (MobileRideMapCore) -> T): T {
        val latch = CountDownLatch(1)
        val result = AtomicReference<Result<T>>()
        rides.withCore({ core -> block(core) }) { value ->
            result.set(value)
            latch.countDown()
        }
        check(latch.await(CORE_CALLBACK_TIMEOUT_SECONDS, TimeUnit.SECONDS)) {
            "Ride map callback did not complete before the music observation timeout"
        }
        return checkNotNull(result.get()).getOrThrow()
    }

    private fun pollMusicCommand(command: MobileRideMapMusicCommand): MobileMusicTimelineRecordResultDto {
        val deadlineNanos = System.nanoTime() + TimeUnit.SECONDS.toNanos(CORE_CALLBACK_TIMEOUT_SECONDS)
        try {
            while (!closed) {
                when (val result = command.poll()) {
                    MobileRideMapMusicPollDto.Pending -> {
                        if (System.nanoTime() >= deadlineNanos) {
                            throw TimeoutException("Music command did not complete before timeout")
                        }
                        Thread.sleep(OBSERVATION_POLL_INTERVAL_MS)
                    }
                    is MobileRideMapMusicPollDto.Completed -> return result.result
                }
            }
            throw IllegalStateException("Music client is closed")
        } catch (error: InterruptedException) {
            Thread.currentThread().interrupt()
            throw error
        } finally {
            command.close()
        }
    }

    private fun pollHistory(command: MobileRideMapMusicHistoryCommand, policy: MobileMusicHistoryPolicyDto, revision: Long) {
        try {
            historyWorker.execute {
                try {
                    val deadlineNanos = System.nanoTime() + TimeUnit.SECONDS.toNanos(CORE_CALLBACK_TIMEOUT_SECONDS)
                    var history: MobileMusicHistoryDto? = null
                    while (!closed) {
                        when (val state = command.poll()) {
                            MobileRideMapMusicHistoryPollDto.Pending -> {
                                if (System.nanoTime() >= deadlineNanos) {
                                    throw TimeoutException("Music history read did not complete before timeout")
                                }
                                Thread.sleep(OBSERVATION_POLL_INTERVAL_MS)
                            }
                            is MobileRideMapMusicHistoryPollDto.Completed -> {
                                history = state.history
                                break
                            }
                        }
                    }
                    if (closed) return@execute
                    main.post {
                        if (!closed && revision == spotifyHistoryReadbackRevision) publish(latestPresentation.copy(
                            historyPolicy = policy, history = history, historyError = null,
                        ))
                    }
                } catch (error: InterruptedException) {
                    Thread.currentThread().interrupt()
                    main.post {
                        if (!closed && revision == spotifyHistoryReadbackRevision) {
                            publish(latestPresentation.copy(historyError = error.message ?: error.toString()))
                        }
                    }
                } catch (error: Exception) {
                    main.post {
                        if (!closed && revision == spotifyHistoryReadbackRevision) {
                            publish(latestPresentation.copy(historyError = error.message ?: error.toString()))
                        }
                    }
                } finally {
                    command.close()
                }
            }
        } catch (error: RuntimeException) {
            command.close()
            if (!closed && revision == spotifyHistoryReadbackRevision) {
                publish(latestPresentation.copy(historyError = error.message ?: error.toString()))
            }
        }
    }

    private fun pollWrite(command: MobileRideMapMusicWriteCommand, completed: (Result<Unit>) -> Unit) {
        try {
            historyWorker.execute {
                val result = try {
                    val deadlineNanos = System.nanoTime() + TimeUnit.SECONDS.toNanos(CORE_CALLBACK_TIMEOUT_SECONDS)
                    while (!closed) {
                        when (command.poll()) {
                            MobileRideMapMusicWritePollDto.PENDING -> {
                                if (System.nanoTime() >= deadlineNanos) {
                                    throw TimeoutException("Music history write did not complete before timeout")
                                }
                                Thread.sleep(OBSERVATION_POLL_INTERVAL_MS)
                            }
                            MobileRideMapMusicWritePollDto.COMPLETED -> break
                        }
                    }
                    if (closed) Result.failure(IllegalStateException("Music client is closed"))
                    else Result.success(Unit)
                } catch (error: InterruptedException) {
                    Thread.currentThread().interrupt()
                    Result.failure(error)
                } catch (error: Exception) {
                    Result.failure(error)
                } finally {
                    command.close()
                }
                main.post { completed(result) }
            }
        } catch (error: RuntimeException) {
            command.close()
            completed(Result.failure(error))
        }
    }

    private fun project(controller: MediaController): MobileMusicSnapshotDto {
        val metadata = controller.metadata
        val playback = controller.playbackState
        val actions = playback?.actions ?: 0L
        val launchAvailable = appContext.packageManager.getLaunchIntentForPackage(controller.packageName) != null
        val provider = selectedProvider
        val state = playback?.state?.let(::androidMediaPlaybackState) ?: MobileMusicPlaybackStateDto.UNAVAILABLE
        val itemId = metadata?.getString(MediaMetadata.METADATA_KEY_MEDIA_ID)
            ?: metadata?.description?.mediaUri?.toString()
        val item = itemId?.takeIf(String::isNotBlank)?.let { id ->
            MobileMusicItemDto(
                identifier = id.take(MAX_FIELD_LENGTH),
                title = metadata?.getString(MediaMetadata.METADATA_KEY_TITLE)?.take(MAX_FIELD_LENGTH),
                artist = metadata?.getString(MediaMetadata.METADATA_KEY_ARTIST)?.take(MAX_FIELD_LENGTH),
            )
        }
        return MobileMusicSnapshotDto(
            provider = provider,
            sessionId = "${controller.packageName}:${controller.sessionToken.hashCode()}",
            state = state,
            item = item,
            positionMilliseconds = playback?.position?.takeIf { it >= 0L }?.toULong(),
            durationMilliseconds = metadata?.getLong(MediaMetadata.METADATA_KEY_DURATION)?.takeIf { it > 0L }?.toULong(),
            observedAtMs = SystemClock.elapsedRealtime().toULong(),
            capabilities = MobileMusicCapabilitiesDto(
                previous = has(actions, PlaybackState.ACTION_SKIP_TO_PREVIOUS),
                play = has(actions, PlaybackState.ACTION_PLAY) || has(actions, PlaybackState.ACTION_PLAY_PAUSE),
                pause = has(actions, PlaybackState.ACTION_PAUSE) || has(actions, PlaybackState.ACTION_PLAY_PAUSE),
                next = has(actions, PlaybackState.ACTION_SKIP_TO_NEXT),
                openProvider = launchAvailable,
            ),
        )
    }

    private fun boundedArtwork(metadata: MediaMetadata?): Bitmap? {
        val original = metadata?.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART)
            ?: metadata?.getBitmap(MediaMetadata.METADATA_KEY_ART)
            ?: return null
        val longest = maxOf(original.width, original.height)
        if (longest <= MAX_ARTWORK_EDGE) return original
        val scale = MAX_ARTWORK_EDGE.toFloat() / longest
        return Bitmap.createScaledBitmap(
            original,
            (original.width * scale).toInt().coerceAtLeast(1),
            (original.height * scale).toInt().coerceAtLeast(1),
            true,
        )
    }

    private fun loadArtworkUri(controller: MediaController, metadata: MediaMetadata?) {
        val uri = metadata?.getString(MediaMetadata.METADATA_KEY_ALBUM_ART_URI)
            ?: metadata?.getString(MediaMetadata.METADATA_KEY_ART_URI)
            ?: return
        val parsed = runCatching { Uri.parse(uri) }.getOrNull() ?: return
        if (parsed.scheme != "https" && parsed.scheme != "content") return
        val requestId = artworkRequest.incrementAndGet()
        val sessionToken = controller.sessionToken
        val generation = providerGeneration
        try {
            artworkWorker.execute {
                val bitmap = runCatching { loadBoundedArtwork(parsed) }.getOrNull() ?: return@execute
                main.post {
                    if (requestId != artworkRequest.get() || closed || currentController?.sessionToken != sessionToken ||
                        providerGeneration != generation
                    ) return@post
                    val current = latestPresentation
                    if (current.selectedProvider == selectedProvider) publish(current.copy(artwork = bitmap))
                }
            }
        } catch (_: RuntimeException) {
            // Artwork is optional; a full queue leaves the current player presentation intact.
        }
    }

    private fun loadBoundedArtwork(uri: Uri): Bitmap? {
        val bytes = if (uri.scheme == "content") {
            appContext.contentResolver.openInputStream(uri)?.use { readAtMost(it) }
        } else {
            val connection = (URL(uri.toString()).openConnection() as HttpURLConnection).apply {
                connectTimeout = ARTWORK_CONNECT_TIMEOUT_MS
                readTimeout = ARTWORK_READ_TIMEOUT_MS
                instanceFollowRedirects = false
                requestMethod = "GET"
            }
            try {
                if (connection.responseCode != HttpURLConnection.HTTP_OK) return null
                if (connection.contentLengthLong > MAX_ARTWORK_BYTES) return null
                connection.inputStream.use { readAtMost(it) }
            } finally {
                connection.disconnect()
            }
        } ?: return null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val sample = (maxOf(bounds.outWidth, bounds.outHeight) / MAX_ARTWORK_EDGE).coerceAtLeast(1)
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.RGB_565
        })
    }

    private fun readAtMost(input: java.io.InputStream): ByteArray? {
        val output = ByteArrayOutputStream()
        val chunk = ByteArray(8 * 1024)
        var total = 0
        while (true) {
            val count = input.read(chunk)
            if (count < 0) break
            total += count
            if (total > MAX_ARTWORK_BYTES) return null
            output.write(chunk, 0, count)
        }
        return output.toByteArray()
    }

    private fun observeController(controller: MediaController, command: MobileMusicCommandDto): Result<Unit> {
        if (currentController !== controller) return Result.failure(IllegalStateException("Music session changed"))
        val generation = providerGeneration ?: return Result.failure(IllegalStateException("Music session is unavailable"))
        val snapshot = project(controller)
        val effect = lifecycle.beginSupportedTransportEffect(
            MobileMusicTransportOwner.Provider(generation), command, snapshot.capabilities,
            SystemClock.elapsedRealtime().toULong(),
        ) ?: return Result.failure(IllegalStateException(appContext.getString(R.string.music_command_unavailable)))
        val result = runCatching {
            when (command) {
                MobileMusicCommandDto.PLAY -> controller.transportControls.play()
                MobileMusicCommandDto.PAUSE -> controller.transportControls.pause()
                MobileMusicCommandDto.PREVIOUS -> controller.transportControls.skipToPrevious()
                MobileMusicCommandDto.NEXT -> controller.transportControls.skipToNext()
                MobileMusicCommandDto.OPEN_PROVIDER -> {
                    val intent = appContext.packageManager.getLaunchIntentForPackage(controller.packageName)
                        ?: error(appContext.getString(R.string.music_provider_unavailable))
                    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    appContext.startActivity(intent)
                }
            }
        }
        val outcome = if (result.isSuccess) MobileMusicTransportOutcome.ACCEPTED else MobileMusicTransportOutcome.FAILED
        lifecycle.finishTransport(generation, effect.id, outcome)
        return result
    }

    fun command(command: MobileMusicCommandDto, completed: (Result<Unit>) -> Unit = {}) {
        if (selectedProvider == MobileMusicProviderDto.SOUND_CLOUD) {
            if (command == MobileMusicCommandDto.OPEN_PROVIDER) {
                completeAction(openSoundCloud(), completed)
                return
            }
            val mapped = when (command) {
                MobileMusicCommandDto.PLAY -> MobileSoundCloudCommand.PLAY
                MobileMusicCommandDto.PAUSE -> MobileSoundCloudCommand.PAUSE
                MobileMusicCommandDto.PREVIOUS -> MobileSoundCloudCommand.PREVIOUS
                MobileMusicCommandDto.NEXT -> MobileSoundCloudCommand.NEXT
                MobileMusicCommandDto.OPEN_PROVIDER -> error("handled above")
            }
            val effect = soundCloudCommand
            if (effect == null) completeAction(Result.failure(IllegalStateException(appContext.getString(R.string.music_command_unavailable))), completed)
            else effect(mapped) { result -> completeAction(result, completed) }
            return
        }
        val controller = currentController
        if (controller == null) {
            completeAction(
                Result.failure(IllegalStateException(appContext.getString(R.string.music_no_active_session))),
                completed,
            )
            return
        }
        main.post { completeAction(observeController(controller, command), completed) }
    }

    private fun openSoundCloud(): Result<Unit> {
        val generation = providerGeneration ?: lifecycle.beginProviderSession()
            ?: return Result.failure(IllegalStateException(appContext.getString(R.string.music_provider_unavailable)))
        providerGeneration = generation
        val admission = lifecycle.beginSoundcloudCommand(
            generation, MobileMusicCommandDto.OPEN_PROVIDER, SystemClock.elapsedRealtime().toULong(),
        )
        val handoff = admission as? MobileSoundCloudCommandAdmission.Handoff
            ?: return Result.failure(IllegalStateException(appContext.getString(R.string.music_command_unavailable)))
        return runCatching {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(handoff.url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            appContext.startActivity(intent)
        }.also { result ->
            lifecycle.finishTransport(
                generation,
                handoff.effect.id,
                if (result.isSuccess) MobileMusicTransportOutcome.ACCEPTED else MobileMusicTransportOutcome.FAILED,
            )
        }
    }

    /** Opens the selected provider only in response to an explicit UI command. */
    fun openSelectedProvider(completed: (Result<Unit>) -> Unit = {}) {
        val result = if (selectedProvider == MobileMusicProviderDto.SOUND_CLOUD) {
            openSoundCloud()
        } else {
            openSelectedSystemProvider()
        }
        completeAction(result, completed)
    }

    private fun completeAction(result: Result<Unit>, completed: (Result<Unit>) -> Unit) {
        val error = result.exceptionOrNull()?.message
        publish(latestPresentation.copy(error = error))
        completed(result)
    }

    private fun openSelectedSystemProvider(): Result<Unit> {
        val packageName = when (selectedProvider) {
            MobileMusicProviderDto.APPLE_MUSIC -> APPLE_MUSIC_PACKAGE
            MobileMusicProviderDto.SPOTIFY -> SPOTIFY_PACKAGE
            MobileMusicProviderDto.SOUND_CLOUD -> return Result.failure(IllegalStateException("SoundCloud uses its Rust-admitted handoff"))
        }
        val generation = providerGeneration ?: lifecycle.beginProviderSession()
            ?: return Result.failure(IllegalStateException(appContext.getString(R.string.music_provider_unavailable)))
        providerGeneration = generation
        val intent = appContext.packageManager.getLaunchIntentForPackage(packageName)
            ?: return Result.failure(IllegalStateException(appContext.getString(R.string.music_provider_unavailable)))
        val capabilities = MobileMusicCapabilitiesDto(false, false, false, false, true)
        val effect = lifecycle.beginSupportedTransportEffect(
            MobileMusicTransportOwner.Provider(generation), MobileMusicCommandDto.OPEN_PROVIDER,
            capabilities, SystemClock.elapsedRealtime().toULong(),
        ) ?: return Result.failure(IllegalStateException(appContext.getString(R.string.music_command_unavailable)))
        return runCatching {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            appContext.startActivity(intent)
        }.also { result ->
            lifecycle.finishTransport(
                generation, effect.id,
                if (result.isSuccess) MobileMusicTransportOutcome.ACCEPTED else MobileMusicTransportOutcome.FAILED,
            )
        }
    }

    private fun unavailableSnapshot() = MobileMusicSnapshotDto(
        provider = selectedProvider,
        sessionId = "android-no-active-session",
        state = MobileMusicPlaybackStateDto.UNAVAILABLE,
        item = null,
        positionMilliseconds = null,
        durationMilliseconds = null,
        observedAtMs = SystemClock.elapsedRealtime().toULong(),
        capabilities = MobileMusicCapabilitiesDto(false, false, false, false, false),
    )

    private fun detachSession() {
        artworkRequest.incrementAndGet()
        val controller = currentController
        val callback = currentControllerCallback
        if (controller != null && callback != null) runCatching { controller.unregisterCallback(callback) }
        providerGeneration?.let { generation ->
            lifecycle.retireProviderSession(generation)
            lifecycle.invalidateCommandFeedback()
        }
        currentController = null
        currentControllerCallback = null
        providerGeneration = null
    }

    private fun retireProvider() {
        releaseObservationLeases(closeRequests = false)
        detachSession()
    }

    private fun releaseObservationLeases(closeRequests: Boolean) {
        observationLeases.forEach { (request, lease) ->
            lease.release()
            request.release()
            if (closeRequests) request.close()
        }
        if (closeRequests) observationLeases.clear()
    }

    private fun publish(value: AndroidMusicPresentation) {
        latestPresentation = value
        onPresentation(value)
        observers.forEach { observer -> main.post { if (observer in observers) observer(value) } }
    }

    private fun newPresentation(
        snapshot: MobileMusicSnapshotDto?,
        listenerAccessGranted: Boolean,
        error: String? = null,
    ): AndroidMusicPresentation = latestPresentation.copy(
        selectedProvider = selectedProvider,
        snapshot = snapshot,
        listenerAccessGranted = listenerAccessGranted,
        error = error,
        artwork = null,
        historyPolicy = latestPresentation.historyPolicy,
    )

    override fun close() {
        if (closed) return
        closed = true
        activeSessionListener?.let { listener -> runCatching { manager?.removeOnActiveSessionsChangedListener(listener) } }
        activeSessionListener = null
        detachSession()
        monitorGeneration?.let(lifecycle::finishMonitor)
        monitorGeneration = null
        bridgeObservation.close()
        soundCloudObservation?.close()
        soundCloudObservation = null
        soundCloudSnapshot = null
        soundCloudError = null
        soundCloudStop = null
        soundCloudCommand = null
        lifecycle.cancelMonitor()
        artworkWorker.shutdownNow()
        observationWorker.shutdownNow()
        historyWorker.shutdownNow()
        try {
            observationWorker.awaitTermination(CLOSE_DRAIN_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        } catch (error: InterruptedException) {
            Thread.currentThread().interrupt()
        } finally {
            releaseObservationLeases(closeRequests = true)
        }
    }

    private fun has(actions: Long, action: Long) = actions and action != 0L

    private fun providerForPackage(packageName: String): MobileMusicProviderDto? = when (packageName) {
        appContext.packageName -> null // SoundCloud's native MediaSession is presentation only, never ride history.
        SPOTIFY_PACKAGE -> MobileMusicProviderDto.SPOTIFY
        APPLE_MUSIC_PACKAGE -> MobileMusicProviderDto.APPLE_MUSIC
        else -> null
    }

    companion object {
        const val SPOTIFY_PACKAGE = "com.spotify.music"
        const val APPLE_MUSIC_PACKAGE = "com.apple.android.music"
        const val SOUNDCLOUD_PACKAGE = "com.soundcloud.android"
        private const val PREFERENCES_NAME = "music_provider_preferences"
        private const val PROVIDER_KEY = "selected_provider"
        private const val HISTORY_POLICY_KEY = "music_history_policy_default"
        private const val SPOTIFY_MONITORING_OPT_OUT_KEY = "spotify_monitoring_opt_out"
        private const val MAX_ARTWORK_EDGE = 512
        private const val MAX_ARTWORK_BYTES = 2 * 1024 * 1024
        private const val ARTWORK_CONNECT_TIMEOUT_MS = 2_000
        private const val ARTWORK_READ_TIMEOUT_MS = 3_000
        private const val MAX_FIELD_LENGTH = 256
        private const val OBSERVATION_POLL_INTERVAL_MS = 10L
        private const val CORE_CALLBACK_TIMEOUT_SECONDS = 10L
        private const val CLOSE_DRAIN_TIMEOUT_SECONDS = 5L
    }

    private fun stopMonitoring() {
        activeSessionListener?.let { listener -> runCatching { manager?.removeOnActiveSessionsChangedListener(listener) } }
        activeSessionListener = null
        monitorGeneration?.let(lifecycle::finishMonitor)
        monitorGeneration = null
        lifecycle.cancelMonitor()
    }
}

/** Manifest registration is owned by the app integration; this service never reads notification text. */
class AndroidMusicNotificationListenerService : android.service.notification.NotificationListenerService() {
    override fun onListenerConnected() { AndroidMusicSessionBridge.notifySessionsChanged() }
    override fun onListenerDisconnected() { AndroidMusicSessionBridge.notifySessionsChanged() }
    override fun onNotificationPosted(sbn: android.service.notification.StatusBarNotification?) {
        AndroidMusicSessionBridge.notifySessionsChanged()
    }
    override fun onNotificationRemoved(sbn: android.service.notification.StatusBarNotification?) {
        AndroidMusicSessionBridge.notifySessionsChanged()
    }
}
