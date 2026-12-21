package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.os.Bundle
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ScrollView
import uniffi.cutout_mobile_ffi.MobileChargingConnectorDto
import uniffi.cutout_mobile_ffi.MobileChargingCostDto
import uniffi.cutout_mobile_ffi.MobileChargingInputDto
import uniffi.cutout_mobile_ffi.MobileChargingPowerDraft
import uniffi.cutout_mobile_ffi.MobileChargingPowerDraftOriginDto
import uniffi.cutout_mobile_ffi.MobileChargingPriceBasisDto
import uniffi.cutout_mobile_ffi.MobileChargingPriceDto
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileChargingSupplyDto
import uniffi.cutout_mobile_ffi.MobileChargingTermsDto
import uniffi.cutout_mobile_ffi.MobileChargingValidationDto
import uniffi.cutout_mobile_ffi.MobileChargingVenueDto
import uniffi.cutout_mobile_ffi.MobileMapCoordinateDto
import uniffi.cutout_mobile_ffi.mobileChargingConnectorChoices
import uniffi.cutout_mobile_ffi.mobileChargingPowerDraft
import uniffi.cutout_mobile_ffi.mobileChargingPowerVoltageIsValid
import uniffi.cutout_mobile_ffi.mobileChargingValidateEditor
import java.math.BigDecimal
import java.util.Currency
import java.util.Locale

