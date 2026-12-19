package lol.cutout

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.RippleDrawable
import android.os.Bundle
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileControlRefusalReasonDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionAccessDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionDescriptorDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionIdDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionNextStepDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionRoleDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionStatusDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionStepDto
import uniffi.cutout_mobile_ffi.MobileDeviceIdentityDto
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmPreferencesDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileReadbackAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileRiderDashboardMetricDescriptorDto
import uniffi.cutout_mobile_ffi.MobileSettingAccessDto
import uniffi.cutout_mobile_ffi.MobileSettingApplyEffectDto
import uniffi.cutout_mobile_ffi.MobileSettingChoiceDto
import uniffi.cutout_mobile_ffi.MobileSettingControlDto
import uniffi.cutout_mobile_ffi.MobileSettingDescriptorDto
import uniffi.cutout_mobile_ffi.MobileSettingGroupDto
import uniffi.cutout_mobile_ffi.MobileSettingIdDto
import uniffi.cutout_mobile_ffi.MobileSettingSnapshotDto
import uniffi.cutout_mobile_ffi.MobileSettingStatusDto
import uniffi.cutout_mobile_ffi.MobileSettingTransportStatusDto
import uniffi.cutout_mobile_ffi.MobileSettingUnitDto
import uniffi.cutout_mobile_ffi.MobileSettingValueDto
import uniffi.cutout_mobile_ffi.MobileSettingValueSourceDto
import uniffi.cutout_mobile_ffi.MobileSettingsDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainDraft
import uniffi.cutout_mobile_ffi.MobileBatteryDraftDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorPreferencesDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorProjectionDto
import uniffi.cutout_mobile_ffi.MobileBatterySetupDto
import uniffi.cutout_mobile_ffi.mobileSettingFormatFixed
import uniffi.cutout_mobile_ffi.mobileSettingParseFixed
import uniffi.cutout_mobile_ffi.mobileSettingSliderMaximum
import uniffi.cutout_mobile_ffi.mobileSettingSliderProgress
import uniffi.cutout_mobile_ffi.mobileSettingSliderValue
import uniffi.cutout_mobile_ffi.mobileSettingStepNumber
import uniffi.cutout_mobile_ffi.mobileRiderDashboardProjection
import java.util.Locale

