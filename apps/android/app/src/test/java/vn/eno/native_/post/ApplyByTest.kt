package vn.eno.native_.post

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDate

// A hiring post's "Apply by" day — ApplyBy.kt, the mirror of src/lib/apply-by.ts. The server holds a day this app sends to
// the same window (tomorrow to 180 days ahead, Vietnamese days), so the window, the day arithmetic and the payload rule
// are pinned here against the web's own cases (src/lib/apply-by.test.ts). Pure logic, no device.
class ApplyByTest {
    /** 2026-12-09T20:00:00Z — already 2026-12-10 03:00 in Vietnam. */
    private val lateUtc = 1_796_846_400_000L
    /** 2026-12-09T05:00:00Z — 12:00 on 2026-12-09 in Vietnam. */
    private val noonVn = 1_796_792_400_000L

    @Test
    fun todayIsVietnamsNotUtcs() {
        assertEquals(LocalDate.of(2026, 12, 9), ApplyBy.today(noonVn))
        assertEquals(LocalDate.of(2026, 12, 10), ApplyBy.today(lateUtc))
    }

    @Test
    fun windowRunsFromTomorrowTo180DaysAhead() {
        val (min, max) = ApplyBy.window(noonVn)
        assertEquals("2026-12-10", min.toString())
        assertEquals("2027-06-07", max.toString())
        assertEquals("2026-12-11", ApplyBy.window(lateUtc).first.toString())
    }

    @Test
    fun onlyRealDaysAreDays() {
        assertEquals(LocalDate.of(2028, 2, 29), ApplyBy.parse("2028-02-29"))
        assertNull(ApplyBy.parse("2027-02-29"))
        assertNull(ApplyBy.parse("2026-02-31"))
        assertNull(ApplyBy.parse("2026-1-05"))
        assertNull(ApplyBy.parse("05/01/2026"))
        assertNull(ApplyBy.parse(""))
        assertNull(ApplyBy.parse(null))
    }

    @Test
    fun problemIsRequiredThenTheWindow() {
        assertEquals(ApplyBy.Problem.REQUIRED, ApplyBy.problem(null, noonVn))
        assertEquals(ApplyBy.Problem.REQUIRED, ApplyBy.problem("", noonVn))
        assertEquals(ApplyBy.Problem.INVALID, ApplyBy.problem("2026-12-09", noonVn)) // today
        assertNull(ApplyBy.problem("2026-12-10", noonVn))                            // tomorrow
        assertNull(ApplyBy.problem("2027-06-07", noonVn))                            // +180
        assertEquals(ApplyBy.Problem.INVALID, ApplyBy.problem("2027-06-08", noonVn)) // +181
        assertEquals(ApplyBy.Problem.INVALID, ApplyBy.problem("2026-13-01", noonVn))
    }

    @Test
    fun pickerMillisRoundTripTheDay() {
        val d = LocalDate.of(2027, 1, 15)
        assertEquals(d, ApplyBy.dayOfPickerMillis(ApplyBy.pickerMillis(d)))
    }

    @Test
    fun onlyAJobsJobIsAHiringPost() {
        assertTrue(ApplyBy.isHiringPost("jobs", "job"))
        assertFalse(ApplyBy.isHiringPost("jobs", "wanted"))
        assertFalse(ApplyBy.isHiringPost("jobs", null))
        assertFalse(ApplyBy.isHiringPost("services", "job"))
    }

    @Test
    fun anEditSendsTheStoredAttributesBackWithTheDay() {
        val stored = mapOf("jobType" to "full-time", ApplyBy.KEY to "2026-01-01")
        assertEquals(mapOf("jobType" to "full-time", ApplyBy.KEY to "2027-01-15"), ApplyBy.attributesWith(stored, "2027-01-15"))
        assertEquals(mapOf(ApplyBy.KEY to "2027-01-15"), ApplyBy.attributesWith(emptyMap(), "2027-01-15"))
    }
}
