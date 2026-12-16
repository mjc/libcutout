package lol.cutout

import java.nio.ByteBuffer

/** Per-frame plane layout. A codec can give U and V different views into the same storage. */
internal class RideVideoPlane(
    private val buffer: ByteBuffer,
    private val rowStride: Int,
    private val pixelStride: Int,
) {
    private val start = buffer.position()

    fun validate(width: Int, height: Int) {
        require(rowStride > 0 && pixelStride > 0)
        val rowBytes = (width - 1L) * pixelStride + 1
        require(rowBytes <= rowStride && (height - 1L) * rowStride + rowBytes <= buffer.remaining())
    }

    fun put(row: Int, column: Int, value: Int) {
        buffer.put(start + row * rowStride + column * pixelStride, value.toByte())
    }
}

/** Convert opaque Canvas pixels to limited-range BT.601 YUV 4:2:0. */
internal fun writeRideVideoPixels(
    argb: IntArray,
    width: Int,
    height: Int,
    y: RideVideoPlane,
    u: RideVideoPlane,
    v: RideVideoPlane,
) {
    require(width > 0 && height > 0 && width % 2 == 0 && height % 2 == 0)
    require(width.toLong() * height == argb.size.toLong())
    y.validate(width, height)
    u.validate(width / 2, height / 2)
    v.validate(width / 2, height / 2)
    for (row in 0 until height step 2) {
        for (col in 0 until width step 2) {
            var sumRed = 0
            var sumGreen = 0
            var sumBlue = 0
            for (dy in 0..1) {
                for (dx in 0..1) {
                    val color = argb[(row + dy) * width + col + dx]
                    val red = color ushr 16 and 255
                    val green = color ushr 8 and 255
                    val blue = color and 255
                    y.put(row + dy, col + dx, ((66 * red + 129 * green + 25 * blue + 128) shr 8) + 16)
                    sumRed += red
                    sumGreen += green
                    sumBlue += blue
                }
            }
            // Average a 2×2 block before rounding, so thin text and route lines retain their color.
            u.put(row / 2, col / 2, ((-38 * sumRed - 74 * sumGreen + 112 * sumBlue + 512) shr 10) + 128)
            v.put(row / 2, col / 2, ((112 * sumRed - 94 * sumGreen - 18 * sumBlue + 512) shr 10) + 128)
        }
    }
}