/** Android presentation of the Rust-owned Tune & settings catalog with Horizon search and inline edit flow. */
class SettingsPanel(
    context: Context,
    private val ownerLifetimeId: String,
    private val onOpenPhoneAlarms: () -> Unit = {},
    private val onChooseVehicleKind: () -> Unit = {},
    private val loadDrivetrain: (MobileConnectionAttemptTokenDto, (Result<MobileVescDrivetrainDraft?>) -> Unit) -> Unit = { _, done -> done(Result.success(null)) },
    private val saveDrivetrain: (MobileConnectionAttemptTokenDto, MobileVescDrivetrainDraft, (Result<MobileVescDrivetrainDraft>) -> Unit) -> Unit = { _, _, done -> done(Result.failure(IllegalStateException("Drivetrain persistence unavailable"))) },
    private val submitAction: (MobileConnectionAttemptTokenDto, MobileDeviceActionIdDto, () -> Unit) -> Unit = { _, _, refused -> refused() },
    private val onOpenPack: () -> Unit = {},
    private val onOpenRideDisplay: () -> Unit = {},
    private val onOpenVescDebug: () -> Unit = {},
    private val onOpenDrivetrain: (() -> Unit)? = null,
    private val onOpenVehicleType: (() -> Unit)? = null,
    private val onOpenPhoneControl: () -> Unit = {},
    private val onOpenGarage: (() -> Unit)? = null,
    private val saveBatterySetup: (MobileConnectionAttemptTokenDto, MobileBatteryDraftDto, (Result<MobileBatterySetupDto>) -> Unit) -> Unit = { _, _, done -> done(Result.failure(IllegalStateException("Battery storage unavailable"))) },
    private val resetBatterySetup: (MobileConnectionAttemptTokenDto, ULong, (Result<MobileBatterySetupDto>) -> Unit) -> Unit = { _, _, done -> done(Result.failure(IllegalStateException("Battery storage unavailable"))) },
    private val saveBatteryEstimatorPreferences: (MobileBatteryEstimatorPreferencesDto, (Result<MobileBatteryEstimatorProjectionDto>) -> Unit) -> Unit = { _, done -> done(Result.failure(IllegalStateException("Battery estimator storage unavailable"))) },
    private val onToggleRecordOnConnect: ((Boolean, (Result<Unit>) -> Unit) -> Unit)? = null,
    private val submit: (MobileConnectionAttemptTokenDto, MobileSettingIdDto, MobileSettingValueDto, () -> Unit) -> Unit,
) : ScrollView(context) {
    private sealed interface TuneRoute {
        data object Root : TuneRoute
        data class Group(val title: String, val filterGroups: Set<MobileSettingGroupDto>) : TuneRoute
        data class SettingEdit(val id: MobileSettingIdDto, val returnRoute: TuneRoute) : TuneRoute
        data object BatterySetup : TuneRoute
    }

    private val ui = CutoutUi(context)
    private val page = ui.column()
    private val rootView = ui.column()
    private val subpageView = ui.column().apply { visibility = View.GONE }

    private val garageButton = horizonButton("", primary = false, minHeightDp = 44) {
        onOpenGarage?.invoke()
    }.apply {
        tag = "settings.open-garage"
        contentDescription = context.getString(R.string.garage_section_title)
        text = "⌂"
        textSize = 22f
        setTextColor(HorizonChromeColors.INK)
        gravity = Gravity.CENTER
        minWidth = ui.dp(44)
        minimumWidth = ui.dp(44)
        minHeight = ui.dp(44)
        minimumHeight = ui.dp(44)
        setPadding(0, 0, 0, 0)
        background = HorizonScreenChrome.clickableBackground(context, 0x9414111D.toInt(), 22f)
        visibility = if (onOpenGarage != null) View.VISIBLE else View.GONE
    }
    private val horizonHeader by lazy {
        HorizonScreenChrome.buildHeader(context, context.getString(R.string.tune), "", HorizonHeaderStyle.ROOT, trailingAction = garageButton)
    }
    private var lastTopInset = 0
    private var activeSubpageHeader: HorizonScreenHeaderView? = null
    private val headerSubtitle get() = horizonHeader.subtitleView.apply { tag = "settings.vehicle-subtitle" }

    private val searchContainer = ui.row().apply {
        tag = "settings.search-bar-container"
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
        setPadding(ui.dp(14), ui.dp(2), ui.dp(6), ui.dp(2))
        visibility = View.GONE
    }
    private val searchInput = EditText(context).apply {
        tag = "settings.search"
        hint = resolveString(context, "tune_search_settings", "Search settings")
        contentDescription = hint
        textSize = 16f
        setTextColor(HorizonChromeColors.INK)
        setHintTextColor(HorizonChromeColors.MUTED_INK)
        background = null
        setSingleLine(true)
        minHeight = ui.dp(44)
    }
    private val searchClearButton = Button(context).apply {
        text = "×"
        textSize = 20f
        isAllCaps = false
        includeFontPadding = false
        setTextColor(HorizonChromeColors.MUTED_INK)
        tag = "settings.search.inline-clear"
        contentDescription = resolveString(context, "tune_clear_search", "Clear search")
        visibility = View.GONE
        minWidth = ui.dp(40)
        minimumWidth = ui.dp(40)
        minHeight = ui.dp(40)
        minimumHeight = ui.dp(40)
        setPadding(0, 0, 0, 0)
        elevation = 0f
        stateListAnimator = null
        background = HorizonScreenChrome.clickableBackground(context, Color.TRANSPARENT, 20f)
        setOnClickListener { clearSearchQuery() }
    }
    private var suppressSearchWatcher = false

    private val spotlightSection = ui.column().apply { tag = "settings.spotlight" }
    private val packRowContainer = ui.column().apply { visibility = View.GONE }
    private val packSubtitleView = ui.text("", 13f, color = HorizonChromeColors.MUTED_INK).apply {
        tag = "settings.open-pack.subtitle"
    }
    private val vehicleSetup = ui.column()
    private val chooseVehicleKind = horizonNavRow(
        title = ui.label("device.type.choose"),
        subtitleView = null,
        symbol = CutoutSymbol.GEAR,
        tagValue = "settings.choose-vehicle-kind",
        onClick = { onOpenVehicleType?.invoke() ?: onChooseVehicleKind() },
    )
    private val drivetrainRow = ui.column().apply { visibility = View.GONE }
    private val drivetrain = DrivetrainPanel(context, loadDrivetrain, saveDrivetrain)
    private val phoneControlRow = ui.column().apply { visibility = View.GONE }
    private val vescDebugRow = ui.column().apply { visibility = View.GONE }
    private val groupShortcutsSection = ui.column().apply { tag = "settings.group-shortcuts" }
    private val catalog = ui.column()
    private val actionsSection = ui.column()
    private val emptyMessage = HorizonScreenChrome.buildInfoBox(context, ui.label("controls.empty"))
    private val emptyControllerCard = HorizonScreenChrome.buildInfoBox(
        context,
        resolveString(context, "tune_no_controller_settings", "No controller settings available. You can still change phone alarms and the Ride display."),
        "settings.empty-controller-card",
    )

    private val onThisPhoneSection = ui.column().apply { tag = "settings.on-this-phone" }
    private val phoneAlarmsSubtitle = ui.text("", 13f, color = ui.muted).apply {
        tag = "settings.open-alarms.subtitle"
    }
    private val rideDisplaySubtitle = ui.text("", 13f, color = ui.muted).apply {
        tag = "settings.open-ride-display.subtitle"
    }
    private val batterySetupSubtitle = ui.text("", 13f, color = ui.muted).apply {
        tag = "settings.open-battery-setup.subtitle"
    }
    private val batterySetupRow = ui.column().apply { tag = "settings.open-battery-setup.container" }
    private var bindingRecordOnConnect = false
    private val recordOnConnectSwitch = Switch(context).apply {
        tag = "settings_record_on_connect"
        contentDescription = context.getString(R.string.picker_record_on_connect)
        isEnabled = false
        HorizonScreenChrome.applyHorizonSwitchStyle(this, context)
        setOnCheckedChangeListener { _, checked ->
            if (bindingRecordOnConnect) return@setOnCheckedChangeListener
            val toggle = onToggleRecordOnConnect ?: return@setOnCheckedChangeListener
            isEnabled = false
            toggle(checked) { result ->
                if (result.isFailure) {
                    bindingRecordOnConnect = true
                    isChecked = !checked
                    bindingRecordOnConnect = false
                }
                isEnabled = true
            }
        }
    }
    private val batterySetupPanel = BatterySetupPanel(
        context,
        saveBatterySetup,
        resetBatterySetup,
        onClose = {
            route = TuneRoute.Root
            showCurrentRouteAndRestoreScroll()
        },
        saveEstimatorPreferences = saveBatteryEstimatorPreferences,
    )
    private var currentBatteryToken: MobileConnectionAttemptTokenDto? = null
    private var lastBatteryEstimatorProjection: MobileBatteryEstimatorProjectionDto? = null
    private var lastBatteryEstimatorPreferences: MobileBatteryEstimatorPreferencesDto? = null

    private var route: TuneRoute = TuneRoute.Root
    private var searchQuery: String = ""
    private var savedRootScrollY = 0
    private var savedGroupScrollY = 0

    private var lastSnapshot: MobileSettingsDto? = null
    private var lastIdentity: MobileDeviceIdentityDto? = null
    private var lastBms: MobileBmsSnapshotDto? = null
    private var lastTelemetry: MobileTelemetrySnapshotDto? = null
    private var vehicleNickname: String? = null
    private var phoneAlarmPreferences: MobilePhoneAlarmPreferencesDto? = null
    private var rideDisplaySummary: String? = null
    private var phoneControlAvailability: MobilePhoneDriveAvailabilityDto? = null
    private var currentDescriptors: List<MobileSettingDescriptorDto> = emptyList()
    private var currentActions: List<MobileDeviceActionDescriptorDto> = emptyList()

    private var renderedGeneration: ULong? = null
    private var renderedToken: MobileConnectionAttemptTokenDto? = null
    private var descriptorKey: List<String> = emptyList()
    private var actionDescriptorKey: List<String> = emptyList()
    private var pendingUiState: Bundle? = null
    private var pendingBatterySetupRoute = false
    private var pendingBatterySetupToken: MobileConnectionAttemptTokenDto? = null
    private val rows = linkedMapOf<MobileSettingIdDto, SettingRow>()
    private val actionRows = linkedMapOf<MobileDeviceActionIdDto, ActionRow>()

    private val groups = listOf(
        MobileSettingGroupDto.INTERFACE,
        MobileSettingGroupDto.HAPTICS,
        MobileSettingGroupDto.LIMITS,
        MobileSettingGroupDto.RIDING,
        MobileSettingGroupDto.MODES,
        MobileSettingGroupDto.HARDWARE,
        MobileSettingGroupDto.REMOTE,
        MobileSettingGroupDto.BATTERY,
        MobileSettingGroupDto.LIGHTING,
    )

    init {
        setBackgroundColor(HorizonChromeColors.CANVAS)
        clipToPadding = false
        page.setPadding(0, 0, 0, ui.dp(32))

        horizonHeader.subtitleView.tag = "settings.vehicle-subtitle"
        rootView.addView(horizonHeader)

        val rootContent = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(12), ui.dp(20), 0)
        }
        rootView.addView(rootContent, LinearLayout.LayoutParams(-1, -2))

        searchContainer.addView(searchInput, LinearLayout.LayoutParams(0, -2, 1f))
        searchContainer.addView(searchClearButton, LinearLayout.LayoutParams(-2, -2))
        searchInput.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                if (suppressSearchWatcher) return
                val next = s?.toString().orEmpty()
                if (next != searchQuery) {
                    searchQuery = next
                    searchClearButton.visibility = if (searchQuery.isNotEmpty()) View.VISIBLE else View.GONE
                    applyFilterToCurrentView()
                }
            }
            override fun afterTextChanged(s: Editable?) = Unit
        })
        rootContent.addView(searchContainer, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(10) })

        rootContent.addView(spotlightSection)

        val packRow = horizonNavRow(
            title = resolveString(context, "tune_battery_pack", "Battery pack"),
            subtitleView = packSubtitleView,
            symbol = CutoutSymbol.PACK,
            tagValue = "settings.open-pack",
            onClick = onOpenPack,
        )
        packRowContainer.setBackgroundColor(HorizonChromeColors.CANVAS)
        packRowContainer.addView(packRow)
        rootContent.addView(packRowContainer, LinearLayout.LayoutParams(-1, -2))

        val dtRow = horizonNavRow(
            title = ui.label("vesc.drivetrain.title"),
            subtitleView = null,
            symbol = CutoutSymbol.SETTINGS,
            tagValue = "settings.open-drivetrain",
            onClick = { onOpenDrivetrain?.invoke() },
        )
        drivetrainRow.setBackgroundColor(HorizonChromeColors.CANVAS)
        drivetrainRow.addView(dtRow)

        vehicleSetup.addView(chooseVehicleKind, LinearLayout.LayoutParams(-1, -2))
        vehicleSetup.addView(drivetrainRow, LinearLayout.LayoutParams(-1, -2))
        vehicleSetup.addView(drivetrain, LinearLayout.LayoutParams(-1, -2).apply {
            topMargin = ui.dp(8)
            bottomMargin = ui.dp(8)
        })
        vehicleSetup.visibility = View.GONE
        rootContent.addView(vehicleSetup)

        val phoneCtrl = horizonNavRow(
            title = resolveString(context, "tune_phone_control", "Phone control"),
            subtitleView = null,
            symbol = CutoutSymbol.RIDE,
            tagValue = "settings.open-phone-control",
            onClick = onOpenPhoneControl,
        )
        phoneControlRow.setBackgroundColor(HorizonChromeColors.CANVAS)
        phoneControlRow.addView(phoneCtrl)
        rootContent.addView(phoneControlRow, LinearLayout.LayoutParams(-1, -2))

        val debugRow = horizonNavRow(
            title = ui.label("vesc.debug.title"),
            subtitleView = null,
            symbol = CutoutSymbol.SIGNAL,
            tagValue = "settings.open-vesc-debug",
            onClick = onOpenVescDebug,
        )
        vescDebugRow.setBackgroundColor(HorizonChromeColors.CANVAS)
        vescDebugRow.addView(debugRow)
        rootContent.addView(vescDebugRow, LinearLayout.LayoutParams(-1, -2))

        rootContent.addView(groupShortcutsSection)
        rootContent.addView(catalog)
        rootContent.addView(ui.space(8))
        rootContent.addView(actionsSection)

        buildOnThisPhoneSection()
        rootContent.addView(onThisPhoneSection)

        page.addView(rootView, LayoutParams(-1, -2))
        page.addView(subpageView, LayoutParams(-1, -2))
        addView(page, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        renderHeaderAndPhoneSection()
        render(null)
    }

    private fun buildOnThisPhoneSection() {
        onThisPhoneSection.addView(
            HorizonScreenChrome.buildSectionLabel(
                context,
                resolveString(context, "tune_on_this_phone", "On this phone"),
            ).apply { isAccessibilityHeading = true },
        )
        val list = ui.column().apply { setBackgroundColor(HorizonChromeColors.CANVAS) }
        list.addView(
            horizonNavRow(
                title = context.getString(R.string.phone_alarm_title),
                subtitleView = phoneAlarmsSubtitle,
                symbol = CutoutSymbol.BELL,
                tagValue = "settings.open-alarms",
                onClick = onOpenPhoneAlarms,
            ),
        )
        list.addView(
            horizonNavRow(
                title = context.getString(R.string.ride_display_settings),
                subtitleView = rideDisplaySubtitle,
                symbol = CutoutSymbol.SETTINGS,
                tagValue = "settings.open-ride-display",
                onClick = onOpenRideDisplay,
            ),
        )
        batterySetupRow.addView(horizonNavRow(
            title = ui.label("battery.setup.title"),
            subtitleView = batterySetupSubtitle,
            symbol = CutoutSymbol.PACK,
            tagValue = "tune.open-battery-setup",
            onClick = {
                if (currentBatteryToken != null) {
                    route = TuneRoute.BatterySetup
                    showCurrentRoute()
                    post { scrollTo(0, 0) }
                }
            },
        ))
        list.addView(batterySetupRow)
        list.addView(buildRecordOnConnectRow())
        onThisPhoneSection.addView(list, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun buildRecordOnConnectRow(): LinearLayout = ui.row().apply {
        tag = "settings.record-on-connect"
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = ui.dp(56)
        setPadding(0, ui.dp(12), 0, ui.dp(12))
        setBackgroundColor(HorizonChromeColors.CANVAS)
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        addView(ui.icon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH, 22))
        val textCol = ui.column().apply {
            setPadding(ui.dp(12), 0, ui.dp(8), 0)
            addView(ui.text(context.getString(R.string.picker_record_on_connect), 16f, true, HorizonChromeColors.INK))
        }
        addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(recordOnConnectSwitch)
    }

    /** Extends the root, subpage, and battery-setup header backdrops into the status-bar inset. */
    fun setTopInset(px: Int) {
        val safePx = px.coerceAtLeast(0)
        if (lastTopInset == safePx) return
        lastTopInset = safePx
        horizonHeader.setTopInset(safePx)
        activeSubpageHeader?.setTopInset(safePx)
        batterySetupPanel.setTopInset(safePx)
    }

    /** Updates the persisted Record on connect toggle without triggering a save callback. */
    fun bindRecordOnConnect(enabled: Boolean?, busy: Boolean = false) {
        bindingRecordOnConnect = true
        try {
            recordOnConnectSwitch.isChecked = enabled == true
            recordOnConnectSwitch.isEnabled = enabled != null && !busy
        } finally {
            bindingRecordOnConnect = false
        }
    }

    /** Handles Android Back across Edit -> Group -> Root (and Drivetrain review). */
    fun handleBack(): Boolean {
        when (val current = route) {
            is TuneRoute.SettingEdit -> {
                route = current.returnRoute
                showCurrentRouteAndRestoreScroll()
                return true
            }
            is TuneRoute.Group -> {
                route = TuneRoute.Root
                showCurrentRouteAndRestoreScroll()
                return true
            }
            TuneRoute.BatterySetup -> {
                batterySetupPanel.cancelDraftAndClose()
                return true
            }
            TuneRoute.Root -> return drivetrain.handleBack()
        }
    }

    /** Updates Horizon vehicle nickname, phone-section summaries, and Phone control eligibility. */
    fun renderTuneContext(
        presentation: BlePresentation,
        vehicleNickname: String? = null,
        phoneAlarmPreferences: MobilePhoneAlarmPreferencesDto? = null,
        rideDisplaySummary: String? = null,
        phoneControlAvailability: MobilePhoneDriveAvailabilityDto? = null,
    ) {
        this.vehicleNickname = vehicleNickname?.trim()?.takeIf(String::isNotBlank)
        this.phoneAlarmPreferences = phoneAlarmPreferences
        this.rideDisplaySummary = rideDisplaySummary?.takeIf(String::isNotBlank)
        this.phoneControlAvailability = phoneControlAvailability
        val connection = presentation.session?.connection
        val verifiedToken = if (connection?.token != null &&
            connection.readiness == MobileConnectionReadinessDto.VERIFIED &&
            connection.transport == MobileConnectionTransportStateDto.CONNECTED &&
            presentation.batterySetup != null) connection.token else null
        val tokenChanged = currentBatteryToken != verifiedToken
        if (tokenChanged && route == TuneRoute.BatterySetup) {
            route = TuneRoute.Root
            showCurrentRouteAndRestoreScroll()
        }
        currentBatteryToken = verifiedToken
        lastBatterySetup = presentation.batterySetup.takeIf { verifiedToken != null }
        lastBatteryEstimatorProjection = presentation.batteryEstimatorProjection.takeIf { verifiedToken != null }
        lastBatteryEstimatorPreferences = presentation.batteryEstimatorPreferences.takeIf { verifiedToken != null }
        batterySetupPanel.bind(
            verifiedToken,
            lastBatterySetup,
            lastBatteryEstimatorProjection,
            lastBatteryEstimatorPreferences,
        )
        if (pendingBatterySetupRoute && verifiedToken != null) {
            val matchesPending = pendingBatterySetupToken == verifiedToken
            pendingBatterySetupRoute = false
            pendingBatterySetupToken = null
            if (matchesPending) {
                route = TuneRoute.BatterySetup
                showCurrentRoute()
            }
        }
        batterySetupRow.visibility = if (verifiedToken != null) View.VISIBLE else View.GONE
        batterySetupSubtitle.text = batterySetupSummary(presentation.batterySetup)
        renderVehicleSetup(presentation)
    }

    /** Reflect Rust's application/type projection; speed availability never removes setup. */
    fun renderVehicleSetup(value: BlePresentation) {
        val identity = value.session?.identity
        val token = value.session?.connection?.token
        val prevIdentity = lastIdentity
        val prevHadPack = shouldShowPackRow(lastIdentity, lastBms, renderedToken)
        lastIdentity = identity
        lastBms = value.bms
        lastTelemetry = value.telemetry

        val standardVesc = identity?.protocol == MobileProtocolFamilyDto.VESC &&
            identity.vescApplication == MobileVescApplicationDiscoveryDto.ABSENT
        val typeChoice = identity?.classificationRequirement == MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED ||
            identity?.classificationProvenance == MobileVehicleClassificationProvenanceDto.USER_PROVIDED

        vehicleSetup.visibility = if (token != null && (standardVesc || typeChoice)) View.VISIBLE else View.GONE
        chooseVehicleKind.visibility = if (typeChoice && token != null) View.VISIBLE else View.GONE
        val showInlineDrivetrain = standardVesc && token != null && onOpenDrivetrain == null
        val showDrivetrainNav = standardVesc && token != null && onOpenDrivetrain != null
        drivetrainRow.visibility = if (showDrivetrainNav) View.VISIBLE else View.GONE
        drivetrain.visibility = if (showInlineDrivetrain) View.VISIBLE else View.GONE
        drivetrain.setVehicleKindLabel(vehicleKindLabel(identity))
        drivetrain.bind(token.takeIf { standardVesc })
        drivetrain.updateControllerSuggestion(
            token.takeIf { standardVesc },
            value.vescMotorConfiguration?.drivetrainDraft,
        )

        val showPhoneControl = token != null &&
            (phoneControlAvailability is MobilePhoneDriveAvailabilityDto.Ready ||
                phoneControlAvailability is MobilePhoneDriveAvailabilityDto.Active)
        phoneControlRow.visibility = if (showPhoneControl) View.VISIBLE else View.GONE

        val showVescDebug = token != null && identity?.protocol == MobileProtocolFamilyDto.VESC
        vescDebugRow.visibility = if (showVescDebug) View.VISIBLE else View.GONE

        val showPack = shouldShowPackRow(identity, value.bms, token)
        packRowContainer.visibility = if (showPack && searchQuery.isBlank()) View.VISIBLE else View.GONE

        renderHeaderAndPhoneSection()
        if (prevIdentity != identity || prevHadPack != showPack) {
            if (route is TuneRoute.Root && lastSnapshot != null) {
                rebuildGroupShortcuts(currentDescriptors)
            }
        }
    }

    /** Apply owner snapshots without replacing editors when only their observation age changes. */
    fun render(snapshot: MobileSettingsDto?) {
        lastSnapshot = snapshot
        if (snapshot == null) {
            if (renderedGeneration != null || renderedToken != null) {
                route = TuneRoute.Root
                pendingBatterySetupRoute = false
                pendingBatterySetupToken = null
                clearSearchQuery()
                rebuild(emptyList(), emptyList(), null)
            }
            emptyMessage.text = ui.label("settings.readback.unavailable")
            if (emptyMessage.parent == null) catalog.addView(emptyMessage)
            searchContainer.visibility = View.GONE
            return
        }
        val descriptors = groups.flatMap { group ->
            snapshot.settingDescriptors.filter {
                it.group == group && it.access != MobileSettingAccessDto.UNVERIFIED
            }.sortedBy { it.order.toInt() }
        }
        val key = descriptors.map { descriptorKey(it) }
        val actions = snapshot.actionDescriptors.filter { it.access != MobileDeviceActionAccessDto.UNVERIFIED }
            .sortedBy { it.order.toInt() }
        val actionKey = actions.map { "${it.id}:${it.role}:${it.access}:${it.labelKey}:${it.helpKey}" }
        val token = snapshot.connection.token
        val stableToken = token != null && token.generation == snapshot.connection.generation
        val attemptChanged = renderedGeneration != snapshot.connection.generation || renderedToken != token
        val hadPreviousConnection = renderedGeneration != null || renderedToken != null

        if (attemptChanged) {
            // Switching or replacing vehicles invalidates any in-flight drill-down or edit step.
            route = TuneRoute.Root
            pendingBatterySetupRoute = false
            pendingBatterySetupToken = null
            if (hadPreviousConnection) {
                clearSearchQuery()
            }
        }

        if (attemptChanged || key != descriptorKey || actionKey != actionDescriptorKey) {
            rebuild(descriptors, actions, snapshot)
        }
        renderedGeneration = snapshot.connection.generation
        renderedToken = token
        descriptorKey = key
        actionDescriptorKey = actionKey
        currentDescriptors = descriptors
        currentActions = actions

        val interactable = stableToken &&
            snapshot.connection.readiness == MobileConnectionReadinessDto.VERIFIED &&
            snapshot.connection.transport == MobileConnectionTransportStateDto.CONNECTED
        rows.values.forEach { row ->
            row.render(snapshot.settings.firstOrNull { it.id == row.descriptor.id }, token, interactable)
        }
        actionRows.values.forEach { row ->
            row.render(snapshot.actions.firstOrNull { it.id == row.descriptor.id }, token, interactable)
        }
        if (route !is TuneRoute.Root) {
            updateSubpageState()
        }
        restorePendingState(token)
    }

    /** Persist local editing state only; Rust remains the owner of setting and request state. */
    fun saveUiState(): Bundle = Bundle().apply {
        putString("search.query", searchQuery)
        putInt("scroll.root", savedRootScrollY)
        putInt("scroll.group", savedGroupScrollY)
        val token = renderedToken ?: return@apply
        putString("attempt.generation", token.generation.toString())
        putString("attempt.platform", token.platformIdentifier)
        putString("attempt.owner", ownerLifetimeId)
        when (val current = route) {
            TuneRoute.Root -> putString("route.kind", "root")
            is TuneRoute.Group -> {
                putString("route.kind", "group")
                putString("route.group.title", current.title)
                putStringArrayList("route.group.filters", ArrayList(current.filterGroups.map { it.name }))
            }
            TuneRoute.BatterySetup -> putString("route.kind", "battery_setup")
            is TuneRoute.SettingEdit -> when (val ret = current.returnRoute) {
                is TuneRoute.Group -> {
                    putString("route.kind", "group")
                    putString("route.group.title", ret.title)
                    putStringArrayList("route.group.filters", ArrayList(ret.filterGroups.map { it.name }))
                }
                TuneRoute.BatterySetup -> putString("route.kind", "battery_setup")
                TuneRoute.Root, is TuneRoute.SettingEdit -> putString("route.kind", "root")
            }
        }
        rows.forEach { (id, row) -> row.saveUiState()?.let { putBundle("row.${id.name}", it) } }
        drivetrain.saveUiState(token)?.let { putBundle("drivetrain", it) }
        batterySetupPanel.saveUiState()?.let { putBundle("battery.setup", it) }
    }

    /** Restore local drafts only after the matching attempt snapshot has arrived. */
    fun restoreUiState(saved: Bundle?) {
        saved?.getString("search.query")?.let { restoredQuery ->
            if (restoredQuery != searchQuery) {
                searchQuery = restoredQuery
                suppressSearchWatcher = true
                try {
                    searchInput.setText(restoredQuery)
                    searchInput.setSelection(searchInput.length())
                } finally {
                    suppressSearchWatcher = false
                }
                searchClearButton.visibility = if (searchQuery.isNotEmpty()) View.VISIBLE else View.GONE
            }
        }
        if (saved != null) {
            savedRootScrollY = saved.getInt("scroll.root", 0)
            savedGroupScrollY = saved.getInt("scroll.group", 0)
        }
        pendingUiState = saved?.takeIf {
            it.containsKey("attempt.generation") && it.containsKey("attempt.platform") && it.containsKey("attempt.owner")
        }
        val token = renderedToken ?: return
        restorePendingState(token)
    }

    private fun restorePendingState(token: MobileConnectionAttemptTokenDto?) {
        val saved = pendingUiState ?: return
        if (token == null) return
        val matches = saved.getString("attempt.owner") == ownerLifetimeId &&
            saved.getString("attempt.generation") == token.generation.toString() &&
            saved.getString("attempt.platform") == token.platformIdentifier
        pendingUiState = null
        if (matches) {
            rows.forEach { (id, row) -> row.restoreUiState(saved.getBundle("row.${id.name}")) }
            drivetrain.restoreUiState(token, saved.getBundle("drivetrain"))
            batterySetupPanel.restoreUiState(saved.getBundle("battery.setup"))
            when (saved.getString("route.kind")) {
                "group" -> {
                    val title = saved.getString("route.group.title")
                    val filters = saved.getStringArrayList("route.group.filters")
                        ?.mapNotNull { name -> runCatching { MobileSettingGroupDto.valueOf(name) }.getOrNull() }
                        ?.toSet()
                        .orEmpty()
                    if (!title.isNullOrBlank() && filters.isNotEmpty()) {
                        route = TuneRoute.Group(title, filters)
                        showCurrentRoute()
                    }
                }
                "battery_setup" -> {
                    if (currentBatteryToken == token) {
                        route = TuneRoute.BatterySetup
                        showCurrentRoute()
                    } else {
                        pendingBatterySetupRoute = true
                        pendingBatterySetupToken = token
                    }
                }
            }
        } else {
            pendingBatterySetupRoute = false
            pendingBatterySetupToken = null
            if (searchQuery.isNotEmpty()) {
                clearSearchQuery()
            }
        }
    }

    private fun descriptorKey(value: MobileSettingDescriptorDto) =
        "${value.id}:${value.group}:${value.order}:${value.control}:${value.access}:${value.labelKey}"

    private fun shouldShowPackRow(
        identity: MobileDeviceIdentityDto?,
        bms: MobileBmsSnapshotDto?,
        token: MobileConnectionAttemptTokenDto?,
    ): Boolean {
        if (token == null) return false
        if (bms != null) return bms.availability != MobileReadbackAvailabilityDto.UNSUPPORTED
        return identity?.vehicleKind == MobileVehicleKindDto.ELECTRIC_UNICYCLE
    }

    private fun vehicleKindLabel(identity: MobileDeviceIdentityDto?): String? {
        if (identity == null) return null
        val kind = when (identity.vehicleKind) {
            MobileVehicleKindDto.ELECTRIC_UNICYCLE -> ui.label("vesc.vehicle.electric_unicycle")
            MobileVehicleKindDto.ONEWHEEL -> {
                val base = resolveString(context, "tune_vehicle_onewheel", "Onewheel")
                if (identity.vescApplication == MobileVescApplicationDiscoveryDto.REFLOAT) "$base · Refloat" else base
            }
            MobileVehicleKindDto.ESKATE -> ui.label("vesc.vehicle.skateboard")
            MobileVehicleKindDto.SCOOTER -> ui.label("device.type.scooter")
            MobileVehicleKindDto.EBIKE -> resolveString(context, "tune_vehicle_ebike", "E-bike")
            MobileVehicleKindDto.EMOTO -> ui.label("device.type.emoto")
            MobileVehicleKindDto.UNKNOWN -> ui.label("vesc.vehicle.unknown")
        }
        return kind
    }

    private fun renderHeaderAndPhoneSection() {
        val identity = lastIdentity
        val kindText = vehicleKindLabel(identity)
        val nickname = vehicleNickname
        headerSubtitle.text = when {
            identity == null && nickname == null ->
                resolveString(context, "tune_disconnected_subtitle", "No vehicle connected")
            nickname != null && kindText != null -> "$nickname · $kindText"
            nickname != null -> nickname
            else -> kindText.orEmpty()
        }
        horizonHeader.updateSubtitle(headerSubtitle.text)

        val packPercent = lastBms?.energyPercent?.value?.value?.toInt()
            ?: lastTelemetry?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
                ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.BatteryLevel>()
                ?.firstOrNull()?.reading?.value?.value?.toInt()
        val hasGroups = lastBms?.groups?.isNotEmpty() == true
        packSubtitleView.text = when {
            packPercent != null && hasGroups -> "$packPercent% · ${resolveString(context, "tune_group_voltages", "Group voltages")}"
            packPercent != null -> "$packPercent%"
            else -> resolveString(context, "tune_group_voltages", "Group voltages")
        }

        val prefs = phoneAlarmPreferences
        phoneAlarmsSubtitle.text = when {
            prefs == null -> resolveString(context, "tune_phone_alarms_default_summary", "PWM duty & headroom alerts")
            prefs.enabled -> "${prefs.pwmDutyPercent.toInt()}% duty · ${prefs.pwmHeadroomPercent.toInt()}% headroom"
            else -> "${context.getString(R.string.off)} · ${prefs.pwmDutyPercent.toInt()}% duty"
        }

        rideDisplaySubtitle.text = rideDisplaySummary
            ?: resolveString(context, "tune_ride_display_default_summary", "Horizon · 20% marker")
        batterySetupSubtitle.text = batterySetupSummary(lastBatterySetup)
    }

    private var lastBatterySetup: MobileBatterySetupDto? = null

    private fun batterySetupSummary(setup: MobileBatterySetupDto?): String = when {
        setup == null -> batteryLabel("battery.setup.unavailable", "Unavailable")
        setup.needsReview -> batteryLabel("battery.setup.review", "Check battery")
        setup.capacityWh != null -> "${setup.capacityWh} Wh"
        else -> batteryLabel("battery.setup.set_capacity", "Set capacity")
    }

    private fun batteryLabel(key: String, fallback: String): String = ui.label(key).let {
        if (it == context.getString(R.string.setting_unknown)) fallback else it
    }

    private fun spotlightDescriptor(descriptors: List<MobileSettingDescriptorDto>): MobileSettingDescriptorDto? =
        descriptors.firstOrNull {
            it.id == MobileSettingIdDto.HEADLIGHT &&
                it.access == MobileSettingAccessDto.WRITABLE &&
                it.control is MobileSettingControlDto.Boolean
        } ?: descriptors.firstOrNull {
            it.id == MobileSettingIdDto.HIGH_BEAM &&
                it.access == MobileSettingAccessDto.WRITABLE &&
                it.control is MobileSettingControlDto.Boolean
        }

    private fun rebuild(
        descriptors: List<MobileSettingDescriptorDto>,
        actions: List<MobileDeviceActionDescriptorDto>,
        snapshot: MobileSettingsDto?,
    ) {
        rows.values.forEach { it.dismissTransientUi() }
        renderedGeneration = snapshot?.connection?.generation
        renderedToken = snapshot?.connection?.token
        currentDescriptors = descriptors
        currentActions = actions

        spotlightSection.removeAllViews()
        groupShortcutsSection.removeAllViews()
        catalog.removeAllViews()
        actionsSection.removeAllViews()
        rows.clear()
        actionRows.clear()

        searchContainer.visibility = if (descriptors.isNotEmpty()) View.VISIBLE else View.GONE

        if (descriptors.isEmpty() && actions.isEmpty()) {
            if (snapshot == null) {
                catalog.addView(emptyMessage)
            } else {
                catalog.addView(emptyControllerCard)
            }
            showCurrentRoute()
            return
        }

        val spotlight = spotlightDescriptor(descriptors)
        if (spotlight != null) {
            val row = SettingRow(spotlight)
            rows[spotlight.id] = row
            val holder = ui.column().apply {
                setBackgroundColor(HorizonChromeColors.CANVAS)
                addView(row.root)
            }
            spotlightSection.addView(holder, LinearLayout.LayoutParams(-1, -2))
        }

        rebuildGroupShortcuts(descriptors)

        val remaining = descriptors.filter { it.id != spotlight?.id }
        groups.forEach { group ->
            val section = remaining.filter { it.group == group }
            if (section.isNotEmpty()) {
                val title = HorizonScreenChrome.buildSectionLabel(context, ui.label(groupKey(group))).apply {
                    isAccessibilityHeading = true
                    tag = "settings.group-header.${group.name.lowercase()}"
                }
                val list = ui.column().apply {
                    tag = "settings.group-card.${group.name.lowercase()}"
                    setBackgroundColor(HorizonChromeColors.CANVAS)
                    setPadding(0, 0, 0, 0)
                }
                section.forEach { descriptor ->
                    val row = SettingRow(descriptor)
                    rows[descriptor.id] = row
                    list.addView(row.root)
                }
                catalog.addView(title)
                catalog.addView(list)
            }
        }

        if (actions.isNotEmpty()) {
            actionsSection.addView(HorizonScreenChrome.buildSectionLabel(context, ui.label("controls.actions")).apply {
                isAccessibilityHeading = true
            })
            val list = ui.column().apply {
                setBackgroundColor(HorizonChromeColors.CANVAS)
            }
            actions.forEach { descriptor ->
                val row = ActionRow(descriptor)
                actionRows[descriptor.id] = row
                list.addView(row.root)
            }
            actionsSection.addView(list)
        }

        applyFilterToCurrentView()
        showCurrentRoute()
    }

    private fun rebuildGroupShortcuts(descriptors: List<MobileSettingDescriptorDto>) {
        groupShortcutsSection.removeAllViews()
        if (descriptors.isEmpty() || searchQuery.isNotBlank()) return

        val kind = lastIdentity?.vehicleKind
        val shortcuts = mutableListOf<Pair<String, Set<MobileSettingGroupDto>>>()
        if (kind == MobileVehicleKindDto.ELECTRIC_UNICYCLE) {
            val pedalGroups = setOf(MobileSettingGroupDto.RIDING, MobileSettingGroupDto.MODES)
            if (descriptors.any { it.group in pedalGroups && it.id != MobileSettingIdDto.HEADLIGHT }) {
                shortcuts += resolveString(context, "tune_group_pedals", "Pedals") to pedalGroups
            }
            val limitGroups = setOf(MobileSettingGroupDto.LIMITS, MobileSettingGroupDto.HAPTICS)
            if (descriptors.any { it.group in limitGroups }) {
                shortcuts += resolveString(context, "tune_group_wheel_limits", "Wheel limits and alarms") to limitGroups
            }
            shortcuts += resolveString(context, "tune_group_all_wheel", "All wheel settings") to groups.toSet()
        } else {
            groups.forEach { group ->
                if (descriptors.any { it.group == group }) {
                    shortcuts += ui.label(groupKey(group)) to setOf(group)
                }
            }
            val allLabel = if (lastIdentity?.vescApplication == MobileVescApplicationDiscoveryDto.REFLOAT) {
                resolveString(context, "tune_group_all_refloat", "All Refloat settings")
            } else {
                resolveString(context, "tune_group_controller", "Controller settings")
            }
            shortcuts += allLabel to groups.toSet()
        }

        if (shortcuts.isEmpty()) return
        val list = ui.column().apply { setBackgroundColor(HorizonChromeColors.CANVAS) }
        shortcuts.forEachIndexed { index, (title, filterGroups) ->
            list.addView(horizonNavRow(
                title = title,
                subtitleView = null,
                symbol = CutoutSymbol.SETTINGS,
                tagValue = "settings.shortcut.${index}",
                onClick = { openGroupRoute(title, filterGroups) },
            ))
        }
        groupShortcutsSection.addView(list, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(8) })
    }

    private fun openGroupRoute(title: String, filterGroups: Set<MobileSettingGroupDto>) {
        savedRootScrollY = scrollY
        route = TuneRoute.Group(title, filterGroups)
        showCurrentRoute()
        post { scrollTo(0, 0) }
    }

    private fun openSettingEdit(id: MobileSettingIdDto) {
        when (route) {
            TuneRoute.Root -> savedRootScrollY = scrollY
            is TuneRoute.Group -> savedGroupScrollY = scrollY
            is TuneRoute.SettingEdit,
            TuneRoute.BatterySetup,
            -> Unit
        }
        route = TuneRoute.SettingEdit(id, route)
        showCurrentRoute()
        post { scrollTo(0, 0) }
    }

    private fun showCurrentRoute() {
        val current = route
        rootView.visibility = if (current is TuneRoute.Root) View.VISIBLE else View.GONE
        subpageView.visibility = if (current is TuneRoute.Root) View.GONE else View.VISIBLE
        if (current !is TuneRoute.Root) {
            renderSubpage()
        }
    }

    private fun showCurrentRouteAndRestoreScroll() {
        showCurrentRoute()
        val targetScroll = when (route) {
            TuneRoute.Root -> savedRootScrollY
            is TuneRoute.Group -> savedGroupScrollY
            is TuneRoute.SettingEdit,
            TuneRoute.BatterySetup,
            -> 0
        }
        post { scrollTo(0, targetScroll) }
    }

    private fun clearSearchQuery() {
        searchQuery = ""
        suppressSearchWatcher = true
        try {
            searchInput.setText("")
        } finally {
            suppressSearchWatcher = false
        }
        searchClearButton.visibility = View.GONE
        applyFilterToCurrentView()
    }

    private fun matchesSearch(descriptor: MobileSettingDescriptorDto, query: String): Boolean {
        if (query.isBlank()) return true
        val q = query.trim()
        return ui.label(descriptor.labelKey).contains(q, ignoreCase = true) ||
            ui.label(groupKey(descriptor.group)).contains(q, ignoreCase = true)
    }

    private fun applyFilterToCurrentView() {
        val query = searchQuery.trim()
        val searching = query.isNotEmpty()
        spotlightSection.visibility = if (!searching && spotlightSection.childCount > 0) View.VISIBLE else View.GONE
        groupShortcutsSection.visibility = if (!searching && groupShortcutsSection.childCount > 0) View.VISIBLE else View.GONE
        packRowContainer.visibility = if (!searching && shouldShowPackRow(lastIdentity, lastBms, renderedToken)) View.VISIBLE else View.GONE

        catalog.findViewWithTag<View>("settings.search.empty")?.let(catalog::removeView)

        var anyMatch = false
        val spotlightId = spotlightDescriptor(currentDescriptors)?.id
        groups.forEach { group ->
            val header = catalog.findViewWithTag<View>("settings.group-header.${group.name.lowercase()}") ?: return@forEach
            val card = catalog.findViewWithTag<LinearLayout>("settings.group-card.${group.name.lowercase()}") ?: return@forEach
            var visibleInGroup = 0
            val groupDescriptors = currentDescriptors.filter { it.group == group && it.id != spotlightId }
            groupDescriptors.forEach { descriptor ->
                val row = rows[descriptor.id] ?: return@forEach
                val matches = matchesSearch(descriptor, query)
                row.root.visibility = if (matches) View.VISIBLE else View.GONE
                if (matches) {
                    visibleInGroup++
                    anyMatch = true
                }
            }
            val groupVisible = visibleInGroup > 0
            header.visibility = if (groupVisible) View.VISIBLE else View.GONE
            card.visibility = if (groupVisible) View.VISIBLE else View.GONE
        }

        if (searching && spotlightId != null) {
            val spotlightDescriptor = currentDescriptors.firstOrNull { it.id == spotlightId }
            if (spotlightDescriptor != null && matchesSearch(spotlightDescriptor, query)) {
                spotlightSection.visibility = View.VISIBLE
                anyMatch = true
            }
        }

        if (searching && !anyMatch && currentDescriptors.isNotEmpty()) {
            val emptySearch = ui.column().apply {
                tag = "settings.search.empty"
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
                setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
                addView(ui.text(
                    resolveString(context, "tune_search_no_matches", "No settings match \"%1\$s\".").let { pattern ->
                        if (pattern.contains("%1\$s")) String.format(pattern, query) else "No settings match \"$query\"."
                    },
                    14.5f,
                    color = HorizonChromeColors.MUTED_INK,
                ))
                addView(ui.space(12))
                addView(HorizonScreenChrome.buildPrimaryButton(
                    context,
                    resolveString(context, "tune_clear_search", "Clear search"),
                    "settings.search.clear",
                    minHeightDp = 48,
                ) { clearSearchQuery() })
            }
            catalog.addView(emptySearch, 0)
        }

        if (route is TuneRoute.Group) {
            renderSubpage()
        }
    }

    private fun renderSubpage() {
        activeSubpageHeader = null
        subpageView.removeAllViews()
        when (val current = route) {
            TuneRoute.Root -> Unit
            is TuneRoute.Group -> renderGroupSubpage(current)
            is TuneRoute.SettingEdit -> renderSettingEditSubpage(current)
            TuneRoute.BatterySetup -> {
                batterySetupPanel.setTopInset(lastTopInset)
                batterySetupPanel.bind(
                    currentBatteryToken,
                    lastBatterySetup,
                    lastBatteryEstimatorProjection,
                    lastBatteryEstimatorPreferences,
                )
                batterySetupPanel.openForCurrentVehicle()
                (batterySetupPanel.parent as? ViewGroup)?.removeView(batterySetupPanel)
                subpageView.addView(
                    batterySetupPanel,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
            }
        }
    }

    private fun updateSubpageState() {
        val current = route
        if (current is TuneRoute.SettingEdit) {
            val row = rows[current.id] ?: return
            val valueView = subpageView.findViewWithTag<TextView>("settings.detail.current-value") ?: return
            val hasCurrent = row.currentSnapshot()?.current != null
            valueView.text = if (hasCurrent) {
                row.currentSummaryText()
            } else {
                resolveString(context, "tune_waiting_for_data", "Waiting for data")
            }
            valueView.setTextColor(HorizonChromeColors.PEACH)
            val canEdit = row.isInteractableNow() && row.descriptor.access == MobileSettingAccessDto.WRITABLE
            val hasUnsentDraft = row.hasUnsentDraft()
            subpageView.findViewWithTag<EditText>("settings.detail.editor")?.let { editor ->
                editor.isEnabled = canEdit
                editor.isFocusable = canEdit
                editor.isFocusableInTouchMode = canEdit
                if (!canEdit) editor.clearFocus()
            }
            subpageView.findViewWithTag<View>("settings.detail.boolean.false")?.isEnabled = canEdit
            subpageView.findViewWithTag<View>("settings.detail.boolean.true")?.isEnabled = canEdit
            (row.descriptor.control as? MobileSettingControlDto.Choices)?.choices?.forEach { choice ->
                subpageView.findViewWithTag<View>("settings.detail.choice.${choice.id}")?.let { choiceView ->
                    choiceView.isEnabled = canEdit
                    choiceView.isClickable = canEdit
                }
            }
            subpageView.findViewWithTag<View>("settings.detail.apply")?.let { apply ->
                apply.isEnabled = canEdit
                apply.alpha = if (canEdit) 1f else 0.5f
            }
            subpageView.findViewWithTag<View>("settings.detail.discard")?.let { discard ->
                discard.isEnabled = hasUnsentDraft
                discard.alpha = if (hasUnsentDraft) 1f else 0.5f
            }
        }
    }

    private fun renderGroupSubpage(groupRoute: TuneRoute.Group) {
        val header = HorizonScreenChrome.buildHeader(
            context,
            groupRoute.title,
            headerSubtitle.text.toString(),
            HorizonHeaderStyle.DETAIL,
            onBack = { handleBack() },
        ).apply {
            setTopInset(lastTopInset)
        }
        activeSubpageHeader = header
        subpageView.addView(header)
        val content = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(12), ui.dp(20), 0)
        }
        subpageView.addView(content, LinearLayout.LayoutParams(-1, -2))

        val subSearch = EditText(context).apply {
            tag = "settings.group.search"
            hint = resolveString(context, "tune_search_settings", "Search settings")
            setText(searchQuery)
            textSize = 16f
            setTextColor(HorizonChromeColors.INK)
            setHintTextColor(HorizonChromeColors.MUTED_INK)
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
            setPadding(ui.dp(14), ui.dp(11), ui.dp(14), ui.dp(11))
            minHeight = ui.dp(46)
            setSingleLine(true)
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    val next = s?.toString().orEmpty()
                    if (next != searchQuery) {
                        searchQuery = next
                        suppressSearchWatcher = true
                        try {
                            searchInput.setText(next)
                        } finally {
                            suppressSearchWatcher = false
                        }
                        searchClearButton.visibility = if (searchQuery.isNotEmpty()) View.VISIBLE else View.GONE
                        populateGroupList(groupRoute)
                    }
                }
                override fun afterTextChanged(s: Editable?) = Unit
            })
        }
        content.addView(subSearch, LinearLayout.LayoutParams(-1, -2))
        content.addView(ui.space(10))
        val listHolder = ui.column().apply { tag = "settings.group.list" }
        content.addView(listHolder, LinearLayout.LayoutParams(-1, -2))
        populateGroupList(groupRoute)
    }

    private fun populateGroupList(groupRoute: TuneRoute.Group) {
        val listHolder = subpageView.findViewWithTag<LinearLayout>("settings.group.list") ?: return
        listHolder.removeAllViews()
        val matching = currentDescriptors.filter {
            it.group in groupRoute.filterGroups && matchesSearch(it, searchQuery)
        }
        if (matching.isEmpty()) {
            val emptyBox = ui.column().apply {
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
                setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
                addView(ui.text(resolveString(context, "tune_search_no_matches_simple", "No matching settings."), 14.5f, color = HorizonChromeColors.MUTED_INK))
                if (searchQuery.isNotBlank()) {
                    addView(ui.space(12))
                    addView(HorizonScreenChrome.buildPrimaryButton(
                        context,
                        resolveString(context, "tune_clear_search", "Clear search"),
                        "settings.group.clear-search",
                        minHeightDp = 48,
                    ) {
                        clearSearchQuery()
                        subpageView.findViewWithTag<EditText>("settings.group.search")?.setText("")
                        populateGroupList(groupRoute)
                    })
                }
            }
            listHolder.addView(emptyBox)
            return
        }
        val list = ui.column().apply { setBackgroundColor(HorizonChromeColors.CANVAS) }
        matching.forEach { descriptor ->
            val row = rows[descriptor.id]
            val currentText = row?.currentSummaryText() ?: context.getString(R.string.setting_unknown)
            val item = ui.row().apply {
                tag = "settings.group.item.${descriptor.id}"
                minimumHeight = ui.dp(56)
                setPadding(0, ui.dp(12), 0, ui.dp(12))
                background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, 0f, 0x22FFF5E8)
                foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                isClickable = true
                isFocusable = true
                val texts = ui.column().apply {
                    addView(ui.text(ui.label(descriptor.labelKey), 16f, true, HorizonChromeColors.INK))
                    addView(ui.space(2))
                    addView(ui.text(ui.label(groupKey(descriptor.group)), 13f, color = HorizonChromeColors.MUTED_INK))
                }
                addView(texts, LinearLayout.LayoutParams(0, -2, 1f))
                addView(ui.text(currentText, 14.5f, true, HorizonChromeColors.PEACH).apply {
                    setPadding(ui.dp(8), 0, ui.dp(8), 0)
                })
                addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16))
                setOnClickListener { openSettingEdit(descriptor.id) }
            }
            list.addView(item)
        }
        listHolder.addView(list)
    }

    private fun renderSettingEditSubpage(editRoute: TuneRoute.SettingEdit) {
        val row = rows[editRoute.id]
        val descriptor = row?.descriptor
        if (row == null || descriptor == null) {
            route = editRoute.returnRoute
            showCurrentRoute()
            return
        }
        val detailSubtitle = listOfNotNull(vehicleKindLabel(lastIdentity), ui.label(groupKey(descriptor.group))).joinToString(" · ")
        val header = HorizonScreenChrome.buildHeader(
            context,
            ui.label(descriptor.labelKey),
            detailSubtitle,
            HorizonHeaderStyle.DETAIL,
            onBack = { handleBack() },
        ).apply {
            setTopInset(lastTopInset)
        }
        activeSubpageHeader = header
        subpageView.addView(header)
        val content = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(10), ui.dp(20), 0)
        }
        subpageView.addView(content, LinearLayout.LayoutParams(-1, -2))

        val currentRow = ui.row().apply {
            minimumHeight = ui.dp(50)
            setPadding(0, ui.dp(12), 0, ui.dp(12))
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            addView(ui.text(
                resolveString(context, "tune_current_value", "Current value"),
                15.5f,
                color = HorizonChromeColors.INK,
            ), LinearLayout.LayoutParams(0, -2, 1f))
            val currentValText = if (row.currentSnapshot()?.current == null) {
                resolveString(context, "tune_waiting_for_data", "Waiting for data")
            } else {
                row.currentSummaryText()
            }
            addView(ui.text(
                currentValText,
                16f,
                true,
                HorizonChromeColors.PEACH,
            ).apply { tag = "settings.detail.current-value" })
        }
        content.addView(currentRow, LinearLayout.LayoutParams(-1, -2))

        val requested = row.currentSnapshot()?.requested?.takeIf {
            val st = row.currentSnapshot()?.status
            st == MobileSettingStatusDto.WAITING_FOR_CONFIRMATION || st == MobileSettingStatusDto.SENT_WITHOUT_CONFIRMATION
        }
        if (requested != null) {
            content.addView(ui.row().apply {
                minimumHeight = ui.dp(46)
                setPadding(0, ui.dp(10), 0, ui.dp(10))
                foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                addView(ui.text(ui.label("settings.value.requested"), 14.5f, color = HorizonChromeColors.MUTED_INK), LinearLayout.LayoutParams(0, -2, 1f))
                addView(ui.text(row.formatValue(requested), 15.5f, true, HorizonChromeColors.PEACH))
            }, LinearLayout.LayoutParams(-1, -2))
        }
        content.addView(ui.space(16))

        val canEdit = row.isInteractableNow() && descriptor.access == MobileSettingAccessDto.WRITABLE
        val editable = descriptor.access == MobileSettingAccessDto.WRITABLE &&
            descriptor.control !is MobileSettingControlDto.ReadOnly
        val errorView = ui.text("", 14f, color = ui.red).apply {
            tag = "settings.detail.error"
            visibility = View.GONE
        }
        val applyButton = if (editable) {
            HorizonScreenChrome.buildPrimaryButton(
                context,
                context.getString(R.string.apply),
                "settings.detail.apply",
            ) {
                val attempt = renderedToken
                if (attempt == null || !row.isInteractableNow()) {
                    errorView.text = context.getString(R.string.settings_stale_attempt)
                    errorView.visibility = View.VISIBLE
                    return@buildPrimaryButton
                }
                val draft = row.currentDraft()
                    ?: row.currentSnapshot()?.current?.takeIf { !row.hasInvalidNumericInput() }
                if (row.hasInvalidNumericInput() || draft == null) {
                    errorView.text = context.getString(R.string.invalid_number)
                    errorView.visibility = View.VISIBLE
                    return@buildPrimaryButton
                }
                if (!row.submitFromDetail(attempt, draft)) {
                    val message = row.currentFailure()
                    if (message != null) {
                        errorView.text = message
                        errorView.visibility = View.VISIBLE
                    }
                    return@buildPrimaryButton
                }
                route = editRoute.returnRoute
                showCurrentRouteAndRestoreScroll()
            }
        } else {
            null
        }
        val discardButton = if (editable) {
            HorizonScreenChrome.buildSecondaryButton(
                context,
                context.getString(R.string.tune_discard),
                "settings.detail.discard",
            ) {
                row.discardDraftFromDetail()
                renderSubpage()
            }
        } else {
            null
        }
        fun syncDetailActions() {
            val canEditNow = row.isInteractableNow() && descriptor.access == MobileSettingAccessDto.WRITABLE
            val hasUnsentDraft = row.hasUnsentDraft()
            applyButton?.isEnabled = canEditNow
            applyButton?.alpha = if (canEditNow) 1f else 0.5f
            discardButton?.isEnabled = hasUnsentDraft
            discardButton?.alpha = if (hasUnsentDraft) 1f else 0.5f
            errorView.visibility = View.GONE
        }

        when (val shape = descriptor.control) {
            is MobileSettingControlDto.ReadOnly -> {
                content.addView(ui.row().apply {
                    minimumHeight = ui.dp(50)
                    setPadding(0, ui.dp(12), 0, ui.dp(12))
                    foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                    addView(ui.text("Access", 15.5f, color = HorizonChromeColors.INK), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    addView(ui.text(context.getString(R.string.read_only), 15.5f, true, HorizonChromeColors.PEACH))
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                content.addView(ui.space(12))
                content.addView(
                    HorizonScreenChrome.buildInfoBox(context, "This field is read only for this configuration."),
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
            }
            is MobileSettingControlDto.Number -> {
                val unitSuffix = unitSuffix(shape.unit).trim()
                val newLabel = if (unitSuffix.isEmpty()) {
                    resolveString(context, "tune_new_value", "New value")
                } else {
                    resolveString(context, "tune_new_value_unit", "New value (%1\$s)").let { pattern ->
                        if (pattern.contains("%1\$s")) String.format(pattern, unitSuffix) else "New value ($unitSuffix)"
                    }
                }
                content.addView(ui.text(newLabel, 14f, true, HorizonChromeColors.MUTED_INK))
                content.addView(ui.space(6))
                val editBox = EditText(context).apply {
                    tag = "settings.detail.editor"
                    textSize = 18f
                    setTextColor(HorizonChromeColors.INK)
                    setHintTextColor(HorizonChromeColors.MUTED_INK)
                    background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
                    setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
                    inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
                    setSingleLine(true)
                    isEnabled = canEdit
                    val activeNum = (row.currentDraft() as? MobileSettingValueDto.Number)
                        ?: (row.currentSnapshot()?.current as? MobileSettingValueDto.Number)
                    setText(activeNum?.let { formatFixed(it.value, shape.precision.toInt()) }.orEmpty())
                    addTextChangedListener(object : TextWatcher {
                        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                            val parsed = parseFixed(s?.toString().orEmpty(), shape.precision.toInt())
                            if (parsed != null && parsed in shape.minimum..shape.maximum) {
                                row.setDraftFromDetail(MobileSettingValueDto.Number(parsed), invalid = false)
                            } else {
                                row.setDraftFromDetail(null, invalid = true)
                            }
                            syncDetailActions()
                        }
                        override fun afterTextChanged(s: Editable?) = Unit
                    })
                }
                content.addView(editBox, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { minimumHeight = ui.dp(48) })
                content.addView(ui.space(6))
                content.addView(ui.text(
                    "${formatQuantity(shape.minimum, shape)} – ${formatQuantity(shape.maximum, shape)}",
                    13f,
                    color = HorizonChromeColors.MUTED_INK,
                ))
            }
            is MobileSettingControlDto.Choices -> {
                val writableChoices = shape.choices.filter { it.writable }
                val list = ui.column().apply { setBackgroundColor(HorizonChromeColors.CANVAS) }
                val selectedChoiceId = ((row.currentDraft() ?: row.currentSnapshot()?.current) as? MobileSettingValueDto.Choice)?.id
                writableChoices.forEach { choice ->
                    val picked = choice.id == selectedChoiceId
                    val item = ui.row().apply {
                        tag = "settings.detail.choice.${choice.id}"
                        minimumHeight = ui.dp(52)
                        setPadding(0, ui.dp(12), 0, ui.dp(12))
                        background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, 0f, 0x22FFF5E8)
                        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
                        isClickable = canEdit
                        isEnabled = canEdit
                        isSelected = picked
                        addView(
                            ui.text(choiceLabel(choice), 16f, picked, if (picked) HorizonChromeColors.PEACH else HorizonChromeColors.INK),
                            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                        )
                        if (picked) addView(ui.icon(CutoutSymbol.CHECK, HorizonChromeColors.PEACH, 18))
                        setOnClickListener {
                            row.setDraftFromDetail(MobileSettingValueDto.Choice(choice.id), invalid = false)
                            renderSubpage()
                        }
                    }
                    list.addView(item)
                }
                content.addView(list, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            is MobileSettingControlDto.Boolean -> {
                val activeVal = ((row.currentDraft() ?: row.currentSnapshot()?.current) as? MobileSettingValueDto.Boolean)?.value
                val buttons = ui.row()
                listOf(false to "settings.choice.off", true to "controls.on").forEachIndexed { index, (value, key) ->
                    val selected = activeVal == value
                    val btn = horizonButton(ui.label(key), primary = selected, minHeightDp = 48) {
                        row.setDraftFromDetail(MobileSettingValueDto.Boolean(value), invalid = false)
                        renderSubpage()
                    }.apply {
                        tag = "settings.detail.boolean.$value"
                        isEnabled = canEdit
                        isSelected = selected
                    }
                    buttons.addView(
                        btn,
                        LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { if (index == 0) marginEnd = ui.dp(8) },
                    )
                }
                content.addView(buttons, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
        }

        val notes = listOfNotNull(
            descriptor.helpKey?.let(ui::label),
            descriptor.valueSemanticsKey?.let(ui::label),
            effectLabel(descriptor.applyEffect),
        ).filter(String::isNotBlank)
        if (notes.isNotEmpty()) {
            content.addView(ui.space(12))
            content.addView(
                HorizonScreenChrome.buildInfoBox(context, notes.joinToString("\n\n")),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }

        content.addView(errorView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        content.addView(ui.space(16))

        if (applyButton != null && discardButton != null) {
            syncDetailActions()
            content.addView(applyButton, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            content.addView(ui.space(8))
            content.addView(discardButton, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        } else {
            content.addView(
                HorizonScreenChrome.buildSecondaryButton(context, context.getString(R.string.cancel), "settings.detail.cancel") {
                    route = editRoute.returnRoute
                    showCurrentRouteAndRestoreScroll()
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
    }

    private fun horizonButton(title: String, primary: Boolean, minHeightDp: Int = 44, onClick: () -> Unit): Button =
        Button(context).apply {
            text = title
            textSize = 15f
            isAllCaps = false
            includeFontPadding = false
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setTextColor(if (primary) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
            minHeight = ui.dp(minHeightDp)
            minimumHeight = ui.dp(minHeightDp)
            minWidth = 0
            minimumWidth = 0
            setPadding(ui.dp(14), ui.dp(8), ui.dp(14), ui.dp(8))
            elevation = 0f
            stateListAnimator = null
            background = HorizonScreenChrome.clickableBackground(
                context,
                if (primary) HorizonChromeColors.PEACH else HorizonChromeColors.SECONDARY_BUTTON_FILL,
                12f,
            )
            setOnClickListener { onClick() }
        }

    private fun horizonNavRow(
        title: String,
        subtitleView: TextView?,
        symbol: CutoutSymbol,
        tagValue: String,
        onClick: () -> Unit,
    ): LinearLayout = ui.row().apply {
        tag = tagValue
        minimumHeight = ui.dp(56)
        setPadding(0, ui.dp(12), 0, ui.dp(12))
        background = RippleDrawable(ColorStateList.valueOf(0x22FFF5E8), HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f), null)
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        addView(ui.icon(symbol, HorizonChromeColors.PEACH, 22))
        val textCol = ui.column().apply {
            setPadding(ui.dp(12), 0, ui.dp(8), 0)
            addView(ui.text(title, 16f, true, HorizonChromeColors.INK))
            if (subtitleView != null) {
                addView(ui.space(2))
                addView(subtitleView)
            }
        }
        addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16))
        isClickable = true
        isFocusable = true
        fun syncContentDescription() {
            val sub = subtitleView?.text?.toString()?.trim().orEmpty()
            contentDescription = if (sub.isNotEmpty()) "$title, $sub" else title
        }
        syncContentDescription()
        subtitleView?.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
            override fun afterTextChanged(s: Editable?) = syncContentDescription()
        })
        setOnClickListener { onClick() }
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
                syncContentDescription()
                info.contentDescription = contentDescription
            }
        }
    }

    private inner class ActionRow(val descriptor: MobileDeviceActionDescriptorDto) {
        val root = ui.column().apply {
            tag = "settings.action.${descriptor.id.name.lowercase()}"
            setPadding(0, ui.dp(12), 0, ui.dp(12))
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        }
        private val button = horizonButton(ui.label(descriptor.labelKey), primary = false, minHeightDp = 48) { invoke() }
        private val help = ui.text(ui.label(descriptor.helpKey), 13.5f, color = HorizonChromeColors.MUTED_INK).apply {
            setPadding(0, ui.dp(6), 0, 0)
        }
        private val feedback = ui.text("", 13.5f, color = HorizonChromeColors.MUTED_INK).apply {
            setPadding(0, ui.dp(4), 0, 0)
        }
        private var state: MobileDeviceActionSnapshotDto? = null
        private var token: MobileConnectionAttemptTokenDto? = null
        private var interactable = false
        private var submissionFailed = false

        init {
            button.tag = "settings.action.button.${descriptor.id.name.lowercase()}"
            root.addView(button, LayoutParams(-1, -2))
            root.addView(help, LayoutParams(-1, -2))
            root.addView(feedback, LayoutParams(-1, -2))
        }

        fun render(
            nextState: MobileDeviceActionSnapshotDto?,
            attempt: MobileConnectionAttemptTokenDto?,
            canInteract: Boolean,
        ) {
            state = nextState
            token = attempt
            interactable = canInteract && attempt?.generation == renderedGeneration
            button.text = actionTitle(descriptor, nextState)
            val label = ui.label(descriptor.labelKey)
            button.contentDescription = if (label == button.text) label else String.format(
                Locale.getDefault(), ui.label("controls.action.accessibility")
                    .replace("%1$@", "%1\$s").replace("%2$@", "%2\$s").replace("%@", "%s"),
                label, button.text,
            )
            button.isEnabled = interactable && actionAvailable(descriptor, nextState)
            val message = if (submissionFailed) ui.label("settings.state.failed") else nextState?.refusal?.let(::actionRefusal)
                ?: nextState?.let { actionStatus(it.status) }
            feedback.text = message.orEmpty()
            feedback.setTextColor(
                if (submissionFailed || nextState?.refusal != null ||
                    nextState?.status == MobileDeviceActionStatusDto.REFUSED ||
                    nextState?.status == MobileDeviceActionStatusDto.FAILED
                ) ui.red else ui.muted,
            )
            feedback.visibility = if (message.isNullOrEmpty()) View.GONE else View.VISIBLE
        }

        private fun invoke() {
            val attempt = token ?: return
            if (!interactable || renderedToken != attempt || !actionAvailable(descriptor, state)) return
            submissionFailed = false
            val send = {
                if (renderedToken == attempt && token == attempt && interactable && actionAvailable(descriptor, state)) {
                    submitAction(attempt, descriptor.id) {
                        post {
                            if (renderedToken != attempt || token != attempt) return@post
                            submissionFailed = true
                            render(state, token, interactable)
                        }
                    }
                }
            }
            if (descriptor.role == MobileDeviceActionRoleDto.DESTRUCTIVE) {
                val dialog = android.app.AlertDialog.Builder(context)
                    .setTitle(ui.label(descriptor.labelKey))
                    .setMessage(ui.label(descriptor.helpKey))
                    .setNegativeButton(android.R.string.cancel, null)
                    .setPositiveButton(ui.label(descriptor.labelKey)) { _, _ -> send() }
                    .show()
                HorizonScreenChrome.styleDialog(context, dialog, positiveColor = HorizonTokens.CORAL)
            } else send()
        }
    }

    private fun actionAvailable(descriptor: MobileDeviceActionDescriptorDto, state: MobileDeviceActionSnapshotDto?): Boolean =
        descriptor.access == MobileDeviceActionAccessDto.AVAILABLE && state?.nextStep is MobileDeviceActionNextStepDto.Available

    private fun actionTitle(descriptor: MobileDeviceActionDescriptorDto, state: MobileDeviceActionSnapshotDto?): String =
        when (val step = state?.nextStep) {
            is MobileDeviceActionNextStepDto.Available -> when (step.step) {
                MobileDeviceActionStepDto.PREPARE_GYRO_CALIBRATION -> "controls.prepare"
                MobileDeviceActionStepDto.START_GYRO_CALIBRATION -> "controls.start"
                MobileDeviceActionStepDto.INVOKE -> descriptor.labelKey
            }
            MobileDeviceActionNextStepDto.Busy -> "controls.waiting"
            MobileDeviceActionNextStepDto.RestartRequired -> "controls.restart"
            null -> descriptor.labelKey
        }.let(ui::label)

    private fun actionStatus(status: MobileDeviceActionStatusDto): String? = when (status) {
        MobileDeviceActionStatusDto.IDLE, MobileDeviceActionStatusDto.SENT_WITHOUT_CONFIRMATION -> null
        MobileDeviceActionStatusDto.WAITING_FOR_PROGRESS -> ui.label("controls.waiting")
        MobileDeviceActionStatusDto.READY_FOR_NEXT_STEP -> ui.label("controls.ready")
        MobileDeviceActionStatusDto.REFUSED -> ui.label("settings.state.refused")
        MobileDeviceActionStatusDto.FAILED -> ui.label("settings.state.failed")
    }

    private fun actionRefusal(reason: MobileControlRefusalReasonDto): String = when (reason) {
        MobileControlRefusalReasonDto.MISSING_ARM -> "controls.refusal.stationary"
        MobileControlRefusalReasonDto.EXPIRED_ARM -> "controls.refusal.expired"
        MobileControlRefusalReasonDto.BUSY -> "controls.refusal.busy"
        MobileControlRefusalReasonDto.WRONG_MODEL -> "controls.refusal.model"
        MobileControlRefusalReasonDto.UNSUPPORTED_COMMAND -> "controls.refusal.unsupported"
        MobileControlRefusalReasonDto.CURRENT_LIMIT_EXCEEDED -> "controls.refusal.limit"
        MobileControlRefusalReasonDto.WRONG_SAFETY_CLASS -> "controls.refusal.state"
    }.let(ui::label)

    private fun groupKey(group: MobileSettingGroupDto) = when (group) {
        MobileSettingGroupDto.INTERFACE -> "controls.group.interface"
        MobileSettingGroupDto.HAPTICS -> "controls.group.haptics"
        MobileSettingGroupDto.LIMITS -> "controls.group.limits"
        MobileSettingGroupDto.RIDING -> "controls.group.riding"
        MobileSettingGroupDto.MODES -> "controls.group.modes"
        MobileSettingGroupDto.HARDWARE -> "controls.group.hardware"
        MobileSettingGroupDto.REMOTE -> "controls.group.remote"
        MobileSettingGroupDto.BATTERY -> "controls.group.battery"
        MobileSettingGroupDto.LIGHTING -> "controls.group.lighting"
        MobileSettingGroupDto.DIAGNOSTICS -> "controls.group.diagnostics"
    }

    private inner class SettingRow(val descriptor: MobileSettingDescriptorDto) {
        val root = ui.column().apply {
            tag = descriptor.id
            setPadding(0, ui.dp(12), 0, ui.dp(12))
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        }
        private val title = ui.text(ui.label(descriptor.labelKey), 16f, true, HorizonChromeColors.INK)
        private val summary = ui.text(
            "",
            if (descriptor.control is MobileSettingControlDto.ReadOnly) 15f else 13.5f,
            bold = descriptor.control is MobileSettingControlDto.ReadOnly,
            color = if (descriptor.control is MobileSettingControlDto.ReadOnly) HorizonChromeColors.PEACH else HorizonChromeColors.MUTED_INK,
        )
        private val controls = ui.column()
        private val help = descriptor.helpKey?.let { ui.text(ui.label(it), 14f, color = ui.muted) }
        private val semantics = descriptor.valueSemanticsKey?.let { ui.text(ui.label(it), 14f, color = ui.muted) }
        private val effect = effectLabel(descriptor.applyEffect)?.let { ui.text(it, 14f, color = ui.muted) }
        private val feedback = ui.text("", 14f, color = ui.muted)
        private var state: MobileSettingSnapshotDto? = null
        private val boundAttempt = renderedToken
        private var interactable = false
        private var draft: MobileSettingValueDto? = null
        private var submitted: MobileSettingValueDto? = null
        private var pendingLocalSubmission = false
        private var priorRequestId: ULong? = null
        private var failure: String? = null
        private var numericEdit: EditText? = null
        private var numericSlider: SeekBar? = null
        private var choiceButton: TextView? = null
        private val booleanButtons = mutableListOf<Button>()
        private var applyButton: Button? = null
        private var editButton: Button? = null
        private var decrementButton: TextView? = null
        private var incrementButton: TextView? = null
        private var choicePopup: PopupMenu? = null
        private var invalidNumericInput = false
        private var suppressNumericWatcher = false
        private val control = descriptor.control

        init {
            val titleRow = ui.row()
            titleRow.addView(title, LinearLayout.LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            when (control) {
                is MobileSettingControlDto.Boolean -> {
                    booleanButton(false, titleRow)
                    booleanButton(true, titleRow)
                }
                is MobileSettingControlDto.Choices -> {
                    choiceButton = createChoiceButton().also {
                        titleRow.addView(it, LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
                    }
                }
                is MobileSettingControlDto.Number -> {
                    summary.gravity = Gravity.CENTER_VERTICAL or Gravity.END
                    titleRow.addView(summary, LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, ui.dp(40)))
                    numericEdit = createNumberEditor(control).also {
                        titleRow.addView(it, LinearLayout.LayoutParams(ui.dp(92), ui.dp(40)))
                    }
                }
                MobileSettingControlDto.ReadOnly -> titleRow.addView(summary)
            }
            root.addView(titleRow)
            root.addView(controls)
            listOf(help, semantics, effect, feedback).filterNotNull().forEach {
                root.addView(it)
                it.setPadding(0, ui.dp(5), 0, 0)
            }
            buildControls()
        }

        fun currentSnapshot(): MobileSettingSnapshotDto? = state
        fun currentDraft(): MobileSettingValueDto? = draft
        fun currentFailure(): String? = failure
        fun hasInvalidNumericInput(): Boolean = invalidNumericInput
        fun hasUnsentDraft(): Boolean = invalidNumericInput || (draft != null && draft != state?.current)
        fun isInteractableNow(): Boolean = interactable
        fun formatValue(value: MobileSettingValueDto?): String = valueText(value)
        fun currentSummaryText(): String = valueText(state?.current)

        fun setDraftFromDetail(value: MobileSettingValueDto?, invalid: Boolean) {
            invalidNumericInput = invalid
            if (value != null) {
                edit(value)
            } else {
                draft = null
                submitted = null
                pendingLocalSubmission = false
                failure = null
                updateSummary()
                updateFeedback()
            }
        }

        fun discardDraftFromDetail() {
            draft = null
            submitted = null
            pendingLocalSubmission = false
            failure = null
            invalidNumericInput = false
            (state?.current as? MobileSettingValueDto.Number)?.let { current ->
                (control as? MobileSettingControlDto.Number)?.let { shape ->
                    setNumericText(formatFixed(current.value, shape.precision.toInt()), force = true)
                }
            } ?: setNumericText("", force = true)
            updateSummary()
            updateFeedback()
        }

        fun submitFromDetail(attempt: MobileConnectionAttemptTokenDto?, value: MobileSettingValueDto): Boolean {
            if (attempt == null || attempt != boundAttempt || attempt != renderedToken || !interactable) {
                failure = context.getString(R.string.settings_stale_attempt)
                updateFeedback()
                return false
            }
            invalidNumericInput = false
            draft = value
            return send(value)
        }

        fun render(next: MobileSettingSnapshotDto?, attempt: MobileConnectionAttemptTokenDto?, enabled: Boolean) {
            if (next?.current != null && draft == next.current) {
                draft = null
                submitted = null
            }
            state = next
            if (pendingLocalSubmission && next?.requestId != null && next.requestId != priorRequestId) {
                pendingLocalSubmission = false
            }
            interactable = enabled && attempt == boundAttempt && descriptor.access == MobileSettingAccessDto.WRITABLE
            if (descriptor.access != MobileSettingAccessDto.WRITABLE) {
                draft = null
                submitted = null
                invalidNumericInput = false
            }
            numericEdit?.let { editor ->
                editor.isEnabled = interactable
                editor.isFocusable = interactable
                editor.isFocusableInTouchMode = interactable
                if (!interactable) editor.clearFocus()
            }
            setChildrenEnabled(controls, interactable)
            booleanButtons.forEach { it.isEnabled = interactable }
            choiceButton?.isEnabled = interactable &&
                (control as? MobileSettingControlDto.Choices)?.choices?.any { it.writable } == true
            controls.alpha = if (interactable || descriptor.access == MobileSettingAccessDto.READ_ONLY) 1f else .55f
            updateSummary()
            updateFeedback()
        }

        fun dismissTransientUi() {
            choicePopup?.dismiss()
            choicePopup = null
        }

        private fun buildControls() {
            if (descriptor.access == MobileSettingAccessDto.READ_ONLY) return
            when (val shape = control) {
                is MobileSettingControlDto.Boolean -> Unit
                is MobileSettingControlDto.Choices -> {
                    val buttons = ui.row().apply {
                        gravity = Gravity.END
                        setPadding(0, ui.dp(8), 0, 0)
                    }
                    val edit = horizonButton(context.getString(R.string.tune_edit_value), primary = false, minHeightDp = 42) {
                        openSettingEdit(descriptor.id)
                    }.apply {
                        tag = "settings.open-detail.${descriptor.id}"
                    }
                    editButton = edit
                    buttons.addView(edit, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
                    val apply = horizonButton(ui.label("controls.apply"), primary = true, minHeightDp = 42) {
                        draft?.let { send(it) }
                    }.apply {
                        tag = "settings.apply.${descriptor.id}"
                        contentDescription = formatLabel("controls.apply.accessibility", ui.label(descriptor.labelKey))
                    }
                    applyButton = apply
                    buttons.addView(apply)
                    controls.addView(buttons)
                }
                is MobileSettingControlDto.Number -> buildNumber(shape)
                is MobileSettingControlDto.ReadOnly -> Unit
            }
        }

        private fun createChoiceButton() = TextView(context).apply {
            textSize = 15.5f
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setTextColor(HorizonChromeColors.PEACH)
            gravity = Gravity.CENTER_VERTICAL or Gravity.END
            setPadding(ui.dp(8), 0, 0, 0)
            minHeight = ui.dp(44)
            isClickable = true
            isFocusable = true
            setOnClickListener { showChoices(this) }
            contentDescription = ui.label(descriptor.labelKey)
            tag = "settings.picker.${descriptor.id}"
        }

        private fun showChoices(anchor: View) {
            val options = (control as? MobileSettingControlDto.Choices)?.choices.orEmpty().filter { it.writable }
            if (options.isEmpty()) return
            val popup = PopupMenu(context, anchor)
            options.forEachIndexed { index, choice -> popup.menu.add(0, index, index, choiceLabel(choice)) }
            popup.setOnMenuItemClickListener { item ->
                val choice = options.getOrNull(item.itemId) ?: return@setOnMenuItemClickListener false
                edit(MobileSettingValueDto.Choice(choice.id))
                true
            }
            choicePopup?.dismiss()
            choicePopup = popup
            popup.setOnDismissListener { if (choicePopup === popup) choicePopup = null }
            popup.show()
        }

        private fun booleanButton(value: Boolean, into: LinearLayout) {
            val button = horizonButton(ui.label(if (value) "controls.on" else "settings.choice.off"), primary = false, minHeightDp = 48) {
                send(MobileSettingValueDto.Boolean(value))
            }.apply {
                tag = value
                contentDescription = formatLabel(
                    "controls.boolean.action", ui.label(descriptor.labelKey),
                    ui.label(if (value) "controls.on" else "settings.choice.off"),
                )
                minimumHeight = ui.dp(48)
                minHeight = ui.dp(48)
                setPadding(ui.dp(14), 0, ui.dp(14), 0)
                background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.SECONDARY_BUTTON_FILL, 12f)
            }
            button.layoutParams = LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, ui.dp(48)).apply {
                marginStart = ui.dp(4)
            }
            booleanButtons += button
            into.addView(button)
        }

        private fun stepperSegment(symbol: String) = ui.text(symbol, 20f, true, HorizonChromeColors.INK).apply {
            gravity = Gravity.CENTER
            minWidth = ui.dp(44)
            minimumHeight = ui.dp(42)
            isClickable = true
            isFocusable = true
            setOnClickListener { }
            accessibilityDelegate = object : View.AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.className = Button::class.java.name
                    info.isClickable = true
                }
            }
        }

        private fun createNumberEditor(shape: MobileSettingControlDto.Number) = EditText(context).apply {
            textSize = 16f
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setTextColor(HorizonChromeColors.PEACH)
            setHintTextColor(HorizonChromeColors.MUTED_INK)
            hint = "—"
            setSelectAllOnFocus(false)
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 10f, 1f)
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
            minimumWidth = ui.dp(64)
            minHeight = ui.dp(40)
            setPadding(ui.dp(8), 0, ui.dp(8), 0)
            tag = "settings.editor.${descriptor.id}"
            contentDescription = "${ui.label(descriptor.labelKey)}: —"
            inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
            setSingleLine(true)
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    if (suppressNumericWatcher) return
                    val parsed = parseFixed(s?.toString().orEmpty(), shape.precision.toInt())
                    val nextDraft = parsed?.takeIf { it in shape.minimum..shape.maximum }?.let { MobileSettingValueDto.Number(it) }
                    if (nextDraft != draft) {
                        draft = nextDraft
                        submitted = null
                        pendingLocalSubmission = false
                        failure = null
                    }
                    invalidNumericInput = parsed == null || parsed !in shape.minimum..shape.maximum
                    updateSummary()
                    updateFeedback()
                }
                override fun afterTextChanged(s: Editable?) = Unit
            })
        }

        private fun buildNumber(shape: MobileSettingControlDto.Number) {
            val line = ui.row().apply { setPadding(0, ui.dp(6), 0, 0) }
            val slider = SeekBar(context).apply {
                tag = "settings.slider.${descriptor.id}"
                contentDescription = ui.label(descriptor.labelKey)
                progressTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
                progressBackgroundTintList = ColorStateList.valueOf(HorizonTokens.TRACK)
                thumbTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
                max = sliderMaximum(shape)
                setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                    override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                        if (!fromUser) return
                        val value = sliderValue(shape, progress)
                        draft = MobileSettingValueDto.Number(value)
                        submitted = null
                        pendingLocalSubmission = false
                        failure = null
                        invalidNumericInput = false
                        setNumericText(formatFixed(value, shape.precision.toInt()), force = true)
                        updateSummary()
                        updateFeedback()
                    }
                    override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
                    override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
                })
            }
            numericSlider = slider
            line.addView(slider, LinearLayout.LayoutParams(0, ui.dp(46), 1f))

            val stepper = ui.row().apply {
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.SECONDARY_BUTTON_FILL, radiusDp = 12f)
                setPadding(ui.dp(2), 0, ui.dp(2), 0)
                minimumHeight = ui.dp(42)
            }
            val decrement = stepperSegment("−").apply {
                contentDescription = context.getString(R.string.setting_decrease, ui.label(descriptor.labelKey), "")
                setOnClickListener { step(shape, false) }
            }
            decrementButton = decrement
            val increment = stepperSegment("+").apply {
                contentDescription = context.getString(R.string.setting_increase, ui.label(descriptor.labelKey), "")
                setOnClickListener { step(shape, true) }
            }
            incrementButton = increment
            stepper.addView(decrement, LinearLayout.LayoutParams(ui.dp(42), ui.dp(42)))
            stepper.addView(HorizonScreenChrome.buildDivider(context).apply {
                layoutParams = LinearLayout.LayoutParams(ui.dp(1), ui.dp(24))
            })
            stepper.addView(increment, LinearLayout.LayoutParams(ui.dp(42), ui.dp(42)))
            line.addView(stepper, LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, ui.dp(42)).apply { marginStart = ui.dp(8) })
            controls.addView(line)

            val buttons = ui.row().apply {
                gravity = Gravity.END
                setPadding(0, ui.dp(8), 0, 0)
            }
            if (shape.canDisable) {
                buttons.addView(horizonButton(ui.label("settings.choice.off"), primary = false, minHeightDp = 42) {
                    edit(MobileSettingValueDto.Disabled)
                }.apply {
                    contentDescription = formatLabel("controls.disable.accessibility", ui.label(descriptor.labelKey))
                }, LayoutParams(-2, -2).apply { marginEnd = ui.dp(8) })
            }
            val edit = horizonButton(context.getString(R.string.tune_edit_value), primary = false, minHeightDp = 42) {
                openSettingEdit(descriptor.id)
            }.apply {
                tag = "settings.open-detail.${descriptor.id}"
            }
            editButton = edit
            buttons.addView(edit, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
            val apply = horizonButton(ui.label("controls.apply"), primary = true, minHeightDp = 42) {
                draft?.let { send(it) }
            }.apply {
                tag = "settings.apply.${descriptor.id}"
                contentDescription = formatLabel("controls.apply.accessibility", ui.label(descriptor.labelKey))
            }
            applyButton = apply
            buttons.addView(apply)
            controls.addView(buttons)
        }

        private fun sliderMaximum(shape: MobileSettingControlDto.Number): Int {
            return mobileSettingSliderMaximum(
                shape.minimum,
                shape.maximum,
                shape.editorStep.coerceAtLeast(1).toUInt(),
            ).toInt()
        }

        private fun sliderProgress(shape: MobileSettingControlDto.Number, value: Int): Int {
            return mobileSettingSliderProgress(
                shape.minimum,
                shape.maximum,
                shape.editorStep.coerceAtLeast(1).toUInt(),
                value,
            ).toInt()
        }

        private fun sliderValue(shape: MobileSettingControlDto.Number, progress: Int): Int {
            val sliderMaximum = sliderMaximum(shape)
            return mobileSettingSliderValue(
                shape.minimum,
                shape.maximum,
                shape.editorStep.coerceAtLeast(1).toUInt(),
                progress.coerceIn(0, sliderMaximum).toUShort(),
            )
        }

        private fun step(shape: MobileSettingControlDto.Number, increasing: Boolean) {
            val precision = shape.precision.toInt()
            val source = draft ?: state?.current
            if (source is MobileSettingValueDto.Disabled) {
                edit(MobileSettingValueDto.Number(shape.minimum))
                setNumericText(formatFixed(shape.minimum, precision), force = true)
                return
            }
            val current = when (source) {
                is MobileSettingValueDto.Number -> source
                MobileSettingValueDto.Disabled,
                is MobileSettingValueDto.Boolean,
                is MobileSettingValueDto.Choice,
                null,
                -> return
            }
            val next = mobileSettingStepNumber(
                shape.minimum,
                shape.maximum,
                shape.step.coerceAtLeast(1).toUInt(),
                shape.editorStep.coerceAtLeast(1).toUInt(),
                current.value,
                increasing,
            )
            edit(MobileSettingValueDto.Number(next))
            setNumericText(formatFixed(next, precision), force = true)
        }

        private fun edit(value: MobileSettingValueDto) {
            draft = value
            submitted = null
            pendingLocalSubmission = false
            failure = null
            invalidNumericInput = false
            when (value) {
                is MobileSettingValueDto.Number -> (control as? MobileSettingControlDto.Number)?.let {
                    setNumericText(formatFixed(value.value, it.precision.toInt()), force = true)
                }
                is MobileSettingValueDto.Disabled -> setNumericText("", force = true)
                is MobileSettingValueDto.Boolean,
                is MobileSettingValueDto.Choice,
                -> Unit
            }
            updateSummary()
            updateFeedback()
        }

        private fun send(value: MobileSettingValueDto): Boolean {
            val original = boundAttempt
            if (original == null || !interactable || original != renderedToken || original != stateAttempt()) {
                failure = context.getString(R.string.settings_stale_attempt)
                updateFeedback()
                return false
            }
            if (pendingLocalSubmission && submitted == value) return false
            if (invalidNumericInput) {
                failure = context.getString(R.string.invalid_number)
                updateFeedback()
                return false
            }
            var accepted = false
            try {
                var refused = false
                val requestIdBeforeSubmit = state?.requestId
                submit(original, descriptor.id, value) {
                    if (renderedToken != original) return@submit
                    refused = true
                    submitted = null
                    pendingLocalSubmission = false
                    failure = context.getString(R.string.setting_refused)
                    updateSummary()
                    updateFeedback()
                }
                if (!refused) {
                    val alreadyObserved = state?.requestId != null && state?.requestId != requestIdBeforeSubmit
                    submitted = if (alreadyObserved && state?.current == value) null else value
                    pendingLocalSubmission = !alreadyObserved
                    priorRequestId = requestIdBeforeSubmit
                    failure = null
                    accepted = true
                }
            } catch (_: Exception) {
                submitted = null
                pendingLocalSubmission = false
                failure = context.getString(R.string.setting_refused)
            }
            updateSummary()
            updateFeedback()
            return accepted
        }

        fun saveUiState(): Bundle? {
            val hasLocalState = draft != null || numericEdit?.text?.isNotEmpty() == true
            if (!hasLocalState) return null
            return Bundle().apply {
                draft?.let { putValue("draft", it) }
                numericEdit?.let { editor ->
                    putString("editor.text", editor.text.toString())
                    putInt("editor.start", editor.selectionStart.coerceAtLeast(0))
                    putInt("editor.end", editor.selectionEnd.coerceAtLeast(0))
                    putBoolean("editor.focused", editor.hasFocus())
                }
            }
        }

        fun restoreUiState(saved: Bundle?) {
            if (saved == null) return
            if (descriptor.access != MobileSettingAccessDto.WRITABLE) {
                draft = null
                submitted = null
                pendingLocalSubmission = false
                invalidNumericInput = false
                updateSummary()
                updateFeedback()
                return
            }
            draft = saved.getValue("draft")
            submitted = draft?.takeIf {
                it == state?.requested && state?.requestId != null &&
                    (state?.status == MobileSettingStatusDto.WAITING_FOR_CONFIRMATION ||
                        state?.status == MobileSettingStatusDto.SENT_WITHOUT_CONFIRMATION) &&
                    state?.transport != MobileSettingTransportStatusDto.REJECTED
            }
            pendingLocalSubmission = false
            failure = null
            numericEdit?.let { editor ->
                val text = saved.getString("editor.text") ?: return@let
                setNumericText(text, force = true)
                val parsed = parseFixed(text, (control as? MobileSettingControlDto.Number)?.precision?.toInt() ?: 0)
                val shape = control as? MobileSettingControlDto.Number
                invalidNumericInput = parsed == null || shape == null || parsed !in shape.minimum..shape.maximum
                editor.setSelection(
                    saved.getInt("editor.start").coerceIn(0, editor.length()),
                    saved.getInt("editor.end").coerceIn(0, editor.length()),
                )
                if (saved.getBoolean("editor.focused")) editor.requestFocus()
            }
            updateSummary()
            updateFeedback()
        }

        private fun Bundle.putValue(key: String, value: MobileSettingValueDto) {
            val item = Bundle()
            when (value) {
                is MobileSettingValueDto.Boolean -> { item.putString("kind", "boolean"); item.putBoolean("value", value.value) }
                is MobileSettingValueDto.Number -> { item.putString("kind", "number"); item.putInt("value", value.value) }
                is MobileSettingValueDto.Choice -> { item.putString("kind", "choice"); item.putInt("value", value.id.toInt()) }
                is MobileSettingValueDto.Disabled -> item.putString("kind", "disabled")
            }
            putBundle(key, item)
        }

        private fun Bundle.getValue(key: String): MobileSettingValueDto? = getBundle(key)?.let { item ->
            when (item.getString("kind")) {
                "boolean" -> MobileSettingValueDto.Boolean(item.getBoolean("value"))
                "number" -> MobileSettingValueDto.Number(item.getInt("value"))
                "choice" -> MobileSettingValueDto.Choice(item.getInt("value").toUShort())
                "disabled" -> MobileSettingValueDto.Disabled
                else -> null
            }
        }

        private fun stateAttempt() = renderedToken?.takeIf { it == boundAttempt }

        private fun setNumericText(text: String, force: Boolean = false) {
            val edit = numericEdit ?: return
            if ((!force && edit.hasFocus()) || edit.text.toString() == text) return
            suppressNumericWatcher = true
            try {
                edit.setText(text)
                edit.setSelection(edit.text.length)
            } finally {
                suppressNumericWatcher = false
            }
        }

        private fun updateSummary() {
            val current = state?.current
            val chosen = draft ?: current
            val primary = when {
                chosen == null -> context.getString(R.string.setting_unknown)
                draft != null && draft != current -> "${ui.label(if (draft == submitted && state?.requested == draft) "settings.value.requested" else "settings.value.draft")}: ${valueText(draft)}"
                else -> "${ui.label(sourceKey(state?.currentSource))}: ${valueText(chosen)}"
            }
            val requested = state?.requested?.takeIf {
                it != current && state?.status != MobileSettingStatusDto.IDLE && state?.status != MobileSettingStatusDto.CONFIRMED
            }
            summary.text = if (requested == null) primary else "$primary\n${ui.label("settings.value.requested")}: ${valueText(requested)}"
            if (control is MobileSettingControlDto.Number) {
                val numberValue = (draft as? MobileSettingValueDto.Number) ?: (current as? MobileSettingValueDto.Number)
                val labels = mutableListOf<String>()
                if (draft != null && draft != current) {
                    labels += ui.label(if (draft == submitted && state?.requested == draft) "settings.value.requested" else "settings.value.draft")
                } else {
                    labels += ui.label(sourceKey(state?.currentSource))
                }
                val pendingReq = state?.requested?.takeIf {
                    it != current && it != draft && state?.status != MobileSettingStatusDto.IDLE &&
                        state?.status != MobileSettingStatusDto.CONFIRMED
                }
                if (pendingReq != null) labels += ui.label("settings.value.requested")
                summary.text = labels.joinToString(" / ")
                val editText = numberValue?.let { formatFixed(it.value, control.precision.toInt()) }.orEmpty()
                if (!invalidNumericInput && numericEdit?.hasFocus() != true && numericEdit?.text?.toString() != editText) {
                    setNumericText(editText)
                }
                numericEdit?.contentDescription = "${ui.label(descriptor.labelKey)}: ${valueText(numberValue)}"
                numericSlider?.let { seek ->
                    val active = draft ?: current
                    val raw = (active as? MobileSettingValueDto.Number)?.value
                    val progress = raw?.let { sliderProgress(control, it) } ?: 0
                    if (seek.progress != progress) seek.progress = progress
                    val hasBase = draft != null || current != null
                    seek.isEnabled = interactable && hasBase && control.minimum < control.maximum && control.editorStep > 0
                    seek.contentDescription = "${ui.label(descriptor.labelKey)}: ${valueText(active)}"
                }
                decrementButton?.contentDescription = context.getString(
                    R.string.setting_decrease, ui.label(descriptor.labelKey), valueText(draft ?: current),
                )
                incrementButton?.contentDescription = context.getString(
                    R.string.setting_increase, ui.label(descriptor.labelKey), valueText(draft ?: current),
                )
                applyButton?.contentDescription = "${formatLabel("controls.apply.accessibility", ui.label(descriptor.labelKey))}: ${valueText(draft)}"
            }
            if (control is MobileSettingControlDto.Choices) {
                val displayed = draft ?: current
                choiceButton?.text = "${valueText(displayed)}  ⌃⌄"
                choiceButton?.contentDescription = "${ui.label(descriptor.labelKey)}: ${valueText(displayed)}"
                applyButton?.contentDescription = "${formatLabel("controls.apply.accessibility", ui.label(descriptor.labelKey))}: ${valueText(draft)}"
                summary.text = if (displayed == null) "" else ui.label(
                    if (draft != null && draft != current) "settings.value.draft" else sourceKey(state?.currentSource),
                )
            }
            val selected = when {
                failure != null || state?.transport == MobileSettingTransportStatusDto.REJECTED -> current
                state?.status == MobileSettingStatusDto.WAITING_FOR_CONFIRMATION || state?.status == MobileSettingStatusDto.SENT_WITHOUT_CONFIRMATION -> state?.requested
                else -> current
            }
            booleanButtons.forEach { child ->
                val value = child.tag as? Boolean ?: return@forEach
                val isSelected = (selected as? MobileSettingValueDto.Boolean)?.value == value
                child.alpha = 1f
                child.isSelected = isSelected
                child.background = HorizonScreenChrome.clickableBackground(
                    context,
                    if (isSelected) HorizonChromeColors.PEACH else HorizonChromeColors.SECONDARY_BUTTON_FILL,
                    12f,
                )
                child.setTextColor(if (isSelected) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
                val selectionState = when {
                    !isSelected -> null
                    state?.requested == selected &&
                        (state?.status == MobileSettingStatusDto.WAITING_FOR_CONFIRMATION ||
                            state?.status == MobileSettingStatusDto.SENT_WITHOUT_CONFIRMATION) ->
                        ui.label("controls.accessibility.requested")
                    state?.current == selected -> when (state?.currentSource) {
                        MobileSettingValueSourceDto.LIVE_READBACK -> ui.label("controls.accessibility.reported")
                        MobileSettingValueSourceDto.CAPTURE_REPLAY -> ui.label("settings.value.replay")
                        MobileSettingValueSourceDto.USER_REQUEST -> ui.label("controls.accessibility.requested")
                        MobileSettingValueSourceDto.UNKNOWN, null -> null
                    }
                    else -> null
                }
                val option = ui.label(if (value) "controls.on" else "settings.choice.off")
                child.contentDescription = formatLabel(
                    "controls.boolean.action", ui.label(descriptor.labelKey), option,
                ) + selectionState?.let { ", $it" }.orEmpty()
            }
            val changed = draft != null && draft != current
            val hasNumericBase = draft != null || current != null
            decrementButton?.isEnabled = interactable && hasNumericBase
            incrementButton?.isEnabled = interactable && hasNumericBase
            val retryable = state?.status == MobileSettingStatusDto.FAILED ||
                state?.status == MobileSettingStatusDto.REFUSED || state?.status == MobileSettingStatusDto.TIMED_OUT ||
                state?.transport == MobileSettingTransportStatusDto.REJECTED
            applyButton?.visibility = if (changed) View.VISIBLE else View.GONE
            applyButton?.isEnabled = interactable && changed && !pendingLocalSubmission && (draft != submitted || retryable)
            editButton?.isEnabled = interactable
        }

        private fun updateFeedback() {
            val status = state?.status
            val transport = state?.transport
            val text = when {
                failure != null -> failure
                invalidNumericInput -> context.getString(R.string.invalid_number)
                draft != null && draft != state?.requested -> null
                status == MobileSettingStatusDto.CONFIRMED -> null
                status == MobileSettingStatusDto.REFUSED -> ui.label("settings.state.refused")
                transport == MobileSettingTransportStatusDto.REJECTED -> ui.label("settings.transport.rejected")
                transport == MobileSettingTransportStatusDto.CANCELLED -> ui.label("settings.transport.cancelled")
                status == MobileSettingStatusDto.FAILED -> ui.label("settings.state.failed")
                transport == MobileSettingTransportStatusDto.ACCEPTED -> ui.label("settings.transport.accepted")
                transport == MobileSettingTransportStatusDto.QUEUED -> ui.label("settings.transport.queued")
                status == MobileSettingStatusDto.WAITING_FOR_CONFIRMATION -> ui.label("settings.state.pending")
                else -> null
            }
            feedback.text = text.orEmpty()
            feedback.setTextColor(
                if (status == MobileSettingStatusDto.REFUSED || status == MobileSettingStatusDto.FAILED ||
                    transport == MobileSettingTransportStatusDto.REJECTED || transport == MobileSettingTransportStatusDto.CANCELLED ||
                    failure != null
                ) ui.red else ui.muted,
            )
            feedback.visibility = if (text.isNullOrEmpty()) View.GONE else View.VISIBLE
        }

        private fun valueText(value: MobileSettingValueDto?): String = when (value) {
            null -> "—"
            is MobileSettingValueDto.Boolean -> ui.label(if (value.value) "controls.on" else "settings.choice.off")
            is MobileSettingValueDto.Disabled -> ui.label("settings.choice.off")
            is MobileSettingValueDto.Choice -> (control as? MobileSettingControlDto.Choices)?.choices?.firstOrNull { it.id == value.id }?.let(::choiceLabel) ?: "—"
            is MobileSettingValueDto.Number -> (control as? MobileSettingControlDto.Number)?.let { formatQuantity(value.value, it) } ?: value.value.toString()
        }
    }

    private fun choiceLabel(choice: MobileSettingChoiceDto) = ui.label(choice.labelKey)

    private fun sourceKey(source: MobileSettingValueSourceDto?) = when (source) {
        MobileSettingValueSourceDto.LIVE_READBACK -> "settings.value.wheel"
        MobileSettingValueSourceDto.CAPTURE_REPLAY -> "settings.value.replay"
        MobileSettingValueSourceDto.USER_REQUEST -> "settings.value.requested"
        MobileSettingValueSourceDto.UNKNOWN, null -> "settings.value.wheel"
    }

    private fun effectLabel(effect: MobileSettingApplyEffectDto) = when (effect) {
        MobileSettingApplyEffectDto.IMMEDIATE -> ui.label("settings.effect.immediate")
        MobileSettingApplyEffectDto.RESTART_REQUIRED -> ui.label("settings.effect.restart_required")
        MobileSettingApplyEffectDto.UNSPECIFIED -> null
    }

    private fun formatQuantity(raw: Int, descriptor: MobileSettingControlDto.Number): String {
        val number = formatFixed(raw, descriptor.precision.toInt())
        return number + unitSuffix(descriptor.unit)
    }

    private fun unitSuffix(unit: MobileSettingUnitDto): String = when (unit) {
        MobileSettingUnitDto.PWM_DUTY_PERCENT, MobileSettingUnitDto.PERCENT -> "%"
        MobileSettingUnitDto.KILOMETRES_PER_HOUR -> " km/h"
        MobileSettingUnitDto.DEGREES -> "°"
        MobileSettingUnitDto.SECONDS -> " s"
        MobileSettingUnitDto.MINUTES -> " min"
        MobileSettingUnitDto.VOLTS -> " V"
        MobileSettingUnitDto.AMPERES -> " A"
        MobileSettingUnitDto.HERTZ -> " Hz"
        MobileSettingUnitDto.DEGREES_PER_SECOND -> "°/s"
        MobileSettingUnitDto.CELSIUS -> "°C"
        MobileSettingUnitDto.WATTS -> " W"
        MobileSettingUnitDto.MILLISECONDS -> " ms"
        MobileSettingUnitDto.REVOLUTIONS_PER_MINUTE -> " rpm"
        MobileSettingUnitDto.MILLIMETRES -> " mm"
        MobileSettingUnitDto.AMP_HOURS -> " Ah"
        MobileSettingUnitDto.LEVEL,
        MobileSettingUnitDto.SCALAR,
        MobileSettingUnitDto.RAW,
        -> ""
    }

    private fun formatLabel(key: String, vararg values: String): String {
        var text = ui.label(key)
        values.forEach { text = text.replaceFirst("%@", it) }
        return text
    }

    private fun formatFixed(raw: Int, precision: Int): String =
        mobileSettingFormatFixed(raw, precision.coerceIn(0, 255).toUByte())

    private fun parseFixed(text: String, precision: Int): Int? =
        mobileSettingParseFixed(text, precision.coerceIn(0, 255).toUByte())

    private fun setChildrenEnabled(view: View, enabled: Boolean) {
        view.isEnabled = enabled
        if (view is LinearLayout) {
            for (index in 0 until view.childCount) setChildrenEnabled(view.getChildAt(index), enabled)
        }
    }

    @Suppress("DiscouragedApi") // Resolves Wave 2 string keys until added to strings.xml.
    private fun resolveString(context: Context, name: String, fallback: String): String {
        val id = context.resources.getIdentifier(name, "string", context.packageName)
        return if (id != 0) context.getString(id) else fallback
    }
}
