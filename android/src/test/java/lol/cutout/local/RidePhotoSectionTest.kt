package lol.cutout.local

import lol.cutout.RidePhotoTargetSize
import lol.cutout.directRidePhotoBytes
import lol.cutout.photoSampleSize
import lol.cutout.ridePhotoTargetSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class RidePhotoSectionTest {
    @Test
    fun normalizedTargetKeepsLandscapeImagesWithinTheLongEdgeLimit() {
        assertEquals(RidePhotoTargetSize(1600, 800), ridePhotoTargetSize(4000, 2000, 1600))
    }

    @Test
    fun normalizedTargetKeepsPortraitImagesWithinTheLongEdgeLimit() {
        assertEquals(RidePhotoTargetSize(900, 1600), ridePhotoTargetSize(1800, 3200, 1600))
    }

    @Test
    fun normalizedTargetDoesNotUpscaleSmallImages() {
        assertEquals(RidePhotoTargetSize(640, 480), ridePhotoTargetSize(640, 480, 1600))
    }

    @Test
    fun thumbnailDecodeSamplesLargeImagesBeforeAllocatingBitmapPixels() {
        assertEquals(4, photoSampleSize(1600, 800, 320))
        assertEquals(1, photoSampleSize(300, 200, 320))
    }

    @Test
    fun nativePhotoPayloadUsesDirectBufferWithAllBytesRemaining() {
        val jpeg = byteArrayOf(0xff.toByte(), 0xd8.toByte(), 1, 0xff.toByte(), 0xd9.toByte())

        val payload = directRidePhotoBytes(jpeg)

        assertTrue(payload.isDirect)
        assertEquals(jpeg.size, payload.remaining())
    }
}
