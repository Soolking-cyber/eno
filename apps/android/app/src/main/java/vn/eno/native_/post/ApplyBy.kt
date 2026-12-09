package vn.eno.native_.post

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.padding
import vn.eno.native_.core.L10n
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

/**
 * ⛔ A JOB'S "APPLY BY" DAY — the Kotlin mirror of src/lib/apply-by.ts (owner, 2026-12-09). Google Jobs needs a first-party
 * job's closing date (Search Console: "Missing field validThrough"), so a HIRING post (Jobs, `job` intent) asks for it,
 * required, with no prefill: an ISO day (YYYY-MM-DD) sent as `attributes.applyBy`, from tomorrow to [MAX_DAYS] ahead, both
 * counted as VIETNAMESE calendar days. The server still exempts this app's user agent (apply-by.ts nativeFormClient)
 * because older builds stay in the wild, but it holds a day this app DOES send to the same window — so the two must agree:
 * change [MAX_DAYS] with APPLY_BY_MAX_DAYS, and the "180" in [errorText] with it. Twin: apps/ios ApplyBy.swift.
 */
object ApplyBy {
    /** The attribute key (apply-by.ts APPLY_BY_KEY) — the key the job importer writes and the listing page prints. */
    const val KEY = "applyBy"
    /** The latest day the form takes, counted from today in Vietnam (apply-by.ts APPLY_BY_MAX_DAYS). */
    const val MAX_DAYS = 180L

    /** Vietnam has kept UTC+7 with no daylight saving since 1975: a FIXED offset, as apply-by.ts vnDay counts it. */
    private val VN: ZoneOffset = ZoneOffset.ofHours(7)
    private val ISO_DAY = Regex("""^\d{4}-\d{2}-\d{2}$""")

    /** A hiring post — job-listing.ts isHiringPost: the Jobs category with the `job` intent, as the server will store it. */
    fun isHiringPost(categorySlug: String?, listingType: String?): Boolean = categorySlug == "jobs" && listingType == "job"

    /** The Vietnamese calendar day of [nowMs] (apply-by.ts vnDay). */
    fun today(nowMs: Long = System.currentTimeMillis()): LocalDate = Instant.ofEpochMilli(nowMs).atOffset(VN).toLocalDate()

    /** A real calendar day written YYYY-MM-DD, or null — "2026-02-31" is not one (apply-by.ts isIsoDay). */
    fun parse(day: String?): LocalDate? {
        if (day == null || !ISO_DAY.matches(day)) return null
        return runCatching { LocalDate.parse(day) }.getOrNull()?.takeIf { it.toString() == day }
    }

    /** The days a poster may choose on [nowMs]: tomorrow to [MAX_DAYS] ahead, in Vietnam, both included. */
    fun window(nowMs: Long = System.currentTimeMillis()): Pair<LocalDate, LocalDate> {
        val t = today(nowMs)
        return t.plusDays(1) to t.plusDays(MAX_DAYS)
    }

    enum class Problem { REQUIRED, INVALID }

    /**
     * What is wrong with the day, or null — apply-by.ts applyByProblem with `required: true`, as the web wizard asks it on
     * create AND on edit (an older job with no day, or one already past, gets a new one before it can be saved).
     */
    fun problem(value: String?, nowMs: Long = System.currentTimeMillis()): Problem? {
        if (value.isNullOrEmpty()) return Problem.REQUIRED
        val d = parse(value) ?: return Problem.INVALID
        val (min, max) = window(nowMs)
        return if (d < min || d > max) Problem.INVALID else null
    }

    /**
     * The `attributes` a save sends: the stored ones (an edit — `attributes` is a REPLACE on PATCH, so they go back whole)
     * with the day. On create there are none stored.
     */
    fun attributesWith(stored: Map<String, String>, day: String): Map<String, String> = stored + (KEY to day)

