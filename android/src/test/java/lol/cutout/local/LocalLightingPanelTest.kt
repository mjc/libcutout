package lol.cutout.local

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.database.sqlite.SQLiteDatabase
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.util.Base64
import android.view.View
import android.view.ViewGroup
import android.widget.ImageButton
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import lol.cutout.AndroidMelkLightingClient
import lol.cutout.CutoutApplication
import lol.cutout.CutoutUi
import lol.cutout.LightingPanel
import lol.cutout.LightingPresentation
import lol.cutout.MainActivity
import lol.cutout.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowAlertDialog
import uniffi.cutout_mobile_ffi.MobileLightingPlaybackDto
import uniffi.cutout_mobile_ffi.MobileMelkClockDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionCandidateDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingSessionStateDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingRestoreStateDto
import uniffi.cutout_mobile_ffi.MobileMelkScheduleDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingIdentifierPolicy
import uniffi.cutout_mobile_ffi.MobileRgbLightingPresetDto
import uniffi.cutout_mobile_ffi.MobileRgbLightingStorageSnapshot
import uniffi.cutout_mobile_ffi.mobileMelkLightingPatternCatalog
import uniffi.cutout_mobile_ffi.openRgbLightingAccessoryStore
import uniffi.cutout_mobile_ffi.openRideDatabase
import java.io.File
import java.util.Calendar
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalLightingPanelTest {
    @Test
    fun unconfiguredStateShowsPairingGuidanceFindAndCancelWithoutDisabledControlsOrHardcodedRed() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val client = AndroidMelkLightingClient(activity.applicationContext)
        var cancelled = 0
        try {
            val panel = LightingPanel(activity, client, onRequestBluetooth = {}, onCancel = { cancelled++ })
            panel.render(
                LightingPresentation(
                    snapshot = MobileMelkLightingSessionSnapshotDto(
                        MobileMelkLightingSessionStateDto.Idle, null, null, 0u, false,
                    ),
                    candidates = emptyList(),
                    pairedIdentifier = null,
                    alias = null,
                    associatedVehicle = null,
                    restoreEnabled = false,
                    requested = null,
                    confirmed = null,
                    presets = emptyList(),
                    permissionMissing = false,
                ),
            )
            val texts = descendants(panel).filterIsInstance<TextView>().map { it.text.toString() }
            assertTrue(texts.contains(activity.getString(R.string.lighting_pair_guidance)))
            assertNotNull(panel.findViewWithTag<View>("lighting.find_strip"))
            val cancel = checkNotNull(panel.findViewWithTag<View>("lighting.cancel"))
            assertTrue(cancel.performClick())
            assertEquals(1, cancelled)
            assertNull(panel.findViewWithTag<View>("lighting.power"))
            assertNull(panel.findViewWithTag<View>("lighting.brightness"))
            assertNull(panel.findViewWithTag<View>("lighting.page-picker"))
        } finally {
            client.stop()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun rememberedAccessoryRetryingStatePreservesIdentityAndReconnectActionInPlace() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val client = AndroidMelkLightingClient(activity.applicationContext)
        try {
            val panel = LightingPanel(activity, client, onRequestBluetooth = {})
            panel.render(
                LightingPresentation(
                    snapshot = MobileMelkLightingSessionSnapshotDto(
                        MobileMelkLightingSessionStateDto.Retrying(2u, 4000u),
                        "melk-1",
                        "MELK-OC21",
                        0u,
                        false,
                    ),
                    candidates = listOf(MobileMelkLightingSessionCandidateDto("melk-1", "MELK-OC21", -62)),
                    pairedIdentifier = "melk-1",
                    alias = "Underdeck strip",
                    associatedVehicle = "veh-1",
                    restoreEnabled = true,
                    requested = null,
                    confirmed = null,
                    presets = emptyList(),
                    permissionMissing = false,
                ),
            )
            assertEquals("Underdeck strip", panel.findViewWithTag<TextView>("lighting.accessory.name")?.text?.toString())
            assertTrue(
                panel.findViewWithTag<TextView>("lighting.accessory.status")?.text?.toString()
                    ?.contains("attempt 2") == true,
            )
            assertNotNull(panel.findViewWithTag<View>("lighting.reconnect"))
            assertNull(panel.findViewWithTag<View>("lighting.power"))
        } finally {
            client.stop()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun readyControlsUseOneSearchablePatternPickerWithoutInventedEffectPreview() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val client = AndroidMelkLightingClient(activity.applicationContext)
        try {
            val panel = LightingPanel(activity, client, onRequestBluetooth = {})
            val requested = MobileMelkLightingRestoreStateDto(
                true, 255u, 138u, 80u, 85u, MobileLightingPlaybackDto.Effect(1u, 128u),
            )
            val confirmed = MobileMelkLightingRestoreStateDto(
                true, 255u, 138u, 80u, 50u, MobileLightingPlaybackDto.Solid,
            )
            val presets = listOf(
                MobileRgbLightingPresetDto("Desk", MobileMelkLightingRestoreStateDto(false, 255u, 0u, 0u, 64u, MobileLightingPlaybackDto.Solid)),
                MobileRgbLightingPresetDto("Wave", requested),
            )
            val presentation = LightingPresentation(
                    snapshot = MobileMelkLightingSessionSnapshotDto(
                        MobileMelkLightingSessionStateDto.Ready, "melk-1", "LED strip", 1u, true,
                    ),
                    candidates = emptyList(),
                    pairedIdentifier = "melk-1",
                    alias = "LED strip",
                    associatedVehicle = null,
                    restoreEnabled = true,
                    requested = requested,
                    confirmed = confirmed,
                    presets = presets,
                    permissionMissing = false,
                )
            panel.render(presentation)
            assertNull(panel.findViewWithTag<View>("lighting.page-picker"))
            assertNotNull(panel.findViewWithTag<Switch>("lighting.power"))
            assertNull(panel.findViewWithTag<View>("lighting.sample_strip"))
            assertNull(panel.findViewWithTag<View>("lighting.swatches"))
            assertNotNull(panel.findViewWithTag<View>("lighting.effect.selector"))
            assertTrue(checkNotNull(panel.findViewWithTag<View>("lighting.effect.selector")).performClick())
            val patternDialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            val patternRoot = checkNotNull(patternDialog.window).decorView
            val search = checkNotNull(patternRoot.findViewWithTag<android.widget.EditText>("lighting.patterns.search"))
            val results = checkNotNull(patternRoot.findViewWithTag<android.widget.ListView>("lighting.patterns.list"))
            search.setText("no matching lighting pattern")
            assertEquals(0, results.adapter.count)
            search.setText("")
            assertTrue(results.adapter.count > 4)
            patternDialog.cancel()

            assertNotNull(panel.findViewWithTag<View>("lighting.mode.selector"))
            assertNull(panel.findViewWithTag<View>("lighting.effect.family"))
            listOf(1, 16, 22, 75).forEach { id ->
                assertNull(panel.findViewWithTag<View>("lighting.effect.quick.$id"))
            }
            assertEquals(127, panel.findViewWithTag<SeekBar>("lighting.effect.speed")?.progress)
            assertNull(panel.findViewWithTag<View>("lighting.sample_strip"))
            assertNotNull(panel.findViewWithTag<View>("lighting.schedule.row"))
            assertNull(panel.findViewWithTag<View>("lighting.preview_notice"))
            val solid = MobileMelkLightingRestoreStateDto(
                true, 255u, 138u, 80u, 85u, MobileLightingPlaybackDto.Solid,
            )
            panel.render(presentation.copy(requested = solid))
            assertNotNull(panel.findViewWithTag<View>("lighting.swatches"))
            assertNotNull(panel.findViewWithTag<View>("lighting.swatch.white"))
            mapOf(
                "peach" to Color.rgb(255, 142, 83),
                "pink" to Color.rgb(255, 158, 187),
                "lavender" to Color.rgb(193, 158, 255),
                "sky" to Color.rgb(135, 206, 255),
                "mint" to Color.rgb(134, 232, 198),
                "warm_white" to Color.rgb(255, 243, 201),
                "white" to Color.WHITE,
            ).forEach { (name, expectedColor) ->
                val swatch = checkNotNull(panel.findViewWithTag<View>("lighting.swatch.$name"))
                val background = checkNotNull(swatch.background as? GradientDrawable)
                assertEquals(expectedColor, background.color?.defaultColor)
            }
            assertTrue(checkNotNull(panel.findViewWithTag<View>("lighting.custom_color_toggle")).performClick())
            assertNotNull(panel.findViewWithTag<View>("lighting.color_wheel"))
            assertNotNull(panel.findViewWithTag<View>("lighting.brightness"))
            assertEquals(
                activity.getString(R.string.lighting_sample_strip_description),
                panel.findViewWithTag<View>("lighting.sample_strip")?.contentDescription,
            )
            assertEquals(
                activity.getString(R.string.lighting_status_pending),
                panel.findViewWithTag<TextView>("lighting.brightness.status")?.text?.toString(),
            )
            val allText = descendants(panel).filterIsInstance<TextView>().map { it.text.toString() }
            assertFalse(allText.any { it.startsWith("ID ") || it.matches(Regex("^Effect \\d+$")) })
            assertTrue(allText.contains(activity.getString(R.string.lighting_preset_solid_summary, 64)))
            assertTrue(
                allText.contains(
                    activity.getString(
                        R.string.lighting_preset_effect_summary,
                        mobileMelkLightingPatternCatalog().first { it.id.toInt() == 1 }.name,
                        128,
                    ),
                ),
            )
        } finally {
            client.stop()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun modePickerKeepsAllProtocolDefinedControllerMusicModesReachable() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val client = AndroidMelkLightingClient(activity.applicationContext)
        try {
            val panel = LightingPanel(activity, client, onRequestBluetooth = {})
            val state = MobileMelkLightingRestoreStateDto(true, 255u, 138u, 80u, 85u, MobileLightingPlaybackDto.Solid)
            panel.render(
                LightingPresentation(
                    MobileMelkLightingSessionSnapshotDto(MobileMelkLightingSessionStateDto.Ready, "melk-1", "LED strip", 0u, true),
                    emptyList(), "melk-1", "LED strip", null, true, state, state, emptyList(),
                    permissionMissing = false,
                ),
            )
            assertNull(panel.findViewWithTag<View>("lighting.effect.selector"))
            assertNotNull(panel.findViewWithTag<View>("lighting.swatches"))
            assertTrue(checkNotNull(panel.findViewWithTag<View>("lighting.mode.selector")).performClick())
            val modeDialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertEquals(3, modeDialog.listView.adapter.count)
            modeDialog.listView.performItemClick(
                modeDialog.listView.getChildAt(2),
                2,
                modeDialog.listView.adapter.getItemId(2),
            )
            assertEquals(CutoutUi(activity).label("lighting.page.music"),
                panel.findViewWithTag<TextView>("lighting.mode.current")?.text?.toString())
            assertNull(panel.findViewWithTag<View>("lighting.sample_strip"))
            assertTrue(checkNotNull(panel.findViewWithTag<View>("lighting.music.selector")).performClick())
            val musicDialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertEquals(8, musicDialog.listView.adapter.count)
        } finally {
            client.stop()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun scheduleStartsUnconfiguredAndSubmitsExplicitDraftWithoutFakeDefaults() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val client = AndroidMelkLightingClient(activity.applicationContext)
        val submitted = mutableListOf<Pair<MobileMelkScheduleDto, MobileMelkClockDto>>()
        try {
            val panel = LightingPanel(
                activity,
                client,
                onRequestBluetooth = {},
                onSubmitSchedule = { schedule, clock ->
                    submitted += schedule to clock
                    true
                },
            )
            val ready = LightingPresentation(
                snapshot = MobileMelkLightingSessionSnapshotDto(
                    MobileMelkLightingSessionStateDto.Ready, "melk-1", "LED strip", 0u, true,
                ),
                candidates = emptyList(),
                pairedIdentifier = "melk-1",
                alias = "LED strip",
                associatedVehicle = null,
                restoreEnabled = true,
                requested = MobileMelkLightingRestoreStateDto(true, 255u, 138u, 80u, 85u, null),
                confirmed = MobileMelkLightingRestoreStateDto(true, 255u, 138u, 80u, 85u, null),
                presets = emptyList(),
                permissionMissing = false,
            )
            panel.render(ready)
            assertEquals(
                activity.getString(R.string.lighting_schedule_not_configured),
                panel.findViewWithTag<TextView>("lighting.schedule.summary")?.text?.toString(),
            )
            assertTrue(checkNotNull(panel.findViewWithTag<View>("lighting.schedule.row")).performClick())
            assertFalse(panel.submitScheduleDraft())
            assertNotNull(panel.findViewWithTag<View>("lighting.schedule.error"))
            assertTrue(submitted.isEmpty())

            panel.setScheduleDraftTime(21, 30)
            val clockSource = Calendar.getInstance().apply {
                set(Calendar.HOUR_OF_DAY, 14)
                set(Calendar.MINUTE, 15)
                set(Calendar.SECOND, 5)
                set(Calendar.DAY_OF_WEEK, Calendar.WEDNESDAY)
            }
            assertTrue(panel.submitScheduleDraft(clockSource))
            assertEquals(1, submitted.size)
            assertEquals(MobileMelkScheduleDto(true, 21u, 30u, 0u, true), submitted.single().first)
            assertEquals(MobileMelkClockDto(14u, 15u, 5u, 3u), submitted.single().second)

            panel.render(
                ready.copy(
                    snapshot = ready.snapshot.copy(commandStatus = 2u),
                ),
            )
            assertTrue(
                panel.findViewWithTag<TextView>("lighting.schedule.summary")?.text?.toString()
                    ?.contains(activity.getString(R.string.lighting_schedule_confirmed_session)) == true,
            )
        } finally {
            client.stop()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun accessoryDetailsStaysCompactAtLargeFontScale() {
        val host = Robolectric.buildActivity(MainActivity::class.java, Intent(
            androidx.test.core.app.ApplicationProvider.getApplicationContext(),
            MainActivity::class.java,
        )).setup().visible()
        val activity = host.get()
        val client = AndroidMelkLightingClient(activity.applicationContext)
        try {
            listOf(1f, 2f).forEach { fontScale ->
                val config = Configuration(activity.resources.configuration).apply { this.fontScale = fontScale }
                val context = activity.createConfigurationContext(config)
                val panel = LightingPanel(context, client, onRequestBluetooth = {})
                activity.setContentView(panel)
                panel.render(
                    LightingPresentation(
                        MobileMelkLightingSessionSnapshotDto(
                            MobileMelkLightingSessionStateDto.Ready, "melk-1", "LED strip", 2u, true,
                        ),
                        emptyList(),
                        "melk-1",
                        "LED strip",
                        null,
                        false,
                        null,
                        null,
                        emptyList(),
                    ),
                )
                val width = (393 * context.resources.displayMetrics.density).toInt()
                val heightLimit = (1600 * context.resources.displayMetrics.density).toInt()
                panel.measure(
                    View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(heightLimit, View.MeasureSpec.AT_MOST),
                )
                panel.layout(0, 0, width, panel.measuredHeight)
                val details = checkNotNull(panel.findViewWithTag<ImageButton>("lighting.accessory.details"))
                assertEquals((44 * context.resources.displayMetrics.density).toInt(), details.measuredWidth)
                val node = details.createAccessibilityNodeInfo()
                assertEquals(ImageButton::class.java.name, node.className)
                assertEquals(CutoutUi(context).label("lighting.accessory.details"), node.contentDescription)
            }
        } finally {
            client.stop()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun sqlitePersistenceMigratesLegacyStoreOnceAndNeverOverwritesExistingRow() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val context = activity.applicationContext
        val preferences = context.getSharedPreferences("lighting.accessories", Context.MODE_PRIVATE)
        preferences.edit().clear().commit()

        fun encodeStore(identifier: String, alias: String): ByteArray {
            val opened = openRgbLightingAccessoryStore(
                MobileRgbLightingStorageSnapshot(
                    storeBytes = null,
                    legacyRecordBytes = null,
                    legacyRestore = null,
                    identifierPolicy = MobileRgbLightingIdentifierPolicy.PLATFORM_SCOPED,
                ),
            )
            opened.store.ensureRecord(identifier, MobileRgbLightingIdentifierPolicy.PLATFORM_SCOPED)
            opened.store.activeRecord()?.setAlias(alias)
            return opened.store.encode()
        }

        val firstBytes = encodeStore("AA:BB:CC:DD:EE:01", "First strip")
        val secondBytes = encodeStore("AA:BB:CC:DD:EE:02", "Second strip")
        val dbFile = context.getDatabasePath("ride.sqlite")
        dbFile.parentFile?.mkdirs()
        val app = context as CutoutApplication
        val readyLatch = CountDownLatch(1)
        app.rides.withDatabase({ db ->
            try {
                db.rgbLightingAccessoryStoreBytes()
            } finally {
                readyLatch.countDown()
            }
        }) { }
        assertTrue(readyLatch.await(5, TimeUnit.SECONDS))
        openRideDatabase(dbFile.absolutePath).use { it.shutdown() }
        val flags = SQLiteDatabase.OPEN_READWRITE or SQLiteDatabase.ENABLE_WRITE_AHEAD_LOGGING
        val previousStoreBytes: ByteArray? = SQLiteDatabase.openDatabase(dbFile.absolutePath, null, flags).use { sqlDb ->
            val current = sqlDb.rawQuery(
                "SELECT store_bytes FROM lighting_accessory_store WHERE id = 1",
                null,
            ).use { cursor ->
                if (cursor.moveToFirst() && !cursor.isNull(0)) cursor.getBlob(0) else null
            }
            sqlDb.execSQL("DELETE FROM lighting_accessory_store WHERE id = 1")
            current
        }
        val database = openRideDatabase(dbFile.absolutePath)
        var firstClient: AndroidMelkLightingClient? = null
        var secondClient: AndroidMelkLightingClient? = null
        try {
            preferences.edit()
                .putString("store", Base64.encodeToString(firstBytes, Base64.NO_WRAP))
                .commit()

            val firstLoaded = CountDownLatch(1)
            firstClient = AndroidMelkLightingClient(context) { database }
            val firstObserver = firstClient.addObserver { state ->
                if (state.pairedIdentifier == "AA:BB:CC:DD:EE:01" && state.alias == "First strip") {
                    firstLoaded.countDown()
                }
            }
            assertTrue(awaitWithMainLooper(firstLoaded, 5, TimeUnit.SECONDS))
            firstObserver.close()
            assertNull(preferences.getString("store", null))
            assertTrue(database.rgbLightingAccessoryStoreBytes()?.contentEquals(firstBytes) == true)

            preferences.edit()
                .putString("store", Base64.encodeToString(secondBytes, Base64.NO_WRAP))
                .commit()

            val secondLoaded = CountDownLatch(1)
            secondClient = AndroidMelkLightingClient(context) { database }
            val secondObserver = secondClient.addObserver { state ->
                if (state.pairedIdentifier == "AA:BB:CC:DD:EE:01" && state.alias == "First strip") {
                    secondLoaded.countDown()
                }
            }
            assertTrue(awaitWithMainLooper(secondLoaded, 5, TimeUnit.SECONDS))
            assertNull(preferences.getString("store", null))

            val renamed = CountDownLatch(1)
            val renameObserver = secondClient.addObserver { state ->
                if (state.pairedIdentifier == "AA:BB:CC:DD:EE:01" && state.alias == "Updated strip") {
                    renamed.countDown()
                }
            }
            secondClient.setAlias("Updated strip")
            assertTrue(awaitWithMainLooper(renamed, 5, TimeUnit.SECONDS))
            renameObserver.close()
            secondObserver.close()
            assertNull(preferences.getString("store", null))

            val persistedBytes = checkNotNull(database.rgbLightingAccessoryStoreBytes())
            val reopened = openRgbLightingAccessoryStore(
                MobileRgbLightingStorageSnapshot(
                    storeBytes = persistedBytes,
                    legacyRecordBytes = null,
                    legacyRestore = null,
                    identifierPolicy = MobileRgbLightingIdentifierPolicy.PLATFORM_SCOPED,
                ),
            )
            assertEquals("AA:BB:CC:DD:EE:01", reopened.store.activeRecord()?.platformIdentifier())
            assertEquals("Updated strip", reopened.store.activeRecord()?.alias())
        } finally {
            secondClient?.close()
            firstClient?.close()
            database.close()
            openRideDatabase(dbFile.absolutePath).use { it.shutdown() }
            SQLiteDatabase.openDatabase(dbFile.absolutePath, null, flags).use { sqlDb ->
                if (previousStoreBytes == null) {
                    sqlDb.execSQL("DELETE FROM lighting_accessory_store WHERE id = 1")
                } else {
                    sqlDb.execSQL(
                        "INSERT INTO lighting_accessory_store (id, store_bytes) VALUES (1, ?) " +
                            "ON CONFLICT(id) DO UPDATE SET store_bytes = excluded.store_bytes",
                        arrayOf<Any>(previousStoreBytes),
                    )
                }
            }
            preferences.edit().clear().commit()
            host.pause().stop().destroy()
        }
    }

    private fun descendants(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) {
            for (index in 0 until view.childCount) {
                yieldAll(descendants(view.getChildAt(index)))
            }
        }
    }
}
