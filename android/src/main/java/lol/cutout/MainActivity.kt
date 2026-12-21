package lol.cutout

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.NotificationManager
import android.bluetooth.BluetoothAdapter
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.provider.Settings
import android.provider.MediaStore
import android.text.Editable
import android.text.TextWatcher
import android.text.format.Formatter
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import androidx.core.content.FileProvider
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileGarageRecordOutcomeDto
import uniffi.cutout_mobile_ffi.MobileGarageSnapshotObservationDto
import uniffi.cutout_mobile_ffi.MobileGarageSnapshotRecorder
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileHorizonRideModeDto
import uniffi.cutout_mobile_ffi.MobileHorizonSeasonDto
import uniffi.cutout_mobile_ffi.MobileHorizonScenePreferencesDto
import uniffi.cutout_mobile_ffi.MobileHorizonSkyTimeDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveCancelReasonDto
import uniffi.cutout_mobile_ffi.MobileMusicPlaybackStateDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileRideDisplayPreferencesDto
import uniffi.cutout_mobile_ffi.MobileRidePaletteDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryFilterDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationAuthorizationDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.mobileHorizonRideMode
import uniffi.cutout_mobile_ffi.musicPlaybackTitleKey
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh
import uniffi.cutout_mobile_ffi.userSelectableVehicleKinds
import java.io.File
import java.text.DateFormat
import java.util.Date
import java.util.Locale

