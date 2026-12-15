package lol.cutout

import android.Manifest
import android.app.AlertDialog
import android.app.NotificationManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileChargingSyncCredentialState

/** Shared Rust-backed community account status, reload, and deletion helper. */
private class CommunityAccountController(
    private val context: Context,
    private val app: CutoutApplication,
    private val statusView: TextView,
    private val errorView: TextView,
    private val reloadButton: TextView,
    private val deleteButton: TextView,
) {
    private var accountState = MobileChargingSyncCredentialState.MISSING
    private var accountBusy = false

    init {
        reloadButton.setOnClickListener { refreshAccount() }
        deleteButton.setOnClickListener {
            AlertDialog.Builder(context)
                .setTitle(R.string.setup_account_confirm_title)
                .setMessage(R.string.setup_account_confirm_message)
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.setup_account_confirm_delete) { _, _ -> deleteAccount() }
                .show()
        }
    }

    fun refreshAccount() {
        if (accountBusy) return
        accountBusy = true
        errorView.visibility = View.GONE
        reloadButton.isEnabled = false
        deleteButton.isEnabled = false
        statusView.text = context.getString(R.string.setup_account_loading)
        app.charging.refreshAccountCredentialState { result ->
            accountBusy = false
            result.onSuccess { state ->
                accountState = state
                statusView.text = context.getString(state.accountStatusLabel())
                errorView.visibility = View.GONE
            }.onFailure {
                accountState = MobileChargingSyncCredentialState.UNREADABLE
                statusView.text = context.getString(R.string.setup_account_load_failed)
                errorView.text = context.getString(R.string.setup_account_load_failed)
                errorView.visibility = View.VISIBLE
            }
            reloadButton.isEnabled = !accountBusy
            reloadButton.visibility = if (errorView.visibility == View.VISIBLE || accountState == MobileChargingSyncCredentialState.REGISTRATION_STARTED) View.VISIBLE else View.GONE
            deleteButton.visibility = if (accountState == MobileChargingSyncCredentialState.READY || accountState == MobileChargingSyncCredentialState.DELETION_PENDING) View.VISIBLE else View.GONE
            deleteButton.text = context.getString(if (accountState == MobileChargingSyncCredentialState.DELETION_PENDING) R.string.setup_account_retry_delete else R.string.setup_account_delete)
            deleteButton.isEnabled = !accountBusy
            reloadButton.text = context.getString(R.string.setup_account_reload)
        }
    }

    private fun deleteAccount() {
        accountBusy = true
        statusView.text = context.getString(R.string.setup_account_deleting)
        deleteButton.isEnabled = false
        app.charging.deleteAccount { result ->
            accountBusy = false
            result.onSuccess {
                accountState = app.charging.status.credentialState
                statusView.text = context.getString(R.string.setup_account_deleted)
                errorView.visibility = View.GONE
            }.onFailure {
                accountState = app.charging.status.credentialState
                statusView.text = context.getString(R.string.setup_account_retry_description)
                errorView.text = context.getString(R.string.setup_account_delete_failed)
                errorView.visibility = View.VISIBLE
            }
            reloadButton.isEnabled = true
            deleteButton.visibility = if (accountState == MobileChargingSyncCredentialState.DELETION_PENDING || accountState == MobileChargingSyncCredentialState.READY) View.VISIBLE else View.GONE
            deleteButton.text = context.getString(if (accountState == MobileChargingSyncCredentialState.DELETION_PENDING) R.string.setup_account_retry_delete else R.string.setup_account_delete)
            deleteButton.isEnabled = !accountBusy
            reloadButton.visibility = View.VISIBLE
        }
    }
}

