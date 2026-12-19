package lol.cutout.local

import android.content.Context
import android.content.pm.PackageManager
import androidx.test.core.app.ApplicationProvider
import lol.cutout.AndroidSideloadUpdateChecker
import lol.cutout.AndroidSideloadUpdateChecker.CLOCK_SKEW_TOLERANCE_MS
import lol.cutout.AndroidSideloadUpdateChecker.DEFAULT_APK_URL
import lol.cutout.AndroidSideloadUpdateChecker.PLAY_STORE_INSTALLER
import lol.cutout.AndroidSideloadUpdateChecker.RemoteApkMetadata
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LocalSideloadUpdateCheckerTest {
    private lateinit var context: Context
    private val installedAtMs = 1_700_000_000_000L

    @Before
    fun setUp() {
        context = ApplicationProvider.getApplicationContext()
        context.getSharedPreferences("cutout_sideload_update", Context.MODE_PRIVATE)
            .edit()
            .clear()
            .commit()
        setInstalledUpdateTime(installedAtMs)
        shadowOf(context.packageManager).setInstallSourceInfo(context.packageName, null, null)
    }

    @Test
    fun newerLastModifiedReturnsUpdateWithEtagAndSize() {
        val remoteTime = installedAtMs + CLOCK_SKEW_TOLERANCE_MS + 1_000L
        val update = AndroidSideloadUpdateChecker.evaluate(
            remote = RemoteApkMetadata(
                lastModifiedMs = remoteTime,
                etag = "\"abc123\"",
                contentLengthBytes = 42_000_000L,
            ),
            installedLastUpdateTimeMs = installedAtMs,
            dismissedToken = null,
        )

        assertNotNull(update)
        assertEquals("\"abc123\"", update?.versionToken)
        assertEquals(remoteTime, update?.lastModifiedMs)
        assertEquals(42_000_000L, update?.contentLengthBytes)
        assertEquals(DEFAULT_APK_URL, update?.downloadUrl)
    }

    @Test
    fun sameOlderOrWithinClockSkewToleranceReturnsNull() {
        val atInstalled = RemoteApkMetadata(installedAtMs, "etag-1", 10_000L)
        val older = RemoteApkMetadata(installedAtMs - 60_000L, "etag-2", 10_000L)
        val atTolerance = RemoteApkMetadata(installedAtMs + CLOCK_SKEW_TOLERANCE_MS, "etag-3", 10_000L)

        assertNull(AndroidSideloadUpdateChecker.evaluate(atInstalled, installedAtMs, null))
        assertNull(AndroidSideloadUpdateChecker.evaluate(older, installedAtMs, null))
        assertNull(AndroidSideloadUpdateChecker.evaluate(atTolerance, installedAtMs, null))
    }

    @Test
    fun missingLastModifiedOrNullMetadataReturnsNull() {
        assertNull(AndroidSideloadUpdateChecker.evaluate(null, installedAtMs, null))
        assertNull(
            AndroidSideloadUpdateChecker.evaluate(
                remote = RemoteApkMetadata(lastModifiedMs = null, etag = "etag-1", contentLengthBytes = 10_000L),
                installedLastUpdateTimeMs = installedAtMs,
                dismissedToken = null,
            ),
        )
    }

    @Test
    fun missingEtagFallsBackToLastModifiedStringAsVersionToken() {
        val remoteTime = installedAtMs + CLOCK_SKEW_TOLERANCE_MS + 5_000L
        val update = AndroidSideloadUpdateChecker.evaluate(
            remote = RemoteApkMetadata(lastModifiedMs = remoteTime, etag = "   ", contentLengthBytes = null),
            installedLastUpdateTimeMs = installedAtMs,
            dismissedToken = null,
        )

        assertNotNull(update)
        assertEquals(remoteTime.toString(), update?.versionToken)
        assertNull(update?.contentLengthBytes)
    }

    @Test
    fun dismissSuppressesMatchingVersionTokenButNewerVersionStillTriggers() {
        val firstRemoteTime = installedAtMs + CLOCK_SKEW_TOLERANCE_MS + 5_000L
        val firstRemote = RemoteApkMetadata(firstRemoteTime, "\"v1\"", 20_000L)
        val newerRemote = RemoteApkMetadata(firstRemoteTime + 60_000L, "\"v2\"", 21_000L)

        AndroidSideloadUpdateChecker.dismiss(context, "\"v1\"")

        assertNull(
            AndroidSideloadUpdateChecker.checkNow(context) { firstRemote },
        )
        val newerUpdate = AndroidSideloadUpdateChecker.checkNow(context) { newerRemote }
        assertNotNull(newerUpdate)
        assertEquals("\"v2\"", newerUpdate?.versionToken)
    }

    @Test
    fun playStoreInstallerSkipsInvokingFetcher() {
        shadowOf(context.packageManager).setInstallSourceInfo(context.packageName, PLAY_STORE_INSTALLER, PLAY_STORE_INSTALLER)
        val calls = AtomicInteger(0)

        assertTrue(AndroidSideloadUpdateChecker.shouldSkipForInstaller(context))
        val result = AndroidSideloadUpdateChecker.checkNow(context) {
            calls.incrementAndGet()
            RemoteApkMetadata(installedAtMs + CLOCK_SKEW_TOLERANCE_MS + 10_000L, "\"v1\"", 1_000L)
        }

        assertNull(result)
        assertEquals(0, calls.get())
    }

    @Test
    fun checkOnceRunsFetcherOnlyOnce() {
        val checked = AtomicBoolean(false)
        val calls = AtomicInteger(0)
        val remoteTime = installedAtMs + CLOCK_SKEW_TOLERANCE_MS + 10_000L
        val fetcher: (String) -> RemoteApkMetadata? = {
            calls.incrementAndGet()
            RemoteApkMetadata(remoteTime, "\"v1\"", 12_345L)
        }

        assertFalse(AndroidSideloadUpdateChecker.shouldSkipForInstaller(context))
        val first = AndroidSideloadUpdateChecker.checkOnce(context, checked = checked, fetchMetadata = fetcher)
        val second = AndroidSideloadUpdateChecker.checkOnce(context, checked = checked, fetchMetadata = fetcher)

        assertNotNull(first)
        assertEquals("\"v1\"", first?.versionToken)
        assertNull(second)
        assertEquals(1, calls.get())
    }

    private fun setInstalledUpdateTime(timestampMs: Long) {
        val packageInfo = context.packageManager.getPackageInfo(
            context.packageName,
            PackageManager.PackageInfoFlags.of(0),
        )
        packageInfo.lastUpdateTime = timestampMs
        shadowOf(context.packageManager).installPackage(packageInfo)
    }
}