/** Native navigation and OS effects. All pages share the application's Rust owners. */
class MainActivity : Activity() {
    private val app get() = application as CutoutApplication
    private val client get() = app.bluetooth
    private val ui by lazy { CutoutUi(this) }
    private var page = R.string.devices
    private var restoredMapUiState: Bundle? = null
    private var restoredPickerUiState: Bundle? = null
    private var restoredPackUiState: Bundle? = null
    private var devicesReturnPage: Int? = null
    private var scanStoppedByUser = false
    private var pendingBluetoothAction: (() -> Unit)? = null
    private var pendingLocationAction: (() -> Unit)? = null
    private var pendingNotificationAction: (() -> Unit)? = null
    private var bluetoothDeniedThisSession = false
    private var bluetoothEnableDeclinedThisSession = false
    private var locationDeniedThisSession = false
    private var backgroundLocationDeniedThisSession = false
    private var notificationsDeniedThisSession = false
    private var imeVisible = false
    private var watchReturnPage = R.string.more
    private var alarmReturnPage = R.string.configuration
    private var musicReturnPage = R.string.more
    private var soundCloudReturnPage = R.string.music_settings
    private var rideDetailReturnPage: Int? = null
    private var refreshDisplayCard: (() -> Unit)? = null
    private var rideDisplayPreview: RideDisplayPreview? = null
    private var pendingLastRideTag: String? = null
    private var latest = BlePresentation()
    private var scanned = false
    private var resumed = false
    private var hostStarted = false
    private var windowLeftInset = 0
    private var windowTopInset = 0
    private var windowRightInset = 0
    private var windowBottomInset = 0
    private lateinit var rootContainer: LinearLayout
    private lateinit var horizonWashDrawable: HorizonWarningWashDrawable
    private lateinit var horizonWarningEdgeView: HorizonWarningEdgeView
    private lateinit var content: FrameLayout
    private lateinit var ride: RideDashboardView
    private val phoneDrive by lazy {
        PhoneDriveRide(this, ride) { target, event, reply ->
            if (target.demo != null) reply(demoController.phoneDrive(target, event))
            else client.phoneDrive(target.token, event, reply)
        }
    }
    private lateinit var picker: DevicePickerPanel
    private lateinit var settings: SettingsPanel
    private lateinit var bottomNavigationDivider: View
    private lateinit var bottomNavigation: LinearLayout
    private lateinit var compactPlayer: MusicCompactPlayer
    private val panels = linkedMapOf<Int, View>()
    private val navigation = linkedMapOf<Int, LinearLayout>()
    private val navDefaultIcons = linkedMapOf<Int, Drawable>()
    private val navHorizonIcons = linkedMapOf<Int, RideHorizonTabIcon>()
    private val navActiveTypeface: Typeface by lazy {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            Typeface.create(Typeface.SANS_SERIF, 600, false)
        } else {
            Typeface.create("sans-serif", Typeface.BOLD)
        }
    }
    private val navInactiveTypeface: Typeface by lazy {
        Typeface.create("sans-serif-medium", Typeface.NORMAL)
    }
    private var map: RideMapPanel? = null
    private var lighting: LightingPanel? = null
    private var pack: PackPanel? = null
    private var soundCloud: AndroidSoundCloudPanel? = null
    private var debug: VescDebugPanel? = null
    private var captures: DiagnosticCapturePanel? = null
    private var captureImageResult: ((List<Uri>) -> Unit)? = null
    private var rideMediaResult: ((Uri?) -> Unit)? = null
    private var permissionsPanel: PermissionsPanel? = null
    private var communityAccountPanel: CommunityAccountPanel? = null
    private var camera: CameraPanel? = null
    private var phoneAlarms: PhoneAlarmPanel? = null
    private var phonePreferences: PhonePreferencesPanel? = null
    private val observations = mutableListOf<AutoCloseable>()
    private val preferences by lazy { getSharedPreferences("cutout.presentation", MODE_PRIVATE) }
    private var musicHidden = false
    private var moreSearchQuery = ""
    private var moreScrollY = 0
    private var moreFocusTag: String? = null
    private var morePanelInitialized = false
    private var moreHeader: HorizonScreenHeaderView? = null
    private var moreMusicSubtitleView: TextView? = null
    private var moreSearchInput: EditText? = null
    private var moreSearchClear: View? = null
    private var moreResultsContainer: LinearLayout? = null
    private var autoConnectEnabled = true
    private var permitsAutoConnect = true
    private var autoConnectAttemptedId: String? = null
    private var wasScanning = false
    private var recordOnConnectEnabled: Boolean? = null
    private var recordOnConnectBusy = false
    private var loadedDisplayVehicle: ActiveDisplayVehicle? = null
    private var failedDisplayVehicle: ActiveDisplayVehicle? = null
    private var restoreMusicRow: View? = null
    private var restoreMusicDivider: View? = null
    private var garageVehicles: List<MobileGarageVehicleDto> = emptyList()
    private var garageVehiclesById: Map<String, MobileGarageVehicleDto> = emptyMap()
    private var garageSnapshotRecorder: MobileGarageSnapshotRecorder? = null
    private var garageSessionMaybeActive = false
    private var lastGarageObserveAtMs = 0UL
    private var garageSyncInFlight = false
    private val pendingGarageCommands = ArrayDeque<GarageSyncCommand>()
    private lateinit var demoController: DemoModeController
    private var latestDemoState: DemoDashboardState? = null
    private var pendingRestoredRideDisplayEdit: RestoredRideDisplayEdit? = null
    private var ridePreviewCloseButton: Button? = null
    private var initialPageReady = false
    private var activeDemoAlarmToken: MobileConnectionAttemptTokenDto? = null
    private var activeDemoAlarmState: CutoutSessionStateHandle? = null
    private var sideloadUpdateDialog: AlertDialog? = null
    private val sideloadUpdateListener: (AndroidSideloadUpdateChecker.SideloadUpdateAvailable) -> Unit =
        ::showSideloadUpdateDialog
    private val backCallback = OnBackInvokedCallback { navigateBack() }

    private data class RideDisplayPreview(
        val returnPage: Int,
        val target: ActiveDisplayVehicle,
        val isDemo: Boolean,
        val draftPreferences: MobileRideDisplayPreferencesDto,
        val draftScenePreferences: MobileHorizonScenePreferencesDto,
        val originalPreferences: MobileRideDisplayPreferencesDto,
        val originalScenePreferences: MobileHorizonScenePreferencesDto,
    )

    private data class RestoredRideDisplayEdit(
        val returnPage: Int,
        val isDemo: Boolean,
        val targetDeviceIdentity: String,
        val targetIdentityVehicleKind: MobileVehicleKindDto,
        val targetResolvedVehicleKind: MobileVehicleKindDto,
        val draftPreferences: MobileRideDisplayPreferencesDto,
        val originalPreferences: MobileRideDisplayPreferencesDto,
        val draftScenePreferences: MobileHorizonScenePreferencesDto,
        val originalScenePreferences: MobileHorizonScenePreferencesDto,
        val demoProfile: MobileDemoVehicleProfileDto?,
        val demoElapsedMs: ULong,
        val demoParked: Boolean,
        val demoInDropout: Boolean,
        val demoDropoutWindow: DemoModeController.DropoutWindow?,
    )

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val requestedPage = savedInstanceState?.getInt("page") ?: intent.getIntExtra("page", R.string.devices)
        page = requestedPage.takeIf { it in SUPPORTED_PAGE_IDS } ?: R.string.devices
        pendingRestoredRideDisplayEdit = savedInstanceState?.let(::readRideDisplayEditState)
        restoredMapUiState = savedInstanceState?.getBundle("map-ui")
        restoredPickerUiState = savedInstanceState?.getBundle("picker-ui")
        restoredPackUiState = savedInstanceState?.getBundle("pack-ui")
        devicesReturnPage = savedInstanceState?.getInt("devices-return", 0)?.takeIf { it != 0 }
        scanStoppedByUser = savedInstanceState?.getBoolean("scan-stopped", false) ?: false
        bluetoothDeniedThisSession = savedInstanceState?.getBoolean(STATE_BLUETOOTH_DENIED_THIS_SESSION, false) ?: false
        bluetoothEnableDeclinedThisSession = savedInstanceState?.getBoolean(STATE_BLUETOOTH_ENABLE_DECLINED_THIS_SESSION, false) ?: false
        locationDeniedThisSession = savedInstanceState?.getBoolean(STATE_LOCATION_DENIED_THIS_SESSION, false) ?: false
        backgroundLocationDeniedThisSession = savedInstanceState?.getBoolean(STATE_BACKGROUND_LOCATION_DENIED_THIS_SESSION, false) ?: false
        notificationsDeniedThisSession = savedInstanceState?.getBoolean(STATE_NOTIFICATIONS_DENIED_THIS_SESSION, false) ?: false
        watchReturnPage = savedInstanceState?.getInt("watch-return", R.string.more) ?: R.string.more
        alarmReturnPage = savedInstanceState?.getInt("alarm-return", R.string.configuration) ?: R.string.configuration
        musicReturnPage = savedInstanceState?.getInt("music-return", R.string.more) ?: R.string.more
        soundCloudReturnPage = savedInstanceState?.getInt("soundcloud-return", R.string.music_settings) ?: R.string.music_settings
        rideDetailReturnPage = savedInstanceState?.getInt("ride-detail-return", 0)?.takeIf { it != 0 }
        moreSearchQuery = savedInstanceState?.getString("more-search").orEmpty()
        moreScrollY = savedInstanceState?.getInt("more-scroll", 0) ?: 0
        moreFocusTag = savedInstanceState?.getString("more-focus")
        musicHidden = preferences.getBoolean("music.hidden", false)
        autoConnectEnabled = preferences.getBoolean(AUTO_CONNECT_KEY, true)
        rootContainer = ui.column().apply { setBackgroundColor(HorizonChromeColors.CANVAS) }
        horizonWashDrawable = HorizonWarningWashDrawable(this)
        horizonWarningEdgeView = HorizonWarningEdgeView(this)
        rootContainer.setOnApplyWindowInsetsListener { view, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            val keyboard = insets.getInsets(WindowInsets.Type.ime()).bottom
            windowLeftInset = bars.left
            windowTopInset = bars.top
            windowRightInset = bars.right
            windowBottomInset = maxOf(bars.bottom, keyboard)
            applyWindowPadding()
            imeVisible = insets.isVisible(WindowInsets.Type.ime())
            bottomNavigation.visibility = if (imeVisible) View.GONE else View.VISIBLE
            bottomNavigationDivider.visibility = if (imeVisible) View.GONE else View.VISIBLE
            updateCompactPlayer(app.music.latestPresentation)
            insets
        }
        content = FrameLayout(this)
        // Keep every pointer in a gesture with its first target, including across the dock.
        rootContainer.isMotionEventSplittingEnabled = false
        content.isMotionEventSplittingEnabled = false
        rootContainer.addView(content, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        ride = RideDashboardView(this, onDisconnect = {
            pendingBluetoothAction = null
            permitsAutoConnect = false
            autoConnectAttemptedId = null
            if (demoController.isActive) exitDemoMode() else client.disconnect()
        }, onChooseDevice = {
            devicesReturnPage = null
            showPage(R.string.devices)
        },
            onOpenTune = { showPage(R.string.configuration) }, onChooseVehicleKind = ::chooseVehicleKind).apply {
            hostOwnsWarningChrome = true
            onHorizonChromeChanged = { updateNavigation() }
        }
        demoController = DemoModeController(
            alarmHeadroomPermille = { ride.currentDisplayPreferences().alarmHeadroomPermille },
            onUpdate = ::onDemoStateChanged,
        )
        observations += app.locations.observePhoneSpeed(ride::renderPhoneSpeed)
        picker = DevicePickerPanel(this,
            onScan = {
                scanStoppedByUser = false
                scanOrRequestPermission(explicitRetry = true)
            },
            onStopScan = {
                scanStoppedByUser = true
                client.stopScan()
                scanned = false
            },
            onOpenSettings = ::openAppSettings,
            onConnect = { id ->
                ensureBluetoothReadyForAction(
                    explicitRetry = false,
                    onPermanentlyDenied = {
                        Toast.makeText(this, R.string.picker_status_permission_denied, Toast.LENGTH_SHORT).show()
                    },
                ) {
                    permitsAutoConnect = true
                    autoConnectAttemptedId = null
                    if (demoController.isActive) demoController.stop()
                    client.connect(id)
                }
            },
            onRenameGarageVehicle = ::renameGarageVehicle,
            onRemoveGarageVehicle = ::removeGarageVehicle,
            onStartDemo = ::startDemoMode,
            onToggleAutoConnect = { enabled ->
                autoConnectEnabled = enabled
                preferences.edit().putBoolean(AUTO_CONNECT_KEY, enabled).apply()
                if (enabled) {
                    permitsAutoConnect = true
                    autoConnectAttemptedId = null
                    attemptStoredDeviceAutoConnect(latest)
                }
            },
            onToggleRecordOnConnect = { toggleRecordOnConnect(it) },
            onOpenLastRide = ::openLastSavedRide,
            onFindAnother = {
                scanStoppedByUser = false
                permitsAutoConnect = false
                autoConnectAttemptedId = null
            })
        picker.onScanFromFindAnother = {
            scanStoppedByUser = false
            // Nearby renders the inline recovery card with an explicit Open app settings button.
            ensureBluetoothReadyForAction(explicitRetry = false, onPermanentlyDenied = {}) {
                scanStoppedByUser = false
                scanned = true
                client.scan()
            }
        }
        picker.onDetailBack = ::navigateBack
        picker.onOpenMap = { showPage(R.string.map) }
        picker.setAutoConnect(autoConnectEnabled)
        picker.restoreUiState(restoredPickerUiState)
        restoredPickerUiState = null
        settings = SettingsPanel(this, client.settingsDraftOwnerId,
            onOpenPhoneAlarms = { alarmReturnPage = R.string.configuration; showPage(R.string.phone_alarm_title) },
            onChooseVehicleKind = ::chooseVehicleKind,
            loadDrivetrain = { token, completed ->
                if (demoController.isActive) {
                    demoController.loadDrivetrain(token, completed)
                } else {
                    client.loadVescDrivetrain(token, completed)
                }
            },
            saveDrivetrain = { token, draft, completed ->
                if (demoController.isActive) {
                    demoController.saveDrivetrain(token, draft, completed)
                } else {
                    client.saveVescDrivetrain(token, draft, completed)
                }
            },
            saveBatterySetup = { token, draft, completed ->
                client.saveBatterySetup(token, draft, completed)
            },
            resetBatterySetup = { token, revision, completed ->
                client.resetBatterySetup(token, revision, completed)
            },
            saveBatteryEstimatorPreferences = { preferences, completed ->
                client.saveBatteryEstimatorPreferences(preferences, completed)
            },
            observeBatteryEstimatorProjection = { token, observer ->
                client.observeBatteryEstimatorProjection(token, observer)
            },
            onToggleRecordOnConnect = ::toggleRecordOnConnect,
            submit = { token, id, value, refused ->
                if (demoController.isActive) {
                    demoController.submitSetting(token, id, value, refused)
                } else {
                    client.submit(token, id, value, refused)
                }
            },
            submitAction = { token, id, refused ->
                if (demoController.isActive) {
                    demoController.submitAction(token, id, refused)
                } else {
                    client.submitAction(token, id, refused)
                }
            },
            onOpenPack = { showPage(R.string.pack) },
            onOpenRideDisplay = ::openRideDisplaySettings,
            onOpenVescDebug = { showPage(R.string.vesc_debug) },
            onOpenGarage = {
                devicesReturnPage = R.string.configuration
                picker.openMode(DevicePickerPanel.PageMode.GARAGE)
                showPage(R.string.devices)
            })
        settings.restoreUiState(savedInstanceState?.getBundle("settings-ui"))
        addPanel(R.string.ride, phoneDrive)
        addPanel(R.string.devices, picker)
        addPanel(R.string.configuration, settings)
        compactPlayer = MusicCompactPlayer(this, app.music,
            onOpenDetails = { musicReturnPage = page; showPage(R.string.music) })
        rootContainer.addView(compactPlayer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(44)).apply {
            setMargins(ui.dp(16), ui.dp(6), ui.dp(16), 0)
        })
        bottomNavigationDivider = View(this).apply {
            setBackgroundColor(0x21FFECD6)
            visibility = View.GONE
        }
        rootContainer.addView(
            bottomNavigationDivider,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(1).coerceAtLeast(1)).apply {
                setMargins(0, 0, 0, 0)
            },
        )
        bottomNavigation = ui.row().apply {
            setBackgroundColor(0xFF121019.toInt())
            setPadding(ui.dp(12), 0, ui.dp(12), 0)
        }
        for ((id, symbol) in listOf(R.string.devices to CutoutSymbol.BLUETOOTH, R.string.ride to CutoutSymbol.RIDE,
            R.string.map to CutoutSymbol.MAP, R.string.configuration to CutoutSymbol.SETTINGS, R.string.more to CutoutSymbol.MORE)) {
            val item = navigationItem(id, symbol)
            navigation[id] = item
            bottomNavigation.addView(item, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        rootContainer.addView(bottomNavigation, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            setMargins(0, 0, 0, 0)
        })
        val rootWrapper = FrameLayout(this).apply {
            isMotionEventSplittingEnabled = false
            addView(
                rootContainer,
                FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )
            addView(
                horizonWarningEdgeView,
                FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )
        }
        setContentView(rootWrapper)
        onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, backCallback)
        observations += app.rides.observe { value ->
            app.latestRide = value
            ride.renderRecording(value.snapshot)
            if (resumed) maintainForegroundWork()
        }
        observations += app.music.observe { value ->
            compactPlayer.render(value); updateCompactPlayer(value)
            updateMoreMusicSubtitle(value)
            if (resumed) maintainForegroundWork()
        }
        observations += app.soundCloudMusic.observe { if (resumed) maintainForegroundWork() }
        app.phoneAlarms.setPermissionPromptActivity(this)
        observations += app.phoneAlarms.addObserver {
            if (!isFinishing && !isDestroyed) renderTuneContext(activePresentation())
        }
        render(client.latestPresentation)
        loadGarageVehicles()
        loadRecordOnConnect()
        loadLatestSavedRide()
        showPage(page)
        initialPageReady = true
        restoreRideDisplayEditIfSaved()
        AndroidSideloadUpdateChecker.checkOnceOnStart(this, onAvailable = sideloadUpdateListener)
    }

    override fun onStart() {
        super.onStart()
        hostStarted = true
        map?.onHostStart()
        demoController.resumeTicker()
    }
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (rideDisplayPreview != null) return
        setIntent(intent)
        if (intent.hasExtra("page")) {
            val requestedPage = intent.getIntExtra("page", R.string.devices)
            showPage(requestedPage.takeIf { it in SUPPORTED_PAGE_IDS } ?: R.string.devices)
        }
    }
    override fun onResume() {
        super.onResume(); resumed = true
        updateNavigation()
        client.observe(::render)
        loadGarageVehicles()
        loadRecordOnConnect()
        loadLatestSavedRide()
        client.diagnostics.deduplicateManagedCaptureFiles()
        app.music.sceneDidBecomeActive()
        app.music.refreshSessions()
        app.refreshPhoneAlarmAuthorization()
        syncSessionPermissionDenials()
        refreshLocationAuthorization()
        map?.onHostResume(); map?.refreshLocation(); camera?.setActive(page == R.string.camera); lighting?.setActive(page == R.string.lighting)
        permissionsPanel?.refresh()
        communityAccountPanel?.takeIf { page == R.string.setup_account_section }?.refresh()
        (panels[page] as? WatchesPanel)?.refresh()
        scanIfNeeded(); maintainForegroundWork()
    }
    override fun onPause() {
        resumed = false
        phoneDrive.leave(MobilePhoneDriveCancelReasonDto.SCENE_INACTIVE)
        map?.onHostPause()
        super.onPause()
    }
    override fun onStop() {
        app.music.sceneDidEnterBackground()
        client.observe(null); client.stopScan(); lighting?.setActive(false); camera?.setActive(false)
        if (page == R.string.devices) scanned = false
        demoController.pauseTicker()
        hostStarted = false; map?.onHostStop(); super.onStop()
    }
    @Deprecated("The capture picker uses the Activity document result contract")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == BLUETOOTH_ENABLE_REQUEST) {
            val pending = pendingBluetoothAction
            pendingBluetoothAction = null
            if (resultCode == RESULT_OK && client.hasPermissions() && client.isEnabled()) {
                bluetoothDeniedThisSession = false
                bluetoothEnableDeclinedThisSession = false
                pending?.invoke()
            } else {
                bluetoothEnableDeclinedThisSession = true
                picker.cancelPendingConnect()
            }
            render(latest)
            maintainForegroundWork()
            return
        }
        if (requestCode == RIDE_MEDIA_PICKER_REQUEST) {
            val callback = rideMediaResult
            rideMediaResult = null
            callback?.invoke(if (resultCode == RESULT_OK) data?.data else null)
            return
        }
        if (requestCode != 7401) return
        val callback = captureImageResult
        captureImageResult = null
        if (resultCode == RESULT_OK) {
            val images = data?.clipData?.let { clips -> (0 until clips.itemCount).map { clips.getItemAt(it).uri } }
                ?: listOfNotNull(data?.data)
            callback?.invoke(images)
        } else {
            callback?.invoke(emptyList())
        }
    }

    /** Opens the system photo picker without requesting broad media access. */
    internal fun pickRideMedia(mimeType: String, onPicked: (Uri?) -> Unit) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            onPicked(null)
            return
        }
        rideMediaResult = onPicked
        try {
            startActivityForResult(Intent(MediaStore.ACTION_PICK_IMAGES).apply {
                type = mimeType
            }, RIDE_MEDIA_PICKER_REQUEST)
        } catch (error: Exception) {
            Log.w(TAG, "Failed to launch ride media picker for $mimeType", error)
            rideMediaResult = null
            onPicked(null)
        }
    }

    override fun onDestroy() {
        refreshDisplayCard = null
        AndroidSideloadUpdateChecker.clearListener(sideloadUpdateListener)
        sideloadUpdateDialog?.dismiss()
        sideloadUpdateDialog = null
        captureImageResult = null
        rideMediaResult = null
        pendingBluetoothAction = null
        pendingLocationAction = null
        pendingNotificationAction = null
        app.phoneAlarms.clearPermissionPromptActivity(this)
        val wasDemoActive = ::demoController.isInitialized && demoController.isActive
        val hadDemoAlarmState = activeDemoAlarmState != null || activeDemoAlarmToken != null
        if (wasDemoActive || hadDemoAlarmState) {
            clearDemoAlarmState()
            restorePhoneAlarmsToRealSession(ignoreActivityState = true)
        }
        if (::demoController.isInitialized) {
            phoneDrive.leave()
            demoController.close()
        }
        observations.forEach { it.close() }; observations.clear()
        map?.onHostDestroy()
        panels.values.filterIsInstance<MusicPanel>().forEach { it.dispose() }
        panels.values.filterIsInstance<MusicSettingsPanel>().forEach { it.dispose() }
        phoneAlarms?.dispose()
        captures?.dispose()
        communityAccountPanel?.dispose()
        soundCloud?.dispose()
        pendingGarageCommands.clear()
        val recorder = garageSnapshotRecorder
        garageSnapshotRecorder = null
        if (recorder != null) {
            app.rides.withDatabase({ recorder.close() }) { result ->
                result.onFailure { Log.w(TAG, "Failed to close garage snapshot recorder", it) }
            }
        }
        onBackInvokedDispatcher.unregisterOnBackInvokedCallback(backCallback)
        super.onDestroy()
    }
    override fun onLowMemory() { super.onLowMemory(); map?.onHostLowMemory() }
    override fun onSaveInstanceState(outState: Bundle) {
        rideDisplayPreview?.let { preview ->
            writeRideDisplayEditState(outState, preview)
        }
        outState.putInt("page", page)
        (map?.saveUiState() ?: restoredMapUiState)?.let { outState.putBundle("map-ui", it) }
        outState.putBundle("picker-ui", picker.saveUiState())
        (pack?.saveUiState() ?: restoredPackUiState)?.let { outState.putBundle("pack-ui", it) }
        devicesReturnPage?.let { outState.putInt("devices-return", it) }
        outState.putBoolean("scan-stopped", scanStoppedByUser)
        outState.putBoolean(STATE_BLUETOOTH_DENIED_THIS_SESSION, bluetoothDeniedThisSession)
        outState.putBoolean(STATE_BLUETOOTH_ENABLE_DECLINED_THIS_SESSION, bluetoothEnableDeclinedThisSession)
        outState.putBoolean(STATE_LOCATION_DENIED_THIS_SESSION, locationDeniedThisSession)
        outState.putBoolean(STATE_BACKGROUND_LOCATION_DENIED_THIS_SESSION, backgroundLocationDeniedThisSession)
        outState.putBoolean(STATE_NOTIFICATIONS_DENIED_THIS_SESSION, notificationsDeniedThisSession)
        outState.putInt("watch-return", watchReturnPage)
        outState.putInt("alarm-return", alarmReturnPage)
        outState.putInt("music-return", musicReturnPage)
        outState.putInt("soundcloud-return", soundCloudReturnPage)
        rideDetailReturnPage?.let { outState.putInt("ride-detail-return", it) }
        outState.putString("more-search", moreSearchQuery)
        val currentMoreScroll = (panels[R.string.more] as? ScrollView)?.scrollY ?: moreScrollY
        outState.putInt("more-scroll", currentMoreScroll)
        outState.putString("more-focus", (panels[R.string.more]?.findFocus()?.tag as? String) ?: moreFocusTag)
        outState.putBundle("settings-ui", settings.saveUiState())
        super.onSaveInstanceState(outState)
    }

    private fun writeRideDisplayEditState(bundle: Bundle, preview: RideDisplayPreview) {
        bundle.putBoolean("ride-display-preview.present", true)
        bundle.putInt("ride-display-preview.return-page", preview.returnPage)
        bundle.putBoolean("ride-display-preview.demo", preview.isDemo)
        bundle.putString("ride-display-preview.device", preview.target.deviceIdentity)
        bundle.putString("ride-display-preview.identity-kind", preview.target.identityVehicleKind.name)
        bundle.putString("ride-display-preview.resolved-kind", preview.target.resolvedVehicleKind.name)
        writeRideDisplayPreferences(bundle, "ride-display-preview.draft", preview.draftPreferences)
        writeRideDisplayPreferences(bundle, "ride-display-preview.original", preview.originalPreferences)
        writeRideScenePreferences(bundle, "ride-display-preview.draft-scene", preview.draftScenePreferences)
        writeRideScenePreferences(bundle, "ride-display-preview.original-scene", preview.originalScenePreferences)
        val demoState = latestDemoState
        bundle.putString("ride-display-preview.demo-profile", (demoState?.profile ?: demoController.activeProfile())?.name)
        bundle.putLong("ride-display-preview.demo-elapsed", demoState?.frame?.elapsedMs?.toLong() ?: 0L)
        bundle.putBoolean("ride-display-preview.demo-parked", demoState?.parked == true)
        bundle.putBoolean("ride-display-preview.demo-dropout", demoState?.inDropout == true)
        demoController.activeDropoutWindow()?.let { window ->
            bundle.putLong("ride-display-preview.demo-dropout-start", window.startMs.toLong())
            bundle.putLong("ride-display-preview.demo-dropout-end", window.endMs.toLong())
        }
    }

    private fun readRideDisplayEditState(bundle: Bundle): RestoredRideDisplayEdit? {
        if (!bundle.getBoolean("ride-display-preview.present")) return null
        val returnPage = bundle.getInt("ride-display-preview.return-page", R.string.ride)
            .takeIf { it in SUPPORTED_PAGE_IDS } ?: R.string.ride
        val isDemo = bundle.getBoolean("ride-display-preview.demo")
        val targetDeviceIdentity = bundle.getString("ride-display-preview.device") ?: return null
        val targetIdentityVehicleKind = readBundleEnum<MobileVehicleKindDto>(bundle, "ride-display-preview.identity-kind") ?: return null
        val targetResolvedVehicleKind = readBundleEnum<MobileVehicleKindDto>(bundle, "ride-display-preview.resolved-kind") ?: return null
        val draftPreferences = readRideDisplayPreferences(bundle, "ride-display-preview.draft") ?: return null
        val originalPreferences = readRideDisplayPreferences(bundle, "ride-display-preview.original") ?: return null
        val draftScenePreferences = readRideScenePreferences(bundle, "ride-display-preview.draft-scene") ?: return null
        val originalScenePreferences = readRideScenePreferences(bundle, "ride-display-preview.original-scene") ?: return null
        val demoProfile = bundle.getString("ride-display-preview.demo-profile")?.let { name ->
            runCatching { MobileDemoVehicleProfileDto.valueOf(name) }.getOrNull()
        }
        if (isDemo && demoProfile == null) return null
        val demoInDropout = bundle.getBoolean("ride-display-preview.demo-dropout")
        val dropoutStartMs = bundle.getLong("ride-display-preview.demo-dropout-start", -1L)
        val dropoutEndMs = bundle.getLong("ride-display-preview.demo-dropout-end", -1L)
        val demoDropoutWindow = if (demoInDropout && dropoutStartMs >= 0L && dropoutEndMs > dropoutStartMs) {
            DemoModeController.DropoutWindow(dropoutStartMs.toULong(), dropoutEndMs.toULong())
        } else {
            null
        }
        return RestoredRideDisplayEdit(
            returnPage = returnPage,
            isDemo = isDemo,
            targetDeviceIdentity = targetDeviceIdentity,
            targetIdentityVehicleKind = targetIdentityVehicleKind,
            targetResolvedVehicleKind = targetResolvedVehicleKind,
            draftPreferences = draftPreferences,
            originalPreferences = originalPreferences,
            draftScenePreferences = draftScenePreferences,
            originalScenePreferences = originalScenePreferences,
            demoProfile = demoProfile,
            demoElapsedMs = bundle.getLong("ride-display-preview.demo-elapsed", 0L).coerceAtLeast(0L).toULong(),
            demoParked = bundle.getBoolean("ride-display-preview.demo-parked"),
            demoInDropout = demoInDropout,
            demoDropoutWindow = demoDropoutWindow,
        )
    }

    private fun writeRideDisplayPreferences(
        bundle: Bundle,
        key: String,
        preferences: MobileRideDisplayPreferencesDto,
    ) {
        bundle.putString("$key.face", preferences.faceStyle.name)
        bundle.putString("$key.palette", preferences.palette.name)
        bundle.putStringArray("$key.tiles", preferences.tiles.map { it.name }.toTypedArray())
        bundle.putBoolean("$key.session-strip", preferences.showSessionStrip)
        bundle.putBoolean("$key.estimated-range", preferences.showEstimatedRange)
        bundle.putBoolean("$key.metric", preferences.useMetricUnits)
        bundle.putInt("$key.alarm", preferences.alarmHeadroomPermille.toInt())
    }

    private fun readRideDisplayPreferences(bundle: Bundle, key: String): MobileRideDisplayPreferencesDto? {
        val faceStyle = readBundleEnum<MobileRideFaceStyleDto>(bundle, "$key.face") ?: return null
        val palette = readBundleEnum<MobileRidePaletteDto>(bundle, "$key.palette") ?: return null
        if (!bundle.containsKey("$key.tiles")) return null
        val tiles = bundle.getStringArray("$key.tiles").orEmpty().mapNotNull { name ->
            runCatching { MobileRideTelemetryTileKindDto.valueOf(name) }.getOrNull()
        }
        return MobileRideDisplayPreferencesDto(
            faceStyle = faceStyle,
            palette = palette,
            tiles = tiles,
            showSessionStrip = bundle.getBoolean("$key.session-strip"),
            showEstimatedRange = bundle.getBoolean("$key.estimated-range"),
            useMetricUnits = bundle.getBoolean("$key.metric"),
            alarmHeadroomPermille = bundle.getInt("$key.alarm").coerceIn(0, UShort.MAX_VALUE.toInt()).toUShort(),
        )
    }

    private fun writeRideScenePreferences(
        bundle: Bundle,
        key: String,
        preferences: MobileHorizonScenePreferencesDto,
    ) {
        bundle.putString("$key.season", preferences.season.name)
        bundle.putString("$key.sky", preferences.skyTime.name)
    }

    private fun readRideScenePreferences(bundle: Bundle, key: String): MobileHorizonScenePreferencesDto? {
        val season = readBundleEnum<MobileHorizonSeasonDto>(bundle, "$key.season") ?: return null
        val skyTime = readBundleEnum<MobileHorizonSkyTimeDto>(bundle, "$key.sky") ?: return null
        return MobileHorizonScenePreferencesDto(season, skyTime)
    }

    private inline fun <reified T : Enum<T>> readBundleEnum(bundle: Bundle, key: String): T? =
        bundle.getString(key)?.let { name -> runCatching { enumValueOf<T>(name) }.getOrNull() }

    private fun restoreRideDisplayEditIfSaved() {
        val edit = pendingRestoredRideDisplayEdit ?: return
        if (edit.isDemo) {
            val profile = edit.demoProfile ?: return
            pendingRestoredRideDisplayEdit = null
            demoController.start(profile)
            demoController.pauseTicker()
            demoController.stepTo(edit.demoElapsedMs)
            if (edit.demoParked) demoController.setParked(true)
            if (edit.demoInDropout) {
                edit.demoDropoutWindow?.let(demoController::restoreDropout)
                    ?: demoController.restoreDropoutAtCurrentTime()
            }
            val target = activeDisplayVehicle()
            if (target.identityVehicleKind != edit.targetIdentityVehicleKind ||
                target.resolvedVehicleKind != edit.targetResolvedVehicleKind
            ) {
                exitDemoMode()
                return
            }
            ride.applyDisplayPreferences(edit.originalPreferences)
            ride.applyScenePreferences(edit.originalScenePreferences)
            demoController.stepBy(0uL)
            showPage(resolveSessionReturnPage(edit.returnPage))
            openRideDisplaySettingsFor(
                target = target,
                draftPreferences = edit.draftPreferences,
                originalPreferences = edit.originalPreferences,
                draftScenePreferences = edit.draftScenePreferences,
                originalScenePreferences = edit.originalScenePreferences,
                demoActive = true,
            )
            return
        }

        val target = activeDisplayVehicle()
        val current = activePresentation()
        if (target.deviceIdentity != edit.targetDeviceIdentity) {
            if (current.session?.identity != null || current.selectedVehicleIdentifier != null) {
                pendingRestoredRideDisplayEdit = null
            }
            return
        }
        if (!isVerifiedConnection(current)) return
        if (target.identityVehicleKind != edit.targetIdentityVehicleKind ||
            target.resolvedVehicleKind != edit.targetResolvedVehicleKind
        ) {
            pendingRestoredRideDisplayEdit = null
            return
        }
        pendingRestoredRideDisplayEdit = null
        if (!ride.applyDisplayPreferences(edit.originalPreferences, target.deviceIdentity, target.resolvedVehicleKind)) return
        ride.applyScenePreferences(edit.originalScenePreferences, target.deviceIdentity)
        syncDisplayUnits()
        showPage(resolveSessionReturnPage(edit.returnPage))
        openRideDisplaySettingsFor(
            target = target,
            draftPreferences = edit.draftPreferences,
            originalPreferences = edit.originalPreferences,
            draftScenePreferences = edit.draftScenePreferences,
            originalScenePreferences = edit.originalScenePreferences,
            demoActive = false,
        )
    }
    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grants: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grants)
        if (requestCode == NOTIFICATION_PERMISSION) {
            val pending = pendingNotificationAction
            pendingNotificationAction = null
            val granted = hasNotificationPermission()
            notificationsDeniedThisSession = !granted
            if (granted) {
                app.refreshPhoneAlarmAuthorization()
                pending?.invoke()
            } else {
                app.phoneAlarms.clearPendingEnable()
            }
        }
        if (requestCode == BLUETOOTH_PERMISSION) {
            val pending = pendingBluetoothAction
            pendingBluetoothAction = null
            if (client.hasPermissions()) {
                bluetoothDeniedThisSession = false
                if (client.isEnabled()) {
                    bluetoothEnableDeclinedThisSession = false
                    pending?.invoke()
                } else if (pending != null && !bluetoothEnableDeclinedThisSession) {
                    ensureBluetoothReadyForAction(explicitRetry = false, action = pending)
                } else {
                    picker.cancelPendingConnect()
                }
            } else {
                bluetoothDeniedThisSession = true
                picker.cancelPendingConnect()
            }
        }
        if (requestCode == LOCATION_PERMISSION) {
            val pending = pendingLocationAction
            pendingLocationAction = null
            val granted = grants.any { it == PackageManager.PERMISSION_GRANTED } || hasLocationPermission()
            if (granted) {
                locationDeniedThisSession = false
                app.locations.refreshEnvironment()
                map?.onLocationPermissionStateChanged(deniedThisSession = false, permanentlyDenied = false)
                map?.refreshLocation()
                pending?.invoke()
            } else {
                locationDeniedThisSession = true
                app.locations.setAuthorizationEvidence(MobileRideMapLocationAuthorizationDto.DENIED)
                map?.onLocationPermissionStateChanged(
                    deniedThisSession = true,
                    permanentlyDenied = isLocationPermissionPermanentlyDenied(),
                )
            }
        }
        if (requestCode == BACKGROUND_LOCATION_PERMISSION) {
            val granted = Build.VERSION.SDK_INT < Build.VERSION_CODES.Q ||
                checkSelfPermission(Manifest.permission.ACCESS_BACKGROUND_LOCATION) == PackageManager.PERMISSION_GRANTED
            backgroundLocationDeniedThisSession = !granted
            app.locations.refreshEnvironment()
            map?.refreshLocation()
        }
        permissionsPanel?.refresh()
        render(latest); maintainForegroundWork()
    }

    private fun launchExternalIntent(
        intent: Intent,
        logContext: String,
        failureMessage: String,
        onFailure: () -> Unit = {},
    ) {
        try {
            startActivity(intent)
        } catch (error: ActivityNotFoundException) {
            Log.w(TAG, "No activity found for $logContext", error)
            Toast.makeText(this, failureMessage, Toast.LENGTH_LONG).show()
            onFailure()
        } catch (error: SecurityException) {
            Log.w(TAG, "Security error launching $logContext", error)
            Toast.makeText(this, failureMessage, Toast.LENGTH_LONG).show()
            onFailure()
        }
    }

    private fun showSideloadUpdateDialog(update: AndroidSideloadUpdateChecker.SideloadUpdateAvailable) {
        if (isFinishing || isDestroyed) return
        sideloadUpdateDialog?.dismiss()
        val uploadedAt = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT, Locale.getDefault())
            .format(Date(update.lastModifiedMs))
        val message = update.contentLengthBytes?.let { bytes ->
            getString(
                R.string.sideload_update_message,
                uploadedAt,
                Formatter.formatShortFileSize(this, bytes),
            )
        } ?: getString(R.string.sideload_update_message_no_size, uploadedAt)
        val dialog = AlertDialog.Builder(this)
            .setTitle(R.string.sideload_update_title)
            .setMessage(message)
            .setPositiveButton(R.string.sideload_update_download) { _, _ ->
                launchExternalIntent(
                    Intent(Intent.ACTION_VIEW, Uri.parse(update.downloadUrl)),
                    "sideload update download",
                    getString(R.string.sideload_update_open_failed),
                )
            }
            .setNegativeButton(R.string.sideload_update_skip) { _, _ ->
                AndroidSideloadUpdateChecker.dismiss(this, update.versionToken)
            }
            .setCancelable(true)
            .create()
        dialog.setOnDismissListener {
            if (sideloadUpdateDialog === dialog) sideloadUpdateDialog = null
        }
        sideloadUpdateDialog = dialog
        dialog.show()
        HorizonScreenChrome.styleDialog(this, dialog)
    }

    private fun openAppSettings() = launchExternalIntent(
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")),
        "app settings",
        "Could not open Android settings.",
    )

    private fun openNotificationSettings() = launchExternalIntent(
        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
            .putExtra(Settings.EXTRA_APP_PACKAGE, packageName),
        "notification settings",
        "Could not open notification settings.",
    )

    private fun hasNotificationPermission(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun areSystemNotificationsEnabled(): Boolean =
        getSystemService(NotificationManager::class.java)?.areNotificationsEnabled() != false

    private fun isNotificationPermissionPermanentlyDenied(): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            !hasNotificationPermission() &&
            preferences.getBoolean(NOTIFICATIONS_ASKED_KEY, false) &&
            !shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)

    private fun showNotificationSettingsDialog(
        titleRes: Int = R.string.more_permission_notifications,
        messageRes: Int = R.string.phone_alarm_notifications_required,
    ) {
        if (isFinishing || isDestroyed) return
        HorizonScreenChrome.showStyledDialog(
            this,
            AlertDialog.Builder(this)
                .setTitle(titleRes)
                .setMessage(messageRes)
                .setPositiveButton(R.string.picker_open_settings) { _, _ -> openNotificationSettings() }
                .setNegativeButton(R.string.cancel, null),
        )
    }

    private fun isBluetoothPermissionPermanentlyDenied(): Boolean =
        preferences.getBoolean(BLUETOOTH_ASKED_KEY, false) &&
            !shouldShowRequestPermissionRationale(Manifest.permission.BLUETOOTH_SCAN) &&
            !shouldShowRequestPermissionRationale(Manifest.permission.BLUETOOTH_CONNECT)

    private fun isLocationPermissionPermanentlyDenied(): Boolean =
        preferences.getBoolean(LOCATION_ASKED_KEY, false) &&
            !shouldShowRequestPermissionRationale(Manifest.permission.ACCESS_FINE_LOCATION) &&
            !shouldShowRequestPermissionRationale(Manifest.permission.ACCESS_COARSE_LOCATION)

    private fun showPermissionSettingsDialog(titleRes: Int, messageRes: Int) {
        if (isFinishing || isDestroyed) return
        HorizonScreenChrome.showStyledDialog(
            this,
            AlertDialog.Builder(this)
                .setTitle(titleRes)
                .setMessage(messageRes)
                .setPositiveButton(R.string.picker_open_settings) { _, _ -> openAppSettings() }
                .setNegativeButton(R.string.cancel, null),
        )
    }

    private fun syncSessionPermissionDenials() {
        if (client.hasPermissions()) bluetoothDeniedThisSession = false
        if (client.isEnabled()) bluetoothEnableDeclinedThisSession = false
        if (hasLocationPermission()) locationDeniedThisSession = false
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q ||
            checkSelfPermission(Manifest.permission.ACCESS_BACKGROUND_LOCATION) == PackageManager.PERMISSION_GRANTED
        ) {
            backgroundLocationDeniedThisSession = false
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        ) {
            notificationsDeniedThisSession = false
        }
    }

    private fun ensureBluetoothReadyForAction(
        explicitRetry: Boolean = false,
        onPermanentlyDenied: () -> Unit = {
            showPermissionSettingsDialog(
                R.string.more_permission_bluetooth,
                R.string.picker_status_permission_denied,
            )
        },
        action: () -> Unit,
    ) {
        when {
            !client.hasPermissions() -> {
                if (isBluetoothPermissionPermanentlyDenied()) {
                    pendingBluetoothAction = null
                    picker.cancelPendingConnect()
                    render(latest)
                    onPermanentlyDenied()
                    return
                }
                if (!explicitRetry && bluetoothDeniedThisSession) {
                    pendingBluetoothAction = null
                    picker.cancelPendingConnect()
                    render(latest)
                    return
                }
                pendingBluetoothAction = action
                preferences.edit().putBoolean(BLUETOOTH_ASKED_KEY, true).apply()
                requestPermissions(
                    arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT),
                    BLUETOOTH_PERMISSION,
                )
            }
            !client.isEnabled() -> {
                bluetoothDeniedThisSession = false
                if (!explicitRetry && bluetoothEnableDeclinedThisSession) {
                    pendingBluetoothAction = null
                    picker.cancelPendingConnect()
                    render(latest)
                    return
                }
                pendingBluetoothAction = action
                try {
                    startActivityForResult(
                        Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE),
                        BLUETOOTH_ENABLE_REQUEST,
                    )
                } catch (error: ActivityNotFoundException) {
                    Log.w(TAG, "No activity found for Bluetooth enable prompt", error)
                    pendingBluetoothAction = null
                    picker.cancelPendingConnect()
                    Toast.makeText(this, "Could not open Bluetooth settings.", Toast.LENGTH_LONG).show()
                } catch (error: SecurityException) {
                    Log.w(TAG, "Security error launching Bluetooth enable prompt", error)
                    pendingBluetoothAction = null
                    picker.cancelPendingConnect()
                    Toast.makeText(this, "Could not open Bluetooth settings.", Toast.LENGTH_LONG).show()
                }
            }
            else -> {
                bluetoothDeniedThisSession = false
                bluetoothEnableDeclinedThisSession = false
                pendingBluetoothAction = null
                action()
            }
        }
    }

    private fun scanOrRequestPermission(explicitRetry: Boolean = false) {
        ensureBluetoothReadyForAction(explicitRetry = explicitRetry) {
            when {
                page == R.string.lighting -> app.lighting.resume()
                latest.scanning -> {
                    scanStoppedByUser = true
                    client.stopScan()
                }
                else -> {
                    scanStoppedByUser = false
                    scanned = true
                    client.scan()
                }
            }
        }
    }
    private fun ensureLocationReadyForAction(
        explicitRetry: Boolean = false,
        onPermanentlyDenied: () -> Unit = {
            showPermissionSettingsDialog(
                R.string.more_permission_location,
                R.string.more_permissions_summary,
            )
        },
        action: () -> Unit,
    ) {
        if (hasLocationPermission()) {
            locationDeniedThisSession = false
            pendingLocationAction = null
            action()
            return
        }
        if (isLocationPermissionPermanentlyDenied()) {
            pendingLocationAction = null
            app.locations.setAuthorizationEvidence(MobileRideMapLocationAuthorizationDto.DENIED)
            map?.onLocationPermissionStateChanged(
                deniedThisSession = locationDeniedThisSession,
                permanentlyDenied = true,
            )
            if (explicitRetry) onPermanentlyDenied()
            return
        }
        if (!explicitRetry && locationDeniedThisSession) {
            pendingLocationAction = null
            app.locations.setAuthorizationEvidence(MobileRideMapLocationAuthorizationDto.DENIED)
            map?.onLocationPermissionStateChanged(
                deniedThisSession = true,
                permanentlyDenied = false,
            )
            return
        }
        pendingLocationAction = action
        preferences.edit().putBoolean(LOCATION_ASKED_KEY, true).apply()
        requestPermissions(
            arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION),
            LOCATION_PERMISSION,
        )
    }

    private fun requestLocation(
        explicitRetry: Boolean = false,
        allowBackgroundUpgrade: Boolean = false,
    ) {
        if (!hasLocationPermission()) {
            ensureLocationReadyForAction(explicitRetry = explicitRetry) {
                app.locations.refreshEnvironment()
                map?.refreshLocation()
                maintainForegroundWork()
            }
            return
        }
        locationDeniedThisSession = false
        pendingLocationAction = null
        if (allowBackgroundUpgrade &&
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
            checkSelfPermission(Manifest.permission.ACCESS_BACKGROUND_LOCATION) != PackageManager.PERMISSION_GRANTED
        ) {
            if (!explicitRetry && backgroundLocationDeniedThisSession) {
                return
            }
            if (preferences.getBoolean(BACKGROUND_LOCATION_ASKED_KEY, false) &&
                !shouldShowRequestPermissionRationale(Manifest.permission.ACCESS_BACKGROUND_LOCATION)
            ) {
                if (explicitRetry) {
                    showPermissionSettingsDialog(
                        R.string.more_permission_location,
                        R.string.more_permissions_summary,
                    )
                }
                return
            }
            preferences.edit().putBoolean(BACKGROUND_LOCATION_ASKED_KEY, true).apply()
            requestPermissions(arrayOf(Manifest.permission.ACCESS_BACKGROUND_LOCATION), BACKGROUND_LOCATION_PERMISSION)
            return
        }
        app.locations.refreshEnvironment(); map?.refreshLocation(); maintainForegroundWork()
    }
    private fun ensureNotificationsReadyForAction(
        explicitRetry: Boolean = false,
        onPermanentlyDenied: () -> Unit = { showNotificationSettingsDialog() },
        action: () -> Unit = {},
    ): Boolean {
        if (!hasNotificationPermission()) {
            if (isNotificationPermissionPermanentlyDenied()) {
                pendingNotificationAction = null
                if (explicitRetry) onPermanentlyDenied()
                return false
            }
            if (!explicitRetry && notificationsDeniedThisSession) {
                pendingNotificationAction = null
                return false
            }
            pendingNotificationAction = action
            preferences.edit().putBoolean(NOTIFICATIONS_ASKED_KEY, true).apply()
            app.phoneAlarms.notePermissionRequestStarted()
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), NOTIFICATION_PERMISSION)
            return true
        }
        notificationsDeniedThisSession = false
        if (!areSystemNotificationsEnabled()) {
            pendingNotificationAction = null
            if (explicitRetry) onPermanentlyDenied()
            return false
        }
        pendingNotificationAction = null
        action()
        return false
    }

    private fun requestNotifications(explicitRetry: Boolean = false): Boolean =
        ensureNotificationsReadyForAction(
            explicitRetry = explicitRetry,
            onPermanentlyDenied = {},
        )
    private fun maintainForegroundWork() {
        if (!resumed) return
        if (!app.rideServiceActive) RideForegroundService.startForCurrentWork(this)
    }

    private fun activePresentation(): BlePresentation = latestDemoState?.presentation ?: latest

    private fun isVerifiedConnection(value: BlePresentation = latest): Boolean =
        value.session?.connection?.let {
            it.token != null && it.readiness == MobileConnectionReadinessDto.VERIFIED
        } == true

    /** Also consumed by deterministic instrumentation using the real Rust capture replay. */
    internal fun render(value: BlePresentation) {
        val hadConnection = isVerifiedConnection(latest)
        val startedScan = !wasScanning && value.scanning
        wasScanning = value.scanning
        if (startedScan) {
            autoConnectAttemptedId = null
        }
        latest = value
        val active = activePresentation()
        app.existingLighting?.selectVehicle(active.selectedVehicleIdentifier ?: active.session?.connection?.token?.platformIdentifier)
        val connected = isVerifiedConnection(value)
        if (connected && demoController.isActive) {
            closeRideDisplayPreview(reopenSettings = false)
            demoController.stop()
        }
        refreshDisplayCard?.invoke()
        val demoActive = demoController.isActive
        if (rideDisplayPreview != null && !isRideDisplayPreviewTargetActive(rideDisplayPreview!!)) {
            closeRideDisplayPreview(reopenSettings = false, restoreBeforeTargetChange = true)
        }
        if (!demoActive) {
            if (!hadConnection && connected && page == R.string.devices) showPage(R.string.ride)
            if (hadConnection && !connected && (page == R.string.ride || page == R.string.configuration || page == R.string.pack || page == R.string.vesc_debug)) {
                devicesReturnPage = null
                showPage(R.string.devices)
            }
            if (!connected && page == R.string.ride && value.phase == NativePhase.IDLE) {
                devicesReturnPage = null
                showPage(R.string.devices)
            }
            navigation[R.string.devices]?.visibility = if (connected) View.GONE else View.VISIBLE
            navigation[R.string.ride]?.visibility = if (connected) View.VISIBLE else View.GONE
            navigation[R.string.configuration]?.visibility = if (connected) View.VISIBLE else View.GONE
            val displayVehicle = activeDisplayVehicle(value)
            val hasTargetVehicle = (value.session?.connection?.token?.platformIdentifier ?: value.selectedVehicleIdentifier) != null
            val nextDisplayVehicle = if (hasTargetVehicle) displayVehicle else null
            if (nextDisplayVehicle != loadedDisplayVehicle && nextDisplayVehicle != failedDisplayVehicle) {
                loadedDisplayVehicle = nextDisplayVehicle
                failedDisplayVehicle = null
                if (hasTargetVehicle) {
                    ride.loadDisplayPreferences(app, displayVehicle.deviceIdentity, displayVehicle.resolvedVehicleKind) {
                        if (loadedDisplayVehicle == nextDisplayVehicle) {
                            loadedDisplayVehicle = null
                            failedDisplayVehicle = nextDisplayVehicle
                        }
                    }
                } else {
                    ride.resetDisplayPreferences(displayVehicle.resolvedVehicleKind)
                }
            }
            ride.render(value, value.chargeEstimate, activeVehicleNickname(value))
            persistGarageSnapshotIfNeeded(value)
            // Hidden panels are rendered when their page is shown, not at telemetry rate.
            if (page == R.string.configuration) {
                settings.render(value.settings)
                renderTuneContext(value)
            }
            if (page == R.string.pack) pack?.render(value)
            if (page == R.string.vesc_debug) debug?.render(value)
            phoneAlarms?.setBalanceVehicleSupported(phoneAlarmSupportsBalance(value))
        } else {
            navigation[R.string.devices]?.visibility = View.GONE
            navigation[R.string.ride]?.visibility = View.VISIBLE
            navigation[R.string.configuration]?.visibility = View.VISIBLE
        }
        syncDisplayUnits()
        picker.render(value, client.hasPermissions(), client.isEnabled(), scanned)
        moreHeader?.updateSubtitle(moreHeaderSubtitle(active))
        updateNavigation()
        if (initialPageReady) restoreRideDisplayEditIfSaved()
        attemptStoredDeviceAutoConnect(value)
        if (resumed) maintainForegroundWork()
    }

    private fun activeVehicleNickname(value: BlePresentation = activePresentation()): String? {
        if (demoController.isActive || !isVerifiedConnection(value)) return null
        val id = value.session?.connection?.token?.platformIdentifier
            ?: value.selectedVehicleIdentifier
            ?: return null
        return garageVehiclesById[id]?.nickname?.trim()?.takeIf(String::isNotBlank)
    }

    internal fun startDemoMode(profile: MobileDemoVehicleProfileDto) {
        closeRideDisplayPreview(reopenSettings = false)
        demoController.start(profile)
        showPage(R.string.ride)
    }

    internal fun exitDemoMode() {
        closeRideDisplayPreview(reopenSettings = false)
        demoController.stop()
    }

    internal fun demoControllerForTest(): DemoModeController = demoController

    private fun onDemoStateChanged(state: DemoDashboardState?) {
        if (isFinishing || isDestroyed) return
        if (state == null) {
            closeRideDisplayPreview(reopenSettings = false, restoreExitedDemo = true)
        } else {
            val preview = rideDisplayPreview
            if (preview != null && (!preview.isDemo || activeDisplayVehicle(state.presentation) != preview.target)) {
                closeRideDisplayPreview(reopenSettings = false, restoreBeforeTargetChange = true)
            }
        }
        latestDemoState = state
        refreshDisplayCard?.invoke()
        if (state != null) {
            navigation[R.string.devices]?.visibility = View.GONE
            navigation[R.string.ride]?.visibility = View.VISIBLE
            navigation[R.string.configuration]?.visibility = View.VISIBLE
            ride.renderDemo(state)
            settings.render(state.presentation.settings)
            renderTuneContext(state.presentation)
            pack?.render(state.presentation)
            debug?.render(state.presentation)
            phoneAlarms?.setBalanceVehicleSupported(phoneAlarmSupportsBalance(state.presentation))
            syncDisplayUnits()
            val demoToken = state.presentation.session?.connection?.token
            if (demoToken != null) {
                if (demoToken != activeDemoAlarmToken || activeDemoAlarmState == null) {
                    val nextState = demoController.sessionState()
                    val previousState = activeDemoAlarmState
                    activeDemoAlarmToken = demoToken
                    activeDemoAlarmState = nextState
                    if (previousState != null && previousState !== nextState) {
                        try {
                            previousState.close()
                        } catch (error: Exception) {
                            Log.w(TAG, "Failed to close replaced demo phone alarm session state", error)
                        }
                    }
                }
                activeDemoAlarmState?.let { alarmState ->
                    app.phoneAlarms.onSessionObservation(state.presentation, alarmState)
                }
            }
            updateNavigation()
            moreHeader?.updateSubtitle(moreHeaderSubtitle(state.presentation))
        } else {
            clearDemoAlarmState()
            restorePhoneAlarmsToRealSession(ignoreActivityState = false)
            loadedDisplayVehicle = null
            failedDisplayVehicle = null
            val connected = isVerifiedConnection(latest)
            if (!connected && latest.selectedVehicleIdentifier == null) {
                ride.resetDisplayPreferences()
            }
            navigation[R.string.devices]?.visibility = if (connected) View.GONE else View.VISIBLE
            navigation[R.string.ride]?.visibility = if (connected) View.VISIBLE else View.GONE
            navigation[R.string.configuration]?.visibility = if (connected) View.VISIBLE else View.GONE
            render(latest)
            if (!connected && page in DEMO_SESSION_PAGES) {
                devicesReturnPage = null
                showPage(R.string.devices)
            } else {
                updateNavigation()
            }
        }
    }
    private fun clearDemoAlarmState() {
        activeDemoAlarmToken = null
        val previous = activeDemoAlarmState
        activeDemoAlarmState = null
        if (previous != null) {
            try {
                previous.close()
            } catch (error: Exception) {
                Log.w(TAG, "Failed to close demo phone alarm session state", error)
            }
        }
    }

    private fun restorePhoneAlarmsToRealSession(ignoreActivityState: Boolean) {
        val snapshot = latest
        app.rides.withDatabase({ app.sessionStateForNativeOwner() }) { result ->
            result.onFailure { Log.w(TAG, "Failed to refresh alarm session state after demo exit", it) }
            result.getOrNull()?.let { realState ->
                if (ignoreActivityState) {
                    app.phoneAlarms.onSessionObservation(app.bluetooth.latestPresentation, realState)
                } else if (!demoController.isActive && !isFinishing && !isDestroyed) {
                    app.phoneAlarms.onSessionObservation(snapshot, realState)
                }
            }
        }
    }

    private fun applyGarageVehicles(vehicles: List<MobileGarageVehicleDto>) {
        if (isFinishing || isDestroyed) return
        garageVehicles = vehicles
        garageVehiclesById = vehicles.associateBy { it.platformIdentifier }
        picker.setGarageVehicles(vehicles)
        if (!demoController.isActive) {
            renderTuneContext(latest)
            ride.render(latest, latest.chargeEstimate, activeVehicleNickname(latest))
            moreHeader?.updateSubtitle(moreHeaderSubtitle(latest))
        }
        attemptStoredDeviceAutoConnect(latest)
    }

    private fun attemptStoredDeviceAutoConnect(value: BlePresentation = latest) {
        if (!autoConnectEnabled || !permitsAutoConnect) return
        if (demoController.isActive) return
        if (!client.hasPermissions() || !client.isEnabled()) return
        val readiness = value.session?.connection?.readiness
        val connected = readiness == MobileConnectionReadinessDto.VERIFIED
        val connecting = readiness == MobileConnectionReadinessDto.PENDING ||
            (readiness == null && value.phase != NativePhase.IDLE)
        if (connected || connecting) return
        val hero = garageVehicles.firstOrNull() ?: return
        val heroId = hero.platformIdentifier
        if (autoConnectAttemptedId?.equals(heroId, ignoreCase = true) == true) return
        val matched = value.devices.firstOrNull { it.id.equals(heroId, ignoreCase = true) } ?: return
        autoConnectAttemptedId = matched.id
        client.connect(matched.id)
    }

    private fun hasLocationPermission(): Boolean =
        checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
            checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED

    private fun refreshLocationAuthorization() {
        if (hasLocationPermission()) {
            app.locations.refreshEnvironment()
            map?.onLocationPermissionStateChanged(deniedThisSession = false, permanentlyDenied = false)
        } else {
            app.locations.setAuthorizationEvidence(
                if (preferences.getBoolean(LOCATION_ASKED_KEY, false))
                    MobileRideMapLocationAuthorizationDto.DENIED
                else MobileRideMapLocationAuthorizationDto.NOT_DETERMINED,
            )
        }
    }

    private fun applyRecordOnConnectState(enabled: Boolean?, busy: Boolean = false) {
        recordOnConnectEnabled = enabled
        recordOnConnectBusy = busy
        settings.bindRecordOnConnect(enabled, busy)
        phonePreferences?.setRecordOnConnect(enabled, busy)
        picker.setRecordOnConnect(enabled, busy)
    }

    private fun toggleRecordOnConnect(enabled: Boolean, done: (Result<Unit>) -> Unit = {}) {
        val previous = recordOnConnectEnabled
        applyRecordOnConnectState(enabled, busy = true)
        app.rides.withCore({ core ->
            core.setRideAutostartEnabled(enabled)
            core.rideAutostartEnabled()
        }) { result ->
            if (!isFinishing && !isDestroyed) {
                result.fold(
                    onSuccess = { persisted -> applyRecordOnConnectState(persisted, busy = false) },
                    onFailure = {
                        Log.w(TAG, "Failed to update ride autostart preference", it)
                        applyRecordOnConnectState(previous, busy = false)
                        Toast.makeText(this, "Couldn’t save recording preference. Try again.", Toast.LENGTH_LONG).show()
                    },
                )
            }
            done(result.map { })
        }
    }

    private fun loadRecordOnConnect() {
        app.rides.withCore({ it.rideAutostartEnabled() }) { result ->
            result.onFailure { Log.w(TAG, "Failed to load ride autostart preference", it) }
            if (isFinishing || isDestroyed) return@withCore
            applyRecordOnConnectState(result.getOrNull(), busy = false)
        }
    }

    private fun loadLatestSavedRide() {
        app.rides.withDatabase({ db ->
            val filter = MobileRideHistoryFilterDto(
                createdAfterMilliseconds = null,
                vehicleIdentity = null,
                searchText = null,
                includeShortRides = false,
                createdBeforeExclusiveMilliseconds = null,
            )
            db.listRidesFiltered(null, filter, 1u).rides.firstOrNull()
        }) { result ->
            result.onFailure { Log.w(TAG, "Failed to load latest saved ride", it) }
            if (isFinishing || isDestroyed) return@withDatabase
            picker.setLastSavedRide(result.getOrNull())
        }
    }

    private fun openLastSavedRide(rideRecord: MobileRideRecordDto) {
        rideDetailReturnPage = page
        showPageInternal(R.string.map, allowSoundCloudRedirect = true, skipMapLocationPrompt = true)
        val mapPanel = map ?: return
        while (mapPanel.handleBack()) {}
        mapPanel.openSavedRideDetail(rideRecord)
    }

    private fun tuneDisplaySummary(): String {
        val prefs = ride.currentDisplayPreferences()
        val face = when (prefs.faceStyle) {
            MobileRideFaceStyleDto.HORIZON -> getString(R.string.ride_face_horizon)
        }
        val alarmPct = ((prefs.alarmHeadroomPermille.toInt() + 5) / 10).coerceIn(5, 50)
        val mode = mobileHorizonRideMode(activeDisplayVehicle().resolvedVehicleKind)
        val instrumentSummary = when (mode) {
            MobileHorizonRideModeDto.BALANCE -> "$alarmPct% marker"
            MobileHorizonRideModeDto.DRIVE -> getString(R.string.ride_horizon_power_flow)
            MobileHorizonRideModeDto.UNAVAILABLE -> getString(R.string.ride_horizon_instrument_unavailable)
        }
        return "$face · $instrumentSummary"
    }

    private fun renderTuneContext(value: BlePresentation = activePresentation()) {
        settings.renderTuneContext(
            presentation = value,
            vehicleNickname = activeVehicleNickname(value),
            phoneAlarmPreferences = app.phoneAlarms.currentPresentation().preferences,
            rideDisplaySummary = tuneDisplaySummary(),
        )
    }

    private fun loadGarageVehicles() {
        app.rides.withDatabase({ it.listGarageVehicles() }) { result ->
            result.fold(
                onSuccess = { vehicles ->
                    applyGarageVehicles(vehicles)
                    scanIfNeeded()
                },
                onFailure = { error ->
                    Log.w(TAG, "Failed to load garage vehicles", error)
                    if (!isFinishing && !isDestroyed) {
                        Toast.makeText(this, "Could not load saved vehicles.", Toast.LENGTH_LONG).show()
                    }
                },
            )
        }
    }

    private fun renameGarageVehicle(platformIdentifier: String, nickname: String?) {
        app.rides.withDatabase({ db ->
            db.renameGarageVehicle(platformIdentifier, nickname)
            db.listGarageVehicles()
        }) { result ->
            result.fold(
                onSuccess = ::applyGarageVehicles,
                onFailure = { error ->
                    Log.w(TAG, "Failed to rename garage vehicle $platformIdentifier", error)
                    if (!isFinishing && !isDestroyed) {
                        Toast.makeText(this, "Could not rename this vehicle.", Toast.LENGTH_LONG).show()
                    }
                },
            )
        }
    }

    private fun removeGarageVehicle(platformIdentifier: String) {
        app.rides.withDatabase({ db ->
            db.removeGarageVehicle(platformIdentifier)
            db.listGarageVehicles()
        }) { result ->
            result.fold(
                onSuccess = ::applyGarageVehicles,
                onFailure = { error ->
                    Log.w(TAG, "Failed to remove garage vehicle $platformIdentifier", error)
                    if (!isFinishing && !isDestroyed) {
                        Toast.makeText(this, "Could not remove this vehicle.", Toast.LENGTH_LONG).show()
                    }
                },
            )
        }
    }

    private fun persistGarageSnapshotIfNeeded(value: BlePresentation) {
        val nowWallMs = System.currentTimeMillis().coerceAtLeast(0L).toULong()
        val nowMonotonicMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        // Telemetry arrives at 10 Hz; the garage recorder only needs the latest observation.
        if (garageSessionMaybeActive &&
            nowMonotonicMs - lastGarageObserveAtMs < GARAGE_OBSERVE_INTERVAL_MS
        ) {
            return
        }
        val knownDisplayName = value.session?.connection?.token?.platformIdentifier?.let { id ->
            garageVehiclesById[id]?.displayName
        }
        val observation = garageObservationForPresentation(
            value = value,
            knownDisplayName = knownDisplayName,
            nowWallMs = nowWallMs,
            nowMonotonicMs = nowMonotonicMs,
        )
        if (observation == null) {
            if (!garageSessionMaybeActive) return
            garageSessionMaybeActive = false
            lastGarageObserveAtMs = 0UL
            enqueueGarageSync(GarageSyncCommand.Disconnect(nowWallMs, nowMonotonicMs))
            return
        }
        lastGarageObserveAtMs = nowMonotonicMs
        garageSessionMaybeActive = true
        enqueueGarageSync(GarageSyncCommand.Observe(observation))
    }

    private fun enqueueGarageSync(command: GarageSyncCommand) {
        if (command is GarageSyncCommand.Observe && pendingGarageCommands.size >= 2) {
            val last = pendingGarageCommands.lastOrNull()
            if (last is GarageSyncCommand.Observe &&
                last.observation.platformIdentifier == command.observation.platformIdentifier
            ) {
                pendingGarageCommands.removeLast()
            }
        }
        pendingGarageCommands.addLast(command)
        if (!garageSyncInFlight) {
            drainGarageSyncQueue()
        }
    }

    private fun drainGarageSyncQueue() {
        val next = pendingGarageCommands.removeFirstOrNull() ?: run {
            garageSyncInFlight = false
            return
        }
        garageSyncInFlight = true
        app.rides.withDatabase({ db ->
            val recorder = garageSnapshotRecorder
                ?: db.garageSnapshotRecorder().also { garageSnapshotRecorder = it }
            val outcome = when (next) {
                is GarageSyncCommand.Observe -> recorder.recordObservation(next.observation)
                is GarageSyncCommand.Disconnect -> recorder.disconnect(next.wallNowMs, next.monotonicNowMs)
            }
            when (outcome) {
                MobileGarageRecordOutcomeDto.Unchanged -> null
                is MobileGarageRecordOutcomeDto.Recorded,
                is MobileGarageRecordOutcomeDto.Switched,
                -> db.listGarageVehicles()
            }
        }) { result ->
            result.onSuccess { vehicles -> vehicles?.let(::applyGarageVehicles) }
                .onFailure { error -> Log.w(TAG, "Failed to sync garage snapshot", error) }
            if (!isFinishing && !isDestroyed) {
                drainGarageSyncQueue()
            } else {
                pendingGarageCommands.clear()
                garageSyncInFlight = false
            }
        }
    }

    private fun syncDisplayUnits() {
        val useMetricUnits = displayUnitsForSharedSurfaces()
        val unitsChanged = RideForegroundService.useMetricUnits != useMetricUnits
        picker.setUseMetricUnits(useMetricUnits)
        map?.setUseMetricUnits(useMetricUnits)
        (panels[R.string.watches_title] as? WatchesPanel)?.setUseMetricUnits(useMetricUnits)
        app.existingWearableBridge?.setUseMetricUnits(useMetricUnits)
        RideForegroundService.useMetricUnits = useMetricUnits
        if (unitsChanged && app.rideServiceActive) {
            RideForegroundService.refreshActiveNotification()
        }
    }

    private fun displayUnitsForSharedSurfaces(): Boolean =
        rideDisplayPreview?.originalPreferences?.useMetricUnits
            ?: ride.currentDisplayPreferences().useMetricUnits

    private fun phoneAlarmSupportsBalance(presentation: BlePresentation = activePresentation()): Boolean {
        val kind = resolveHorizonVehicleKind(presentation.session?.identity) ?: return false
        return mobileHorizonRideMode(kind) == MobileHorizonRideModeDto.BALANCE
    }

    private fun activeDisplayVehicle(presentation: BlePresentation = activePresentation()): ActiveDisplayVehicle {
        val identity = presentation.session?.identity
        val deviceIdentity = presentation.session?.connection?.token?.platformIdentifier
            ?: presentation.selectedVehicleIdentifier
            ?: RideDisplaySettingsDialog.DEFAULT_DEVICE_IDENTITY
        val identityVehicleKind = identity?.vehicleKind ?: MobileVehicleKindDto.UNKNOWN
        val resolvedVehicleKind = resolveHorizonVehicleKind(identity) ?: MobileVehicleKindDto.UNKNOWN
        return ActiveDisplayVehicle(
            deviceIdentity = deviceIdentity,
            identityVehicleKind = identityVehicleKind,
            resolvedVehicleKind = resolvedVehicleKind,
            token = presentation.session?.connection?.token,
        )
    }

    private fun openRideDisplaySettings() = openRideDisplaySettingsFor()

    private fun openRideDisplaySettingsFor(
        target: ActiveDisplayVehicle = activeDisplayVehicle(),
        draftPreferences: MobileRideDisplayPreferencesDto? = null,
        originalPreferences: MobileRideDisplayPreferencesDto? = null,
        draftScenePreferences: MobileHorizonScenePreferencesDto? = null,
        originalScenePreferences: MobileHorizonScenePreferencesDto? = null,
        demoActive: Boolean = demoController.isActive,
    ) {
        if (demoActive != demoController.isActive || activeDisplayVehicle() != target) return
        if (refreshDisplayCard != null) return
        val liveDemoScene = ride.currentScenePreferences().takeIf { demoActive }
        failedDisplayVehicle = null
        val previewToken = activePresentation().session?.connection?.token
        RideDisplaySettingsDialog.show(
            context = this,
            app = app,
            deviceIdentity = target.deviceIdentity,
            vehicleKind = target.resolvedVehicleKind,
            vehicleName = activeVehicleNickname(activePresentation()),
            initialPreferences = draftPreferences ?: if (demoActive) ride.currentDisplayPreferences() else null,
            originalPreferences = originalPreferences ?: if (demoActive) ride.currentDisplayPreferences() else null,
            initialScenePreferences = draftScenePreferences ?: liveDemoScene,
            originalScenePreferences = originalScenePreferences ?: liveDemoScene,
            persistChanges = !demoActive,
            observePreviewSpeed = { refresh ->
                refreshDisplayCard = refresh
                val unsubscribe: () -> Unit = {
                    if (refreshDisplayCard === refresh) refreshDisplayCard = null
                }
                unsubscribe
            },
            previewSpeedProvider = {
                val presentation = activePresentation()
                val demo = latestDemoState.takeIf { demoActive }
                val now = demo?.monotonicNowMs
                    ?: SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
                val snapshot = presentation.telemetry
                if (demoController.isActive != demoActive || activeDisplayVehicle() != target ||
                    (demoActive && (demo == null || demo.inDropout)) ||
                    (!demoActive && !isVerifiedConnection(presentation)) ||
                    presentation.session?.connection?.token != previewToken
                ) null else RideDisplaySettingsDialog.PreviewSpeed.read(
                    speed = snapshot?.speed?.value?.value?.toLong()?.rideDisplaySpeed(presentation.session?.identity),
                    aggregateAt = snapshot?.atMs?.milliseconds,
                    observedAt = snapshot?.speedObservedAtMs?.milliseconds,
                    now = now,
                    demo = demoActive,
                )
            },
            onScenePreferencesSaved = { saved ->
                if (demoController.isActive == demoActive && activeDisplayVehicle() == target) {
                    if (demoActive) ride.applyScenePreferences(saved)
                    else ride.applyScenePreferences(saved, target.deviceIdentity)
                    updateNavigation()
                }
            },
            onPreferencesSaved = { saved ->
                if (demoActive && demoController.isActive && activeDisplayVehicle() == target) {
                    ride.applyDisplayPreferences(saved)
                    syncDisplayUnits()
                    demoController.stepBy(0uL)
                    renderTuneContext(activePresentation())
                    updateNavigation()
                } else {
                    val activeTarget = activeDisplayVehicle()
                    if (!demoActive && activeTarget == target) {
                        failedDisplayVehicle = null
                        loadedDisplayVehicle = activeTarget
                        ride.applyDisplayPreferences(saved, target.deviceIdentity, activeTarget.resolvedVehicleKind)
                        syncDisplayUnits()
                        renderTuneContext(latest)
                        updateNavigation()
                    }
                }
            },
            onPreviewRide = { preferences, scene, originalPreferences, originalScene ->
                previewRideDisplay(
                    target = target,
                    isDemo = demoActive,
                    preferences = preferences,
                    scene = scene,
                    originalPreferences = originalPreferences,
                    originalScene = originalScene,
                )
            },
        )
    }

    private fun previewRideDisplay(
        target: ActiveDisplayVehicle,
        isDemo: Boolean,
        preferences: MobileRideDisplayPreferencesDto,
        scene: MobileHorizonScenePreferencesDto,
        originalPreferences: MobileRideDisplayPreferencesDto,
        originalScene: MobileHorizonScenePreferencesDto,
    ): Boolean {
        if (isDemo != demoController.isActive) return false
        if (activeDisplayVehicle() != target || (!isDemo && !isVerifiedConnection(activePresentation()))) return false
        if (rideDisplayPreview != null) return false

        val applied = if (isDemo) {
            ride.applyDisplayPreferences(preferences)
            true
        } else {
            ride.applyDisplayPreferences(preferences, target.deviceIdentity, target.resolvedVehicleKind)
        }
        if (!applied) return false

        rideDisplayPreview = RideDisplayPreview(
            returnPage = page,
            target = target,
            isDemo = isDemo,
            draftPreferences = preferences,
            draftScenePreferences = scene,
            originalPreferences = originalPreferences,
            originalScenePreferences = originalScene,
        )
        if (isDemo) ride.applyScenePreferences(scene)
        else ride.applyScenePreferences(scene, target.deviceIdentity)
        // syncDisplayUnits stays pinned to the committed preferences while Ride is in preview.
        if (isDemo) demoController.stepBy(0uL)
        showPage(R.string.ride)
        return true
    }

    private fun closeRideDisplayPreview(
        reopenSettings: Boolean = true,
        restoreExitedDemo: Boolean = false,
        restoreBeforeTargetChange: Boolean = false,
    ) {
        val preview = rideDisplayPreview ?: return
        rideDisplayPreview = null

        val sameVehicle = if (preview.isDemo) {
            demoController.isActive && activeDisplayVehicle() == preview.target
        } else {
            !demoController.isActive && isVerifiedConnection(activePresentation()) && activeDisplayVehicle() == preview.target
        }
        val restoreExitedDemo = restoreExitedDemo && preview.isDemo
        var restored = false
        if (sameVehicle || restoreExitedDemo || restoreBeforeTargetChange) {
            restored = if (preview.isDemo) {
                ride.applyDisplayPreferences(preview.originalPreferences)
                true
            } else {
                ride.applyDisplayPreferences(
                    preview.originalPreferences,
                    preview.target.deviceIdentity,
                    preview.target.resolvedVehicleKind,
                )
            }
            if (restored) {
                if (preview.isDemo) ride.applyScenePreferences(preview.originalScenePreferences)
                else ride.applyScenePreferences(preview.originalScenePreferences, preview.target.deviceIdentity)
                syncDisplayUnits()
                if (preview.isDemo && demoController.isActive) demoController.stepBy(0uL)
            }
        }
        showPage(resolveSessionReturnPage(preview.returnPage))
        if (reopenSettings && sameVehicle) {
            openRideDisplaySettingsFor(
                target = preview.target,
                draftPreferences = preview.draftPreferences,
                originalPreferences = preview.originalPreferences,
                draftScenePreferences = preview.draftScenePreferences,
                originalScenePreferences = preview.originalScenePreferences,
                demoActive = preview.isDemo,
            )
        }
    }

    private fun isRideDisplayPreviewTargetActive(preview: RideDisplayPreview): Boolean =
        preview.isDemo == demoController.isActive && activeDisplayVehicle() == preview.target &&
            (preview.isDemo || isVerifiedConnection(activePresentation()))

    private fun chooseVehicleKind() {
        val token = activePresentation().session?.connection?.token ?: return
        val kinds = userSelectableVehicleKinds()
        val labels = kinds.map { kind -> ui.label(when (kind) {
            MobileVehicleKindDto.ONEWHEEL -> "vesc.vehicle.float"
            MobileVehicleKindDto.EBIKE -> "vesc.vehicle.bike"
            MobileVehicleKindDto.ESKATE -> "vesc.vehicle.skateboard"
            MobileVehicleKindDto.ELECTRIC_UNICYCLE -> "vesc.vehicle.electric_unicycle"
            MobileVehicleKindDto.SCOOTER -> "device.type.scooter"
            MobileVehicleKindDto.EMOTO -> "device.type.emoto"
            MobileVehicleKindDto.UNKNOWN -> "vesc.vehicle.unknown"
        }) }.toTypedArray()
        val dialog = android.app.AlertDialog.Builder(this)
            .setTitle(ui.label("device.type.choose"))
            .setAdapter(object : ArrayAdapter<String>(this, android.R.layout.simple_list_item_1, labels) {
                override fun getView(position: Int, convertView: View?, parent: android.view.ViewGroup): View =
                    super.getView(position, convertView, parent).apply {
                        tag = "device.type.choice.${kinds[position].name.lowercase(java.util.Locale.ROOT)}"
                        (this as? TextView)?.setTextColor(HorizonChromeColors.INK)
                    }
            }) { _, index ->
                val onResult: (Result<MobileDeviceSessionSnapshotDto>) -> Unit = { result ->
                    if (!isFinishing && !isDestroyed) {
                        result.onFailure { Toast.makeText(this, ui.label("device.type.save_failed"), Toast.LENGTH_LONG).show() }
                    }
                }
                if (demoController.isActive) {
                    demoController.selectVehicleKind(token, kinds[index], onResult)
                } else {
                    client.selectVehicleKind(token, kinds[index], onResult)
                }
            }.setNegativeButton(R.string.cancel, null).create()
        dialog.setOnShowListener {
            dialog.listView.tag = "device.type.selection"
            dialog.listView.setBackgroundColor(HorizonChromeColors.CANVAS)
        }
        dialog.show()
        HorizonScreenChrome.styleDialog(this, dialog)
    }

    private fun addPanel(id: Int, panel: View) {
        if (panel.tag == null) panel.tag = id
        panel.visibility = View.GONE; panels[id] = panel
        content.addView(
            panel,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
        )
    }
    private fun showPage(requestedId: Int) = showPageInternal(requestedId, allowSoundCloudRedirect = true)

    private fun showPageInternal(
        requestedId: Int,
        allowSoundCloudRedirect: Boolean,
        skipMapLocationPrompt: Boolean = false,
    ) {
        if (rideDisplayPreview != null && requestedId != R.string.ride) return
        val id = if (requestedId == R.string.music && allowSoundCloudRedirect &&
            app.music.latestPresentation.selectedProvider == MobileMusicProviderDto.SOUND_CLOUD) {
            soundCloudReturnPage = musicReturnPage
            R.string.music_soundcloud_brand
        } else requestedId
        if (page == R.string.more && id != R.string.more) {
            moreScrollY = (panels[R.string.more] as? ScrollView)?.scrollY ?: moreScrollY
            moreFocusTag = panels[R.string.more]?.findFocus()?.tag as? String
        }
        if (id != R.string.map) {
            pendingLastRideTag = null
            if (page == R.string.map) rideDetailReturnPage = null
        }
        if (page == R.string.devices && id != page) {
            client.stopScan()
            scanned = false
            devicesReturnPage = null
        }
        if (!panels.containsKey(id)) when (id) {
            R.string.map -> {
                val panel = RideMapPanel(
                    this,
                    app.rides,
                    app.charging,
                    onRequestLocation = {
                        ensureLocationReadyForAction(explicitRetry = true) {
                            app.locations.refreshEnvironment()
                            map?.refreshLocation()
                        }
                    },
                    onExport = ::shareRide,
                    historyPolicyForNewRide = app.music::historyPolicyForNewRide,
                    resolveVehicleName = { identifier ->
                        latest.session?.takeIf { it.connection.token?.platformIdentifier == identifier }?.identity?.model
                            ?: latest.devices.firstOrNull { it.id == identifier }?.name
                            ?: garageVehiclesById[identifier]?.let { it.nickname?.takeIf(String::isNotBlank) ?: it.displayName }
                    },
                    onOpenLocationSettings = ::openAppSettings,
                    onOpenLocationSourceSettings = {
                        launchExternalIntent(
                            Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS),
                            "location settings",
                            "Could not open location settings.",
                        )
                    },
                    onEnsureLocation = { explicitRetry, onGranted ->
                        ensureLocationReadyForAction(explicitRetry = explicitRetry, action = onGranted)
                    },
                    isLocationPermanentlyDenied = ::isLocationPermissionPermanentlyDenied,
                    mapSurfaceFactory = app::createRideMapSurface,
                )
                map = panel; addPanel(id, panel)
                panel.setUseMetricUnits(displayUnitsForSharedSurfaces())
                panel.restoreUiState(restoredMapUiState)
                restoredMapUiState = null
                if (hostStarted) panel.onHostStart()
                if (resumed) panel.onHostResume()
            }
            R.string.more -> addPanel(id, HorizonInsetScrollView(this) { moreHeader?.setTopInset(it) }.apply {
                tag = "more.scroll"
                isFillViewport = true
                addView(ui.column())
            })
            R.string.camera -> { val panel = CameraPanel(this, app.camera); camera = panel; addPanel(id, panel) }
            R.string.lighting -> {
                app.lighting.selectVehicle(latest.selectedVehicleIdentifier ?: latest.session?.connection?.token?.platformIdentifier)
                val panel = LightingPanel(
                    this,
                    app.lighting,
                    onCancel = {
                        app.lighting.stopIfUnpaired()
                        navigateBack()
                    },
                    onSubmitSchedule = app.lighting::setSchedule,
                    onRequestBluetooth = {
                        ensureBluetoothReadyForAction(
                            explicitRetry = true,
                            onPermanentlyDenied = {
                                showPermissionSettingsDialog(
                                    R.string.more_permission_bluetooth,
                                    R.string.lighting_bluetooth_permission,
                                )
                            },
                        ) {
                            app.lighting.resume()
                        }
                    },
                )
                panel.onOpenSettings = ::openAppSettings
                panel.onEnsureBluetooth = { action ->
                    ensureBluetoothReadyForAction(
                        explicitRetry = false,
                        onPermanentlyDenied = {},
                        action = action,
                    )
                }
                lighting = panel; addPanel(id, panel)
                observations += app.lighting.addObserver { if (resumed) maintainForegroundWork() }
            }
            R.string.pack -> {
                val panel = PackPanel(this, onReturnToRide = { showPage(R.string.ride) })
                pack = panel
                panel.render(activePresentation())
                panel.restoreUiState(restoredPackUiState)
                restoredPackUiState = null
                addPanel(id, panel)
            }
            R.string.vesc_debug -> { val panel = VescDebugPanel(this); debug = panel; panel.render(activePresentation()); addPanel(id, panel) }
            R.string.captures -> {
                val panel = DiagnosticCapturePanel(this, client, ::shareCapture, { scanOrRequestPermission() },
                    charging = app.charging, pickScreenshots = { callback ->
                        captureImageResult = callback
                        try {
                            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                                type = "image/*"; addCategory(Intent.CATEGORY_OPENABLE)
                                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                            }, 7401)
                        } catch (error: ActivityNotFoundException) {
                            Log.w(TAG, "No document picker available for screenshots", error)
                            captureImageResult = null
                            Toast.makeText(this, "Could not open the file picker.", Toast.LENGTH_LONG).show()
                            callback(emptyList())
                        } catch (error: SecurityException) {
                            Log.w(TAG, "Security error opening screenshot picker", error)
                            captureImageResult = null
                            Toast.makeText(this, "Could not open the file picker.", Toast.LENGTH_LONG).show()
                            callback(emptyList())
                        }
                    },
                    onRecordSettingsObservation = client.diagnostics::recordSettingsObservation)
                panel.onEnsureBluetooth = { action ->
                    ensureBluetoothReadyForAction(explicitRetry = false, onPermanentlyDenied = {}, action = action)
                }
                captures = panel; addPanel(id, panel)
            }
            R.string.watches_title -> addPanel(id, WatchesPanel(
                this,
                app,
                openAlarms = {
                    alarmReturnPage = R.string.watches_title
                    showPage(R.string.phone_alarm_title)
                },
                onRequestNotifications = {
                    ensureNotificationsReadyForAction(explicitRetry = true) {
                        (panels[R.string.watches_title] as? WatchesPanel)?.refresh()
                    }
                },
            ).apply { setUseMetricUnits(displayUnitsForSharedSurfaces()) })
            R.string.phone_alarm_title -> {
                val panel = PhoneAlarmPanel(this, app.phoneAlarms) {
                    ensureNotificationsReadyForAction(explicitRetry = true)
                }
                panel.onRequestNotificationPermissionIfEligible = {
                    ensureNotificationsReadyForAction(
                        explicitRetry = false,
                        onPermanentlyDenied = {},
                    )
                }
                panel.isNotificationSettingsRecoveryRequired = {
                    isNotificationPermissionPermanentlyDenied() ||
                        (hasNotificationPermission() && !areSystemNotificationsEnabled())
                }
                panel.onShowNotificationSettingsDialog = { showNotificationSettingsDialog() }
                panel.setBalanceVehicleSupported(phoneAlarmSupportsBalance())
                phoneAlarms = panel
                addPanel(id, HorizonInsetScrollView(this, panel::setTopInset).apply {
                    isFillViewport = true
                    addView(panel)
                })
            }
            R.string.phone_preferences_title -> {
                val panel = PhonePreferencesPanel(
                    this,
                    recordOnConnectEnabled,
                    recordOnConnectBusy,
                    onRecordOnConnect = ::toggleRecordOnConnect,
                    onPhoneAlarms = {
                        alarmReturnPage = R.string.phone_preferences_title
                        showPage(R.string.phone_alarm_title)
                    },
                    onRideDisplay = ::openRideDisplaySettings,
                    onBack = ::navigateBack,
                )
                phonePreferences = panel
                addPanel(id, HorizonInsetScrollView(this, panel::setTopInset).apply {
                    isFillViewport = true
                    addView(panel)
                })
            }
            R.string.more_permissions -> {
                val panel = PermissionsPanel(
                    this,
                    onBluetooth = { scanOrRequestPermission(explicitRetry = true) },
                    onLocation = { requestLocation(explicitRetry = true, allowBackgroundUpgrade = true) },
                    onNotifications = {
                        ensureNotificationsReadyForAction(explicitRetry = true) {
                            permissionsPanel?.refresh()
                        }
                    },
                    onOpenAppSettings = ::openAppSettings,
                )
                permissionsPanel = panel; addPanel(id, panel)
            }
            R.string.setup_account_section -> {
                val panel = CommunityAccountPanel(this, app, ::navigateBack)
                communityAccountPanel = panel; addPanel(id, panel)
            }
            R.string.more_privacy_support -> addPanel(id, PrivacySupportPanel(this, ::navigateBack) { url ->
                launchExternalIntent(Intent(Intent.ACTION_VIEW, Uri.parse(url)), "external link", "Could not open link.")
            })
            R.string.ride_share_privacy -> addPanel(id, RideRoutePrivacyPanel(this, ::navigateBack))
            R.string.music -> {
                val panel = MusicPanel(
                    this,
                    app.music,
                    onOpenSettings = { showPage(R.string.music_settings) },
                    onHidePlayer = { setMusicHidden(true); showPage(resolveSessionReturnPage(musicReturnPage)) },
                    onDone = { showPage(resolveSessionReturnPage(musicReturnPage)) },
                    onRequestListenerAccess = {
                        launchExternalIntent(
                            app.music.notificationListenerSettingsIntent(),
                            "notification listener settings",
                            "Could not open notification access settings.",
                        )
                    },
                    onChooseSoundCloud = { soundCloudReturnPage = R.string.music; showPage(R.string.music_soundcloud_brand) },
                    useInlineSettings = true,
                )
                panel.findViewWithTag<android.view.ViewGroup>("music.inline.settings")?.let { scroll ->
                    scroll.visibility = View.GONE
                    scroll.getChildAt(0)?.visibility = View.VISIBLE
                }
                addPanel(id, panel)
            }
            R.string.music_settings -> addPanel(id, MusicSettingsPanel(this, app.music,
                onRequestListenerAccess = {
                    launchExternalIntent(
                        app.music.notificationListenerSettingsIntent(),
                        "notification listener settings",
                        "Could not open notification access settings.",
                    )
                },
                onChooseSoundCloud = { soundCloudReturnPage = R.string.music_settings; showPage(R.string.music_soundcloud_brand) }))
            R.string.music_soundcloud_brand -> {
                val panel = AndroidSoundCloudPanel(this, app.soundCloudMusic)
                soundCloud = panel
                val scroll = ScrollView(this).apply {
                    isFillViewport = true
                    addView(
                        panel,
                        FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                    )
                }
                val settingsBar = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    setBackgroundColor(HorizonChromeColors.CANVAS)
                    setPadding(ui.dp(16), ui.dp(8), ui.dp(16), ui.dp(8))
                    addView(
                        HorizonScreenChrome.buildSecondaryButton(
                            this@MainActivity,
                            getString(R.string.music_settings),
                            tag = "music.open-settings",
                        ) { showPage(R.string.music_settings) },
                        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                    )
                }
                val container = HorizonInsetLinearLayout(this, panel::setTopInset).apply {
                    orientation = LinearLayout.VERTICAL
                    setBackgroundColor(HorizonChromeColors.CANVAS)
                    addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
                    addView(settingsBar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                }
                addPanel(id, container)
            }
            else -> return
        }
        if (page == R.string.ride && id != page) phoneDrive.leave()
        page = id
        panels.forEach { (panelId, panel) -> panel.visibility = if (panelId == id) View.VISIBLE else View.GONE }
        map?.setActive(id == R.string.map)
        if (id == R.string.map && !skipMapLocationPrompt && map?.isHistoryMode != true) {
            ensureLocationReadyForAction(explicitRetry = false, onPermanentlyDenied = {}) {
                app.locations.refreshEnvironment()
                map?.refreshLocation()
            }
        }
        lighting?.setActive(resumed && id == R.string.lighting)
        camera?.setActive(resumed && id == R.string.camera)
        if (id == R.string.more) renderMore()
        if (id == R.string.devices) {
            syncDisplayUnits()
            loadRecordOnConnect()
            loadLatestSavedRide()
        }
        if (id == R.string.configuration) {
            val active = activePresentation()
            settings.render(active.settings)
            renderTuneContext(active)
        }
        if (id == R.string.pack) pack?.render(activePresentation())
        if (id == R.string.vesc_debug) debug?.render(activePresentation())
        if (resumed) (panels[id] as? WatchesPanel)?.refresh()
        if (id == R.string.more_permissions) permissionsPanel?.refresh()
        if (id == R.string.setup_account_section) communityAccountPanel?.refresh()
        if (id == R.string.captures) captures?.refresh()
        updateCompactPlayer(app.music.latestPresentation)
        updateNavigation(); scanIfNeeded()
    }

    private fun renderMore() {
        val scroll = panels[R.string.more] as? ScrollView ?: return
        val container = scroll.getChildAt(0) as? LinearLayout ?: return
        if (!morePanelInitialized) {
            morePanelInitialized = true
            container.removeAllViews()
            val scaffold = HorizonScreenChrome.attachScreenScaffold(
                container,
                getString(R.string.more),
                moreHeaderSubtitle(),
                style = HorizonHeaderStyle.ROOT,
                horizontalPaddingDp = 20,
                bodyTopPaddingDp = 12,
                bottomPaddingDp = 24,
            )
            moreHeader = scaffold.header.apply {
                tag = "more.header"
                subtitleView.tag = "more.header.subtitle"
            }
            val body = scaffold.body

            val searchContainer = ui.row().apply {
                tag = "more.search.container"
                background = HorizonScreenChrome.roundedDrawable(this@MainActivity, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
                setPadding(ui.dp(12), ui.dp(4), ui.dp(8), ui.dp(4))
            }
            val searchEdit = HorizonScreenChrome.buildInputField(this, getString(R.string.more_search_tools), moreSearchQuery, "more.search").apply {
                contentDescription = getString(R.string.more_search_tools)
                background = null
                isSingleLine = true
                minimumHeight = ui.dp(44)
                setPadding(ui.dp(4), ui.dp(8), ui.dp(4), ui.dp(8))
                setText(moreSearchQuery)
                setSelection(text?.length ?: 0)
            }
            val clearButton = ui.action("×") {
                searchEdit.setText("")
            }.apply {
                tag = "more.search.clear"
                background = null
                textSize = 20f
                minWidth = ui.dp(44)
                minimumWidth = ui.dp(44)
                minHeight = ui.dp(44)
                minimumHeight = ui.dp(44)
                contentDescription = getString(R.string.more_clear_search)
                visibility = if (moreSearchQuery.isNotEmpty()) View.VISIBLE else View.GONE
            }
            searchEdit.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    val next = s?.toString().orEmpty()
                    if (next != moreSearchQuery) {
                        moreSearchQuery = next
                        clearButton.visibility = if (next.isNotEmpty()) View.VISIBLE else View.GONE
                        renderMoreResults()
                    }
                }
                override fun afterTextChanged(s: Editable?) = Unit
            })
            moreSearchInput = searchEdit
            moreSearchClear = clearButton
            searchContainer.addView(searchEdit, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            searchContainer.addView(clearButton, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            body.addView(searchContainer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            body.addView(ui.space(16))

            val results = ui.column().apply { tag = "more.results" }
            moreResultsContainer = results
            body.addView(results, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            renderMoreResults()
        }
        moreHeader?.updateSubtitle(moreHeaderSubtitle())
        updateMoreMusicSubtitle(app.music.latestPresentation)
        val targetScrollY = moreScrollY
        scroll.post {
            if (page == R.string.more) {
                moreFocusTag?.let { scroll.findViewWithTag<View>(it)?.requestFocus() }
                scroll.scrollTo(0, targetScrollY)
            }
        }
    }

    private data class MoreQuickTileSpec(
        val tag: String,
        val titleRes: Int,
        val symbol: CutoutSymbol,
        val keywords: List<String>,
        val onClick: () -> Unit,
    )

    private data class MoreListRowSpec(
        val tag: String,
        val titleRes: Int,
        val subtitleRes: Int?,
        val symbol: CutoutSymbol,
        val keywords: List<String>,
        val isMusic: Boolean = false,
        val titleOverride: String? = null,
        val subtitleOverride: String? = null,
        val onClick: () -> Unit,
    )

    private fun moreMatches(query: String, title: String, subtitle: String?, keywords: List<String>): Boolean {
        if (query.isBlank()) return true
        val needle = query.trim().lowercase(Locale.getDefault())
        if (title.lowercase(Locale.getDefault()).contains(needle)) return true
        if (subtitle != null && subtitle.lowercase(Locale.getDefault()).contains(needle)) return true
        return keywords.any { it.contains(needle) }
    }

    private fun buildMoreQuickTile(spec: MoreQuickTileSpec): LinearLayout {
        val label = getString(spec.titleRes)
        return ui.column().apply {
            tag = spec.tag
            gravity = Gravity.CENTER
            minimumHeight = ui.dp(72)
            setPadding(ui.dp(10), ui.dp(12), ui.dp(10), ui.dp(12))
            background = HorizonScreenChrome.clickableBackground(
                this@MainActivity,
                HorizonChromeColors.INFO_CARD_FILL,
                radiusDp = 14f,
                rippleColor = 0x22FFFFFF,
            )
            isClickable = true
            isFocusable = true
            contentDescription = label
            accessibilityDelegate = HorizonScreenChrome.buttonRoleDelegate
            descendantFocusability = android.view.ViewGroup.FOCUS_BLOCK_DESCENDANTS
            addView(ui.icon(spec.symbol, HorizonChromeColors.PEACH, 22))
            addView(ui.space(8))
            addView(ui.text(label, 14f, true, HorizonChromeColors.INK).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                maxLines = 1
                setSingleLine(true)
            })
            for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            setOnClickListener { spec.onClick() }
        }
    }

    private fun buildMoreListRow(spec: MoreListRowSpec): LinearLayout {
        val title = spec.titleOverride ?: getString(spec.titleRes)
        val subtitle = spec.subtitleOverride ?: spec.subtitleRes?.let(::getString)
        return ui.row().apply {
            tag = spec.tag
            minimumHeight = ui.dp(56)
            setPadding(0, ui.dp(13), 0, ui.dp(13))
            gravity = Gravity.CENTER_VERTICAL
            background = RippleDrawable(
                ColorStateList.valueOf(0x22FFFFFF),
                null,
                null,
            )
            HorizonScreenChrome.applyBottomHairline(this)
            isClickable = true
            isFocusable = true
            contentDescription = title
            accessibilityDelegate = HorizonScreenChrome.buttonRoleDelegate
            descendantFocusability = android.view.ViewGroup.FOCUS_BLOCK_DESCENDANTS
            addView(ui.icon(spec.symbol, HorizonChromeColors.PEACH, 22))
            val labels = ui.column().apply {
                setPadding(ui.dp(12), 0, ui.dp(8), 0)
                addView(ui.text(title, 16f, true))
                if (subtitle != null) {
                    val subtitleView = ui.text(subtitle, 13f, false, ui.muted).apply {
                        if (spec.isMusic) tag = "more.music.subtitle"
                    }
                    if (spec.isMusic) moreMusicSubtitleView = subtitleView
                    addView(subtitleView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) })
                }
            }
            addView(labels, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16))
            for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            setOnClickListener { spec.onClick() }
        }
    }

    private fun renderMoreResults() {
        val results = moreResultsContainer ?: return
        results.removeAllViews()
        restoreMusicRow = null
        restoreMusicDivider = null
        moreMusicSubtitleView = null

        val query = moreSearchQuery.trim()
        val quickTileSpecs = listOf(
            MoreQuickTileSpec(
                tag = "more.lighting",
                titleRes = R.string.lighting,
                symbol = CutoutSymbol.LIGHTING,
                keywords = listOf("lighting", "lights", "light", "led", "strip", "rgb", "color"),
                onClick = { showPage(R.string.lighting) },
            ),
            MoreQuickTileSpec(
                tag = "more.camera",
                titleRes = R.string.camera,
                symbol = CutoutSymbol.CAMERA,
                keywords = listOf("camera", "video", "preview", "clips", "insta360", "dji"),
                onClick = { showPage(R.string.camera) },
            ),
            MoreQuickTileSpec(
                tag = "more.watches",
                titleRes = R.string.watches_title,
                symbol = CutoutSymbol.WATCH,
                keywords = listOf("watches", "watch", "wearable", "wear", "garmin"),
                onClick = {
                    watchReturnPage = R.string.more
                    showPage(R.string.watches_title)
                },
            ),
        )
        val matchingTiles = quickTileSpecs.filter {
            moreMatches(query, getString(it.titleRes), null, it.keywords)
        }
        if (matchingTiles.isNotEmpty()) {
            val tilesRow = ui.row().apply { tag = "more.quick_tiles" }
            matchingTiles.forEachIndexed { index, spec ->
                tilesRow.addView(buildMoreQuickTile(spec), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    if (index > 0) marginStart = ui.dp(10)
                })
            }
            results.addView(tilesRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            results.addView(ui.space(18))
        }

        val musicSubtitle = moreMusicSubtitle()
        val primaryRows = listOf(
            MoreListRowSpec(
                tag = "more.garage",
                titleRes = R.string.garage_section_title,
                subtitleRes = R.string.more_garage_subtitle,
                symbol = CutoutSymbol.GARAGE,
                keywords = listOf("garage", "vehicle", "vehicles", "devices", "wheel", "board"),
                onClick = {
                    devicesReturnPage = R.string.more
                    picker.openMode(DevicePickerPanel.PageMode.GARAGE)
                    showPage(R.string.devices)
                },
            ),
            MoreListRowSpec(
                tag = "more.music",
                titleRes = R.string.music,
                subtitleRes = null,
                symbol = CutoutSymbol.MUSIC,
                keywords = listOf("music", "player", "history", "spotify", "soundcloud", "apple", "audio", "listening"),
                isMusic = true,
                subtitleOverride = musicSubtitle,
                onClick = {
                    setMusicHidden(false)
                    musicReturnPage = R.string.more
                    showPage(R.string.music)
                },
            ),
            MoreListRowSpec(
                tag = "more.captures",
                titleRes = R.string.captures,
                subtitleRes = R.string.more_captures_subtitle,
                symbol = CutoutSymbol.SIGNAL,
                keywords = listOf("captures", "capture", "bluetooth", "pcap", "pevcap", "diagnostics", "logs"),
                onClick = { showPage(R.string.captures) },
            ),
        )
        val secondaryRows = listOf(
            MoreListRowSpec(
                tag = "more.permissions",
                titleRes = R.string.more_permissions,
                subtitleRes = R.string.more_permissions_summary,
                symbol = CutoutSymbol.BELL,
                keywords = listOf("permissions", "permission", "location", "notifications", "bluetooth", "nearby", "access"),
                onClick = { showPage(R.string.more_permissions) },
            ),
            MoreListRowSpec(
                tag = "more.account",
                titleRes = R.string.setup_account_section,
                subtitleRes = null,
                symbol = CutoutSymbol.SETTINGS,
                keywords = listOf("account", "community", "charging", "delete"),
                onClick = { showPage(R.string.setup_account_section) },
            ),
            MoreListRowSpec(
                tag = "more.route_privacy",
                titleRes = R.string.ride_share_privacy_title,
                subtitleRes = R.string.ride_share_privacy_summary,
                symbol = CutoutSymbol.INFO,
                keywords = listOf("route", "share", "privacy", "home", "work", "location"),
                onClick = { showPage(R.string.ride_share_privacy) },
            ),
            MoreListRowSpec(
                tag = "more.privacy_support",
                titleRes = R.string.more_privacy_support,
                subtitleRes = R.string.more_privacy_support_summary,
                symbol = CutoutSymbol.INFO,
                keywords = listOf("privacy", "support", "help", "policy"),
                onClick = { showPage(R.string.more_privacy_support) },
            ),
            MoreListRowSpec(
                tag = "more.report_bug",
                titleRes = R.string.captures,
                subtitleRes = null,
                symbol = CutoutSymbol.SETTINGS,
                keywords = listOf("report", "bug", "support", "unknown device", "device support", "feedback"),
                titleOverride = "Report a bug",
                onClick = {
                    showPage(R.string.captures)
                    captures?.openReport()
                },
            ),
        )

        val matchingPrimary = primaryRows.filter {
            moreMatches(query, it.titleOverride ?: getString(it.titleRes), it.subtitleOverride ?: it.subtitleRes?.let(::getString), it.keywords)
        }
        val matchingSecondary = secondaryRows.filter {
            moreMatches(query, it.titleOverride ?: getString(it.titleRes), it.subtitleOverride ?: it.subtitleRes?.let(::getString), it.keywords)
        }

        if (matchingPrimary.isNotEmpty()) {
            val primaryList = ui.column()
            matchingPrimary.forEach { spec ->
                primaryList.addView(buildMoreListRow(spec))
                if (spec.isMusic) {
                    restoreMusicDivider = View(this).apply { visibility = View.GONE }.also { primaryList.addView(it, 0, 0) }
                    restoreMusicRow = ui.navigationRow(ui.label("music.restore"), CutoutSymbol.MUSIC) {
                        setMusicHidden(false)
                    }.apply {
                        tag = "music.restore"
                        setPadding(0, ui.dp(13), 0, ui.dp(13))
                        HorizonScreenChrome.applyBottomHairline(this)
                    }.also { primaryList.addView(it) }
                    updateMusicRestoreAction()
                }
            }
            results.addView(primaryList, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }

        val phonePreferencesSpec = MoreListRowSpec(
            tag = "more.on_this_phone",
            titleRes = R.string.phone_preferences_title,
            subtitleRes = R.string.phone_preferences_summary,
            symbol = CutoutSymbol.SETTINGS,
            keywords = listOf("phone", "record", "connect", "alarms", "notifications", "ride display", "autostart"),
            onClick = { showPage(R.string.phone_preferences_title) },
        )
        val matchesPhonePreferences = moreMatches(
            query,
            getString(phonePreferencesSpec.titleRes),
            phonePreferencesSpec.subtitleRes?.let(::getString),
            phonePreferencesSpec.keywords,
        )
        if (matchesPhonePreferences) {
            results.addView(ui.column().apply {
                tag = "more.on_this_phone.section"
                addView(HorizonScreenChrome.buildSectionLabel(this@MainActivity, getString(R.string.tune_on_this_phone)).apply {
                    isAccessibilityHeading = true
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(18) })
                addView(buildMoreListRow(phonePreferencesSpec))
            })
        }

        if (matchingSecondary.isNotEmpty()) {
            val secondaryList = ui.column()
            matchingSecondary.forEach { spec ->
                secondaryList.addView(buildMoreListRow(spec))
            }
            results.addView(secondaryList, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }

        if (matchingTiles.isEmpty() && matchingPrimary.isEmpty() && !matchesPhonePreferences && matchingSecondary.isEmpty()) {
            val emptyCard = HorizonScreenChrome.buildCard(
                this@MainActivity,
                radiusDp = 16f,
                verticalPaddingDp = 16,
                tag = "more.search.empty",
            ).apply {
                addView(ui.text(getString(R.string.more_no_matching_tools, query), 15f, color = HorizonChromeColors.MUTED_INK))
                addView(ui.space(12))
                addView(
                    HorizonScreenChrome.buildPrimaryButton(
                        this@MainActivity,
                        getString(R.string.more_clear_search),
                        tag = "more.search.empty.clear",
                    ) {
                        moreSearchInput?.setText("")
                    },
                )
            }
            results.addView(emptyCard, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
    }

    private fun navigateBack() {
        if (rideDisplayPreview != null) {
            closeRideDisplayPreview()
            return
        }
        if (page == R.string.map) {
            val wasShowingRideDetail = map?.findViewWithTag<View>("ride_detail_back_button")?.isShown == true
            val handled = map?.handleBack() == true
            val returnPage = rideDetailReturnPage
            if (returnPage != null && wasShowingRideDetail && handled) {
                rideDetailReturnPage = null
                showPage(resolveSessionReturnPage(returnPage))
                return
            }
            if (handled) return
            if (returnPage != null) {
                rideDetailReturnPage = null
            }
        }
        if (page == R.string.devices) {
            val handled = picker.handleBack()
            val returnPage = devicesReturnPage
            if (returnPage != null) {
                devicesReturnPage = null
                showPage(resolveSessionReturnPage(returnPage))
                return
            }
            if (handled) return
        }
        if (page == R.string.pack && pack?.handleBack() == true) return
        if (page == R.string.captures && captures?.handleBack() == true) return
        if (page == R.string.configuration && settings.handleBack()) return
        if (demoController.isActive) {
            if (page == R.string.ride) {
                exitDemoMode()
                return
            }
            if (page == R.string.more || page == R.string.map || page == R.string.configuration) {
                showPage(R.string.ride)
                return
            }
        }
        val hasActiveSession = demoController.isActive || isVerifiedConnection(latest)
        when (page) {
            R.string.phone_alarm_title -> showPage(resolveSessionReturnPage(alarmReturnPage))
            R.string.phone_preferences_title -> showPage(R.string.more)
            R.string.watches_title -> showPage(resolveSessionReturnPage(watchReturnPage))
            R.string.music_soundcloud_brand -> {
                if (soundCloudReturnPage == R.string.music) {
                    showPageInternal(R.string.music, allowSoundCloudRedirect = false)
                } else {
                    showPage(resolveSessionReturnPage(soundCloudReturnPage))
                }
            }
            R.string.music_settings -> showPage(R.string.music)
            R.string.music -> {
                val musicPanel = panels[R.string.music] as? MusicPanel
                val inlineVisible = musicPanel?.findViewWithTag<View>("music.inline.settings")?.visibility == View.VISIBLE
                if (musicPanel != null && inlineVisible) {
                    musicPanel.showInlineSettings(false)
                    if (app.music.latestPresentation.selectedProvider == MobileMusicProviderDto.SOUND_CLOUD) {
                        showPage(R.string.music)
                    }
                } else {
                    showPage(resolveSessionReturnPage(musicReturnPage))
                }
            }
            R.string.pack, R.string.vesc_debug -> showPage(R.string.configuration)
            R.string.camera, R.string.lighting, R.string.captures,
            R.string.more_permissions, R.string.setup_account_section, R.string.more_privacy_support,
            R.string.ride_share_privacy -> showPage(R.string.more)
            R.string.devices -> if (hasActiveSession) showPage(R.string.ride) else finish()
            R.string.more, R.string.configuration, R.string.map -> showPage(if (hasActiveSession) R.string.ride else R.string.devices)
            else -> finish()
        }
    }
    internal fun backFromHorizonHeader() = navigateBack()

    private fun resolveSessionReturnPage(target: Int): Int =
        if (!demoController.isActive && !isVerifiedConnection(latest) &&
            target in setOf(R.string.ride, R.string.configuration, R.string.pack, R.string.vesc_debug)
        ) {
            R.string.devices
        } else {
            target
        }

    private fun moreHeaderSubtitle(value: BlePresentation = activePresentation()): String {
        if (demoController.isActive) {
            val model = latestDemoState?.presentation?.session?.identity?.model?.trim()?.takeIf(String::isNotBlank)
            if (model != null) return model
            return when (demoController.activeProfile()) {
                MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE -> getString(R.string.demo_profile_euc)
                MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD -> getString(R.string.demo_profile_eskate)
                MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD -> getString(R.string.demo_profile_vesc)
                MobileDemoVehicleProfileDto.ELECTRIC_SCOOTER -> getString(R.string.demo_profile_scooter)
                MobileDemoVehicleProfileDto.ELECTRIC_BIKE -> getString(R.string.demo_profile_ebike)
                MobileDemoVehicleProfileDto.ELECTRIC_MOTORCYCLE -> getString(R.string.demo_profile_emoto)
                null -> getString(R.string.tune_disconnected_subtitle)
            }
        }
        if (!isVerifiedConnection(value)) return getString(R.string.tune_disconnected_subtitle)
        val id = value.session?.connection?.token?.platformIdentifier
        return activeVehicleNickname(value)
            ?: value.session?.identity?.model?.trim()?.takeIf(String::isNotBlank)
            ?: id?.let { target -> value.devices.firstOrNull { it.id == target }?.name?.trim()?.takeIf(String::isNotBlank) }
            ?: id?.let { target -> garageVehiclesById[target]?.displayName?.trim()?.takeIf(String::isNotBlank) }
            ?: if (value.session?.identity?.protocol == MobileProtocolFamilyDto.VESC) {
                getString(R.string.ride_vesc_default_title)
            } else {
                getString(R.string.find_pev)
            }
    }

    private fun moreMusicSubtitle(value: AndroidMusicPresentation = app.music.latestPresentation): String {
        val snapshot = if (musicHidden) null else value.snapshot?.takeIf { it.provider == value.selectedProvider }
        snapshot?.item?.title?.takeIf(String::isNotBlank)?.let { return it }
        if (snapshot != null && snapshot.provider != MobileMusicProviderDto.SOUND_CLOUD &&
            snapshot.state in setOf(
                MobileMusicPlaybackStateDto.PLAYING,
                MobileMusicPlaybackStateDto.PAUSED,
                MobileMusicPlaybackStateDto.BUFFERING,
                MobileMusicPlaybackStateDto.INTERRUPTED,
            )
        ) {
            return ui.label(musicPlaybackTitleKey(snapshot.state))
        }
        return value.selectedProvider.providerTitle(this)
    }

    private fun updateMoreMusicSubtitle(value: AndroidMusicPresentation = app.music.latestPresentation) {
        moreMusicSubtitleView?.text = moreMusicSubtitle(value)
    }

    private fun setMusicHidden(hidden: Boolean) {
        musicHidden = hidden; preferences.edit().putBoolean("music.hidden", hidden).apply()
        updateCompactPlayer(app.music.latestPresentation)
        updateMoreMusicSubtitle(app.music.latestPresentation)
        updateMusicRestoreAction()
    }
    private fun updateMusicRestoreAction() {
        val visibility = if (musicHidden) View.VISIBLE else View.GONE
        restoreMusicRow?.visibility = visibility
        restoreMusicDivider?.visibility = visibility
    }
    private fun updateCompactPlayer(value: AndroidMusicPresentation) {
        compactPlayer.visibility = if (rideDisplayPreview == null && !imeVisible && !musicHidden &&
            value.showsCompactPlayer() && page in COMPACT_PLAYER_PAGES
        ) View.VISIBLE else View.GONE
    }
    private fun applyWindowPadding() {
        val horizonChrome = page == R.string.ride && ride.isHorizonChromeActive()
        val skyBleed = horizonChrome || panels[page] is HorizonTopInsetTarget
        rootContainer.setPadding(
            windowLeftInset,
            if (skyBleed) 0 else windowTopInset,
            windowRightInset,
            windowBottomInset,
        )
        ride.setHorizonTopInset(if (horizonChrome) windowTopInset else 0)
        panels.forEach { (id, panel) ->
            (panel as? HorizonTopInsetTarget)?.setTopInset(if (id == page) windowTopInset else 0)
        }
    }

    private fun updateNavigation() {
        val horizonChrome = page == R.string.ride && ride.isHorizonChromeActive()
        applyWindowPadding()
        val horizonAlert = if (horizonChrome) ride.horizonAlertLevel() else HorizonAlertLevel.NONE
        horizonWashDrawable.setAlertLevel(horizonAlert)
        horizonWarningEdgeView.setAlertLevel(horizonAlert)
        if (horizonChrome) {
            rootContainer.background = LayerDrawable(arrayOf(ColorDrawable(HorizonTokens.CANVAS), horizonWashDrawable))
        } else {
            rootContainer.setBackgroundColor(HorizonChromeColors.CANVAS)
        }
        bottomNavigationDivider.visibility = if (imeVisible) View.GONE else View.VISIBLE
        bottomNavigationDivider.setBackgroundColor(
            if (horizonChrome) RideHorizonTabIcon.DIVIDER_COLOR else 0x21FFECD6,
        )
        val dividerParams = bottomNavigationDivider.layoutParams as? LinearLayout.LayoutParams
        val dividerInset = if (horizonChrome) ui.dp(RideHorizonTabIcon.DIVIDER_INSET_DP) else 0
        if (dividerParams != null && (dividerParams.leftMargin != dividerInset || dividerParams.rightMargin != dividerInset)) {
            dividerParams.setMargins(dividerInset, 0, dividerInset, 0)
            bottomNavigationDivider.layoutParams = dividerParams
        }
        val navParams = bottomNavigation.layoutParams as? LinearLayout.LayoutParams
        bottomNavigation.setBackgroundColor(0xFF121019.toInt())
        if (horizonChrome) {
            bottomNavigation.setPadding(
                dpF(RideHorizonTabIcon.LEADING_PADDING_DP),
                0,
                dpF(RideHorizonTabIcon.TRAILING_PADDING_DP),
                0,
            )
        } else {
            bottomNavigation.setPadding(ui.dp(12), 0, ui.dp(12), 0)
        }
        navParams?.setMargins(0, 0, 0, 0)
        bottomNavigation.layoutParams = navParams

        val connectedNavigation = demoController.isActive || isVerifiedConnection(latest)
        val visibleIds = when {
            rideDisplayPreview != null -> emptyList()
            connectedNavigation -> listOf(R.string.ride, R.string.map, R.string.configuration, R.string.more)
            else -> listOf(R.string.devices, R.string.map, R.string.more)
        }
        val items = visibleIds.mapNotNull { navigation[it] }
        if (page == R.string.ride && resumed) {
            val active = activePresentation()
            val token = active.session?.connection?.token
            val target = token?.let { DriveTarget(it, demoController.drive) }
            phoneDrive.bind(target, active.phoneDrive)
        }
        val gear = rideDisplayPreview == null && page == R.string.ride && phoneDrive.hasSettings
        val gearHeight = ui.dp(if (horizonChrome) RideHorizonTabIcon.BAR_MIN_HEIGHT_DP else 58)
        if (rideDisplayPreview != null) {
            val closeButton = ridePreviewCloseButton ?: HorizonScreenChrome.buildActionButton(
                this,
                getString(R.string.phone_alarm_preview_close),
                primary = true,
                tag = "ride.display.preview.close",
                onClick = { closeRideDisplayPreview() },
            ).apply {
                contentDescription = getString(R.string.phone_alarm_preview_close)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            }.also { ridePreviewCloseButton = it }
            if (bottomNavigation.childCount != 1 || bottomNavigation.getChildAt(0) !== closeButton) {
                bottomNavigation.removeAllViews()
                bottomNavigation.addView(
                    closeButton,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
            }
        } else if (bottomNavigation.childCount != items.size + (if (gear) 1 else 0) ||
            items.indices.any { bottomNavigation.getChildAt(it) !== items[it] }
        ) {
            bottomNavigation.removeAllViews()
            items.forEach { bottomNavigation.addView(it, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)) }
            if (gear) bottomNavigation.addView(phoneDrive.gear, LinearLayout.LayoutParams(ui.dp(54), gearHeight))
        } else if (gear) {
            val gearParams = phoneDrive.gear.layoutParams
            if (gearParams != null && gearParams.height != gearHeight) {
                gearParams.height = gearHeight
                phoneDrive.gear.layoutParams = gearParams
            }
        }
        val activeTint = if (horizonChrome) {
            RideHorizonTabIcon.accentFor(ride.currentScenePreferences().season)
        } else {
            0xFFFFAD83.toInt()
        }
        val inactiveTint = if (horizonChrome) {
            RideHorizonTabIcon.INACTIVE_INK
        } else {
            0xFFC2B9CF.toInt()
        }
        if (horizonChrome) {
            phoneDrive.gear.setColorFilter(activeTint)
        } else {
            phoneDrive.gear.clearColorFilter()
        }
        val selectedId = if (rideDisplayPreview != null) R.string.configuration
            else if (page == R.string.phone_alarm_title && alarmReturnPage == R.string.configuration) R.string.configuration
            else if (page == R.string.pack || page == R.string.vesc_debug) R.string.configuration
            else if (page in nestedPages || page == R.string.more || page == R.string.phone_preferences_title ||
                (page == R.string.devices && connectedNavigation)) R.string.more
            else if (page == R.string.ride && !connectedNavigation) R.string.devices
            else if (page == R.string.devices) R.string.devices
            else page
        val rippleColor = if (horizonChrome) 0x18FFF5E8 else if (ui.dark) 0x22FFFFFF else 0x11000000
        navigation.forEach { (itemId, item) ->
            val selected = itemId == selectedId; item.isSelected = selected
            item.background = RippleDrawable(
                ColorStateList.valueOf(rippleColor),
                null,
                null,
            )
            val tint = if (selected) activeTint else inactiveTint
            val horizonIcon = if (horizonChrome) navHorizonIcons[itemId] else null
            val iconView = item.getChildAt(0) as ImageView
            val spacerView = item.getChildAt(1)
            val labelView = item.getChildAt(2) as TextView
            if (horizonIcon != null) {
                item.minimumHeight = ui.dp(RideHorizonTabIcon.BAR_MIN_HEIGHT_DP)
                item.setPadding(0, dpF(RideHorizonTabIcon.ICON_TOP_BELOW_DIVIDER_DP), 0, 0)
                if (iconView.drawable !== horizonIcon) iconView.setImageDrawable(horizonIcon)
                val iconSize = ui.dp(RideHorizonTabIcon.ICON_SIZE_DP)
                val iconParams = iconView.layoutParams
                if (iconParams.width != iconSize || iconParams.height != iconSize) {
                    iconParams.width = iconSize
                    iconParams.height = iconSize
                    iconView.layoutParams = iconParams
                }
                iconView.clearColorFilter()
                horizonIcon.setTint(tint)
                labelView.textSize = 13f
                labelView.setTextColor(tint)
                labelView.typeface = navActiveTypeface
                labelView.includeFontPadding = false
                // Place label baseline 19dp below the 24dp icon box (y = 784 vs divider y = 722).
                val spacerHeight = kotlin.math.round(
                    RideHorizonTabIcon.ICON_BOTTOM_TO_BASELINE_DP * resources.displayMetrics.density +
                        labelView.paint.fontMetrics.ascent,
                ).toInt().coerceAtLeast(0)
                val spacerParams = spacerView.layoutParams
                if (spacerParams.height != spacerHeight) {
                    spacerParams.height = spacerHeight
                    spacerView.layoutParams = spacerParams
                }
            } else {
                item.minimumHeight = ui.dp(48)
                item.setPadding(0, ui.dp(10), 0, 0)
                val defaultIcon = navDefaultIcons[itemId]
                if (defaultIcon != null && iconView.drawable !== defaultIcon) {
                    iconView.setImageDrawable(defaultIcon)
                }
                val iconSize = ui.dp(22)
                val iconParams = iconView.layoutParams
                if (iconParams.width != iconSize || iconParams.height != iconSize) {
                    iconParams.width = iconSize
                    iconParams.height = iconSize
                    iconView.layoutParams = iconParams
                }
                iconView.setColorFilter(tint)
                val spacerHeight = ui.dp(3)
                val spacerParams = spacerView.layoutParams
                if (spacerParams.height != spacerHeight) {
                    spacerParams.height = spacerHeight
                    spacerView.layoutParams = spacerParams
                }
                labelView.textSize = 12f
                labelView.setTextColor(tint)
                labelView.typeface = if (selected) navActiveTypeface else navInactiveTypeface
            }
        }
    }
    private fun dpF(value: Float): Int = kotlin.math.round(value * resources.displayMetrics.density).toInt()
    private fun navigationItem(id: Int, symbol: CutoutSymbol) = ui.column().apply {
        tag = "navigation.$id"
        gravity = Gravity.CENTER_HORIZONTAL or Gravity.TOP
        minimumHeight = ui.dp(48)
        setPadding(0, ui.dp(10), 0, 0)
        val iconView = ui.icon(symbol, size = 22)
        navDefaultIcons[id] = iconView.drawable
        RideHorizonTabIcon.kindForPage(id)?.let { kind ->
            navHorizonIcons[id] = RideHorizonTabIcon(kind)
        }
        addView(iconView); addView(ui.space(3))
        addView(ui.text(if (id == R.string.configuration) getString(R.string.tune) else getString(id), 12f, false).apply {
            typeface = navInactiveTypeface
            setSingleLine(true); gravity = Gravity.CENTER_HORIZONTAL
        })
        isClickable = true; isFocusable = true; contentDescription = getString(id)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        setOnClickListener {
            if (rideDisplayPreview != null && id == R.string.configuration) {
                closeRideDisplayPreview()
                return@setOnClickListener
            }
            if (id == R.string.devices || (id == R.string.ride && !demoController.isActive && !isVerifiedConnection(latest))) {
                devicesReturnPage = null
                showPage(R.string.devices)
            } else {
                showPage(id)
            }
        }
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info); info.className = Button::class.java.name; info.isSelected = host.isSelected
            }
        }
        descendantFocusability = android.view.ViewGroup.FOCUS_BLOCK_DESCENDANTS
        for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private fun scanIfNeeded() {
        if (resumed && page == R.string.devices &&
            (picker.isScanningPage() || picker.showsInlineScan()) &&
            !scanStoppedByUser && !scanned && client.hasPermissions() && client.isEnabled()
        ) {
            scanned = true
            client.scan()
        }
    }
    private fun shareRide(path: String) {
        try {
            val file = File(path).canonicalFile
            val directory = File(cacheDir, "ride-exports").canonicalFile
            require(file.parentFile == directory && file.isFile)
            val uri = FileProvider.getUriForFile(this, "$packageName.exports", file)
            val send = Intent(Intent.ACTION_SEND).setType("application/json").putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION).apply { clipData = ClipData.newRawUri(getString(R.string.share_ride), uri) }
            startActivity(Intent.createChooser(send, getString(R.string.share_ride)))
        } catch (error: Exception) {
            Log.w(TAG, "Failed to share ride export", error)
            Toast.makeText(this, R.string.export_failed, Toast.LENGTH_LONG).show()
        }
    }
    private fun shareCapture(candidate: File) {
        try {
            val file = candidate.canonicalFile
            val directory = File(cacheDir, "diagnostic-exports").canonicalFile
            require(file.parentFile == directory && file.isFile)
            val uri = FileProvider.getUriForFile(this, "$packageName.exports", file)
            val send = Intent(Intent.ACTION_SEND).setType("application/octet-stream")
                .putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                .apply { clipData = ClipData.newRawUri(getString(R.string.captures), uri) }
            startActivity(Intent.createChooser(send, getString(R.string.captures)))
        } catch (error: Exception) {
            Log.w(TAG, "Failed to share diagnostic capture", error)
            Toast.makeText(this, R.string.export_failed, Toast.LENGTH_LONG).show()
        }
    }
    companion object {
        private const val RIDE_MEDIA_PICKER_REQUEST = 7402
        private const val BLUETOOTH_ENABLE_REQUEST = 7403
        private const val TAG = "CutoutMainActivity"
        private const val GARAGE_OBSERVE_INTERVAL_MS = 1_000UL
        private const val AUTO_CONNECT_KEY = "auto_connect_enabled"
        private const val BLUETOOTH_ASKED_KEY = "bluetooth.asked"
        private const val LOCATION_ASKED_KEY = "location.asked"
        private const val BACKGROUND_LOCATION_ASKED_KEY = "location.background.asked"
        private const val NOTIFICATIONS_ASKED_KEY = "notifications.asked"
        private const val STATE_BLUETOOTH_DENIED_THIS_SESSION = "perm-denied.bluetooth"
        private const val STATE_BLUETOOTH_ENABLE_DECLINED_THIS_SESSION = "perm-denied.bluetooth-enable"
        private const val STATE_LOCATION_DENIED_THIS_SESSION = "perm-denied.location"
        private const val STATE_BACKGROUND_LOCATION_DENIED_THIS_SESSION = "perm-denied.background-location"
        private const val STATE_NOTIFICATIONS_DENIED_THIS_SESSION = "perm-denied.notifications"
        private const val SWITCH_TRACK_UNCHECKED = 0xFF50495C.toInt()
        private const val SWITCH_THUMB_CHECKED = 0xFF221826.toInt()
        private const val BLUETOOTH_PERMISSION = 1
        private const val LOCATION_PERMISSION = 2
        private const val NOTIFICATION_PERMISSION = 3
        private const val BACKGROUND_LOCATION_PERMISSION = 4
        private val COMPACT_PLAYER_PAGES = setOf(
            R.string.devices, R.string.ride, R.string.map, R.string.more,
        )
        private val DEMO_SESSION_PAGES = setOf(
            R.string.ride, R.string.configuration, R.string.pack, R.string.vesc_debug,
        )
        private val nestedPages = setOf(
            R.string.watches_title, R.string.phone_alarm_title, R.string.phone_preferences_title, R.string.camera, R.string.lighting,
            R.string.pack, R.string.music, R.string.music_settings, R.string.music_soundcloud_brand,
            R.string.vesc_debug, R.string.captures, R.string.more_permissions,
            R.string.setup_account_section, R.string.more_privacy_support, R.string.ride_share_privacy,
        )
        private val SUPPORTED_PAGE_IDS = setOf(
            R.string.devices, R.string.ride, R.string.map, R.string.configuration, R.string.more,
        ) + nestedPages
    }
    private class HorizonInsetScrollView(
        context: android.content.Context,
        private val onTopInset: (Int) -> Unit,
    ) : ScrollView(context), HorizonTopInsetTarget {
        override fun setTopInset(px: Int) = onTopInset(px)
    }

    private class HorizonInsetLinearLayout(
        context: android.content.Context,
        private val onTopInset: (Int) -> Unit,
    ) : LinearLayout(context), HorizonTopInsetTarget {
        override fun setTopInset(px: Int) = onTopInset(px)
    }

    private sealed interface GarageSyncCommand {
        data class Observe(val observation: MobileGarageSnapshotObservationDto) : GarageSyncCommand
        data class Disconnect(val wallNowMs: ULong, val monotonicNowMs: ULong) : GarageSyncCommand
    }
}