/** Native edit form. Rust owns supply inclusion, connector order, and price construction. */
class ChargingSpotEditorPanel(
    context: Context,
    private val spot: MobileChargingSpotDto?,
    initialCoordinate: MobileMapCoordinateDto,
    private val onCancel: () -> Unit,
    private val onSave: (MobileChargingInputDto) -> Unit,
    initialInput: MobileChargingInputDto? = spot?.input,
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val apricotFill = HorizonChromeColors.PEACH
    private val apricotInk = HorizonTokens.CANVAS
    private val apricotBorder = HorizonChromeColors.PEACH
    private val body = ui.column()
    private val draftNotice = ui.text(context.getString(R.string.charging_draft_restored), 13f, true, HorizonTokens.PEACH).apply {
        tag = "charging_editor_draft_banner"
        visibility = View.GONE
    }
    private val latitude = field(context.getString(R.string.charging_latitude), initialCoordinate.latitudeDegrees.toString(), true).apply {
        tag = "charging_editor_latitude"
    }
    private val longitude = field(context.getString(R.string.charging_longitude), initialCoordinate.longitudeDegrees.toString(), true).apply {
        tag = "charging_editor_longitude"
    }
    private val accessNote = field(context.getString(R.string.charging_access_note), initialInput?.accessNote.orEmpty(), false, true).apply {
        tag = "charging_editor_access_note"
    }
    private val name = field(context.getString(R.string.charging_name), initialInput?.name.orEmpty()).apply {
        tag = "charging_editor_name"
    }
    private val hours = field(context.getString(R.string.charging_hours), initialInput?.hours.orEmpty()).apply {
        tag = "charging_editor_hours"
    }
    private val price = field(context.getString(R.string.charging_price), initialInput?.price?.let(::priceText).orEmpty(), true)
    private val currency = field(context.getString(R.string.charging_currency), initialInput?.price?.currency ?: "USD")
    private val issue = ui.text("", 14f, false, ui.red)
    private val venueButton = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_venue_none), primary = false, minHeightDp = 48) { showVenueMenu() }
    private val termsButton = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_terms), primary = false, minHeightDp = 48) { showTermsMenu() }
    private val basisButton = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_price_basis), primary = false, minHeightDp = 48) { showBasisMenu() }
    private val supplies = ui.column()
    private val supplyRows = mutableListOf<SupplyRow>()
    private var cost = initialInput?.cost ?: MobileChargingCostDto.FREE
    private var venue = initialInput?.venue
    private var terms = initialInput?.terms
    private var priceBasis = initialInput?.price?.basis
    private var countryCode: String? = null
    private var orderedConnectorChoices: List<MobileChargingConnectorDto>? = null
    private val costButton = HorizonScreenChrome.buildActionButton(context, "", primary = false, minHeightDp = 48) { toggleCost() }

    init {
        clipToPadding = false
        body.setPadding(ui.dp(18), ui.dp(12), ui.dp(18), ui.dp(20))
        setBackgroundColor(HorizonChromeColors.CANVAS)
        addView(body, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        val heading = ui.row().apply { gravity = android.view.Gravity.CENTER_VERTICAL }
        heading.addView(ui.action("‹", false) { onCancel() }.apply {
            tag = "charging_editor_back"
            textSize = 28f
            contentDescription = context.getString(R.string.charging_cancel)
            minimumWidth = ui.dp(44)
            minimumHeight = ui.dp(44)
        }, LinearLayout.LayoutParams(ui.dp(44), ui.dp(44)))
        heading.addView(ui.text(context.getString(if (spot == null) R.string.charging_add else R.string.charging_edit), 20f, true),
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        body.addView(heading, spaced())
        body.addView(ui.text(context.getString(R.string.charging_spots_title), 13f, false, HorizonChromeColors.MUTED_INK), spaced())
        body.addView(draftNotice, spaced())
        addField(context.getString(R.string.charging_latitude), latitude)
        addField(context.getString(R.string.charging_longitude), longitude)
        addField(context.getString(R.string.charging_access_note), accessNote)
        addField(context.getString(R.string.charging_name), name)
        addField(context.getString(R.string.charging_hours), hours)
        body.addView(costButton, spaced())
        body.addView(venueButton, spaced())
        body.addView(ui.text(context.getString(R.string.charging_supply), 18f, true), spaced())
        body.addView(supplies, spaced())
        body.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_add_supply), primary = false, minHeightDp = 48) { addManualSupply() }, spaced())
        body.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_suggest_power), primary = false, minHeightDp = 48) { confirmSuggestedPower() }, spaced())
        body.addView(termsButton, spaced())
        body.addView(price, spaced())
        body.addView(currency, spaced())
        body.addView(basisButton, spaced())
        issue.visibility = View.GONE
        body.addView(issue, spaced())
        val actions = ui.row()
        actions.addView(
            ui.gloveButton(
                title = context.getString(R.string.charging_cancel),
                fill = HorizonChromeColors.SECONDARY_BUTTON_FILL,
                textColor = HorizonChromeColors.INK,
                borderColor = HorizonChromeColors.DIVIDER,
                minHeightDp = 56,
            ) { onCancel() }.apply { tag = "charging_editor_cancel" },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        actions.addView(
            ui.gloveButton(
                title = context.getString(R.string.charging_save),
                fill = apricotFill,
                textColor = apricotInk,
                borderColor = apricotBorder,
                minHeightDp = 56,
            ) { save() }.apply { tag = "charging_editor_save" },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = ui.dp(10) },
        )
        body.addView(actions, spaced())
        initialInput?.supplies.orEmpty().forEach(::addRestoredSupply)
        if (initialInput?.supplies.isNullOrEmpty()) {
            price.visibility = if (cost == MobileChargingCostDto.PAID) View.VISIBLE else View.GONE
        }
        updateCost()
        updateSelectors()
    }

    fun setDraftRestoredNotice(visible: Boolean) {
        draftNotice.visibility = if (visible) View.VISIBLE else View.GONE
    }

    fun saveDraftState(): Bundle = Bundle().apply {
        putInt(DRAFT_VERSION_KEY, DRAFT_VERSION)
        putString(KEY_LAT, latitude.text?.toString().orEmpty())
        putString(KEY_LON, longitude.text?.toString().orEmpty())
        putString(KEY_ACCESS_NOTE, accessNote.text?.toString().orEmpty())
        putString(KEY_NAME, name.text?.toString().orEmpty())
        putString(KEY_HOURS, hours.text?.toString().orEmpty())
        putString(KEY_COST, cost.name)
        venue?.let { putString(KEY_VENUE, it.name) }
        terms?.let { putString(KEY_TERMS, it.name) }
        putString(KEY_PRICE, price.text?.toString().orEmpty())
        putString(KEY_CURRENCY, currency.text?.toString().orEmpty())
        priceBasis?.let { putString(KEY_BASIS, it.name) }
        if (issue.visibility == View.VISIBLE && !issue.text.isNullOrBlank()) {
            putString(KEY_ISSUE, issue.text.toString())
        }
        putInt(KEY_SCROLL_Y, scrollY)
        putInt(KEY_SUPPLY_COUNT, supplyRows.size)
        supplyRows.forEachIndexed { index, row ->
            putBundle("$KEY_SUPPLY_PREFIX$index", row.saveDraftState())
        }
        editorFields(body).forEachIndexed { index, editor ->
            putBundle("editor_selection_$index", Bundle().apply {
                putInt("start", editor.selectionStart.coerceAtLeast(0))
                putInt("end", editor.selectionEnd.coerceAtLeast(0))
                putBoolean("focused", editor.hasFocus())
            })
        }
    }

    fun restoreDraftState(saved: Bundle?) {
        if (saved == null || saved.getInt(DRAFT_VERSION_KEY, 0) != DRAFT_VERSION) return
        latitude.setText(saved.getString(KEY_LAT).orEmpty())
        longitude.setText(saved.getString(KEY_LON).orEmpty())
        accessNote.setText(saved.getString(KEY_ACCESS_NOTE).orEmpty())
        name.setText(saved.getString(KEY_NAME).orEmpty())
        hours.setText(saved.getString(KEY_HOURS).orEmpty())
        cost = saved.getString(KEY_COST)?.let { value ->
            MobileChargingCostDto.entries.firstOrNull { it.name == value }
        } ?: MobileChargingCostDto.FREE
        venue = saved.getString(KEY_VENUE)?.let { value ->
            MobileChargingVenueDto.entries.firstOrNull { it.name == value }
        }
        terms = saved.getString(KEY_TERMS)?.let { value ->
            MobileChargingTermsDto.entries.firstOrNull { it.name == value }
        }
        price.setText(saved.getString(KEY_PRICE).orEmpty())
        currency.setText(saved.getString(KEY_CURRENCY).orEmpty().ifEmpty { "USD" })
        priceBasis = saved.getString(KEY_BASIS)?.let { value ->
            MobileChargingPriceBasisDto.entries.firstOrNull { it.name == value }
        }
        val restoredIssue = saved.getString(KEY_ISSUE)
        if (!restoredIssue.isNullOrBlank()) {
            showIssue(restoredIssue)
        } else {
            issue.text = ""
            issue.visibility = View.GONE
        }

        supplyRows.toList().forEach { row ->
            supplies.removeView(row.root)
            supplyRows.remove(row)
            row.close()
        }
        val supplyCount = saved.getInt(KEY_SUPPLY_COUNT, 0).coerceIn(0, 8)
        for (index in 0 until supplyCount) {
            val rowBundle = saved.getBundle("$KEY_SUPPLY_PREFIX$index") ?: continue
            val base = mobileChargingPowerDraft(countryCode, venue == MobileChargingVenueDto.EV_CHARGING_STATION)
            val draft = base.edit(null)
            base.close()
            addPowerRow(draft, null)
            supplyRows.lastOrNull()?.restoreDraftState(rowBundle)
        }
        updateCost()
        updateSelectors()
        editorFields(body).forEachIndexed { index, editor ->
            val selection = saved.getBundle("editor_selection_$index") ?: return@forEachIndexed
            if (selection.getBoolean("focused")) editor.requestFocus()
            editor.setSelection(
                selection.getInt("start").coerceIn(0, editor.length()),
                selection.getInt("end").coerceIn(0, editor.length()),
            )
        }
        val targetScroll = saved.getInt(KEY_SCROLL_Y, 0).coerceAtLeast(0)
        if (targetScroll > 0) {
            post { scrollTo(0, targetScroll) }
        }
    }

    private fun editorFields(root: View): List<EditText> = when (root) {
        is EditText -> listOf(root)
        is ViewGroup -> (0 until root.childCount).flatMap { editorFields(root.getChildAt(it)) }
        else -> emptyList()
    }

    fun close() {
        supplyRows.toList().forEach { it.close() }
    }

    /** GPS country. Manual rows survive; a replaced suggestion needs confirmation again. */
    fun setCountryCode(value: String?) {
        val normalized = normalizeCountry(value)
        if (countryCode == normalized) return
        countryCode = normalized
        supplyRows.forEach { it.setCountry(normalized) }
    }

    /** Rust's already ordered connector projection. Null keeps the country catalogue. */
    fun setConnectorChoices(choices: List<MobileChargingConnectorDto>?) {
        orderedConnectorChoices = choices
    }

    private fun field(label: String, value: String, numeric: Boolean = false, multiline: Boolean = false) = HorizonScreenChrome.buildInputField(context, label, value).apply {
        contentDescription = label
        inputType = if (numeric) InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
            else InputType.TYPE_CLASS_TEXT or if (multiline) InputType.TYPE_TEXT_FLAG_MULTI_LINE else InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
        if (multiline) setSingleLine(false) else setSingleLine(true)
        minHeight = ui.dp(if (multiline) 72 else 48)
    }

    private fun spaced() = LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) }

    private fun addField(label: String, field: EditText) {
        body.addView(ui.text(label, 14f, true, HorizonChromeColors.INK), spaced())
        body.addView(field, spaced())
    }

    private fun toggleCost() {
        cost = if (cost == MobileChargingCostDto.FREE) MobileChargingCostDto.PAID else MobileChargingCostDto.FREE
        if (cost == MobileChargingCostDto.FREE) {
            terms = null
            priceBasis = null
            price.setText("")
            currency.setText("USD")
        }
        updateCost()
        updateSelectors()
    }

    private fun updateCost() {
        costButton.text = context.getString(if (cost == MobileChargingCostDto.FREE) R.string.charging_cost_free else R.string.charging_cost_paid)
        price.visibility = if (cost == MobileChargingCostDto.PAID) View.VISIBLE else View.GONE
        currency.visibility = price.visibility
        termsButton.visibility = price.visibility
        basisButton.visibility = price.visibility
    }

    private fun updateSelectors() {
        venueButton.text = context.getString(venueString(venue))
        termsButton.text = context.getString(terms?.let(::termsString) ?: R.string.charging_terms)
        basisButton.text = context.getString(priceBasis?.let(::basisString) ?: R.string.charging_price_basis)
    }

    private fun showVenueMenu() {
        val popup = PopupMenu(context, venueButton)
        popup.menu.add(context.getString(R.string.charging_venue_none)).setOnMenuItemClickListener {
            selectVenue(null)
            true
        }
        val options: List<Pair<MobileChargingVenueDto, Int>> = listOf(
            MobileChargingVenueDto.RESTAURANT to R.string.charging_venue_restaurant,
            MobileChargingVenueDto.CAFE to R.string.charging_venue_cafe,
            MobileChargingVenueDto.BAR to R.string.charging_venue_bar,
            MobileChargingVenueDto.EV_CHARGING_STATION to R.string.charging_venue_ev,
            MobileChargingVenueDto.OTHER to R.string.charging_venue_other,
        )
        options.forEach { (value, label) ->
            popup.menu.add(context.getString(label)).setOnMenuItemClickListener {
                selectVenue(value)
                true
            }
        }
        popup.show()
    }

    private fun selectVenue(value: MobileChargingVenueDto?) {
        if (venue == value) return
        venue = value
        val ev = value == MobileChargingVenueDto.EV_CHARGING_STATION
        supplyRows.toList().forEach { it.setEv(ev) }
        if (ev) {
            val dropped = supplyRows.filter { it.isSuggested() }
            dropped.forEach { row ->
                supplies.removeView(row.root)
                supplyRows.remove(row)
                row.close()
            }
        }
        updateSelectors()
    }

    private fun showTermsMenu() {
        val popup = PopupMenu(context, termsButton)
        val options: List<Pair<MobileChargingTermsDto, Int>> = listOf(
            MobileChargingTermsDto.DIRECT_FEE to R.string.charging_terms_fee,
            MobileChargingTermsDto.PURCHASE_REQUIRED to R.string.charging_terms_purchase,
            MobileChargingTermsDto.BOTH to R.string.charging_terms_both,
        )
        options.forEach { (value, label) ->
            popup.menu.add(context.getString(label)).setOnMenuItemClickListener {
                terms = value
                updateSelectors()
                true
            }
        }
        popup.show()
    }

    private fun showBasisMenu() {
        val popup = PopupMenu(context, basisButton)
        val options: List<Pair<MobileChargingPriceBasisDto, Int>> = listOf(
            MobileChargingPriceBasisDto.PER_CHARGE to R.string.charging_basis_charge,
            MobileChargingPriceBasisDto.PER_HOUR to R.string.charging_basis_hour,
            MobileChargingPriceBasisDto.PER_KWH to R.string.charging_basis_kwh,
            MobileChargingPriceBasisDto.PURCHASE to R.string.charging_basis_purchase,
        )
        options.forEach { (value, label) ->
            popup.menu.add(context.getString(label)).setOnMenuItemClickListener {
                priceBasis = value
                updateSelectors()
                true
            }
        }
        popup.show()
    }

    private fun addManualSupply() {
        if (supplyRows.size >= 8) return
        val base = mobileChargingPowerDraft(countryCode, venue == MobileChargingVenueDto.EV_CHARGING_STATION)
        val draft = base.edit(null)
        base.close()
        addPowerRow(draft, null)
    }

    private fun addRestoredSupply(supply: MobileChargingSupplyDto) {
        val base = mobileChargingPowerDraft(countryCode, venue == MobileChargingVenueDto.EV_CHARGING_STATION)
        val draft = base.edit(supply)
        base.close()
        val snapshot = draft.snapshot()
        addPowerRow(draft, if (snapshot.includedSupply == null) supply else snapshot.selection)
    }

    private fun addPowerRow(draft: MobileChargingPowerDraft, display: MobileChargingSupplyDto?) {
        if (supplyRows.size >= 8) {
            draft.close()
            return
        }
        val row = SupplyRow(draft, display)
        supplyRows += row
        supplies.addView(row.root, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
    }

    private fun confirmSuggestedPower() {
        if (venue == MobileChargingVenueDto.EV_CHARGING_STATION || supplyRows.size >= 8) return
        val base = mobileChargingPowerDraft(countryCode, false)
        val summary = suggestionSummary(base.snapshot().selection)
        if (summary.isBlank()) {
            base.close()
            return
        }
        var consumed = false
        val dialog = AlertDialog.Builder(context)
            .setTitle(R.string.charging_suggest_power)
            .setMessage(context.getString(R.string.charging_suggest_power_confirm, summary))
            .setNegativeButton(R.string.charging_cancel) { _, _ ->
                if (!consumed) {
                    consumed = true
                    base.close()
                }
            }
            .setPositiveButton(R.string.charging_suggest_use) { _, _ ->
                if (consumed) return@setPositiveButton
                consumed = true
                val confirmed = base.confirm()
                base.close()
                addPowerRow(confirmed, confirmed.snapshot().selection)
            }
            .create()
        dialog.setOnDismissListener {
            if (!consumed) {
                consumed = true
                base.close()
            }
        }
        dialog.show()
        HorizonScreenChrome.styleDialog(context, dialog)
    }

    private fun save() {
        val lat = latitude.text.toString().toDoubleOrNull()
        val lon = longitude.text.toString().toDoubleOrNull()
        if (lat == null || lon == null || !lat.isFinite() || !lon.isFinite() || lat !in -90.0..90.0 || lon !in -180.0..180.0) {
            showIssue("${context.getString(R.string.charging_latitude)} / ${context.getString(R.string.charging_longitude)}")
            return
        }
        val priceDto = try {
            priceDto()
        } catch (error: Exception) {
            showIssue(error.message ?: context.getString(R.string.charging_validation))
            return
        }
        val included = mutableListOf<MobileChargingSupplyDto>()
        for (row in supplyRows) {
            when (val piece = row.prepareSave()) {
                SupplySave.Skip -> Unit
                is SupplySave.Include -> included += piece.supply
                is SupplySave.Reject -> {
                    showIssue(piece.message)
                    return
                }
            }
        }
        val input = MobileChargingInputDto(
            MobileMapCoordinateDto(lat, lon), accessNote.text.toString(), cost,
            name.text.toString().trim().ifBlank { null }, venue,
            hours.text.toString().trim().ifBlank { null }, terms, priceDto,
            included,
        )
        when (val validation = mobileChargingValidateEditor(input)) {
            is MobileChargingValidationDto.Valid -> onSave(validation.input)
            is MobileChargingValidationDto.Invalid -> showIssue("${validation.issue.field}: ${validation.issue.reason}")
        }
    }

    private fun priceDto(): MobileChargingPriceDto? {
        if (cost == MobileChargingCostDto.FREE) return null
        val amount = price.text.toString().trim()
        val code = currency.text.toString().trim().uppercase(Locale.ROOT)
        if (amount.isEmpty() && (code.isEmpty() || code == "USD") && terms == null && priceBasis == null) return null
        val validation = context.getString(R.string.charging_validation)
        if (amount.isEmpty() || terms == null || priceBasis == null) error(validation)
        if (code.length != 3 || code.any { it !in 'A'..'Z' }) error(validation)
        val exponent = try {
            Currency.getInstance(code).defaultFractionDigits
        } catch (_: IllegalArgumentException) {
            Currency.getInstance(Locale.US).defaultFractionDigits
        }
        if (exponent !in 0..4) error(validation)
        val minor = try {
            val shifted = BigDecimal(amount).movePointRight(exponent).stripTrailingZeros()
            if (shifted.scale() > 0) error(validation)
            shifted.toBigIntegerExact().toString().toULongOrNull() ?: error(validation)
        } catch (_: NumberFormatException) {
            error(validation)
        } catch (_: ArithmeticException) {
            error(validation)
        }
        if (minor == 0UL || minor > 9_000_000_000_000_000UL) error(validation)
        return MobileChargingPriceDto(minor, code, exponent.toUByte(), checkNotNull(priceBasis))
    }

    private fun showIssue(value: String) { issue.text = value; issue.visibility = View.VISIBLE }

    private fun priceText(value: MobileChargingPriceDto): String =
        BigDecimal(value.amountMinor.toString()).movePointLeft(value.minorUnitExponent.toInt()).toPlainString()

    private fun suggestionSummary(selection: MobileChargingSupplyDto): String = listOfNotNull(
        selection.voltageVolts?.let { "$it V" },
        selection.connectors.joinToString(", ", transform = ::connectorText).takeIf(String::isNotBlank),
        selection.outletCount?.let { "$it ${context.getString(R.string.charging_outlet_count)}" },
    ).joinToString(" · ")

    private fun connectorChoices(): List<MobileChargingConnectorDto> =
        orderedConnectorChoices ?: mobileChargingConnectorChoices(countryCode)

    private fun normalizeCountry(value: String?): String? {
        val code = value?.trim() ?: return null
        if (code.length != 2 || code.any { it !in 'A'..'Z' && it !in 'a'..'z' }) return null
        return code.uppercase(Locale.ROOT)
    }

    private fun venueString(value: MobileChargingVenueDto?) = when (value) {
        null -> R.string.charging_venue_none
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
    private fun basisString(value: MobileChargingPriceBasisDto) = when (value) {
        MobileChargingPriceBasisDto.PER_CHARGE -> R.string.charging_basis_charge
        MobileChargingPriceBasisDto.PER_HOUR -> R.string.charging_basis_hour
        MobileChargingPriceBasisDto.PER_KWH -> R.string.charging_basis_kwh
        MobileChargingPriceBasisDto.PURCHASE -> R.string.charging_basis_purchase
    }

    private sealed interface SupplySave {
        data object Skip : SupplySave
        data class Include(val supply: MobileChargingSupplyDto) : SupplySave
        data class Reject(val message: String) : SupplySave
    }

    private inner class SupplyRow(
        initialDraft: MobileChargingPowerDraft,
        display: MobileChargingSupplyDto?,
    ) {
        private var draft = initialDraft
        private var open = true
        private var applying = false
        private val voltage = field(context.getString(R.string.charging_voltage_v), "", true)
        private val outletCount = field(context.getString(R.string.charging_outlet_count), "", true)
        private val selectedConnectors = mutableListOf<MobileChargingConnectorDto>()
        val root = ui.column()
        private val connectorButton = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_choose_connector), primary = false, minHeightDp = 48) { chooseConnector() }
        private val confirmButton = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_suggest_use), primary = false, minHeightDp = 48) { confirmInclusion() }
        private val watcher = object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
            override fun afterTextChanged(s: Editable?) {
                if (!applying) syncManualEdit()
            }
        }

        init {
            root.background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
            root.setPadding(ui.dp(8), ui.dp(8), ui.dp(8), ui.dp(8))
            root.addView(voltage)
            root.addView(connectorButton, spaced())
            root.addView(outletCount, spaced())
            root.addView(confirmButton, spaced())
            root.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.charging_delete), primary = false, minHeightDp = 48) { remove() }, spaced())
            if (display != null) loadSelection(display)
            voltage.addTextChangedListener(watcher)
            outletCount.addTextChangedListener(watcher)
            refreshConfirm()
        }

        fun close() {
            if (!open) return
            open = false
            draft.close()
        }

        fun saveDraftState(): Bundle = Bundle().apply {
            putString(ROW_VOLTAGE, voltage.text?.toString().orEmpty())
            putString(ROW_OUTLETS, outletCount.text?.toString().orEmpty())
            putBoolean(ROW_SUGGESTED, isSuggested())
            putBoolean(ROW_CONFIRMED, draft.snapshot().includedSupply != null)
            putInt(ROW_CONNECTOR_COUNT, selectedConnectors.size)
            selectedConnectors.forEachIndexed { index, connector ->
                val itemBundle = Bundle()
                when (connector) {
                    is MobileChargingConnectorDto.Other -> {
                        itemBundle.putBoolean(ROW_CONN_IS_OTHER, true)
                        itemBundle.putString(ROW_CONN_OTHER_LABEL, connector.label)
                    }
                    else -> {
                        itemBundle.putBoolean(ROW_CONN_IS_OTHER, false)
                        itemBundle.putInt(ROW_CONN_CATALOG_INDEX, ChargingConnectorArtwork.catalog.indexOf(connector))
                    }
                }
                putBundle("$ROW_CONN_PREFIX$index", itemBundle)
            }
        }

        fun restoreDraftState(saved: Bundle) {
            applying = true
            voltage.setText(saved.getString(ROW_VOLTAGE).orEmpty())
            outletCount.setText(saved.getString(ROW_OUTLETS).orEmpty())
            selectedConnectors.clear()
            val count = saved.getInt(ROW_CONNECTOR_COUNT, 0).coerceAtLeast(0)
            for (index in 0 until count) {
                val itemBundle = saved.getBundle("$ROW_CONN_PREFIX$index") ?: continue
                if (itemBundle.getBoolean(ROW_CONN_IS_OTHER, false)) {
                    val label = itemBundle.getString(ROW_CONN_OTHER_LABEL)?.ifBlank { null } ?: continue
                    selectedConnectors += MobileChargingConnectorDto.Other(label)
                } else {
                    val catalogIdx = itemBundle.getInt(ROW_CONN_CATALOG_INDEX, -1)
                    ChargingConnectorArtwork.catalog.getOrNull(catalogIdx)?.let { selectedConnectors += it }
                }
            }
            setConnectorLabel()
            applying = false
            if (saved.getBoolean(ROW_SUGGESTED, false)) {
                val base = mobileChargingPowerDraft(countryCode, false)
                replaceDraft(if (saved.getBoolean(ROW_CONFIRMED, false)) base.confirm().also { base.close() } else base)
            } else {
                syncManualEdit()
            }
            refreshConfirm()
        }

        fun isSuggested(): Boolean = draft.snapshot().origin == MobileChargingPowerDraftOriginDto.SUGGESTED

        fun setCountry(code: String?) {
            val next = draft.withCountry(code)
            replaceDraft(next)
            if (!hasIncompleteEdit() && !isEmpty()) loadSelection(draft.snapshot().selection)
            refreshConfirm()
        }

        fun setEv(ev: Boolean) {
            val next = draft.withKind(ev)
            replaceDraft(next)
            if (!hasIncompleteEdit() && !isEmpty()) loadSelection(draft.snapshot().selection)
            refreshConfirm()
        }

        fun prepareSave(): SupplySave {
            if (isEmpty()) return SupplySave.Skip
            val validation = context.getString(R.string.charging_validation)
            if (requiresConfirmation()) return SupplySave.Reject(validation)
            val included = draft.snapshot().includedSupply
            if (included != null && !hasInvalidVoltage() && !hasIncompleteEdit()) return SupplySave.Include(included)
            val probe = rawProbe()
            if (probe != null) {
                val inspected = mobileChargingValidateEditor(probeInput(probe))
                if (inspected is MobileChargingValidationDto.Invalid) {
                    return SupplySave.Reject("${inspected.issue.field}: ${inspected.issue.reason}")
                }
            }
            return SupplySave.Reject(validation)
        }

        private fun confirmInclusion() {
            if (isEmpty() || hasInvalidVoltage() || hasIncompleteEdit()) return
            replaceDraft(draft.confirm())
            refreshConfirm()
        }

        private fun remove() {
            supplies.removeView(root)
            supplyRows.remove(this)
            close()
        }

        private fun syncManualEdit() {
            if (!open || applying) return
            replaceDraft(draft.edit(currentSupply()))
            refreshConfirm()
        }

        private fun replaceDraft(next: MobileChargingPowerDraft) {
            val previous = draft
            draft = next
            if (open && previous !== next) previous.close()
        }

        private fun loadSelection(supply: MobileChargingSupplyDto) {
            applying = true
            voltage.setText(supply.voltageVolts?.toString().orEmpty())
            outletCount.setText(supply.outletCount?.toString().orEmpty())
            selectedConnectors.clear()
            selectedConnectors += supply.connectors
            setConnectorLabel()
            applying = false
        }

        private fun currentSupply(): MobileChargingSupplyDto? {
            val voltageText = voltage.text.toString().trim()
            val volts = if (voltageText.isEmpty()) null else voltageText.toUShortOrNull() ?: return null
            if (volts != null && !mobileChargingPowerVoltageIsValid(volts)) return null
            val outletText = outletCount.text.toString().trim()
            val outlets = if (outletText.isEmpty()) null else outletText.toUShortOrNull() ?: return null
            if (outlets == 0.toUShort()) return null
            val connectors = submittedConnectors()
            if (volts == null && connectors.isEmpty() && outlets == null) return null
            return MobileChargingSupplyDto(volts, connectors, outlets)
        }

        private fun rawProbe(): MobileChargingSupplyDto? {
            val voltageText = voltage.text.toString().trim()
            val volts = if (voltageText.isEmpty()) null else voltageText.toUShortOrNull() ?: return null
            val outletText = outletCount.text.toString().trim()
            val outlets = if (outletText.isEmpty()) null else outletText.toUShortOrNull() ?: return null
            return MobileChargingSupplyDto(volts, submittedConnectors(), outlets)
        }

        private fun probeInput(supply: MobileChargingSupplyDto) = MobileChargingInputDto(
            MobileMapCoordinateDto(0.0, 0.0),
            "Outlet",
            MobileChargingCostDto.FREE,
            null, null, null, null, null,
            listOf(supply),
        )

        private fun submittedConnectors(): List<MobileChargingConnectorDto> =
            if (MobileChargingConnectorDto.Unknown in selectedConnectors) listOf(MobileChargingConnectorDto.Unknown)
            else selectedConnectors.toList()

        private fun isEmpty(): Boolean =
            voltage.text.isNullOrBlank() && outletCount.text.isNullOrBlank() && selectedConnectors.isEmpty()

        private fun hasInvalidVoltage(): Boolean {
            val text = voltage.text.toString().trim()
            if (text.isEmpty()) return false
            val volts = text.toUShortOrNull() ?: return true
            return !mobileChargingPowerVoltageIsValid(volts)
        }

        private fun hasIncompleteEdit(): Boolean =
            !isEmpty() && draft.snapshot().origin == MobileChargingPowerDraftOriginDto.MANUAL
                && draft.snapshot().includedSupply == null

        private fun requiresConfirmation(): Boolean =
            isSuggested() && draft.snapshot().includedSupply == null && !hasIncompleteEdit()
                && !hasInvalidVoltage() && !isEmpty()

        private fun refreshConfirm() {
            confirmButton.visibility = if (requiresConfirmation()) View.VISIBLE else View.GONE
        }

        private fun chooseConnector() {
            val catalogue = connectorChoices()
            val extras = selectedConnectors.filterIsInstance<MobileChargingConnectorDto.Other>()
                .filter { other -> catalogue.none { it == other } }
            val options = catalogue + extras
            val labels = options.map(::connectorText) + root.context.getString(R.string.charging_other_connector)
            val checked = BooleanArray(labels.size) { index ->
                options.getOrNull(index)?.let(selectedConnectors::contains) ?: false
            }
            HorizonScreenChrome.showStyledDialog(
                root.context,
                AlertDialog.Builder(root.context)
                    .setTitle(R.string.charging_choose_connector)
                    .setMultiChoiceItems(labels.toTypedArray(), checked) { _, which, isChecked ->
                        if (which < options.size) {
                            val item = options[which]
                            if (isChecked && item !in selectedConnectors) selectedConnectors += item
                            if (!isChecked) selectedConnectors.remove(item)
                            setConnectorLabel()
                            syncManualEdit()
                        }
                    }
                    .setPositiveButton(R.string.charging_done, null)
                    .setNeutralButton(R.string.charging_other_connector) { _, _ -> askOtherConnector() },
            )
        }

        private fun askOtherConnector() {
            val input = EditText(root.context).apply {
                hint = root.context.getString(R.string.charging_other_connector_name)
                setTextColor(HorizonChromeColors.INK)
                setHintTextColor(0xFF9B8FA3.toInt())
                setPadding(ui.dp(14), ui.dp(10), ui.dp(14), ui.dp(10))
                minimumHeight = ui.dp(48)
                background = HorizonScreenChrome.roundedDrawable(
                    root.context,
                    HorizonChromeColors.INPUT_FILL,
                    HorizonChromeColors.INPUT_BORDER,
                    radiusDp = 12f,
                    strokeDp = 1f,
                )
            }
            HorizonScreenChrome.showStyledDialog(
                root.context,
                AlertDialog.Builder(root.context).setTitle(R.string.charging_other_connector).setView(input)
                    .setNegativeButton(R.string.charging_cancel, null)
                    .setPositiveButton(R.string.charging_done) { _, _ ->
                        val label = input.text.toString().trim()
                        if (label.isNotEmpty()) {
                            selectedConnectors.remove(MobileChargingConnectorDto.Unknown)
                            val other = MobileChargingConnectorDto.Other(label)
                            if (other !in selectedConnectors) selectedConnectors += other
                            setConnectorLabel()
                            syncManualEdit()
                        }
                    },
            )
        }

        private fun setConnectorLabel() {
            val shown = submittedConnectors()
            connectorButton.text = shown.takeIf { it.isNotEmpty() }?.joinToString(", ", transform = ::connectorText)
                ?: root.context.getString(R.string.charging_choose_connector)
            val connector = shown.firstOrNull { it != MobileChargingConnectorDto.Unknown }
            val icon = connector?.let { item ->
                root.context.getDrawable(ChargingConnectorArtwork.drawable(item))?.mutate()?.apply {
                    setTint(HorizonChromeColors.PEACH)
                    setBounds(0, 0, ui.dp(28), ui.dp(28))
                }
            }
            connectorButton.setCompoundDrawables(icon, null, null, null)
            connectorButton.compoundDrawablePadding = if (icon == null) 0 else ui.dp(10)
        }
    }

    private fun connectorText(value: MobileChargingConnectorDto): String = ChargingConnectorArtwork.label(ui, value)

    private companion object {
        const val DRAFT_VERSION = 1
        const val DRAFT_VERSION_KEY = "charging_editor.v"
        const val KEY_LAT = "charging_editor.lat"
        const val KEY_LON = "charging_editor.lon"
        const val KEY_ACCESS_NOTE = "charging_editor.access_note"
        const val KEY_NAME = "charging_editor.name"
        const val KEY_HOURS = "charging_editor.hours"
        const val KEY_COST = "charging_editor.cost"
        const val KEY_VENUE = "charging_editor.venue"
        const val KEY_TERMS = "charging_editor.terms"
        const val KEY_PRICE = "charging_editor.price"
        const val KEY_CURRENCY = "charging_editor.currency"
        const val KEY_BASIS = "charging_editor.basis"
        const val KEY_ISSUE = "charging_editor.issue"
        const val KEY_SCROLL_Y = "charging_editor.scroll_y"
        const val KEY_SUPPLY_COUNT = "charging_editor.supply_count"
        const val KEY_SUPPLY_PREFIX = "charging_editor.supply_"

        const val ROW_VOLTAGE = "row.voltage"
        const val ROW_OUTLETS = "row.outlets"
        const val ROW_SUGGESTED = "row.suggested"
        const val ROW_CONFIRMED = "row.confirmed"
        const val ROW_CONNECTOR_COUNT = "row.conn_count"
        const val ROW_CONN_PREFIX = "row.conn_"
        const val ROW_CONN_IS_OTHER = "row.conn.other"
        const val ROW_CONN_OTHER_LABEL = "row.conn.label"
        const val ROW_CONN_CATALOG_INDEX = "row.conn.idx"
    }
}
