package lol.cutout

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.NotificationManager
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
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
    private var attached = true
    private var disposed = false
    private var confirmDialog: AlertDialog? = null

    init {
        reloadButton.setOnClickListener { refreshAccount() }
        deleteButton.setOnClickListener {
            if (isHostGone()) return@setOnClickListener
            confirmDialog?.dismiss()
            val dialog = AlertDialog.Builder(context)
                .setTitle(R.string.setup_account_confirm_title)
                .setMessage(R.string.setup_account_confirm_message)
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.setup_account_confirm_delete) { _, _ -> deleteAccount() }
                .create()
            confirmDialog = dialog
            dialog.setOnDismissListener {
                if (confirmDialog === dialog) confirmDialog = null
            }
            dialog.show()
            HorizonScreenChrome.styleDialog(context, dialog, positiveColor = HorizonTokens.CORAL)
        }
    }

    fun setAttached(value: Boolean) {
        attached = value
        if (!value) {
            confirmDialog?.dismiss()
            confirmDialog = null
        }
    }

    fun dispose() {
        disposed = true
        attached = false
        confirmDialog?.dismiss()
        confirmDialog = null
    }

    private fun isHostGone(): Boolean {
        if (disposed || !attached) return true
        val activity = context.findActivity()
        return activity != null && (activity.isFinishing || activity.isDestroyed)
    }

    fun refreshAccount() {
        if (accountBusy || isHostGone()) return
        accountBusy = true
        errorView.visibility = View.GONE
        reloadButton.isEnabled = false
        deleteButton.isEnabled = false
        statusView.text = context.getString(R.string.setup_account_loading)
        app.charging.refreshAccountCredentialState { result ->
            accountBusy = false
            if (isHostGone()) return@refreshAccountCredentialState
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
        if (accountBusy || isHostGone()) return
        accountBusy = true
        statusView.text = context.getString(R.string.setup_account_deleting)
        deleteButton.isEnabled = false
        app.charging.deleteAccount { result ->
            accountBusy = false
            if (isHostGone()) return@deleteAccount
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

private fun Context.findActivity(): Activity? {
    var current: Context = this
    while (current is ContextWrapper) {
        if (current is Activity) return current
        current = current.baseContext
    }
    return current as? Activity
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
    private val header = HorizonScreenChrome.buildHeader(context, "Permissions", "On this phone", HorizonHeaderStyle.DETAIL)
    private val bluetoothStatus = ui.text("", 14f, true)
    private val locationStatus = ui.text("", 14f, true)
    private val notificationsStatus = ui.text("", 14f, true)
    private val bluetoothRow: LinearLayout
    private val locationRow: LinearLayout
    private val notificationsRow: LinearLayout

    init {
        tag = "permissions.screen"
        isFillViewport = true
        setBackgroundColor(HorizonChromeColors.CANVAS)
        val page = ui.column().apply {
            setPadding(0, 0, 0, ui.dp(28))
        }
        addView(page)
        page.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        val body = ui.column().apply {
            setPadding(ui.dp(20), 0, ui.dp(20), 0)
        }
        page.addView(body, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        bluetoothRow = permissionRow("permissions.bluetooth", R.string.more_permission_bluetooth, bluetoothStatus) {
            if (hasBluetoothPermission()) onOpenAppSettings() else onBluetooth()
        }
        body.addView(bluetoothRow)
        locationRow = permissionRow("permissions.location", R.string.more_permission_location, locationStatus) {
            if (hasLocationPermission() && hasBackgroundLocationPermission()) onOpenAppSettings() else onLocation()
        }
        body.addView(locationRow)
        notificationsRow = permissionRow("permissions.notifications", R.string.more_permission_notifications, notificationsStatus) {
            if (hasNotificationPermission()) onOpenAppSettings() else onNotifications()
        }
        body.addView(notificationsRow)
        body.addView(HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.more_permissions_summary)), LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(20) })
        body.addView(HorizonScreenChrome.buildPrimaryButton(context, context.getString(R.string.more_permission_open_settings), "permissions.open_settings") { onOpenAppSettings() }, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        refresh()
    }

    /** Extends the header backdrop into the status-bar inset. */
    fun setTopInset(px: Int) {
        header.setTopInset(px)
    }

    fun refresh() {
        bindStatus(bluetoothStatus, hasBluetoothPermission())
        bluetoothRow.contentDescription = "${context.getString(R.string.more_permission_bluetooth)}, ${bluetoothStatus.text}"
        bindLocationStatus(locationStatus)
        locationRow.contentDescription = "${context.getString(R.string.more_permission_location)}, ${locationStatus.text}"
        bindStatus(notificationsStatus, hasNotificationPermission())
        notificationsRow.contentDescription = "${context.getString(R.string.more_permission_notifications)}, ${notificationsStatus.text}"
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
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
            }
        }
        descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
        setOnClickListener { onClick() }
        val title = context.getString(titleRes)
        contentDescription = title
        setBackgroundColor(HorizonChromeColors.CANVAS)
        addView(ui.text(title, 16f, false), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(12) })
        addView(statusView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
        addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16))
        for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
    }

    private fun bindStatus(view: TextView, allowed: Boolean) {
        view.text = context.getString(if (allowed) R.string.more_permission_allowed else R.string.more_permission_off)
        view.setTextColor(HorizonChromeColors.PEACH)
    }

    private fun bindLocationStatus(view: TextView) {
        val textRes = when {
            !hasLocationPermission() -> R.string.more_permission_off
            hasBackgroundLocationPermission() -> R.string.more_permission_always
            else -> R.string.more_permission_while_in_use
        }
        view.text = context.getString(textRes)
        view.setTextColor(HorizonChromeColors.PEACH)
    }

    private fun hasBluetoothPermission(): Boolean =
        context.checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) == PackageManager.PERMISSION_GRANTED &&
            context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED

    private fun hasLocationPermission(): Boolean =
        context.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
            context.checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

    private fun hasBackgroundLocationPermission(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.Q ||
            context.checkSelfPermission(Manifest.permission.ACCESS_BACKGROUND_LOCATION) == PackageManager.PERMISSION_GRANTED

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
    onBack: () -> Unit,
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val header = HorizonScreenChrome.buildHeader(context, context.getString(R.string.setup_account_section), "", HorizonHeaderStyle.DETAIL, onBack)
    private val statusView = HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.setup_account_loading), "account.status")
    private val errorView = ui.text("", 13f, color = ui.red).apply {
        tag = "account.error"
        visibility = View.GONE
    }
    private val reloadButton = HorizonScreenChrome.buildPrimaryButton(context, context.getString(R.string.setup_account_reload), "account.reload") { }.apply {
        visibility = View.GONE
    }
    private val deleteButton = HorizonScreenChrome.buildSecondaryButton(context, context.getString(R.string.setup_account_delete), "account.delete") { }.apply {
        visibility = View.GONE
    }
    private val controller = CommunityAccountController(context, app, statusView, errorView, reloadButton, deleteButton)

    init {
        tag = "account.screen"
        isFillViewport = true
        setBackgroundColor(HorizonChromeColors.CANVAS)
        val page = ui.column().apply {
            setPadding(0, 0, 0, ui.dp(28))
        }
        addView(page)
        page.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        val body = ui.column().apply {
            setPadding(ui.dp(20), 0, ui.dp(20), 0)
        }
        page.addView(body, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        body.addView(statusView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        body.addView(errorView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) })
        body.addView(reloadButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(14) })
        body.addView(deleteButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        refresh()
    }

    /** Extends the header backdrop into the status-bar inset. */
    fun setTopInset(px: Int) {
        header.setTopInset(px)
    }

    fun refresh() = controller.refreshAccount()

    fun dispose() = controller.dispose()

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        controller.setAttached(true)
    }

    override fun onDetachedFromWindow() {
        controller.setAttached(false)
        super.onDetachedFromWindow()
    }
}

