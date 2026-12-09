import Foundation
import SwiftUI
import EnoUI

/// ⛔ A JOB'S "APPLY BY" DAY — the Swift mirror of src/lib/apply-by.ts (owner, 2026-12-09). Google Jobs needs a first-party
/// job's closing date (Search Console: "Missing field validThrough"), so a HIRING post (Jobs, `job` intent — never
/// "Looking for work") asks for it, required, with no prefill: an ISO day (YYYY-MM-DD) sent as `attributes.applyBy`, from
/// tomorrow to `maxDays` ahead, both counted as VIETNAMESE calendar days. The server still exempts this app's user agent
/// (apply-by.ts nativeFormClient) because older builds stay in the wild, but it holds a day this app DOES send to the same
/// window — so the two must agree: change `maxDays` with APPLY_BY_MAX_DAYS, and the "180" in `errorText` with it.
enum ApplyBy {
    /// The attribute key (apply-by.ts APPLY_BY_KEY) — the key the job importer writes and the listing page prints.
    static let key = "applyBy"
    /// The latest day the form takes, counted from today in Vietnam (apply-by.ts APPLY_BY_MAX_DAYS).
    static let maxDays = 180

    /// Vietnam has kept UTC+7 with no daylight saving since 1975: a FIXED offset, as apply-by.ts vnDay counts it by
    /// arithmetic — so the device's own time zone (a seller abroad, a phone set to UTC) never moves the day.
    static let timeZone = TimeZone(secondsFromGMT: 7 * 3600)!
    /// Gregorian whatever the device's calendar (a Thai phone defaults to Buddhist years): the day goes over the wire
    /// as a Gregorian YYYY-MM-DD.
    static let calendar: Calendar = {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = timeZone
        return c
    }()

    /// A hiring post — job-listing.ts isHiringPost: the Jobs category with the `job` intent. Pass the intent the SERVER will
    /// store: on create an unset one resolves to the category's first type (taxonomy.ts resolveListingType), `job` in Jobs.
    static func isHiringPost(categorySlug: String?, listingType: String?) -> Bool {
        categorySlug == "jobs" && listingType == "job"
    }

    // ── days ──

    /// The Vietnamese calendar day of `date`, YYYY-MM-DD (apply-by.ts vnDay).
    static func day(of date: Date) -> String {
        let c = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", c.year ?? 0, c.month ?? 0, c.day ?? 0)
    }