/** Standalone Permissions subpage reached directly from More. */
class PermissionsPanel(
    context: Context,
    private val onBluetooth: () -> Unit,
    private val onLocation: () -> Unit,
    private val onNotifications: () -> Unit,
    private val onOpenAppSettings: () -> Unit,
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val bluetoothStatus = ui.text("", 14f, true)
    private val locationStatus = ui.text("", 14f, true)
    private val notificationsStatus = ui.text("", 14f, true)

    init {
        tag = "permissions.screen"
        isFillViewport = true
        setBackgroundColor(HorizonChromeColors.CANVAS)
        val page = ui.column().apply {
            setPadding(ui.dp(20), 0, ui.dp(20), ui.dp(28))
        }
        addView(page)
        page.addView(HorizonScreenChrome.buildHeader(context, "Permissions", "On this phone", HorizonHeaderStyle.DETAIL), LinearLayout.LayoutParams(-1, -2).apply {
            leftMargin = -ui.dp(20)
            rightMargin = -ui.dp(20)
        })

        page.addView(permissionRow("permissions.bluetooth", R.string.more_permission_bluetooth, bluetoothStatus) {
            if (hasBluetoothPermission()) onOpenAppSettings() else onBluetooth()
        })
        page.addView(permissionRow("permissions.location", R.string.more_permission_location, locationStatus) {
            if (hasLocationPermission()) onOpenAppSettings() else onLocation()
        })
        page.addView(permissionRow("permissions.notifications", R.string.more_permission_notifications, notificationsStatus) {
            if (hasNotificationPermission()) onOpenAppSettings() else onNotifications()
        })
        page.addView(HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.more_permissions_summary)), LayoutParams(-1, -2).apply { topMargin = ui.dp(20) })
        page.addView(HorizonScreenChrome.buildPrimaryButton(context, context.getString(R.string.more_permission_open_settings), "permissions.open_settings") { onOpenAppSettings() }, LayoutParams(-1, -2).apply { topMargin = ui.dp(12) })
        refresh()
    }

    fun refresh() {
        bindStatus(bluetoothStatus, hasBluetoothPermission())
        bindStatus(locationStatus, hasLocationPermission())
        bindStatus(notificationsStatus, hasNotificationPermission())
    }

    private fun permissionRow(
        rowTag: String,
        titleRes: Int,
        statusView: TextView,
        onClick: () -> Unit,
    ): LinearLayout = ui.row().apply {
        tag = rowTag
        minimumHeight = ui.dp(60)
        setPadding(0, ui.dp(14), 0, ui.dp(14))
        gravity = Gravity.CENTER_VERTICAL
        isClickable = true
        isFocusable = true
        setOnClickListener { onClick() }
        val title = context.getString(titleRes)
        contentDescription = title
        setBackgroundColor(HorizonChromeColors.CANVAS)
        addView(ui.text(title, 16f, false), LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = ui.dp(12) })
        addView(statusView, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = ui.dp(8) })
        addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16))
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
    }

    private fun bindStatus(view: TextView, allowed: Boolean) {
        view.text = context.getString(if (allowed) R.string.more_permission_allowed else R.string.more_permission_off)
        view.setTextColor(if (allowed) HorizonChromeColors.MINT else HorizonChromeColors.PEACH)
    }

    private fun hasBluetoothPermission(): Boolean =
        context.checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) == PackageManager.PERMISSION_GRANTED &&
            context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED

    private fun hasLocationPermission(): Boolean =
        context.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
            context.checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

    private fun hasNotificationPermission(): Boolean {
        val manager = context.getSystemService(NotificationManager::class.java)
        val notificationsEnabled = manager?.areNotificationsEnabled() ?: true
        return if (Build.VERSION.SDK_INT >= 33) {
            notificationsEnabled && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        } else {
            notificationsEnabled
        }
    }
}