    // Material3's DatePicker speaks UTC-midnight millis for the calendar day it shows: the day is the same in both.
    fun pickerMillis(day: LocalDate): Long = day.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
    fun dayOfPickerMillis(ms: Long): LocalDate = Instant.ofEpochMilli(ms).atOffset(ZoneOffset.UTC).toLocalDate()

    /** The field's label — taxonomy.ts JOB_TEXT_ATTRIBUTES.applyBy, which the listing page prints beside the day. */
    val label: String get() = L10n.tr("Apply by", "Hạn nộp hồ sơ")

    /**
     * The web wizard's words for a missing or out-of-window day, and for the server's two refusals (apply_by_required /
     * apply_by_invalid). ⚠️ "180" IS [MAX_DAYS], written out so the pair stays one literal.
     */
    val errorText: String get() = L10n.tr("Pick a date from tomorrow to 180 days ahead", "Chọn một ngày từ ngày mai đến 180 ngày tới")

    /** True for the server's two apply-by refusal codes. */
    fun isRefusal(code: String?): Boolean = code == "apply_by_required" || code == "apply_by_invalid"

    /** The day as the seller reads it, in the device's language. */
    fun display(day: String): String =
        parse(day)?.let { DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(Locale.getDefault()).format(it) } ?: day
}

/**
 * The "Apply by" field of the post form and the quick-edit sheet: a read-only field that opens Material's date picker,
 * bounded to the window. No prefill — the picker opens on nothing selected (or on the stored day, if it is still valid),
 * and the day is set only by the seller's OK. While the day is missing or out of the window the field says what it needs,
 * under it like the description's count (and the Save/Post button stays off); a day that is set but no longer valid (a
 * stored one, past) is shown in the error colour.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ApplyByField(day: String?, onPick: (String) -> Unit, modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    val problem = ApplyBy.problem(day)
    Box(modifier.fillMaxWidth()) {
        OutlinedTextField(
            value = day?.takeIf { it.isNotEmpty() }?.let { ApplyBy.display(it) } ?: "",
            onValueChange = {},
            readOnly = true,
            label = { Text(ApplyBy.label) },
            placeholder = { Text(L10n.tr("Choose a date", "Chọn ngày")) },
            isError = problem == ApplyBy.Problem.INVALID,
            supportingText = if (problem != null) { { Text(ApplyBy.errorText) } } else null,
            modifier = Modifier.fillMaxWidth(),
        )
        // A read-only text field swallows taps: this layer takes them and opens the picker.
        Box(Modifier.matchParentSize().clickable { open = true })
    }
    if (open) {
        val (min, max) = remember { ApplyBy.window() }
        val state = rememberDatePickerState(
            initialSelectedDateMillis = if (problem == null) ApplyBy.parse(day)?.let(ApplyBy::pickerMillis) else null,
            initialDisplayedMonthMillis = ApplyBy.pickerMillis(if (problem == null) ApplyBy.parse(day) ?: min else min),
            yearRange = min.year..max.year,
            selectableDates = object : SelectableDates {
                override fun isSelectableDate(utcTimeMillis: Long): Boolean =
                    ApplyBy.dayOfPickerMillis(utcTimeMillis).let { it >= min && it <= max }
                override fun isSelectableYear(year: Int): Boolean = year in min.year..max.year
            },
        )
        DatePickerDialog(
            onDismissRequest = { open = false },
            confirmButton = {
                TextButton(
                    onClick = {
                        state.selectedDateMillis?.let { onPick(ApplyBy.dayOfPickerMillis(it).toString()) }
                        open = false
                    },
                    enabled = state.selectedDateMillis != null,
                ) { Text(L10n.tr("OK", "OK")) }
            },
            dismissButton = { TextButton(onClick = { open = false }) { Text(L10n.tr("Cancel", "Hủy")) } },
        ) {
            // Material's own title inset (DatePickerDefaults' title padding), around the field's label.
            DatePicker(state = state, title = { Text(ApplyBy.label, modifier = Modifier.padding(start = 24.dp, end = 12.dp, top = 16.dp)) })
        }
    }
}
