package lol.cutout.local

import java.io.File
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
    private fun withTempDbPath(block: (File) -> Unit) {
        val file = File.createTempFile("cutout-share-route-", ".sqlite")
        try {
            block(file)
        } finally {
            file.delete()
        }
    }

    @Test
    fun defaultSupportedChoicesAndReopenUseRustDatabase() = withTempDbPath { file ->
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
    fun legacyChoiceImportsOnlyWhenDatabaseIsUnset() = withTempDbPath { file ->
        openRideDatabase(file.absolutePath).use { database ->
            assertEquals(500u, database.importLegacyShareRoutePrivacyRadiusM(500u))
            assertEquals(500u, database.importLegacyShareRoutePrivacyRadiusM(201u))
            assertEquals(500u, database.shareRoutePrivacyRadiusM())
        }
    }
}
