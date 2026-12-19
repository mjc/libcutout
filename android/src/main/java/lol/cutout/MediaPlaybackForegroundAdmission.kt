package lol.cutout

import android.content.Context
import android.os.Handler
import android.os.Looper
import uniffi.cutout_mobile_ffi.MobileSoundCloudState
import java.util.concurrent.CopyOnWriteArrayList

/** Receipts for Android foreground-service startup before a native audio-focus request. */
class MediaPlaybackForegroundAdmission(
    private val context: Context,
    private val startService: (Context) -> Boolean = RideForegroundService::startForCurrentWork,
) : AutoCloseable {
    private sealed interface State {
        data object Idle : State
        data class Starting(val generation: Long, val completed: (Result<Unit>) -> Unit) : State
        data class Admitted(val generation: Long) : State
    }
    private val main = Handler(Looper.getMainLooper())
    private val observers = CopyOnWriteArrayList<() -> Unit>()
    @Volatile private var state: State = State.Idle
    private var generation = 0L
    private var sawActiveForGeneration = false
    private var deadline: Runnable? = null
    @Volatile private var closed = false
    val hasPendingNativePlayback: Boolean get() = state != State.Idle

    fun observe(observer: () -> Unit): AutoCloseable {
        observers += observer
        return AutoCloseable { observers -= observer }
    }

    fun request(completed: (Result<Unit>) -> Unit) {
        runOnMain {
            if (closed) {
                completed(Result.failure(IllegalStateException("Audio service closed")))
                return@runOnMain
            }
            val previous = state
            deadline?.let(main::removeCallbacks)
            val request = ++generation
            state = State.Starting(request, completed)
            sawActiveForGeneration = false
            if (previous is State.Starting) previous.completed(Result.failure(IllegalStateException("Playback request was replaced")))
            // Android requires a foreground service before background audio focus. This
            // deadline bounds the native startup receipt; it is not a playback-time policy.
            deadline = Runnable {
                if (currentGeneration() == request) clear(IllegalStateException("Audio service did not start"))
            }.also { main.postDelayed(it, 4_000) }
            changed()
            if (closed || currentGeneration() != request) return@runOnMain
            if (!startService(context)) {
                clear(IllegalStateException("Audio service could not start"))
            }
        }
    }

    /** Called only after Android accepted startForeground with the media-playback type. */
    fun foregroundReady() {
        runOnMain {
            val pending = state as? State.Starting ?: return@runOnMain
            state = State.Admitted(pending.generation)
            deadline?.let(main::removeCallbacks)
            deadline = null
            pending.completed(Result.success(Unit))
        }
    }

    fun foregroundFailed() {
        runOnMain { clear(IllegalStateException("Audio service could not start")) }
    }

    /** Release the startup claim once a real player outcome replaces it. */
    fun playbackChanged(value: AndroidSoundCloudPresentation, active: Boolean) {
        runOnMain {
            if (state == State.Idle) return@runOnMain
            if (active) {
                clear(null)
                return@runOnMain
            }
            when (value.snapshot.state) {
                MobileSoundCloudState.LOADING,
                MobileSoundCloudState.PLAYING -> sawActiveForGeneration = true
                MobileSoundCloudState.FAILED -> clear(IllegalStateException("Playback request ended"))
                MobileSoundCloudState.PAUSED,
                MobileSoundCloudState.IDLE -> {
                    if (sawActiveForGeneration) {
                        clear(IllegalStateException("Playback request ended"))
                    }
                }
            }
        }
    }

    private fun runOnMain(action: () -> Unit) {
        if (Looper.myLooper() == Looper.getMainLooper()) action()
        else main.post(action)
    }

    private fun currentGeneration(): Long? = when (val current = state) {
        State.Idle -> null
        is State.Starting -> current.generation
        is State.Admitted -> current.generation
    }

    private fun clear(error: Exception?) {
        val previous = state
        if (previous == State.Idle) return
        state = State.Idle
        sawActiveForGeneration = false
        deadline?.let(main::removeCallbacks)
        deadline = null
        if (previous is State.Starting) previous.completed(Result.failure(error ?: IllegalStateException("Playback request ended")))
        changed()
    }

    private fun changed() { observers.forEach { it() } }
    override fun close() {
        closed = true
        runOnMain {
            clear(IllegalStateException("Audio service closed"))
            observers.clear()
        }
    }
}
