package lol.cutout.local

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.cutout_mobile_ffi.MobileChargingCommunityOwner

class ChargingReportRetryStoreTest {
    private val spot = "820cce49-a9f5-4c54-8a28-89f0608de832"

    @Test
    fun retryUsesTheOriginalRustOperationAcrossNativeHandles() {
        MobileChargingCommunityOwner().use { owner ->
            val generation = owner.currentGeneration()
            val original = owner.prepareReport(spot, "Access changed").use { it.operationId() }
            owner.prepareReport(spot, "edited after timeout").use { retry ->
                assertEquals(original, retry.operationId())
                assertEquals("Access changed", owner.pendingReportMessage(spot))
                assertTrue(owner.acceptReportReceipt(generation, retry))
                owner.prepareReport(spot, "Replacement").use { replacement ->
                    assertNotEquals(original, replacement.operationId())
                    assertFalse(owner.acceptReportReceipt(generation, retry))
                    assertEquals("Replacement", owner.pendingReportMessage(spot))
                }
            }
        }
    }

    @Test
    fun deletionClearsReportsAndInvalidatesLateReceipts() {
        MobileChargingCommunityOwner().use { owner ->
            val generation = owner.currentGeneration()
            owner.prepareReport(spot, "Access changed").use { late ->
                val deletion = owner.beginDeletion()
                assertTrue(owner.finishDeletion(deletion, true))
                assertFalse(owner.acceptReportReceipt(generation, late))
                assertNull(owner.pendingReportMessage(spot))
            }
        }
    }
}
