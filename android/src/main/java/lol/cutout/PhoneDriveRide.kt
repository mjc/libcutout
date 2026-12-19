package lol.cutout

import android.content.Context
import android.graphics.Color
import android.os.SystemClock
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobilePhoneControlModeDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveActionDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveAvailabilityDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveCancelReasonDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveContactsDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveInputPhaseDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveSnapshotDto

/** The device and the demo never share a transport, even when switching mid-gesture. */
internal data class DriveTarget(val token: MobileConnectionAttemptTokenDto, val demo: PhoneDriveSession?)

internal class PhoneDriveRide(
    context: Context,
    private val ride: RideDashboardView,
    private val send: (DriveTarget, DriveEvent, (Result<MobilePhoneDriveSnapshotDto>) -> Unit) -> Unit,
) : FrameLayout(context) {
    private val ui = CutoutUi(context)
    private var target: DriveTarget? = null
    private var dialog: PhoneDriveSettings? = null
    private var epoch = 0L
    private var pending: ULong? = null
    private var activating = false
    private var generation: ULong? = null
    private var controls: DrivePads? = null
    private var contacts: MobilePhoneDriveContactsDto.Single? = null
    private var tracking = false
    private var nextContact = 0uL
    private val origin = IntArray(2)
    private val heartbeat = object : Runnable {
        override fun run() {
            val held = contacts ?: return
            if (!hasWindowFocus() || !isShown) {
                cancel(MobilePhoneDriveCancelReasonDto.SCENE_INACTIVE)
                return
            }
            observe(held, SystemClock.elapsedRealtime().toULong())
            if (contacts === held) postDelayed(this, HEARTBEAT_MS)
        }
    }

    val hasSettings: Boolean get() = target != null
    val gear = ui.icon(CutoutSymbol.GEAR, HorizonChromeColors.PEACH, 24).apply {
        tag = "ride.phone-control.settings"
        contentDescription = context.getString(R.string.tune_phone_control)
        setPadding(ui.dp(14), ui.dp(16), ui.dp(14), ui.dp(16))
        scaleType = android.widget.ImageView.ScaleType.FIT_CENTER
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        isFocusable = true
        setOnClickListener { open() }
    }

    init {
        isMotionEventSplittingEnabled = false
        addView(ride, LayoutParams(-1, -1))
    }

    fun bind(next: DriveTarget?, snapshot: MobilePhoneDriveSnapshotDto?) {
        val eligible = when (snapshot?.availability) {
            is MobilePhoneDriveAvailabilityDto.Active, MobilePhoneDriveAvailabilityDto.Ready -> next
            is MobilePhoneDriveAvailabilityDto.Unavailable, null -> null
        }
        if (target != eligible) {
            leave()
            target = eligible
        }
        val active = generation ?: return
        // The BLE presentation is throttled. An older frame must not replace a newer activation.
        if (snapshot == null || (snapshot.generation ?: ULong.MAX_VALUE) > active ||
            (snapshot.generation == active && snapshot.availability !is MobilePhoneDriveAvailabilityDto.Active)) {
            reset()
            notifyStopped()
        }
    }

    fun leave(reason: MobilePhoneDriveCancelReasonDto = MobilePhoneDriveCancelReasonDto.NAVIGATION) {
        val previous = target ?: return
        epoch++ // Also invalidate an in-flight settings dismissal.
        cancel(reason)
        target = null
        if (dialog != null) {
            dialog?.dismiss()
            dialog = null
            send(previous, DriveEvent.Dismiss) {}
        }
    }

    fun cancel(reason: MobilePhoneDriveCancelReasonDto) {
        val current = target ?: return
        if (generation == null && pending == null && !activating) return
        reset()
        send(current, DriveEvent.Cancel(reason)) {}
    }

    private fun reset() {
        epoch++
        pending = null
        activating = false
        generation = null
        tracking = false
        stopHeartbeat()
        controls?.let { removeView(it) }
        controls = null
        ride.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_AUTO
        ride.setPhoneDriveButtons(false)
        (ride.layoutParams as LayoutParams).let {
            if (it.bottomMargin != 0) {
                it.bottomMargin = 0
                ride.layoutParams = it
            }
        }
    }

    private fun open() {
        val current = target ?: return
        if (dialog != null || activating || pending != null || tracking) return
        reset()
        val opening = epoch
        dialog = PhoneDriveSettings(context, current.demo != null, { event, done ->
            send(current, event) { result -> if (opening == epoch) done(result) }
        }) { request ->
            if (opening == epoch && current == target) {
                dialog = null
                send(current, DriveEvent.Dismiss) { result ->
                    if (opening == epoch && current == target && request != null) {
                        if (result.getOrNull()?.generation == request) {
                            pending = request
                            activateWhenReady()
                        } else notifyStopped()
                    }
                }
            }
        }.also { it.show() }
    }

    private fun activateWhenReady() {
        val current = target ?: return
        val requested = pending ?: return
        if (!hasWindowFocus() || !isShown) return
        pending = null
        if (tracking) return notifyStopped()
        activating = true
        val opening = epoch
        send(current, DriveEvent.Activate(requested)) { result ->
            if (opening != epoch || current != target) return@send
            activating = false
            val state = result.getOrNull()
            val id = state?.generation
            if (id == null || state.availability !is MobilePhoneDriveAvailabilityDto.Active) {
                notifyStopped()
                return@send
            }
            generation = id
            val buttons = state.mode == MobilePhoneControlModeDto.BUTTONS
            val height = if (buttons) ui.dp(112) else LayoutParams.MATCH_PARENT
            if (buttons) {
                ride.setPhoneDriveButtons(true)
                ride.layoutParams = LayoutParams(-1, -1).apply { bottomMargin = height }
            } else {
                ride.revealPhoneDriveArt()
                ride.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            }
            controls = DrivePads(context, ride, buttons, ::pulse).also {
                addView(it, LayoutParams(-1, height, Gravity.BOTTOM))
            }
        }
    }

    private fun notifyStopped() {
        Toast.makeText(context, R.string.drive_activation_error, Toast.LENGTH_LONG).show()
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (hasWindowFocus) activateWhenReady()
        else cancel(MobilePhoneDriveCancelReasonDto.SCENE_INACTIVE)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (oldw != 0 && oldh != 0) cancel(MobilePhoneDriveCancelReasonDto.LAYOUT_CHANGED)
    }

    override fun onDetachedFromWindow() {
        leave()
        super.onDetachedFromWindow()
    }

    private fun stopHeartbeat() {
        contacts = null
        removeCallbacks(heartbeat)
    }

    private fun observe(value: MobilePhoneDriveContactsDto, at: ULong) {
        val current = target ?: return
        val id = generation ?: return
        send(current, DriveEvent.Contact(id, value, at)) { result ->
            if (current != target || generation != id) return@send
            val state = result.getOrNull()
            if (state?.generation != id || state.availability !is MobilePhoneDriveAvailabilityDto.Active) {
                reset()
                notifyStopped()
                return@send
            }
            val pressed = state.phase as? MobilePhoneDriveInputPhaseDto.Pressed
            controls?.feedback(pressed?.action)
        }
    }

    /** A discrete accessibility or keyboard click never leaves a latched input. */
    private fun pulse(action: MobilePhoneDriveActionDto) {
        if (tracking || !hasWindowFocus()) return
        val at = SystemClock.elapsedRealtime().toULong()
        observe(MobilePhoneDriveContactsDto.Single(++nextContact, action), at)
        observe(MobilePhoneDriveContactsDto.Released, at)
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val pads = controls
        val age = (SystemClock.uptimeMillis() - event.eventTime).coerceAtLeast(0L)
        val at = (SystemClock.elapsedRealtime() - age).coerceAtLeast(0L).toULong()
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            if (contacts != null) {
                stopHeartbeat()
                observe(MobilePhoneDriveContactsDto.Released, at)
            }
            tracking = false
            if (activating || pending != null) {
                cancel(MobilePhoneDriveCancelReasonDto.TOUCH_CANCELLED)
                return true
            }
        }
        if (pads == null || !hasWindowFocus()) return super.dispatchTouchEvent(event)
        if (event.flags and (MotionEvent.FLAG_WINDOW_IS_OBSCURED or MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED) != 0) {
            cancel(MobilePhoneDriveCancelReasonDto.TOUCH_CANCELLED)
            return true
        }
        pads.getLocationOnScreen(origin)
        val region = pads.region(event.rawX - origin[0], event.rawY - origin[1])
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (region == null) return super.dispatchTouchEvent(event)
                tracking = true
                val single = MobilePhoneDriveContactsDto.Single(++nextContact, region)
                contacts = single
                observe(single, at)
                removeCallbacks(heartbeat)
                postDelayed(heartbeat, HEARTBEAT_MS)
            }
            MotionEvent.ACTION_CANCEL -> {
                if (!tracking) return super.dispatchTouchEvent(event)
                tracking = false
                cancel(MobilePhoneDriveCancelReasonDto.TOUCH_CANCELLED)
            }
            MotionEvent.ACTION_UP -> {
                if (!tracking) return super.dispatchTouchEvent(event)
                tracking = false
                stopHeartbeat()
                observe(MobilePhoneDriveContactsDto.Released, at)
            }
            else -> {
                if (!tracking) return super.dispatchTouchEvent(event)
                val single = contacts ?: return true
                if (event.pointerCount != 1) {
                    stopHeartbeat()
                    observe(MobilePhoneDriveContactsDto.Multiple, at)
                } else {
                    // A batched move can cross the divide and return before dispatch.
                    for (i in 0..event.historySize) {
                        val sampled = if (i == event.historySize) region else pads.region(
                            event.getHistoricalX(i) - pads.left, event.getHistoricalY(i) - pads.top)
                        if (sampled != single.region) {
                            stopHeartbeat()
                            observe(single.copy(region = sampled), at)
                            break
                        }
                    }
                }
            }
        }
        return true
    }

    private companion object {
        const val HEARTBEAT_MS = 45L
    }
}