/** Standalone Community account subpage reached directly from More. */
class CommunityAccountPanel(
    context: Context,
    app: CutoutApplication,
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val statusView = ui.text(context.getString(R.string.setup_account_loading), 14f, color = ui.muted).apply {
        tag = "account.status"
    }
    private val errorView = ui.text("", 13f, color = ui.red).apply {
        tag = "account.error"
        visibility = View.GONE
    }
    private val reloadButton = ui.action(context.getString(R.string.setup_account_reload)) { }.apply {
        tag = "account.reload"
        visibility = View.GONE
    }
    private val deleteButton = ui.action(context.getString(R.string.setup_account_delete), primary = true) { }.apply {
        tag = "account.delete"
        visibility = View.GONE
    }
    private val controller = CommunityAccountController(context, app, statusView, errorView, reloadButton, deleteButton)

    init {
        tag = "account.screen"
        isFillViewport = true
        setBackgroundColor(ui.background)
        val page = ui.column().apply {
            setPadding(ui.dp(24), ui.dp(20), ui.dp(24), ui.dp(28))
        }
        addView(page)
        page.addView(ui.title(context.getString(R.string.setup_account_section)))
        page.addView(ui.space(20))
        val card = ui.column().apply {
            background = ui.rounded(18)
            setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
            addView(statusView, LayoutParams(-1, -2))
            addView(errorView, LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            addView(reloadButton, LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
            addView(deleteButton, LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        }
        page.addView(card, LayoutParams(-1, -2))
        refresh()
    }

    fun refresh() = controller.refreshAccount()
}

/** Standalone Privacy policy and Support subpage reached directly from More. */
class PrivacySupportPanel(
    context: Context,
    private val onOpenUrl: (String) -> Unit,
) : ScrollView(context) {
    private val ui = CutoutUi(context)

    init {
        tag = "privacy_support.screen"
        isFillViewport = true
        setBackgroundColor(ui.background)
        val page = ui.column().apply {
            setPadding(ui.dp(24), ui.dp(20), ui.dp(24), ui.dp(28))
        }
        addView(page)
        page.addView(ui.title(context.getString(R.string.more_privacy_support)))
        page.addView(ui.space(4))
        page.addView(ui.text(context.getString(R.string.more_privacy_support_summary), 15f, color = ui.muted))
        page.addView(ui.space(20))

        val card = ui.column().apply { background = ui.rounded(18) }
        card.addView(ui.navigationRow(context.getString(R.string.setup_privacy), CutoutSymbol.INFO) {
            onOpenUrl("https://cutout.lol/privacy-policy")
        }.apply { tag = "privacy_support.privacy" })
        card.addView(ui.divider())
        card.addView(ui.navigationRow(context.getString(R.string.setup_support), CutoutSymbol.SIGNAL) {
            onOpenUrl("https://cutout.lol/support")
        }.apply { tag = "privacy_support.support" })
        page.addView(card, LayoutParams(-1, -2))
    }
}

/** Legacy Setup view retained for unit test compatibility; navigation routes directly from More. */
class SetupPanel(
    context: Context,
    private val app: CutoutApplication,
    private val onMusic: () -> Unit,
    private val onCaptures: () -> Unit,
    private val onLocation: () -> Unit,
    private val onNotifications: () -> Unit,
    private val onOpenUrl: (String) -> Unit,
    private val onRideDisplay: () -> Unit = {},
    private val onWatches: () -> Unit = {},
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val page = ui.column()
    private val error = ui.text("", 14f, color = ui.orange)
    private val retrySettings = ui.action(context.getString(R.string.setup_retry)) { reload() }.apply {
        tag = "setup.retry"
        visibility = View.GONE
    }
    private var binding = false
    private val autostart = toggle(context.getString(R.string.setup_ride_autostart)) { enabled ->
        app.rides.withCore({ it.setRideAutostartEnabled(enabled) }) { result ->
            finishSettingChange(result)
        }
    }
    private val accountStatus = ui.text(context.getString(R.string.setup_account_loading), 14f, color = ui.muted)
    private val accountError = ui.text("", 13f, color = ui.red)
    private val accountReload = ui.action(context.getString(R.string.setup_account_reload)) { }.apply { visibility = View.GONE }
    private val accountDelete = ui.action(context.getString(R.string.setup_account_delete), primary = true) { }.apply { visibility = View.GONE }
    private val accountController = CommunityAccountController(
        context,
        app,
        accountStatus,
        accountError,
        accountReload,
        accountDelete,
    )

    init {
        setBackgroundColor(ui.background)
        page.setPadding(ui.dp(24), ui.dp(20), ui.dp(24), ui.dp(28))
        addView(page)
        page.addView(ui.title(context.getString(R.string.setup)))
        page.addView(ui.space(20))
        page.addView(autostart)
        page.addView(ui.space(12))
        page.addView(ui.action(context.getString(R.string.ride_display_settings), onClick = onRideDisplay).apply {
            tag = "setup.ride-display"
        })
        page.addView(ui.space(20))
        page.addView(ui.action(context.getString(R.string.watches_title), onClick = onWatches).apply {
            tag = "setup.watches"
        })
        page.addView(ui.space(20))
        page.addView(ui.action(context.getString(R.string.music), onClick = onMusic))
        page.addView(ui.space(20))
        page.addView(ui.action(context.getString(R.string.captures), onClick = onCaptures))
        page.addView(ui.space(20))
        page.addView(ui.action(context.getString(R.string.setup_location), onClick = onLocation))
        page.addView(ui.action(context.getString(R.string.setup_notifications), onClick = onNotifications))
        page.addView(ui.space(20))
        page.addView(ui.action(context.getString(R.string.setup_privacy)) { onOpenUrl("https://cutout.lol/privacy-policy") })
        page.addView(ui.action(context.getString(R.string.setup_support)) { onOpenUrl("https://cutout.lol/support") })
        page.addView(ui.space(20))
        page.addView(section(R.string.setup_account_section) {
            addView(accountStatus, LayoutParams(-1, -2))
            addView(accountError, LayoutParams(-1, -2))
            addView(accountReload, LayoutParams(-1, -2))
            addView(accountDelete, LayoutParams(-1, -2))
        })
        page.addView(error)
        error.visibility = View.GONE
        page.addView(retrySettings)
        reload()
    }

    fun reload(clearFailure: Boolean = true) {
        if (clearFailure) {
            error.visibility = View.GONE
            retrySettings.visibility = View.GONE
            accountController.refreshAccount()
        }
        autostart.isEnabled = false
        app.rides.withCore({ it.rideAutostartEnabled() }) { result ->
            result.onSuccess { binding = true; autostart.isChecked = it; binding = false; autostart.isEnabled = true }
                .onFailure { showFailure(R.string.setup_load_failed) }
        }
    }

    private fun section(title: Int, content: LinearLayout.() -> Unit): LinearLayout = ui.column().apply {
        background = ui.rounded(18)
        setPadding(ui.dp(16), ui.dp(12), ui.dp(16), ui.dp(12))
        addView(ui.text(context.getString(title), 15f, true), LayoutParams(-1, -2))
        addView(ui.space(8))
        content()
    }

    private fun <T> finishSettingChange(result: Result<T>) {
        if (result.isSuccess) {
            reload()
        } else {
            showFailure()
            // Read back the effective value without clearing the write failure.
            reload(clearFailure = false)
        }
    }

    private fun toggle(title: String, changed: (Boolean) -> Unit) = Switch(context).apply {
        text = title; textSize = 17f; setTextColor(ui.foreground)
        setPadding(0, ui.dp(12), 0, ui.dp(12)); minHeight = ui.dp(48)
        isEnabled = false
        setOnCheckedChangeListener { _, selected -> if (!binding) { isEnabled = false; changed(selected) } }
    }

    private fun showFailure(message: Int = R.string.setup_save_failed) {
        error.text = context.getString(message)
        error.visibility = View.VISIBLE
        retrySettings.visibility = View.VISIBLE
    }
}

private fun MobileChargingSyncCredentialState.accountStatusLabel(): Int = when (this) {
    MobileChargingSyncCredentialState.MISSING -> R.string.setup_account_no_account
    MobileChargingSyncCredentialState.REGISTRATION_STARTED -> R.string.setup_account_registration_uncertain
    MobileChargingSyncCredentialState.READY -> R.string.setup_account_active
    MobileChargingSyncCredentialState.DELETION_PENDING -> R.string.setup_account_retry_description
    MobileChargingSyncCredentialState.DELETED -> R.string.setup_account_deleted
    MobileChargingSyncCredentialState.UNREADABLE -> R.string.setup_account_load_failed
}
