import Testing
import Foundation
@testable import Eno

// A hiring post's "Apply by" day — ApplyBy.swift, the mirror of src/lib/apply-by.ts. The server holds a day this app sends
// to the same window (tomorrow to 180 days ahead, Vietnamese days), so the window, the day arithmetic and the payload rule
// are pinned here against the web's own cases (src/lib/apply-by.test.ts). Pure logic, no network.
struct ApplyByTests {
    /// 2026-12-09T20:00:00Z — already 2026-12-10 03:00 in Vietnam.
    private let lateUTC = Date(timeIntervalSince1970: 1_796_846_400)
    /// 2026-12-09T05:00:00Z — 12:00 on 2026-12-09 in Vietnam.
    private let noonVN = Date(timeIntervalSince1970: 1_796_792_400)

    @Test func dayIsVietnamsNotTheDevicesOrUTCs() {
        #expect(ApplyBy.day(of: noonVN) == "2026-12-09")
        #expect(ApplyBy.day(of: lateUTC) == "2026-12-10")
    }

    @Test func windowRunsFromTomorrowTo180DaysAhead() {
        let w = ApplyBy.window(now: noonVN)
        #expect(w.min == "2026-12-10")
        #expect(w.max == "2027-06-07")
        // Past midnight in Vietnam the window moves, whatever UTC says.
        #expect(ApplyBy.window(now: lateUTC).min == "2026-12-11")
    }

    @Test func onlyRealDaysAreDays() {
        #expect(ApplyBy.isIsoDay("2026-12-31"))
        #expect(ApplyBy.isIsoDay("2028-02-29"))
        #expect(!ApplyBy.isIsoDay("2027-02-29"))
        #expect(!ApplyBy.isIsoDay("2026-02-31"))
        #expect(!ApplyBy.isIsoDay("2026-1-05"))
        #expect(!ApplyBy.isIsoDay("05/01/2026"))
        #expect(!ApplyBy.isIsoDay(""))
    }

    @Test func problemIsRequiredThenTheWindow() {
        #expect(ApplyBy.problem(nil, now: noonVN) == .required)
        #expect(ApplyBy.problem("", now: noonVN) == .required)
        #expect(ApplyBy.problem("2026-12-09", now: noonVN) == .invalid)   // today
        #expect(ApplyBy.problem("2026-12-10", now: noonVN) == nil)        // tomorrow
        #expect(ApplyBy.problem("2027-06-07", now: noonVN) == nil)        // +180
        #expect(ApplyBy.problem("2027-06-08", now: noonVN) == .invalid)   // +181
        #expect(ApplyBy.problem("2026-13-01", now: noonVN) == .invalid)
    }

    @Test func aPickedDateIsSentAsItsVietnameseDay() throws {
        let d = try #require(ApplyBy.date(ofDay: "2027-01-15"))
        #expect(ApplyBy.day(of: d) == "2027-01-15")
        // The picker's bounds hold the whole first and last day.
        let r = ApplyBy.range(now: noonVN)
        #expect(ApplyBy.day(of: r.lowerBound) == "2026-12-10")
        #expect(ApplyBy.day(of: r.upperBound) == "2027-06-07")
    }

    @Test func onlyAJobsJobIsAHiringPost() {
        #expect(ApplyBy.isHiringPost(categorySlug: "jobs", listingType: "job"))
        #expect(!ApplyBy.isHiringPost(categorySlug: "jobs", listingType: "wanted"))
        #expect(!ApplyBy.isHiringPost(categorySlug: "jobs", listingType: nil))
        #expect(!ApplyBy.isHiringPost(categorySlug: "services", listingType: "job"))
    }

    @Test func storedAttributesKeepStringsAndSkipTheRest() throws {
        let json = #"{"applyBy":"2027-01-15","jobType":"full-time","odd":3,"list":["a"]}"#
        let a = try JSONDecoder().decode(StoredAttributes.self, from: Data(json.utf8))
        #expect(a.values == ["applyBy": "2027-01-15", "jobType": "full-time"])
        // Not an object at all: empty, never a thrown decode.
        let b = try JSONDecoder().decode(StoredAttributes.self, from: Data(#"["x"]"#.utf8))
        #expect(b.values.isEmpty)
    }
}

// The post form: the day is asked on a hiring post only, and travels in `attributes` only then.
@MainActor
struct PostApplyByTests {
    @Test func askedOnAJobNotOnLookingForWork() throws {
        let m = PostModel()
        #expect(!m.applyByAsked)
        m.category = try #require(Categories.bySlug("jobs"))
        #expect(m.applyByAsked)                  // intent not loaded yet: the server's default in Jobs is `job`
        #expect(m.applyByProblem == .required)
        #expect(m.missingFields.contains(.specifics))
        m.listingType = "wanted"
        #expect(!m.applyByAsked)
        #expect(m.applyByProblem == nil)
        m.listingType = "job"
        m.applyBy = ApplyBy.window().min
        #expect(m.applyByProblem == nil)
    }

    @Test func aCategoryChangeForgetsTheDay() throws {
        let m = PostModel()
        m.category = try #require(Categories.bySlug("jobs"))
        m.applyBy = ApplyBy.window().min
        m.pickCategory(try #require(Categories.bySlug("services")))
        #expect(m.applyBy == nil)
    }
}