private class DrivePads(
    context: Context,
    private val ride: RideDashboardView,
    private val buttons: Boolean,
    pulse: (MobilePhoneDriveActionDto) -> Unit,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val ridges = if (buttons) null else PhoneDriveRidges(context) { postInvalidateOnAnimation() }
    private val brake = pad(MobilePhoneDriveActionDto.BRAKE, pulse)
    private val throttle = pad(MobilePhoneDriveActionDto.THROTTLE, pulse)

    init {
        tag = if (buttons) "ride.phone-control.buttons" else "ride.phone-control.area"
        layoutDirection = LAYOUT_DIRECTION_LTR
        orientation = HORIZONTAL
        if (buttons) {
            setPadding(ui.dp(24), ui.dp(12), ui.dp(24), ui.dp(12))
            setBackgroundColor(HorizonChromeColors.CANVAS)
        }
        addView(brake, LayoutParams(0, -1, 1f))
        if (buttons) addView(View(context), LayoutParams(ui.dp(12), 1))
        addView(throttle, LayoutParams(0, -1, 1f))
        feedback(null)
    }

    private fun pad(action: MobilePhoneDriveActionDto, pulse: (MobilePhoneDriveActionDto) -> Unit): TextView =
        ui.text("", if (buttons) 20f else 15f, true).apply {
            tag = "drive.$action"
            gravity = Gravity.CENTER
            isFocusable = true
            setOnClickListener { pulse(action) }
            if (buttons) setAutoSizeTextTypeUniformWithConfiguration(11, 20, 1, android.util.TypedValue.COMPLEX_UNIT_SP)
        }

    override fun dispatchDraw(canvas: android.graphics.Canvas) {
        ridges?.draw(canvas, width, minOf(ride.phoneDriveArtHeight, height))
        super.dispatchDraw(canvas)
    }

    fun region(x: Float, y: Float): MobilePhoneDriveActionDto? {
        if (y < brake.top || y >= brake.bottom) return null
        return when {
            x >= brake.left && x < brake.right -> MobilePhoneDriveActionDto.BRAKE
            x >= throttle.left && x < throttle.right -> MobilePhoneDriveActionDto.THROTTLE
            else -> null
        }
    }

    fun feedback(pressed: MobilePhoneDriveActionDto?) {
        fun update(view: TextView, throttle: Boolean, held: Boolean) {
            val label = context.getString(if (throttle) R.string.drive_throttle else R.string.drive_brake)
            val hint = context.getString(if (held) R.string.drive_held else R.string.drive_hold)
            val description = context.getString(R.string.drive_area_action, hint, label)
            if (view.contentDescription == description) return
            view.contentDescription = description
            view.isSelected = held
            val accent = HorizonChromeColors.PEACH
            if (buttons) {
                val icon = if (throttle) "↑" else "="
                view.text = android.text.SpannableString("$icon\n$label\n$hint").apply {
                    setSpan(android.text.style.RelativeSizeSpan(.7f), length - hint.length, length, 0)
                }
                view.setTextColor(if (throttle) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
                view.background = HorizonScreenChrome.roundedDrawable(context,
                    if (throttle) accent else HorizonChromeColors.SECONDARY_BUTTON_FILL,
                    if (held) Color.WHITE else Color.TRANSPARENT, 20f, 3f)
            } else {
                invalidate()
            }
        }
        ridges?.feedback(pressed)
        update(brake, false, pressed == MobilePhoneDriveActionDto.BRAKE)
        update(throttle, true, pressed == MobilePhoneDriveActionDto.THROTTLE)
    }
}
