package lol.cutout.local

import android.database.sqlite.SQLiteDatabase
import androidx.test.core.app.ApplicationProvider
import java.io.File
import lol.cutout.CutoutApplication
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileAutoConnectPreferenceDto
import uniffi.cutout_mobile_ffi.MobileAutoConnectRestorationEffectDto
import uniffi.cutout_mobile_ffi.MobileConnectionRetryDecisionDto
import uniffi.cutout_mobile_ffi.MobileLinkEventDto
import uniffi.cutout_mobile_ffi.MobileLinkStageDto
import uniffi.cutout_mobile_ffi.mobileDefaultAutoConnectEnabled
import uniffi.cutout_mobile_ffi.openRideDatabase

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class AutoConnectContractTest {
    private fun withResetAutoConnectDb(block: (File) -> Unit) {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val file = context.getDatabasePath("ride.sqlite")
        file.parentFile?.mkdirs()
        openRideDatabase(file.absolutePath).use { db ->
            db.autoConnectEnabled()
            db.shutdown()
        }
        val flags = SQLiteDatabase.OPEN_READWRITE or SQLiteDatabase.ENABLE_WRITE_AHEAD_LOGGING
        val previous: Int? = SQLiteDatabase.openDatabase(file.absolutePath, null, flags).use { sqlDb ->
            val current = sqlDb.rawQuery("SELECT auto_connect_enabled FROM app_preferences WHERE id = 1", null).use { cursor ->
                if (cursor.moveToFirst() && !cursor.isNull(0)) cursor.getInt(0) else null
            }
            sqlDb.execSQL("UPDATE app_preferences SET auto_connect_enabled = NULL WHERE id = 1")
            current
        }
        try {
            block(file)
        } finally {
            openRideDatabase(file.absolutePath).use { it.shutdown() }
            SQLiteDatabase.openDatabase(file.absolutePath, null, flags).use { sqlDb ->
                sqlDb.execSQL(
                    "INSERT INTO app_preferences (id, auto_connect_enabled) VALUES (1, ?) " +
                        "ON CONFLICT(id) DO UPDATE SET auto_connect_enabled = excluded.auto_connect_enabled",
                    arrayOf<Any?>(previous),
                )
            }
        }
    }

    @Test
    fun defaultIsTrueAndPersistsAcrossReopen() {
        assertTrue(mobileDefaultAutoConnectEnabled())
        withResetAutoConnectDb { file ->
            openRideDatabase(file.absolutePath).use { db ->
                assertTrue(db.autoConnectEnabled())
                assertEquals(
                    MobileAutoConnectPreferenceDto(enabled = true, migratedLegacy = false),
                    db.resolveAutoConnectEnabled(legacyEnabled = null),
                )
                assertFalse(db.saveAutoConnectEnabled(false))
            }
            openRideDatabase(file.absolutePath).use { reopened ->
                assertFalse(reopened.autoConnectEnabled())
                assertTrue(reopened.saveAutoConnectEnabled(true))
            }
            openRideDatabase(file.absolutePath).use { reopened ->
                assertTrue(reopened.autoConnectEnabled())
            }
        }
    }

    @Test
    fun legacyImportNeverOverwritesExistingFalse() {
        withResetAutoConnectDb { file ->
            openRideDatabase(file.absolutePath).use { db ->
                assertEquals(
                    MobileAutoConnectPreferenceDto(enabled = false, migratedLegacy = true),
                    db.resolveAutoConnectEnabled(legacyEnabled = false),
                )
            }
            openRideDatabase(file.absolutePath).use { reopened ->
                assertFalse(reopened.autoConnectEnabled())
                assertEquals(
                    MobileAutoConnectPreferenceDto(enabled = false, migratedLegacy = true),
                    reopened.resolveAutoConnectEnabled(legacyEnabled = true),
                )
                assertFalse(reopened.autoConnectEnabled())
            }
        }
    }

    @Test
    fun toggleOffAndOnAndStartupRestorationFollowRustDecisions() {
        CutoutSessionStateHandle().use { state ->
            state.configureLink(autoConnect = true, permitsRestoration = true)
            state.setSavedLink("board")

            assertEquals(
                MobileAutoConnectRestorationEffectDto.ATTEMPT_RESTORE,
                state.completeStartupAutoConnectRestoration(),
            )
            assertTrue(state.linkView().canAutoPair)
            assertEquals("board", state.automaticLinkTarget(listOf("board")))

            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.applyAutoConnectPreference(false),
            )
            assertFalse(state.linkView().autoConnect)
            assertNull(state.automaticLinkTarget(listOf("board")))

            assertEquals(
                MobileAutoConnectRestorationEffectDto.ATTEMPT_RESTORE,
                state.applyAutoConnectPreference(true),
            )
            assertTrue(state.linkView().autoConnect)
            assertTrue(state.linkView().canAutoPair)
            assertEquals("board", state.automaticLinkTarget(listOf("board")))
        }

        // Disabled startup does not restore.
        CutoutSessionStateHandle().use { state ->
            state.configureLink(autoConnect = false, permitsRestoration = true)
            state.setSavedLink("board")
            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.completeStartupAutoConnectRestoration(),
            )
            assertNull(state.automaticLinkTarget(listOf("board")))
        }

        // In-flight startup ride restoration is never preempted by toggle or startup helper.
        CutoutSessionStateHandle().use { state ->
            state.configureLink(autoConnect = false, permitsRestoration = true)
            state.setSavedLink("board")
            state.startRideRestoration(markerLoadPending = true, marker = null)
            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.applyAutoConnectPreference(true),
            )
            assertFalse(state.linkView().canAutoPair)
            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.completeStartupAutoConnectRestoration(),
            )
            assertFalse(state.linkView().canAutoPair)
        }
    }

    @Test
    fun browseNearbySuppressesAutoPairWhenIdleAndPreservesActiveOrRetryingLink() {
        CutoutSessionStateHandle().use { state ->
            state.configureLink(autoConnect = true, permitsRestoration = true)
            state.setSavedLink("board")
            assertEquals(
                MobileAutoConnectRestorationEffectDto.ATTEMPT_RESTORE,
                state.completeStartupAutoConnectRestoration(),
            )
            assertTrue(state.linkView().canAutoPair)

            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.beginNearbyDeviceBrowse(),
            )
            assertFalse(state.linkView().canAutoPair)
            assertNull(state.automaticLinkTarget(listOf("board")))
            assertEquals(MobileLinkStageDto.STARTING, state.linkView().stage)

            // Active attempt stays intact when browsing nearby or toggling auto-connect.
            val token = checkNotNull(state.beginConnectionAttempt("board", 1UL).token)
            state.connectionLinkEstablished(token)
            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.beginNearbyDeviceBrowse(),
            )
            assertEquals("board", state.linkView().platformIdentifier)
            assertEquals(token, state.connectionAttemptSnapshot().token)

            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.applyAutoConnectPreference(false),
            )
            assertEquals(token, state.connectionAttemptSnapshot().token)
            assertEquals("board", state.linkView().platformIdentifier)

            // Scheduled retry stays intact when browsing nearby.
            val retryDecision = state.requestConnectionRetry(token, 1_000UL, 500U)
            assertTrue(retryDecision is MobileConnectionRetryDecisionDto.Scheduled)
            val retry = (retryDecision as MobileConnectionRetryDecisionDto.Scheduled).retry
            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.beginNearbyDeviceBrowse(),
            )
            assertEquals(MobileLinkStageDto.RETRYING, state.linkView().stage)
            assertEquals(retry.token, state.linkView().retry?.token)

            // Drain flag stays intact when browsing nearby.
            state.applyLinkEvent(MobileLinkEventDto.Drain(replace = false))
            assertEquals(
                MobileAutoConnectRestorationEffectDto.NONE,
                state.beginNearbyDeviceBrowse(),
            )
            assertTrue(state.linkView().draining)
        }
    }
}
