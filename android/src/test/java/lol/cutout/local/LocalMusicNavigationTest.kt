package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Rect
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import androidx.test.core.app.ApplicationProvider
import lol.cutout.CutoutApplication
import lol.cutout.MainActivity
import lol.cutout.MusicPanel
import lol.cutout.R
import lol.cutout.ffitest.productionReplayPresentation
import lol.cutout.garageObservationForPresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileMusicCapabilitiesDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto
import uniffi.cutout_mobile_ffi.MobileMusicItemDto
import uniffi.cutout_mobile_ffi.MobileMusicPlaybackStateDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileMusicSnapshotDto
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-night-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalMusicNavigationTest {
    @Test
    fun providerSpecificPlayerRoutesReturnToTheirInvokingScreen() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        context.music.selectProvider(MobileMusicProviderDto.SPOTIFY)
        val host = Robolectric.buildActivity(
            MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.music),
        ).setup().visible()
        val activity = host.get()
        try {
            val decor = activity.window.decorView
            assertTrue(checkNotNull(decor.findViewWithTag<View>("music.player.screen")).isShown)
            assertNull(decor.findViewWithTag<View>("music.soundcloud.player"))
            checkNotNull(decor.findViewWithTag<View>("music.open-settings")).performClick()
            context.music.selectProvider(MobileMusicProviderDto.SOUND_CLOUD)
            Shadows.shadowOf(activity.mainLooper).idle()
            val choose = checkNotNull(decor.findViewWithTag<View>("music.soundcloud.choose-music"))
            assertTrue(choose.isShown)
            choose.performClick()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)
            assertFalse(checkNotNull(decor.findViewWithTag<View>("music.player.screen")).isShown)
            val back = descendants(decor).single {
                it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.back)
            }
            back.performClick()
            assertTrue(choose.isShown)
            assertFalse(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)
            back.performClick()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)
            back.performClick()
            assertFalse(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun musicPanelOwnsInlineProviderSetupAndRideListeningHistorySwitchWithoutSetupRedirect() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val previousProvider = context.music.latestPresentation.selectedProvider
        val previousPolicy = context.music.latestPresentation.historyPolicy
        context.music.selectProvider(MobileMusicProviderDto.SPOTIFY)
        context.music.setHistoryPolicy(MobileMusicHistoryPolicyDto.DISABLED)
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        var accessRequested = 0
        try {
            val panel = MusicPanel(
                activity,
                context.music,
                onRequestListenerAccess = { accessRequested++ },
                useInlineSettings = true,
            )
            activity.setContentView(panel)
            Shadows.shadowOf(activity.mainLooper).idle()
            checkNotNull(panel.findViewWithTag<View>("music.open-settings")).performClick()
            assertNotNull(panel.findViewWithTag<View>("music.provider.spotify"))
            assertNotNull(panel.findViewWithTag<View>("music.provider.soundcloud"))
            val accessButton = checkNotNull(panel.findViewWithTag<View>("music.enable-media-access"))
            assertTrue(accessButton.performClick())
            assertEquals(1, accessRequested)

            val historySwitch = checkNotNull(panel.findViewWithTag<Switch>("music.history.switch"))
            assertFalse(historySwitch.isChecked)
            historySwitch.isChecked = true
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(MobileMusicHistoryPolicyDto.HUMAN_READABLE, context.music.historyPolicyForNewRide())
            historySwitch.isChecked = false
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(MobileMusicHistoryPolicyDto.DISABLED, context.music.historyPolicyForNewRide())

            checkNotNull(panel.findViewWithTag<View>("music.open-player")).performClick()
            assertTrue(checkNotNull(panel.findViewWithTag<View>("music.open-settings")).isShown)
            panel.dispose()
        } finally {
            context.music.selectProvider(previousProvider)
            context.music.setHistoryPolicy(previousPolicy)
            host.pause().stop().destroy()
        }
    }

    @Test
    fun hiddenMusicPlayerCanBeRestoredFromMoreWithoutOpeningAnotherPage() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val preferences = context.getSharedPreferences("cutout.presentation", Context.MODE_PRIVATE)
        val previous = preferences.getBoolean("music.hidden", false)
        preferences.edit().putBoolean("music.hidden", true).commit()
        val host = Robolectric.buildActivity(
            MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.more),
        ).setup().visible()
        try {
            val decor = host.get().window.decorView
            val musicRow = checkNotNull(decor.findViewWithTag<View>("more.music"))
            val restore = checkNotNull(decor.findViewWithTag<View>("music.restore"))
            assertTrue(restore.isShown)
            assertTrue(restore.performClick())
            assertFalse(preferences.getBoolean("music.hidden", true))
            assertEquals(View.GONE, restore.visibility)
            assertSame(musicRow, decor.findViewWithTag<View>("more.music"))
            assertFalse(restore.isShown)
            assertTrue(
                descendants(decor).any {
                    it.isShown && it.isClickable && it.contentDescription?.toString() == context.getString(R.string.camera)
                },
            )
        } finally {
            host.pause().stop().destroy()
            preferences.edit().putBoolean("music.hidden", previous).commit()
        }
    }

    @Test
    fun phoneAlarmsOpenFromTuneAndReturnToItsRetainedConfiguration() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val host = Robolectric.buildActivity(
            MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.configuration),
        ).setup().visible()
        try {
            val activity = host.get()
            context.bluetooth.observe(null)
            context.bluetooth.stopScan()
            Shadows.shadowOf(activity.mainLooper).idle()
            val decor = activity.window.decorView
            val base = productionReplayPresentation()
            val session = checkNotNull(base.session)
            activity.render(
                base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    )),
                ),
            )
            Shadows.shadowOf(activity.mainLooper).idle()
            val open = checkNotNull(decor.findViewWithTag<View>("settings.open-alarms"))
            assertTrue(open.isShown)
            open.performClick()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("phone-alarm.configured")).visibility == View.GONE)
            val back = descendants(decor).single {
                it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.back)
            }
            back.performClick()
            assertTrue(open.isShown)
            assertSame(open, decor.findViewWithTag<View>("settings.open-alarms"))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun musicHistoryOptionsRemainReachableBelowTheInitialSettingsViewport() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        context.music.selectProvider(MobileMusicProviderDto.APPLE_MUSIC)
        val host = Robolectric.buildActivity(
            MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.music_settings),
        ).setup().visible()
        try {
            val decor = host.get().window.decorView
            val density = decor.resources.displayMetrics.density
            val width = (353 * density).toInt()
            val height = (640 * density).toInt()
            repeat(2) {
                decor.measure(
                    View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
                )
                decor.layout(0, 0, width, height)
                decor.viewTreeObserver.dispatchOnPreDraw()
            }
            val panel = checkNotNull(decor.findViewWithTag<ScrollView>("music.settings.screen"))
            val lastPolicy = checkNotNull(panel.findViewWithTag<View>("music.history.policy.human_readable"))
            assertTrue("A short viewport must scroll to the final music policy", panel.canScrollVertically(1))
            panel.isSmoothScrollingEnabled = false
            panel.fullScroll(View.FOCUS_DOWN)
            val visible = Rect()
            assertTrue(lastPolicy.getGlobalVisibleRect(visible))
            assertTrue(visible.height() > 0)
            assertTrue(panel.scrollY > 0)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun soundCloudOpenedFromMoreWhenDisconnectedExposesMusicSettingsAndReturnsToMore() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val previousProvider = context.music.latestPresentation.selectedProvider
        context.music.selectProvider(MobileMusicProviderDto.SOUND_CLOUD)
        val host = Robolectric.buildActivity(
            MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.more),
        ).setup().visible()
        val activity = host.get()
        try {
            val decor = activity.window.decorView
            checkNotNull(decor.findViewWithTag<View>("more.music")).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)

            val settingsButton = checkNotNull(decor.findViewWithTag<View>("music.open-settings"))
            assertTrue(settingsButton.isShown)
            settingsButton.performClick()
            // MusicSettingsPanel renders synchronously on init before looper callbacks run.
            assertTrue(checkNotNull(decor.findViewWithTag<View>("music.settings.screen")).isShown)
            assertNotNull(decor.findViewWithTag<View>("music.provider.apple_music"))

            val backFromSettings = descendants(decor).single {
                it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.back)
            }
            backFromSettings.performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)

            val backFromSoundCloud = descendants(decor).single {
                it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.back)
            }
            backFromSoundCloud.performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertFalse(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.music")).isShown)
        } finally {
            context.music.selectProvider(previousProvider)
            host.pause().stop().destroy()
        }
    }

    @Test
    fun musicOpenedFromRideReturnsToDevicesWhenConnectionDropsToUnverifiedState() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val preferences = context.getSharedPreferences("cutout.presentation", Context.MODE_PRIVATE)
        val previousHidden = preferences.getBoolean("music.hidden", false)
        val previousProvider = context.music.latestPresentation.selectedProvider
        preferences.edit().putBoolean("music.hidden", false).commit()
        context.music.selectProvider(MobileMusicProviderDto.SOUND_CLOUD)
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        val activity = host.get()
        try {
            context.bluetooth.observe(null)
            context.bluetooth.stopScan()
            Shadows.shadowOf(activity.mainLooper).idle()
            val decor = activity.window.decorView
            val base = productionReplayPresentation()
            val session = checkNotNull(base.session)
            activity.render(
                base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    )),
                ),
            )
            context.music.presentSoundCloudSnapshot(
                MobileMusicSnapshotDto(
                    provider = MobileMusicProviderDto.SOUND_CLOUD,
                    sessionId = "sc-ride",
                    state = MobileMusicPlaybackStateDto.PLAYING,
                    item = MobileMusicItemDto("track-1", "Afterglow", "Juniper Radio"),
                    positionMilliseconds = 0uL,
                    durationMilliseconds = 180_000uL,
                    observedAtMs = 1uL,
                    capabilities = MobileMusicCapabilitiesDto(
                        previous = false, play = true, pause = true, next = false, openProvider = false,
                    ),
                ),
            )
            Shadows.shadowOf(activity.mainLooper).idle()
            checkNotNull(decor.findViewWithTag<View>("music.expand")).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)

            activity.render(
                base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.FAILED),
                    )),
                ),
            )
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("music.soundcloud.player")).isShown)

            val backFromSoundCloud = descendants(decor).single {
                it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.back)
            }
            backFromSoundCloud.performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            val devicesTab = checkNotNull(decor.findViewWithTag<View>("navigation.${R.string.devices}"))
            assertTrue(devicesTab.isSelected)
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.ride}"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.devices)).isShown)
        } finally {
            context.music.selectProvider(previousProvider)
            preferences.edit().putBoolean("music.hidden", previousHidden).commit()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun compactPlayerShowsOnDevicesMoreMapAndRideAndReturnsToOpeningTab() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val preferences = context.getSharedPreferences("cutout.presentation", Context.MODE_PRIVATE)
        val previousHidden = preferences.getBoolean("music.hidden", false)
        val previousProvider = context.music.latestPresentation.selectedProvider
        preferences.edit().putBoolean("music.hidden", false).commit()
        context.music.selectProvider(MobileMusicProviderDto.SOUND_CLOUD)
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        val activity = host.get()
        try {
            context.bluetooth.observe(null)
            context.bluetooth.stopScan()
            Shadows.shadowOf(activity.mainLooper).idle()
            val decor = activity.window.decorView
            context.music.presentSoundCloudSnapshot(
                soundCloudPlayingSnapshot("sc-1", "Afterglow"),
            )
            Shadows.shadowOf(activity.mainLooper).idle()

            val compact = checkNotNull(decor.findViewWithTag<View>("music.compact-player"))
            assertEquals(View.VISIBLE, compact.visibility)
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.devices)).isShown)

            // Expand from Devices and return to Devices.
            checkNotNull(decor.findViewWithTag<View>("music.expand")).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(View.GONE, compact.visibility)
            visibleBackButton(activity, decor).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.devices)).isShown)
            assertEquals(View.VISIBLE, compact.visibility)

            // More shows compact player and expand/back returns to More.
            clickNavTab(decor, R.string.more)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.music")).isShown)
            assertEquals(View.VISIBLE, compact.visibility)
            checkNotNull(decor.findViewWithTag<View>("music.expand")).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(View.GONE, compact.visibility)
            visibleBackButton(activity, decor).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.music")).isShown)
            assertEquals(View.VISIBLE, compact.visibility)

            // Map shows compact player while disconnected.
            clickNavTab(decor, R.string.map)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(View.VISIBLE, compact.visibility)

            // Ride shows compact player while connected; Tune hides it.
            val base = productionReplayPresentation()
            val session = checkNotNull(base.session)
            val verified = base.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                )),
            )
            clickNavTab(decor, R.string.devices)
            activity.render(verified)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.ride)).isShown)
            assertEquals(View.VISIBLE, compact.visibility)

            clickNavTab(decor, R.string.configuration)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(View.GONE, compact.visibility)

            // Hiding the player suppresses it on More, Map, Ride, and Devices.
            clickNavTab(decor, R.string.more)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(View.VISIBLE, compact.visibility)
            assertEquals(
                "Afterglow",
                checkNotNull(decor.findViewWithTag<TextView>("more.music.subtitle")).text.toString(),
            )
            MainActivity::class.java.getDeclaredMethod("setMusicHidden", Boolean::class.javaPrimitiveType).apply {
                isAccessible = true
            }.invoke(activity, true)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(View.GONE, compact.visibility)
            assertEquals(View.VISIBLE, checkNotNull(decor.findViewWithTag<View>("music.restore")).visibility)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.music")).isShown)
            assertEquals(
                activity.getString(R.string.music_soundcloud),
                checkNotNull(decor.findViewWithTag<TextView>("more.music.subtitle")).text.toString(),
            )
            clickNavTab(decor, R.string.map)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(View.GONE, compact.visibility)
            clickNavTab(decor, R.string.ride)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(View.GONE, compact.visibility)
            activity.render(
                base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.FAILED),
                    )),
                ),
            )
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.devices)).isShown)
            assertEquals(View.GONE, compact.visibility)
        } finally {
            context.music.selectProvider(previousProvider)
            preferences.edit().putBoolean("music.hidden", previousHidden).commit()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun moreMusicSubtitleReflectsSelectedProviderAndLiveTrackUpdates() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val preferences = context.getSharedPreferences("cutout.presentation", Context.MODE_PRIVATE)
        val previousHidden = preferences.getBoolean("music.hidden", false)
        val previousProvider = context.music.latestPresentation.selectedProvider
        preferences.edit().putBoolean("music.hidden", false).commit()
        context.music.selectProvider(MobileMusicProviderDto.APPLE_MUSIC)
        val host = Robolectric.buildActivity(
            MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.more),
        ).setup().visible()
        val activity = host.get()
        try {
            val decor = activity.window.decorView
            Shadows.shadowOf(activity.mainLooper).idle()
            val subtitle = { checkNotNull(decor.findViewWithTag<TextView>("more.music.subtitle")).text.toString() }

            assertEquals(activity.getString(R.string.music_apple_music), subtitle())

            context.music.selectProvider(MobileMusicProviderDto.SPOTIFY)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(activity.getString(R.string.music_spotify), subtitle())

            context.music.selectProvider(MobileMusicProviderDto.SOUND_CLOUD)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(activity.getString(R.string.music_soundcloud), subtitle())

            context.music.presentSoundCloudSnapshot(soundCloudPlayingSnapshot("sc-live-1", "Afterglow"))
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals("Afterglow", subtitle())

            val search = checkNotNull(decor.findViewWithTag<EditText>("more.search"))
            search.setText("Afterglow")
            assertNotNull(decor.findViewWithTag<View>("more.music"))
            search.setText("")

            context.music.presentSoundCloudSnapshot(soundCloudPlayingSnapshot("sc-live-2", "Night Drive"))
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals("Night Drive", subtitle())
        } finally {
            context.music.selectProvider(previousProvider)
            preferences.edit().putBoolean("music.hidden", previousHidden).commit()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun moreHeaderSubtitleUpdatesFromDisconnectedToVerifiedNicknameAndBack() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val base = productionReplayPresentation()
        val session = checkNotNull(base.session)
        val verified = base.copy(
            link = fixtureLink(session.copy(
                connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
            )),
        )
        val failed = base.copy(
            link = fixtureLink(session.copy(
                connection = session.connection.copy(readiness = MobileConnectionReadinessDto.FAILED),
            )),
        )
        val vehicleId = checkNotNull(session.connection.token?.platformIdentifier)
        awaitDatabase(context) { db ->
            val observation = checkNotNull(garageObservationForPresentation(verified, 10_000uL, 1_000uL))
            val recorder = db.garageSnapshotRecorder()
            try {
                recorder.recordObservation(observation)
            } finally {
                recorder.close()
            }
            db.renameGarageVehicle(vehicleId, "Trail Rig")
        }

        val host = Robolectric.buildActivity(
            MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.more),
        ).setup().visible()
        val activity = host.get()
        try {
            context.bluetooth.observe(null)
            context.bluetooth.stopScan()
            val decor = activity.window.decorView
            awaitDatabase(context) { }
            Shadows.shadowOf(activity.mainLooper).idle()
            val headerSubtitle = { checkNotNull(decor.findViewWithTag<TextView>("more.header.subtitle")).text.toString() }
            val disconnectedText = activity.getString(R.string.tune_disconnected_subtitle)

            assertEquals(disconnectedText, headerSubtitle())

            activity.render(failed)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(disconnectedText, headerSubtitle())

            activity.render(verified)
            awaitDatabase(context) { }
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals("Trail Rig", headerSubtitle())

            activity.render(failed)
            Shadows.shadowOf(activity.mainLooper).idle()
            assertEquals(disconnectedText, headerSubtitle())
        } finally {
            host.pause().stop().destroy()
            awaitDatabase(context) { db -> db.removeGarageVehicle(vehicleId) }
        }
    }

    @Test
    fun alarmAndWatchReturnPagesFallBackToDevicesWhenConnectionDrops() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        val activity = host.get()
        try {
            context.bluetooth.observe(null)
            context.bluetooth.stopScan()
            Shadows.shadowOf(activity.mainLooper).idle()
            val decor = activity.window.decorView
            val base = productionReplayPresentation()
            val session = checkNotNull(base.session)
            val verified = base.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                )),
            )
            val failed = base.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.FAILED),
                )),
            )

            // Phone Alarms opened from Tune falls back to Devices after losing verified connection.
            activity.render(verified)
            Shadows.shadowOf(activity.mainLooper).idle()
            clickNavTab(decor, R.string.configuration)
            Shadows.shadowOf(activity.mainLooper).idle()
            checkNotNull(decor.findViewWithTag<View>("settings.open-alarms")).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertNotNull(decor.findViewWithTag<View>("phone-alarm.configured"))

            activity.render(failed)
            Shadows.shadowOf(activity.mainLooper).idle()
            visibleBackButton(activity, decor).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("navigation.${R.string.devices}")).isSelected)
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.ride}"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.devices)).isShown)

            // Watches with a session-only watchReturnPage falls back to Devices when disconnected.
            activity.render(verified)
            Shadows.shadowOf(activity.mainLooper).idle()
            clickNavTab(decor, R.string.more)
            Shadows.shadowOf(activity.mainLooper).idle()
            checkNotNull(decor.findViewWithTag<View>("more.watches")).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("watches.alarms")).isShown)
            MainActivity::class.java.getDeclaredField("watchReturnPage").apply {
                isAccessible = true
                setInt(activity, R.string.configuration)
            }
            activity.render(failed)
            Shadows.shadowOf(activity.mainLooper).idle()
            visibleBackButton(activity, decor).performClick()
            Shadows.shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("navigation.${R.string.devices}")).isSelected)
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.ride}"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.devices)).isShown)
        } finally {
            host.pause().stop().destroy()
        }
    }

    private fun soundCloudPlayingSnapshot(sessionId: String, title: String) = MobileMusicSnapshotDto(
        provider = MobileMusicProviderDto.SOUND_CLOUD,
        sessionId = sessionId,
        state = MobileMusicPlaybackStateDto.PLAYING,
        item = MobileMusicItemDto("track-$sessionId", title, "Juniper Radio"),
        positionMilliseconds = 0uL,
        durationMilliseconds = 180_000uL,
        observedAtMs = 1uL,
        capabilities = MobileMusicCapabilitiesDto(
            previous = false, play = true, pause = true, next = false, openProvider = false,
        ),
    )

    private fun clickNavTab(decor: View, tabId: Int) {
        assertTrue(checkNotNull(decor.findViewWithTag<View>("navigation.$tabId")).performClick())
    }

    private fun visibleBackButton(activity: MainActivity, decor: View): View = descendants(decor).single {
        it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.back)
    }

    private fun awaitDatabase(
        context: CutoutApplication,
        block: (uniffi.cutout_mobile_ffi.RideDatabaseHandle) -> Unit,
    ) {
        val latch = CountDownLatch(1)
        var failure: Throwable? = null
        context.rides.withDatabase(block) { result ->
            failure = result.exceptionOrNull()
            latch.countDown()
        }
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
        while (!latch.await(10, TimeUnit.MILLISECONDS)) {
            Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
            assertTrue("Timed out waiting for ride database", System.nanoTime() < deadline)
        }
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        failure?.let { throw it }
    }

    private fun descendants(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (index in 0 until view.childCount) yieldAll(descendants(view.getChildAt(index)))
    }
}
