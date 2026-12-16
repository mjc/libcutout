package lol.cutout.local

import java.nio.ByteBuffer
import lol.cutout.RideVideoPlane
import lol.cutout.writeRideVideoPixels
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class RideVideoPixelsTest {
    @Test
    fun writesPaddedLumaAndInterleavedChromaFromEachPlanesStartingOffset() {
        val luma = ByteBuffer.allocate(12).apply { position(1) }
        val chroma = ByteBuffer.allocate(6)
        val red = 0xffff0000.toInt()
        val blue = 0xff0000ff.toInt()
        writeRideVideoPixels(
            intArrayOf(red, red, blue, blue, red, red, blue, blue), 4, 2,
            RideVideoPlane(luma, 6, 1),
            RideVideoPlane(chroma.duplicate().apply { position(2) }, 6, 2),
            RideVideoPlane(chroma.duplicate().apply { position(1) }, 6, 2),
        )
        assertArrayEquals(byteArrayOf(0, 82, 82, 41, 41, 0, 0, 82, 82, 41, 41, 0), luma.array())
        assertArrayEquals(byteArrayOf(0, 240.toByte(), 90, 110, 240.toByte(), 0), chroma.array())
        assertEquals(1, luma.position())
    }

    @Test
    fun averagesChromaOverAllFourPixelsAndRejectsTruncatedPlanes() {
        val luma = ByteBuffer.allocate(4)
        val u = ByteBuffer.allocate(1)
        val v = ByteBuffer.allocate(1)
        fun write() = writeRideVideoPixels(
            intArrayOf(0xff0000, 0x00ff00, 0x0000ff, 0xffffff), 2, 2,
            RideVideoPlane(luma, 2, 1), RideVideoPlane(u, 1, 1), RideVideoPlane(v, 1, 1),
        )
        write()
        assertArrayEquals(byteArrayOf(82, 144.toByte(), 41, 235.toByte()), luma.array())
        assertEquals(128.toByte(), u.get(0))
        assertEquals(128.toByte(), v.get(0))
        luma.limit(3)
        assertThrows(IllegalArgumentException::class.java) { write() }
    }
}