internal fun garageObservationForPresentation(
    value: BlePresentation,
    knownDisplayName: String?,
    nowWallMs: ULong,
    nowMonotonicMs: ULong,
): MobileGarageSnapshotObservationDto? {
    val session = value.session ?: return null
    val connection = session.connection
    val token = connection.token ?: return null
    if (connection.readiness != MobileConnectionReadinessDto.VERIFIED) return null
    val id = token.platformIdentifier
    val displayName = session.identity?.model?.takeIf(String::isNotBlank)
        ?: value.devices.firstOrNull { it.id == id }?.name?.takeIf(String::isNotBlank)
        ?: knownDisplayName
        ?: ""
    val vehicleKind = session.identity?.vehicleKind ?: MobileVehicleKindDto.UNKNOWN
    val telemetry = value.telemetry
    val telemetryAtMs = telemetry?.atMs?.milliseconds
    val telemetryIsFresh = telemetry != null && telemetrySampleIsFresh(telemetryAtMs, nowMonotonicMs)
    val batteryPercent = (telemetry?.batteryLevelReported?.value?.value
        ?: telemetry?.batteryLevelEstimated?.value?.value)
        ?.toInt()
        ?.coerceIn(0, 100)
        ?.toUByte()
    val voltageMv = telemetry?.voltage?.value?.value?.takeIf { it >= 0 }?.toUInt()
    val voltageObservedAtMs = telemetry?.voltageObservedAtMs?.milliseconds
    val batteryFresh = batteryPercent != null && telemetryIsFresh
    val voltageFresh = voltageMv != null &&
        telemetrySampleIsFresh(voltageObservedAtMs ?: telemetryAtMs, nowMonotonicMs)

    return MobileGarageSnapshotObservationDto(
        platformIdentifier = id,
        displayName = displayName,
        vehicleKind = vehicleKind,
        connected = true,
        wallNowMs = nowWallMs,
        monotonicNowMs = nowMonotonicMs,
        batteryPercent = batteryPercent,
        voltageMv = voltageMv,
        odometerMm = telemetry?.distance?.value?.value,
        batteryFresh = batteryFresh,
        voltageFresh = voltageFresh,
        telemetryObservedAtMs = telemetryAtMs,
        voltageObservedAtMs = voltageObservedAtMs,
    )
}

internal data class ActiveDisplayVehicle(
    val deviceIdentity: String,
    val identityVehicleKind: MobileVehicleKindDto,
    val resolvedVehicleKind: MobileVehicleKindDto,
    val token: MobileConnectionAttemptTokenDto?,
)
