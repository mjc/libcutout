package lol.cutout.ffitest

import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.net.Uri
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs
import lol.cutout.RideVideoExport
import lol.cutout.RideVideoGauges
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.cutout_mobile_ffi.MobileRideDetailSampleInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineHandle
import uniffi.cutout_mobile_ffi.mobileBuildRideDetailTimeline

class RideVideoExportTest {
    @Test
    fun encodesOnePortraitVideoTrackWithNoAudioAndExplicitFrameTimes() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val timeline = mobileBuildRideDetailTimeline(
            listOf(
                MobileRideDetailSampleInputDto(0uL, 400_000_000, -1_050_000_000, 4_000, 700u, 80u, 0u),
                MobileRideDetailSampleInputDto(2_000uL, 400_010_000, -1_050_010_000, 6_000, 500u, 70u, 0u),
            ),
        )
        val handle = MobileRideDetailTimelineHandle(timeline, emptyList())
        val result = CompletableFuture<File?>()
        val canceled = AtomicBoolean(false)
        RideVideoExport(context).generate(
            handle, timeline, RideVideoGauges(true, true, true, false), canceled, {},
        ) { file ->
            handle.close()
            if (!result.complete(file)) file?.delete()
        }
        val file = try {
            checkNotNull(result.get(60, TimeUnit.SECONDS)) { "Encoder failed to produce a ride video" }
        } finally {
            canceled.set(true)
            result.cancel(false)
        }
        val extractor = MediaExtractor()
        try {
            extractor.setDataSource(file.absolutePath)
            val originalLength = file.length()
            assertEquals(1, extractor.trackCount)
            val format = extractor.getTrackFormat(0)
            assertEquals("video/avc", format.getString(MediaFormat.KEY_MIME))
            assertEquals(720, format.getInteger(MediaFormat.KEY_WIDTH))
            assertEquals(1280, format.getInteger(MediaFormat.KEY_HEIGHT))
            extractor.selectTrack(0)
            val timestamps = mutableListOf<Long>()
            while (extractor.sampleTime >= 0) {
                timestamps.add(extractor.sampleTime)
                if (!extractor.advance()) break
            }
            assertEquals(30, timestamps.size)
            timestamps.sorted().forEachIndexed { index, us ->
                // Allow the MP4 timescale to round to the nearest millisecond.
                assertTrue("Unexpected frame time $us at $index", abs(us - index * 1_000_000L / 15) <= 1_000L)
            }
            val importedTimeline = mobileBuildRideDetailTimeline(
                listOf(
                    MobileRideDetailSampleInputDto(0uL, 400_000_000, -1_050_000_000, 4_000, 700u, 80u, 0u),
                    MobileRideDetailSampleInputDto(2_000uL, 400_010_000, -1_050_010_000, 6_000, 500u, 70u, 0u),
                ),
            )
            val importedHandle = MobileRideDetailTimelineHandle(importedTimeline, emptyList())
            val importedResult = CompletableFuture<File?>()
            RideVideoExport(context).generateImported(
                Uri.fromFile(file), -250L, importedHandle, importedTimeline,
                RideVideoGauges(true, true, true, false), AtomicBoolean(false), {},
            ) { derivative ->
                importedHandle.close()
                if (!importedResult.complete(derivative)) derivative?.delete()
            }
            val derivative = checkNotNull(importedResult.get(60, TimeUnit.SECONDS)) { "Imported video derivative failed" }
            try {
                val derivativeExtractor = MediaExtractor()
                try {
                    derivativeExtractor.setDataSource(derivative.absolutePath)
                    assertEquals(1, derivativeExtractor.trackCount)
                    assertTrue(derivativeExtractor.getTrackFormat(0).getString(MediaFormat.KEY_MIME)?.startsWith("video/") == true)
                } finally {
                    derivativeExtractor.release()
                }
                val retriever = MediaMetadataRetriever()
                try {
                    retriever.setDataSource(derivative.absolutePath)
                    assertEquals(null, retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_LOCATION))
                } finally {
                    retriever.release()
                }
                assertTrue(file.exists())
                assertEquals(originalLength, file.length())
            } finally {
                derivative.delete()
            }
        } finally {
            extractor.release()
            file.delete()
        }
    }
}
