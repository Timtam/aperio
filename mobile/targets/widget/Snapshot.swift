import Foundation

// The widget's side of the handover. The app derives what is next and leaves it
// in the App Group as JSON; nothing here computes, queries, or opens a database
// — an extension has neither the memory budget nor the access for that.
//
// These constants are duplicated from `modules/cal-ffi/ios/WidgetSnapshotStore`
// and `plugins/withAppGroup.js` because the app and the extension are separate
// targets that share no source. A mismatch fails SILENTLY: the container
// resolves to a different (empty) one, and the widget simply shows no data.

let appGroup = "group.com.aperio.mobile"
let snapshotFileName = "upcoming.json"

/// The shape the app writes: the core's `Upcoming`
/// (`crates/cal-core/src/upcoming.rs`) with the words around it
/// (`mobile/src/state/widgetSnapshot.ts`).
struct WidgetSnapshot: Decodable {
    let version: Int
    let generatedAt: String
    let horizonEnd: String
    /// BCP-47 language tag — the language APERIO is running in.
    let locale: String
    let strings: WidgetStrings
    let items: [WidgetItem]
}

/// The few words the widget has to say that are not data. They arrive with the
/// snapshot because the language is the one picked IN THE APP, which an
/// extension cannot read.
struct WidgetStrings: Decodable {
    let empty: String
    /// The empty state of a widget that shows only TIMED items.
    let noTimed: String
    let stale: String
    let allDay: String
    let today: String
    /// A template with a `{time}` placeholder.
    let runningUntil: String
    let kindEvent: String
    let kindTask: String
    let statusOpen: String
    let statusInProgress: String
}

struct WidgetItem: Decodable {
    let kind: String
    let id: String
    let title: String
    let at: String
    /// When it is over: the end of an event, the time of a task, the end of the
    /// day of a task without one.
    let until: String
    let untimed: Bool
    /// Its place among those of the same moment.
    let rank: Int
    let containerId: String
    let color: String?
    /// `open` or `in_progress` for a task; absent on an event.
    let status: String?
    /// The app is willing to accept a completion for this row: no event, and no
    /// recurring projection, whose rules the app owns and the extension
    /// deliberately does not re-derive.
    let completable: Bool
}

/// The version this build understands. A snapshot from a newer app is refused
/// rather than half-read — the app updates as one unit, but only its own process
/// restarts promptly, so a mismatch is a real (if brief) state.
let supportedSnapshotVersion = 2

enum SnapshotLoader {
    /// The snapshot on disk, or nil when there is none, it cannot be read, or it
    /// comes from a version this build does not know.
    static func load() -> WidgetSnapshot? {
        guard
            let container = FileManager.default
                .containerURL(forSecurityApplicationGroupIdentifier: appGroup),
            let data = try? Data(contentsOf: container.appendingPathComponent(snapshotFileName)),
            let snapshot = try? JSONDecoder().decode(WidgetSnapshot.self, from: data),
            snapshot.version == supportedSnapshotVersion
        else {
            return nil
        }
        return snapshot
    }
}

private let isoParser: ISO8601DateFormatter = {
    let f = ISO8601DateFormatter()
    // The core writes whole seconds.
    f.formatOptions = [.withInternetDateTime]
    return f
}()

private let isoParserWithMillis: ISO8601DateFormatter = {
    let f = ISO8601DateFormatter()
    // A Live Activity's instants come from `toISOString()`, which always carries
    // milliseconds.
    f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return f
}()

/// Parse an instant the app wrote.
func parseInstant(_ raw: String) -> Date? {
    isoParser.date(from: raw) ?? isoParserWithMillis.date(from: raw)
}

extension WidgetSnapshot {
    /// The locale every formatter in this widget should use.
    var resolvedLocale: Locale { localeFor(locale) }
}

extension WidgetItem {
    /// The moment this row stops being "next".
    var expiresAt: Date? { parseInstant(until) }

    /// A timed event that has begun. It does not re-check the end because callers
    /// have already dropped everything expired.
    func isRunning(at date: Date) -> Bool {
        guard !untimed, let start = parseInstant(self.at) else { return false }
        return start <= date
    }

    /// The instant this row orders by at `date` (`cal_core::upcoming` says why):
    /// what has begun and what has no time of day stand where they end, everything
    /// else where it starts.
    ///
    /// Computed HERE rather than trusted from the file's order, because it depends
    /// on the clock. The app wrote its order hours ago — so a "working hours" block
    /// written before it started would still be sitting in front of every meeting
    /// inside it.
    func sortInstant(at date: Date) -> Date {
        if untimed || isRunning(at: date) { return expiresAt ?? .distantFuture }
        return parseInstant(self.at) ?? .distantFuture
    }
}

extension WidgetSnapshot {
    /// Items that have not passed `date`, soonest first.
    ///
    /// Both the filtering AND the order are computed against the RENDER time
    /// rather than taken from the file, which is what makes one snapshot serve a
    /// whole day of timeline entries.
    func items(after date: Date) -> [WidgetItem] {
        // A tap the app has not drained yet is still in the snapshot, and a row
        // that stays put after being ticked reads as a dead button.
        let ticked = ActionQueue.pendingTaps()
        return
            items
            .filter { item in
                guard let expiry = item.expiresAt, expiry > date else { return false }
                return !ticked.contains(item.id)
            }
            // Two at the same moment: the one that has begun first — back-to-back
            // meetings both land on the changeover — then by the rank the core gave
            // them.
            .sorted { lhs, rhs in
                let left = lhs.sortInstant(at: date)
                let right = rhs.sortInstant(at: date)
                if left != right { return left < right }
                let leftRunning = lhs.isRunning(at: date)
                if leftRunning != rhs.isRunning(at: date) { return leftRunning }
                return lhs.rank < rhs.rank
            }
    }

    /// Items with a clock time only, soonest first.
    ///
    /// What the countdown widget is allowed to show. A counter running down to
    /// an ALL-DAY event is meaningless — it has no moment to arrive at — and a
    /// long one is worse than meaningless: a 42-day holiday sorts to the front
    /// and then owns the widget for six weeks, which is exactly the six weeks
    /// the user still has appointments to keep.
    func timedItems(after date: Date) -> [WidgetItem] {
        items(after: date).filter { !$0.untimed }
    }

    /// True once the covered window has run out, so an empty list means "nothing
    /// KNOWN" rather than "nothing planned" — a distinction a blind user cannot
    /// recover from a blank widget.
    func isExhausted(at date: Date) -> Bool {
        guard let horizon = parseInstant(horizonEnd) else { return true }
        return date >= horizon
    }
}
