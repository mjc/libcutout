package lol.cutout.local

import java.io.File
import java.nio.file.Files
import lol.cutout.CutoutApplication

/** Gives every Robolectric test in one JVM the same process-owned Rust database path. */
class LocalTestApplication : CutoutApplication() {
    override fun createRideMapSurface(context: android.content.Context): lol.cutout.RideMapSurface =
        lol.cutout.ffitest.TestRideMapSurface(context)

    override fun getDatabasePath(name: String): File = File(databaseDirectory(), name)

    companion object {
        private const val DATABASE_DIR_PROPERTY = "cutout.test.db.dir"

        internal fun sharedDatabaseFile(name: String): File? = synchronized(System.getProperties()) {
            System.getProperty(DATABASE_DIR_PROPERTY)?.let { File(File(it), name) }
        }

        // Robolectric creates separate sandbox classloaders per @Config; share one temp dir per JVM.
        private fun databaseDirectory(): File = synchronized(System.getProperties()) {
            val existing = System.getProperty(DATABASE_DIR_PROPERTY)?.let(::File)
            if (existing != null) {
                existing
            } else {
                Files.createTempDirectory("cutout-android-test-db-").toFile().also { dir ->
                    System.setProperty(DATABASE_DIR_PROPERTY, dir.absolutePath)
                    Runtime.getRuntime().addShutdownHook(Thread { dir.deleteRecursively() })
                }
            }
        }
    }
}
