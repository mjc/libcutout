package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.DialogInterface
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import java.text.DateFormat
import java.util.Date
import java.util.Locale
import uniffi.cutout_mobile_ffi.DiscoveryCandidateAction
import uniffi.cutout_mobile_ffi.DiscoveryCandidateSection
import uniffi.cutout_mobile_ffi.DiscoveryCandidateSupport
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto

internal fun formatGarageReadingAge(context: Context, observedAtMs: ULong?, nowMs: Long): String {
    if (observedAtMs == null || observedAtMs == 0uL) {
        return context.getString(R.string.garage_saved_earlier)
    }
    val observedLong = observedAtMs.toLong()
    val safeNow = maxOf(nowMs, observedLong)
    val ageMs = safeNow - observedLong
    val minutes = ageMs / 60_000L
    val hours = ageMs / 3_600_000L
    val days = ageMs / 86_400_000L
    return when {
        minutes < 1L -> context.getString(R.string.garage_saved_just_now)
        hours < 1L -> context.getString(R.string.garage_saved_minutes_ago, minutes.toInt())
        days < 1L -> context.getString(R.string.garage_saved_hours_ago, hours.toInt())
        else -> context.getString(R.string.garage_saved_days_ago, days.toInt())
    }
}

/** Native Android rendering of the Horizon device picker. The bottom navigation belongs to the host. */
class DevicePickerPanel(
    context: Context,
    private val onScan: () -> Unit,
    private val onOpenSettings: () -> Unit,
    @Suppress("unused") private val onOpenConfiguration: () -> Unit = {},
    private val onConnect: (String) -> Unit,
    private val onRenameGarageVehicle: (String, String?) -> Unit = { _, _ -> },
    private val onRemoveGarageVehicle: (String) -> Unit = {},
    private val onStartDemo: (MobileDemoVehicleProfileDto) -> Unit = {},
    private val nowWallClockMs: () -> Long = System::currentTimeMillis,
    private val onToggleAutoConnect: (Boolean) -> Unit = {},
    private val onOpenLastRide: ((MobileRideRecordDto) -> Unit)? = null,
    private val onFindAnother: () -> Unit = {},
    private val onStopScan: () -> Unit = {},
) : ScrollView(context) {
    private val appContext = context
    private val ui = CutoutUi(appContext)
    internal enum class PageMode { DEVICES, GARAGE, SCAN, DEMO }

    internal var onDetailBack: (() -> Unit)? = null
    internal var onScanFromFindAnother: (() -> Unit)? = null
    internal var onOpenMap: (() -> Unit)? = null
    private var pageMode = PageMode.DEVICES
    private var demoReturnMode = PageMode.DEVICES
    private var lastTopInset = 0
    private var activeDialog: AlertDialog? = null
    private var lastSubtitleText = "Bluetooth on"
    private val content = ui.column()
    private lateinit var bodyContent: LinearLayout
    private val horizonHeader = HorizonScreenChrome.buildHeader(
        appContext,
        appContext.getString(R.string.picker_title),
        "Bluetooth on",
        HorizonHeaderStyle.ROOT,
    )
    private val detailHeader = HorizonScreenChrome.buildHeader(
        appContext,
        "",
        "",
        HorizonHeaderStyle.DETAIL,
        onBack = { onDetailBack?.invoke() ?: handleBack() },
    ).apply { visibility = View.GONE }

    private val lastVehicleCard = ui.column().apply {
        tag = "picker_last_vehicle_card"
        setPadding(0, 0, 0, ui.dp(8))
        setBackgroundColor(HorizonChromeColors.CANVAS)
        visibility = View.GONE
    }
    private val lastVehicleIcon = GarageVehicleIcon(appContext)
    private val lastVehicleName = ui.text("", 25f, true, HorizonChromeColors.INK).apply {
        tag = "picker_last_name"
        letterSpacing = -0.02f
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastVehicleSubtitle = ui.text("", 13.5f, false, HorizonChromeColors.MUTED_INK).apply {
        tag = "picker_last_subtitle"
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastVehiclePresenceDot = View(appContext).apply {
        background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(HorizonChromeColors.MINT)
        }
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        visibility = View.GONE
    }
    private val lastVehiclePresence = ui.text("", 13.5f, true, HorizonChromeColors.MUTED_INK).apply {
        tag = "picker_last_presence"
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastVehiclePresenceRow = ui.row().apply {
        gravity = Gravity.CENTER_VERTICAL
        val dotSize = (6.5f * resources.displayMetrics.density).toInt().coerceAtLeast(1)
        addView(
            lastVehiclePresenceDot,
            LinearLayout.LayoutParams(dotSize, dotSize).apply { marginEnd = ui.dp(6) },
        )
        addView(
            lastVehiclePresence,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
    }
    private val lastVehicleConnect = Button(appContext).apply {
        tag = "picker_last_connect"
        isAllCaps = false
        includeFontPadding = false
        setSingleLine(true)
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
        textSize = 16f
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        elevation = 0f
        stateListAnimator = null
        val targetHeight = ui.dp(56)
        minHeight = targetHeight
        minimumHeight = targetHeight
        setPadding(ui.dp(18), ui.dp(12), ui.dp(18), ui.dp(12))
    }
    private val lastVehicleRetryNote = buildHorizonNote("").apply {
        tag = "picker_last_retry_note"
        visibility = View.GONE
    }

    private var bindingAutoConnect = false
    private val autoConnectSwitch = Switch(appContext).apply {
        tag = "picker_auto_connect"
        contentDescription = appContext.getString(R.string.picker_auto_connect)
        isChecked = true
        isEnabled = true
        HorizonScreenChrome.applyHorizonSwitchStyle(this, appContext)
        setOnCheckedChangeListener { _, checked ->
            if (bindingAutoConnect) return@setOnCheckedChangeListener
            onToggleAutoConnect(checked)
        }
    }

    private var useMetricUnits: Boolean = false
    private var lastSavedRide: MobileRideRecordDto? = null
    private val lastRideSectionLabel = buildSectionHeading(appContext.getString(R.string.picker_last_saved_ride)).apply {
        visibility = View.GONE
    }
    private val lastRideCard = ui.row().apply {
        tag = "picker_last_ride_card"
        gravity = Gravity.CENTER_VERTICAL
        setPadding(0, ui.dp(10), 0, ui.dp(10))
        background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        minimumHeight = ui.dp(60)
        isClickable = true
        isFocusable = true
        visibility = View.GONE
        accessibilityDelegate = object : AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
            }
        }
        descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
        setOnClickListener { lastSavedRide?.let { onOpenLastRide?.invoke(it) } }
    }
    private val lastRideTitle = ui.text("", 16f, true, HorizonChromeColors.INK).apply {
        tag = "picker_last_ride_title"
        maxLines = 2
        setSingleLine(false)
        setLineSpacing(ui.dp(2).toFloat(), 1f)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastRideMetrics = ui.text("", 13.5f, false, HorizonChromeColors.MUTED_INK).apply {
        tag = "picker_last_ride_metrics"
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastRideThumbnail = RouteThumbnail(appContext).apply {
        contentDescription = appContext.getString(R.string.picker_last_saved_ride)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    private val nearbyHeader = buildSectionHeading(appContext.getString(R.string.picker_nearby_status)).apply {
        tag = "picker_nearby_header"
    }
    private val garageNavRow = HorizonScreenChrome.buildFlatRow(
        appContext,
        appContext.getString(R.string.garage_section_title),
        appContext.getString(R.string.picker_manage_saved_vehicles),
        leadingIcon = CutoutIcon(CutoutSymbol.GARAGE, HorizonChromeColors.PEACH),
        tag = "picker_garage_nav",
        showChevron = true,
        showBottomDivider = true,
    ) { navigateTo(PageMode.GARAGE) }.apply { visibility = View.GONE }
    private val scanNavRow = HorizonScreenChrome.buildFlatRow(
        appContext,
        appContext.getString(R.string.picker_find_another_vehicle),
        leadingIcon = CutoutIcon(CutoutSymbol.SIGNAL, HorizonChromeColors.PEACH),
        tag = "picker_scan_nav",
        showChevron = true,
        showBottomDivider = true,
    ) { navigateTo(PageMode.SCAN) }.apply { visibility = View.GONE }
    private val demoNavRow = HorizonScreenChrome.buildFlatRow(
        appContext,
        "Try a demo",
        leadingIcon = CutoutIcon(CutoutSymbol.PLAY, HorizonChromeColors.PEACH),
        tag = "picker_demo_nav",
        showChevron = true,
        showBottomDivider = true,
    ) { navigateTo(PageMode.DEMO) }.apply { visibility = View.GONE }
    private val openMapRow = HorizonScreenChrome.buildFlatRow(
        appContext,
        appContext.getString(R.string.picker_open_map),
        leadingIcon = CutoutIcon(CutoutSymbol.MAP, HorizonChromeColors.PEACH),
        tag = "picker_open_map",
        showChevron = true,
        showBottomDivider = true,
    ) { onOpenMap?.invoke() }.apply { visibility = View.GONE }
    private val emptyGarageNote = buildHorizonNote("Find your first vehicle or try the demo.").apply {
        tag = "picker_garage_empty_note"
        visibility = View.GONE
    }
    private val garageFindAnotherButton = HorizonScreenChrome.buildPrimaryButton(
        appContext,
        appContext.getString(R.string.picker_find_another_vehicle),
        tag = "picker_garage_find_another",
    ) { navigateTo(PageMode.SCAN) }.apply { visibility = View.GONE }
    private val scanToggleButton = HorizonScreenChrome.buildSecondaryButton(
        appContext,
        "Stop scan",
        tag = "picker_scan_stop",
    ) {
        if (lastPresentation.scanning) {
            onStopScan()
            if (pageMode == PageMode.SCAN) {
                navigateTo(PageMode.DEVICES)
            }
        } else {
            onScan()
        }
    }
    private val scanFooter = ui.column().apply {
        tag = "picker_scan_footer"
        visibility = View.GONE
        addView(
            scanToggleButton,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
            },
        )
        addView(
            HorizonScreenChrome.buildFlatRow(
                appContext,
                "Can’t find a vehicle?",
                leadingIcon = CutoutIcon(CutoutSymbol.BLUETOOTH, HorizonChromeColors.PEACH),
                tag = "picker_scan_cant_find",
                showChevron = true,
                showBottomDivider = true,
            ) { onOpenSettings() },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(8)
            },
        )
    }
    private val autoConnectCard = ui.row().apply {
        tag = "picker_auto_connect_card"
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = ui.dp(54)
        setPadding(0, ui.dp(10), 0, ui.dp(10))
        setBackgroundColor(HorizonChromeColors.CANVAS)
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        addView(
            ui.text(appContext.getString(R.string.picker_auto_connect), 16f, false, HorizonChromeColors.INK).apply {
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(12) },
        )
        addView(autoConnectSwitch)
    }
    private val demoSection = ui.column().apply {
        tag = "picker_demo_section"
        setPadding(0, 0, 0, 0)
    }
    private var lastRecoveryVisible = false

    private val garageSection = ui.column().apply {
        tag = "picker_garage_section"
        visibility = View.GONE
    }
    private val garageRows = ui.column().apply { tag = "picker_garage_rows" }
    private val garageRowViews = linkedMapOf<String, GarageRow>()
    private var garageVehicles: List<MobileGarageVehicleDto> = emptyList()
    private var renderedGarageOrder: List<String> = emptyList()
    private var lastPresentation = BlePresentation()
    private var lastPermitted = true
    private var lastEnabled = true
    private var lastHasScanned = false
    private var hasRendered = false
    private var pendingGarageConnectId: String? = null

    private val status = ui.row()
    private val rows = ui.column()
    private val rowViews = linkedMapOf<String, DeviceRow>()

    private val recoveryPanel = ui.column().apply {
        tag = "picker_recovery"
        setPadding(0, ui.dp(6), 0, ui.dp(6))
        setBackgroundColor(HorizonChromeColors.CANVAS)
    }
    private val recoveryTitle = ui.text("", 15f, true, HorizonChromeColors.INK).apply {
        tag = "picker_recovery_title"
    }
    private val recoverySubtitle = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK).apply {
        tag = "picker_recovery_subtitle"
    }
    private val recoveryText = buildHorizonNote("")
    private val recoveryAction = Button(appContext).apply {
        tag = "picker_recovery_primary"
        isAllCaps = false
        includeFontPadding = false
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        textSize = 16f
        elevation = 0f
        stateListAnimator = null
        minHeight = ui.dp(56)
        minimumHeight = ui.dp(56)
        setPadding(ui.dp(18), 0, ui.dp(18), 0)
        setTextColor(HorizonChromeColors.BANNER_INK)
        background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.PEACH, 14f)
    }
    private val settingsAction = HorizonScreenChrome.buildSecondaryButton(
        appContext,
        appContext.getString(R.string.picker_open_settings),
        tag = "picker_recovery_settings",
    ) { onOpenSettings() }
    private var renderedOrder: List<String> = emptyList()
    private var renderedRecovery: List<Boolean>? = null

    private enum class GarageActionState { CONNECT, CONNECTING, RETRY }

    private data class DemoProfileButtonSpec(
        val profile: MobileDemoVehicleProfileDto,
        val vehicleKind: MobileVehicleKindDto,
        val labelRes: Int,
        val buttonTag: String,
    )

    private val demoProfileButtons = listOf(
        DemoProfileButtonSpec(
            MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE,
            MobileVehicleKindDto.ELECTRIC_UNICYCLE,
            R.string.demo_profile_euc,
            "demo_profile_euc",
        ),
        DemoProfileButtonSpec(
            MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD,
            MobileVehicleKindDto.ESKATE,
            R.string.demo_profile_eskate,
            "demo_profile_eskate",
        ),
        DemoProfileButtonSpec(
            MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD,
            MobileVehicleKindDto.ONEWHEEL,
            R.string.demo_profile_vesc,
            "demo_profile_vesc",
        ),
        DemoProfileButtonSpec(
            MobileDemoVehicleProfileDto.ELECTRIC_SCOOTER,
            MobileVehicleKindDto.SCOOTER,
            R.string.demo_profile_scooter,
            "demo_profile_scooter",
        ),
        DemoProfileButtonSpec(
            MobileDemoVehicleProfileDto.ELECTRIC_BIKE,
            MobileVehicleKindDto.EBIKE,
            R.string.demo_profile_ebike,
            "demo_profile_ebike",
        ),
        DemoProfileButtonSpec(
            MobileDemoVehicleProfileDto.ELECTRIC_MOTORCYCLE,
            MobileVehicleKindDto.EMOTO,
            R.string.demo_profile_emoto,
            "demo_profile_emoto",
        ),
    )

    init {
        isFillViewport = true
        clipToPadding = false
        setBackgroundColor(HorizonChromeColors.CANVAS)
        content.setPadding(0, 0, 0, ui.dp(28))
        addView(content, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        horizonHeader.titleView.contentDescription = appContext.getString(R.string.picker_title)
        content.addView(
            horizonHeader,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        content.addView(
            detailHeader,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        bodyContent = ui.column().apply {
            setPadding(ui.dp(20), 0, ui.dp(20), 0)
        }
        content.addView(
            bodyContent,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        val recoveryHeadingRow = ui.column().apply {
            addView(recoveryTitle)
            addView(
                recoverySubtitle,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(2)
                },
            )
        }
        recoveryPanel.addView(
            recoveryHeadingRow,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        recoveryPanel.addView(
            recoveryText,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        recoveryPanel.addView(
            recoveryAction,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
            },
        )
        recoveryPanel.addView(
            settingsAction,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(10)
            },
        )
        bodyContent.addView(
            recoveryPanel,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(14)
                bottomMargin = ui.dp(14)
            },
        )

        buildLastConnectedCard()
        bodyContent.addView(
            lastVehicleCard,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        bodyContent.addView(
            autoConnectCard,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(6)
            },
        )

        bodyContent.addView(
            garageNavRow,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(4)
            },
        )
        bodyContent.addView(
            scanNavRow,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        bodyContent.addView(
            nearbyHeader,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(20)
            },
        )

        status.apply {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(36)
            setPadding(0, ui.dp(6), 0, ui.dp(8))
            foreground = null
        }
        val indicator = FrameLayout(appContext)
        indicator.addView(
            ui.icon(CutoutSymbol.BLUETOOTH, HorizonChromeColors.PEACH, 18).apply { tag = "picker_status_glyph" },
            FrameLayout.LayoutParams(ui.dp(18), ui.dp(18), Gravity.CENTER),
        )
        val spinner = ProgressBar(appContext).apply {
            tag = "picker_spinner"
            isIndeterminate = true
            indeterminateTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
        }
        indicator.addView(spinner, FrameLayout.LayoutParams(ui.dp(18), ui.dp(18), Gravity.CENTER))
        status.addView(indicator, LinearLayout.LayoutParams(ui.dp(20), ui.dp(20)))
        val statusText = ui.text("", 14f, false, HorizonChromeColors.MUTED_INK).apply {
            tag = "picker_status_text"
        }
        status.addView(
            statusText,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = ui.dp(10) },
        )
        bodyContent.addView(
            status,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(6)
            },
        )

        bodyContent.addView(
            rows,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(4)
            },
        )
        bodyContent.addView(
            scanFooter,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        buildLastRideCard()
        bodyContent.addView(
            lastRideSectionLabel,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(18)
            },
        )
        bodyContent.addView(
            lastRideCard,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(4)
            },
        )

        val garageHint = ui.text("Tap a vehicle to connect.", 12.5f, false, HorizonChromeColors.MUTED_INK)
        garageSection.addView(
            garageRows,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        garageSection.addView(
            garageHint,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(8)
            },
        )
        bodyContent.addView(
            garageSection,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(4)
            },
        )
        bodyContent.addView(
            emptyGarageNote,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(12)
            },
        )
        bodyContent.addView(
            garageFindAnotherButton,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(16)
            },
        )
        bodyContent.addView(
            demoNavRow,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(4)
            },
        )
        bodyContent.addView(
            openMapRow,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        demoProfileButtons.forEachIndexed { index, spec ->
            val label = appContext.getString(spec.labelRes)
            val demoRow = buildDemoVehicleRow(spec, index, label)
            demoSection.addView(
                demoRow,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        bodyContent.addView(
            demoSection,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }

    /** Extends the root and detail header backdrops into the status-bar inset. */
    fun setTopInset(px: Int) {
        val safePx = px.coerceAtLeast(0)
        if (lastTopInset == safePx) return
        lastTopInset = safePx
        horizonHeader.setTopInset(safePx)
        detailHeader.setTopInset(safePx)
    }

    /** Updates saved garage vehicles and refreshes their rows against current connection state. */
    fun setGarageVehicles(vehicles: List<MobileGarageVehicleDto>) {
        garageVehicles = vehicles
        renderGarage()
        if (hasRendered) {
            renderNearby(lastPresentation, lastPermitted, lastEnabled, lastHasScanned)
        }
    }

    /** Updates the persisted Auto-connect toggle without triggering a save callback. */
    fun setAutoConnect(enabled: Boolean) {
        bindingAutoConnect = true
        try {
            autoConnectSwitch.isChecked = enabled
            autoConnectSwitch.isEnabled = true
        } finally {
            bindingAutoConnect = false
        }
    }

    /** Updates the unit system used for saved ride distance and garage odometer values. */
    fun setUseMetricUnits(enabled: Boolean) {
        if (useMetricUnits == enabled) return
        useMetricUnits = enabled
        lastSavedRide?.let(::setLastSavedRide)
        renderGarage()
    }

    /** Updates the 1-tap Last saved ride shortcut on Devices, omitting it when empty. */
    fun setLastSavedRide(ride: MobileRideRecordDto?) {
        lastSavedRide = ride
        if (ride == null) {
            lastRideCard.visibility = View.GONE
            lastRideSectionLabel.visibility = View.GONE
            return
        }
        val recorded = if (ride.createdAtMilliseconds == 0uL) {
            appContext.getString(R.string.ride_map_untitled)
        } else {
            DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT, Locale.getDefault())
                .format(Date(ride.createdAtMilliseconds.toLong()))
        }
        val vehicleName = ride.associatedVehicleName?.takeIf(String::isNotBlank)
            ?: ride.candidateVehicleName?.takeIf(String::isNotBlank)
        if (vehicleName != null) {
            val formatted = SpannableStringBuilder(recorded)
            formatted.append('\n')
            val start = formatted.length
            formatted.append(vehicleName)
            val end = formatted.length
            formatted.setSpan(StyleSpan(Typeface.NORMAL), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            formatted.setSpan(RelativeSizeSpan(0.84f), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            formatted.setSpan(
                ForegroundColorSpan(HorizonChromeColors.MUTED_INK),
                start,
                end,
                Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
            )
            lastRideTitle.text = formatted
        } else {
            lastRideTitle.text = recorded
        }
        val distanceText = RideMetricFormatting.rideDistance(appContext, ride.summary.distanceMillimetres, useMetricUnits = useMetricUnits)
        val durationText = when (val elapsed = ride.summary.elapsedTime) {
            is MobileRideElapsedTimeDto.Complete -> RideMetricFormatting.duration(elapsed.durationMilliseconds)
            is MobileRideElapsedTimeDto.Partial -> "≥ ${RideMetricFormatting.duration(elapsed.durationMilliseconds)}"
            MobileRideElapsedTimeDto.Unavailable -> "--"
        }
        lastRideMetrics.text = "$distanceText · $durationText"
        val spokenTitle = if (vehicleName != null) "$recorded, $vehicleName" else recorded
        lastRideCard.contentDescription = "${appContext.getString(R.string.picker_last_saved_ride)}: $spokenTitle, $distanceText, $durationText"
        applyPageVisibility()
    }

    /** Refreshes visible presentation while retaining row views for stable device identities. */
    fun render(value: BlePresentation, permitted: Boolean, enabled: Boolean, hasScanned: Boolean) {
        lastPresentation = value
        lastPermitted = permitted
        lastEnabled = enabled
        lastHasScanned = hasScanned
        hasRendered = true
        val tokenPlatformId = value.session?.connection?.token?.platformIdentifier
        if (!permitted || !enabled || tokenPlatformId != null ||
            (value.phase == NativePhase.IDLE && !value.problem)
        ) {
            pendingGarageConnectId = null
        }
        renderGarage()
        renderNearby(value, permitted, enabled, hasScanned)
    }

    private fun renderNearby(value: BlePresentation, permitted: Boolean, enabled: Boolean, hasScanned: Boolean) {
        val statusText = status.findViewWithTag<TextView>("picker_status_text")
        val spinner = status.findViewWithTag<ProgressBar>("picker_spinner")
        val statusGlyph = status.findViewWithTag<View>("picker_status_glyph")
        val permissionNeeded = !permitted
        val bluetoothOff = permitted && !enabled
        val readiness = value.session?.connection?.readiness
        val connecting = readiness == MobileConnectionReadinessDto.PENDING ||
            readiness == null && value.phase != NativePhase.IDLE
        val connected = readiness == MobileConnectionReadinessDto.VERIFIED

        lastSubtitleText = when {
            permissionNeeded -> "Access needed"
            bluetoothOff -> "Bluetooth off"
            connected -> appContext.getString(R.string.picker_status_live)
            connecting -> appContext.getString(R.string.picker_status_connecting)
            else -> "Bluetooth on"
        }
        horizonHeader.updateSubtitle(lastSubtitleText)

        val relevantDevices = value.devices.filter { device ->
            val candidate = device.candidate ?: return@filter false
            candidate.isPickerCandidate && candidate.section in setOf(
                DiscoveryCandidateSection.SUPPORTED,
                DiscoveryCandidateSection.PROBE_FIRST,
            )
        }
        val message = when {
            permissionNeeded -> appContext.getString(R.string.picker_status_permission_denied)
            bluetoothOff -> appContext.getString(R.string.picker_status_bluetooth_unavailable)
            connecting -> appContext.getString(R.string.picker_status_connecting)
            connected -> appContext.getString(R.string.picker_status_live)
            readiness == MobileConnectionReadinessDto.FAILED -> appContext.getString(R.string.picker_status_connection_failed)
            readiness == MobileConnectionReadinessDto.RECORD_ONLY -> appContext.getString(R.string.picker_status_record_only)
            readiness == MobileConnectionReadinessDto.CONFLICTED -> appContext.getString(R.string.picker_status_conflicted)
            value.scanning -> appContext.getString(R.string.picker_status_scanning)
            value.problem -> appContext.getString(R.string.picker_status_scan_problem)
            hasScanned && relevantDevices.isEmpty() -> appContext.getString(R.string.picker_status_no_devices)
            hasScanned -> appContext.getString(R.string.picker_status_scan_complete)
            else -> appContext.getString(R.string.picker_status_starting)
        }
        val isScan = pageMode == PageMode.SCAN
        val hideRedundantScanText = isScan && !permissionNeeded && !bluetoothOff && !connecting && !connected &&
            !value.problem &&
            readiness != MobileConnectionReadinessDto.FAILED &&
            readiness != MobileConnectionReadinessDto.RECORD_ONLY &&
            readiness != MobileConnectionReadinessDto.CONFLICTED &&
            (value.scanning || (hasScanned && relevantDevices.isNotEmpty()))
        statusText.text = if (hideRedundantScanText) "" else message
        statusText.visibility = if (hideRedundantScanText) View.GONE else View.VISIBLE
        statusText.setTextColor(
            when {
                connected -> HorizonChromeColors.MINT
                permissionNeeded || bluetoothOff || value.problem || value.scanning ||
                    readiness == MobileConnectionReadinessDto.FAILED -> HorizonChromeColors.PEACH
                else -> HorizonChromeColors.MUTED_INK
            },
        )
        val showsActivity = value.scanning || connecting
        spinner.visibility = if (showsActivity) View.VISIBLE else View.GONE
        statusGlyph.visibility = if (showsActivity || hideRedundantScanText) View.GONE else View.VISIBLE
        status.foreground = if (hideRedundantScanText) null else BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        status.minimumHeight = ui.dp(if (hideRedundantScanText) 28 else 36)

        val garageIds = garageVehicles.mapTo(hashSetOf()) { it.platformIdentifier.lowercase(Locale.US) }
        val discovered = relevantDevices.filterNot { garageIds.contains(it.id.lowercase(Locale.US)) }
        val activeIds = discovered.mapTo(hashSetOf()) { it.id }
        val staleIds = rowViews.keys.filterNot(activeIds::contains)
        staleIds.forEach { id -> rowViews.remove(id)?.let(rows::removeView) }
        discovered.forEachIndexed { index, device ->
            val row = rowViews.getOrPut(device.id) {
                DeviceRow(device.id).also {
                    rows.addView(
                        it,
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ),
                    )
                }
            }
            row.update(device, index)
        }
        reorderRowsIfNeeded(discovered.map { it.id })
        updateRecovery(permissionNeeded, bluetoothOff, value.problem, hasScanned && relevantDevices.isEmpty())
        applyPageVisibility()
    }

    internal fun cancelPendingConnect() {
        if (pendingGarageConnectId == null) return
        pendingGarageConnectId = null
        renderGarage()
        if (hasRendered) {
            renderNearby(lastPresentation, lastPermitted, lastEnabled, lastHasScanned)
        }
    }

    internal fun isScanningPage(): Boolean = pageMode == PageMode.SCAN

    internal fun showsInlineScan(): Boolean =
        pageMode == PageMode.DEVICES && garageVehicles.isEmpty() && lastPermitted && lastEnabled

    internal fun openMode(mode: PageMode) = navigateTo(mode)

    fun handleBack(): Boolean {
        if (pageMode == PageMode.DEVICES) return false
        if (pageMode == PageMode.SCAN && lastPresentation.scanning) {
            onStopScan()
        }
        val target = if (pageMode == PageMode.DEMO) demoReturnMode else PageMode.DEVICES
        navigateTo(target)
        return true
    }

    fun saveUiState(): Bundle = Bundle().apply {
        putString(STATE_PAGE_MODE_KEY, pageMode.name)
        putInt(STATE_SCROLL_Y_KEY, scrollY)
    }

    fun restoreUiState(saved: Bundle?) {
        if (saved == null) return
        pageMode = saved.getString(STATE_PAGE_MODE_KEY)?.let { name ->
            PageMode.entries.firstOrNull { it.name == name }
        } ?: PageMode.DEVICES
        applyPageVisibility()
        val targetScrollY = saved.getInt(STATE_SCROLL_Y_KEY, 0).coerceAtLeast(0)
        if (targetScrollY > 0) {
            post { scrollTo(0, targetScrollY) }
        }
    }

    override fun onDetachedFromWindow() {
        activeDialog?.dismiss()
        activeDialog = null
        super.onDetachedFromWindow()
    }

    private fun trackDialog(dialog: AlertDialog) {
        activeDialog?.dismiss()
        activeDialog = dialog
        dialog.setOnDismissListener {
            if (activeDialog === dialog) activeDialog = null
        }
    }

    private fun navigateTo(next: PageMode) {
        if (pageMode == next) {
            if (next == PageMode.SCAN && !lastPresentation.scanning) {
                onFindAnother()
                (onScanFromFindAnother ?: onScan)()
            }
            return
        }
        if (next == PageMode.DEMO) {
            demoReturnMode = if (pageMode == PageMode.GARAGE) PageMode.GARAGE else PageMode.DEVICES
        }
        pageMode = next
        scrollTo(0, 0)
        applyPageVisibility()
        if (next == PageMode.SCAN) {
            onFindAnother()
            if (!lastPresentation.scanning) {
                (onScanFromFindAnother ?: onScan)()
            }
        }
    }

    private fun applyPageVisibility() {
        val hasGarage = garageVehicles.isNotEmpty()
        val hasLastRide = lastSavedRide != null
        val isDevices = pageMode == PageMode.DEVICES
        val isGarage = pageMode == PageMode.GARAGE
        val isScan = pageMode == PageMode.SCAN
        val isDemo = pageMode == PageMode.DEMO
        val showInlineScanOnDevices = isDevices && !hasGarage && lastPermitted && lastEnabled

        horizonHeader.setTopInset(lastTopInset)
        detailHeader.setTopInset(lastTopInset)
        horizonHeader.visibility = if (isDevices) View.VISIBLE else View.GONE
        detailHeader.visibility = if (isDevices) View.GONE else View.VISIBLE
        if (isGarage) {
            val count = garageVehicles.size
            detailHeader.updateTitle(appContext.getString(R.string.garage_section_title))
            detailHeader.updateSubtitle("$count saved ${if (count == 1) "vehicle" else "vehicles"}")
        } else if (isScan) {
            detailHeader.updateTitle("Nearby")
            detailHeader.updateSubtitle(
                if (lastPresentation.scanning) "Scanning for vehicles…" else lastSubtitleText,
            )
        } else if (isDemo) {
            detailHeader.updateTitle("Demo")
            detailHeader.updateSubtitle("Simulated vehicles")
        }

        lastVehicleCard.visibility = if (isDevices && hasGarage) View.VISIBLE else View.GONE
        autoConnectCard.visibility = if (isDevices && hasGarage) View.VISIBLE else View.GONE
        garageNavRow.visibility = if (isDevices) View.VISIBLE else View.GONE
        scanNavRow.visibility = if (isDevices) View.VISIBLE else View.GONE
        lastRideSectionLabel.visibility = if (isDevices && hasLastRide) View.VISIBLE else View.GONE
        lastRideCard.visibility = if (isDevices && hasLastRide) View.VISIBLE else View.GONE

        garageSection.visibility = if (isGarage && hasGarage) View.VISIBLE else View.GONE
        emptyGarageNote.visibility = if (isGarage && !hasGarage) View.VISIBLE else View.GONE
        garageFindAnotherButton.visibility = if (isGarage) View.VISIBLE else View.GONE
        demoNavRow.visibility = if (isDevices || isGarage) View.VISIBLE else View.GONE
        val bluetoothBlocked = !lastPermitted || !lastEnabled
        openMapRow.visibility = if (isDevices && bluetoothBlocked && onOpenMap != null) View.VISIBLE else View.GONE

        nearbyHeader.visibility = View.GONE
        val showScanStream = isScan || showInlineScanOnDevices
        status.visibility = if (showScanStream) {
            val hideIdleDone = isScan && !lastPresentation.scanning &&
                !lastRecoveryVisible &&
                lastPermitted && lastEnabled && lastHasScanned &&
                lastPresentation.session?.connection?.readiness == null
            if (hideIdleDone) View.GONE else View.VISIBLE
        } else {
            View.GONE
        }
        rows.visibility = if (showScanStream) View.VISIBLE else View.GONE
        recoveryPanel.visibility = if ((isScan && lastRecoveryVisible) || (isDevices && bluetoothBlocked)) {
            View.VISIBLE
        } else {
            View.GONE
        }
        val recoveryIndex = when {
            isDevices && bluetoothBlocked -> 0
            isScan && lastRecoveryVisible -> bodyContent.indexOfChild(scanFooter).coerceAtLeast(0)
            else -> 0
        }
        val currentRecoveryIndex = if (recoveryPanel.parent === bodyContent) bodyContent.indexOfChild(recoveryPanel) else -1
        if (currentRecoveryIndex != recoveryIndex) {
            if (currentRecoveryIndex >= 0) {
                bodyContent.removeView(recoveryPanel)
            }
            val insertIndex = recoveryIndex.coerceIn(0, bodyContent.childCount)
            bodyContent.addView(
                recoveryPanel,
                insertIndex,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(14)
                    bottomMargin = ui.dp(14)
                },
            )
        }
        scanToggleButton.text = if (lastPresentation.scanning) {
            "Stop scan"
        } else {
            appContext.getString(R.string.picker_scan_again)
        }
        scanFooter.visibility = if (isScan) {
            View.VISIBLE
        } else {
            View.GONE
        }

        demoSection.visibility = if (isDemo) View.VISIBLE else View.GONE
    }

    private fun buildSectionHeading(title: String): TextView =
        ui.text(title, 13.5f, true, HorizonChromeColors.PEACH).apply {
            isAccessibilityHeading = true
            letterSpacing = 0.01f
        }

    private fun buildHorizonNote(text: String): TextView =
        HorizonScreenChrome.buildInfoBox(appContext, text).apply {
            setLineSpacing(ui.dp(3).toFloat(), 1f)
        }

    private fun buildPairRow(label: String, value: String, showDivider: Boolean = true): LinearLayout =
        ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(50)
            setPadding(0, ui.dp(10), 0, ui.dp(10))
            setBackgroundColor(HorizonChromeColors.CANVAS)
            if (showDivider) {
                foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            }
            addView(
                ui.text(label, 15f, false, HorizonChromeColors.INK),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(12) },
            )
            addView(
                ui.text(value, 15f, false, HorizonChromeColors.PEACH).apply {
                    typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                    gravity = Gravity.END
                },
            )
        }

    private fun buildDemoVehicleRow(spec: DemoProfileButtonSpec, index: Int, label: String): LinearLayout {
        val kindText = vehicleKindLabel(spec.vehicleKind)
        return ui.row().apply {
            tag = spec.buttonTag
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(60)
            setPadding(0, ui.dp(10), 0, ui.dp(10))
            background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            isClickable = true
            isFocusable = true
            contentDescription = "$label, $kindText"
            setOnClickListener { onStartDemo(spec.profile) }
            accessibilityDelegate = object : AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.className = Button::class.java.name
                }
            }
            descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
            addView(
                GarageVehicleIcon(appContext).apply {
                    kind = horizonVehicleKind(spec.vehicleKind)
                    accentColor = VEHICLE_ROW_ACCENTS[index % VEHICLE_ROW_ACCENTS.size]
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LinearLayout.LayoutParams(ui.dp(52), ui.dp(36)),
            )
            val labels = ui.column().apply {
                addView(
                    ui.text(label, 16f, false, HorizonChromeColors.INK).apply {
                        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                        maxLines = 1
                        setSingleLine(true)
                        ellipsize = TextUtils.TruncateAt.END
                    },
                )
                addView(
                    ui.text(kindText, 13f, false, HorizonChromeColors.MUTED_INK).apply {
                        maxLines = 1
                        setSingleLine(true)
                        ellipsize = TextUtils.TruncateAt.END
                    },
                    LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                    ).apply { topMargin = ui.dp(2) },
                )
            }
            addView(
                labels,
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginStart = ui.dp(8)
                    marginEnd = ui.dp(8)
                },
            )
            addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16))
            for (childIndex in 0 until childCount) {
                getChildAt(childIndex).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            }
        }
    }

    private fun buildLastConnectedCard() {
        val vehicleRow = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        lastVehicleIcon.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        val labels = ui.column().apply {
            addView(
                buildSectionHeading(appContext.getString(R.string.picker_last_connected)).apply {
                    maxLines = 1
                    setSingleLine(true)
                },
            )
            addView(
                lastVehicleName,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(4)
                },
            )
            addView(
                lastVehicleSubtitle,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(2)
                },
            )
            addView(
                lastVehiclePresenceRow,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(4)
                },
            )
        }
        vehicleRow.addView(
            labels,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(12) },
        )
        vehicleRow.addView(lastVehicleIcon, LinearLayout.LayoutParams(ui.dp(108), ui.dp(76)))
        lastVehicleCard.addView(vehicleRow)
        lastVehicleCard.addView(
            lastVehicleConnect,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(14) },
        )
        lastVehicleCard.addView(
            lastVehicleRetryNote,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(12)
            },
        )
    }

    private fun buildLastRideCard() {
        lastRideCard.addView(
            lastRideThumbnail,
            LinearLayout.LayoutParams(ui.dp(54), ui.dp(54)).apply { marginEnd = ui.dp(12) },
        )
        val labels = ui.column().apply {
            addView(lastRideTitle)
            addView(
                lastRideMetrics,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(3)
                },
            )
        }
        lastRideCard.addView(
            labels,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(10) },
        )
        lastRideCard.addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16))
        for (index in 0 until lastRideCard.childCount) {
            lastRideCard.getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        }
    }

    private fun vehicleKindLabel(kind: MobileVehicleKindDto): String = when (kind) {
        MobileVehicleKindDto.ELECTRIC_UNICYCLE -> ui.label("vesc.vehicle.electric_unicycle")
        MobileVehicleKindDto.ONEWHEEL -> ui.label("vesc.vehicle.float")
        MobileVehicleKindDto.EBIKE -> ui.label("vesc.vehicle.bike")
        MobileVehicleKindDto.ESKATE -> ui.label("vesc.vehicle.skateboard")
        MobileVehicleKindDto.SCOOTER -> ui.label("device.type.scooter")
        MobileVehicleKindDto.EMOTO -> ui.label("device.type.emoto")
        MobileVehicleKindDto.UNKNOWN -> ui.label("vesc.vehicle.unknown")
    }

    private fun horizonVehicleKind(kind: MobileVehicleKindDto): HorizonVehicleKind = when (kind) {
        MobileVehicleKindDto.ELECTRIC_UNICYCLE, MobileVehicleKindDto.UNKNOWN -> HorizonVehicleKind.EUC
        MobileVehicleKindDto.ONEWHEEL -> HorizonVehicleKind.ONEWHEEL
        MobileVehicleKindDto.ESKATE -> HorizonVehicleKind.SKATEBOARD
        MobileVehicleKindDto.SCOOTER -> HorizonVehicleKind.SCOOTER
        MobileVehicleKindDto.EBIKE -> HorizonVehicleKind.E_BIKE
        MobileVehicleKindDto.EMOTO -> HorizonVehicleKind.E_MOTO
    }

    private fun nearbyVehicleKind(device: NearbyPev): HorizonVehicleKind {
        val category = device.candidate?.productCategory.orEmpty().lowercase(Locale.US)
        return when {
            "motorcycle" in category || "moto" in category -> HorizonVehicleKind.E_MOTO
            "bike" in category || "bicycle" in category -> HorizonVehicleKind.E_BIKE
            "scooter" in category -> HorizonVehicleKind.SCOOTER
            "skate" in category || "eskate" in category -> HorizonVehicleKind.SKATEBOARD
            "onewheel" in category || "one wheel" in category -> HorizonVehicleKind.ONEWHEEL
            else -> HorizonVehicleKind.EUC
        }
    }

    private fun renderLastConnected() {
        val hero = garageVehicles.firstOrNull()
        if (hero == null) {
            lastVehicleCard.visibility = View.GONE
            return
        }
        lastVehicleCard.visibility = View.VISIBLE
        lastVehicleIcon.kind = horizonVehicleKind(hero.vehicleKind)
        lastVehicleIcon.accentColor = HorizonChromeColors.PEACH

        val customNickname = hero.nickname?.trim()?.takeIf { it.isNotEmpty() }
        val primaryName = customNickname ?: hero.displayName
        lastVehicleName.text = primaryName
        val kindText = vehicleKindLabel(hero.vehicleKind)
        val showSubtitle = customNickname != null &&
            !customNickname.equals(hero.displayName, ignoreCase = true) &&
            !hero.displayName.equals(primaryName, ignoreCase = true)
        if (showSubtitle) {
            lastVehicleSubtitle.text = if (kindText.equals(hero.displayName, ignoreCase = true)) {
                hero.displayName
            } else {
                "$kindText · ${hero.displayName}"
            }
            lastVehicleSubtitle.visibility = View.VISIBLE
        } else {
            lastVehicleSubtitle.text = ""
            lastVehicleSubtitle.visibility = View.GONE
        }

        val heroId = hero.platformIdentifier
        val isNearby = lastPresentation.session?.connection?.token?.platformIdentifier
            ?.equals(heroId, ignoreCase = true) == true ||
            lastPresentation.devices.any { it.id.equals(heroId, ignoreCase = true) }
        lastVehiclePresenceDot.visibility = if (isNearby) View.VISIBLE else View.GONE
        lastVehiclePresence.text = if (isNearby) {
            appContext.getString(R.string.picker_nearby_status)
        } else {
            appContext.getString(R.string.picker_out_of_reach_status)
        }
        lastVehiclePresence.setTextColor(if (isNearby) HorizonChromeColors.MINT else HorizonChromeColors.MUTED_INK)

        when (garageActionState(heroId)) {
            GarageActionState.CONNECT -> {
                lastVehicleConnect.isEnabled = true
                lastVehicleConnect.text = appContext.getString(R.string.picker_connect)
                lastVehicleConnect.setTextColor(HorizonChromeColors.BANNER_INK)
                lastVehicleConnect.background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.PEACH, 14f)
                lastVehicleConnect.contentDescription = appContext.getString(R.string.picker_connect_device, primaryName)
                lastVehicleConnect.setOnClickListener {
                    if (lastPermitted && lastEnabled) {
                        pendingGarageConnectId = heroId
                        renderGarage()
                    }
                    onConnect(heroId)
                }
                lastVehicleRetryNote.visibility = View.GONE
            }
            GarageActionState.CONNECTING -> {
                lastVehicleConnect.isEnabled = false
                lastVehicleConnect.text = appContext.getString(R.string.garage_connecting)
                lastVehicleConnect.setTextColor(HorizonChromeColors.MUTED_INK)
                lastVehicleConnect.background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.SECONDARY_BUTTON_FILL, 14f)
                lastVehicleConnect.contentDescription = appContext.getString(R.string.garage_connecting)
                lastVehicleConnect.setOnClickListener(null)
                lastVehicleRetryNote.visibility = View.GONE
            }
            GarageActionState.RETRY -> {
                lastVehicleConnect.isEnabled = true
                lastVehicleConnect.text = appContext.getString(R.string.garage_retry)
                lastVehicleConnect.setTextColor(HorizonChromeColors.BANNER_INK)
                lastVehicleConnect.background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.PEACH, 14f)
                lastVehicleConnect.contentDescription = "${appContext.getString(R.string.garage_retry)} $primaryName"
                lastVehicleConnect.setOnClickListener {
                    if (lastPermitted && lastEnabled) {
                        pendingGarageConnectId = heroId
                        renderGarage()
                    }
                    onConnect(heroId)
                }
                lastVehicleRetryNote.text = "Couldn’t connect to $primaryName. Check that it’s awake and nearby."
                lastVehicleRetryNote.visibility = View.VISIBLE
            }
        }
    }

    private fun renderGarage() {
        renderLastConnected()
        if (garageVehicles.isEmpty()) {
            garageRows.removeAllViews()
            garageRowViews.clear()
            renderedGarageOrder = emptyList()
            applyPageVisibility()
            return
        }
        val activeIds = garageVehicles.mapTo(hashSetOf()) { it.platformIdentifier }
        val staleIds = garageRowViews.keys.filterNot(activeIds::contains)
        staleIds.forEach { id -> garageRowViews.remove(id)?.let(garageRows::removeView) }
        val nowMs = nowWallClockMs()
        garageVehicles.forEachIndexed { index, vehicle ->
            val row = garageRowViews.getOrPut(vehicle.platformIdentifier) {
                GarageRow(vehicle.platformIdentifier).also {
                    garageRows.addView(
                        it,
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ),
                    )
                }
            }
            row.update(vehicle, index, garageActionState(vehicle.platformIdentifier), nowMs)
        }
        reorderGarageRowsIfNeeded(garageVehicles.map { it.platformIdentifier })
        applyPageVisibility()
    }

    private fun reorderGarageRowsIfNeeded(order: List<String>) {
        if (order == renderedGarageOrder) return
        order.forEachIndexed { index, id ->
            val row = garageRowViews[id] ?: return@forEachIndexed
            if (garageRows.getChildAt(index) !== row) {
                garageRows.removeView(row)
                garageRows.addView(
                    row,
                    index,
                    LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                    ),
                )
            }
        }
        renderedGarageOrder = order
    }

    private fun garageActionState(platformId: String): GarageActionState {
        val connection = lastPresentation.session?.connection
        val tokenId = connection?.token?.platformIdentifier
        val readiness = connection?.readiness
        if (tokenId == platformId) {
            return when {
                readiness == MobileConnectionReadinessDto.PENDING ||
                    (readiness == null && lastPresentation.phase != NativePhase.IDLE) -> GarageActionState.CONNECTING
                readiness == MobileConnectionReadinessDto.FAILED ||
                    readiness == MobileConnectionReadinessDto.CONFLICTED ||
                    readiness == MobileConnectionReadinessDto.RECORD_ONLY ||
                    (lastPresentation.problem && readiness != MobileConnectionReadinessDto.VERIFIED) -> GarageActionState.RETRY
                else -> GarageActionState.CONNECT
            }
        }
        if (tokenId == null && pendingGarageConnectId == platformId) {
            return when {
                lastPresentation.problem -> GarageActionState.RETRY
                else -> GarageActionState.CONNECTING
            }
        }
        return GarageActionState.CONNECT
    }

    private fun reorderRowsIfNeeded(order: List<String>) {
        if (order == renderedOrder) return
        order.forEachIndexed { index, id ->
            val row = rowViews[id] ?: return@forEachIndexed
            if (rows.getChildAt(index) !== row) {
                rows.removeView(row)
                rows.addView(
                    row,
                    index,
                    LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                    ),
                )
            }
        }
        renderedOrder = order
    }

    private fun updateRecovery(permissionNeeded: Boolean, bluetoothOff: Boolean, failed: Boolean, empty: Boolean) {
        val key = listOf(permissionNeeded, bluetoothOff, failed, empty)
        if (key == renderedRecovery) return
        renderedRecovery = key
        val visible = permissionNeeded || bluetoothOff || failed || empty
        lastRecoveryVisible = visible
        if (!visible) return
        when {
            permissionNeeded -> {
                recoveryTitle.text = "Bluetooth access"
                recoveryTitle.setTextColor(HorizonChromeColors.PEACH)
                recoverySubtitle.visibility = View.GONE
            }
            bluetoothOff -> {
                recoveryTitle.text = "Bluetooth access"
                recoveryTitle.setTextColor(HorizonChromeColors.PEACH)
                recoverySubtitle.visibility = View.GONE
            }
            failed -> {
                recoveryTitle.text = "Nearby"
                recoveryTitle.setTextColor(HorizonChromeColors.INK)
                recoverySubtitle.text = "Scan interrupted"
                recoverySubtitle.visibility = View.VISIBLE
            }
            else -> {
                recoveryTitle.text = "Nearby"
                recoveryTitle.setTextColor(HorizonChromeColors.INK)
                recoverySubtitle.text = "No vehicles in range"
                recoverySubtitle.visibility = View.VISIBLE
            }
        }
        val message = when {
            permissionNeeded -> appContext.getString(R.string.picker_permission_detail)
            bluetoothOff -> appContext.getString(R.string.picker_bluetooth_detail)
            failed -> appContext.getString(R.string.picker_problem_detail)
            else -> appContext.getString(R.string.picker_empty_detail)
        }
        recoveryText.text = message
        recoveryText.visibility = View.VISIBLE
        recoveryAction.text = when {
            permissionNeeded -> appContext.getString(R.string.picker_allow_nearby)
            bluetoothOff -> appContext.getString(R.string.picker_enable_bluetooth)
            failed -> appContext.getString(R.string.picker_try_again)
            else -> appContext.getString(R.string.picker_scan_again)
        }
        recoveryAction.setOnClickListener { onScan() }
        settingsAction.visibility = if (permissionNeeded) View.VISIBLE else View.GONE
    }

    private fun styleHorizonDialog(
        dialog: AlertDialog,
        positiveColor: Int = HorizonChromeColors.PEACH,
        negativeColor: Int = HorizonChromeColors.MUTED_INK,
        hideButtonPanel: Boolean = false,
    ) {
        HorizonScreenChrome.styleDialog(
            appContext,
            dialog,
            positiveColor = positiveColor,
            negativeColor = negativeColor,
            hideTitlePanel = true,
        )
        if (hideButtonPanel) {
            val buttonPanelId = appContext.resources.getIdentifier("buttonPanel", "id", "android")
            if (buttonPanelId != 0) {
                dialog.findViewById<View>(buttonPanelId)?.visibility = View.GONE
            }
        }
    }

    private inner class DeviceRow(private val platformId: String) : LinearLayout(appContext) {
        private val name = ui.text("", 16f, false, HorizonChromeColors.INK).apply {
            tag = "picker_name:$platformId"
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        private val identity = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK).apply {
            tag = "picker_identity:$platformId"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        private val statusBadge = ui.text("", 12.5f, true, HorizonChromeColors.BANNER_INK).apply {
            tag = "picker_status:$platformId"
            setPadding(ui.dp(10), ui.dp(5), ui.dp(10), ui.dp(5))
            visibility = View.GONE
        }
        private val info = FrameLayout(context)
        private val chevron = ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16)
        private var latest: NearbyPev? = null
        private val glyph = GarageVehicleIcon(appContext)

        init {
            tag = "picker_row:$platformId"
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(64)
            setPadding(0, ui.dp(10), 0, ui.dp(10))
            background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            accessibilityDelegate = object : AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    if (host.isClickable) info.className = Button::class.java.name
                }
            }

            glyph.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            addView(glyph, LayoutParams(ui.dp(52), ui.dp(36)))
            val labels = ui.column().apply {
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                addView(name)
                addView(
                    identity,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(2)
                    },
                )
            }
            addView(
                labels,
                LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginStart = ui.dp(8)
                    marginEnd = ui.dp(8)
                },
            )
            statusBadge.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            addView(
                statusBadge,
                LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginEnd = ui.dp(6)
                },
            )
            info.apply {
                tag = "picker_details:$platformId"
                isClickable = true
                isFocusable = true
                minimumWidth = ui.dp(40)
                minimumHeight = ui.dp(40)
                contentDescription = appContext.getString(R.string.picker_details)
                accessibilityDelegate = object : AccessibilityDelegate() {
                    override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                        super.onInitializeAccessibilityNodeInfo(host, info)
                        info.className = Button::class.java.name
                    }
                }
                descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
                val circle = FrameLayout(appContext).apply {
                    isDuplicateParentStateEnabled = true
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                    background = HorizonScreenChrome.clickableBackground(appContext, ROUND_BUTTON_FILL, 18f)
                    addView(
                        ui.icon(CutoutSymbol.INFO, HorizonChromeColors.MUTED_INK, 18),
                        FrameLayout.LayoutParams(ui.dp(18), ui.dp(18), Gravity.CENTER),
                    )
                }
                addView(circle, FrameLayout.LayoutParams(ui.dp(34), ui.dp(34), Gravity.CENTER))
                setOnClickListener { latest?.let(::showDetails) }
            }
            addView(
                info,
                LayoutParams(ui.dp(40), ui.dp(40)).apply { marginEnd = ui.dp(4) },
            )
            chevron.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            addView(chevron, LayoutParams(ui.dp(16), ui.dp(16)))
        }

        fun update(device: NearbyPev, index: Int) {
            latest = device
            val candidate = device.candidate ?: return
            name.text = candidate.displayName
            val supported = candidate.support == DiscoveryCandidateSupport.SUPPORTED
            name.setTextColor(
                if (supported) {
                    HorizonChromeColors.INK
                } else {
                    Color.argb(
                        164,
                        Color.red(HorizonChromeColors.INK),
                        Color.green(HorizonChromeColors.INK),
                        Color.blue(HorizonChromeColors.INK),
                    )
                },
            )
            identity.setTextColor(
                if (supported) {
                    HorizonChromeColors.MUTED_INK
                } else {
                    Color.argb(
                        128,
                        Color.red(HorizonChromeColors.INK),
                        Color.green(HorizonChromeColors.INK),
                        Color.blue(HorizonChromeColors.INK),
                    )
                },
            )
            val action = candidate.recommendedAction
            val canAct = action == DiscoveryCandidateAction.USE || action == DiscoveryCandidateAction.PROBE
            val secondaryIdentity = device.advertisedName?.takeIf {
                it.isNotBlank() && it != candidate.displayName
            }
            val subText = secondaryIdentity ?: if (canAct) "Tap to connect" else null
            identity.text = subText.orEmpty()
            identity.visibility = if (subText == null) View.GONE else View.VISIBLE
            glyph.kind = nearbyVehicleKind(device)
            glyph.accentColor = VEHICLE_ROW_ACCENTS[index % VEHICLE_ROW_ACCENTS.size]
            chevron.visibility = if (canAct) View.VISIBLE else View.INVISIBLE

            val actionState = if (canAct) garageActionState(device.id) else GarageActionState.CONNECT
            when {
                !canAct -> {
                    statusBadge.visibility = View.GONE
                    isClickable = false
                    isFocusable = false
                    contentDescription = candidate.displayName
                    setOnClickListener(null)
                }
                actionState == GarageActionState.CONNECT -> {
                    statusBadge.visibility = View.GONE
                    isClickable = true
                    isFocusable = true
                    contentDescription = appContext.getString(R.string.picker_connect_device, candidate.displayName)
                    setOnClickListener {
                        if (lastPermitted && lastEnabled) {
                            pendingGarageConnectId = device.id
                            update(device, index)
                            renderGarage()
                        }
                        onConnect(device.id)
                    }
                }
                actionState == GarageActionState.CONNECTING -> {
                    statusBadge.text = appContext.getString(R.string.garage_connecting)
                    statusBadge.setTextColor(HorizonChromeColors.MUTED_INK)
                    statusBadge.background = HorizonScreenChrome.roundedDrawable(
                        appContext,
                        HorizonChromeColors.SECONDARY_BUTTON_FILL,
                        radiusDp = 12f,
                    )
                    statusBadge.visibility = View.VISIBLE
                    isClickable = false
                    isFocusable = false
                    contentDescription = appContext.getString(R.string.garage_connecting)
                    setOnClickListener(null)
                }
                actionState == GarageActionState.RETRY -> {
                    statusBadge.text = appContext.getString(R.string.garage_retry)
                    statusBadge.setTextColor(HorizonChromeColors.BANNER_INK)
                    statusBadge.background = HorizonScreenChrome.roundedDrawable(
                        appContext,
                        HorizonChromeColors.PEACH,
                        radiusDp = 12f,
                    )
                    statusBadge.visibility = View.VISIBLE
                    isClickable = true
                    isFocusable = true
                    contentDescription = "${appContext.getString(R.string.garage_retry)} ${candidate.displayName}"
                    setOnClickListener {
                        if (lastPermitted && lastEnabled) {
                            pendingGarageConnectId = device.id
                            update(device, index)
                            renderGarage()
                        }
                        onConnect(device.id)
                    }
                }
            }
            info.contentDescription = appContext.getString(R.string.picker_details_for_device, candidate.displayName)
        }

        private fun showDetails(device: NearbyPev) {
            val candidate = device.candidate ?: return
            var dialog: AlertDialog? = null
            val body = ScrollView(appContext).apply {
                setBackgroundColor(HorizonChromeColors.CANVAS)
                val outer = ui.column()
                outer.addView(
                    HorizonScreenChrome.buildHeader(
                        appContext,
                        candidate.displayName,
                        candidate.productCategory,
                        HorizonHeaderStyle.DETAIL,
                        onBack = { dialog?.dismiss() },
                    ),
                    LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                    ),
                )
                val inner = ui.column().apply {
                    setPadding(ui.dp(20), 0, ui.dp(20), ui.dp(16))
                    addView(
                        buildPairRow(appContext.getString(R.string.picker_device_identifier), device.id),
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { topMargin = ui.dp(4) },
                    )
                    device.advertisedName?.takeIf { it.isNotBlank() && it != candidate.displayName }?.let { advertised ->
                        addView(buildPairRow(appContext.getString(R.string.picker_advertised_name), advertised))
                    }
                    addView(buildPairRow(appContext.getString(R.string.picker_signal), "${device.rssi} dBm"))
                    val diagnosticCopy = listOf(candidate.evidence, candidate.detail)
                        .filter(String::isNotBlank)
                        .joinToString("\n\n")
                    if (diagnosticCopy.isNotEmpty()) {
                        addView(
                            buildHorizonNote(diagnosticCopy),
                            LinearLayout.LayoutParams(
                                ViewGroup.LayoutParams.MATCH_PARENT,
                                ViewGroup.LayoutParams.WRAP_CONTENT,
                            ).apply { topMargin = ui.dp(14) },
                        )
                    }
                }
                outer.addView(inner)
                addView(outer)
            }
            val created = AlertDialog.Builder(appContext)
                .setTitle(candidate.displayName)
                .setView(body)
                .setPositiveButton(appContext.getString(R.string.picker_done), null)
                .create()
            dialog = created
            trackDialog(created)
            created.show()
            styleHorizonDialog(created)
        }
    }

    private inner class GarageRow(private val platformId: String) : LinearLayout(appContext) {
        private val glyph = GarageVehicleIcon(appContext)
        private val nameView = ui.text("", 16.5f, true, HorizonChromeColors.INK).apply {
            tag = "picker_garage_name:$platformId"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        private val modelView = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK).apply {
            tag = "picker_garage_model:$platformId"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        private val batteryView = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK).apply {
            tag = "picker_garage_battery:$platformId"
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        }
        private val odometerView = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK).apply {
            tag = "picker_garage_odometer:$platformId"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        private val statusBadge = ui.text("", 12.5f, true, HorizonChromeColors.BANNER_INK).apply {
            tag = "picker_garage_status:$platformId"
            setPadding(ui.dp(10), ui.dp(5), ui.dp(10), ui.dp(5))
            visibility = View.GONE
        }
        private val menuButton = FrameLayout(appContext).apply {
            tag = "picker_garage_menu:$platformId"
            isClickable = true
            isFocusable = true
            minimumWidth = ui.dp(44)
            minimumHeight = ui.dp(44)
            background = HorizonScreenChrome.clickableBackground(appContext, GARAGE_EDIT_BUTTON_FILL, 22f)
            addView(
                ImageView(appContext).apply {
                    setImageDrawable(EditGlyphDrawable(HorizonChromeColors.INK))
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                FrameLayout.LayoutParams(ui.dp(18), ui.dp(18), Gravity.CENTER),
            )
            descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
            accessibilityDelegate = object : AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(
                    host: View,
                    info: AccessibilityNodeInfo,
                ) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.className = Button::class.java.name
                }
            }
        }
        private val rowContent = ui.row().apply {
            tag = "picker_garage_row:$platformId"
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(64)
            setPadding(0, ui.dp(10), 0, ui.dp(10))
            background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            isClickable = true
            isFocusable = true
            accessibilityDelegate = object : AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.className = Button::class.java.name
                }
            }
        }
        private var currentVehicle: MobileGarageVehicleDto? = null
        private var currentActionState: GarageActionState = GarageActionState.CONNECT

        init {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(HorizonChromeColors.CANVAS)

            glyph.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            rowContent.addView(glyph, LayoutParams(ui.dp(52), ui.dp(36)))

            val labels = ui.column().apply {
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                addView(nameView)
                addView(
                    modelView,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(2)
                    },
                )
                addView(
                    batteryView,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(3)
                    },
                )
                addView(
                    odometerView,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(2)
                    },
                )
            }
            rowContent.addView(
                labels,
                LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginStart = ui.dp(8)
                    marginEnd = ui.dp(8)
                },
            )

            statusBadge.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            rowContent.addView(
                statusBadge,
                LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginEnd = ui.dp(6)
                },
            )
            rowContent.addView(
                ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16).apply {
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LayoutParams(ui.dp(16), ui.dp(16)),
            )

            addView(rowContent, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(
                menuButton,
                LayoutParams(ui.dp(44), ui.dp(44)).apply { marginStart = ui.dp(8) },
            )

            rowContent.setOnClickListener {
                if (currentActionState == GarageActionState.CONNECTING) return@setOnClickListener
                if (lastPermitted && lastEnabled) {
                    pendingGarageConnectId = platformId
                    renderGarage()
                }
                onConnect(platformId)
            }
            menuButton.setOnClickListener {
                currentVehicle?.let(::showRenameDialog)
            }
        }

        fun update(vehicle: MobileGarageVehicleDto, index: Int, actionState: GarageActionState, nowMs: Long) {
            currentVehicle = vehicle
            currentActionState = actionState
            glyph.kind = horizonVehicleKind(vehicle.vehicleKind)
            glyph.accentColor = VEHICLE_ROW_ACCENTS[index % VEHICLE_ROW_ACCENTS.size]

            val customNickname = vehicle.nickname?.trim()?.takeIf { it.isNotEmpty() }
            val primaryLabel = customNickname ?: vehicle.displayName
            nameView.text = primaryLabel
            if (customNickname != null && customNickname != vehicle.displayName) {
                modelView.text = vehicle.displayName
                modelView.visibility = View.VISIBLE
            } else {
                modelView.text = ""
                modelView.visibility = View.GONE
            }

            val ageTimestampMs = if (vehicle.lastBatteryPercent == null && vehicle.lastVoltageMv == null) {
                vehicle.lastConnectedAtMs
            } else {
                vehicle.batteryObservedAtMs
            }
            val ageText = formatGarageReadingAge(appContext, ageTimestampMs, nowMs)
            val batteryParts = buildList {
                vehicle.lastBatteryPercent?.let { add("${it.toInt()}%") }
                vehicle.lastVoltageMv?.let { mv ->
                    add(String.format(Locale.getDefault(), "%.1f V", mv.toDouble() / 1_000.0))
                }
                add(ageText)
            }
            batteryView.text = batteryParts.joinToString(" · ")

            val odoMm = vehicle.lastOdometerMm
            if (odoMm != null) {
                val formattedDistance = RideMetricFormatting.rideDistance(appContext, odoMm, useMetricUnits = useMetricUnits)
                odometerView.text = appContext.getString(R.string.garage_odometer, formattedDistance)
                odometerView.visibility = View.VISIBLE
            } else {
                odometerView.text = ""
                odometerView.visibility = View.GONE
            }

            menuButton.contentDescription = appContext.getString(R.string.garage_vehicle_actions, primaryLabel)
            rowContent.isClickable = true

            val summarySuffix = buildList {
                if (modelView.visibility == View.VISIBLE) add(modelView.text.toString())
                add(batteryView.text.toString())
                if (odometerView.visibility == View.VISIBLE) add(odometerView.text.toString())
            }.filter(String::isNotBlank).joinToString(", ")

            when (actionState) {
                GarageActionState.CONNECT -> {
                    statusBadge.visibility = View.GONE
                    val base = appContext.getString(R.string.picker_connect_device, primaryLabel)
                    rowContent.contentDescription = if (summarySuffix.isEmpty()) base else "$base, $summarySuffix"
                }
                GarageActionState.CONNECTING -> {
                    statusBadge.text = appContext.getString(R.string.garage_connecting)
                    statusBadge.setTextColor(HorizonChromeColors.MUTED_INK)
                    statusBadge.background = HorizonScreenChrome.roundedDrawable(
                        appContext,
                        HorizonChromeColors.SECONDARY_BUTTON_FILL,
                        radiusDp = 12f,
                    )
                    statusBadge.visibility = View.VISIBLE
                    rowContent.contentDescription = appContext.getString(R.string.garage_connecting)
                }
                GarageActionState.RETRY -> {
                    statusBadge.text = appContext.getString(R.string.garage_retry)
                    statusBadge.setTextColor(HorizonChromeColors.BANNER_INK)
                    statusBadge.background = HorizonScreenChrome.roundedDrawable(
                        appContext,
                        HorizonChromeColors.PEACH,
                        radiusDp = 12f,
                    )
                    statusBadge.visibility = View.VISIBLE
                    val base = "${appContext.getString(R.string.garage_retry)} $primaryLabel"
                    rowContent.contentDescription = if (summarySuffix.isEmpty()) base else "$base, $summarySuffix"
                }
            }
        }

        private fun showRenameDialog(vehicle: MobileGarageVehicleDto) {
            val primaryLabel = vehicle.nickname?.trim()?.takeIf { it.isNotEmpty() } ?: vehicle.displayName
            val initialNickname = vehicle.nickname?.trim()?.takeIf { it.isNotEmpty() }
            val isConnectable = garageActionState(vehicle.platformIdentifier) != GarageActionState.CONNECTING
            val input = HorizonScreenChrome.buildInputField(
                appContext,
                appContext.getString(R.string.garage_nickname_hint),
                vehicle.nickname.orEmpty(),
                "picker_garage_rename_input",
            ).apply { setSingleLine(true) }
            var dialog: AlertDialog? = null
            val body = ScrollView(appContext).apply {
                setBackgroundColor(HorizonChromeColors.CANVAS)
                val outer = ui.column()
                outer.addView(
                    HorizonScreenChrome.buildHeader(
                        appContext,
                        primaryLabel,
                        "Saved vehicle",
                        HorizonHeaderStyle.DETAIL,
                        onBack = { dialog?.dismiss() },
                    ),
                    LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                    ),
                )
                val inner = ui.column().apply {
                    setPadding(ui.dp(20), 0, ui.dp(20), ui.dp(16))
                    addView(
                        GarageVehicleIcon(appContext).apply {
                            kind = horizonVehicleKind(vehicle.vehicleKind)
                            accentColor = HorizonChromeColors.PEACH
                            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                        },
                        LinearLayout.LayoutParams(ui.dp(120), ui.dp(84)).apply {
                            gravity = Gravity.CENTER_HORIZONTAL
                            topMargin = ui.dp(6)
                            bottomMargin = ui.dp(12)
                        },
                    )
                    addView(
                        ui.text(appContext.getString(R.string.garage_nickname_hint), 13.5f, false, HorizonChromeColors.MUTED_INK),
                    )
                    addView(
                        input,
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { topMargin = ui.dp(6) },
                    )
                    addView(
                        buildPairRow("Type", vehicleKindLabel(vehicle.vehicleKind)),
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { topMargin = ui.dp(8) },
                    )
                    if (vehicle.displayName != primaryLabel) {
                        addView(buildPairRow("Model", vehicle.displayName))
                    }
                    vehicle.lastOdometerMm?.let { odoMm ->
                        val formattedDistance = RideMetricFormatting.rideDistance(appContext, odoMm, useMetricUnits = useMetricUnits)
                        addView(buildPairRow("Odometer", formattedDistance))
                    }
                    if (isConnectable) {
                        addView(
                            HorizonScreenChrome.buildPrimaryButton(
                                appContext,
                                appContext.getString(R.string.picker_connect),
                                tag = "picker_garage_edit_connect",
                            ) {
                                val nextNickname = input.text?.toString()?.trim()?.takeIf { it.isNotEmpty() }
                                if (nextNickname != initialNickname) {
                                    onRenameGarageVehicle(vehicle.platformIdentifier, nextNickname)
                                }
                                dialog?.dismiss()
                                if (lastPermitted && lastEnabled) {
                                    pendingGarageConnectId = vehicle.platformIdentifier
                                    renderGarage()
                                }
                                onConnect(vehicle.platformIdentifier)
                            },
                            LinearLayout.LayoutParams(
                                ViewGroup.LayoutParams.MATCH_PARENT,
                                ViewGroup.LayoutParams.WRAP_CONTENT,
                            ).apply { topMargin = ui.dp(16) },
                        )
                    }
                    addView(
                        HorizonScreenChrome.buildSecondaryButton(
                            appContext,
                            "Save nickname",
                            tag = "picker_garage_edit_save",
                        ) {
                            val nextNickname = input.text?.toString()?.trim()?.takeIf { it.isNotEmpty() }
                            onRenameGarageVehicle(vehicle.platformIdentifier, nextNickname)
                            dialog?.dismiss()
                        },
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { topMargin = ui.dp(if (isConnectable) 10 else 16) },
                    )
                    addView(
                        HorizonScreenChrome.buildFlatRow(
                            appContext,
                            "Remove from Garage",
                            leadingIcon = CutoutIcon(CutoutSymbol.CLOSE, HorizonTokens.CORAL),
                            showChevron = true,
                            showBottomDivider = true,
                            tag = "picker_garage_edit_remove",
                        ) {
                            dialog?.dismiss()
                            showRemoveDialog(vehicle)
                        },
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { topMargin = ui.dp(8) },
                    )
                    addView(
                        ui.text(appContext.getString(R.string.cancel), 15f, false, HorizonChromeColors.MUTED_INK).apply {
                            tag = "picker_garage_edit_cancel"
                            gravity = Gravity.CENTER
                            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                            minimumHeight = ui.dp(44)
                            isClickable = true
                            isFocusable = true
                            background = HorizonScreenChrome.clickableBackground(appContext, Color.TRANSPARENT, 12f)
                            accessibilityDelegate = object : AccessibilityDelegate() {
                                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                                    super.onInitializeAccessibilityNodeInfo(host, info)
                                    info.className = Button::class.java.name
                                }
                            }
                            setOnClickListener { dialog?.dismiss() }
                        },
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { topMargin = ui.dp(4) },
                    )
                }
                outer.addView(inner)
                addView(outer)
            }
            val created = AlertDialog.Builder(appContext)
                .setTitle(R.string.garage_rename_title)
                .setView(body)
                .create()
            dialog = created
            trackDialog(created)
            created.show()
            styleHorizonDialog(created, hideButtonPanel = true)
        }

        private fun showRemoveDialog(vehicle: MobileGarageVehicleDto) {
            val label = vehicle.nickname?.trim()?.takeIf { it.isNotEmpty() } ?: vehicle.displayName
            var dialog: AlertDialog? = null
            val body = ui.column().apply {
                setBackgroundColor(HorizonChromeColors.CANVAS)
                addView(
                    HorizonScreenChrome.buildHeader(
                        appContext,
                        appContext.getString(R.string.picker_remove_vehicle_title),
                        label,
                        HorizonHeaderStyle.DETAIL,
                        onBack = { dialog?.dismiss() },
                    ),
                    LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                    ),
                )
                val inner = ui.column().apply {
                    setPadding(ui.dp(20), 0, ui.dp(20), ui.dp(12))
                    addView(
                        buildHorizonNote(appContext.getString(R.string.picker_remove_vehicle_message, label)),
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT,
                        ).apply { topMargin = ui.dp(8) },
                    )
                }
                addView(inner)
            }
            val created = AlertDialog.Builder(appContext)
                .setTitle(R.string.picker_remove_vehicle_title)
                .setView(body)
                .setNegativeButton("Keep vehicle", null)
                .setPositiveButton(R.string.garage_remove) { _, _ ->
                    onRemoveGarageVehicle(vehicle.platformIdentifier)
                }
                .create()
            dialog = created
            trackDialog(created)
            created.show()
            styleHorizonDialog(
                created,
                positiveColor = HorizonTokens.CORAL,
                negativeColor = HorizonChromeColors.PEACH,
            )
        }
    }

    private inner class GarageVehicleIcon(context: Context) : View(context) {
        private var cachedDrawable: Drawable = HorizonScreenChrome.buildVehicleIllustration(context, HorizonVehicleKind.EUC)
        var kind: HorizonVehicleKind = HorizonVehicleKind.EUC
            set(value) {
                if (field == value) return
                field = value
                cachedDrawable = HorizonScreenChrome.buildVehicleIllustration(context, field, accentColor)
                invalidate()
            }
        var accentColor: Int = HorizonChromeColors.PEACH
            set(value) {
                if (field == value) return
                field = value
                cachedDrawable = HorizonScreenChrome.buildVehicleIllustration(context, kind, field)
                invalidate()
            }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            if (width <= 0 || height <= 0) return
            val aspect = VEHICLE_ILLUSTRATION_ASPECT
            val fitWidth: Int
            val fitHeight: Int
            if (width.toFloat() / height.toFloat() > aspect) {
                fitHeight = height
                fitWidth = (height * aspect).toInt()
            } else {
                fitWidth = width
                fitHeight = (width / aspect).toInt()
            }
            val left = (width - fitWidth) / 2
            val top = (height - fitHeight) / 2
            cachedDrawable.setBounds(left, top, left + fitWidth, top + fitHeight)
            cachedDrawable.draw(canvas)
        }
    }

    private class EditGlyphDrawable(tint: Int) : Drawable() {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = tint
            style = Paint.Style.STROKE
            strokeWidth = 1.7f
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
        private val pencilPath = Path().apply {
            moveTo(4f, 16f)
            lineTo(17f, 3f)
            lineTo(21f, 7f)
            lineTo(8f, 20f)
            lineTo(3f, 21f)
            close()
            moveTo(14f, 6f)
            lineTo(18f, 10f)
        }

        override fun draw(canvas: Canvas) {
            val save = canvas.save()
            canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
            canvas.scale(bounds.width() / 24f, bounds.height() / 24f)
            canvas.drawPath(pencilPath, paint)
            canvas.restoreToCount(save)
        }

        override fun setAlpha(alpha: Int) {
            paint.alpha = alpha
        }

        override fun setColorFilter(colorFilter: ColorFilter?) {
            paint.colorFilter = colorFilter
        }

        @Suppress("OVERRIDE_DEPRECATION", "DEPRECATION")
        override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
    }

    private inner class RouteThumbnail(context: Context) : View(context) {
        private val backgroundPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ROUTE_TILE_FILL }
        private val gridPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = ROUTE_TILE_GRID
            style = Paint.Style.STROKE
            strokeWidth = resources.displayMetrics.density
        }
        private val routePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = HorizonChromeColors.PEACH
            style = Paint.Style.STROKE
            strokeWidth = 2.5f * resources.displayMetrics.density
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
        private val dotPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
        }
        private val route = Path()
        private val rect = RectF()

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val side = minOf(width, height).toFloat()
            val left = (width - side) / 2f
            val top = (height - side) / 2f
            rect.set(left, top, left + side, top + side)
            canvas.drawRoundRect(rect, ui.dp(8).toFloat(), ui.dp(8).toFloat(), backgroundPaint)
            canvas.drawLine(left + side * 0.14f, top + side * 0.44f, left + side * 0.88f, top + side * 0.28f, gridPaint)
            canvas.drawLine(left + side * 0.12f, top + side * 0.72f, left + side * 0.86f, top + side * 0.56f, gridPaint)
            route.reset()
            route.moveTo(left + side * 0.18f, top + side * 0.73f)
            route.cubicTo(
                left + side * 0.08f,
                top + side * 0.52f,
                left + side * 0.48f,
                top + side * 0.60f,
                left + side * 0.35f,
                top + side * 0.35f,
            )
            route.cubicTo(
                left + side * 0.26f,
                top + side * 0.16f,
                left + side * 0.65f,
                top + side * 0.24f,
                left + side * 0.79f,
                top + side * 0.14f,
            )
            route.cubicTo(
                left + side * 0.92f,
                top + side * 0.25f,
                left + side * 0.59f,
                top + side * 0.50f,
                left + side * 0.78f,
                top + side * 0.74f,
            )
            canvas.drawPath(route, routePaint)
            dotPaint.color = HorizonChromeColors.MINT
            canvas.drawCircle(left + side * 0.18f, top + side * 0.73f, ui.dp(2).toFloat(), dotPaint)
            dotPaint.color = HorizonChromeColors.INK
            canvas.drawCircle(left + side * 0.78f, top + side * 0.74f, ui.dp(2).toFloat(), dotPaint)
        }
    }

    private companion object {
        const val STATE_PAGE_MODE_KEY = "page-mode"
        const val STATE_SCROLL_Y_KEY = "scroll-y"
        const val GARAGE_EDIT_BUTTON_FILL = 0x9414111D.toInt()
        const val ROUND_BUTTON_FILL = 0xFF211D2C.toInt()
        const val ROUTE_TILE_FILL = 0xFF211D2C.toInt()
        const val ROUTE_TILE_GRID = 0xFF332D42.toInt()
        const val VEHICLE_VIOLET = 0xFFC39AFD.toInt()
        const val VEHICLE_ILLUSTRATION_ASPECT = 100f / 70f
        val VEHICLE_ROW_ACCENTS = intArrayOf(
            HorizonChromeColors.PEACH,
            HorizonChromeColors.MINT,
            VEHICLE_VIOLET,
        )
    }
}
