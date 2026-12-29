package lol.cutout.local

import android.app.Activity
import android.os.Looper
import lol.cutout.AndroidChargingClient
import lol.cutout.ChargingClientStatus
import lol.cutout.ChargingCredentialRecord
import lol.cutout.RideMapRuntime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileChargingException
import uniffi.cutout_mobile_ffi.MobileChargingIdentityDto
import uniffi.cutout_mobile_ffi.MobileChargingSyncCredentialState
import uniffi.cutout_mobile_ffi.MobileChargingSyncOutcome
import uniffi.cutout_mobile_ffi.MobileChargingSyncResult
import uniffi.cutout_mobile_ffi.MobileChargingSyncSummaryDto
import uniffi.cutout_mobile_ffi.MobileCommunityAccountDeletionReceiptDto
import java.io.IOException
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class AndroidChargingRegistrationTest {
    @Test
    fun lostRegistrationClaimUsesReadyCredentialWithoutRegistering() {
        withClient { client ->
            val ready = ChargingCredentialRecord.Ready("identity-ready", TOKEN)
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()
            val refreshCalls = AtomicInteger()
            val syncTokens = CopyOnWriteArrayList<String>()

            client.loadCredential = {
                if (loadCalls.incrementAndGet() == 1) null else ready
            }
            client.beginRegistrationClaim = { false }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.refreshPublicDirectory = {
                refreshCalls.incrementAndGet()
                syncedSummary(downloaded = 1u)
            }
            client.synchronizeDirectory = { _, token ->
                syncTokens.add(token)
                syncedSummary(downloaded = 3u, uploaded = 1u)
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(0, registerCalls.get())
            assertEquals(0, refreshCalls.get())
            assertEquals(listOf(TOKEN), syncTokens.toList())
            assertEquals(MobileChargingSyncCredentialState.READY, status.credentialState)
            assertEquals(MobileChargingSyncResult.SYNCED, status.result)
            assertEquals(3u, status.downloaded)
            assertEquals(1u, status.uploaded)
            assertEquals(TIMESTAMP_MS, status.lastUpdatedMilliseconds)
            assertNull(status.message)
        }
    }

    @Test
    fun lostRegistrationClaimReconcilesDeletedAndDeletionPendingRecords() {
        val cases = listOf(
            ChargingCredentialRecord.Deleted to MobileChargingSyncCredentialState.DELETED,
            ChargingCredentialRecord.DeletionPending("identity-del", TOKEN) to
                MobileChargingSyncCredentialState.DELETION_PENDING,
        )
        for ((persisted, expectedState) in cases) {
            withClient { client ->
                val loadCalls = AtomicInteger()
                val registerCalls = AtomicInteger()
                val syncCalls = AtomicInteger()
                val refreshCalls = AtomicInteger()

                client.loadCredential = {
                    if (loadCalls.incrementAndGet() == 1) null else persisted
                }
                client.beginRegistrationClaim = { false }
                client.registerIdentity = {
                    registerCalls.incrementAndGet()
                    MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
                }
                client.synchronizeDirectory = { _, _ ->
                    syncCalls.incrementAndGet()
                    syncedSummary()
                }
                client.refreshPublicDirectory = {
                    refreshCalls.incrementAndGet()
                    syncedSummary(downloaded = 2u)
                }
                client.readDirectoryTimestamp = { TIMESTAMP_MS }

                val status = sync(client)

                assertEquals(0, registerCalls.get())
                assertEquals(0, syncCalls.get())
                assertEquals(1, refreshCalls.get())
                assertEquals(expectedState, status.credentialState)
                assertEquals(MobileChargingSyncResult.SYNCED, status.result)
                assertEquals(2u, status.downloaded)
                assertNull(status.message)
            }
        }
    }

    @Test
    fun lostRegistrationClaimReconcilesStartedAndMissingRecordsToUncertain() {
        val cases = listOf(
            ChargingCredentialRecord.RegistrationStarted,
            null,
        )
        for (persisted in cases) {
            withClient { client ->
                val loadCalls = AtomicInteger()
                val registerCalls = AtomicInteger()
                val syncCalls = AtomicInteger()
                val refreshCalls = AtomicInteger()

                client.loadCredential = {
                    if (loadCalls.incrementAndGet() == 1) null else persisted
                }
                client.beginRegistrationClaim = { false }
                client.registerIdentity = {
                    registerCalls.incrementAndGet()
                    MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
                }
                client.synchronizeDirectory = { _, _ ->
                    syncCalls.incrementAndGet()
                    syncedSummary()
                }
                client.refreshPublicDirectory = {
                    refreshCalls.incrementAndGet()
                    syncedSummary(downloaded = 2u)
                }
                client.readDirectoryTimestamp = { TIMESTAMP_MS }

                val status = sync(client)

                assertEquals(0, registerCalls.get())
                assertEquals(0, syncCalls.get())
                assertEquals(1, refreshCalls.get())
                assertEquals(MobileChargingSyncCredentialState.REGISTRATION_STARTED, status.credentialState)
                assertEquals(MobileChargingSyncResult.SYNCED, status.result)
                assertEquals("Registration needs an explicit retry.", status.message)
            }
        }
    }

    @Test
    fun lostRegistrationClaimWithUnreadableReloadPublishesStorageUnavailableOverDirectorySuccess() {
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()
            val syncCalls = AtomicInteger()
            val refreshCalls = AtomicInteger()

            client.loadCredential = {
                if (loadCalls.incrementAndGet() == 1) null else throw IOException("keystore unreadable")
            }
            client.beginRegistrationClaim = { false }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.synchronizeDirectory = { _, _ ->
                syncCalls.incrementAndGet()
                syncedSummary()
            }
            client.refreshPublicDirectory = {
                refreshCalls.incrementAndGet()
                syncedSummary(downloaded = 2u)
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(0, registerCalls.get())
            assertEquals(0, syncCalls.get())
            assertEquals(1, refreshCalls.get())
            assertEquals(MobileChargingSyncCredentialState.UNREADABLE, status.credentialState)
            assertEquals(MobileChargingSyncResult.STORAGE_UNAVAILABLE, status.result)
            assertEquals(2u, status.downloaded)
            assertNull(status.message)
        }
    }

    @Test
    fun registrationFailureWithStartedRecordReconcilesToUncertain() {
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()
            val saveCalls = AtomicInteger()
            val syncCalls = AtomicInteger()
            val refreshCalls = AtomicInteger()

            client.loadCredential = {
                if (loadCalls.incrementAndGet() == 1) null else ChargingCredentialRecord.RegistrationStarted
            }
            client.beginRegistrationClaim = { true }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                throw MobileChargingException.Network()
            }
            client.saveRegisteredIdentity = { _, _ ->
                saveCalls.incrementAndGet()
            }
            client.synchronizeDirectory = { _, _ ->
                syncCalls.incrementAndGet()
                syncedSummary()
            }
            client.refreshPublicDirectory = {
                refreshCalls.incrementAndGet()
                syncedSummary(downloaded = 2u)
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(1, registerCalls.get())
            assertEquals(0, saveCalls.get())
            assertEquals(0, syncCalls.get())
            assertEquals(1, refreshCalls.get())
            assertEquals(MobileChargingSyncCredentialState.REGISTRATION_STARTED, status.credentialState)
            assertEquals(MobileChargingSyncResult.SYNCED, status.result)
            assertEquals(2u, status.downloaded)
            assertEquals("Registration outcome is uncertain. Retry to continue.", status.message)
        }
    }

    @Test
    fun explicitRetryRegistrationFailureWithStartedRecordRemainsUncertain() {
        withClient { client ->
            val beginCalls = AtomicInteger()
            val registerCalls = AtomicInteger()
            val refreshCalls = AtomicInteger()

            client.loadCredential = { ChargingCredentialRecord.RegistrationStarted }
            client.beginRegistrationClaim = {
                beginCalls.incrementAndGet()
                true
            }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                throw MobileChargingException.Network()
            }
            client.refreshPublicDirectory = {
                refreshCalls.incrementAndGet()
                syncedSummary(downloaded = 1u)
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client, explicitRetry = true)

            assertEquals(0, beginCalls.get())
            assertEquals(1, registerCalls.get())
            assertEquals(1, refreshCalls.get())
            assertEquals(MobileChargingSyncCredentialState.REGISTRATION_STARTED, status.credentialState)
            assertEquals(MobileChargingSyncResult.SYNCED, status.result)
            assertEquals("Registration outcome is uncertain. Retry to continue.", status.message)
        }
    }

    @Test
    fun registrationFailureWithUnreadableReloadPublishesStorageUnavailable() {
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()
            val syncCalls = AtomicInteger()
            val refreshCalls = AtomicInteger()

            client.loadCredential = {
                if (loadCalls.incrementAndGet() == 1) null else throw IOException("keystore locked")
            }
            client.beginRegistrationClaim = { true }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                throw MobileChargingException.Network()
            }
            client.synchronizeDirectory = { _, _ ->
                syncCalls.incrementAndGet()
                syncedSummary()
            }
            client.refreshPublicDirectory = {
                refreshCalls.incrementAndGet()
                syncedSummary(downloaded = 2u)
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(1, registerCalls.get())
            assertEquals(0, syncCalls.get())
            assertEquals(1, refreshCalls.get())
            assertEquals(MobileChargingSyncCredentialState.UNREADABLE, status.credentialState)
            assertEquals(MobileChargingSyncResult.STORAGE_UNAVAILABLE, status.result)
            assertEquals(2u, status.downloaded)
            assertNull(status.message)
        }
    }

    @Test
    fun beginRegistrationClaimFailureReconcilesPersistedStateAndUnreadableReload() {
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()

            client.loadCredential = {
                if (loadCalls.incrementAndGet() == 1) null else ChargingCredentialRecord.RegistrationStarted
            }
            client.beginRegistrationClaim = { throw IllegalStateException("write failed") }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.refreshPublicDirectory = { syncedSummary(downloaded = 1u) }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val uncertain = sync(client)

            assertEquals(0, registerCalls.get())
            assertEquals(MobileChargingSyncCredentialState.REGISTRATION_STARTED, uncertain.credentialState)
            assertEquals(MobileChargingSyncResult.SYNCED, uncertain.result)
            assertEquals("Registration outcome is uncertain. Retry to continue.", uncertain.message)
        }

        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()

            client.loadCredential = {
                if (loadCalls.incrementAndGet() == 1) null else throw IOException("read failed")
            }
            client.beginRegistrationClaim = { throw IllegalStateException("write failed") }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.refreshPublicDirectory = { syncedSummary(downloaded = 1u) }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val unavailable = sync(client)

            assertEquals(0, registerCalls.get())
            assertEquals(MobileChargingSyncCredentialState.UNREADABLE, unavailable.credentialState)
            assertEquals(MobileChargingSyncResult.STORAGE_UNAVAILABLE, unavailable.result)
            assertNull(unavailable.message)
        }
    }

    @Test
    fun saveIdentityFailureAfterRegistrationReconcilesToUncertain() {
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()
            val saveCalls = AtomicInteger()
            val syncCalls = AtomicInteger()

            client.loadCredential = {
                if (loadCalls.incrementAndGet() == 1) null else ChargingCredentialRecord.RegistrationStarted
            }
            client.beginRegistrationClaim = { true }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("identity-new", TOKEN)
            }
            client.saveRegisteredIdentity = { _, _ ->
                saveCalls.incrementAndGet()
                throw IllegalStateException("persist failed")
            }
            client.synchronizeDirectory = { _, _ ->
                syncCalls.incrementAndGet()
                syncedSummary()
            }
            client.refreshPublicDirectory = { syncedSummary(downloaded = 3u) }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(1, registerCalls.get())
            assertEquals(1, saveCalls.get())
            assertEquals(0, syncCalls.get())
            assertEquals(MobileChargingSyncCredentialState.REGISTRATION_STARTED, status.credentialState)
            assertEquals(MobileChargingSyncResult.SYNCED, status.result)
            assertEquals("Registration outcome is uncertain. Retry to continue.", status.message)
        }
    }

    @Test
    fun registrationFailurePublishesRustResultOverrideInsteadOfDirectorySuccess() {
        val cases = listOf(
            OverrideCase(
                error = MobileChargingException.Network(),
                persisted = null,
                expectedState = MobileChargingSyncCredentialState.MISSING,
                expectedResult = MobileChargingSyncResult.OFFLINE,
            ),
            OverrideCase(
                error = MobileChargingException.Throttled(),
                persisted = ChargingCredentialRecord.Ready("identity-ready", TOKEN),
                expectedState = MobileChargingSyncCredentialState.READY,
                expectedResult = MobileChargingSyncResult.THROTTLED,
            ),
            OverrideCase(
                error = IllegalStateException("unexpected"),
                persisted = ChargingCredentialRecord.Deleted,
                expectedState = MobileChargingSyncCredentialState.DELETED,
                expectedResult = MobileChargingSyncResult.SYNCED,
            ),
            OverrideCase(
                error = IllegalStateException("unexpected"),
                persisted = ChargingCredentialRecord.DeletionPending("identity-del", TOKEN),
                expectedState = MobileChargingSyncCredentialState.DELETION_PENDING,
                expectedResult = MobileChargingSyncResult.SYNCED,
            ),
        )

        for (case in cases) {
            withClient { client ->
                val loadCalls = AtomicInteger()

                client.loadCredential = {
                    if (loadCalls.incrementAndGet() == 1) null else case.persisted
                }
                client.beginRegistrationClaim = { true }
                client.registerIdentity = { throw case.error }
                client.refreshPublicDirectory = { syncedSummary(downloaded = 4u) }
                client.readDirectoryTimestamp = { TIMESTAMP_MS }

                val status = sync(client)

                assertEquals(case.expectedState, status.credentialState)
                assertEquals(case.expectedResult, status.result)
                assertEquals(4u, status.downloaded)
                assertNull(status.message)
            }
        }
    }

    @Test
    fun publicRefreshReconcilesDeletionPendingFenceAndPreservesResultOverride() {
        withClient { client ->
            val ready = ChargingCredentialRecord.Ready("identity-ready", TOKEN)
            val registerCalls = AtomicInteger()
            val syncCalls = AtomicInteger()
            val refreshCalls = AtomicInteger()

            // Leave Rust's communityOwner in deletion_pending while the readable record is still Ready.
            client.loadCredential = { ready }
            client.markDeletionPending = {}
            val deleteResult = awaitDeleteAccount(client)
            assertTrue("Expected incomplete deletion failure", deleteResult.isFailure)

            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.synchronizeDirectory = { _, _ ->
                syncCalls.incrementAndGet()
                syncedSummary()
            }
            client.refreshPublicDirectory = {
                refreshCalls.incrementAndGet()
                syncedSummary(downloaded = 5u)
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(0, registerCalls.get())
            assertEquals(0, syncCalls.get())
            assertEquals(1, refreshCalls.get())
            assertEquals(MobileChargingSyncCredentialState.READY, status.credentialState)
            assertEquals(MobileChargingSyncResult.STORAGE_UNAVAILABLE, status.result)
            assertEquals(5u, status.downloaded)
            assertNull(status.message)
        }
    }

    @Test
    fun nonRegistrationErrorsDuringSyncAndPublicRefreshAreNotMisclassified() {
        // Case A: authenticated sync throws an unexpected exception.
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()

            client.loadCredential = {
                loadCalls.incrementAndGet()
                ChargingCredentialRecord.Ready("identity-ready", TOKEN)
            }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.synchronizeDirectory = { _, _ -> throw IllegalStateException("db error") }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(1, loadCalls.get())
            assertEquals(0, registerCalls.get())
            assertEquals(MobileChargingSyncCredentialState.READY, status.credentialState)
            assertEquals(MobileChargingSyncResult.STORAGE_UNAVAILABLE, status.result)
            assertNull(status.message)
        }

        // Case B: authenticated sync reports Unauthorized.
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()
            val refreshCalls = AtomicInteger()

            client.loadCredential = {
                loadCalls.incrementAndGet()
                ChargingCredentialRecord.Ready("identity-ready", TOKEN)
            }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.synchronizeDirectory = { _, _ -> throw MobileChargingException.Unauthorized() }
            client.refreshPublicDirectory = {
                refreshCalls.incrementAndGet()
                syncedSummary(downloaded = 2u)
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(1, loadCalls.get())
            assertEquals(0, registerCalls.get())
            assertEquals(1, refreshCalls.get())
            assertEquals(MobileChargingSyncCredentialState.READY, status.credentialState)
            assertEquals(MobileChargingSyncResult.AUTHENTICATION_REQUIRED, status.result)
            assertNull(status.message)
        }

        // Case C: public refresh with RegistrationStarted (no explicit retry) throws Throttled.
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()

            client.loadCredential = {
                loadCalls.incrementAndGet()
                ChargingCredentialRecord.RegistrationStarted
            }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.refreshPublicDirectory = { throw MobileChargingException.Throttled() }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client, explicitRetry = false)

            assertEquals(1, loadCalls.get())
            assertEquals(0, registerCalls.get())
            assertEquals(MobileChargingSyncCredentialState.REGISTRATION_STARTED, status.credentialState)
            assertEquals(MobileChargingSyncResult.THROTTLED, status.result)
            assertEquals("Registration outcome is uncertain. Retry to continue.", status.message)
        }

        // Case D: public refresh with Deleted throws an unexpected exception.
        withClient { client ->
            val loadCalls = AtomicInteger()
            val registerCalls = AtomicInteger()

            client.loadCredential = {
                loadCalls.incrementAndGet()
                ChargingCredentialRecord.Deleted
            }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("unexpected", OTHER_TOKEN)
            }
            client.refreshPublicDirectory = { throw IllegalStateException("disk full") }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            val status = sync(client)

            assertEquals(1, loadCalls.get())
            assertEquals(0, registerCalls.get())
            assertEquals(MobileChargingSyncCredentialState.DELETED, status.credentialState)
            assertEquals(MobileChargingSyncResult.STORAGE_UNAVAILABLE, status.result)
            assertNull(status.message)
        }
    }

    @Test
    fun overlappingSyncCallersCoalesceIntoSingleFollowUpWithoutDroppingWork() {
        withClient { client ->
            val syncCalls = AtomicInteger()
            val firstStarted = CountDownLatch(1)
            val releaseFirst = CountDownLatch(1)
            val firstCompleted = CountDownLatch(1)
            val secondCompleted = CountDownLatch(1)
            val thirdCompleted = CountDownLatch(1)
            val firstResult = AtomicReference<Result<ChargingClientStatus>?>()
            val secondResult = AtomicReference<Result<ChargingClientStatus>?>()
            val thirdResult = AtomicReference<Result<ChargingClientStatus>?>()

            client.loadCredential = { ChargingCredentialRecord.Ready("identity-ready", TOKEN) }
            client.synchronizeDirectory = { _, _ ->
                when (syncCalls.incrementAndGet()) {
                    1 -> {
                        firstStarted.countDown()
                        check(releaseFirst.await(10, TimeUnit.SECONDS)) { "First sync gate was not released" }
                        syncedSummary(downloaded = 1u)
                    }
                    else -> syncedSummary(downloaded = 4u)
                }
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            try {
                client.synchronize(explicitRetry = false) { result ->
                    firstResult.set(result)
                    firstCompleted.countDown()
                }
                assertTrue(awaitWithMainLooper(firstStarted, 5, TimeUnit.SECONDS))

                client.synchronize(explicitRetry = false) { result ->
                    secondResult.set(result)
                    secondCompleted.countDown()
                }
                client.synchronize(explicitRetry = false) { result ->
                    thirdResult.set(result)
                    thirdCompleted.countDown()
                }
                assertTrue(awaitWithMainLooper(secondCompleted, 5, TimeUnit.SECONDS))
                assertTrue(awaitWithMainLooper(thirdCompleted, 5, TimeUnit.SECONDS))
                assertEquals(MobileChargingSyncCredentialState.MISSING, secondResult.get()?.getOrThrow()?.credentialState)
                assertEquals(MobileChargingSyncCredentialState.MISSING, thirdResult.get()?.getOrThrow()?.credentialState)
            } finally {
                releaseFirst.countDown()
            }

            assertTrue(awaitWithMainLooper(firstCompleted, 5, TimeUnit.SECONDS))
            val initialStatus = firstResult.get()?.getOrThrow()
            assertEquals(1u, initialStatus?.downloaded)
            assertTrue(
                "Coalesced follow-up sync did not publish updated status",
                awaitUntil(5, TimeUnit.SECONDS) {
                    syncCalls.get() == 2 &&
                        client.status.credentialState == MobileChargingSyncCredentialState.READY &&
                        client.status.downloaded == 4u
                },
            )
            drainChargingWorker(client)
            assertEquals(2, syncCalls.get())
            assertEquals(MobileChargingSyncResult.SYNCED, client.status.result)
        }
    }

    @Test
    fun overlappingExplicitRetryUpgradesQueuedFollowUpSync() {
        withClient { client ->
            val stored = AtomicReference<ChargingCredentialRecord?>(ChargingCredentialRecord.RegistrationStarted)
            val savedIdentity = AtomicReference<Pair<String, String>?>()
            val refreshCalls = AtomicInteger()
            val registerCalls = AtomicInteger()
            val syncTokens = CopyOnWriteArrayList<String>()
            val refreshStarted = CountDownLatch(1)
            val releaseRefresh = CountDownLatch(1)
            val firstCompleted = CountDownLatch(1)
            val secondCompleted = CountDownLatch(1)

            client.loadCredential = { stored.get() }
            client.registerIdentity = {
                registerCalls.incrementAndGet()
                MobileChargingIdentityDto("identity-retried", TOKEN)
            }
            client.saveRegisteredIdentity = { id, token ->
                savedIdentity.set(id to token)
                stored.set(ChargingCredentialRecord.Ready(id, token))
            }
            client.refreshPublicDirectory = {
                refreshCalls.incrementAndGet()
                refreshStarted.countDown()
                check(releaseRefresh.await(10, TimeUnit.SECONDS)) { "Public refresh gate was not released" }
                syncedSummary(downloaded = 1u)
            }
            client.synchronizeDirectory = { _, token ->
                syncTokens.add(token)
                syncedSummary(downloaded = 6u)
            }
            client.readDirectoryTimestamp = { TIMESTAMP_MS }

            try {
                client.synchronize(explicitRetry = false) {
                    firstCompleted.countDown()
                }
                assertTrue(awaitWithMainLooper(refreshStarted, 5, TimeUnit.SECONDS))

                client.synchronize(explicitRetry = true) {
                    secondCompleted.countDown()
                }
                assertTrue(awaitWithMainLooper(secondCompleted, 5, TimeUnit.SECONDS))
            } finally {
                releaseRefresh.countDown()
            }

            assertTrue(awaitWithMainLooper(firstCompleted, 5, TimeUnit.SECONDS))
            assertTrue(
                "Queued explicit retry follow-up did not register and sync",
                awaitUntil(5, TimeUnit.SECONDS) {
                    client.status.credentialState == MobileChargingSyncCredentialState.READY &&
                        client.status.downloaded == 6u
                },
            )
            drainChargingWorker(client)
            assertEquals(1, refreshCalls.get())
            assertEquals(1, registerCalls.get())
            assertEquals("identity-retried" to TOKEN, savedIdentity.get())
            assertEquals(listOf(TOKEN), syncTokens.toList())
            assertEquals(MobileChargingSyncResult.SYNCED, client.status.result)
        }
    }

    private fun withClient(block: (AndroidChargingClient) -> Unit) {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        val client = AndroidChargingClient(activity, runtime)
        try {
            block(client)
        } finally {
            client.close()
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    private fun sync(client: AndroidChargingClient, explicitRetry: Boolean = false): ChargingClientStatus {
        val done = CountDownLatch(1)
        val outcome = AtomicReference<Result<ChargingClientStatus>?>()
        client.synchronize(explicitRetry) { result ->
            outcome.set(result)
            done.countDown()
        }
        assertTrue("Charging sync callback timed out", awaitWithMainLooper(done, 5, TimeUnit.SECONDS))
        return checkNotNull(outcome.get()) { "Charging sync completed without a result" }.getOrThrow()
    }

    private fun awaitDeleteAccount(
        client: AndroidChargingClient,
    ): Result<MobileCommunityAccountDeletionReceiptDto> {
        val done = CountDownLatch(1)
        val outcome = AtomicReference<Result<MobileCommunityAccountDeletionReceiptDto>?>()
        client.deleteAccount { result ->
            outcome.set(result)
            done.countDown()
        }
        assertTrue("Account deletion callback timed out", awaitWithMainLooper(done, 5, TimeUnit.SECONDS))
        return checkNotNull(outcome.get()) { "Account deletion completed without a result" }
    }

    private fun drainChargingWorker(client: AndroidChargingClient) {
        val done = CountDownLatch(1)
        client.withDatabase({ Unit }) { done.countDown() }
        assertTrue("Charging worker did not drain", awaitWithMainLooper(done, 5, TimeUnit.SECONDS))
    }

    private fun awaitUntil(timeout: Long, unit: TimeUnit, predicate: () -> Boolean): Boolean {
        val deadline = System.nanoTime() + unit.toNanos(timeout)
        val mainLooper = shadowOf(Looper.getMainLooper())
        var pollMillis = 1L
        while (System.nanoTime() < deadline) {
            mainLooper.idle()
            if (predicate()) return true
            val remaining = deadline - System.nanoTime()
            if (remaining > 0) {
                Thread.sleep(minOf(pollMillis, TimeUnit.NANOSECONDS.toMillis(remaining).coerceAtLeast(1L)))
                pollMillis = minOf(pollMillis * 2, 10L)
            }
        }
        mainLooper.idle()
        return predicate()
    }

    private fun syncedSummary(
        pendingCount: UInt = 0u,
        downloaded: UInt = 0u,
        uploaded: UInt = 0u,
    ): MobileChargingSyncSummaryDto = MobileChargingSyncSummaryDto(
        pendingCount = pendingCount,
        downloaded = downloaded,
        uploaded = uploaded,
        outcome = MobileChargingSyncOutcome.Finished(MobileChargingSyncResult.SYNCED),
    )

    private data class OverrideCase(
        val error: Exception,
        val persisted: ChargingCredentialRecord?,
        val expectedState: MobileChargingSyncCredentialState,
        val expectedResult: MobileChargingSyncResult,
    )

    private companion object {
        val TOKEN = "a1".repeat(32)
        val OTHER_TOKEN = "b2".repeat(32)
        const val TIMESTAMP_MS: ULong = 12_345UL
    }
}
