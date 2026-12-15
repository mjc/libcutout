package lol.cutout

import android.Manifest
import android.app.Activity
import android.bluetooth.BluetoothAdapter
import android.content.ClipData
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import androidx.core.content.FileProvider
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleUpsertDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRideDatabaseException
import uniffi.cutout_mobile_ffi.MobileRideMapLocationAuthorizationDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh
import uniffi.cutout_mobile_ffi.userSelectableVehicleKinds
import java.io.File

/** Native navigation and OS effects. All pages share the application's Rust owners. */
class MainActivity : Activity() {
    private val app get() = application as CutoutApplication
    private val client get() = app.bluetooth
    private val ui by lazy { CutoutUi(this) }
    private var page = R.string.devices
    private var restoredMapUiState: Bundle? = null
    private var watchReturnPage = R.string.more
    private var alarmReturnPage = R.string.configuration
    private var setupReturnPage = R.string.devices
    private var musicReturnPage = R.string.more
    private var soundCloudReturnPage = R.string.music_settings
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
    private lateinit var picker: DevicePickerPanel
    private lateinit var settings: SettingsPanel
    private lateinit var bottomNavigationDivider: View
    private lateinit var bottomNavigation: LinearLayout
    private lateinit var nestedToolbar: LinearLayout
    private lateinit var nestedTitle: TextView
    private lateinit var compactPlayer: MusicCompactPlayer
    private val panels = linkedMapOf<Int, View>()
    private val navigation = linkedMapOf<Int, LinearLayout>()
    private var map: RideMapPanel? = null
    private var lighting: LightingPanel? = null
    private var pack: PackPanel? = null
    private var soundCloud: AndroidSoundCloudPanel? = null
    private var debug: VescDebugPanel? = null
    private var captures: DiagnosticCapturePanel? = null
    private var captureImageResult: ((List<Uri>) -> Unit)? = null
    private var setup: SetupPanel? = null
    private var camera: CameraPanel? = null
    private var phoneAlarms: PhoneAlarmPanel? = null
    private val observations = mutableListOf<AutoCloseable>()
    private val preferences by lazy { getSharedPreferences("cutout.presentation", MODE_PRIVATE) }
    private var musicHidden = false
    private var moreIdentity: String? = null
    private var loadedDisplayVehicle: ActiveDisplayVehicle? = null
    private var failedDisplayVehicle: ActiveDisplayVehicle? = null
    private var restoreMusicRow: View? = null
    private var restoreMusicDivider: View? = null
    private var garageVehiclesById: Map<String, MobileGarageVehicleDto> = emptyMap()
    private var activeGarageSnapshot: GarageSnapshotState? = null
    private var pendingGarageSnapshot: GarageSnapshotState? = null
    private var lastPersistedGarageSnapshot: GarageSnapshotState? = null
    private lateinit var demoController: DemoModeController
    private val backCallback = OnBackInvokedCallback { navigateBack() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        page = savedInstanceState?.getInt("page") ?: intent.getIntExtra("page", R.string.devices)
        restoredMapUiState = savedInstanceState?.getBundle("map-ui")
        watchReturnPage = savedInstanceState?.getInt("watch-return", R.string.more) ?: R.string.more
        alarmReturnPage = savedInstanceState?.getInt("alarm-return", R.string.configuration) ?: R.string.configuration
        setupReturnPage = savedInstanceState?.getInt("setup-return", R.string.devices) ?: R.string.devices
        musicReturnPage = savedInstanceState?.getInt("music-return", R.string.more) ?: R.string.more
        soundCloudReturnPage = savedInstanceState?.getInt("soundcloud-return", R.string.music_settings) ?: R.string.music_settings
        musicHidden = preferences.getBoolean("music.hidden", false)
        rootContainer = ui.column().apply { setBackgroundColor(ui.background) }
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
            bottomNavigation.visibility = if (insets.isVisible(WindowInsets.Type.ime())) View.GONE else View.VISIBLE
            insets
        }
        nestedToolbar = ui.row().apply { gravity = Gravity.CENTER_VERTICAL; setPadding(ui.dp(16), 0, ui.dp(16), 0) }
        nestedToolbar.addView(ui.action("‹ ${getString(R.string.back)}") { navigateBack() }.apply {
            tag = "nested.back"
            background = null; setTextColor(ui.brand); contentDescription = getString(R.string.back)
            minHeight = ui.dp(44); minimumHeight = ui.dp(44); setPadding(ui.dp(8), 0, ui.dp(8), 0)
        }, LinearLayout.LayoutParams(-2, ui.dp(44)))
        nestedTitle = ui.text("", 17f, true).apply { gravity = Gravity.END or Gravity.CENTER_VERTICAL }
        nestedToolbar.addView(nestedTitle, LinearLayout.LayoutParams(0, ui.dp(44), 1f))
        rootContainer.addView(nestedToolbar, LinearLayout.LayoutParams(-1, -2))
        content = FrameLayout(this)
        rootContainer.addView(content, LinearLayout.LayoutParams(-1, 0, 1f))
        ride = RideDashboardView(this, onDisconnect = {
            if (demoController.isActive) exitDemoMode() else client.disconnect()
        }, onChooseDevice = { showPage(R.string.devices) },
            onOpenTune = { showPage(R.string.configuration) }, onChooseVehicleKind = ::chooseVehicleKind,
            onOpenDisplaySettings = ::openRideDisplaySettings).apply {
            hostOwnsWarningChrome = true
            onHorizonChromeChanged = { updateNavigation() }
        }
        demoController = DemoModeController(
            alarmHeadroomPermille = { ride.currentDisplayPreferences().alarmHeadroomPermille },
            onUpdate = ::onDemoStateChanged,
        )
        observations += app.locations.observePhoneSpeed(ride::renderPhoneSpeed)
        picker = DevicePickerPanel(this, onScan = ::scanOrRequestPermission,
            onOpenSettings = ::openAppSettings,
            onOpenConfiguration = { setupReturnPage = page; showPage(R.string.setup) },
            onConnect = {
                if (demoController.isActive) demoController.stop()
                client.connect(it)
                showPage(R.string.ride)
            },
            onRenameGarageVehicle = ::renameGarageVehicle,
            onRemoveGarageVehicle = ::removeGarageVehicle,
            onStartDemo = ::startDemoMode)
        settings = SettingsPanel(this, client.settingsDraftOwnerId,
            onOpenPhoneAlarms = { alarmReturnPage = R.string.configuration; showPage(R.string.phone_alarm_title) },
            onChooseVehicleKind = ::chooseVehicleKind,
            loadDrivetrain = client::loadVescDrivetrain,
            saveDrivetrain = client::saveVescDrivetrain,
            submit = { token, id, value, refused -> client.submit(token, id, value, refused) },
            submitAction = { token, id, refused -> client.submitAction(token, id, refused) })
        settings.restoreUiState(savedInstanceState?.getBundle("settings-ui"))
        addPanel(R.string.ride, ride)
        addPanel(R.string.devices, picker)
        addPanel(R.string.configuration, settings)
        compactPlayer = MusicCompactPlayer(this, app.music,
            onOpenDetails = { musicReturnPage = page; showPage(R.string.music) })
        rootContainer.addView(compactPlayer, LinearLayout.LayoutParams(-1, ui.dp(44)).apply {
            setMargins(ui.dp(16), ui.dp(6), ui.dp(16), 0)
        })
        bottomNavigationDivider = View(this).apply {
            setBackgroundColor(0x40C9BDCA)
            visibility = View.GONE
        }
        rootContainer.addView(
            bottomNavigationDivider,
            LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(1).coerceAtLeast(1)).apply {
                setMargins(ui.dp(22), 0, ui.dp(22), 0)
            },
        )
        bottomNavigation = ui.row().apply {
            background = ui.rounded(44); setPadding(ui.dp(5), ui.dp(5), ui.dp(5), ui.dp(5))
        }
        for ((id, symbol) in listOf(R.string.devices to CutoutSymbol.DEVICES,
            R.string.ride to CutoutSymbol.RIDE, R.string.map to CutoutSymbol.MAP,
            R.string.configuration to CutoutSymbol.SETTINGS, R.string.more to CutoutSymbol.MORE)) {
            val item = navigationItem(id, symbol)
            navigation[id] = item
            bottomNavigation.addView(item, LinearLayout.LayoutParams(0, -2, 1f))
        }
        rootContainer.addView(bottomNavigation, LinearLayout.LayoutParams(-1, -2).apply {
            setMargins(ui.dp(16), ui.dp(6), ui.dp(16), 0)
        })
        val rootWrapper = FrameLayout(this).apply {
            addView(
                rootContainer,
                FrameLayout.LayoutParams(
                    android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                    android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )
            addView(
                horizonWarningEdgeView,
                FrameLayout.LayoutParams(
                    android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                    android.view.ViewGroup.LayoutParams.MATCH_PARENT,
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
            if (resumed) maintainForegroundWork()
        }
        observations += app.soundCloudMusic.observe { if (resumed) maintainForegroundWork() }
        render(client.latestPresentation)
        loadGarageVehicles()
        showPage(page)
    }

    override fun onStart() {
        super.onStart()
        hostStarted = true
        map?.onHostStart()
        demoController.resumeTicker()
    }
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (intent.hasExtra("page")) showPage(intent.getIntExtra("page", page))
    }
    override fun onResume() {
        super.onResume(); resumed = true
        client.observe(::render)
        loadGarageVehicles()
        client.diagnostics.deduplicateManagedCaptureFiles()
        app.music.sceneDidBecomeActive()
        app.music.refreshSessions()
        app.refreshPhoneAlarmAuthorization()
        app.locations.setAuthorizationEvidence(if (preferences.getBoolean("location.asked", false))
            MobileRideMapLocationAuthorizationDto.DENIED else MobileRideMapLocationAuthorizationDto.NOT_DETERMINED)
        map?.onHostResume(); map?.refreshLocation(); camera?.setActive(page == R.string.camera); lighting?.setActive(page == R.string.lighting)
        setup?.takeIf { page == R.string.setup }?.reload()
        (panels[page] as? WatchesPanel)?.refresh()
        scanIfNeeded(); maintainForegroundWork()
    }
    override fun onPause() { resumed = false; map?.onHostPause(); super.onPause() }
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
        if (requestCode != 7401) return
        val callback = captureImageResult
        captureImageResult = null
        if (resultCode == RESULT_OK) {
            val images = data?.clipData?.let { clips -> (0 until clips.itemCount).map { clips.getItemAt(it).uri } }
                ?: listOfNotNull(data?.data)
            callback?.invoke(images)
        }
    }

    override fun onDestroy() {
        captureImageResult = null
        if (::demoController.isInitialized) demoController.close()
        observations.forEach { it.close() }; observations.clear()
        map?.onHostDestroy()
        if (lighting != null) app.lighting.observe(null)
        panels.values.filterIsInstance<MusicPanel>().forEach { it.dispose() }
        panels.values.filterIsInstance<MusicSettingsPanel>().forEach { it.dispose() }
        phoneAlarms?.dispose()
        captures?.dispose()
        soundCloud?.dispose()
        onBackInvokedDispatcher.unregisterOnBackInvokedCallback(backCallback)
        super.onDestroy()
    }
    override fun onLowMemory() { super.onLowMemory(); map?.onHostLowMemory() }
    override fun onSaveInstanceState(outState: Bundle) {
        outState.putInt("page", page)
        (map?.saveUiState() ?: restoredMapUiState)?.let { outState.putBundle("map-ui", it) }
        outState.putInt("watch-return", watchReturnPage)
        outState.putInt("alarm-return", alarmReturnPage)
        outState.putInt("setup-return", setupReturnPage); outState.putInt("music-return", musicReturnPage)
        outState.putInt("soundcloud-return", soundCloudReturnPage)
        outState.putBundle("settings-ui", settings.saveUiState())
        super.onSaveInstanceState(outState)
    }
    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grants: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grants)
        if (requestCode == NOTIFICATION_PERMISSION) app.refreshPhoneAlarmAuthorization()
        if (requestCode == BLUETOOTH_PERMISSION && client.hasPermissions() && client.isEnabled()) {
            if (page == R.string.lighting) app.lighting.resume() else { scanned = true; client.scan() }
        }
        if (requestCode == LOCATION_PERMISSION) {
            app.locations.setAuthorizationEvidence(MobileRideMapLocationAuthorizationDto.DENIED)
            map?.refreshLocation()
        }
        render(latest); maintainForegroundWork()
    }

    private fun openAppSettings() = startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
    private fun scanOrRequestPermission() {
        when {
            !client.hasPermissions() -> requestPermissions(arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT), BLUETOOTH_PERMISSION)
            !client.isEnabled() -> startActivity(Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE))
            page == R.string.lighting -> app.lighting.resume()
            latest.scanning -> client.stopScan()
            else -> { scanned = true; client.scan() }
        }
    }
    private fun requestLocation() {
        val granted = checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
            checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        if (granted) { app.locations.refreshEnvironment(); map?.refreshLocation(); maintainForegroundWork(); return }
        if (preferences.getBoolean("location.asked", false) &&
            !shouldShowRequestPermissionRationale(Manifest.permission.ACCESS_FINE_LOCATION) &&
            !shouldShowRequestPermissionRationale(Manifest.permission.ACCESS_COARSE_LOCATION)) { openAppSettings(); return }
        preferences.edit().putBoolean("location.asked", true).apply()
        requestPermissions(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION), LOCATION_PERMISSION)
    }
    private fun requestNotifications() {
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), NOTIFICATION_PERMISSION)
    }
    private fun maintainForegroundWork() {
        if (!resumed) return
        if (!app.rideServiceActive) RideForegroundService.startForCurrentWork(this)
    }

    /** Also consumed by deterministic instrumentation using the real Rust capture replay. */
    internal fun render(value: BlePresentation) {
        val hadConnection = latest.session?.connection?.token != null
        latest = value
        app.existingLighting?.selectVehicle(value.selectedVehicleIdentifier ?: value.session?.connection?.token?.platformIdentifier)
        val connected = value.session?.connection?.token != null
        if (connected && demoController.isActive) {
            demoController.stop()
        }
        val demoActive = demoController.isActive
        if (!demoActive) {
            if (hadConnection && !connected && (page == R.string.ride || page == R.string.configuration || page == R.string.pack)) showPage(R.string.devices)
            if (!connected && page == R.string.ride && value.phase == NativePhase.IDLE) showPage(R.string.devices)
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
                    ride.loadDisplayPreferences(app, displayVehicle.deviceIdentity, displayVehicle.vehicleKind) {
                        if (loadedDisplayVehicle == nextDisplayVehicle) {
                            loadedDisplayVehicle = null
                            failedDisplayVehicle = nextDisplayVehicle
                        }
                    }
                } else {
                    ride.resetDisplayPreferences(displayVehicle.vehicleKind)
                }
            }
            ride.render(value, value.chargeEstimate, activeVehicleNickname(value))
            persistGarageSnapshotIfNeeded(value)
        } else {
            navigation[R.string.devices]?.visibility = View.GONE
            navigation[R.string.ride]?.visibility = View.VISIBLE
            navigation[R.string.configuration]?.visibility = View.GONE
        }
        picker.render(value, client.hasPermissions(), client.isEnabled(), scanned)
        settings.render(value.settings)
        settings.renderVehicleSetup(value)
        pack?.render(value)
        debug?.render(value)
        if (page == R.string.more && moreIdentity != latest.session?.identity?.toString()) renderMore()
        updateNestedToolbar()
        updateNavigation()
        if (resumed) maintainForegroundWork()
    }

    private fun activeVehicleNickname(value: BlePresentation = latest): String? {
        val id = value.session?.connection?.token?.platformIdentifier
            ?: value.selectedVehicleIdentifier
            ?: return null
        return garageVehiclesById[id]?.nickname?.trim()?.takeIf(String::isNotBlank)
    }

    internal fun startDemoMode(profile: MobileDemoVehicleProfileDto) {
        demoController.start(profile)
        showPage(R.string.ride)
    }

    internal fun exitDemoMode() {
        demoController.stop()
    }

    internal fun demoControllerForTest(): DemoModeController = demoController

    private fun onDemoStateChanged(state: DemoDashboardState?) {
        if (isFinishing || isDestroyed) return
        if (state != null) {
            navigation[R.string.devices]?.visibility = View.GONE
            navigation[R.string.ride]?.visibility = View.VISIBLE
            navigation[R.string.configuration]?.visibility = View.GONE
            ride.renderDemo(state)
            updateNavigation()
        } else {
            loadedDisplayVehicle = null
            failedDisplayVehicle = null
            val connected = latest.session?.connection?.token != null
            navigation[R.string.devices]?.visibility = if (connected) View.GONE else View.VISIBLE
            navigation[R.string.ride]?.visibility = if (connected) View.VISIBLE else View.GONE
            navigation[R.string.configuration]?.visibility = if (connected) View.VISIBLE else View.GONE
            render(latest)
            if (!connected && page == R.string.ride) {
                showPage(R.string.devices)
            } else {
                updateNavigation()
            }
        }
    }
    private fun applyGarageVehicles(vehicles: List<MobileGarageVehicleDto>) {
        if (isFinishing || isDestroyed) return
        garageVehiclesById = vehicles.associateBy { it.platformIdentifier }
        picker.setGarageVehicles(vehicles)
        if (!demoController.isActive) {
            ride.render(latest, latest.chargeEstimate, activeVehicleNickname(latest))
        }
    }

    private fun loadGarageVehicles() {
        app.rides.withDatabase({ it.listGarageVehicles() }) { result ->
            result.onSuccess(::applyGarageVehicles)
        }
    }

    private fun renameGarageVehicle(platformIdentifier: String, nickname: String?) {
        app.rides.withDatabase({ db ->
            db.renameGarageVehicle(platformIdentifier, nickname)
            db.listGarageVehicles()
        }) { result ->
            result.onSuccess(::applyGarageVehicles)
        }
    }

    private fun removeGarageVehicle(platformIdentifier: String) {
        app.rides.withDatabase({ db ->
            db.removeGarageVehicle(platformIdentifier)
            db.listGarageVehicles()
        }) { result ->
            result.onSuccess(::applyGarageVehicles)
        }
    }

    private fun persistGarageSnapshotIfNeeded(value: BlePresentation) {
        val nowWallMs = System.currentTimeMillis().coerceAtLeast(0L).toULong()
        val nowMonotonicMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val id = value.session?.connection?.token?.platformIdentifier
        val knownDisplayName = id?.let { garageVehiclesById[it]?.displayName }
        val (nextActive, toPersist) = nextGarageSnapshotState(
            value = value,
            previousActive = activeGarageSnapshot,
            lastPersisted = pendingGarageSnapshot ?: lastPersistedGarageSnapshot,
            knownDisplayName = knownDisplayName,
            nowWallMs = nowWallMs,
            nowMonotonicMs = nowMonotonicMs,
        )
        activeGarageSnapshot = nextActive
        if (nextActive == null) {
            pendingGarageSnapshot = null
            lastPersistedGarageSnapshot = null
        } else if (toPersist != null) {
            pendingGarageSnapshot = toPersist
        }
        toPersist?.let(::upsertGarageSnapshot)
    }

    private fun upsertGarageSnapshot(snapshot: GarageSnapshotState) {
        val record = MobileGarageVehicleUpsertDto(
            platformIdentifier = snapshot.platformIdentifier,
            displayName = snapshot.displayName,
            nickname = null,
            vehicleKind = snapshot.vehicleKind,
            lastConnectedAtMs = snapshot.persistedAtMs,
            lastBatteryPercent = snapshot.batteryPercent,
            lastVoltageMv = snapshot.voltageMv,
            lastOdometerMm = snapshot.odometerMm,
            batteryObservedAtMs = snapshot.batteryObservedAtMs,
        )
        app.rides.withDatabase({ db ->
            db.upsertGarageVehicle(record)
            try {
                db.listGarageVehicles()
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to reload garage vehicles after upsert", error)
                null
            }
        }) { result ->
            if (pendingGarageSnapshot == snapshot) {
                pendingGarageSnapshot = null
            }
            result.onSuccess { vehicles ->
                if (activeGarageSnapshot?.platformIdentifier == snapshot.platformIdentifier) {
                    lastPersistedGarageSnapshot = snapshot
                }
                vehicles?.let(::applyGarageVehicles)
            }
        }
    }

    private fun activeDisplayVehicle(presentation: BlePresentation = latest): ActiveDisplayVehicle {
        val deviceIdentity = presentation.session?.connection?.token?.platformIdentifier
            ?: presentation.selectedVehicleIdentifier
            ?: RideDisplaySettingsDialog.DEFAULT_DEVICE_IDENTITY
        val vehicleKind = presentation.session?.identity?.vehicleKind ?: MobileVehicleKindDto.ELECTRIC_UNICYCLE
        return ActiveDisplayVehicle(deviceIdentity, vehicleKind)
    }

    private fun openRideDisplaySettings() {
        val target = activeDisplayVehicle()
        failedDisplayVehicle = null
        RideDisplaySettingsDialog.show(
            context = this,
            app = app,
            deviceIdentity = target.deviceIdentity,
            vehicleKind = target.vehicleKind,
            onPreferencesSaved = { saved ->
                val activeTarget = activeDisplayVehicle()
                if (activeTarget.deviceIdentity == target.deviceIdentity) {
                    failedDisplayVehicle = null
                    loadedDisplayVehicle = activeTarget
                    ride.applyDisplayPreferences(saved, target.deviceIdentity, activeTarget.vehicleKind)
                    updateNavigation()
                }
            },
        )
    }

    private fun chooseVehicleKind() {
        val token = latest.session?.connection?.token ?: return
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
                    }
            }) { _, index ->
                client.selectVehicleKind(token, kinds[index]) { result ->
                    if (isFinishing || isDestroyed) return@selectVehicleKind
                    result.onFailure { Toast.makeText(this, ui.label("device.type.save_failed"), Toast.LENGTH_LONG).show() }
                }
            }.setNegativeButton(R.string.cancel, null).create()
        dialog.setOnShowListener {
            dialog.listView.tag = "device.type.selection"
        }
        dialog.show()
    }

    private fun addPanel(id: Int, panel: View) {
        if (panel.tag == null) panel.tag = id
        panel.visibility = View.GONE; panels[id] = panel
        content.addView(panel, FrameLayout.LayoutParams(-1, -1))
    }
    private fun showPage(requestedId: Int) {
        val id = if (requestedId == R.string.music && app.music.latestPresentation.selectedProvider == MobileMusicProviderDto.SOUND_CLOUD) {
            soundCloudReturnPage = musicReturnPage
            R.string.music_soundcloud_brand
        } else requestedId
        if (page == R.string.devices && id != page) { client.stopScan(); scanned = false }
        if (!panels.containsKey(id)) when (id) {
            R.string.map -> {
                val panel = RideMapPanel(this, app.rides, app.charging, ::requestLocation, ::shareRide, app.music::historyPolicyForNewRide,
                    resolveVehicleName = { identifier ->
                        latest.session?.takeIf { it.connection.token?.platformIdentifier == identifier }?.identity?.model
                            ?: latest.devices.firstOrNull { it.id == identifier }?.name
                            ?: garageVehiclesById[identifier]?.let { it.nickname?.takeIf(String::isNotBlank) ?: it.displayName }
                    }, onOpenLocationSettings = ::openAppSettings, mapSurfaceFactory = app::createRideMapSurface)
                map = panel; addPanel(id, panel)
                panel.restoreUiState(restoredMapUiState)
                restoredMapUiState = null
                if (hostStarted) panel.onHostStart()
                if (resumed) panel.onHostResume()
            }
            R.string.more -> addPanel(id, ScrollView(this).apply { addView(ui.column()) })
            R.string.camera -> { val panel = CameraPanel(this, app.camera); camera = panel; addPanel(id, panel) }
            R.string.lighting -> {
                app.lighting.selectVehicle(latest.selectedVehicleIdentifier ?: latest.session?.connection?.token?.platformIdentifier)
                val panel = LightingPanel(this, app.lighting, ::scanOrRequestPermission)
                lighting = panel; addPanel(id, panel)
                observations += app.lighting.addObserver { if (resumed) maintainForegroundWork() }
            }
            R.string.pack -> { val panel = PackPanel(this); pack = panel; panel.render(latest); addPanel(id, panel) }
            R.string.vesc_debug -> { val panel = VescDebugPanel(this); debug = panel; panel.render(latest); addPanel(id, panel) }
            R.string.captures -> {
                val panel = DiagnosticCapturePanel(this, client, ::shareCapture, ::scanOrRequestPermission,
                    charging = app.charging, pickScreenshots = { callback ->
                        captureImageResult = callback
                        startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                            type = "image/*"; addCategory(Intent.CATEGORY_OPENABLE)
                            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                        }, 7401)
                    })
                captures = panel; addPanel(id, panel)
            }
            R.string.watches_title -> addPanel(id, WatchesPanel(this, app) {
                alarmReturnPage = R.string.watches_title
                showPage(R.string.phone_alarm_title)
            })
            R.string.phone_alarm_title -> {
                val panel = PhoneAlarmPanel(this, app.phoneAlarms, ::requestNotifications)
                phoneAlarms = panel
                addPanel(id, ScrollView(this).apply {
                    setPadding(ui.dp(24), ui.dp(20), ui.dp(24), ui.dp(28))
                    addView(panel)
                })
            }
            R.string.setup -> {
                val panel = SetupPanel(this, app,
                    onMusic = { musicReturnPage = R.string.setup; showPage(R.string.music_settings) },
                    onCaptures = { showPage(R.string.captures) },
                    onLocation = ::requestLocation, onNotifications = ::requestNotifications,
                    onOpenUrl = { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(it))) },
                    onWatches = { watchReturnPage = R.string.setup; showPage(R.string.watches_title) },
                    onRideDisplay = ::openRideDisplaySettings)
                setup = panel; addPanel(id, panel)
            }
            R.string.music -> addPanel(id, MusicPanel(this, app.music,
                onOpenSettings = { showPage(R.string.music_settings) },
                onHidePlayer = { setMusicHidden(true); showPage(musicReturnPage) },
                onDone = { showPage(musicReturnPage) }))
            R.string.music_settings -> addPanel(id, MusicSettingsPanel(this, app.music,
                onRequestListenerAccess = { startActivity(app.music.notificationListenerSettingsIntent()) },
                onChooseSoundCloud = { soundCloudReturnPage = R.string.music_settings; showPage(R.string.music_soundcloud_brand) }))
            R.string.music_soundcloud_brand -> {
                val panel = AndroidSoundCloudPanel(this, app.soundCloudMusic)
                soundCloud = panel
                addPanel(id, ScrollView(this).apply {
                    setPadding(0, ui.dp(12), 0, ui.dp(20))
                    addView(panel, android.widget.FrameLayout.LayoutParams(-1, -2))
                })
            }
            else -> return
        }
        page = id
        panels.forEach { (panelId, panel) -> panel.visibility = if (panelId == id) View.VISIBLE else View.GONE }
        map?.setActive(id == R.string.map)
        lighting?.setActive(resumed && id == R.string.lighting)
        camera?.setActive(resumed && id == R.string.camera)
        if (id == R.string.more) renderMore()
        if (resumed) (panels[id] as? WatchesPanel)?.refresh()
        if (id == R.string.setup) setup?.reload()
        if (id == R.string.captures) captures?.refresh()
        updateNestedToolbar()
        updateCompactPlayer(app.music.latestPresentation)
        updateNavigation(); scanIfNeeded()
    }

    private fun updateNestedToolbar() {
        val connectedGarage = page == R.string.devices && latest.session?.connection?.token != null
        nestedToolbar.visibility = if (page in nestedPages || connectedGarage) View.VISIBLE else View.GONE
        nestedTitle.text = if (connectedGarage) getString(R.string.garage_section_title) else getString(page)
    }

    private fun renderMore() {
        val container = (panels[R.string.more] as? ScrollView)?.getChildAt(0) as? LinearLayout ?: return
        moreIdentity = latest.session?.identity?.toString()
        container.removeAllViews(); container.setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(24))
        container.addView(ui.title(getString(R.string.more))); container.addView(ui.space(20))
        val garage = ui.column().apply { background = ui.rounded(18, outlined = false) }
        container.addView(garage, LinearLayout.LayoutParams(-1, -2))
        garage.addView(ui.navigationRow(getString(R.string.garage_section_title), CutoutSymbol.DEVICES) {
            showPage(R.string.devices)
        }.apply { tag = "more.garage" })
        container.addView(ui.space(18))
        val accessories = ui.column().apply { background = ui.rounded(18, outlined = false) }
        container.addView(accessories, LinearLayout.LayoutParams(-1, -2))
        fun row(id: Int, symbol: CutoutSymbol) {
            if (accessories.childCount > 0) accessories.addView(ui.divider())
            accessories.addView(ui.navigationRow(getString(id), symbol) { showPage(id) })
        }
        accessories.addView(ui.navigationRow(getString(R.string.watches_title), CutoutSymbol.WATCH) {
            watchReturnPage = R.string.more
            showPage(R.string.watches_title)
        }.apply { tag = "more.watches" })
        row(R.string.camera, CutoutSymbol.CAMERA)
        row(R.string.lighting, CutoutSymbol.LIGHTING)
        if (latest.session?.identity?.vehicleKind == MobileVehicleKindDto.ELECTRIC_UNICYCLE) row(R.string.pack, CutoutSymbol.PACK)
        if (latest.session?.identity?.protocol == MobileProtocolFamilyDto.VESC) row(R.string.vesc_debug, CutoutSymbol.SETTINGS)
        container.addView(ui.space(24))
        val general = ui.column().apply { background = ui.rounded(18, outlined = false) }
        container.addView(general, LinearLayout.LayoutParams(-1, -2))
        general.addView(ui.navigationRow(getString(R.string.music), CutoutSymbol.MUSIC) {
            setMusicHidden(false); musicReturnPage = R.string.more; showPage(R.string.music)
        }.apply { tag = "more.music" })
        restoreMusicDivider = ui.divider().also { general.addView(it) }
        restoreMusicRow = ui.navigationRow(ui.label("music.restore"), CutoutSymbol.MUSIC) {
            setMusicHidden(false)
        }.apply { tag = "music.restore" }.also { general.addView(it) }
        updateMusicRestoreAction()
        general.addView(ui.divider())
        general.addView(ui.navigationRow(getString(R.string.setup), CutoutSymbol.GEAR) {
            setupReturnPage = R.string.more; showPage(R.string.setup)
        })
        general.addView(ui.divider())
        general.addView(ui.navigationRow(getString(R.string.captures), CutoutSymbol.SIGNAL) { showPage(R.string.captures) })
    }

    private fun navigateBack() {
        if (page == R.string.map && map?.handleBack() == true) return
        if (page == R.string.pack && pack?.handleBack() == true) return
        if (demoController.isActive) {
            if (page == R.string.ride) {
                exitDemoMode()
                return
            }
            if (page == R.string.more || page == R.string.map) {
                showPage(R.string.ride)
                return
            }
        }
        when (page) {
            R.string.phone_alarm_title -> showPage(alarmReturnPage)
            R.string.watches_title -> showPage(watchReturnPage)
            R.string.setup -> showPage(setupReturnPage)
            R.string.music_soundcloud_brand -> showPage(soundCloudReturnPage)
            R.string.music_settings -> showPage(if (musicReturnPage == R.string.setup) R.string.setup else R.string.music)
            R.string.music -> showPage(musicReturnPage)
            R.string.camera, R.string.lighting, R.string.pack, R.string.vesc_debug, R.string.captures -> showPage(R.string.more)
            R.string.devices -> if (latest.session?.connection?.token != null) showPage(R.string.ride) else finish()
            R.string.more, R.string.configuration, R.string.map -> showPage(if (latest.session?.connection?.token != null) R.string.ride else R.string.devices)
            else -> finish()
        }
    }
    private fun setMusicHidden(hidden: Boolean) {
        musicHidden = hidden; preferences.edit().putBoolean("music.hidden", hidden).apply()
        updateCompactPlayer(app.music.latestPresentation)
        updateMusicRestoreAction()
    }
    private fun updateMusicRestoreAction() {
        val visibility = if (musicHidden) View.VISIBLE else View.GONE
        restoreMusicRow?.visibility = visibility
        restoreMusicDivider?.visibility = visibility
    }
    private fun updateCompactPlayer(value: AndroidMusicPresentation) {
        compactPlayer.visibility = if (!musicHidden && value.showsCompactPlayer() && page != R.string.music && page != R.string.music_settings && page != R.string.music_soundcloud_brand) View.VISIBLE else View.GONE
    }
    private fun applyWindowPadding() {
        val horizonChrome = page == R.string.ride && ride.isHorizonChromeActive()
        if (horizonChrome) {
            rootContainer.setPadding(windowLeftInset, 0, windowRightInset, windowBottomInset)
            ride.setHorizonTopInset(windowTopInset)
        } else {
            rootContainer.setPadding(
                windowLeftInset,
                windowTopInset + ui.dp(8),
                windowRightInset,
                windowBottomInset + ui.dp(8),
            )
            ride.setHorizonTopInset(0)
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
            rootContainer.setBackgroundColor(ui.background)
        }
        bottomNavigationDivider.visibility = if (horizonChrome) View.VISIBLE else View.GONE
        val navParams = bottomNavigation.layoutParams as? LinearLayout.LayoutParams
        if (horizonChrome) {
            bottomNavigation.background = null
            bottomNavigation.setPadding(ui.dp(12), ui.dp(6), ui.dp(12), ui.dp(2))
            navParams?.setMargins(0, 0, 0, 0)
        } else {
            bottomNavigation.background = ui.rounded(44)
            bottomNavigation.setPadding(ui.dp(5), ui.dp(5), ui.dp(5), ui.dp(5))
            navParams?.setMargins(ui.dp(16), ui.dp(6), ui.dp(16), 0)
        }
        bottomNavigation.layoutParams = navParams

        val selectedId = if (page == R.string.phone_alarm_title && alarmReturnPage == R.string.configuration) R.string.configuration
            else if (page in nestedPages || page == R.string.more ||
                (page == R.string.devices && latest.session?.connection?.token != null)) R.string.more
            else page
        val horizonSelectedTint = when (horizonAlert) {
            HorizonAlertLevel.CAUTION -> HorizonTokens.AMBER
            HorizonAlertLevel.ALARM -> HorizonTokens.CORAL
            HorizonAlertLevel.STALE -> HorizonTokens.MUTED
            HorizonAlertLevel.NONE -> HorizonTokens.PEACH
        }
        navigation.forEach { (itemId, item) ->
            val selected = itemId == selectedId; item.isSelected = selected
            val rippleColor = if (horizonChrome) 0x18FFF5E8 else if (ui.dark) 0x22FFFFFF else 0x11000000
            val itemFill = if (!horizonChrome && selected) ui.background else Color.TRANSPARENT
            item.background = RippleDrawable(
                ColorStateList.valueOf(rippleColor),
                if (horizonChrome) null else ui.rounded(36, itemFill, false),
                null,
            )
            val tint = if (horizonChrome) {
                if (selected) horizonSelectedTint else HorizonTokens.MUTED
            } else {
                if (selected) ui.brand else ui.foreground
            }
            (item.getChildAt(0) as ImageView).setColorFilter(tint)
            (item.getChildAt(2) as TextView).setTextColor(tint)
        }
    }
    private fun navigationItem(id: Int, symbol: CutoutSymbol) = ui.column().apply {
        gravity = Gravity.CENTER; minimumHeight = ui.dp(58)
        addView(ui.icon(symbol, size = 25)); addView(ui.space(3))
        addView(ui.text(if (id == R.string.configuration) getString(R.string.tune) else getString(id), 11f, true).apply {
            setSingleLine(true); gravity = Gravity.CENTER_HORIZONTAL
        })
        isClickable = true; isFocusable = true; contentDescription = getString(id)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        setOnClickListener { showPage(id) }
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info); info.className = Button::class.java.name; info.isSelected = host.isSelected
            }
        }
        descendantFocusability = android.view.ViewGroup.FOCUS_BLOCK_DESCENDANTS
        for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private fun scanIfNeeded() {
        if (resumed && page == R.string.devices && !scanned && client.isEnabled()) { scanned = true; client.scan() }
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
        } catch (_: Exception) { Toast.makeText(this, R.string.export_failed, Toast.LENGTH_LONG).show() }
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
        } catch (_: Exception) { Toast.makeText(this, R.string.export_failed, Toast.LENGTH_LONG).show() }
    }
    companion object {
        private const val TAG = "CutoutMainActivity"
        private const val BLUETOOTH_PERMISSION = 1
        private const val LOCATION_PERMISSION = 2
        private const val NOTIFICATION_PERMISSION = 3
        private val nestedPages = setOf(R.string.watches_title, R.string.phone_alarm_title, R.string.setup, R.string.camera, R.string.lighting, R.string.pack, R.string.music, R.string.music_settings, R.string.music_soundcloud_brand,
            R.string.vesc_debug, R.string.captures)
    }
}

