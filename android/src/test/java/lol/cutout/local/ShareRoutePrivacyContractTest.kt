package lol.cutout.local

import android.database.sqlite.SQLiteDatabase
import androidx.test.core.app.ApplicationProvider
import java.io.File
import lol.cutout.CutoutApplication
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.openRideDatabase

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ShareRoutePrivacyContractTest {
    private fun withResetPrivacyRadiusDb(block: (File) -> Unit) {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val file = context.getDatabasePath("ride.sqlite")
        file.parentFile?.mkdirs()
        openRideDatabase(file.absolutePath).use { db ->
            db.shareRoutePrivacyRadiusM()
            db.shutdown()
        }
        val flags = SQLiteDatabase.OPEN_READWRITE or SQLiteDatabase.ENABLE_WRITE_AHEAD_LOGGING
        val previous: Long? = SQLiteDatabase.openDatabase(file.absolutePath, null, flags).use { sqlDb ->
            val current = sqlDb.rawQuery("SELECT share_route_privacy_radius_m FROM app_preferences WHERE id = 1", null).use { cursor ->
                if (cursor.moveToFirst() && !cursor.isNull(0)) cursor.getLong(0) else null
            }
            sqlDb.execSQL("UPDATE app_preferences SET share_route_privacy_radius_m = NULL WHERE id = 1")
            current
        }
        try {
            block(file)
        } finally {
            openRideDatabase(file.absolutePath).use { it.shutdown() }
            SQLiteDatabase.openDatabase(file.absolutePath, null, flags).use { sqlDb ->
                sqlDb.execSQL(
                    "INSERT INTO app_preferences (id, share_route_privacy_radius_m) VALUES (1, ?) " +
                        "ON CONFLICT(id) DO UPDATE SET share_route_privacy_radius_m = excluded.share_route_privacy_radius_m",
                    arrayOf<Any?>(previous),
                )
            }
        }
    }

    @Test
    fun defaultSupportedChoicesAndReopenUseRustDatabase() = withResetPrivacyRadiusDb { file ->
        openRideDatabase(file.absolutePath).use { database ->
            assertEquals(200u, database.shareRoutePrivacyRadiusM())
            listOf(100u, 200u, 500u, 1_000u).forEach { radius ->
                assertEquals(radius, database.saveShareRoutePrivacyRadiusM(radius))
                assertEquals(radius, database.shareRoutePrivacyRadiusM())
            }
            assertTrue(runCatching { database.saveShareRoutePrivacyRadiusM(201u) }.isFailure)
            assertEquals(1_000u, database.shareRoutePrivacyRadiusM())
        }
        openRideDatabase(file.absolutePath).use { reopened ->
            assertEquals(1_000u, reopened.shareRoutePrivacyRadiusM())
            assertEquals(1_000u, reopened.importLegacyShareRoutePrivacyRadiusM(100u))
            assertEquals(1_000u, reopened.shareRoutePrivacyRadiusM())
        }
    }

    @Test
    fun legacyChoiceImportsOnlyWhenDatabaseIsUnset() = withResetPrivacyRadiusDb { file ->
        openRideDatabase(file.absolutePath).use { database ->
            assertEquals(500u, database.importLegacyShareRoutePrivacyRadiusM(500u))
            assertEquals(500u, database.importLegacyShareRoutePrivacyRadiusM(201u))
            assertEquals(500u, database.shareRoutePrivacyRadiusM())
        }
    }
}
