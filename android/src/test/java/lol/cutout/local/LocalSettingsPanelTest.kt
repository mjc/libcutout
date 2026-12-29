package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import android.app.Activity
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.Switch
import android.widget.TextView
import java.time.Duration
import lol.cutout.BlePresentation
import lol.cutout.CutoutUi
import lol.cutout.SettingsPanel
import lol.cutout.ffitest.SettingsPanelTest
import lol.cutout.ffitest.productionReplayPresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock
import java.math.BigDecimal
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.MobileBmsAlertLevelDto
import uniffi.cutout_mobile_ffi.MobileBmsGroupSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyConfidenceDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmPreferencesDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveAvailabilityDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveUnavailableReasonDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileReadbackAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileSettingAccessDto
import uniffi.cutout_mobile_ffi.MobileSettingControlDto
import uniffi.cutout_mobile_ffi.MobileSettingGroupDto
import uniffi.cutout_mobile_ffi.MobileSettingIdDto
import uniffi.cutout_mobile_ffi.MobileSettingSnapshotDto
import uniffi.cutout_mobile_ffi.MobileSettingStatusDto
import uniffi.cutout_mobile_ffi.MobileSettingValueDto
import uniffi.cutout_mobile_ffi.MobileSettingValueSourceDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileBatteryCapacitySourceDto
import uniffi.cutout_mobile_ffi.MobileBatterySetupDto
import uniffi.cutout_mobile_ffi.MobileBatteryVariantDto
import uniffi.cutout_mobile_ffi.MobileBatteryDraftDto
import uniffi.cutout_mobile_ffi.MobileBatterySetupException
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageReading

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalSettingsPanelTest : SettingsPanelTest() {
    @Test
    fun unknownBatteryCanCancelThenReopenCapacityEntry() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val replay = productionReplayPresentation()
            val unknown = MobileBatterySetupDto(
                revision = 0UL,
                source = MobileBatteryCapacitySourceDto.UNKNOWN,
                capacityWh = null,
                savedWh = null,
                automaticWh = null,
                seriesCells = null,
                candidates = emptyList(),
                needsReview = false,
                canEdit = true,
                packRevision = 0UL,
                selectedVariantId = null,
                confirmedSeriesCells = null,
            )
            val panel = SettingsPanel(activity, "battery-unknown-reopen", submit = { _, _, _, _ -> })
            activity.setContentView(panel)
            panel.renderTuneContext(replay.copy(batterySetup = unknown))
            panel.findViewWithTag<View>("tune.open-battery-setup").performClick()
            val editor = panel.findViewWithTag<View>("battery.setup.form")
            assertEquals(View.VISIBLE, editor.visibility)
            panel.findViewWithTag<View>("battery.setup.input.watt-hours").let { it as EditText }.setText("900")
            panel.findViewWithTag<View>("battery.setup.cancel").performClick()
            assertEquals(View.GONE, editor.visibility)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.set-capacity").visibility)
            panel.findViewWithTag<View>("battery.setup.back").performClick()
            panel.findViewWithTag<View>("tune.open-battery-setup").performClick()
            assertEquals(View.VISIBLE, editor.visibility)
            panel.renderTuneContext(replay)
            assertEquals(View.GONE, panel.findViewWithTag<View>("settings.open-battery-setup.container").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun batteryCapacityEditorUsesLiveBmsSeriesAndWaitsForSaveOfVariant() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val replay = productionReplayPresentation()
            requireNotNull(replay.session?.connection?.token)
            val initial = MobileBatterySetupDto(
                revision = 3UL,
                source = MobileBatteryCapacitySourceDto.UNKNOWN,
                capacityWh = null,
                savedWh = null,
                automaticWh = null,
                seriesCells = 24u.toUShort(),
                candidates = listOf(MobileBatteryVariantDto("falcon-900", "Falcon 900 Wh", 900u, 24u.toUShort())),
                needsReview = false,
                canEdit = true,
                packRevision = 3UL,
                selectedVariantId = null,
                confirmedSeriesCells = null,
            )
            var saved: uniffi.cutout_mobile_ffi.MobileBatteryDraftDto? = null
            val panel = SettingsPanel(
                activity,
                "battery-setup-test",
                saveBatterySetup = { _, draft, complete ->
                    saved = draft
                    complete(Result.success(initial.copy(
                        revision = 4UL,
                        source = MobileBatteryCapacitySourceDto.VARIANT,
                        capacityWh = 900u,
                        savedWh = 900u,
                        packRevision = 4UL,
                        selectedVariantId = draft.variantId,
                        confirmedSeriesCells = 24u.toUShort(),
                    )))
                },
                submit = { _, _, _, _ -> },
            )
            activity.setContentView(panel)
            panel.renderTuneContext(replay.copy(batterySetup = initial))
            assertEquals("Set capacity", panel.findViewWithTag<TextView>("settings.open-battery-setup.subtitle").text.toString())
            assertTrue(panel.findViewWithTag<View>("tune.open-battery-setup").performClick())
            assertEquals("24S", panel.findViewWithTag<TextView>("battery.setup.series-value").text.toString())
            assertTrue(panel.findViewWithTag<View>("battery.setup.variant.falcon-900").performClick())
            assertEquals(null, saved)
            assertTrue(panel.findViewWithTag<View>("battery.setup.save").performClick())
            assertEquals("falcon-900", saved?.variantId)
            assertEquals("", saved?.wattHours)
            val valueRows = panel.findViewWithTag<ViewGroup>("battery.setup.values")
            assertTrue((0 until valueRows.childCount).mapNotNull { valueRows.getChildAt(it) as? TextView }
                .any { it.text.toString() == "900 Wh" })
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun batteryCapacityConflictConfirmationCarriesCurrentRevisionAndBmsEvidence() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val replay = productionReplayPresentation()
            val token = requireNotNull(replay.session?.connection?.token)
            val conflict = MobileBatterySetupDto(
                revision = 8UL,
                source = MobileBatteryCapacitySourceDto.RIDER,
                capacityWh = null,
                savedWh = 900u,
                automaticWh = null,
                seriesCells = 24u.toUShort(),
                candidates = emptyList(),
                needsReview = true,
                canEdit = true,
                packRevision = 8UL,
                selectedVariantId = null,
                confirmedSeriesCells = 20u.toUShort(),
            )
            var submitted: MobileBatteryDraftDto? = null
            val panel = SettingsPanel(
                activity,
                "battery-capacity-conflict-test",
                saveBatterySetup = { attempt, draft, complete ->
                    assertEquals(token, attempt)
                    submitted = draft
                    complete(Result.success(conflict.copy(
                        revision = 9UL,
                        packRevision = 9UL,
                        capacityWh = 960u,
                        savedWh = 960u,
                        needsReview = false,
                        confirmedSeriesCells = 24u.toUShort(),
                    )))
                },
                submit = { _, _, _, _ -> },
            )
            activity.setContentView(panel)
            panel.renderTuneContext(replay.copy(batterySetup = conflict))
            panel.findViewWithTag<View>("tune.open-battery-setup").performClick()

            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.conflict-explanation").visibility)
            assertEquals("Confirm battery", panel.findViewWithTag<TextView>("battery.setup.save").text.toString())
            panel.findViewWithTag<View>("battery.setup.mode.wh").performClick()
            panel.findViewWithTag<EditText>("battery.setup.input.watt-hours").setText("960")
            panel.findViewWithTag<View>("battery.setup.save").performClick()

            assertEquals(8UL, submitted?.expectedRevision)
            assertEquals("960", submitted?.wattHours)
            assertTrue(submitted?.confirmConflict == true)
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.setup.form").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun replacingBatteryUsesAhTimesNominalVoltageAndSurfacesStaleSave() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val replay = productionReplayPresentation()
            val existing = MobileBatterySetupDto(
                revision = 12UL,
                source = MobileBatteryCapacitySourceDto.RIDER,
                capacityWh = 900u,
                savedWh = 900u,
                automaticWh = null,
                seriesCells = 20u.toUShort(),
                candidates = emptyList(),
                needsReview = false,
                canEdit = true,
                packRevision = 12UL,
                selectedVariantId = null,
                confirmedSeriesCells = 20u.toUShort(),
            )
            var submitted: MobileBatteryDraftDto? = null
            val panel = SettingsPanel(
                activity,
                "battery-capacity-replace-test",
                saveBatterySetup = { _, draft, complete ->
                    submitted = draft
                    complete(Result.failure(MobileBatterySetupException.Stale()))
                },
                submit = { _, _, _, _ -> },
            )
            activity.setContentView(panel)
            panel.renderTuneContext(replay.copy(batterySetup = existing))
            panel.findViewWithTag<View>("tune.open-battery-setup").performClick()
            panel.findViewWithTag<View>("battery.setup.replace").performClick()
            panel.findViewWithTag<View>("battery.setup.mode.ah_voltage").performClick()
            panel.findViewWithTag<EditText>("battery.setup.input.amp-hours").setText("20")
            panel.findViewWithTag<EditText>("battery.setup.input.nominal-volts").setText("48")
            panel.findViewWithTag<View>("battery.setup.save").performClick()

            assertEquals(12UL, submitted?.expectedRevision)
            assertEquals("", submitted?.wattHours)
            assertEquals("20", submitted?.ampHours)
            assertEquals("48", submitted?.nominalVolts)
            assertFalse(submitted?.confirmConflict == true)
            assertEquals(
                "The vehicle or battery changed. Review the current values and try again.",
                panel.findViewWithTag<TextView>("battery.setup.status").text.toString(),
            )
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.form").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun tuneRendersVehicleKindShortcutsOnThisPhoneSectionAndEligibilityGates() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            var packOpened = 0
            var rideDisplayOpened = 0
            var phoneControlOpened = 0
            var vescDebugOpened = 0
            val panel = SettingsPanel(
                activity,
                "horizon-tune-test",
                onOpenPack = { packOpened++ },
                onOpenRideDisplay = { rideDisplayOpened++ },
                onOpenVescDebug = { vescDebugOpened++ },
                onOpenPhoneControl = { phoneControlOpened++ },
                submit = { _, _, _, _ -> },
            )
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val settings = requireNotNull(replay.settings)
            panel.render(settings)
            panel.renderTuneContext(
                presentation = replay,
                vehicleNickname = "Trail Wheel",
                phoneAlarmPreferences = MobilePhoneAlarmPreferencesDto("id", true, 80u.toUByte(), 20u.toUByte()),
                rideDisplaySummary = "Horizon · 20% marker",
                phoneControlAvailability = MobilePhoneDriveAvailabilityDto.Unavailable(
                    MobilePhoneDriveUnavailableReasonDto.VEHICLE_UNSUPPORTED,
                ),
            )

            assertEquals("Trail Wheel · EUC", panel.findViewWithTag<TextView>("settings.vehicle-subtitle").text.toString())
            assertTrue(panel.findViewWithTag<View>("settings.open-pack").isShown)
            assertFalse(panel.findViewWithTag<View>("settings.open-phone-control").isShown)
            assertFalse(panel.findViewWithTag<View>("settings.open-vesc-debug").isShown)
            assertTrue(panel.findViewWithTag<View>("settings.open-alarms").isShown)
            assertTrue(panel.findViewWithTag<View>("settings.open-ride-display").isShown)
            assertEquals("80% duty · 20% headroom", panel.findViewWithTag<TextView>("settings.open-alarms.subtitle").text.toString())
            assertEquals("Horizon · 20% marker", panel.findViewWithTag<TextView>("settings.open-ride-display.subtitle").text.toString())

            assertTrue(panel.findViewWithTag<View>("settings.open-pack").performClick())
            assertTrue(panel.findViewWithTag<View>("settings.open-ride-display").performClick())
            assertEquals(1, packOpened)
            assertEquals(1, rideDisplayOpened)

            val skateIdentity = requireNotNull(replay.session?.identity).copy(
                protocol = MobileProtocolFamilyDto.VESC,
                vehicleKind = MobileVehicleKindDto.ESKATE,
                classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
                classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            )
            val skatePresentation = replay.copy(link = fixtureLink(replay.session?.copy(identity = skateIdentity)))
            panel.renderTuneContext(
                presentation = skatePresentation,
                phoneControlAvailability = MobilePhoneDriveAvailabilityDto.Ready,
            )
            assertTrue(panel.findViewWithTag<View>("settings.open-phone-control").isShown)
            assertTrue(panel.findViewWithTag<View>("settings.open-vesc-debug").isShown)
            assertTrue(panel.findViewWithTag<View>("settings.open-phone-control").performClick())
            assertTrue(panel.findViewWithTag<View>("settings.open-vesc-debug").performClick())
            assertEquals(1, phoneControlOpened)
            assertEquals(1, vescDebugOpened)

            // E-bike with no editable settings shows the single concise card while keeping On this phone visible.
            val ebikeIdentity = skateIdentity.copy(vehicleKind = MobileVehicleKindDto.EBIKE)
            panel.render(settings.copy(settingDescriptors = emptyList(), actionDescriptors = emptyList()))
            panel.renderTuneContext(
                presentation = skatePresentation.copy(link = fixtureLink(skatePresentation.session?.copy(identity = ebikeIdentity)), bms = null),
                phoneControlAvailability = MobilePhoneDriveAvailabilityDto.Unavailable(
                    MobilePhoneDriveUnavailableReasonDto.VEHICLE_UNSUPPORTED,
                ),
            )
            assertTrue(panel.findViewWithTag<View>("settings.empty-controller-card").isShown)
            assertTrue(panel.findViewWithTag<View>("settings.open-alarms").isShown)
            assertTrue(panel.findViewWithTag<View>("settings.open-ride-display").isShown)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun searchFiltersByLabelAndClearSearchRestoresAllAndDetailAppliesOrDiscardsInline() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            data class SubmittedSetting(
                val token: MobileConnectionAttemptTokenDto,
                val id: MobileSettingIdDto,
                val value: MobileSettingValueDto,
            )
            val submitted = mutableListOf<SubmittedSetting>()
            val panel = SettingsPanel(activity, "horizon-inline-edit") { token, id, value, _ ->
                submitted += SubmittedSetting(token, id, value)
            }
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val settings = requireNotNull(replay.settings)
            val numericDescriptor = settings.settingDescriptors.first {
                it.access == MobileSettingAccessDto.WRITABLE &&
                    it.control is MobileSettingControlDto.Number &&
                    it.group != MobileSettingGroupDto.DIAGNOSTICS
            }
            val numericLabel = CutoutUi(activity).label(numericDescriptor.labelKey)
            val shape = numericDescriptor.control as MobileSettingControlDto.Number
            val currentValue = (settings.settings.firstOrNull { it.id == numericDescriptor.id }?.current as? MobileSettingValueDto.Number)?.value
            val targetValue = when {
                currentValue != shape.minimum -> shape.minimum
                shape.minimum + shape.step <= shape.maximum -> shape.minimum + shape.step
                else -> shape.minimum
            }
            val targetText = BigDecimal.valueOf(targetValue.toLong(), shape.precision.toInt()).toPlainString()

            panel.render(settings)
            panel.renderVehicleSetup(replay)

            val search = panel.findViewWithTag<EditText>("settings.search")
            search.setText("zzzz-no-such-setting")
            assertTrue(panel.findViewWithTag<View>("settings.search.empty").isShown)
            assertTrue(panel.findViewWithTag<View>("settings.search.clear").performClick())
            assertEquals("", search.text.toString())

            search.setText(numericLabel)
            assertTrue(descendants(panel).first { it.tag == numericDescriptor.id }.isShown)

            val openDetail = panel.findViewWithTag<View>("settings.open-detail.${numericDescriptor.id}")
            assertTrue(openDetail.performClick())
            val detailEditor = panel.findViewWithTag<EditText>("settings.detail.editor")
            val initialText = detailEditor.text.toString()
            assertNull(panel.findViewWithTag<View>("settings.detail.review"))
            assertNull(panel.findViewWithTag<View>("settings.review.proposed-value"))
            assertFalse(panel.findViewWithTag<View>("settings.detail.discard").isEnabled)

            // Edit value -> Discard clears unsent draft back to reported value without submitting or leaving Edit.
            detailEditor.setText(targetText)
            assertTrue(panel.findViewWithTag<View>("settings.detail.discard").isEnabled)
            assertTrue(panel.findViewWithTag<View>("settings.detail.discard").performClick())
            assertTrue(submitted.isEmpty())
            assertTrue(panel.findViewWithTag<View>("settings.detail.editor").isShown)
            assertEquals(initialText, panel.findViewWithTag<EditText>("settings.detail.editor").text.toString())
            assertFalse(panel.findViewWithTag<View>("settings.detail.discard").isEnabled)

            // Pressing Back from Edit -> Root preserves the search query.
            assertTrue(panel.handleBack())
            assertEquals(numericLabel, search.text.toString())

            // Re-enter Edit -> Apply submits immediately with no review detour.
            assertTrue(panel.findViewWithTag<View>("settings.open-detail.${numericDescriptor.id}").performClick())
            panel.findViewWithTag<EditText>("settings.detail.editor").setText(targetText)
            assertTrue(panel.findViewWithTag<View>("settings.detail.apply").performClick())
            assertEquals(1, submitted.size)
            assertEquals(numericDescriptor.id, submitted.single().id)
            assertEquals(MobileSettingValueDto.Number(targetValue), submitted.single().value)
            assertFalse(panel.handleBack())

            // Switching vehicles invalidates an open Edit screen without sending.
            assertTrue(panel.findViewWithTag<View>("settings.open-detail.${numericDescriptor.id}").performClick())
            panel.findViewWithTag<EditText>("settings.detail.editor").setText(targetText)
            val nextToken = requireNotNull(settings.connection.token).copy(
                generation = settings.connection.generation + 1UL,
                platformIdentifier = "other-vehicle",
            )
            panel.render(settings.copy(connection = settings.connection.copy(generation = nextToken.generation, token = nextToken)))
            assertFalse(panel.handleBack())
            assertEquals(1, submitted.size)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun booleanSettingDetailSupportsInlineApplyAndDiscard() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            data class SubmittedSetting(
                val token: MobileConnectionAttemptTokenDto,
                val id: MobileSettingIdDto,
                val value: MobileSettingValueDto,
            )
            val submitted = mutableListOf<SubmittedSetting>()
            val panel = SettingsPanel(activity, "horizon-boolean-inline-edit") { token, id, value, _ ->
                submitted += SubmittedSetting(token, id, value)
            }
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val settings = requireNotNull(replay.settings)
            val boolDescriptor = settings.settingDescriptors.first {
                it.access == MobileSettingAccessDto.WRITABLE &&
                    it.control is MobileSettingControlDto.Boolean &&
                    it.group != MobileSettingGroupDto.DIAGNOSTICS
            }
            val booleanState = settings.settings.firstOrNull { it.id == boolDescriptor.id }
                ?: MobileSettingSnapshotDto(
                    id = boolDescriptor.id,
                    current = null,
                    currentSource = null,
                    evidence = null,
                    requested = null,
                    requestId = null,
                    status = MobileSettingStatusDto.IDLE,
                    transport = null,
                    ageMs = null,
                    refusal = null,
                )
            val seededSettings = settings.copy(
                settings = settings.settings.filterNot { it.id == boolDescriptor.id } + booleanState.copy(
                    current = MobileSettingValueDto.Boolean(true),
                    currentSource = MobileSettingValueSourceDto.LIVE_READBACK,
                    requested = MobileSettingValueDto.Boolean(true),
                    status = MobileSettingStatusDto.CONFIRMED,
                    transport = null,
                ),
            )
            panel.render(seededSettings)
            panel.renderVehicleSetup(replay.copy(settings = seededSettings))

            val allSettingsShortcut = descendants(panel).first {
                it.tag?.toString()?.startsWith("settings.shortcut.") == true &&
                    it.contentDescription == "All wheel settings"
            }
            assertTrue(allSettingsShortcut.performClick())
            assertTrue(panel.findViewWithTag<View>("settings.group.item.${boolDescriptor.id}").performClick())

            assertNull(panel.findViewWithTag<View>("settings.detail.review"))
            assertTrue(panel.findViewWithTag<View>("settings.detail.boolean.true").isSelected)
            assertFalse(panel.findViewWithTag<View>("settings.detail.boolean.false").isSelected)
            assertFalse(panel.findViewWithTag<View>("settings.detail.discard").isEnabled)

            // Select Off -> Discard restores On without calling submit or leaving Edit.
            assertTrue(panel.findViewWithTag<View>("settings.detail.boolean.false").performClick())
            assertTrue(panel.findViewWithTag<View>("settings.detail.boolean.false").isSelected)
            assertTrue(panel.findViewWithTag<View>("settings.detail.discard").isEnabled)
            assertTrue(submitted.isEmpty())

            assertTrue(panel.findViewWithTag<View>("settings.detail.discard").performClick())
            assertTrue(panel.findViewWithTag<View>("settings.detail.boolean.true").isSelected)
            assertFalse(panel.findViewWithTag<View>("settings.detail.boolean.false").isSelected)
            assertFalse(panel.findViewWithTag<View>("settings.detail.discard").isEnabled)
            assertTrue(submitted.isEmpty())

            // Select Off -> Apply submits immediately without a review detour.
            assertTrue(panel.findViewWithTag<View>("settings.detail.boolean.false").performClick())
            assertTrue(panel.findViewWithTag<View>("settings.detail.apply").performClick())
            assertEquals(1, submitted.size)
            assertEquals(boolDescriptor.id, submitted.single().id)
            assertEquals(MobileSettingValueDto.Boolean(false), submitted.single().value)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun recordOnConnectToggleAppearsInOnThisPhoneAndRevertsOnFailure() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val attempts = mutableListOf<Boolean>()
            var failNext = false
            val panel = SettingsPanel(
                context = activity,
                ownerLifetimeId = "record-on-connect-test",
                onToggleRecordOnConnect = { enabled, done ->
                    attempts += enabled
                    if (failNext) {
                        done(Result.failure(IllegalStateException("write failed")))
                    } else {
                        done(Result.success(Unit))
                    }
                },
                submit = { _, _, _, _ -> },
            )
            activity.setContentView(panel)

            val onThisPhone = checkNotNull(panel.findViewWithTag<View>("settings.on-this-phone"))
            assertTrue(onThisPhone.isShown)
            val toggle = checkNotNull(onThisPhone.findViewWithTag<Switch>("settings_record_on_connect"))
            assertTrue(toggle.isShown)
            assertFalse(toggle.isEnabled)

            panel.bindRecordOnConnect(enabled = false, busy = false)
            assertTrue(toggle.isEnabled)
            assertFalse(toggle.isChecked)
            assertTrue(attempts.isEmpty())

            toggle.isChecked = true
            assertEquals(listOf(true), attempts)
            assertTrue(toggle.isEnabled)
            assertTrue(toggle.isChecked)

            panel.bindRecordOnConnect(enabled = true, busy = true)
            assertFalse(toggle.isEnabled)
            assertTrue(toggle.isChecked)

            panel.bindRecordOnConnect(enabled = true, busy = false)
            failNext = true
            toggle.isChecked = false
            assertEquals(listOf(true, false), attempts)
            assertTrue(toggle.isEnabled)
            assertTrue(toggle.isChecked)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun groupReadbackUpdatesInPlaceAndUnreadBooleanNeverLooksLikeOff() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val replay = productionReplayPresentation()
            val settings = requireNotNull(replay.settings)
            val descriptor = settings.settingDescriptors.first {
                it.access == MobileSettingAccessDto.WRITABLE && it.control is MobileSettingControlDto.Boolean
            }.copy(id = MobileSettingIdDto.HEADLIGHT)
            val unread = MobileSettingSnapshotDto(
                id = descriptor.id, current = null, currentSource = null, evidence = null,
                requested = null, requestId = null, status = MobileSettingStatusDto.IDLE,
                transport = null, ageMs = null, refusal = null,
            )
            val seeded = settings.copy(settingDescriptors = listOf(descriptor), settings = listOf(unread), actionDescriptors = emptyList())
            var submissions = 0
            val panel = SettingsPanel(activity, "unread-live-group", submit = { _, _, _, _ -> submissions++ })
            activity.setContentView(panel)
            panel.render(seeded)
            panel.renderVehicleSetup(replay.copy(settings = seeded))
            val waiting = panel.findViewWithTag<TextView>("settings.unread.${descriptor.id}")
            assertTrue(waiting.isShown)
            assertEquals("Waiting for data", waiting.text.toString())
            val root = panel.findViewWithTag<ViewGroup>(descriptor.id)
            assertTrue(descendants(root).filter { it.tag is Boolean }.none { it.isSelected })
            val shortcut = descendants(panel).first {
                it.tag?.toString()?.startsWith("settings.shortcut.") == true && it.contentDescription == "All wheel settings"
            }
            shortcut.performClick()
            val value = panel.findViewWithTag<TextView>("settings.group.value.${descriptor.id}")
            assertEquals("Waiting for data", value.text.toString())
            panel.render(seeded.copy(settings = listOf(unread.copy(current = MobileSettingValueDto.Boolean(false)))))
            assertTrue(panel.findViewWithTag<TextView>("settings.group.value.${descriptor.id}") === value)
            assertEquals(CutoutUi(activity).label("settings.choice.off"), value.text.toString())
            assertEquals(0, submissions)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun highBeamStaysInItsDescriptorGroupAndDisabledAlarmsStillShowBothThresholds() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val replay = productionReplayPresentation()
            val settings = requireNotNull(replay.settings)
            val descriptor = settings.settingDescriptors.first {
                it.access == MobileSettingAccessDto.WRITABLE && it.control is MobileSettingControlDto.Boolean
            }.copy(id = MobileSettingIdDto.HIGH_BEAM)
            val panel = SettingsPanel(activity, "high-beam", submit = { _, _, _, _ -> })
            activity.setContentView(panel)
            panel.render(settings.copy(settingDescriptors = listOf(descriptor), actionDescriptors = emptyList()))
            assertEquals(0, panel.findViewWithTag<ViewGroup>("settings.spotlight").childCount)
            panel.renderTuneContext(replay, phoneAlarmPreferences = MobilePhoneAlarmPreferencesDto("id", false, 80u, 20u))
            val subtitle = panel.findViewWithTag<TextView>("settings.open-alarms.subtitle").text.toString()
            assertTrue(subtitle.contains("80% duty"))
            assertTrue(subtitle.contains("20% headroom"))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun packSubtitleUsesRustBatteryProjectionWithBmsPrecedenceZeroAndClockOnlyExpiry() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
            val panel = SettingsPanel(activity, "tune-battery-projection", submit = { _, _, _, _ -> })
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val baseTelemetry = checkNotNull(replay.telemetry)
            val subtitle = panel.findViewWithTag<TextView>("settings.open-pack.subtitle")
            fun batteryReading(percent: UByte, source: MobileValueSourceDto) = BatteryLevelReading(
                BatteryLevel(percent), source, MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.HARDWARE_VERIFIED,
            )
            fun bmsWithEnergy(energyPercent: BatteryLevelReading?, withGroups: Boolean = false): MobileBmsSnapshotDto {
                val groups = if (withGroups) {
                    val reading = VoltageReading(
                        Voltage(3968), MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.SOURCE_VERIFIED,
                    )
                    listOf(
                        MobileBmsGroupSnapshotDto(
                            1u, 1u, 1u, null, reading, Voltage(3968),
                            listOf(Voltage(3968)), listOf(1uL), null, null,
                            false, MobileBmsAlertLevelDto.NOMINAL, null,
                        ),
                    )
                } else {
                    emptyList()
                }
                return MobileBmsSnapshotDto(
                    groups.size.toUInt(), null, MobileReadbackAvailabilityDto.AVAILABLE,
                    MobileBmsTopologyDto("Verified pack", groups.size.toUShort().takeIf { withGroups }, 1u, 1u, 1u, MobileBmsTopologyConfidenceDto.VERIFIED),
                    null, null, null, null, energyPercent,
                    null, null, null, null, null, null, null, emptyList(),
                    null, null, null, null, null, groups, emptyList(), emptyList(), null, null,
                )
            }

            // Controller fallback transitions reported -> ≈estimated -> Group voltages without new render calls.
            panel.renderTuneContext(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(nowMs),
                    batteryLevelReported = batteryReading(80u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(nowMs - 1_500uL),
                    batteryLevelEstimated = batteryReading(62u, MobileValueSourceDto.ESTIMATED),
                    batteryLevelEstimatedObservedAtMs = MobileMonotonicMillisDto(nowMs - 500uL),
                ),
            ))
            assertEquals("80%", subtitle.text.toString())

            shadowOf(activity.mainLooper).idleFor(Duration.ofMillis(501))
            assertEquals("≈62%", subtitle.text.toString())

            shadowOf(activity.mainLooper).idleFor(Duration.ofMillis(1_000))
            assertEquals("Group voltages", subtitle.text.toString())

            // Zero, future, invalid, and unverified controller fallback states.
            val clockNow = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
            panel.renderTuneContext(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelReported = batteryReading(0u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelEstimated = batteryReading(50u, MobileValueSourceDto.ESTIMATED),
                    batteryLevelEstimatedObservedAtMs = MobileMonotonicMillisDto(clockNow),
                ),
            ))
            assertEquals("0%", subtitle.text.toString())

            panel.renderTuneContext(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelReported = batteryReading(101u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelEstimated = batteryReading(0u, MobileValueSourceDto.ESTIMATED),
                    batteryLevelEstimatedObservedAtMs = MobileMonotonicMillisDto(clockNow),
                ),
            ))
            assertEquals("≈0%", subtitle.text.toString())

            panel.renderTuneContext(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelReported = batteryReading(88u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(clockNow + 10_000uL),
                    batteryLevelEstimated = null,
                    batteryLevelEstimatedObservedAtMs = null,
                ),
            ))
            assertEquals("Group voltages", subtitle.text.toString())

            panel.renderTuneContext(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelReported = batteryReading(101u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelEstimated = null,
                    batteryLevelEstimatedObservedAtMs = null,
                ),
            ))
            assertEquals("Group voltages", subtitle.text.toString())

            val session = checkNotNull(replay.session)
            panel.renderTuneContext(replay.copy(
                link = fixtureLink(session.copy(connection = session.connection.copy(readiness = MobileConnectionReadinessDto.PENDING))),
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelReported = batteryReading(77u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(clockNow),
                    batteryLevelEstimated = null,
                    batteryLevelEstimatedObservedAtMs = null,
                ),
            ))
            assertEquals("Group voltages", subtitle.text.toString())

            // BMS energyPercent takes precedence over fresh controller readings, preserving zero and ≈.
            val freshController = baseTelemetry.copy(
                atMs = MobileMonotonicMillisDto(clockNow),
                batteryLevelReported = batteryReading(85u, MobileValueSourceDto.REPORTED),
                batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(clockNow),
            )
            panel.renderTuneContext(replay.copy(
                bms = bmsWithEnergy(batteryReading(0u, MobileValueSourceDto.REPORTED)),
                telemetry = freshController,
            ))
            assertEquals("0%", subtitle.text.toString())

            panel.renderTuneContext(replay.copy(
                bms = bmsWithEnergy(batteryReading(42u, MobileValueSourceDto.ESTIMATED), withGroups = true),
                telemetry = freshController,
            ))
            assertEquals("≈42% · Group voltages", subtitle.text.toString())
        } finally {
            host.pause().stop().destroy()
        }
    }

    private fun descendants(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (i in 0 until view.childCount) yieldAll(descendants(view.getChildAt(i)))
    }
}