internal data class GarageSnapshotState(
    val platformIdentifier: String,
    val displayName: String,
    val vehicleKind: MobileVehicleKindDto,
    val batteryPercent: UByte?,
    val voltageMv: UInt?,
    val odometerMm: ULong?,
    val batteryObservedAtMs: ULong?,
    val persistedAtMs: ULong,
    val persistedAtMonotonicMs: ULong = 0uL,
    val telemetryObservedAtMonotonicMs: ULong? = null,
    val voltageObservedAtMonotonicMs: ULong? = null,
)

internal data class ActiveDisplayVehicle(
    val deviceIdentity: String,
    val vehicleKind: MobileVehicleKindDto,
)

internal data class GarageSnapshotTransition(
    val active: GarageSnapshotState?,
    val toPersist: GarageSnapshotState?,
)

/**
 * Advances garage persistence state from a [BlePresentation], stamping `batteryObservedAtMs`
 * only when a fresh telemetry sample with a strictly newer monotonic timestamp carries a battery
 * or voltage reading.
 */
internal fun nextGarageSnapshotState(
    value: BlePresentation,
    previousActive: GarageSnapshotState?,
    lastPersisted: GarageSnapshotState?,
    knownDisplayName: String?,
    nowWallMs: ULong,
    nowMonotonicMs: ULong,
): GarageSnapshotTransition {
    val session = value.session
    val connection = session?.connection
    val token = connection?.token
    val isVerified = connection?.readiness == MobileConnectionReadinessDto.VERIFIED

    if (!isVerified || token == null) {
        val active = previousActive ?: return GarageSnapshotTransition(null, null)
        val toPersist = if (lastPersisted != active || nowWallMs != active.persistedAtMs) {
            active.copy(persistedAtMs = nowWallMs, persistedAtMonotonicMs = nowMonotonicMs)
        } else null
        return GarageSnapshotTransition(null, toPersist)
    }

    val id = token.platformIdentifier
    val sameVehicleActive = previousActive?.takeIf { it.platformIdentifier == id }
    val sameVehiclePersisted = lastPersisted?.takeIf { it.platformIdentifier == id }
    val displayName = session.identity?.model?.takeIf(String::isNotBlank)
        ?: value.devices.firstOrNull { it.id == id }?.name?.takeIf(String::isNotBlank)
        ?: knownDisplayName
        ?: sameVehicleActive?.displayName
        ?: id
    val vehicleKind = session.identity?.vehicleKind
        ?: sameVehicleActive?.vehicleKind
        ?: MobileVehicleKindDto.ELECTRIC_UNICYCLE

    val telemetry = value.telemetry
    val telemetryAtMs = telemetry?.atMs?.milliseconds
    val telemetryIsFresh = telemetry != null && telemetrySampleIsFresh(telemetryAtMs, nowMonotonicMs)
    val isNewerSample = telemetryIsFresh && telemetryAtMs != null &&
        (sameVehicleActive?.telemetryObservedAtMonotonicMs == null ||
            telemetryAtMs > sameVehicleActive.telemetryObservedAtMonotonicMs)

    val rawBattery = (telemetry?.batteryLevelReported?.value?.value
        ?: telemetry?.batteryLevelEstimated?.value?.value)
        ?.toInt()
        ?.coerceIn(0, 100)
        ?.toUByte()
    val rawVoltage = telemetry?.voltage?.value?.value?.takeIf { it >= 0 }?.toUInt()
    val voltageObservedAtMs = telemetry?.voltageObservedAtMs?.milliseconds
    val voltageStillFresh = rawVoltage != null && (if (voltageObservedAtMs != null) {
        telemetrySampleIsFresh(voltageObservedAtMs, nowMonotonicMs)
    } else {
        telemetryIsFresh
    })
    val voltageObservedFreshly = if (voltageObservedAtMs != null) {
        voltageStillFresh &&
            (sameVehicleActive?.voltageObservedAtMonotonicMs == null ||
                voltageObservedAtMs > sameVehicleActive.voltageObservedAtMonotonicMs)
    } else {
        isNewerSample && rawVoltage != null
    }
    val isSpeedOrOtherOnlyDelta =
        voltageObservedAtMs != null && telemetryAtMs != null && voltageObservedAtMs != telemetryAtMs
    val batteryObservedFreshly = if (isNewerSample && rawBattery != null) {
        if (isSpeedOrOtherOnlyDelta) {
            rawBattery != sameVehicleActive?.batteryPercent
        } else {
            true
        }
    } else {
        false
    }

    val hasFreshBatteryOrVoltage = batteryObservedFreshly || voltageObservedFreshly
    // When either battery % or voltage updated freshly, retain any still-fresh sibling so
    // SQLite's atomic battery snapshot update never wipes the unchanged sibling to NULL.
    val resolvedBatteryPercent: UByte? = when {
        !hasFreshBatteryOrVoltage -> sameVehicleActive?.batteryPercent
        batteryObservedFreshly -> rawBattery
        voltageObservedFreshly && rawBattery != null && telemetryIsFresh -> rawBattery
        else -> sameVehicleActive?.batteryPercent
    }
    val resolvedVoltageMv: UInt? = when {
        !hasFreshBatteryOrVoltage -> sameVehicleActive?.voltageMv
        voltageObservedFreshly -> rawVoltage
        voltageStillFresh -> rawVoltage
        voltageObservedAtMs == null -> sameVehicleActive?.voltageMv
        else -> null
    }
    val incomingOdometer = if (isNewerSample) {
        telemetry.distance?.value?.value
    } else null

    val hasFreshBatteryPair =
        hasFreshBatteryOrVoltage && (resolvedBatteryPercent != null || resolvedVoltageMv != null)
    val batteryObservedAtMs = if (hasFreshBatteryPair) nowWallMs else sameVehicleActive?.batteryObservedAtMs
    val telemetryObservedAtMonotonicMs = if (isNewerSample) telemetryAtMs else sameVehicleActive?.telemetryObservedAtMonotonicMs
    val nextVoltageObservedAtMonotonicMs =
        if (voltageObservedFreshly) voltageObservedAtMs else sameVehicleActive?.voltageObservedAtMonotonicMs

    val current = GarageSnapshotState(
        platformIdentifier = id,
        displayName = displayName,
        vehicleKind = vehicleKind,
        batteryPercent = resolvedBatteryPercent,
        voltageMv = resolvedVoltageMv,
        odometerMm = incomingOdometer ?: sameVehicleActive?.odometerMm,
        batteryObservedAtMs = batteryObservedAtMs,
        persistedAtMs = sameVehiclePersisted?.persistedAtMs ?: nowWallMs,
        persistedAtMonotonicMs = sameVehiclePersisted?.persistedAtMonotonicMs ?: nowMonotonicMs,
        telemetryObservedAtMonotonicMs = telemetryObservedAtMonotonicMs,
        voltageObservedAtMonotonicMs = nextVoltageObservedAtMonotonicMs,
    )

    val monotonicElapsed = sameVehiclePersisted != null &&
        nowMonotonicMs >= sameVehiclePersisted.persistedAtMonotonicMs &&
        nowMonotonicMs - sameVehiclePersisted.persistedAtMonotonicMs >= 30_000uL

    val shouldPersist = sameVehiclePersisted == null ||
        sameVehiclePersisted.displayName != current.displayName ||
        sameVehiclePersisted.vehicleKind != current.vehicleKind ||
        (sameVehiclePersisted.batteryObservedAtMs == null && current.batteryObservedAtMs != null) ||
        (current.batteryPercent != null && current.batteryPercent != sameVehiclePersisted.batteryPercent) ||
        ((current.voltageMv != sameVehiclePersisted.voltageMv || current.odometerMm != sameVehiclePersisted.odometerMm) &&
            monotonicElapsed)

    return if (shouldPersist) {
        val persisted = current.copy(persistedAtMs = nowWallMs, persistedAtMonotonicMs = nowMonotonicMs)
        GarageSnapshotTransition(persisted, persisted)
    } else {
        GarageSnapshotTransition(current, null)
    }
}
