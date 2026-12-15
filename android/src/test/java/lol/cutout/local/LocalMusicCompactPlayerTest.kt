package lol.cutout.local

import android.view.View
import lol.cutout.AndroidMusicClient
import lol.cutout.AndroidMusicPresentation
import lol.cutout.CutoutApplication
import lol.cutout.MusicCompactPlayer
import lol.cutout.ffitest.MusicCompactPlayerTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileMusicCapabilitiesDto
import uniffi.cutout_mobile_ffi.MobileMusicItemDto
import uniffi.cutout_mobile_ffi.MobileMusicPlaybackStateDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderLifecycle
import uniffi.cutout_mobile_ffi.MobileMusicSnapshotDto

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalMusicCompactPlayerTest : MusicCompactPlayerTest() {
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
}