/** Standalone Privacy policy and Support subpage reached directly from More. */
class PrivacySupportPanel(
    context: Context,
    onBack: () -> Unit,
    private val onOpenUrl: (String) -> Unit,
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val header = HorizonScreenChrome.buildHeader(context, context.getString(R.string.more_privacy_support), "", HorizonHeaderStyle.DETAIL, onBack)

    init {
        tag = "privacy_support.screen"
        isFillViewport = true
        setBackgroundColor(HorizonChromeColors.CANVAS)
        val page = ui.column().apply {
            setPadding(0, 0, 0, ui.dp(28))
        }
        addView(page)
        page.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        val body = ui.column().apply {
            setPadding(ui.dp(20), 0, ui.dp(20), 0)
        }
        page.addView(body, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        body.addView(ui.space(12))
        body.addView(HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.more_privacy_support_summary)), LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        body.addView(ui.space(20))

        val privacy = ui.navigationRow(context.getString(R.string.setup_privacy), CutoutSymbol.INFO) {
            onOpenUrl("https://cutout.lol/privacy-policy")
        }.apply { tag = "privacy_support.privacy" }
        val support = ui.navigationRow(context.getString(R.string.setup_support), CutoutSymbol.SIGNAL) {
            onOpenUrl("https://cutout.lol/support")
        }.apply { tag = "privacy_support.support" }
        body.addView(privacy, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        body.addView(ui.divider(), LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(1)))
        body.addView(support, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    /** Extends the header backdrop into the status-bar inset. */
    fun setTopInset(px: Int) {
        header.setTopInset(px)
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
