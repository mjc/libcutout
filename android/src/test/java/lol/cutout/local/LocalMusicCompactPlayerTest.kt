package lol.cutout.local

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.view.View
import lol.cutout.AndroidMusicClient
import lol.cutout.AndroidMusicPresentation
import lol.cutout.CutoutApplication
import lol.cutout.MusicCompactPlayer
import lol.cutout.ffitest.MusicCompactPlayerTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileMusicCapabilitiesDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyCommitStatus
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyOwner
import uniffi.cutout_mobile_ffi.MobileMusicItemDto
import uniffi.cutout_mobile_ffi.MobileMusicPlaybackStateDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderLifecycle
import uniffi.cutout_mobile_ffi.MobileMusicSnapshotDto
import uniffi.cutout_mobile_ffi.musicHistoryPolicyFromStorage
import uniffi.cutout_mobile_ffi.musicHistoryPolicyStorageKey
import uniffi.cutout_mobile_ffi.musicPreferencesFromStorage
import uniffi.cutout_mobile_ffi.openRideDatabase

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalMusicCompactPlayerTest : MusicCompactPlayerTest() {
    @Test
    fun rustHistoryPolicyOwnerSupersedesOldRequestAndSurvivesReopen() {
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<CutoutApplication>()
        val file = context.getDatabasePath("ride.sqlite")
        file.parentFile?.mkdirs()
        openRideDatabase(file.absolutePath).use { db ->
            MobileMusicHistoryPolicyOwner(db, null)
            db.shutdown()
        }
        val flags = SQLiteDatabase.OPEN_READWRITE or SQLiteDatabase.ENABLE_WRITE_AHEAD_LOGGING
        val previous: Pair<String?, Long> = SQLiteDatabase.openDatabase(file.absolutePath, null, flags).use { sqlDb ->
            val current = sqlDb.rawQuery(
                "SELECT default_music_history_policy, default_music_history_policy_revision FROM app_preferences WHERE id = 1",
                null,
            ).use { cursor ->
                if (cursor.moveToFirst()) {
                    val policy = if (cursor.isNull(0)) null else cursor.getString(0)
                    policy to cursor.getLong(1)
                } else {
                    null to 0L
                }
            }
            sqlDb.execSQL(
                "UPDATE app_preferences SET default_music_history_policy = NULL, default_music_history_policy_revision = 0 WHERE id = 1",
            )
            current
        }
        try {
            openRideDatabase(file.absolutePath).use { database ->
                val owner = MobileMusicHistoryPolicyOwner(database, "opaque_item")
                assertEquals(MobileMusicHistoryPolicyDto.OPAQUE_ITEM, owner.snapshot().policy)
                val older = owner.beginUpdate(MobileMusicHistoryPolicyDto.DISABLED)
                val newer = owner.beginUpdate(MobileMusicHistoryPolicyDto.HUMAN_READABLE)
                assertTrue(newer.revision > older.revision)
                assertEquals(MobileMusicHistoryPolicyCommitStatus.Superseded, owner.commitUpdate(older.requestId).status)
                assertEquals(MobileMusicHistoryPolicyCommitStatus.Committed, owner.commitUpdate(newer.requestId).status)
                assertEquals(MobileMusicHistoryPolicyDto.HUMAN_READABLE, owner.snapshot().policy)
            }
            openRideDatabase(file.absolutePath).use { database ->
                val reopened = MobileMusicHistoryPolicyOwner(database, "opaque_item")
                assertEquals(MobileMusicHistoryPolicyDto.HUMAN_READABLE, reopened.snapshot().policy)
                val next = reopened.beginUpdate(MobileMusicHistoryPolicyDto.OPAQUE_ITEM)
                assertEquals(MobileMusicHistoryPolicyCommitStatus.Committed, reopened.commitUpdate(next.requestId).status)
            }
            openRideDatabase(file.absolutePath).use { database ->
                assertEquals(MobileMusicHistoryPolicyDto.OPAQUE_ITEM,
                    MobileMusicHistoryPolicyOwner(database, null).snapshot().policy)
            }
        } finally {
            openRideDatabase(file.absolutePath).use { it.shutdown() }
            SQLiteDatabase.openDatabase(file.absolutePath, null, flags).use { sqlDb ->
                sqlDb.execSQL(
                    "INSERT INTO app_preferences (id, default_music_history_policy, default_music_history_policy_revision) VALUES (1, ?, ?) " +
                        "ON CONFLICT(id) DO UPDATE SET default_music_history_policy = excluded.default_music_history_policy, " +
                        "default_music_history_policy_revision = excluded.default_music_history_policy_revision",
                    arrayOf<Any?>(previous.first, previous.second),
                )
            }
        }
    }

    @Test
    fun compactPlayerExposesOneTapPlayPauseAndExpandToNowPlaying() {
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<CutoutApplication>()
        val lifecycle = MobileMusicProviderLifecycle()
        val client = AndroidMusicClient(context, lifecycle, context.rides)
        var openedNowPlaying = 0
        try {
            val player = MusicCompactPlayer(context, client, onOpenDetails = { openedNowPlaying++ })
            player.render(
                AndroidMusicPresentation(
                    snapshot = MobileMusicSnapshotDto(
                        provider = MobileMusicProviderDto.SPOTIFY,
                        sessionId = "map-session",
                        state = MobileMusicPlaybackStateDto.PLAYING,
                        item = MobileMusicItemDto("track-1", "Afterglow", "Juniper Radio"),
                        positionMilliseconds = 0uL,
                        durationMilliseconds = 180_000uL,
                        observedAtMs = 1uL,
                        capabilities = MobileMusicCapabilitiesDto(
                            previous = false, play = true, pause = true, next = false, openProvider = false,
                        ),
                    ),
                    listenerAccessGranted = true,
                ),
            )
            assertNotNull(player.findViewWithTag<View>("music.command.pause"))
            assertTrue(checkNotNull(player.findViewWithTag<View>("music.expand")).performClick())
            assertEquals(1, openedNowPlaying)
        } finally {
            client.close()
        }
    }

    @Test
    fun musicPreferencesDefaultAndPreserveUnknownStoredValuesWithoutEnablingHistory() {
        val unset = musicPreferencesFromStorage(null, null)
        assertEquals(MobileMusicProviderDto.APPLE_MUSIC, unset.provider)
        assertEquals(MobileMusicHistoryPolicyDto.DISABLED, unset.historyPolicy)
        assertNull(unset.migratedProviderKey)
        assertNull(unset.migratedHistoryPolicyKey)

        for (policy in MobileMusicHistoryPolicyDto.entries) {
            val key = musicHistoryPolicyStorageKey(policy)
            assertEquals(policy, musicHistoryPolicyFromStorage(key))
        }

        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<CutoutApplication>()
        val preferences = context.getSharedPreferences("music_provider_preferences", Context.MODE_PRIVATE)
        val previousProvider = preferences.getString("selected_provider", null)
        val previousPolicy = preferences.getString("music_history_policy_default", null)
        val lifecycle = MobileMusicProviderLifecycle()
        try {
            preferences.edit()
                .putString("selected_provider", "future_provider")
                .putString("music_history_policy_default", "opaque-item")
                .commit()
            val client = AndroidMusicClient(context, lifecycle, context.rides)
            try {
                assertEquals(MobileMusicProviderDto.APPLE_MUSIC, client.latestPresentation.selectedProvider)
                assertEquals(MobileMusicHistoryPolicyDto.DISABLED, client.historyPolicyForNewRide())
                assertEquals("future_provider", preferences.getString("selected_provider", null))
                assertEquals("opaque-item", preferences.getString("music_history_policy_default", null))
            } finally {
                client.close()
            }
        } finally {
            preferences.edit().apply {
                if (previousProvider == null) remove("selected_provider")
                else putString("selected_provider", previousProvider)
                if (previousPolicy == null) remove("music_history_policy_default")
                else putString("music_history_policy_default", previousPolicy)
            }.commit()
        }
    }
}
