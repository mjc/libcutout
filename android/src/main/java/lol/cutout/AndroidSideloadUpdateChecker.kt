package lol.cutout

import android.content.Context
import android.content.pm.PackageManager
import android.os.Handler
import android.os.Looper
import android.util.Log
import java.lang.ref.WeakReference
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.atomic.AtomicBoolean

/** Lightweight HEAD-based update checker for sideloaded alpha APKs. */
object AndroidSideloadUpdateChecker {
    private const val TAG = "CutOutUpdateCheck"
    private const val PREFS_NAME = "cutout_sideload_update"
    private const val KEY_DISMISSED_TOKEN = "dismissed_token"
    private const val TIMEOUT_MS = 5_000
    private const val THREAD_NAME = "cutout-update-check"

    const val DEFAULT_APK_URL = "https://cutout.lol/downloads/cutout-alpha.apk"
    const val CLOCK_SKEW_TOLERANCE_MS = 120_000L
    const val PLAY_STORE_INSTALLER = "com.android.vending"

    private val checkedThisProcess = AtomicBoolean(false)
    private val stateLock = Any()
    private var pendingUpdate: SideloadUpdateAvailable? = null
    private var activeListener: WeakReference<(SideloadUpdateAvailable) -> Unit>? = null

    data class RemoteApkMetadata(
        val lastModifiedMs: Long?,
        val etag: String?,
        val contentLengthBytes: Long?,
    )

    data class SideloadUpdateAvailable(
        val versionToken: String,
        val lastModifiedMs: Long,
        val contentLengthBytes: Long?,
        val downloadUrl: String,
    )

    fun evaluate(
        remote: RemoteApkMetadata?,
        installedLastUpdateTimeMs: Long,
        dismissedToken: String?,
        downloadUrl: String = DEFAULT_APK_URL,
    ): SideloadUpdateAvailable? {
        val lastModifiedMs = remote?.lastModifiedMs ?: return null
        if (lastModifiedMs <= installedLastUpdateTimeMs + CLOCK_SKEW_TOLERANCE_MS) return null
        val versionToken = remote.etag?.trim()?.takeIf { it.isNotEmpty() } ?: lastModifiedMs.toString()
        if (dismissedToken == versionToken) return null
        return SideloadUpdateAvailable(
            versionToken = versionToken,
            lastModifiedMs = lastModifiedMs,
            contentLengthBytes = remote.contentLengthBytes,
            downloadUrl = downloadUrl,
        )
    }

    fun fetchHeadMetadata(url: String): RemoteApkMetadata? {
        var connection: HttpURLConnection? = null
        return try {
            connection = (URL(url).openConnection() as HttpURLConnection).apply {
                requestMethod = "HEAD"
                connectTimeout = TIMEOUT_MS
                readTimeout = TIMEOUT_MS
                instanceFollowRedirects = true
                useCaches = false
                setRequestProperty("Cache-Control", "no-cache")
            }
            val status = connection.responseCode
            if (status !in 200..299) {
                Log.d(TAG, "HEAD update check returned HTTP $status")
                return null
            }
            RemoteApkMetadata(
                lastModifiedMs = connection.lastModified.takeIf { it > 0L },
                etag = connection.getHeaderField("ETag")?.trim()?.takeIf { it.isNotEmpty() },
                contentLengthBytes = connection.contentLengthLong.takeIf { it > 0L },
            )
        } catch (error: Exception) {
            Log.w(TAG, "Failed to check sideload update metadata", error)
            null
        } finally {
            connection?.disconnect()
        }
    }

    fun shouldSkipForInstaller(context: Context): Boolean = try {
        context.packageManager.getInstallSourceInfo(context.packageName).installingPackageName == PLAY_STORE_INSTALLER
    } catch (error: Exception) {
        Log.d(TAG, "Could not inspect installer package", error)
        false
    }

    fun dismiss(context: Context, versionToken: String) {
        preferences(context).edit().putString(KEY_DISMISSED_TOKEN, versionToken).apply()
    }

    fun checkNow(
        context: Context,
        downloadUrl: String = DEFAULT_APK_URL,
        fetchMetadata: (String) -> RemoteApkMetadata? = ::fetchHeadMetadata,
    ): SideloadUpdateAvailable? {
        if (shouldSkipForInstaller(context)) return null
        val installedLastUpdateTimeMs = try {
            context.packageManager
                .getPackageInfo(context.packageName, PackageManager.PackageInfoFlags.of(0))
                .lastUpdateTime
        } catch (error: Exception) {
            Log.w(TAG, "Could not read installed package update time", error)
            return null
        }
        val remote = fetchMetadata(downloadUrl)
        return evaluate(
            remote = remote,
            installedLastUpdateTimeMs = installedLastUpdateTimeMs,
            dismissedToken = preferences(context).getString(KEY_DISMISSED_TOKEN, null),
            downloadUrl = downloadUrl,
        )
    }

    internal fun checkOnce(
        context: Context,
        checked: AtomicBoolean = checkedThisProcess,
        downloadUrl: String = DEFAULT_APK_URL,
        fetchMetadata: (String) -> RemoteApkMetadata? = ::fetchHeadMetadata,
    ): SideloadUpdateAvailable? {
        if (!checked.compareAndSet(false, true)) return null
        return checkNow(context, downloadUrl, fetchMetadata)
    }

    fun consumePendingUpdate(): SideloadUpdateAvailable? = synchronized(stateLock) {
        pendingUpdate.also { pendingUpdate = null }
    }

    fun clearListener(listener: (SideloadUpdateAvailable) -> Unit) = synchronized(stateLock) {
        if (activeListener?.get() === listener) {
            activeListener = null
        }
    }

    fun checkOnceOnStart(
        context: Context,
        downloadUrl: String = DEFAULT_APK_URL,
        fetchMetadata: (String) -> RemoteApkMetadata? = ::fetchHeadMetadata,
        onAvailable: (SideloadUpdateAvailable) -> Unit,
    ) {
        synchronized(stateLock) {
            activeListener = WeakReference(onAvailable)
        }
        consumePendingUpdate()?.let { pending ->
            onAvailable(pending)
            return
        }
        if (!checkedThisProcess.compareAndSet(false, true)) return
        val appContext = context.applicationContext
        val mainHandler = Handler(Looper.getMainLooper())
        Thread(
            {
                val update = checkNow(appContext, downloadUrl, fetchMetadata) ?: return@Thread
                mainHandler.post {
                    val listener = synchronized(stateLock) {
                        val current = activeListener?.get()
                        if (current != null) {
                            pendingUpdate = null
                            current
                        } else {
                            pendingUpdate = update
                            null
                        }
                    }
                    listener?.invoke(update)
                }
            },
            THREAD_NAME,
        ).apply {
            isDaemon = true
            start()
        }
    }

    private fun preferences(context: Context) =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
}