    /// Noon in Vietnam on `day`, or nil when it is not a real day written YYYY-MM-DD ("2026-02-31" is not one —
    /// apply-by.ts isIsoDay). Noon, not midnight: the picker's value sits mid-day, far from either edge.
    static func date(ofDay day: String) -> Date? {
        guard day.range(of: #"^\d{4}-\d{2}-\d{2}$"#, options: .regularExpression) != nil else { return nil }
        let parts = day.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        var c = DateComponents()
        c.year = parts[0]; c.month = parts[1]; c.day = parts[2]; c.hour = 12
        guard let d = calendar.date(from: c), Self.day(of: d) == day else { return nil }
        return d
    }

    static func isIsoDay(_ v: String) -> Bool { date(ofDay: v) != nil }

    private static func addDays(_ day: String, _ n: Int) -> String {
        guard let d = date(ofDay: day), let moved = calendar.date(byAdding: .day, value: n, to: d) else { return day }
        return Self.day(of: moved)
    }

    /// The days a poster may choose on `now`: tomorrow to `maxDays` ahead, in Vietnam, both included (apply-by.ts
    /// applyByWindow).
    static func window(now: Date = Date()) -> (min: String, max: String) {
        let today = day(of: now)
        return (addDays(today, 1), addDays(today, maxDays))
    }

    /// The picker's bounds for that window: the first day's start to the last day's end, in Vietnam.
    static func range(now: Date = Date()) -> ClosedRange<Date> {
        let w = window(now: now)
        let lo = date(ofDay: w.min).map { $0.addingTimeInterval(-12 * 3600) } ?? now
        let hi = date(ofDay: w.max).map { $0.addingTimeInterval(12 * 3600 - 1) } ?? now
        return lo...max(lo, hi)
    }

    enum Problem: Equatable { case required, invalid }

    /// What is wrong with the day, or nil — apply-by.ts applyByProblem with `required: true`, as the web wizard asks it on
    /// create AND on edit (an older job with no day, or one already past, gets a new one before it can be saved).
    static func problem(_ value: String?, now: Date = Date()) -> Problem? {
        guard let value, !value.isEmpty else { return .required }
        guard isIsoDay(value) else { return .invalid }
        let w = window(now: now)
        return value < w.min || value > w.max ? .invalid : nil
    }

    // ── words ──

    /// The field's label — taxonomy.ts JOB_TEXT_ATTRIBUTES.applyBy, which the listing page prints beside the day.
    static var label: String { L10n.tr("Apply by", "Hạn nộp hồ sơ") }

    /// The web wizard's words for a missing or out-of-window day, and for the server's two refusals (apply_by_required /
    /// apply_by_invalid). ⚠️ "180" IS `maxDays`, written out so the curated pair stays one literal.
    static var errorText: String {
        L10n.tr("Pick a date from tomorrow to 180 days ahead", "Chọn một ngày từ ngày mai đến 180 ngày tới")
    }

    /// The day as the seller reads it, in the app's language ("20 Dec 2026" / "20 thg 12, 2026").
    static func display(_ day: String) -> String {
        guard let d = date(ofDay: day) else { return day }
        let f = DateFormatter()
        f.calendar = calendar
        f.timeZone = timeZone
        f.locale = Locale(identifier: L10n.currentLang)
        f.dateStyle = .medium
        f.timeStyle = .none
        return f.string(from: d)
    }
}

/// The "Apply by" rows of a form section — the post wizard's Specifics and the quick-edit sheet. Three states, after the
/// identity form's expiry field (IdentityVerifyView): ⛔ A DatePicker CANNOT SHOW "NOT SET", so an unset (or no longer
/// valid) day is a row that says so; tapping it reveals a picker over a local DRAFT that the seller commits with a button —
/// revealing the picker never answers the question by itself (no prefill). A valid day is a plain bounded picker.
struct ApplyByField: View {
    @Binding var day: String?
    /// Light the error once the seller tried to save (the form's attempted-submit flag).
    var showError: Bool

    @State private var editing = false
    @State private var draft = Date()

    var body: some View {
        let range = ApplyBy.range()
        let valid = ApplyBy.problem(day) == nil
        Group {
            if valid, let current = day, let currentDate = ApplyBy.date(ofDay: current) {
                // ⚠️ Only a day INSIDE the window gets the bounded picker: a selection outside `in:` is clamped or crashes
                // (IdentityVerifyView's note), and an edit can load a day already past.
                DatePicker(
                    ApplyBy.label,
                    selection: Binding(get: { currentDate }, set: { day = ApplyBy.day(of: $0) }),
                    in: range,
                    displayedComponents: .date
                )
                .vnCalendar()
            } else if !editing {
                EnoListRow(
                    title: ApplyBy.label,
                    // A stored day out of the window (an edit) is shown as it is — the error below says why it must change.
                    subtitle: day.flatMap { $0.isEmpty ? nil : ApplyBy.display($0) } ?? L10n.tr("Not set yet", "Chưa chọn"),
                    accessory: .disclosure
                ) {
                    draft = ApplyBy.date(ofDay: ApplyBy.window().min) ?? range.lowerBound
                    editing = true
                }
            } else {
                DatePicker(ApplyBy.label, selection: $draft, in: range, displayedComponents: .date)
                    .vnCalendar()
                EnoButton(L10n.tr("Use this date", "Dùng ngày này"), variant: .secondary) {
                    day = ApplyBy.day(of: draft)
                    editing = false
                }
            }
            if showError && !valid {
                Text(ApplyBy.errorText).enoText(.caption, color: EnoColor.danger)
            }
        }
    }
}

private extension View {
    /// Show and pick days on Vietnam's calendar, whatever the device's zone, in the app's language.
    func vnCalendar() -> some View {
        environment(\.timeZone, ApplyBy.timeZone)
            .environment(\.calendar, ApplyBy.calendar)
            .environment(\.locale, Locale(identifier: L10n.currentLang))
    }
}
