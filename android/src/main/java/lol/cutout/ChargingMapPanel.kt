package lol.cutout

import android.app.AlertDialog
import android.app.Dialog
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.location.Geocoder
import android.location.Location
import android.os.Bundle
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ScrollView
import android.widget.TextView
import org.maplibre.android.geometry.LatLng
import uniffi.cutout_mobile_ffi.MobileChargingBlockReasonDto
import uniffi.cutout_mobile_ffi.MobileChargingConnectorDto
import uniffi.cutout_mobile_ffi.MobileChargingCostDto
import uniffi.cutout_mobile_ffi.MobileChargingException
import uniffi.cutout_mobile_ffi.MobileChargingInputDto
import uniffi.cutout_mobile_ffi.MobileChargingPendingActionDto
import uniffi.cutout_mobile_ffi.MobileChargingPriceDto
import uniffi.cutout_mobile_ffi.MobileChargingResolutionDto
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileChargingStatusDto
import uniffi.cutout_mobile_ffi.MobileChargingSupplyDto
import uniffi.cutout_mobile_ffi.MobileChargingSyncConflictDto
import uniffi.cutout_mobile_ffi.MobileChargingSyncCredentialState
import uniffi.cutout_mobile_ffi.MobileChargingSyncOutcome
import uniffi.cutout_mobile_ffi.MobileChargingSyncResult
import uniffi.cutout_mobile_ffi.MobileChargingTermsDto
import uniffi.cutout_mobile_ffi.MobileChargingVenueDto
import uniffi.cutout_mobile_ffi.MobileChargingVoteDto
import uniffi.cutout_mobile_ffi.MobileGeoBoundsDto
import uniffi.cutout_mobile_ffi.MobileMapCoordinateDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.mobileChargingConnectorChoices
import java.text.DateFormat
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.math.roundToLong

