package lol.cutout

import android.os.Handler
import android.os.Looper
import java.io.Closeable
import java.util.concurrent.CopyOnWriteArrayList

/** Thread-safe observer list with Closeable registration and main-thread dispatch. */
internal class MainThreadObservers<T : Any>(
    private val main: Handler = Handler(Looper.getMainLooper()),
    private val isActive: () -> Boolean = { true },
) {
    private val observers = CopyOnWriteArrayList<T>()

    val isEmpty: Boolean
        get() = observers.isEmpty()

    fun add(observer: T, onAdded: ((T) -> Unit)? = null): Closeable {
        observers += observer
        if (onAdded != null) {
            main.post { if (isActive() && observer in observers) onAdded(observer) }
        }
        return Closeable { observers -= observer }
    }

    fun dispatch(deliver: (T) -> Unit) {
        observers.forEach { observer ->
            if (isActive() && observer in observers) deliver(observer)
        }
    }

    fun post(deliver: (T) -> Unit) {
        main.post { dispatch(deliver) }
    }

    fun postEach(deliver: (T) -> Unit) {
        observers.forEach { observer ->
            main.post { if (isActive() && observer in observers) deliver(observer) }
        }
    }

    fun clear() {
        observers.clear()
    }
}
