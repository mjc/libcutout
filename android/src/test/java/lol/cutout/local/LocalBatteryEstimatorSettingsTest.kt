package lol.cutout.local

import android.app.Activity
import android.content.Context
import android.content.res.Configuration
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.Spinner
import android.widget.Switch
import android.widget.TextView
import lol.cutout.BatterySetupPanel
import lol.cutout.R
import lol.cutout.ffitest.productionReplayPresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileBatteryCapacitySourceDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorChemistryDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorEligibilityDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorMissingInputsDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorModeDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorPreferencesDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorDetailsDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorProjectionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorSummaryDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorSubsystemStatusDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorTierDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatedSocSourceDto
import uniffi.cutout_mobile_ffi.MobileBatterySetupDto
import uniffi.cutout_mobile_ffi.MobileBatterySocAnchorSourceDto
import uniffi.cutout_mobile_ffi.MobileResistanceProvenanceDto
import java.util.Locale

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalBatteryEstimatorSettingsTest {
    private val expectedStrings: List<Triple<Int, String, String>> = listOf(
        Triple(R.string.battery_estimator_title, "Battery estimator", "Estimador de batería"),
        Triple(
            R.string.battery_estimator_off_hint,
            "Adjust for voltage dips under load and track charge used. Only on this phone.",
            "Compensa las caídas de voltaje y calcula la carga consumida. Solo en este teléfono.",
        ),
        Triple(
            R.string.battery_estimator_paused_confirm_pack,
            "Paused until you confirm this pack.",
            "En pausa hasta que confirmes esta batería.",
        ),
        Triple(
            R.string.battery_estimator_paused_stale,
            "Paused. Waiting for fresh voltage and current.",
            "En pausa. Esperando lecturas de voltaje y corriente.",
        ),
        Triple(
            R.string.battery_estimator_save_error,
            "Couldn’t save battery estimator settings.",
            "No se pudieron guardar los ajustes del estimador de batería.",
        ),
        Triple(R.string.battery_estimator_phase_esr, "Sag correction · ESR", "Caída de tensión · ESR"),
        Triple(R.string.battery_estimator_phase_coulomb, "Charge counting", "Conteo de carga"),
        Triple(R.string.battery_estimator_phase_ocv, "OCV learning", "Aprendizaje OCV"),
        Triple(R.string.battery_estimator_status_active, "Active", "Activo"),
        Triple(R.string.battery_estimator_status_collecting, "Collecting data", "Recopilando datos"),
        Triple(R.string.battery_estimator_status_learning, "Learning", "Aprendiendo"),
        Triple(R.string.battery_estimator_status_inactive, "Not used", "No se usa"),
        Triple(R.string.battery_estimator_status_paused, "Paused", "En pausa"),
        Triple(R.string.battery_estimator_status_needs_cells, "Needs cell count", "Falta el número de celdas"),
        Triple(R.string.battery_estimator_status_needs_capacity, "Enter capacity", "Indica la capacidad"),
        Triple(R.string.battery_estimator_status_needs_chemistry, "Choose chemistry", "Elige la química"),
        Triple(R.string.battery_estimator_status_needs_profile, "Needs pack profile", "Falta el perfil"),
        Triple(
            R.string.battery_estimator_hint_choose_chemistry,
            "Choose the battery chemistry to check which estimates are available.",
            "Elige la química para ver las estimaciones disponibles.",
        ),
        Triple(
            R.string.battery_estimator_hint_choose_chemistry_and_wh,
            "Choose the chemistry and enter Wh to check charge counting and OCV support.",
            "Elige la química e indica los Wh para comprobar el conteo de carga y el OCV.",
        ),
        Triple(R.string.battery_estimator_how_it_works, "How it works", "Cómo funciona"),
        Triple(
            R.string.battery_estimator_how_it_works_esr_coulomb,
            "ESR corrects voltage dips when the motor draws power. Coulomb counting tracks charge in and out of the battery.",
            "La ESR corrige las caídas de voltaje bajo carga. El conteo de culombios mide la carga que entra y sale.",
        ),
        Triple(
            R.string.battery_estimator_how_it_works_ocv,
            "Open-circuit voltage (OCV) learning uses resting readings from supported Li-ion and LiPo packs.",
            "El aprendizaje del voltaje en circuito abierto (OCV) usa lecturas en reposo de baterías Li-ion y LiPo compatibles.",
        ),
        Triple(R.string.battery_estimator_detail_measured_voltage, "Measured voltage", "Voltaje medido"),
        Triple(R.string.battery_estimator_detail_corrected_voltage, "Sag-corrected voltage", "Voltaje compensado"),
        Triple(R.string.battery_estimator_detail_reported_charge, "Reported charge", "Carga indicada"),
        Triple(R.string.battery_estimator_detail_sag_adjusted_charge, "Sag-adjusted charge", "Carga compensada"),
        Triple(R.string.battery_estimator_detail_counted_charge, "Counted charge", "Carga calculada"),
        Triple(R.string.battery_estimator_detail_remaining_energy, "Remaining energy", "Energía restante"),
        Triple(R.string.battery_estimator_detail_estimated_ocv, "Estimated OCV", "OCV estimado"),
        Triple(R.string.battery_estimator_summary_reported, "Reported", "Indicada"),
        Triple(R.string.battery_estimator_summary_estimated, "Estimated", "Estimada"),
        Triple(R.string.battery_estimator_chemistry_label, "Chemistry", "Química"),
        Triple(R.string.battery_estimator_chemistry_unknown, "Unknown", "Desconocida"),
        Triple(R.string.battery_estimator_chemistry_li_ion, "Li-ion", "Li-ion"),
        Triple(R.string.battery_estimator_chemistry_li_po, "LiPo", "LiPo"),
        Triple(R.string.battery_estimator_chemistry_lifepo4, "LiFePO4", "LiFePO4"),
        Triple(R.string.battery_estimator_chemistry_lead_acid, "Lead-acid", "Plomo-ácido"),
        Triple(R.string.battery_estimator_details_header, "Battery details", "Datos de la batería"),
        Triple(R.string.battery_estimator_moving_hint, "Stop to edit battery settings.", "Detente para editar los ajustes de batería."),
    )

    @Test
    fun englishAndSpanishEstimatorStringsExistAndMatchHorizonCopy() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        try {
            val enContext = localizedContext(activity, Locale.ENGLISH)
            val esContext = localizedContext(activity, Locale.forLanguageTag("es"))
            assertEquals(39, expectedStrings.size)
            for ((resId, expectedEn, expectedEs) in expectedStrings) {
                val actualEn = enContext.getString(resId)
                val actualEs = esContext.getString(resId)
                assertTrue("EN string $resId must not be blank", actualEn.isNotBlank())
                assertTrue("ES string $resId must not be blank", actualEs.isNotBlank())
                assertEquals("EN mismatch for $resId", expectedEn, actualEn)
                assertEquals("ES mismatch for $resId", expectedEs, actualEs)
            }
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun batterySetupPanelBindsWithStableConstructorAndRespectsEstimatorTags() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val replay = productionReplayPresentation()
            val token = requireNotNull(replay.session?.connection?.token)
            val setup = MobileBatterySetupDto(
                revision = 1UL,
                source = MobileBatteryCapacitySourceDto.RIDER,
                capacityWh = 900u,
                savedWh = 900u,
                automaticWh = null,
                seriesCells = 20u.toUShort(),
                candidates = emptyList(),
                needsReview = false,
                canEdit = true,
                packRevision = 1UL,
                selectedVariantId = null,
                confirmedSeriesCells = 20u.toUShort(),
            )
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
            )
            activity.setContentView(panel)
            panel.bind(token, setup)

            assertNotNull(panel.findViewWithTag<View>("battery.setup.editor"))
            assertEquals("20S", panel.findViewWithTag<TextView>("battery.setup.series-value").text.toString())
            val valueRows = panel.findViewWithTag<ViewGroup>("battery.setup.values")
            assertTrue(
                (0 until valueRows.childCount)
                    .mapNotNull { valueRows.getChildAt(it) as? TextView }
                    .any { it.text.toString() == "900 Wh" },
            )
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.container").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun hidesEstimatorWhenIneligibleAndShowsToggleWhenEligible() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val setup = baseSetup()
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
            )
            activity.setContentView(panel)

            panel.bind(token, setup, projection(showInSettings = false, enabled = false), preferences(enabled = false))
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.container").visibility)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.edit").visibility)

            panel.bind(token, setup, projection(showInSettings = true, enabled = false), preferences(enabled = false))
            val container = panel.findViewWithTag<View>("battery.estimator.container")
            val toggle = panel.findViewWithTag<Switch>("battery.estimator.toggle")
            assertEquals(View.VISIBLE, container.visibility)
            assertFalse(toggle.isChecked)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.estimator.off-hint").visibility)
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.active-body").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun toggleOnExpandsHowItWorksAndFormatsEstimatedOcvAndStatusRows() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val savedPrefs = mutableListOf<MobileBatteryEstimatorPreferencesDto>()
            val activeProjection = projection(
                showInSettings = true,
                enabled = true,
                active = true,
                esrStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.LEARNING,
                observedVoltageMv = 76_800u,
                compensatedVoltageMv = 78_200u,
                reportedSocPercent = 68u.toUByte(),
                esrVoltageSocPercent = 70u.toUByte(),
                coulombSocPercent = 72u.toUByte(),
                coulombWhRemainingMilliwattHours = 799_000UL,
                ocvCoveragePermille = 420u.toUShort(),
                ocvCurveActive = false,
                selectedSocPercent = 72u.toUByte(),
                supportsOcvLearning = true,
            )
            val observer = EstimatorObserverHarness()
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
                saveEstimatorPreferences = { next, done ->
                    savedPrefs += next
                    done(Result.success(Unit))
                    observer.emit(activeProjection)
                },
                observeEstimator = observer::observe,
            )
            activity.setContentView(panel)
            panel.bind(token, baseSetup(), projection(showInSettings = true, enabled = false), preferences(enabled = false))

            val toggle = panel.findViewWithTag<Switch>("battery.estimator.toggle")
            toggle.isChecked = true
            shadowOf(Looper.getMainLooper()).idle()

            assertEquals(1, savedPrefs.size)
            assertTrue(savedPrefs.single().enabled)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.estimator.summary").visibility)
            assertEquals("68%", panel.findViewWithTag<TextView>("battery.estimator.summary.reported").text.toString())
            assertEquals("72%", panel.findViewWithTag<TextView>("battery.estimator.summary.estimated").text.toString())
            assertTrue(allText(panel.findViewWithTag("battery.estimator.phase.esr")).contains("Active"))
            assertTrue(allText(panel.findViewWithTag("battery.estimator.phase.coulomb")).contains("Active"))
            assertTrue(allText(panel.findViewWithTag("battery.estimator.phase.ocv")).contains("Learning"))

            val howItWorksBody = panel.findViewWithTag<View>("battery.estimator.how-it-works.body")
            assertEquals(View.GONE, howItWorksBody.visibility)
            assertTrue(panel.findViewWithTag<View>("battery.estimator.how-it-works").performClick())
            assertEquals(View.VISIBLE, howItWorksBody.visibility)
            val detailsText = allText(howItWorksBody)
            for (expected in listOf(
                "Measured voltage",
                "Sag-corrected voltage",
                "Reported charge",
                "Sag-adjusted charge",
                "Counted charge",
                "Remaining energy",
                "Estimated OCV",
                "42%",
            )) {
                assertTrue("Missing '$expected' in how-it-works details: $detailsText", detailsText.contains(expected))
            }
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun hidesSummaryCardWhenReportedAndSelectedSocAreAbsent() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
            )
            activity.setContentView(panel)
            panel.bind(
                token,
                baseSetup(),
                projection(
                    showInSettings = true,
                    enabled = true,
                    active = true,
                    esrStatus = MobileBatteryEstimatorSubsystemStatusDto.COLLECTING_DATA,
                    coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.COLLECTING_DATA,
                    ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.LEARNING,
                    reportedSocPercent = null,
                    selectedSocPercent = null,
                ),
                preferences(enabled = true, chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_PO),
            )
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.estimator.active-body").visibility)
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.summary").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun staleAndPackReviewStatesPauseAndKeepConflictToggleVisible() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
            )
            activity.setContentView(panel)

            panel.bind(
                token,
                baseSetup(),
                projection(
                    showInSettings = true,
                    enabled = true,
                    active = true,
                    esrStatus = MobileBatteryEstimatorSubsystemStatusDto.PAUSED,
                    coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.PAUSED,
                    ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.PAUSED,
                    coulombSocPercent = 72u.toUByte(),
                    selectedSocPercent = 72u.toUByte(),
                ),
                preferences(enabled = true, chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_ION),
            )
            val pausedBanner = panel.findViewWithTag<TextView>("battery.estimator.paused-banner")
            assertEquals(View.VISIBLE, pausedBanner.visibility)
            assertEquals("Paused. Waiting for fresh voltage and current.", pausedBanner.text.toString())
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.active-body").visibility)

            val conflictSetup = baseSetup().copy(capacityWh = null, needsReview = true, seriesCells = 24u.toUShort())
            panel.bind(
                token,
                conflictSetup,
                projection(
                    showInSettings = true,
                    enabled = true,
                    active = true,
                    needsPackReview = true,
                    esrStatus = MobileBatteryEstimatorSubsystemStatusDto.PAUSED,
                    coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.PAUSED,
                    ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.PAUSED,
                ),
                preferences(enabled = true, chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_ION),
            )
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.estimator.container").visibility)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.form").visibility)
            assertEquals("Paused until you confirm this pack.", pausedBanner.text.toString())
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.active-body").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun saveFailureRevertsToggleAndShowsErrorBanner() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
                saveEstimatorPreferences = { _, done -> done(Result.failure(IllegalStateException("disk full"))) },
            )
            activity.setContentView(panel)
            panel.bind(token, baseSetup(), projection(showInSettings = true, enabled = false), preferences(enabled = false))

            val toggle = panel.findViewWithTag<Switch>("battery.estimator.toggle")
            toggle.isChecked = true
            shadowOf(Looper.getMainLooper()).idle()

            assertFalse(toggle.isChecked)
            val error = panel.findViewWithTag<TextView>("battery.estimator.error")
            assertEquals(View.VISIBLE, error.visibility)
            assertEquals("Couldn’t save battery estimator settings.", error.text.toString())
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun chemistrySelectionUpdatesIndependentlyAndMapsUnknownToNull() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            var capacitySaves = 0
            val savedPrefs = mutableListOf<MobileBatteryEstimatorPreferencesDto>()
            val missingCapSetup = baseSetup().copy(capacityWh = null, savedWh = null, automaticWh = null)
            val observer = EstimatorObserverHarness()
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> capacitySaves += 1 },
                reset = { _, _, _ -> },
                onClose = {},
                saveEstimatorPreferences = { next, done ->
                    savedPrefs += next
                    val (coulomb, ocv, supportsOcv) = when (next.chemistryOverride) {
                        MobileBatteryEstimatorChemistryDto.LI_ION,
                        MobileBatteryEstimatorChemistryDto.LI_PO -> Triple(
                            MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CAPACITY,
                            MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CAPACITY,
                            true,
                        )
                        MobileBatteryEstimatorChemistryDto.LI_FE_PO4 -> Triple(
                            MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CAPACITY,
                            MobileBatteryEstimatorSubsystemStatusDto.INACTIVE,
                            false,
                        )
                        MobileBatteryEstimatorChemistryDto.LEAD_ACID -> Triple(
                            MobileBatteryEstimatorSubsystemStatusDto.INACTIVE,
                            MobileBatteryEstimatorSubsystemStatusDto.INACTIVE,
                            false,
                        )
                        MobileBatteryEstimatorChemistryDto.UNKNOWN,
                        null -> Triple(
                            MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CHEMISTRY,
                            MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CHEMISTRY,
                            false,
                        )
                    }
                    val nextSnapshot = projection(
                                showInSettings = true,
                                enabled = true,
                                active = true,
                                esrStatus = MobileBatteryEstimatorSubsystemStatusDto.COLLECTING_DATA,
                                coulombStatus = coulomb,
                                ocvStatus = ocv,
                                supportsOcvLearning = supportsOcv,
                            )
                    done(Result.success(Unit))
                    observer.emit(nextSnapshot)
                },
                observeEstimator = observer::observe,
            )
            activity.setContentView(panel)
            panel.bind(
                token,
                missingCapSetup,
                projection(
                    showInSettings = true,
                    enabled = true,
                    active = true,
                    esrStatus = MobileBatteryEstimatorSubsystemStatusDto.COLLECTING_DATA,
                    coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CHEMISTRY,
                    ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CHEMISTRY,
                    missingCoulomb = MobileBatteryEstimatorMissingInputsDto(seriesCells = false, chemistry = true, ratedCapacity = true),
                ),
                preferences(enabled = true, chemistryOverride = null),
            )
            shadowOf(Looper.getMainLooper()).idle()

            // Estimator remains visible alongside the auto-opened missing-capacity form.
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.estimator.container").visibility)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.form").visibility)
            assertEquals(
                "Choose the chemistry and enter Wh to check charge counting and OCV support.",
                panel.findViewWithTag<TextView>("battery.estimator.chemistry-hint").text.toString(),
            )

            val spinner = panel.findViewWithTag<Spinner>("battery.estimator.chemistry")
            spinner.setSelection(2) // LiPo
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(MobileBatteryEstimatorChemistryDto.LI_PO, savedPrefs.last().chemistryOverride)
            assertTrue(allText(panel.findViewWithTag("battery.estimator.phase.coulomb")).contains("Enter capacity"))

            spinner.setSelection(3) // LiFePO4
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(MobileBatteryEstimatorChemistryDto.LI_FE_PO4, savedPrefs.last().chemistryOverride)
            assertTrue(allText(panel.findViewWithTag("battery.estimator.phase.ocv")).contains("Not used"))

            spinner.setSelection(4) // Lead-acid
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(MobileBatteryEstimatorChemistryDto.LEAD_ACID, savedPrefs.last().chemistryOverride)
            assertTrue(allText(panel.findViewWithTag("battery.estimator.phase.coulomb")).contains("Not used"))

            spinner.setSelection(0) // Unknown -> normalized to null
            shadowOf(Looper.getMainLooper()).idle()
            assertNull(savedPrefs.last().chemistryOverride)
            assertEquals(0, capacitySaves)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun movingLockDisablesControlsAndTokenSwitchIsolatesVehicles() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val tokenA = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val tokenB = tokenA.copy(platformIdentifier = "vehicle-b")
            var saves = 0
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> saves += 1 },
                reset = { _, _, _ -> saves += 1 },
                onClose = {},
                saveEstimatorPreferences = { _, done ->
                    saves += 1
                    done(Result.failure(IllegalStateException("fail")))
                },
            )
            activity.setContentView(panel)

            panel.bind(
                tokenA,
                baseSetup().copy(canEdit = false),
                projection(showInSettings = true, enabled = true, active = true),
                preferences(enabled = true, chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_ION),
            )
            assertEquals("Stop to edit battery settings.", panel.findViewWithTag<TextView>("battery.setup.status").text.toString())
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.container").visibility)
            assertFalse(panel.findViewWithTag<Switch>("battery.estimator.toggle").isEnabled)
            assertFalse(panel.findViewWithTag<View>("battery.estimator.chemistry").isEnabled)
            assertEquals(0, saves)

            // Trigger an error and expand How it works on vehicle A, then switch to vehicle B.
            panel.bind(
                tokenA,
                baseSetup(),
                projection(
                    showInSettings = true,
                    enabled = true,
                    active = true,
                    esrStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                    coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                    ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.LEARNING,
                ),
                preferences(enabled = true, chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_ION),
            )
            assertTrue(panel.findViewWithTag<View>("battery.estimator.how-it-works").performClick())
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.estimator.how-it-works.body").visibility)
            panel.findViewWithTag<Switch>("battery.estimator.toggle").isChecked = false
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.estimator.error").visibility)

            panel.bind(
                tokenB,
                baseSetup(),
                projection(showInSettings = true, enabled = false),
                preferences(enabled = false, chemistryOverride = null),
            )
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.error").visibility)
            assertFalse(panel.findViewWithTag<Switch>("battery.estimator.toggle").isChecked)
            assertEquals(0, panel.findViewWithTag<Spinner>("battery.estimator.chemistry").selectedItemPosition)
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.how-it-works.body").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun replaceBatteryStagesChemistryAndCancellingRestoresPreviousSelection() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val savedPrefs = mutableListOf<MobileBatteryEstimatorPreferencesDto>()
            val observer = EstimatorObserverHarness()
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, done ->
                    done(
                        Result.success(
                            baseSetup().copy(
                                revision = 2UL,
                                packRevision = 2UL,
                                capacityWh = 500u,
                                savedWh = 500u,
                                seriesCells = null,
                                confirmedSeriesCells = null,
                            ),
                        ),
                    )
                },
                reset = { _, _, _ -> },
                onClose = {},
                saveEstimatorPreferences = { next, done ->
                    savedPrefs += next
                    done(Result.success(Unit))
                    observer.emit(projection(
                                showInSettings = true,
                                enabled = true,
                                active = true,
                                esrStatus = MobileBatteryEstimatorSubsystemStatusDto.COLLECTING_DATA,
                                coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CELL_COUNT,
                                ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.NEEDS_CELL_COUNT,
                            ))
                },
                observeEstimator = observer::observe,
            )
            activity.setContentView(panel)
            panel.bind(
                token,
                baseSetup(),
                projection(showInSettings = true, enabled = true, active = true),
                preferences(enabled = true, chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_PO),
            )
            shadowOf(Looper.getMainLooper()).idle()
            val spinner = panel.findViewWithTag<Spinner>("battery.estimator.chemistry")
            assertEquals(2, spinner.selectedItemPosition)

            // Tapping Replace hides estimator controls during the explicit edit and stages chemistry.
            assertTrue(panel.findViewWithTag<View>("battery.setup.replace").performClick())
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.estimator.container").visibility)
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.setup.values").visibility)
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.setup.series-value").visibility)
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.setup.reset").visibility)
            spinner.setSelection(1) // Li-ion
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(savedPrefs.isEmpty())

            // Cancel discards the staged chemistry and restores LiPo.
            assertTrue(panel.findViewWithTag<View>("battery.setup.cancel").performClick())
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(2, spinner.selectedItemPosition)
            assertTrue(savedPrefs.isEmpty())

            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.values").visibility)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.series-value").visibility)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.reset").visibility)

            // Replace again, stage Li-ion, save 500 Wh -> persists staged chemistry after save succeeds.
            assertTrue(panel.findViewWithTag<View>("battery.setup.replace").performClick())
            panel.findViewWithTag<EditText>("battery.setup.input.watt-hours").setText("500")
            spinner.setSelection(1) // Li-ion
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(panel.findViewWithTag<View>("battery.setup.save").performClick())
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, savedPrefs.size)
            assertEquals(MobileBatteryEstimatorChemistryDto.LI_ION, savedPrefs.single().chemistryOverride)
            assertTrue(allText(panel.findViewWithTag("battery.estimator.phase.coulomb")).contains("Needs cell count"))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun noPackProfileShowsNeedsPackProfileAndCancelDoesNotReopenOnTelemetryTick() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val missingCapSetup = baseSetup().copy(capacityWh = null, savedWh = null, automaticWh = null)
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
            )
            activity.setContentView(panel)
            panel.bind(
                token,
                missingCapSetup,
                projection(
                    showInSettings = true,
                    enabled = true,
                    active = true,
                    esrStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                    coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                    ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.NEEDS_PACK_PROFILE,
                    supportsOcvLearning = false,
                ),
                preferences(enabled = true, chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_PO),
            )
            assertTrue(allText(panel.findViewWithTag("battery.estimator.phase.ocv")).contains("Needs pack profile"))
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("battery.setup.form").visibility)

            assertTrue(panel.findViewWithTag<View>("battery.setup.cancel").performClick())
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.setup.form").visibility)

            // Subsequent live telemetry tick must not force the form back open.
            panel.bind(
                token,
                missingCapSetup,
                projection(
                    showInSettings = true,
                    enabled = true,
                    active = true,
                    observedVoltageMv = 77_000u,
                    esrStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                    coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                    ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.NEEDS_PACK_PROFILE,
                ),
                preferences(enabled = true, chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_PO),
            )
            assertEquals(View.GONE, panel.findViewWithTag<View>("battery.setup.form").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun displaysResolvedChemistryWhenPreferenceOverrideIsNull() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
            )
            activity.setContentView(panel)
            panel.bind(
                token,
                baseSetup(),
                projection(
                    showInSettings = true,
                    enabled = true,
                    active = true,
                    resolvedChemistry = MobileBatteryEstimatorChemistryDto.LI_ION,
                ),
                preferences(enabled = true, chemistryOverride = null),
            )
            shadowOf(Looper.getMainLooper()).idle()

            assertEquals(1, panel.findViewWithTag<Spinner>("battery.estimator.chemistry").selectedItemPosition)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun observerLifecycleClosesOnDetachAndIgnoresLateCallbacksAndWrongGeneration() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val callbacks = mutableListOf<(MobileBatteryEstimatorProjectionSnapshotDto) -> Unit>()
            var closeCount = 0
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
                observeEstimator = { _, observer ->
                    callbacks += observer
                    AutoCloseable { closeCount += 1 }
                },
            )
            activity.setContentView(panel)
            panel.bind(token, baseSetup(), nextEstimatorPreferences = preferences(enabled = true))
            assertEquals(1, callbacks.size)

            val firstObserver = callbacks.first()
            val initial = projection(
                showInSettings = true,
                enabled = true,
                active = true,
                esrStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.LEARNING,
                reportedSocPercent = 68u.toUByte(),
                selectedSocPercent = 72u.toUByte(),
                observedVoltageMv = 76_000u,
                generation = token.generation,
            )
            firstObserver(initial)
            assertEquals("72%", panel.findViewWithTag<TextView>("battery.estimator.summary.estimated").text.toString())

            // Wrong-generation snapshot must be ignored.
            firstObserver(
                initial.copy(
                    generation = token.generation + 1UL,
                    summaryRevision = initial.summaryRevision + 1UL,
                    summary = initial.summary.copy(selectedSocPercent = 12u.toUByte()),
                ),
            )
            assertEquals("72%", panel.findViewWithTag<TextView>("battery.estimator.summary.estimated").text.toString())

            // Detach closes the observer; reattach creates a new observer for the same token and
            // fences late callbacks from the closed observer.
            val parent = panel.parent as ViewGroup
            parent.removeView(panel)
            assertEquals(1, closeCount)

            parent.addView(panel)
            assertEquals(2, callbacks.size)
            val secondObserver = callbacks.last()
            val fresh = projection(
                showInSettings = true,
                enabled = true,
                active = true,
                esrStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.LEARNING,
                reportedSocPercent = 70u.toUByte(),
                selectedSocPercent = 75u.toUByte(),
                observedVoltageMv = 77_000u,
                generation = token.generation,
            )
            secondObserver(fresh)
            assertEquals("75%", panel.findViewWithTag<TextView>("battery.estimator.summary.estimated").text.toString())

            // Late callback from first closed observer must not overwrite newer snapshot.
            firstObserver(
                fresh.copy(
                    summaryRevision = fresh.summaryRevision + 5UL,
                    summary = fresh.summary.copy(selectedSocPercent = 33u.toUByte()),
                ),
            )
            assertEquals("75%", panel.findViewWithTag<TextView>("battery.estimator.summary.estimated").text.toString())

            // Replacing token closes old observer and isolates state.
            val replacedToken = token.copy(generation = token.generation + 1UL, platformIdentifier = "vehicle-b")
            panel.bind(replacedToken, baseSetup(), nextEstimatorPreferences = preferences(enabled = false))
            assertEquals(2, closeCount)
            assertEquals(3, callbacks.size)
            callbacks.last()(
                projection(
                    showInSettings = true,
                    enabled = false,
                    generation = replacedToken.generation,
                ),
            )
            assertFalse(panel.findViewWithTag<Switch>("battery.estimator.toggle").isChecked)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun observerIsolatesDetailsUpdatesAndIgnoresRegressingRevisions() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val token = requireNotNull(productionReplayPresentation().session?.connection?.token)
            val observer = EstimatorObserverHarness()
            val panel = BatterySetupPanel(
                context = activity,
                save = { _, _, _ -> },
                reset = { _, _, _ -> },
                onClose = {},
                observeEstimator = observer::observe,
            )
            activity.setContentView(panel)
            panel.bind(token, baseSetup(), nextEstimatorPreferences = preferences(enabled = true))

            val initial = projection(
                showInSettings = true,
                enabled = true,
                active = true,
                esrStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                coulombStatus = MobileBatteryEstimatorSubsystemStatusDto.ACTIVE,
                ocvStatus = MobileBatteryEstimatorSubsystemStatusDto.LEARNING,
                reportedSocPercent = 68u.toUByte(),
                selectedSocPercent = 72u.toUByte(),
                observedVoltageMv = 76_000u,
                generation = token.generation,
            )
            observer.emit(initial)
            assertTrue(panel.findViewWithTag<View>("battery.estimator.how-it-works").performClick())
            assertEquals("72%", panel.findViewWithTag<TextView>("battery.estimator.summary.estimated").text.toString())
            assertTrue(allText(panel.findViewWithTag("battery.estimator.how-it-works.body")).contains("76.0 V"))

            // Details-only revision updates detail voltage without mutating summary.
            val detailsOnly = initial.copy(
                detailsRevision = initial.detailsRevision + 1UL,
                summary = initial.summary.copy(selectedSocPercent = 11u.toUByte()),
                details = initial.details.copy(observedVoltageMv = 77_500u),
            )
            observer.emit(detailsOnly)
            assertEquals("72%", panel.findViewWithTag<TextView>("battery.estimator.summary.estimated").text.toString())
            assertTrue(allText(panel.findViewWithTag("battery.estimator.how-it-works.body")).contains("77.5 V"))

            // Regressing revisions on the same generation are ignored.
            observer.emit(
                initial.copy(
                    summaryRevision = initial.summaryRevision - 1UL,
                    detailsRevision = initial.detailsRevision - 1UL,
                    summary = initial.summary.copy(selectedSocPercent = 5u.toUByte()),
                    details = initial.details.copy(observedVoltageMv = 50_000u),
                ),
            )
            assertEquals("72%", panel.findViewWithTag<TextView>("battery.estimator.summary.estimated").text.toString())
            assertTrue(allText(panel.findViewWithTag("battery.estimator.how-it-works.body")).contains("77.5 V"))
        } finally {
            host.pause().stop().destroy()
        }
    }

    private fun baseSetup(): MobileBatterySetupDto = MobileBatterySetupDto(
        revision = 1UL,
        source = MobileBatteryCapacitySourceDto.RIDER,
        capacityWh = 900u,
        savedWh = 900u,
        automaticWh = null,
        seriesCells = 20u.toUShort(),
        candidates = emptyList(),
        needsReview = false,
        canEdit = true,
        packRevision = 1UL,
        selectedVariantId = null,
        confirmedSeriesCells = 20u.toUShort(),
    )

    private fun preferences(
        enabled: Boolean,
        chemistryOverride: MobileBatteryEstimatorChemistryDto? = null,
    ): MobileBatteryEstimatorPreferencesDto = MobileBatteryEstimatorPreferencesDto(
        enabled = enabled,
        mode = MobileBatteryEstimatorModeDto.ESR,
        chemistryOverride = chemistryOverride,
        esrOverrideMilliohms = null,
        ocvLearningEnabled = true,
        updatedAtMs = 0UL,
    )

    private class EstimatorObserverHarness {
        private var callback: ((MobileBatteryEstimatorProjectionSnapshotDto) -> Unit)? = null

        fun observe(
            token: uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto,
            observer: (MobileBatteryEstimatorProjectionSnapshotDto) -> Unit,
        ): AutoCloseable {
            callback = observer
            return AutoCloseable { if (callback === observer) callback = null }
        }

        fun emit(snapshot: MobileBatteryEstimatorProjectionSnapshotDto) {
            callback?.invoke(snapshot)
        }
    }

    private var revisionGeneration: ULong? = null
    private var summaryRevisionCounter = 0UL
    private var detailsRevisionCounter = 0UL
    private var lastProjectedSummary: MobileBatteryEstimatorSummaryDto? = null
    private var lastProjectedDetails: MobileBatteryEstimatorDetailsDto? = null

    private fun projection(
        showInSettings: Boolean,
        enabled: Boolean,
        active: Boolean = false,
        needsPackReview: Boolean = false,
        esrStatus: MobileBatteryEstimatorSubsystemStatusDto = MobileBatteryEstimatorSubsystemStatusDto.INACTIVE,
        coulombStatus: MobileBatteryEstimatorSubsystemStatusDto = MobileBatteryEstimatorSubsystemStatusDto.INACTIVE,
        ocvStatus: MobileBatteryEstimatorSubsystemStatusDto = MobileBatteryEstimatorSubsystemStatusDto.INACTIVE,
        observedVoltageMv: UInt? = null,
        compensatedVoltageMv: UInt? = null,
        reportedSocPercent: UByte? = null,
        esrVoltageSocPercent: UByte? = null,
        coulombSocPercent: UByte? = null,
        coulombWhRemainingMilliwattHours: ULong? = null,
        ocvCoveragePermille: UShort = 0u.toUShort(),
        ocvCurveActive: Boolean = false,
        selectedSocPercent: UByte? = null,
        supportsOcvLearning: Boolean = false,
        resolvedChemistry: MobileBatteryEstimatorChemistryDto = MobileBatteryEstimatorChemistryDto.UNKNOWN,
        missingCoulomb: MobileBatteryEstimatorMissingInputsDto = MobileBatteryEstimatorMissingInputsDto(
            seriesCells = false,
            chemistry = false,
            ratedCapacity = false,
        ),
        generation: ULong = 1UL,
    ): MobileBatteryEstimatorProjectionSnapshotDto {
        val eligibility = MobileBatteryEstimatorEligibilityDto(
            showInSettings = showInSettings,
            maxSupportedTier = if (showInSettings) {
                MobileBatteryEstimatorTierDto.FULL_HYBRID_WITH_OCV_LEARNING
            } else {
                MobileBatteryEstimatorTierDto.INELIGIBLE
            },
            missingForVoltageSoc = MobileBatteryEstimatorMissingInputsDto(
                seriesCells = false,
                chemistry = false,
                ratedCapacity = false,
            ),
            missingForCoulomb = missingCoulomb,
            supportsOcvLearning = supportsOcvLearning,
            resolvedChemistry = resolvedChemistry,
        )
        val summary = MobileBatteryEstimatorSummaryDto(
            enabled = enabled,
            active = active,
            eligibility = eligibility,
            activeMode = MobileBatteryEstimatorModeDto.ESR,
            needsPackReview = needsPackReview,
            esrStatus = esrStatus,
            coulombStatus = coulombStatus,
            ocvStatus = ocvStatus,
            reportedSocPercent = reportedSocPercent,
            selectedSocPercent = selectedSocPercent,
            selectedSocSource = MobileBatteryEstimatedSocSourceDto.INACTIVE,
        )
        val details = MobileBatteryEstimatorDetailsDto(
            esrStatus = esrStatus,
            coulombStatus = coulombStatus,
            ocvStatus = ocvStatus,
            observedVoltageMv = observedVoltageMv,
            compensatedVoltageMv = compensatedVoltageMv,
            learnedEsrMilliohms = null,
            esrRSquaredPermille = null,
            esrFitAgeMs = null,
            esrStatusFlags = 0u,
            esrVoltageSocPercent = esrVoltageSocPercent,
            coulombSocPercent = coulombSocPercent,
            coulombAhRemainingMilliampHours = null,
            coulombWhRemainingMilliwattHours = coulombWhRemainingMilliwattHours,
            coulombAnchor = MobileBatterySocAnchorSourceDto.UNANCHORED,
            coulombUnavailable = null,
            ocvCoveragePermille = ocvCoveragePermille,
            ocvCurveActive = ocvCurveActive,
            ocvUpdateCount = 0u.toUShort(),
            safetyEffectiveResistanceMilliohms = null,
            safetyResistanceProvenance = MobileResistanceProvenanceDto.UNAVAILABLE,
        )
        if (revisionGeneration != generation) {
            revisionGeneration = generation
            summaryRevisionCounter = 0UL
            detailsRevisionCounter = 0UL
            lastProjectedSummary = null
            lastProjectedDetails = null
        }
        if (lastProjectedSummary != summary) {
            summaryRevisionCounter += 1UL
            lastProjectedSummary = summary
        }
        if (lastProjectedDetails != details) {
            detailsRevisionCounter += 1UL
            lastProjectedDetails = details
        }
        return MobileBatteryEstimatorProjectionSnapshotDto(
            generation = generation,
            summaryRevision = summaryRevisionCounter,
            detailsRevision = detailsRevisionCounter,
            summary = summary,
            details = details,
        )
    }

    private fun allText(view: View): String {
        val builder = StringBuilder()
        if (view is TextView) {
            builder.append(view.text).append('\n')
        }
        if (view is ViewGroup) {
            for (index in 0 until view.childCount) {
                builder.append(allText(view.getChildAt(index)))
            }
        }
        return builder.toString()
    }

    private fun localizedContext(base: Context, locale: Locale): Context {
        val config = Configuration(base.resources.configuration)
        config.setLocale(locale)
        return base.createConfigurationContext(config)
    }
}