/** Charging directory UI. All spot facts and mutations come from the Rust-backed local database. */
class ChargingMapPanel(
    context: Context,
    private val client: AndroidChargingClient,
    private val mapView: RideMapSurface,
    private val onRequestLocation: () -> Unit,
    private val onJumpToLiveMap: () -> Unit = {},
    private val onOpenLocationSettings: () -> Unit = {},
    private val onEnsureLocation: ((explicitRetry: Boolean, onGranted: () -> Unit) -> Unit)? = null,
    private val isLocationPermanentlyDenied: () -> Boolean = { false },
    private val onOpenLocationSourceSettings: () -> Unit = onOpenLocationSettings,
) : ScrollView(context) {
    private enum class Mode { MAP, LIST, DETAILS, EDITOR, REVIEW }
    private data class ListSignature(
        val spotsKey: List<String>,
        val selectedId: String?,
        val reviewCount: Int,
        val hasMore: Boolean,
        val limitReached: Boolean,
        val originBucket: String?,
        val useMetricUnits: Boolean,
    )
    private data class EditorSessionMeta(
        val spotId: String?,
        val blockedOperationId: String?,
        val coordinate: MobileMapCoordinateDto,
        val returnMode: Mode,
    )
    private class MaxHeightScrollView(context: Context, private val maxHeightPx: Int) : ScrollView(context) {
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val mode = MeasureSpec.getMode(heightMeasureSpec)
            val size = MeasureSpec.getSize(heightMeasureSpec)
            val bounded = if (mode == MeasureSpec.UNSPECIFIED) {
                MeasureSpec.makeMeasureSpec(maxHeightPx, MeasureSpec.AT_MOST)
            } else {
                MeasureSpec.makeMeasureSpec(minOf(size, maxHeightPx), MeasureSpec.AT_MOST)
            }
            super.onMeasure(widthMeasureSpec, bounded)
        }
    }

    private val ui = CutoutUi(context)
    private val apricotFill = HorizonChromeColors.PEACH
    private val apricotInk = HorizonTokens.CANVAS
    private val apricotBorder = HorizonChromeColors.PEACH
    private var centerWhenFixArrives = false
    private var locationDeniedThisSession = false
    private var locationPermanentlyDenied = false
    private var locationUnavailable = false
    private var locationServicesDisabled = false
    private val geocoderExecutor = java.util.concurrent.Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "charging-geocoder").apply { isDaemon = true }
    }
    private val locationClient = AndroidMapLocationClient(context, onFix = { fix ->
        if (active && !disposed) {
            locationDeniedThisSession = false
            locationPermanentlyDenied = false
            locationUnavailable = false
            locationServicesDisabled = false
            if (syncMessage == context.getString(R.string.charging_location_unavailable)) {
                syncMessage = null
            }
            mapView.showCurrentLocation(fix.latitudeDegrees, fix.longitudeDegrees)
            if (centerWhenFixArrives) {
                centerWhenFixArrives = false
                mapView.recenter()
            }
            updateAddButtonEnabled()
            render()
        }
    }, onUnavailable = { reason ->
        if (!active || disposed) return@AndroidMapLocationClient
        centerWhenFixArrives = false
        locationUnavailable = true
        locationServicesDisabled = hasLocationPermission() && (
            areLocationServicesDisabled() ||
                reason.contains("provider", ignoreCase = true) ||
                reason.contains("services", ignoreCase = true)
            )
        syncMessage = context.getString(R.string.charging_location_unavailable)
        render()
    })
    private val content = ui.column()
    private val controller = ChargingMapController(client)
    private val modeSelector = ChargingDisplayModeSelector(
        context,
        context.getString(R.string.charging_view_map),
        context.getString(R.string.charging_view_list),
    ) { mapSelected -> setMode(if (mapSelected) Mode.MAP else Mode.LIST) }
    private val filterButton = chargingToolbarIconButton(
        context, ui, ChargingToolbarGlyph.FILTER,
        context.getString(R.string.charging_filter), "charging_filter", ::showFilters,
    )
    private val addButton = chargingToolbarIconButton(
        context, ui, ChargingToolbarGlyph.PLUS,
        context.getString(R.string.charging_add), "charging_add", ::addSpot,
    )
    private val moreButton = chargingToolbarIconButton(
        context, ui, ChargingToolbarGlyph.MORE,
        context.getString(R.string.charging_more_actions), "charging_more_actions", ::showActionsMenu,
    )
    private val controls = ChargingToolbar(context, modeSelector, filterButton, addButton, moreButton)
    private var mode = Mode.MAP
    private var directoryMode = Mode.MAP
    private var active = false
    @Volatile private var disposed = false
    private var useMetricUnits: Boolean = false
    private var lastRecordingSnapshot: MobileRideMapCoreSnapshotDto? = null
    private var lastViewport: MobileGeoBoundsDto? = null
    private var editorReturnMode = Mode.MAP
    private var editor: ChargingSpotEditorPanel? = null
    private var editorMeta: EditorSessionMeta? = null
    private val cachedEditorDrafts = linkedMapOf<String, Bundle>()
    private var modalDialog: Dialog? = null
    private var secondaryDialog: AlertDialog? = null
    private var modalBodyContainer: FrameLayout? = null
    private var modalFeedback: TextView? = null
    private var modalMode: Mode? = null
    private var modalSpotID: String? = null
    private var modalSpotSnapshot: MobileChargingSpotDto? = null
    private var modalTitle: TextView? = null
    private var modalSubtitle: TextView? = null
    private var modalCostBadge: TextView? = null
    private var editorStatus: String? = null
    private var detailFeedback: String? = null
    private var detailFeedbackIsError = false
    private var syncRequestedOnActivation = false
    private var syncMessage: String? = null
    private var lastSelectedSpotId: String? = null
    private var pendingCenterSpotId: String? = null
    private var savedListScrollY = 0
    private var savedDrawerScrollY = 0
    private var pendingRestoreListScrollY: Int? = null
    private var pendingRestoreDrawerScrollY: Int? = null
    private var pendingFocusSpotId: String? = null
    private var lastDirectorySignature: ListSignature? = null
    private var lastDrawerSignature: ListSignature? = null
    private val directoryRowsById = mutableMapOf<String, View>()
    private val drawerRowsById = mutableMapOf<String, View>()
    private var connectorChoices: List<MobileChargingConnectorDto> = mobileChargingConnectorChoices(null)
    private val status = ui.text("", 14f, false, HorizonChromeColors.MUTED_INK)
    private val locationRecoveryMessage = ui.text(
        context.getString(R.string.charging_location_unavailable),
        14f,
        false,
        HorizonChromeColors.MUTED_INK,
    )
    private val locationRecoveryAction = HorizonScreenChrome.buildActionButton(
        context,
        context.getString(R.string.live_map_review_permissions),
        primary = true,
        tag = "charging_location_recovery_primary",
    ) {
        val permanentlyDenied = locationPermanentlyDenied || isLocationPermanentlyDenied()
        val permissionGranted = hasLocationPermission()
        when {
            permanentlyDenied -> onOpenLocationSettings()
            locationDeniedThisSession || !permissionGranted -> {
                onEnsureLocation?.invoke(true) { locationClient.refresh() } ?: onRequestLocation()
            }
            locationServicesDisabled || areLocationServicesDisabled() -> onOpenLocationSourceSettings()
            else -> {
                locationUnavailable = false
                locationServicesDisabled = false
                locationClient.refresh()
                render()
            }
        }
    }
    private val locationRecoveryCard = HorizonScreenChrome.buildCard(
        context,
        borderColor = HorizonChromeColors.DIVIDER,
        tag = "charging_location_recovery",
    ).apply {
        visibility = View.GONE
        addView(locationRecoveryMessage, LinearLayout.LayoutParams(-1, -2))
        addView(locationRecoveryAction, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
    }
    private val communityActions = ui.row().apply { visibility = View.GONE }
    private val emptyAction = ui.gloveButton(context.getString(R.string.charging_empty)) { addSpot() }.apply {
        tag = "charging_empty_add"
        visibility = View.GONE
    }
    private val statusSection = ui.column()
    private val bannerDot = View(context)
    private val bannerTitle = ui.text("", 14f, true)
    private val bannerMetrics = ui.text("", 13f, true, HorizonChromeColors.MUTED_INK).apply {
        fontFeatureSettings = "tnum"
    }
    private val bannerJumpLabel = ui.text(context.getString(R.string.charging_banner_live), 13f, true)
    private val bannerChevron = ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.INK, 14)
    private val recordingBanner = ui.row().apply {
        tag = "charging_recording_banner"
        visibility = View.GONE
        minimumHeight = ui.dp(52)
        setPadding(ui.dp(14), ui.dp(10), ui.dp(12), ui.dp(10))
        isClickable = true
        isFocusable = true
        setOnClickListener { onJumpToLiveMap() }
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(
                host: View,
                info: android.view.accessibility.AccessibilityNodeInfo,
            ) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = android.widget.Button::class.java.name
            }
        }
        descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
    }
    private val drawerAddButton = ui.gloveButton(
        context.getString(R.string.charging_add),
        fill = HorizonChromeColors.PEACH,
        textColor = HorizonTokens.CANVAS,
        borderColor = HorizonChromeColors.PEACH,
    ) { addSpot() }.apply {
        tag = "charging_drawer_add_spot"
    }
    private val drawerFilterButton = ui.gloveButton(
        context.getString(R.string.charging_filter),
        fill = HorizonChromeColors.ELEVATED_SURFACE,
        textColor = HorizonChromeColors.INK,
        borderColor = HorizonChromeColors.DIVIDER,
    ) { showFilters() }.apply {
        tag = "charging_drawer_filter"
    }
    private val drawerActions = ui.row()
    private val drawerHeaderRow = ui.row()
    private val drawerTitle = ui.text(context.getString(R.string.charging_spots_title), 18f, true).apply {
        isAccessibilityHeading = true
    }
    private val drawerSpotsList = ui.column().apply { tag = "charging_drawer_spots_list" }
    private val drawerListScroll = MaxHeightScrollView(context, ui.dp(200)).apply {
        tag = "charging_drawer_list_scroll"
        isFillViewport = false
        clipToPadding = false
        addView(drawerSpotsList, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    private val standaloneRecenterButton = ImageButton(context).apply {
        tag = "charging_recenter"
        contentDescription = context.getString(R.string.charging_location_center)
        minimumWidth = ui.dp(56)
        minimumHeight = ui.dp(56)
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
        background = ui.opaqueFloatingSurface(fill = HorizonChromeColors.ELEVATED_SURFACE, borderColor = HorizonChromeColors.DIVIDER, borderWidthDp = 1f)
        elevation = ui.dp(6).toFloat()
        setImageDrawable(CutoutIcon(CutoutSymbol.POSITION, HorizonChromeColors.INK))
        visibility = View.GONE
        setOnClickListener { centerOnUserLocation() }
    }
    private val bottomDrawer = OpaqueBottomDrawer(context, ui, "charging_bottom_drawer", maxHeightFraction = 0.55f)
    private var hostedMapOverlay = false
    private val page = ui.column()
    var onLayoutModeChanged: (() -> Unit)? = null
    val isMapMode: Boolean get() = directoryMode == Mode.MAP
    val mapBottomDrawer: View get() = bottomDrawer
    private var reportedMapMode: Boolean? = null

    init {
        isFillViewport = false
        clipToPadding = false
        setBackgroundColor(HorizonChromeColors.CANVAS)
        content.setPadding(ui.dp(18), ui.dp(8), ui.dp(18), ui.dp(8))
        addView(content, LayoutParams(-1, -2))
        recordingBanner.addView(bannerDot, LinearLayout.LayoutParams(ui.dp(10), ui.dp(10)).apply {
            marginEnd = ui.dp(10)
        })
        val bannerTextColumn = ui.column().apply {
            addView(bannerTitle)
            addView(bannerMetrics, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
        }
        recordingBanner.addView(bannerTextColumn, LinearLayout.LayoutParams(0, -2, 1f))
        val bannerJumpRow = ui.row().apply {
            addView(bannerJumpLabel)
            addView(bannerChevron, LinearLayout.LayoutParams(ui.dp(14), ui.dp(14)).apply { marginStart = ui.dp(4) })
        }
        recordingBanner.addView(bannerJumpRow, LinearLayout.LayoutParams(-2, -2).apply { marginStart = ui.dp(10) })
        for (index in 0 until recordingBanner.childCount) {
            recordingBanner.getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        content.addView(recordingBanner, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(8) })
        content.addView(controls)
        content.addView(page, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        statusSection.addView(locationRecoveryCard, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(8) })
        statusSection.addView(emptyAction, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(8) })
        statusSection.addView(status, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(6) })
        statusSection.addView(communityActions, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(8) })
        val stacked = resources.configuration.fontScale >= 1.3f || resources.configuration.screenWidthDp < 360
        drawerActions.orientation = if (stacked) LinearLayout.VERTICAL else LinearLayout.HORIZONTAL
        drawerActions.addView(drawerAddButton, (if (stacked) LinearLayout.LayoutParams(-1, -2) else LinearLayout.LayoutParams(0, -2, 1f)))
        drawerActions.addView(
            drawerFilterButton,
            (if (stacked) LinearLayout.LayoutParams(-1, -2) else LinearLayout.LayoutParams(0, -2, 1f)).apply {
                if (stacked) topMargin = ui.dp(12) else leftMargin = ui.dp(14)
            },
        )
        bottomDrawer.addView(drawerHeaderRow.apply {
            addView(drawerTitle, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(6) })
        bottomDrawer.addView(drawerListScroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(8) })
        bottomDrawer.addView(statusSection, LinearLayout.LayoutParams(-1, -2))
        bottomDrawer.addView(drawerActions, LinearLayout.LayoutParams(-1, -2))
        content.addView(standaloneRecenterButton, LinearLayout.LayoutParams(ui.dp(56), ui.dp(56)).apply {
            gravity = Gravity.END
            topMargin = ui.dp(10)
            bottomMargin = ui.dp(10)
        })
        content.addView(bottomDrawer, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(4) })
        controller.onChanged = ::render
        mapView.onViewportChanged = { bounds ->
            lastViewport = bounds
            updateAddButtonEnabled()
            if (active && directoryMode == Mode.MAP) controller.load(bounds)
        }
        mapView.onChargingSpotSelected = { id ->
            if (active && directoryMode == Mode.MAP) openSpotDetails(id)
        }
        controller.loadBlockedOperations()
        render()
    }

    fun setHostedMapOverlay(hosted: Boolean) {
        if (hostedMapOverlay == hosted) return
        hostedMapOverlay = hosted
        if (hosted && bottomDrawer.parent === content) {
            content.removeView(bottomDrawer)
        }
        render()
    }

    fun setUseMetricUnits(enabled: Boolean) {
        if (useMetricUnits == enabled) return
        useMetricUnits = enabled
        lastDrawerSignature = null
        lastDirectorySignature = null
        renderRecordingState(lastRecordingSnapshot)
        render()
    }

    /** Updates the top persistent active-recording banner from authoritative Rust ride state. */
    fun renderRecordingState(snapshot: MobileRideMapCoreSnapshotDto?) {
        lastRecordingSnapshot = snapshot
        val state = snapshot?.state
        if (snapshot == null || (state != MobileRideLifecycleStateDto.ACTIVE && state != MobileRideLifecycleStateDto.PAUSED)) {
            recordingBanner.visibility = View.GONE
            return
        }
        val paused = state == MobileRideLifecycleStateDto.PAUSED
        val statusText = context.getString(if (paused) R.string.live_map_paused else R.string.live_map_recording)
        val distanceText = formatDistanceMeters(snapshot.summary.distanceMeters)
        val elapsedText = when (val elapsed = snapshot.summary.elapsedTime) {
            is MobileRideElapsedTimeDto.Complete -> RideMetricFormatting.duration(elapsed.durationMilliseconds)
            is MobileRideElapsedTimeDto.Partial -> "≥ ${RideMetricFormatting.duration(elapsed.durationMilliseconds)}"
            MobileRideElapsedTimeDto.Unavailable -> context.getString(R.string.unavailable)
        }
        val metricsText = "$distanceText · $elapsedText"
        val accent = if (paused) HorizonChromeColors.PEACH else HorizonChromeColors.MINT
        val cardSurface = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, HorizonChromeColors.DIVIDER, 14f, 1f)
        recordingBanner.background = RippleDrawable(
            ColorStateList.valueOf(if (ui.dark) 0x33FFFFFF else 0x22000000),
            cardSurface,
            null,
        )
        bannerDot.background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(accent)
        }
        bannerTitle.text = statusText
        bannerTitle.setTextColor(HorizonChromeColors.INK)
        bannerMetrics.text = metricsText
        bannerMetrics.setTextColor(HorizonChromeColors.MUTED_INK)
        bannerJumpLabel.setTextColor(accent)
        bannerChevron.setImageDrawable(CutoutIcon(CutoutSymbol.CHEVRON, accent))
        recordingBanner.contentDescription = context.getString(R.string.charging_banner_accessibility, statusText, metricsText)
        recordingBanner.visibility = View.VISIBLE
    }

    fun updateLocation(sample: MobilePhoneLocationSampleDto?) {
        if (sample != null) locationClient.observe(sample)
    }

    fun dispose() {
        disposed = true
        geocoderExecutor.shutdownNow()
        modalDialog?.dismiss()
        modalDialog = null
        secondaryDialog?.dismiss()
        secondaryDialog = null
        releaseEditor()
        mapView.showChargingPopup(null)
        locationClient.close()
        controller.onChanged = null
        mapView.onViewportChanged = null
        mapView.onChargingSpotSelected = null
        controller.close()
    }

    fun activate() {
        active = true
        render()
        locationClient.refresh()
        if (directoryMode == Mode.MAP) {
            (lastViewport ?: controller.currentBounds())?.let { bounds ->
                lastViewport = bounds
                controller.load(bounds)
            }
        }
        if (!syncRequestedOnActivation) {
            syncRequestedOnActivation = true
            synchronize(explicitRetry = false)
        }
    }

    fun deactivate() {
        active = false
        centerWhenFixArrives = false
        locationClient.cancel()
        syncRequestedOnActivation = false
        mapView.showChargingPopup(null)
        mapView.showChargingSpots(emptyList(), null)
    }

    fun onLocationPermissionStateChanged(deniedThisSession: Boolean, permanentlyDenied: Boolean) {
        locationDeniedThisSession = deniedThisSession
        locationPermanentlyDenied = permanentlyDenied
        if (deniedThisSession || permanentlyDenied) {
            centerWhenFixArrives = false
        } else {
            locationUnavailable = false
            locationServicesDisabled = false
        }
        if (syncMessage == context.getString(R.string.charging_location_unavailable)) {
            syncMessage = null
        }
        render()
    }

    fun refreshLocation() { if (active) locationClient.refresh() }

    /** Centers on a fresh native fix, requesting the Activity's location permission when needed. */
    fun centerOnUserLocation() {
        val fix = locationClient.freshFix()
        if (fix != null) {
            mapView.showCurrentLocation(fix.latitudeDegrees, fix.longitudeDegrees)
            mapView.recenter()
        } else {
            onEnsureLocation?.invoke(true) {
                centerWhenFixArrives = true
                locationClient.refresh()
            } ?: run {
                centerWhenFixArrives = true
                locationClient.refresh()
                onRequestLocation()
            }
        }
    }

    fun handleBack(): Boolean = when (mode) {
        Mode.DETAILS -> { closeSheet(Mode.DETAILS); true }
        Mode.EDITOR -> { cancelActiveEditor(); true }
        Mode.REVIEW -> { closeSheet(Mode.REVIEW); true }
        else -> if (directoryMode == Mode.MAP && controller.state.selected != null) {
            controller.select(null)
            lastSelectedSpotId = null
            true
        } else false
    }

    fun saveUiState(): Bundle = Bundle().apply {
        putInt(STATE_VERSION_KEY, STATE_VERSION)
        putString(STATE_DIRECTORY_MODE, directoryMode.name)
        putString(STATE_MODE, mode.name)
        (lastSelectedSpotId ?: controller.state.selected?.id)?.let { putString(STATE_SELECTED_SPOT_ID, it) }
        putInt(STATE_LIST_SCROLL_Y, if (directoryMode == Mode.LIST && mode == Mode.LIST) scrollY else savedListScrollY)
        putInt(STATE_DRAWER_SCROLL_Y, if (directoryMode == Mode.MAP && mode == Mode.MAP) drawerListScroll.scrollY else savedDrawerScrollY)
        val draftsBundle = Bundle()
        cachedEditorDrafts.forEach { (key, draft) -> draftsBundle.putBundle(key, draft) }
        val activeEditor = editor
        val activeMeta = editorMeta
        if (activeEditor != null && activeMeta != null) {
            val activeKey = draftKey(activeMeta.spotId, activeMeta.blockedOperationId)
            val activeDraft = activeEditor.saveDraftState()
            draftsBundle.putBundle(activeKey, activeDraft)
            putString(STATE_EDITOR_RETURN_MODE, activeMeta.returnMode.name)
            activeMeta.spotId?.let { putString(STATE_EDITOR_SPOT_ID, it) }
            activeMeta.blockedOperationId?.let { putString(STATE_EDITOR_BLOCKED_ID, it) }
            putDouble(STATE_EDITOR_LAT, activeMeta.coordinate.latitudeDegrees)
            putDouble(STATE_EDITOR_LON, activeMeta.coordinate.longitudeDegrees)
        }
        putBundle(STATE_CACHED_DRAFTS, draftsBundle)
    }

    fun restoreUiState(saved: Bundle?) {
        if (saved == null || saved.getInt(STATE_VERSION_KEY, 0) != STATE_VERSION) return
        directoryMode = saved.getString(STATE_DIRECTORY_MODE)?.let { name ->
            Mode.entries.firstOrNull { it.name == name }
        }?.takeIf { it == Mode.MAP || it == Mode.LIST } ?: Mode.MAP
        val restoredMode = saved.getString(STATE_MODE)?.let { name ->
            Mode.entries.firstOrNull { it.name == name }
        } ?: directoryMode
        lastSelectedSpotId = saved.getString(STATE_SELECTED_SPOT_ID)
        savedListScrollY = saved.getInt(STATE_LIST_SCROLL_Y, 0).coerceAtLeast(0)
        savedDrawerScrollY = saved.getInt(STATE_DRAWER_SCROLL_Y, 0).coerceAtLeast(0)
        pendingRestoreListScrollY = savedListScrollY
        pendingRestoreDrawerScrollY = savedDrawerScrollY
        pendingFocusSpotId = lastSelectedSpotId

        cachedEditorDrafts.clear()
        saved.getBundle(STATE_CACHED_DRAFTS)?.let { drafts ->
            drafts.keySet().forEach { key ->
                drafts.getBundle(key)?.let { cachedEditorDrafts[key] = it }
            }
        }

        val activeSpotId = lastSelectedSpotId
        if (!activeSpotId.isNullOrBlank()) {
            controller.select(activeSpotId)
        }

        when (restoredMode) {
            Mode.DETAILS -> {
                mode = if (!activeSpotId.isNullOrBlank()) Mode.DETAILS else directoryMode
            }
            Mode.REVIEW -> {
                mode = Mode.REVIEW
                controller.loadBlockedOperations()
            }
            Mode.EDITOR -> {
                val returnMode = saved.getString(STATE_EDITOR_RETURN_MODE)?.let { name ->
                    Mode.entries.firstOrNull { it.name == name }
                } ?: directoryMode
                val editorSpotId = saved.getString(STATE_EDITOR_SPOT_ID)
                val editorBlockedId = saved.getString(STATE_EDITOR_BLOCKED_ID)
                val lat = saved.getDouble(STATE_EDITOR_LAT, Double.NaN)
                val lon = saved.getDouble(STATE_EDITOR_LON, Double.NaN)
                if (lat.isFinite() && lon.isFinite()) {
                    val coord = MobileMapCoordinateDto(lat, lon)
                    val matchingSpot = editorSpotId?.let { id ->
                        controller.state.spots.firstOrNull { it.id == id } ?: controller.state.selected?.takeIf { it.id == id }
                    }
                    if (editorBlockedId != null) {
                        val conflict = controller.state.blockedOperations.firstOrNull { it.operationId == editorBlockedId }
                        if (conflict != null) {
                            openBlockedEditor(conflict)
                        } else {
                            mode = Mode.REVIEW
                            controller.loadBlockedOperations()
                        }
                    } else {
                        openEditor(matchingSpot, coord, overrideReturnMode = returnMode)
                    }
                } else {
                    mode = directoryMode
                }
            }
            Mode.MAP, Mode.LIST -> mode = restoredMode
        }
        render()
    }

    private fun openSpotDetails(spotId: String) {
        findViewWithTag<View>("charging_spot_row_$spotId")?.isSelected = true
        if (directoryMode == Mode.LIST && mode == Mode.LIST) {
            savedListScrollY = scrollY
        } else if (directoryMode == Mode.MAP && mode == Mode.MAP) {
            savedDrawerScrollY = drawerListScroll.scrollY
        }
        lastSelectedSpotId = spotId
        pendingCenterSpotId = spotId
        detailFeedback = null
        detailFeedbackIsError = false
        controller.state.spots.firstOrNull { it.id == spotId }?.input?.coordinate?.let { coord ->
            mapView.centerOn(coord.latitudeDegrees, coord.longitudeDegrees)
            pendingCenterSpotId = null
        }
        controller.select(spotId)
        mode = Mode.DETAILS
        render()
    }

    private fun setMode(value: Mode) {
        if (mode == Mode.EDITOR) return
        mode = value
        directoryMode = value
        render()
        if (active && value == Mode.MAP) {
            (lastViewport ?: controller.currentBounds())?.let { bounds ->
                lastViewport = bounds
                controller.load(bounds)
            }
        }
    }

    private fun render() {
        if (disposed) return
        if ((mode == Mode.MAP || mode == Mode.LIST) && modalDialog != null) clearSheet()
        updateAddButtonEnabled()
        modeSelector.selectMap(directoryMode == Mode.MAP)
        val showMapContent = active && directoryMode == Mode.MAP
        val activeSelected = controller.state.selected
        val activeSelectedId = activeSelected?.id ?: lastSelectedSpotId
        if (pendingCenterSpotId != null && activeSelected != null && activeSelected.id == pendingCenterSpotId) {
            activeSelected.input?.coordinate?.let { coord ->
                mapView.centerOn(coord.latitudeDegrees, coord.longitudeDegrees)
                pendingCenterSpotId = null
            }
        }
        mapView.showChargingSpots(
            if (showMapContent) controller.state.spots else emptyList(),
            if (showMapContent) activeSelectedId else null,
        )
        mapView.showChargingPopup(null)
        val reviewCount = maxOf(client.status.pendingCount.toInt(), controller.state.blockedOperations.size)
        val permanentlyDenied = locationPermanentlyDenied || isLocationPermanentlyDenied()
        val permissionGranted = hasLocationPermission()
        val openSettingsForUnavailable = locationUnavailable && !locationDeniedThisSession && !permanentlyDenied && permissionGranted
        val showLocationRecovery = locationDeniedThisSession || permanentlyDenied ||
            (locationUnavailable && locationClient.freshFix() == null)
        locationRecoveryCard.visibility = if (showLocationRecovery) View.VISIBLE else View.GONE
        if (showLocationRecovery) {
            locationRecoveryAction.text = context.getString(
                if (permanentlyDenied || openSettingsForUnavailable) R.string.live_map_location_settings
                else R.string.live_map_review_permissions,
            )
        }
        status.text = listOfNotNull(
            controller.state.error,
            syncMessage.takeUnless { showLocationRecovery && it == context.getString(R.string.charging_location_unavailable) },
            controller.state.loading.takeIf { it }?.let { context.getString(R.string.charging_loading) },
        ).joinToString("\n")
        emptyAction.visibility = if (controller.state.spots.isEmpty() && !controller.state.loading &&
            controller.state.error == null) View.VISIBLE else View.GONE
        status.visibility = if (status.text.isNullOrBlank()) View.GONE else View.VISIBLE
        val syncNeedsAttention = client.status.credentialState == MobileChargingSyncCredentialState.REGISTRATION_STARTED ||
            client.status.pendingCount > 0u || client.status.result in setOf(
                MobileChargingSyncResult.AUTHENTICATION_REQUIRED,
                MobileChargingSyncResult.OFFLINE,
                MobileChargingSyncResult.CONFLICT,
                MobileChargingSyncResult.REJECTED,
                MobileChargingSyncResult.THROTTLED,
                MobileChargingSyncResult.STORAGE_UNAVAILABLE,
            )
        val reviewNeedsAttention = reviewCount > 0 || controller.state.error != null
        communityActions.removeAllViews()
        if (syncNeedsAttention || reviewNeedsAttention) {
            communityActions.visibility = View.VISIBLE
            if (syncNeedsAttention) communityActions.addView(
                ui.gloveButton(
                    context.getString(if (client.status.credentialState == MobileChargingSyncCredentialState.REGISTRATION_STARTED)
                        R.string.charging_retry_sync else R.string.charging_sync),
                    fill = HorizonChromeColors.ELEVATED_SURFACE,
                    textColor = HorizonChromeColors.INK,
                    borderColor = HorizonChromeColors.DIVIDER,
                ) {
                    synchronize(client.status.credentialState == MobileChargingSyncCredentialState.REGISTRATION_STARTED)
                }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            if (reviewNeedsAttention) communityActions.addView(
                ui.gloveButton(
                    context.getString(R.string.charging_review_changes),
                    fill = HorizonChromeColors.ELEVATED_SURFACE,
                    textColor = HorizonChromeColors.INK,
                    borderColor = HorizonChromeColors.DIVIDER,
                ) {
                    mode = Mode.REVIEW
                    controller.loadBlockedOperations()
                    render()
                }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    if (communityActions.childCount > 0) leftMargin = ui.dp(12)
                },
            )
        } else communityActions.visibility = View.GONE
        val hasStatusItems = locationRecoveryCard.visibility == View.VISIBLE ||
            emptyAction.visibility == View.VISIBLE ||
            status.visibility == View.VISIBLE ||
            communityActions.visibility == View.VISIBLE
        statusSection.visibility = if (hasStatusItems) View.VISIBLE else View.GONE
        val listLayout = directoryMode == Mode.LIST
        isFillViewport = listLayout
        content.setPadding(ui.dp(18), ui.dp(8), ui.dp(18), if (listLayout) ui.dp(16) else ui.dp(6))
        if (listLayout) {
            attachStatusSection(content, content.indexOfChild(page))
            standaloneRecenterButton.visibility = View.GONE
            bottomDrawer.visibility = View.GONE
            drawerListScroll.visibility = View.GONE
            lastDrawerSignature = null
            renderDirectory(reviewCount)
        } else {
            page.removeAllViews()
            lastDirectorySignature = null
            directoryRowsById.clear()
            attachStatusSection(bottomDrawer, bottomDrawer.indexOfChild(drawerActions).coerceAtLeast(1))
            if (!hostedMapOverlay && bottomDrawer.parent == null) {
                content.addView(bottomDrawer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) })
            }
            standaloneRecenterButton.visibility = if (hostedMapOverlay) View.GONE else View.VISIBLE
            bottomDrawer.visibility = View.VISIBLE
            renderDrawerSpots(reviewCount)
        }
        when (mode) {
            Mode.MAP -> Unit
            Mode.LIST -> Unit
            Mode.DETAILS -> {
                val spot = controller.state.selected
                when {
                    spot != null -> {
                        val distancePrefix = spotDistanceLabel(spot)
                        val originLabel = context.getString(if (spot.remoteId != null) R.string.charging_community_spot else R.string.charging_pending_spot)
                        val subtitleText = listOfNotNull(distancePrefix, originLabel).joinToString(" · ")
                        if (modalMode != Mode.DETAILS || modalSpotID != spot.id) {
                            showChargingSheet(
                                Mode.DETAILS,
                                spot.id,
                                spot.input?.name?.takeIf(String::isNotBlank) ?: context.getString(R.string.charging_unknown),
                                detailContent(spot),
                                spot.input?.cost,
                                subtitle = subtitleText,
                            )
                        } else {
                            updateDetailSheet(spot, subtitleText)
                        }
                    }
                    controller.state.loadingSelectionId != null -> Unit
                    else -> closeSheet(Mode.DETAILS)
                }
            }
            Mode.EDITOR -> editor?.let { panel ->
                if (modalMode != Mode.EDITOR) showChargingSheet(
                    Mode.EDITOR, null, context.getString(if (editorReturnMode == Mode.REVIEW)
                        R.string.charging_review_edit else R.string.charging_edit), panel,
                ) else updateEditorFeedback()
            } ?: closeSheet(Mode.EDITOR)
            Mode.REVIEW -> {
                val pendingCount = client.status.pendingCount.toInt()
                val reviewSubtitle = if (pendingCount > 0) {
                    resources.getQuantityString(R.plurals.charging_saved_edits_count, pendingCount, pendingCount)
                } else null
                if (modalMode != Mode.REVIEW) showChargingSheet(
                    Mode.REVIEW,
                    null,
                    context.getString(R.string.charging_sync_issues_title),
                    reviewContent(),
                    subtitle = reviewSubtitle,
                ) else {
                    modalSubtitle?.apply {
                        text = reviewSubtitle.orEmpty()
                        visibility = if (reviewSubtitle.isNullOrBlank()) View.GONE else View.VISIBLE
                    }
                    updateChargingSheetBody(reviewContent())
                }
            }
        }
        val mapMode = directoryMode == Mode.MAP
        if (reportedMapMode != mapMode) {
            reportedMapMode = mapMode
            onLayoutModeChanged?.invoke()
        }
    }

    private fun reviewContent(): ScrollView {
        val scroll = ScrollView(context)
        val body = ui.column()
        body.setPadding(0, ui.dp(4), 0, ui.dp(12))
        scroll.addView(body, FrameLayout.LayoutParams(-1, -2))
        renderBlockedOperations(body)
        return scroll
    }

    private fun showActionsMenu() {
        PopupMenu(context, moreButton).apply {
            menu.add(context.getString(R.string.charging_refresh)).setOnMenuItemClickListener {
                refreshDirectory(); true
            }
            menu.add(context.getString(if (client.status.credentialState == MobileChargingSyncCredentialState.REGISTRATION_STARTED)
                R.string.charging_retry_sync else R.string.charging_sync)).setOnMenuItemClickListener {
                synchronize(client.status.credentialState == MobileChargingSyncCredentialState.REGISTRATION_STARTED); true
            }
            val hasReview = reviewCountForUi() > 0 ||
                controller.state.loadingBlockedOperations || controller.state.error != null
            if (hasReview) menu.add(context.getString(R.string.charging_review_changes)).setOnMenuItemClickListener {
                mode = Mode.REVIEW
                controller.loadBlockedOperations()
                render()
                true
            }
            show()
        }
    }

    private fun showChargingSheet(
        sheetMode: Mode,
        spotID: String?,
        title: String,
        body: View,
        cost: MobileChargingCostDto? = null,
        subtitle: String? = null,
    ) {
        modalDialog?.setOnDismissListener(null)
        modalDialog?.dismiss()
        val dialog = Dialog(context)
        modalDialog = dialog
        modalMode = sheetMode
        modalSpotID = spotID
        modalSpotSnapshot = if (sheetMode == Mode.DETAILS) controller.state.selected else null
        val sheet = ui.column().apply {
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 28f)
            setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(20))
        }
        val header = ui.row()
        val titleStack = ui.column()
        val titleArea = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        modalTitle = ui.text(title, 22f, true)
        titleArea.addView(modalTitle, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        modalCostBadge = ui.text("", 12f, true).apply { visibility = View.GONE }
        titleArea.addView(modalCostBadge, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { leftMargin = ui.dp(8) })
        updateCostBadge(cost)
        titleStack.addView(titleArea, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        modalSubtitle = ui.text(subtitle.orEmpty(), 13f, false, HorizonChromeColors.MUTED_INK).apply {
            visibility = if (subtitle.isNullOrBlank()) View.GONE else View.VISIBLE
        }
        titleStack.addView(modalSubtitle, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) })
        header.addView(titleStack, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        header.addView(ui.action("×") {
            if (sheetMode == Mode.EDITOR) cancelActiveEditor() else closeSheet(sheetMode)
        }.apply {
            contentDescription = context.getString(R.string.charging_close)
            tag = "charging_sheet_close"
        }, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)))
        sheet.addView(header)
        val feedback = ui.text("", 14f, false, ui.red).apply { visibility = View.GONE }
        modalFeedback = feedback
        sheet.addView(feedback, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) })
        val bodyContainer = FrameLayout(context)
        modalBodyContainer = bodyContainer
        bodyContainer.addView(body, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        sheet.addView(bodyContainer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f).apply { topMargin = ui.dp(8) })
        dialog.setContentView(sheet)
        dialog.setOnDismissListener {
            if (modalDialog === dialog) {
                val dismissedSpotId = modalSpotID ?: controller.state.selected?.id ?: lastSelectedSpotId
                modalDialog = null
                modalBodyContainer = null
                modalFeedback = null
                modalMode = null
                modalSpotID = null
                modalSpotSnapshot = null
                modalTitle = null
                modalSubtitle = null
                modalCostBadge = null
                if (mode == sheetMode) {
                    if (sheetMode == Mode.EDITOR) {
                        persistCurrentEditorDraft()
                        releaseEditor()
                    }
                    if (sheetMode == Mode.DETAILS) {
                        lastSelectedSpotId = dismissedSpotId
                        pendingRestoreListScrollY = savedListScrollY
                        pendingRestoreDrawerScrollY = savedDrawerScrollY
                        pendingFocusSpotId = dismissedSpotId
                    }
                    mode = when (sheetMode) {
                        Mode.EDITOR -> editorReturnMode
                        else -> directoryMode
                    }
                    if (mode == Mode.MAP || mode == Mode.LIST) directoryMode = mode
                    render()
                }
            }
        }
        dialog.window?.apply {
            setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
            setGravity(Gravity.BOTTOM)
            setLayout(WindowManager.LayoutParams.MATCH_PARENT,
                (context.resources.displayMetrics.heightPixels * 0.86f).toInt())
            attributes = attributes.apply { dimAmount = 0.32f }
        }
        dialog.setCancelable(true)
        dialog.show()
        dialog.window?.setLayout(WindowManager.LayoutParams.MATCH_PARENT,
            (context.resources.displayMetrics.heightPixels * 0.86f).toInt())
    }

    private fun closeSheet(expected: Mode) {
        if (mode != expected) return
        val closedSpotId = modalSpotID ?: controller.state.selected?.id ?: lastSelectedSpotId
        mode = when (expected) {
            Mode.EDITOR -> editorReturnMode
            else -> directoryMode
        }
        if (mode == Mode.MAP || mode == Mode.LIST) directoryMode = mode
        if (expected == Mode.EDITOR) {
            persistCurrentEditorDraft()
            releaseEditor()
        }
        if (expected == Mode.DETAILS) {
            lastSelectedSpotId = closedSpotId
            pendingRestoreListScrollY = savedListScrollY
            pendingRestoreDrawerScrollY = savedDrawerScrollY
            pendingFocusSpotId = closedSpotId
        }
        val dialog = modalDialog
        modalDialog = null
        modalBodyContainer = null
        modalFeedback = null
        modalMode = null
        modalSpotID = null
        modalSpotSnapshot = null
        modalTitle = null
        modalSubtitle = null
        modalCostBadge = null
        dialog?.setOnDismissListener(null)
        dialog?.dismiss()
        render()
    }

    private fun clearSheet() {
        val dialog = modalDialog
        modalDialog = null
        modalBodyContainer = null
        modalFeedback = null
        modalMode = null
        modalSpotID = null
        modalSpotSnapshot = null
        modalTitle = null
        modalSubtitle = null
        modalCostBadge = null
        dialog?.setOnDismissListener(null)
        dialog?.dismiss()
    }

    private fun updateChargingSheetBody(body: View) {
        val container = modalBodyContainer ?: return
        container.removeAllViews()
        container.addView(body, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    }

    private fun updateDetailSheet(spot: MobileChargingSpotDto, subtitle: String? = null) {
        val computedSubtitle = subtitle ?: listOfNotNull(
            spotDistanceLabel(spot),
            context.getString(if (spot.remoteId != null) R.string.charging_community_spot else R.string.charging_pending_spot),
        ).joinToString(" · ")
        modalSubtitle?.apply {
            text = computedSubtitle
            visibility = if (computedSubtitle.isBlank()) View.GONE else View.VISIBLE
        }
        if (modalSpotSnapshot == spot && detailFeedback == null) return
        modalSpotSnapshot = spot
        modalTitle?.text = spot.input?.name?.takeIf(String::isNotBlank) ?: context.getString(R.string.charging_unknown)
        updateCostBadge(spot.input?.cost)
        updateChargingSheetBody(detailContent(spot))
    }

    private fun updateCostBadge(cost: MobileChargingCostDto?) {
        val badge = modalCostBadge ?: return
        if (cost == null) {
            badge.visibility = View.GONE
            return
        }
        val free = cost == MobileChargingCostDto.FREE
        badge.text = context.getString(if (free) R.string.charging_cost_free else R.string.charging_cost_paid)
        badge.setTextColor(if (free) HorizonChromeColors.MINT else HorizonChromeColors.PEACH)
        badge.background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 18f)
        badge.setPadding(ui.dp(9), ui.dp(5), ui.dp(9), ui.dp(5))
        badge.visibility = View.VISIBLE
    }

    private fun updateEditorFeedback() {
        modalFeedback?.let {
            it.text = editorStatus.orEmpty()
            it.visibility = if (editorStatus.isNullOrBlank()) View.GONE else View.VISIBLE
        }
    }

    private fun reviewCountForUi(): Int =
        maxOf(client.status.pendingCount.toInt(), controller.state.blockedOperations.size)

    private fun renderBlockedOperations(target: LinearLayout) {
        val pendingCount = client.status.pendingCount.toInt()
        if (pendingCount > 0) {
            target.addView(
                ui.text(context.getString(R.string.charging_sync_pending, pendingCount), 14f, true, HorizonTokens.PEACH),
                spaced(),
            )
        }
        target.addView(ui.text(context.getString(R.string.charging_review_explanation), 15f, false, HorizonChromeColors.MUTED_INK), spaced())
        if (controller.state.loadingBlockedOperations) {
            target.addView(ui.text(context.getString(R.string.charging_loading), 14f, false, HorizonChromeColors.MUTED_INK), spaced())
        }
        if (!controller.state.loadingBlockedOperations && controller.state.blockedOperations.isEmpty()) {
            if (pendingCount > 0) {
                target.addView(
                    ui.gloveButton(
                        title = context.getString(R.string.charging_sync),
                        fill = apricotFill,
                        textColor = apricotInk,
                        borderColor = apricotBorder,
                        minHeightDp = 56,
                    ) {
                        synchronize(client.status.credentialState == MobileChargingSyncCredentialState.REGISTRATION_STARTED)
                    }.apply { tag = "charging_review_sync_pending" },
                    spaced(12),
                )
            } else {
                target.addView(ui.text(context.getString(R.string.charging_no_review), 15f, false, HorizonChromeColors.MUTED_INK), spaced())
            }
        }
        controller.state.blockedOperations.forEach { conflict ->
            val card = ui.column().apply {
                tag = "charging_conflict_card_${conflict.operationId}"
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 16f)
                setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
            }
            val title = conflict.input?.name?.takeIf(String::isNotBlank)
                ?: conflict.remoteInput?.name?.takeIf(String::isNotBlank)
                ?: context.getString(R.string.charging_unknown)
            card.addView(ui.text(title, 18f, true, HorizonTokens.PEACH))
            val reason = if (conflict.reason == MobileChargingBlockReasonDto.CONFLICT)
                R.string.charging_review_conflict else R.string.charging_review_rejected
            val explanationCard = ui.column().apply {
                background = ui.rounded(12, HorizonChromeColors.CANVAS, outlined = true)
                setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
                addView(ui.text(context.getString(reason), 14f, false, HorizonChromeColors.INK))
                addView(ui.text(actionDescription(conflict.action), 13f, false, HorizonChromeColors.MUTED_INK), spaced(4))
            }
            card.addView(explanationCard, spaced(8))

            conflict.input?.let { localInput ->
                addConflictComparisonRow(card, context.getString(R.string.charging_your_edit), compactConflictSummary(localInput), highlight = true)
            }
            val communityText = conflict.remoteInput?.let(::compactConflictSummary)
                ?: conflict.remoteStatus?.let { context.getString(statusString(it)) }
            if (!communityText.isNullOrBlank()) {
                addConflictComparisonRow(card, context.getString(R.string.charging_community_label), communityText, highlight = false)
            }

            if ((conflict.action == MobileChargingPendingActionDto.Create || conflict.action is MobileChargingPendingActionDto.Edit) &&
                conflict.input != null
            ) {
                card.addView(
                    ui.gloveButton(
                        title = context.getString(R.string.charging_review_edit_button),
                        fill = apricotFill,
                        textColor = apricotInk,
                        borderColor = apricotBorder,
                        minHeightDp = 56,
                    ) { openBlockedEditor(conflict) }.apply { tag = "charging_review_edit_${conflict.operationId}" },
                    spaced(12),
                )
            }
            if (conflict.canRebase && (conflict.action == MobileChargingPendingActionDto.Create || conflict.action is MobileChargingPendingActionDto.Edit)) {
                card.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_review_keep), primary = false, minHeightDp = 48) {
                    resolveBlocked(conflict, MobileChargingResolutionDto.REBASE_KEEPING_LOCAL)
                }, spaced())
            }
            if (conflict.reason == MobileChargingBlockReasonDto.CONFLICT) {
                card.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_review_retry), primary = false, minHeightDp = 48) {
                    confirmResolve(conflict, MobileChargingResolutionDto.RETRY)
                }, spaced())
            }
            card.addView(HorizonScreenChrome.buildActionButton(
                context,
                context.getString(if (conflict.remoteStatus == null) R.string.charging_review_discard else R.string.charging_review_use_server),
                primary = false,
                minHeightDp = 48,
            ) { confirmResolve(conflict, MobileChargingResolutionDto.ACCEPT_SERVER) }, spaced())
            target.addView(card, spaced(10))
        }
    }

    private fun addConflictComparisonRow(parent: LinearLayout, label: String, value: String, highlight: Boolean) {
        val row = ui.row().apply {
            setPadding(0, ui.dp(8), 0, ui.dp(8))
        }
        row.addView(
            ui.text(label, 13f, false, HorizonChromeColors.MUTED_INK),
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        row.addView(
            ui.text(value, 14f, true, if (highlight) HorizonTokens.PEACH else HorizonChromeColors.INK).apply {
                gravity = Gravity.END
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.4f).apply { marginStart = ui.dp(10) },
        )
        parent.addView(row, spaced(4))
        parent.addView(ui.divider())
    }

    private fun compactConflictSummary(input: MobileChargingInputDto): String {
        val outlets = totalOutletCount(input)
        val outletLabel = outlets?.let {
            if (it == 1) context.getString(R.string.charging_outlet_one)
            else context.getString(R.string.charging_outlet_many, it)
        }
        val power = input.supplies.joinToString(" · ") { supplyText(it) }.takeIf(String::isNotBlank)
        val costLabel = context.getString(if (input.cost == MobileChargingCostDto.FREE) R.string.charging_cost_free else R.string.charging_cost_paid)
        return listOfNotNull(outletLabel ?: power, input.accessNote.takeIf(String::isNotBlank), costLabel)
            .distinct()
            .joinToString(" · ")
    }

    private fun actionDescription(action: MobileChargingPendingActionDto): String = when (action) {
        MobileChargingPendingActionDto.Create -> context.getString(R.string.charging_review_create_action)
        is MobileChargingPendingActionDto.Edit -> context.getString(R.string.charging_review_edit_action)
        MobileChargingPendingActionDto.Withdraw -> context.getString(R.string.charging_review_withdraw_action)
        MobileChargingPendingActionDto.Verify -> context.getString(R.string.charging_review_verify_action)
        is MobileChargingPendingActionDto.Vote -> context.getString(R.string.charging_review_vote_action)
    }

    private fun statusString(value: MobileChargingStatusDto) = when (value) {
        MobileChargingStatusDto.QUEUED -> R.string.charging_status_queued
        MobileChargingStatusDto.PUBLISHED -> R.string.charging_status_published
        MobileChargingStatusDto.HIDDEN -> R.string.charging_status_hidden
        MobileChargingStatusDto.WITHDRAWN -> R.string.charging_status_withdrawn
        MobileChargingStatusDto.REMOVED -> R.string.charging_status_removed
    }

    private fun openBlockedEditor(conflict: MobileChargingSyncConflictDto) {
        val input = conflict.input ?: return
        editorStatus = null
        editorReturnMode = Mode.REVIEW
        releaseEditor()
        val key = draftKey(null, conflict.operationId)
        lateinit var panel: ChargingSpotEditorPanel
        panel = ChargingSpotEditorPanel(context, null, input.coordinate,
            onCancel = { cancelActiveEditor() },
            onSave = { updated ->
                controller.replaceBlocked(conflict, updated) { result ->
                    if (disposed) return@replaceBlocked
                    result.fold(
                        onSuccess = {
                            cachedEditorDrafts.remove(key)
                            if (editor === panel) {
                                releaseEditor()
                                mode = Mode.REVIEW
                            }
                            render()
                        },
                        onFailure = {
                            if (editor === panel) {
                                editorStatus = it.message ?: context.getString(R.string.charging_validation)
                            }
                            render()
                        },
                    )
                }
            },
            initialInput = input,
        )
        cachedEditorDrafts[key]?.let { draft ->
            panel.restoreDraftState(draft)
            panel.setDraftRestoredNotice(true)
        }
        editor = panel
        editorMeta = EditorSessionMeta(null, conflict.operationId, input.coordinate, Mode.REVIEW)
        resolveEditorPower(panel)
        mode = Mode.EDITOR
        render()
    }

    private fun confirmResolve(conflict: MobileChargingSyncConflictDto, resolution: MobileChargingResolutionDto) {
        val label = if (resolution == MobileChargingResolutionDto.RETRY) R.string.charging_review_retry
            else if (conflict.remoteStatus == null) R.string.charging_review_discard else R.string.charging_review_use_server
        trackSecondaryDialog(
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context)
                    .setMessage(if (resolution == MobileChargingResolutionDto.RETRY) R.string.charging_review_retry_confirm
                        else R.string.charging_review_discard_confirm)
                    .setNegativeButton(R.string.charging_cancel, null)
                    .setPositiveButton(label) { _, _ -> resolveBlocked(conflict, resolution) },
            ),
        )
    }

    private fun resolveBlocked(conflict: MobileChargingSyncConflictDto, resolution: MobileChargingResolutionDto) {
        controller.resolveBlocked(conflict, resolution) { result ->
            result.onFailure { syncMessage = it.message ?: context.getString(R.string.charging_conflict) }
        }
    }

    private fun originBucketKey(): String? {
        val fix = locationClient.freshFix() ?: return null
        return "%.4f,%.4f".format(Locale.ROOT, fix.latitudeDegrees, fix.longitudeDegrees)
    }

    private fun buildListSignature(reviewCount: Int): ListSignature {
        val selectedId = controller.state.selected?.id ?: lastSelectedSpotId
        return ListSignature(
            spotsKey = controller.state.spots.map { "${it.id}:${it.localRevision}:${it.pendingOperations}:${it.vote?.name}" },
            selectedId = selectedId,
            reviewCount = reviewCount,
            hasMore = controller.state.cursor != null,
            limitReached = controller.state.limitReached,
            originBucket = originBucketKey(),
            useMetricUnits = useMetricUnits,
        )
    }

    private fun renderDrawerSpots(reviewCount: Int) {
        val hasRows = controller.state.spots.isNotEmpty() || reviewCount > 0
        drawerListScroll.visibility = if (hasRows) View.VISIBLE else View.GONE
        val signature = buildListSignature(reviewCount)
        if (lastDrawerSignature != signature) {
            lastDrawerSignature = signature
            drawerRowsById.clear()
            drawerSpotsList.removeAllViews()
            controller.state.spots.forEach { spot ->
                val row = buildSpotRow(spot, selected = spot.id == signature.selectedId)
                drawerRowsById[spot.id] = row
                drawerSpotsList.addView(
                    row,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = 0
                    },
                )
            }
            if (reviewCount > 0) {
                drawerSpotsList.addView(
                    buildReviewNeededRow(reviewCount),
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        if (controller.state.spots.isNotEmpty()) topMargin = ui.dp(8)
                    },
                )
            }
        }
        val targetScrollY = pendingRestoreDrawerScrollY
        val focusId = pendingFocusSpotId
        if (mode == Mode.MAP && (targetScrollY != null || focusId != null)) {
            pendingRestoreDrawerScrollY = null
            pendingFocusSpotId = null
            val y = targetScrollY ?: 0
            drawerListScroll.scrollTo(0, y)
            drawerListScroll.post {
                if (mode == Mode.MAP) {
                    drawerListScroll.scrollTo(0, y)
                    focusId?.let { drawerRowsById[it]?.requestFocus() }
                }
            }
        }
    }

    private fun renderDirectory(reviewCount: Int) {
        val signature = buildListSignature(reviewCount)
        if (lastDirectorySignature != signature) {
            lastDirectorySignature = signature
            directoryRowsById.clear()
            page.removeAllViews()
            controller.state.spots.forEach { spot ->
                val card = buildSpotRow(spot, selected = spot.id == signature.selectedId)
                directoryRowsById[spot.id] = card
                page.addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = 0
                })
            }
            if (reviewCount > 0) {
                page.addView(
                    buildReviewNeededRow(reviewCount),
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        if (controller.state.spots.isNotEmpty()) topMargin = ui.dp(8)
                    },
                )
            }
            if (controller.state.cursor != null && !controller.state.limitReached) {
                page.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_load_more), primary = false, minHeightDp = 48) { currentBounds()?.let { controller.load(it, true) } },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(48)).apply { topMargin = ui.dp(8) })
            }
        }
        val targetScrollY = pendingRestoreListScrollY
        val focusId = pendingFocusSpotId
        if (mode == Mode.LIST && (targetScrollY != null || focusId != null)) {
            pendingRestoreListScrollY = null
            pendingFocusSpotId = null
            val y = targetScrollY ?: 0
            scrollTo(0, y)
            post {
                if (mode == Mode.LIST) {
                    scrollTo(0, y)
                    focusId?.let { directoryRowsById[it]?.requestFocus() }
                }
            }
        }
    }

    private fun buildSpotRow(spot: MobileChargingSpotDto, selected: Boolean): LinearLayout {
        val input = spot.input
        val title = input?.name?.takeIf(String::isNotBlank) ?: context.getString(R.string.charging_unknown)
        val subtitle = formatSpotRowSubtitle(spot)
        val row = ui.row().apply {
            tag = "charging_spot_row_${spot.id}"
            setPadding(ui.dp(14), ui.dp(10), ui.dp(14), ui.dp(10))
            background = HorizonScreenChrome.roundedDrawable(context,
                if (selected) HorizonChromeColors.INFO_CARD_FILL else HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            minimumHeight = ui.dp(60)
            isClickable = true
            isFocusable = true
            isSelected = selected
            contentDescription = listOfNotNull(title, subtitle).joinToString(". ")
            setOnClickListener {
                isSelected = true
                openSpotDetails(spot.id)
            }
        }
        val icon = ui.text("ϟ", 24f, true, HorizonTokens.PEACH).apply {
            gravity = Gravity.CENTER
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        row.addView(icon, LinearLayout.LayoutParams(ui.dp(24), ui.dp(24)).apply { marginEnd = ui.dp(12) })
        val textColumn = ui.column().apply {
            addView(ui.text(title, 16f, true).apply {
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
            })
            if (subtitle.isNotBlank()) {
                addView(ui.text(subtitle, 13f, false, HorizonChromeColors.MUTED_INK).apply {
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(3)
                })
            }
        }
        row.addView(textColumn, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        row.addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16), LinearLayout.LayoutParams(ui.dp(16), ui.dp(16)).apply {
            marginStart = ui.dp(8)
        })
        return row
    }

    private fun buildReviewNeededRow(reviewCount: Int): LinearLayout {
        val label = resources.getQuantityString(R.plurals.charging_edits_need_review, reviewCount, reviewCount)
        return ui.row().apply {
            tag = "charging_review_row"
            setPadding(ui.dp(14), ui.dp(10), ui.dp(14), ui.dp(10))
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            minimumHeight = ui.dp(52)
            isClickable = true
            isFocusable = true
            contentDescription = label
            setOnClickListener {
                mode = Mode.REVIEW
                controller.loadBlockedOperations()
                render()
            }
            addView(ui.icon(CutoutSymbol.SIGNAL, HorizonTokens.PEACH, 20), LinearLayout.LayoutParams(ui.dp(20), ui.dp(20)).apply {
                marginEnd = ui.dp(12)
            })
            addView(ui.text(label, 15f, true, HorizonChromeColors.INK), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16), LinearLayout.LayoutParams(ui.dp(16), ui.dp(16)).apply {
                marginStart = ui.dp(8)
            })
        }
    }

    private fun formatSpotRowSubtitle(spot: MobileChargingSpotDto): String {
        val input = spot.input ?: return context.getString(R.string.charging_unknown)
        val outlets = totalOutletCount(input)?.let { count ->
            if (count == 1) context.getString(R.string.charging_outlet_one)
            else context.getString(R.string.charging_outlet_many, count)
        }
        val distance = spotDistanceLabel(spot)
        val combined = listOfNotNull(outlets, distance).joinToString(" · ")
        if (combined.isNotBlank()) return combined
        return supplySummary(input)
    }

    private fun totalOutletCount(input: MobileChargingInputDto?): Int? {
        val counts = input?.supplies.orEmpty().mapNotNull { it.outletCount?.toInt() }
        if (counts.isEmpty()) return null
        val total = counts.sum()
        return total.takeIf { it > 0 }
    }

    private fun spotDistanceLabel(spot: MobileChargingSpotDto): String? {
        val origin = locationClient.freshFix() ?: return null
        val target = spot.input?.coordinate ?: return null
        if (!target.latitudeDegrees.isFinite() || !target.longitudeDegrees.isFinite()) return null
        val results = FloatArray(1)
        Location.distanceBetween(
            origin.latitudeDegrees,
            origin.longitudeDegrees,
            target.latitudeDegrees,
            target.longitudeDegrees,
            results,
        )
        val meters = results[0].toDouble()
        if (!meters.isFinite() || meters < 0.0) return null
        return formatDistanceMeters(meters)
    }

    private fun formatDistanceMeters(meters: Double): String {
        val millimetres = if (meters.isFinite()) (meters * 1_000.0).roundToLong().coerceAtLeast(0L) else 0L
        return RideMetricFormatting.rideDistance(context, millimetres, useMetricUnits)
    }

    private fun detailContent(spot: MobileChargingSpotDto): ScrollView {
        val scroll = ScrollView(context)
        val body = ui.column().apply { setPadding(ui.dp(4), ui.dp(8), ui.dp(4), ui.dp(16)) }
        scroll.addView(body, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        val input = spot.input
        val unavailable = context.getString(R.string.unavailable)
        if (input != null) {
            val outletsText = totalOutletCount(input)?.toString() ?: unavailable
            val voltagesText = input.supplies.mapNotNull { it.voltageVolts }.distinct()
                .joinToString(" / ") { "$it V" }.ifBlank { unavailable }
            val accessText = context.getString(if (input.cost == MobileChargingCostDto.FREE) R.string.charging_cost_free else R.string.charging_cost_paid)

            val metricsRow = ui.row()
            listOf(
                Triple(R.string.charging_outlets_label, outletsText, true),
                Triple(R.string.charging_supply_label, voltagesText, false),
                Triple(R.string.charging_access_label, accessText, false),
            ).forEach { (labelRes, valueText, highlight) ->
                val cell = ui.column().apply {
                    addView(ui.text(context.getString(labelRes), 12f, false, HorizonChromeColors.MUTED_INK))
                    addView(
                        ui.text(valueText, 19f, true, if (highlight && valueText != unavailable) HorizonTokens.PEACH else HorizonChromeColors.INK).apply {
                            fontFeatureSettings = "tnum"
                        },
                        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) },
                    )
                }
                metricsRow.addView(cell, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            }
            body.addView(metricsRow, spaced(4))
            body.addView(ui.divider(), spaced(12))

            body.addView(HorizonScreenChrome.buildSectionLabel(context, context.getString(R.string.charging_finding_outlets)), spaced(14))
            val notes = input.accessNote.takeIf(String::isNotBlank) ?: context.getString(R.string.charging_no_directions)
            val directionsCard = HorizonScreenChrome.buildInfoBox(context, notes).apply {
                setTextColor(HorizonChromeColors.INK)
                textSize = 15f
                background = HorizonScreenChrome.roundedDrawable(context, 0xFF1F1A2B.toInt(), radiusDp = 14f)
            }
            body.addView(directionsCard, spaced(8))

            val connectorNames = input.supplies
                .flatMap { it.connectors }
                .distinct()
                .joinToString(", ") { ChargingConnectorArtwork.label(ui, it) }
                .ifBlank { context.getString(R.string.charging_last_report_unknown) }
            addDetailKeyValueRow(body, context.getString(R.string.charging_connector), connectorNames, accentValue = true)
            val verifiedAt = spot.verifiedAtMs
            addDetailKeyValueRow(body, context.getString(R.string.charging_last_report), formatLastReport(verifiedAt), accentValue = verifiedAt != null && verifiedAt > 0uL)

            input.venue?.takeIf { it != MobileChargingVenueDto.OTHER }?.let {
                addDetailKeyValueRow(body, context.getString(R.string.charging_venue), context.getString(venueString(it)))
            }
            input.hours?.takeIf(String::isNotBlank)?.let {
                addDetailKeyValueRow(body, context.getString(R.string.charging_hours), it)
            }
            input.terms?.let {
                addDetailKeyValueRow(body, context.getString(R.string.charging_terms), context.getString(termsString(it)))
            }
            input.price?.let {
                addDetailKeyValueRow(body, context.getString(R.string.charging_price), priceSummary(it))
            }
        }

        val votes = ui.row()
        votes.addView(voteButton(spot, MobileChargingVoteDto.UP), LinearLayout.LayoutParams(0, ui.dp(44), 1f))
        votes.addView(voteButton(spot, MobileChargingVoteDto.DOWN), LinearLayout.LayoutParams(0, ui.dp(44), 1f).apply { leftMargin = ui.dp(8) })
        body.addView(votes, spaced(14))

        detailFeedback?.let { feedback ->
            body.addView(
                ui.text(feedback, 14f, false, if (detailFeedbackIsError) ui.red else HorizonTokens.PEACH),
                spaced(10),
            )
        }
        controller.state.error?.let { body.addView(ui.text(it, 14f, false, ui.red), spaced(10)) }
        if (spot.pendingVote || controller.state.busySpotId == spot.id) {
            body.addView(ui.text(context.getString(R.string.charging_vote_queued), 14f, false, HorizonChromeColors.MUTED_INK), spaced(10))
        }

        if (spot.owned && (spot.status == MobileChargingStatusDto.QUEUED || spot.status == MobileChargingStatusDto.PUBLISHED)) {
            body.addView(
                HorizonScreenChrome.buildPrimaryButton(context, context.getString(R.string.charging_edit_spot), "charging_detail_edit") {
                    openEditor(spot)
                },
                spaced(16),
            )
            body.addView(
                ui.gloveButton(
                    title = context.getString(R.string.charging_delete),
                    fill = HorizonChromeColors.ELEVATED_SURFACE,
                    textColor = ui.highContrastRed,
                    borderColor = HorizonChromeColors.DIVIDER,
                    minHeightDp = 56,
                ) { confirmDelete(spot) }.apply { tag = "charging_detail_delete" },
                spaced(10),
            )
        }
        if (spot.remoteId != null && spot.status == MobileChargingStatusDto.PUBLISHED) {
            body.addView(
                ui.gloveButton(
                    title = context.getString(R.string.charging_verify_access),
                    fill = HorizonChromeColors.ELEVATED_SURFACE,
                    textColor = HorizonChromeColors.INK,
                    borderColor = HorizonChromeColors.DIVIDER,
                    minHeightDp = 56,
                ) {
                    controller.verifyAccess(spot) { result ->
                        if (disposed) return@verifyAccess
                        if (modalSpotID != spot.id && controller.state.selected?.id != spot.id) return@verifyAccess
                        result.fold(
                            onSuccess = {
                                detailFeedback = context.getString(R.string.charging_verified)
                                detailFeedbackIsError = false
                                modalSpotSnapshot = null
                                render()
                            },
                            onFailure = { error ->
                                detailFeedback = error.message ?: context.getString(R.string.charging_conflict)
                                detailFeedbackIsError = true
                                modalSpotSnapshot = null
                                render()
                            },
                        )
                    }
                }.apply {
                    tag = "charging_detail_verify"
                    isEnabled = controller.state.busySpotId != spot.id
                },
                spaced(12),
            )
            body.addView(HorizonScreenChrome.buildFlatRow(
                context,
                context.getString(R.string.charging_report_problem),
                leadingIcon = CutoutIcon(CutoutSymbol.SIGNAL, HorizonChromeColors.PEACH),
                showChevron = true,
                tag = "charging_detail_report",
                onClick = { promptReport(spot) },
            ), spaced(2))
        }
        return scroll
    }

    private fun addDetailKeyValueRow(parent: LinearLayout, label: String, value: String, accentValue: Boolean = false) {
        val row = ui.row().apply { setPadding(0, ui.dp(10), 0, ui.dp(10)) }
        row.addView(ui.text(label, 14f, false, HorizonChromeColors.MUTED_INK), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        row.addView(
            ui.text(value, 14f, true, if (accentValue) HorizonTokens.PEACH else HorizonChromeColors.INK).apply {
                gravity = Gravity.END
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.3f).apply { marginStart = ui.dp(12) },
        )
        parent.addView(row, spaced(2))
        parent.addView(ui.divider())
    }

    private fun formatLastReport(verifiedAtMs: ULong?): String {
        if (verifiedAtMs == null || verifiedAtMs == 0uL) {
            return context.getString(R.string.charging_last_report_unknown)
        }
        return SimpleDateFormat("MMM d", Locale.getDefault()).format(Date(verifiedAtMs.toLong()))
    }

    private fun voteButton(spot: MobileChargingSpotDto, vote: MobileChargingVoteDto): View {
        val selected = spot.vote == vote
        val up = vote == MobileChargingVoteDto.UP
        val label = context.getString(if (up) R.string.charging_up_vote else R.string.charging_down_vote)
        val symbol = if (up) "↑" else "↓"
        val count = if (up) spot.votesUp else spot.votesDown
        return ui.action(if (spot.remoteId == null) symbol else "$symbol  $count") {
            controller.vote(spot, vote) { }
        }.apply {
            tag = if (up) "charging_vote_up" else "charging_vote_down"
            contentDescription = if (spot.remoteId == null) label else "$label, $count"
            isEnabled = controller.state.busySpotId != spot.id
            background = ui.rounded(22, HorizonChromeColors.ELEVATED_SURFACE, outlined = true).apply {
                setStroke(ui.dp(if (selected) 2 else 1), if (selected) {
                    if (up) HorizonChromeColors.PEACH else HorizonTokens.CORAL
                } else HorizonChromeColors.DIVIDER)
            }
        }
    }

    private fun spaced(top: Int = 8) = LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(top) }

    private fun firstKnownConnector(supply: MobileChargingSupplyDto): MobileChargingConnectorDto? =
        supply.connectors.firstOrNull { it != MobileChargingConnectorDto.Unknown }

    private fun addSpot() {
        if (!addButton.isEnabled) return
        val fix = locationClient.freshFix()
        val center = fix?.let { LatLng(it.latitudeDegrees, it.longitudeDegrees) } ?: mapView.currentMapCenter()
        if (center == null) {
            onEnsureLocation?.invoke(true) { locationClient.refresh() } ?: onRequestLocation()
            return
        }
        openEditor(null, MobileMapCoordinateDto(center.latitude, center.longitude))
    }

    private fun draftKey(spotId: String?, blockedOperationId: String?): String = when {
        blockedOperationId != null -> "blocked:$blockedOperationId"
        spotId != null -> "spot:$spotId"
        else -> NEW_SPOT_DRAFT_KEY
    }

    private fun persistCurrentEditorDraft() {
        val current = editor ?: return
        val meta = editorMeta ?: return
        cachedEditorDrafts[draftKey(meta.spotId, meta.blockedOperationId)] = current.saveDraftState()
    }

    private fun cancelActiveEditor() {
        if (mode != Mode.EDITOR) return
        persistCurrentEditorDraft()
        closeSheet(Mode.EDITOR)
    }

    private fun openEditor(
        spot: MobileChargingSpotDto?,
        coordinate: MobileMapCoordinateDto? = null,
        overrideReturnMode: Mode? = null,
    ) {
        if (disposed) return
        val actual = coordinate ?: spot?.input?.coordinate ?: return
        editorStatus = null
        editorReturnMode = overrideReturnMode ?: if (spot == null) directoryMode else Mode.DETAILS
        releaseEditor()
        val key = draftKey(spot?.id, null)
        lateinit var panel: ChargingSpotEditorPanel
        panel = ChargingSpotEditorPanel(
            context = context,
            spot = spot,
            initialCoordinate = actual,
            onCancel = { cancelActiveEditor() },
            onSave = { input ->
                controller.save(spot, input) { result ->
                    if (disposed) return@save
                    result.fold(
                        onSuccess = { saved ->
                            cachedEditorDrafts.remove(key)
                            if (editor === panel) {
                                releaseEditor()
                                if (saved == null) {
                                    mode = editorReturnMode
                                    syncMessage = context.getString(R.string.charging_saved_queued)
                                } else {
                                    lastSelectedSpotId = saved.id
                                    mode = Mode.DETAILS
                                    controller.select(saved.id)
                                }
                            }
                            render()
                        },
                        onFailure = { error ->
                            if (editor === panel) {
                                if (error is MobileChargingException.Conflict) showConflict(spot)
                                else editorStatus = error.message ?: context.getString(R.string.charging_validation)
                            }
                            render()
                        },
                    )
                }
            },
        )
        cachedEditorDrafts[key]?.let { draft ->
            panel.restoreDraftState(draft)
            panel.setDraftRestoredNotice(true)
        }
        editor = panel
        editorMeta = EditorSessionMeta(spot?.id, null, actual, editorReturnMode)
        resolveEditorPower(panel)
        mode = Mode.EDITOR
        render()
    }

    private fun releaseEditor() {
        val current = editor ?: return
        editor = null
        editorMeta = null
        current.close()
    }

    private fun resolveEditorPower(panel: ChargingSpotEditorPanel) {
        val fix = locationClient.freshFix()
        if (fix == null) {
            panel.setCountryCode(null)
            panel.setConnectorChoices(null)
            return
        }
        if (disposed) return
        val origin = MobileMapCoordinateDto(fix.latitudeDegrees, fix.longitudeDegrees)
        try {
            geocoderExecutor.execute {
                if (disposed) return@execute
                val country = countryCodeAt(origin)
                if (disposed) return@execute
                client.withDatabase({ database ->
                    EditorPowerContext(country, database.chargingConnectorChoicesNear(origin, country))
                }) { result ->
                    if (disposed) return@withDatabase
                    result.onSuccess { resolved ->
                        connectorChoices = resolved.choices
                        if (editor === panel) {
                            panel.setCountryCode(resolved.country)
                            panel.setConnectorChoices(resolved.choices)
                        }
                    }
                    result.onFailure {
                        if (editor === panel) {
                            panel.setCountryCode(null)
                            panel.setConnectorChoices(null)
                        }
                    }
                }
            }
        } catch (_: java.util.concurrent.RejectedExecutionException) {
            // Panel disposed concurrently.
        }
    }

    private fun hasLocationPermission(): Boolean {
        val appContext = context.applicationContext
        val fine = appContext.checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED
        val coarse = appContext.checkSelfPermission(android.Manifest.permission.ACCESS_COARSE_LOCATION) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED
        return fine || coarse
    }

    private fun areLocationServicesDisabled(): Boolean {
        val appContext = context.applicationContext
        val manager = appContext.getSystemService(android.location.LocationManager::class.java) ?: return true
        val hasFine = appContext.checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED
        return try {
            manager.getProviders(true).none { provider ->
                provider == android.location.LocationManager.NETWORK_PROVIDER ||
                    (hasFine && provider == android.location.LocationManager.GPS_PROVIDER) ||
                    (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S &&
                        provider == android.location.LocationManager.FUSED_PROVIDER)
            }
        } catch (_: SecurityException) {
            false
        }
    }

    @Suppress("DEPRECATION")
    private fun countryCodeAt(origin: MobileMapCoordinateDto): String? {
        if (!Geocoder.isPresent()) return null
        return try {
            val code = Geocoder(context).getFromLocation(
                origin.latitudeDegrees, origin.longitudeDegrees, 1,
            )?.firstOrNull()?.countryCode
            code?.takeIf { it.length == 2 && it.all { letter -> letter in 'A'..'Z' || letter in 'a'..'z' } }
        } catch (error: kotlinx.coroutines.CancellationException) {
            throw error
        } catch (_: Exception) {
            null
        }
    }

    private fun showConflict(spot: MobileChargingSpotDto?) {
        if (spot == null || disposed) return
        trackSecondaryDialog(
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context)
                    .setMessage(R.string.charging_conflict)
                    .setNegativeButton(R.string.charging_cancel, null)
                    .setPositiveButton(R.string.charging_reload) { _, _ ->
                        controller.reloadSpot(spot.id) { result ->
                            if (disposed) return@reloadSpot
                            result.onSuccess { fresh -> if (fresh != null) openEditor(fresh) }
                        }
                    },
            ),
        )
    }

    private fun confirmDelete(spot: MobileChargingSpotDto) {
        if (disposed) return
        trackSecondaryDialog(
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context).setMessage(R.string.charging_delete_confirm)
                    .setNegativeButton(R.string.charging_cancel, null)
                    .setPositiveButton(R.string.charging_delete) { _, _ ->
                        controller.withdraw(spot) { result ->
                            if (disposed) return@withdraw
                            result.onSuccess {
                                mode = directoryMode
                                clearSheet()
                                controller.select(null)
                                lastSelectedSpotId = null
                                render()
                            }
                            result.onFailure { syncMessage = it.message; render() }
                        }
                    },
                positiveColor = HorizonTokens.CORAL,
            ),
        )
    }

    private fun promptReport(spot: MobileChargingSpotDto) {
        val remoteId = spot.remoteId ?: return
        val retainedMessage = client.pendingReportMessage(remoteId)
        val message = EditText(context).apply {
            hint = context.getString(R.string.charging_report_details)
            setText(retainedMessage.orEmpty())
            isEnabled = retainedMessage == null
            minHeight = ui.dp(96)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            setTextColor(HorizonChromeColors.INK)
            setHintTextColor(HorizonChromeColors.MUTED_INK)
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 14f, 1f)
            setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
        }
        val state = ui.text("", 14f, false, HorizonChromeColors.MUTED_INK)
        val form = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(8), ui.dp(20), ui.dp(4))
            if (retainedMessage == null) {
                addView(ui.text(context.getString(R.string.charging_report_explanation), 14f, false, HorizonChromeColors.MUTED_INK),
                    LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(10) })
            }
            if (retainedMessage != null) {
                addView(ui.text(context.getString(R.string.charging_report_retry_note), 13f, false, HorizonChromeColors.MUTED_INK),
                    LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(8) })
            }
            addView(message, LinearLayout.LayoutParams(-1, -2))
            addView(state, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        }
        val dialog = AlertDialog.Builder(context).setTitle(R.string.charging_report).setView(form)
            .setNegativeButton(R.string.charging_cancel, null)
            .setPositiveButton(if (retainedMessage == null) R.string.charging_report_submit else R.string.charging_report_retry, null)
            .create()
        var submitting = false
        var received = false
        dialog.setOnShowListener {
            HorizonScreenChrome.styleDialog(context, dialog)
            val cancel = dialog.getButton(AlertDialog.BUTTON_NEGATIVE)
            val submit = dialog.getButton(AlertDialog.BUTTON_POSITIVE)
            cancel.setOnClickListener {
                if (!submitting) dialog.dismiss()
            }
            submit.setOnClickListener {
                if (received) {
                    dialog.dismiss()
                    return@setOnClickListener
                }
                if (submitting) return@setOnClickListener
                submitting = true
                dialog.setCancelable(false)
                message.isEnabled = false
                cancel.isEnabled = false
                submit.isEnabled = false
                state.text = context.getString(R.string.charging_report_sending)
                client.submitReport(remoteId, message.text.toString()) { result ->
                    if (disposed) return@submitReport
                    submitting = false
                    result.fold(
                        onSuccess = { receipt ->
                            received = true
                            state.text = context.getString(R.string.charging_report_receipt_id, receipt.reportId)
                            submit.text = context.getString(R.string.charging_close)
                            submit.isEnabled = true
                            cancel.visibility = View.GONE
                            dialog.setCancelable(true)
                            syncMessage = context.getString(R.string.charging_report_receipt)
                        },
                        onFailure = { error ->
                            state.text = error.message ?: context.getString(R.string.charging_report_auth)
                            message.isEnabled = client.pendingReportMessage(remoteId) == null
                            submit.text = context.getString(R.string.charging_report_retry)
                            submit.isEnabled = true
                            cancel.isEnabled = true
                            dialog.setCancelable(true)
                        },
                    )
                    render()
                }
            }
        }
        dialog.setCancelable(true)
        trackSecondaryDialog(dialog)
        dialog.show()
    }

    private fun refreshDirectory() = client.refreshDirectory { result ->
        if (disposed) return@refreshDirectory
        result.fold(
            onSuccess = { summary ->
                val outcome = summary.outcome
                syncMessage = if (outcome is MobileChargingSyncOutcome.Finished && outcome.result == MobileChargingSyncResult.SYNCED)
                    context.getString(R.string.charging_sync_complete)
                else context.getString(R.string.charging_sync_pending, summary.pendingCount.toInt())
                if (active) controller.refreshCurrentViewport()
            },
            onFailure = { syncMessage = it.message },
        )
        render()
    }

    private fun synchronize(explicitRetry: Boolean) = client.synchronize(explicitRetry) { result ->
        if (disposed) return@synchronize
        result.fold(
            onSuccess = { value ->
                syncMessage = value.message ?: when {
                    value.credentialState == MobileChargingSyncCredentialState.REGISTRATION_STARTED -> context.getString(R.string.charging_sync_uncertain)
                    value.result == MobileChargingSyncResult.SYNCED -> context.getString(R.string.charging_sync_complete)
                    else -> context.getString(R.string.charging_sync_pending, value.pendingCount.toInt())
                }
                if (active) controller.refreshCurrentViewport()
            },
            onFailure = { syncMessage = it.message },
        )
        controller.loadBlockedOperations()
        render()
    }

    private fun showFilters() {
        if (disposed) return
        trackSecondaryDialog(
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context).setTitle(R.string.charging_filter)
                    .setItems(arrayOf(context.getString(R.string.charging_cost), context.getString(R.string.charging_venue),
                        context.getString(R.string.charging_connector), context.getString(R.string.charging_voltage))) { _, selected ->
                        when (selected) {
                            0 -> selectCostFilter()
                            1 -> selectVenueFilter()
                            2 -> selectConnectorFilter()
                            3 -> selectVoltageFilter()
                        }
                    },
            ),
        )
    }

    private fun selectCostFilter() = choose(
        listOf(R.string.charging_all, R.string.charging_cost_free, R.string.charging_cost_paid),
    ) { index -> controller.setFilter(controller.filter.copy(cost = when (index) {
        1 -> MobileChargingCostDto.FREE
        2 -> MobileChargingCostDto.PAID
        else -> null
    })) }

    private fun selectVenueFilter() = choose(
        listOf(R.string.charging_all, R.string.charging_venue_restaurant, R.string.charging_venue_cafe,
            R.string.charging_venue_bar, R.string.charging_venue_ev, R.string.charging_venue_other),
    ) { index -> controller.setFilter(controller.filter.copy(venue = listOf(
        null, MobileChargingVenueDto.RESTAURANT, MobileChargingVenueDto.CAFE,
        MobileChargingVenueDto.BAR, MobileChargingVenueDto.EV_CHARGING_STATION, MobileChargingVenueDto.OTHER,
    )[index])) }

    private fun selectConnectorFilter() {
        if (disposed) return
        val choices = connectorChoices
        val labels = listOf(context.getString(R.string.charging_all)) + choices.map(::connectorText)
        val selectedIndex = controller.filter.connector?.let { selected -> choices.indexOf(selected) + 1 } ?: 0
        trackSecondaryDialog(
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context).setTitle(R.string.charging_connector)
                    .setSingleChoiceItems(labels.toTypedArray(), selectedIndex) { dialog, index ->
                        controller.setFilter(controller.filter.copy(connector = choices.getOrNull(index - 1)))
                        dialog.dismiss()
                    }.setNegativeButton(R.string.charging_cancel, null),
            ),
        )
    }

    private fun selectVoltageFilter() {
        if (disposed) return
        val choices = controller.state.spots.flatMap { it.input?.supplies.orEmpty() }.mapNotNull { it.voltageVolts }.distinct().sorted()
        val labels = listOf(context.getString(R.string.charging_all)) + choices.map { "$it V" }
        trackSecondaryDialog(
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context).setItems(labels.toTypedArray()) { _, index ->
                    controller.setFilter(controller.filter.copy(voltageVolts = choices.getOrNull(index - 1)))
                },
            ),
        )
    }

    private fun choose(labels: List<Int>, picked: (Int) -> Unit) {
        if (disposed) return
        trackSecondaryDialog(
            HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context).setItems(labels.map(context::getString).toTypedArray()) { _, index -> picked(index) },
            ),
        )
    }

    private fun trackSecondaryDialog(dialog: AlertDialog): AlertDialog {
        val previous = secondaryDialog
        if (previous != null && previous !== dialog) {
            previous.setOnDismissListener(null)
            previous.dismiss()
        }
        secondaryDialog = dialog
        dialog.setOnDismissListener {
            if (secondaryDialog === dialog) secondaryDialog = null
        }
        return dialog
    }

    private fun currentBounds(): MobileGeoBoundsDto? = controller.currentBounds() ?: lastViewport

    private fun attachStatusSection(target: ViewGroup, insertAt: Int) {
        if (statusSection.parent === target) return
        (statusSection.parent as? ViewGroup)?.removeView(statusSection)
        target.addView(
            statusSection,
            insertAt.coerceIn(0, target.childCount),
            LinearLayout.LayoutParams(-1, -2),
        )
    }

    private fun updateAddButtonEnabled() {
        val center = mapView.currentMapCenter()
        val hasUsableCenter = center != null && center.latitude.isFinite() && center.longitude.isFinite() &&
            center.latitude in -90.0..90.0 && center.longitude in -180.0..180.0
        val enabled = editor == null && (hasUsableCenter || locationClient.freshFix() != null)
        addButton.isEnabled = enabled
        drawerAddButton.isEnabled = enabled
        drawerAddButton.alpha = if (enabled) 1f else 0.55f
        emptyAction.isEnabled = enabled
        emptyAction.alpha = if (enabled) 1f else 0.55f
    }

    private fun supplySummary(input: MobileChargingInputDto?): String {
        if (input == null) return context.getString(R.string.charging_unknown)
        val cost = context.getString(if (input.cost == MobileChargingCostDto.FREE) R.string.charging_cost_free else R.string.charging_cost_paid)
        val power = input.supplies.joinToString(" · ") { supplyText(it) }
        return listOf(cost, power).filter(String::isNotBlank).joinToString(" · ")
    }

    private fun supplyText(value: MobileChargingSupplyDto): String {
        val voltage = value.voltageVolts?.let { "$it V" } ?: ui.label("charging.spot.power.unknown")
        val connectors = value.connectors.joinToString(", ") { ChargingConnectorArtwork.label(ui, it) }
        val power = if (connectors.isBlank()) voltage else "$voltage · $connectors"
        val outlets = value.outletCount?.let {
            if (it == 1.toUShort()) context.getString(R.string.charging_outlet_one)
            else context.getString(R.string.charging_outlet_many, it.toInt())
        }
        return listOfNotNull(outlets, power).joinToString(" · ")
    }

    private fun priceSummary(price: MobileChargingPriceDto): String =
        "${java.math.BigDecimal(price.amountMinor.toString()).movePointLeft(price.minorUnitExponent.toInt()).toPlainString()} ${price.currency}"

    private fun venueString(value: MobileChargingVenueDto) = when (value) {
        MobileChargingVenueDto.RESTAURANT -> R.string.charging_venue_restaurant
        MobileChargingVenueDto.CAFE -> R.string.charging_venue_cafe
        MobileChargingVenueDto.BAR -> R.string.charging_venue_bar
        MobileChargingVenueDto.EV_CHARGING_STATION -> R.string.charging_venue_ev
        MobileChargingVenueDto.OTHER -> R.string.charging_venue_other
    }

    private fun termsString(value: MobileChargingTermsDto) = when (value) {
        MobileChargingTermsDto.DIRECT_FEE -> R.string.charging_terms_fee
        MobileChargingTermsDto.PURCHASE_REQUIRED -> R.string.charging_terms_purchase
        MobileChargingTermsDto.BOTH -> R.string.charging_terms_both
    }

    private fun connectorText(value: MobileChargingConnectorDto): String = ChargingConnectorArtwork.label(ui, value)

    private data class EditorPowerContext(
        val country: String?,
        val choices: List<MobileChargingConnectorDto>,
    )

    private companion object {
        const val STATE_VERSION = 1
        const val STATE_VERSION_KEY = "charging_ui.v"
        const val STATE_DIRECTORY_MODE = "charging_ui.directory_mode"
        const val STATE_MODE = "charging_ui.mode"
        const val STATE_SELECTED_SPOT_ID = "charging_ui.selected_spot_id"
        const val STATE_LIST_SCROLL_Y = "charging_ui.list_scroll_y"
        const val STATE_DRAWER_SCROLL_Y = "charging_ui.drawer_scroll_y"
        const val STATE_CACHED_DRAFTS = "charging_ui.cached_drafts"
        const val STATE_EDITOR_RETURN_MODE = "charging_ui.editor_return_mode"
        const val STATE_EDITOR_SPOT_ID = "charging_ui.editor_spot_id"
        const val STATE_EDITOR_BLOCKED_ID = "charging_ui.editor_blocked_id"
        const val STATE_EDITOR_LAT = "charging_ui.editor_lat"
        const val STATE_EDITOR_LON = "charging_ui.editor_lon"
        const val NEW_SPOT_DRAFT_KEY = "__new__"
    }
}
