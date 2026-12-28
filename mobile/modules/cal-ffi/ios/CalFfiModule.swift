import ExpoModulesCore
import Foundation
import UIKit

// Calls the Rust `cal_ffi::parse_attendee` through the UniFFI-generated Swift
// bindings (cal_ffi.swift, compiled into this module) backed by
// CalFfi.xcframework. Engine reuse: the same cal-core parser the desktop and
// the Android build use. Mirrors the Android CalFfiModule.

/// Adapts the UniFFI `CacheObserverBridge` callback to Expo events. A finished
/// background refresh / warm pass calls back here (on a background thread);
/// `sendEvent` forwards it to JS. Mirrors the Android `JsCacheObserver`.
///
/// `@unchecked Sendable`: the bridge protocol is Sendable, since UniFFI calls
/// it from a background thread, and a weak reference has to be a `var`. It is
/// set once in `init` and only read afterwards.
private final class JsCacheObserver: CacheObserverBridge, @unchecked Sendable {
  weak var module: CalFfiModule?
  init(module: CalFfiModule) { self.module = module }
  func cacheUpdated(payloadJson: String) {
    module?.sendEvent("onCacheUpdated", ["payload": payloadJson])
  }
  func refreshStatus(statusJson: String) {
    module?.sendEvent("onCacheRefreshStatus", ["status": statusJson])
  }
  func pendingChanged() {
    module?.sendEvent("onPendingChanges", [:])
  }
}

/// Adapts the UniFFI `ContactSyncObserverBridge` callback to an Expo event. A
/// finished contact-sync pass calls back here (on a background thread);
/// `sendEvent` forwards it to JS. Mirrors the Android `JsContactSyncObserver`.
/// `@unchecked Sendable` for the same reason as `JsCacheObserver`.
private final class JsContactSyncObserver: ContactSyncObserverBridge, @unchecked Sendable {
  weak var module: CalFfiModule?
  init(module: CalFfiModule) { self.module = module }
  func contactsSynced(payloadJson: String) {
    module?.sendEvent("onContactsSynced", ["payload": payloadJson])
  }
}

public class CalFfiModule: Module {
  // Expo runs EVERY AsyncFunction body on ONE shared serial queue
  // ("expo.modules.AsyncFunctionQueue"), so a seconds-long sync round makes
  // every read call queue behind it — on app open the views then sit on
  // "Loading…" until the launch sync finishes, even with a warm SWR cache.
  // The long NETWORK-bound operations therefore run on their own serial
  // queue: sync rounds stay mutually exclusive among themselves, while the
  // reads, writes and lookups on the queues below flow past them. (The Rust
  // Host is Send+Sync — uniffi's contract — and its SQLite access is
  // mutex-guarded, so every queue may safely call into it concurrently.)
  // What is left on the default queue is short: preferences, logs, sounds,
  // the widget, account settings, and the calls that only start a refresh.
  // Each queue has its twin in the Android module; check-ffi-bridges.mjs
  // holds every function to the same one on both platforms.
  private let slowQueue = DispatchQueue(label: "expo.modules.calffi.slow", qos: .userInitiated)

  // Reads of what the host already holds, the cache and the local store, run
  // side by side: paging a view during an account refresh used to wait behind
  // whatever else was queued, and the new days stayed empty until it finished.
  // Concurrent; the host's read pool (four WAL connections) bounds how many
  // reach SQLite at once, a fifth waits there for a free one. The reads never
  // ask a provider: a container that is not cached serves what it has and
  // starts a refresh in the background.
  private let readQueue = DispatchQueue(
    label: "expo.modules.calffi.read", qos: .userInitiated, attributes: .concurrent)

  // Every change this device keeps by itself: colours, groups, markers, local
  // reminders, the day log. One after another in the order JavaScript sent
  // them, and each is done in no time. Apart from the reads.
  private let writeQueue = DispatchQueue(label: "expo.modules.calffi.write", qos: .userInitiated)

  // Reads that ask a provider live (contact search and photos, list members
  // and shares, the signed-in user, the sync devices). Seconds on a slow
  // network, so they wait neither for the cache reads nor in front of them.
  private let lookupQueue = DispatchQueue(label: "expo.modules.calffi.lookup", qos: .userInitiated)

  // The reminder scan, `upcomingRemindersJson`, reads every account live,
  // three to five seconds. On the default queue a check-off waited behind it
  // (TODO B13, 218); on `slowQueue` it would wait for sync rounds and they for
  // it.
  private let remindersQueue = DispatchQueue(label: "expo.modules.calffi.reminders", qos: .utility)

  // Every change that may go to a provider: calendars, events, tasks, contacts,
  // their lists and members, and a pending change you ask to be sent now. It
  // waits for the answer, up to a minute for a long series, and on a serial
  // queue every other change would wait with it. Concurrent, so JavaScript
  // awaits one before it sends another that builds on it. Changes of one item
  // keep their order in the core, by the journal and the item's turn.
  private let sendQueue = DispatchQueue(
    label: "expo.modules.calffi.send", qos: .userInitiated, attributes: .concurrent)

  // The OS calendar/reminders prompt blocks its call until the user answers.
  // On the default queue that froze every read behind it — the screen under
  // the alert sat on "Loading…" — and on `slowQueue` the prompt would wait for
  // a sync round to finish. It gets a queue of its own.
  private let accessQueue = DispatchQueue(label: "expo.modules.calffi.access", qos: .userInitiated)

  // The full on-device engine: accounts + the statically-embedded adapter
  // registry, opened at the app-sandbox database path. Credentials route
  // through IosKeychain (Security-framework Keychain). Mirrors the Android
  // module's `host`.
  //
  // Opening is EXPENSIVE (DB open + migrations + read pool + 17 static
  // plugin registrations + tokio runtime + orchestrator build + cache
  // reconcile) and used to hide inside a `lazy var` — i.e. inside whatever
  // innocuous FIRST bridge call the JS side happened to make, on the
  // default serial AsyncFunction queue, with every later call waiting
  // behind it. `OnCreate` below kicks the open on the slow queue while
  // the JS bundle is still loading, so the first read pays (at most) the
  // REMAINDER of the open, not all of it. A `lazy var` is not
  // thread-safe, hence the explicit lock-guarded once-init.
  private let hostLock = NSLock()
  private var hostStorage: Host?
  private var host: Host {
    hostLock.lock()
    defer { hostLock.unlock() }
    if let opened = hostStorage {
      return opened
    }
    let opened = openHost()
    hostStorage = opened
    return opened
  }

  private func openHost() -> Host {
    // The path comes from `DatabaseLocation`, which also performs the one-time
    // move back OUT of the App Group container: a WAL connection held open on a
    // file in a shared container gets the app killed with 0xdead10cc the moment
    // iOS suspends it, and nothing needs the database there any more. It hands
    // us a verification closure so the container copy is deleted ONLY after the
    // recovered one has been proven to open; see DatabaseLocation.swift for why
    // that ordering is the whole safety argument.
    let dbPath = DatabaseLocation.resolvePath { candidate in
      // Opened and dropped again immediately. This is a probe, not the
      // instance the app runs on — that one is opened below, once, from
      // whichever path the migration settled on.
      _ = try Host.open(dbPath: candidate, keychain: IosKeychain())
    }
    let opened = try! Host.open(dbPath: dbPath, keychain: IosKeychain())
    // Forward external-cache refresh callbacks to JS as Expo events (live-update
    // the open view + a polite announcement). Mirrors the Android module.
    opened.setCacheObserver(observer: JsCacheObserver(module: self))
    // Forward contact-sync pass-finished callbacks to JS. Mirrors the Android module.
    opened.setContactSyncObserver(observer: JsContactSyncObserver(module: self))
    // Install the device calendar/reminders bridge (EventKit). The Host registers
    // any persisted device-calendar account against it now. Android installs its
    // own (events only). Mirrors the keychain/observer injection above.
    opened.setDeviceEventStore(bridge: IosDeviceEventStore())
    // The changes that wait for their provider go from now on.
    opened.startPendingChanges()
    return opened
  }

  /// The shape Expo surfaces to JS as `error.code`.
  ///
  /// Carries the engine's own stable sync code so the mobile frontend can map
  /// it the way the desktop's `useSyncErrorMessage` does. Without it the phone
  /// showed the engine's English `Display` text, because an unmapped Swift
  /// error reaches JS as its description and nothing else.
  final class SyncCodedError: Exception, @unchecked Sendable {
    let syncCode: String
    let syncDetail: String
    init(code: String, detail: String) {
      self.syncCode = code
      self.syncDetail = detail
      super.init()
    }
    override var code: String { syncCode }
    override var reason: String { syncDetail }
  }

  /// A failed host call, with the desktop's own code and its message: a core
  /// error's object as JSON (`Error::shell_message`), which the shells read
  /// through `shellErrorRead`, or a host's own words. Without it an unmapped
  /// Swift error reaches JS as its description and the shared readers match
  /// nothing.
  final class EventCodedError: Exception, @unchecked Sendable {
    let writeCode: String
    let writeDetail: String
    init(code: String, detail: String) {
      self.writeCode = code
      self.writeDetail = detail
      super.init()
    }
    override var code: String { writeCode }
    override var reason: String { writeDetail }
  }

  /// Re-throw any failure of the Rust host with the desktop's code and its
  /// own message (decision 273; TODO B9). An unmapped Swift error reaches JS
  /// as its description, and the shared translator matched nothing: a refusal
  /// or a leftover token was read out in English, and a sync failure showed
  /// the engine's text. The codes are the desktop's (`CommandError`), so one
  /// translator serves both surfaces; a sync failure keeps the engine's own.
  /// Every registration that calls the host goes through it or `groupCoded`
  /// (check-ffi-bridges.mjs fails one that does not). Expo 56 rejects an
  /// AsyncFunction's promise on iOS with the message only, so JS asks the
  /// core what a core error's object in it says, never the code (stage
  /// 2-3d; TODO "iPhone: Expo verliert den Fehlercode").
  private func hostCoded<T>(_ block: () throws -> T) throws -> T {
    do {
      return try block()
    } catch let error as StoreError {
      switch error {
      // A core error, whole: the desktop's code and its object as JSON
      // (`map_store_err`).
      case let .Core(code, detail):
        throw EventCodedError(code: code, detail: detail)
      case let .Sync(code, detail):
        throw SyncCodedError(code: code, detail: detail)
      case let .Auth(detail):
        throw EventCodedError(code: "auth", detail: detail)
      case let .Forbidden(detail):
        throw EventCodedError(code: "forbidden", detail: detail)
      case .NotFound:
        throw EventCodedError(code: "not_found", detail: "not found")
      case let .Conflict(detail):
        throw EventCodedError(code: "conflict", detail: detail)
      case let .Network(detail):
        throw EventCodedError(code: "network", detail: detail)
      case let .Protocol(detail):
        throw EventCodedError(code: "protocol", detail: detail)
      case let .InvalidField(field, detail):
        throw EventCodedError(code: "invalid_input", detail: "\(field): \(detail)")
      case let .Unsupported(detail):
        throw EventCodedError(code: "unsupported", detail: detail)
      case let .Open(detail), let .Storage(detail):
        throw EventCodedError(code: "internal", detail: detail)
      }
    }
  }

  /// Run an event write as an iOS background task (decision 229): a new series
  /// writes its deleted and changed occurrences one by one (Exchange, Google,
  /// Microsoft 365) and can take up to half a minute, with many changed ones up
  /// to a minute, and a write the system suspends halfway leaves a series that
  /// may stand. iOS grants about half a minute after the app leaves the
  /// foreground, and does not promise it: a long write can outlast it. The task
  /// ends with the write, or when the grant runs out. A task's write is one
  /// request, but one cut off in between may or may not have arrived.
  private func inBackgroundTask<T>(_ name: String, _ block: () throws -> T) throws -> T {
    let time = BackgroundTime(name)
    defer { time.end() }
    return try block()
  }

  /// What is left of the pending changes, as JavaScript reads it.
  private func leftToJs(_ left: PendingLeft) -> [String: Any?] {
    [
      "waiting": left.waiting,
      "questions": left.questions,
      "failed": left.failed,
      "signIn": left.signIn,
      "goesNow": left.goesNow,
    ]
  }

  /// The background time JavaScript asked for (`holdBackgroundTime`).
  private let heldTime = HeldBackgroundTime()

  /// `hostCoded` for a grouping request, whose one conflict can only mean that
  /// both named events are already in different groups: a sentence of its own
  /// ("take one of them out first").
  private func groupCoded<T>(_ block: () throws -> T) throws -> T {
    try hostCoded {
      do {
        return try block()
      } catch let StoreError.Conflict(detail) {
        throw SyncCodedError(code: "event_group_conflict", detail: detail)
      }
    }
  }

  public func definition() -> ModuleDefinition {
    Name("CalFfi")

    // External-cache push events (the mobile analogue of the desktop Tauri
    // cache-updated / cache-refresh-status events). onCacheUpdated carries
    // { payload: "<CacheUpdatedPayload JSON>" }; onCacheRefreshStatus carries
    // { status: "<CacheRefreshStatus JSON>" }. onPendingChanges carries nothing:
    // the list of the pending changes is read again.
    Events("onCacheUpdated", "onCacheRefreshStatus", "onContactsSynced", "onPendingChanges")

    // Eager engine open (see `host`): start the expensive Host construction
    // off the critical path, while the JS bundle is still loading. The slow
    // queue keeps it clear of the default AsyncFunction queue; the lock in
    // the accessor makes a racing first call simply wait for the remainder.
    OnCreate {
      self.slowQueue.async {
        // Native lines (the background wake-up's) go to the Host's log from
        // here on, including those written while it was still opening.
        let host = self.host
        NativeLog.install { level, message in
          host.logLine(level: level, message: message)
        }
      }
    }

    Function("parseAttendee") { (entry: String) -> [String: Any?] in
      let parsed = parseAttendee(entry: entry)
      return ["name": parsed.name, "email": parsed.email]
    }

    // ─── Text ordering (synchronous, and that is the point) ───
    // The tiebreaker every list in this app ends in, from `cal_core::collation`
    // via the Swift bindings. `Function`, not `AsyncFunction`: the callers are
    // `Array.prototype.sort` comparators, which cannot await. Same reason the
    // desktop reaches these through WebAssembly — see DESIGN §4.3 for the door,
    // §4.4 for the rule that goes through it.
    //
    // `languageTag` is the language the USER chose in Aperio. Every
    // `localeCompare` this replaces passed `undefined` and so followed the
    // DEVICE, which meant German text ordered by English rules on an English
    // phone.
    Function("compareNames") { (a: String, b: String, languageTag: String) -> Int32 in
      compareNames(a: a, b: b, languageTag: languageTag)
    }

    Function("compareTitles") { (a: String, b: String, languageTag: String) -> Int32 in
      compareTitles(a: a, b: b, languageTag: languageTag)
    }

    // ─── Task priority (synchronous, and that is the point) ───
    // The ranking every task list sorts by, from `cal_core::task_priority`.
    // `Function`, not `AsyncFunction`: the callers are `Array.prototype.sort`
    // comparators, which cannot await.
    //
    // Until these existed the rule was reachable from the DESKTOP only — it
    // lived in `crates/cal-core-wasm`, the desktop's own binding — so this app
    // ran the TypeScript copy while the desktop ran Rust. Two devices showing
    // one task list have to put the same task first.
    Function("priorityRank") { (priority: String, scale: String) -> UInt32 in
      try priorityRank(priority: priority, scale: scale)
    }

    Function("isImportantPriority") { (priority: String) -> Bool in
      try isImportantPriority(priority: priority)
    }

    Function("normalPriority") { (previous: String) -> String in
      try normalPriority(previous: previous)
    }

    // ─── Conference detection ───
    // Finding the online meeting in an event, from `cal_core::conferencing`.
    // JSON in, JSON out — the same shape the desktop's WebAssembly door uses.
    //
    // This replaces `shared/conferencing.ts`, a second implementation of the
    // same rule that ran here in production with nothing pinning the two
    // together.
    Function("detectConference") { (sourcesJson: String) -> String in
      try detectConference(sourcesJson: sourcesJson)
    }

    // Recognising a copy — "these two rows look like one appointment".
    //
    // `Function`, not `AsyncFunction`, and that is the whole point: both
    // callers ask during a render, where nothing can await.
    Function("findGroupSuggestions") { (inputJson: String) -> String in
      try findGroupSuggestions(inputJson: inputJson)
    }

    Function("suggestGroupMate") { (inputJson: String) -> String in
      try suggestGroupMate(inputJson: inputJson)
    }

    // Hiding a provider-side meeting that already has a calendar entry.
    Function("withoutDuplicateMeetings") { (eventsJson: String) -> String in
      try withoutDuplicateMeetings(eventsJson: eventsJson)
    }

    // Pairing a meeting with its appointment, and the URL fold behind it.
    Function("findMeetingLinkPairs") { (inputJson: String) -> String in
      try findMeetingLinkPairs(inputJson: inputJson)
    }

    Function("normalizeJoinUrl") { (url: String) -> String in
      normalizeJoinUrl(url: url)
    }

    // The clock a series repeats on: the stored name, or "" for UTC.
    Function("seriesClockZone") { (tzid: String) -> String in
      seriesClockZone(tzid: tzid)
    }

    Function("canonicalZone") { (name: String) -> String in
      canonicalZone(name: name)
    }

    // Which clock a series' rule is read on: an all-day series repeats on the
    // device's calendar days (48a). Synchronous, for the same reason.
    Function("expansionClock") { (allDay: Bool, tzid: String) -> String in
      expansionClock(allDay: allDay, tzid: tzid)
    }

    // The world zone list: its names, the search, where a stored or device
    // zone stands, and the offsets.
    Function("zoneLabels") { () -> String in
      try zoneLabels()
    }

    Function("zoneSearch") { (inputJson: String) -> String in
      try zoneSearch(inputJson: inputJson)
    }

    Function("zoneChoice") { (inputJson: String) -> String in
      try zoneChoice(inputJson: inputJson)
    }

    Function("zoneOffsets") { (inputJson: String) -> String in
      try zoneOffsets(inputJson: inputJson)
    }

    Function("zoneGroups") { (inputJson: String) -> String in
      try zoneGroups(inputJson: inputJson)
    }

    // Folding a group into one row — what a day actually looks like.
    Function("collapseEventGroups") { (inputJson: String) -> String in
      try collapseEventGroups(inputJson: inputJson)
    }

    // Carrying a change to the other copies.
    Function("planCarry") { (inputJson: String) -> String in
      try planCarry(inputJson: inputJson)
    }

    Function("occurrenceCarryFields") { (inputJson: String) -> String in
      try occurrenceCarryFields(inputJson: inputJson)
    }

    Function("futureCarryFields") { (inputJson: String) -> String in
      try futureCarryFields(inputJson: inputJson)
    }

    Function("carryOntoFields") { (inputJson: String) -> String in
      try carryOntoFields(inputJson: inputJson)
    }

    // Grouping the task view. Asked while rendering.
    Function("groupTasks") { (inputJson: String) -> String in
      try groupTasks(inputJson: inputJson)
    }

    // The calendar-day task rules. Asked while rendering.
    Function("tasksOnDays") { (inputJson: String) -> String in
      try tasksOnDays(inputJson: inputJson)
    }

    Function("backlogWeeks") { (inputJson: String) -> String in
      try backlogWeeks(inputJson: inputJson)
    }

    Function("splitDeadlinesByWeek") { (inputJson: String) -> String in
      try splitDeadlinesByWeek(inputJson: inputJson)
    }

    // The task vocabulary's i18n keys (read once at install) and the subtask
    // progress for a whole list.
    Function("taskI18nKeys") { () -> String in
      taskI18nKeys()
    }

    Function("subtaskProgress") { (inputJson: String) -> String in
      try subtaskProgress(inputJson: inputJson)
    }

    // The recurring-task projection: occurrences in a window, one step of
    // the walk, and what a move can be where the source owns the date.
    Function("expandTaskOccurrences") { (inputJson: String) -> String in
      try expandTaskOccurrences(inputJson: inputJson)
    }

    Function("nextTaskOccurrence") { (inputJson: String) -> String in
      try nextTaskOccurrence(inputJson: inputJson)
    }

    Function("occurrenceMoveTarget") { (inputJson: String) -> String in
      try occurrenceMoveTarget(inputJson: inputJson)
    }

    // The assignment rules: how many people a list can hold on one task, and
    // what a list of assignees is trimmed to.
    Function("taskAssignmentMode") { (inputJson: String) -> String in
      try taskAssignmentMode(inputJson: inputJson)
    }

    Function("clampAssignees") { (inputJson: String) -> String in
      try clampAssignees(inputJson: inputJson)
    }

    // The signature block of a description: read, strip, apply.
    Function("signatureIn") { (inputJson: String) -> String in
      try signatureIn(inputJson: inputJson)
    }

    Function("stripSignature") { (inputJson: String) -> String in
      try stripSignature(inputJson: inputJson)
    }

    Function("applySignature") { (inputJson: String) -> String in
      try applySignature(inputJson: inputJson)
    }

    // The day-start rules: one question, one answer.
    Function("dayStart") { (inputJson: String) -> String in
      try dayStart(inputJson: inputJson)
    }

    // The task settings: reading, effective settings per list, what a change stores.
    Function("taskSettings") { (inputJson: String) -> String in
      try taskSettings(inputJson: inputJson)
    }

    // Shifting a recurring series by whole days: one question, one answer.
    Function("seriesShift") { (inputJson: String) -> String in
      try seriesShift(inputJson: inputJson)
    }

    // The deleted occurrences a series keeps from a cut on: one question, one answer.
    Function("tailExceptions") { (inputJson: String) -> String in
      try tailExceptions(inputJson: inputJson)
    }

    // A repeat rule in words: keys and values the surface renders.
    Function("recurrenceSummary") { (inputJson: String) -> String in
      try recurrenceSummary(inputJson: inputJson)
    }

    // Changing the clock a series repeats on: the question and both answers.
    Function("seriesClockChange") { (questionJson: String) -> String in
      try seriesClockChange(questionJson: questionJson)
    }

    // Where a series' changed occurrences stand on its new clock.
    Function("movedSlots") { (questionJson: String) -> String in
      try movedSlots(questionJson: questionJson)
    }

    // What a copy gets when its series' zone change is carried to it.
    Function("zoneCarry") { (questionJson: String) -> String in
      try zoneCarry(questionJson: questionJson)
    }

    // The zone part of an event's form: open, view, save, the default, a
    // pick, a switch, the series' zone, into a calendar, onto a copy.
    Function("eventZoneForm") { (questionJson: String) -> String in
      try eventZoneForm(questionJson: questionJson)
    }

    // A failed call as a shell reads it, and what a later call's error
    // becomes once an earlier one landed: the core's rules (stage 2-3d).
    Function("shellErrorRead") { (handedJson: String) -> String in
      try shellErrorRead(handedJson: handedJson)
    }

    Function("shellAfterLanded") { (questionJson: String) -> String in
      try shellAfterLanded(questionJson: questionJson)
    }

    // Dates and times on a series' clock: wallOf, instantOf, untilOn.
    Function("wallClock") { (questionJson: String) -> String in
      try wallClock(questionJson: questionJson)
    }

    // The parts a repeat rule takes from a day: weekday, nth weekday, month.
    Function("dayParts") { (dayKey: String) -> String in
      dayParts(dayKey: dayKey)
    }

    // The calendar week each day is shown in, with its ISO number.
    Function("calendarWeeks") { (inputJson: String) -> String in
      try calendarWeeks(inputJson: inputJson)
    }

    // ─── Tasks / lists / sections (JSON bridge, sync-logged) ───
    // The full task / list / section domain crosses as a JSON string in the
    // cal_core serde shape — identical to the desktop's Tauri payloads — so this
    // layer is a trivial passthrough; each Host mutation appends the matching
    // SyncEvent. Mirrors the Android module.

    AsyncFunction("taskListsJson") { () -> String in
      try self.hostCoded {
        try self.host.taskListsJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("createTaskListJson") { (name: String) -> String in
      try self.hostCoded {
        try self.host.createTaskListJson(name: name)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("reparentTaskList") { (id: String, parentId: String?) in
      try self.hostCoded {
        try self.host.reparentTaskList(id: id, parentId: parentId)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("deleteTaskList") { (id: String) in
      try self.hostCoded {
        try self.host.deleteTaskList(id: id)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("tasksJson") { (listId: String) -> String in
      try self.hostCoded {
        try self.host.tasksJson(listId: listId)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("taskJson") { (id: String) -> String in
      try self.hostCoded {
        try self.host.taskJson(id: id)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("createTaskJson") {
      (listId: String, newTaskJson: String, mayWait: Bool, askedJson: String) -> String in
      try self.inBackgroundTask("aperio.createTask") {
        try self.hostCoded {
          try self.host.createTaskJson(
            listId: listId, newTaskJson: newTaskJson, mayWait: mayWait, askedJson: askedJson)
        }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("updateTaskJson") {
      (taskJson: String, beforeJson: String, mayWait: Bool, byJson: String) -> String in
      try self.inBackgroundTask("aperio.updateTask") {
        try self.hostCoded {
          try self.host.updateTaskJson(
            taskJson: taskJson, beforeJson: beforeJson, mayWait: mayWait, byJson: byJson)
        }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("deleteTaskJson") { (deletionJson: String) -> String in
      try self.inBackgroundTask("aperio.deleteTask") {
        try self.hostCoded { try self.host.deleteTaskJson(deletionJson: deletionJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("taskFamilyJson") { (taskId: String, listId: String) -> String in
      try self.hostCoded { try self.host.taskFamilyJson(id: taskId, listId: listId) }
    }.runOnQueue(readQueue)

    AsyncFunction("moveFamilyJson") { (familyJson: String) -> String in
      try self.inBackgroundTask("aperio.moveFamily") {
        try self.hostCoded { try self.host.moveFamilyJson(familyJson: familyJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("copyTaskJson") { (copyJson: String) -> String in
      try self.inBackgroundTask("aperio.copyTask") {
        try self.hostCoded { try self.host.copyTaskJson(copyJson: copyJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("changeTaskStatusJson") { (changeJson: String) -> String in
      try self.inBackgroundTask("aperio.changeTaskStatus") {
        try self.hostCoded { try self.host.changeTaskStatusJson(changeJson: changeJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("createSubtaskJson") { (subtaskJson: String) -> String in
      try self.inBackgroundTask("aperio.createSubtask") {
        try self.hostCoded { try self.host.createSubtaskJson(subtaskJson: subtaskJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("saveTaskJson") { (editJson: String) -> String in
      try self.inBackgroundTask("aperio.saveTask") {
        try self.hostCoded { try self.host.saveTaskJson(editJson: editJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("createTaskWithSubtasksJson") { (newJson: String) -> String in
      try self.inBackgroundTask("aperio.createTaskWithSubtasks") {
        try self.hostCoded { try self.host.createTaskWithSubtasksJson(newJson: newJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("sectionsJson") { (listId: String) -> String in
      try self.hostCoded {
        try self.host.sectionsJson(listId: listId)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("createSectionJson") { (listId: String, name: String, position: Int, colorLabel: String?) -> String in
      try self.hostCoded {
        try self.host.createSectionJson(
          listId: listId, name: name, position: UInt32(position), colorLabel: colorLabel)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("updateSectionJson") { (sectionJson: String) -> String in
      try self.hostCoded {
        try self.host.updateSectionJson(sectionJson: sectionJson)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("deleteSection") { (id: String, listId: String?) in
      try self.hostCoded {
        try self.host.deleteSection(id: id, listId: listId)
      }
    }.runOnQueue(sendQueue)

    // ─── Accounts (the full engine: external adapters + secrets) ───
    // JSON passthrough in the cal_core/desktop wire shape; a thrown StoreError
    // rejects the JS promise. Mirrors the Android module.

    AsyncFunction("accountsJson") { (lang: String?) -> String in
      try self.hostCoded {
        try self.host.accountsJson(lang: lang)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("createAccountJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.createAccountJson(requestJson: requestJson)
      }
    }

    AsyncFunction("testAccountValuesJson") { (requestJson: String) in
      try self.hostCoded {
        try self.host.testAccountValuesJson(requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    AsyncFunction("runAccountActionJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.runAccountActionJson(requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    AsyncFunction("deleteAccount") { (accountId: String) in
      try self.hostCoded {
        try self.host.deleteAccount(accountId: accountId)
      }
    }

    AsyncFunction("renameAccountJson") { (id: String, newName: String) -> String in
      try self.hostCoded {
        try self.host.renameAccountJson(id: id, newName: newName)
      }
    }

    // Run the OS calendar/reminders permission prompt: the add-account "grant
    // access" step, and at start when deviceCalendarAccessJson says to ask.
    // `true` ⇒ every requested entity was granted. On its own queue (see
    // accessQueue): it blocks until the user answers.
    AsyncFunction("requestDeviceCalendarAccess") { (events: Bool, reminders: Bool) -> Bool in
      try self.hostCoded {
        try self.host.requestDeviceCalendarAccess(events: events, reminders: reminders)
      }
    }.runOnQueue(accessQueue)

    // What the OS allows for the device calendars and reminders, and whether to
    // ask now (decision 166). Asks nobody.
    AsyncFunction("deviceCalendarAccessJson") { () -> String in
      try self.hostCoded {
        try self.host.deviceCalendarAccessJson()
      }
    }

    // Android's record of having asked (decision 172). iOS says "never asked"
    // itself (authorizationStatus), so there is nothing to note.
    Function("noteDeviceCalendarAsked") { () -> Void in
    }

    // Force a full cold re-sync of one external account (clears its delta tokens
    // + cached window, then kicks a warm pass). The recovery action for a "stuck"
    // external cache; credentials are untouched.
    AsyncFunction("resetAccountSync") { (accountId: String) in
      try self.hostCoded {
        try self.host.resetAccountSync(accountId: accountId)
      }
    }

    AsyncFunction("listAccountsMissingCredentialsJson") { (lang: String?) -> String in
      try self.hostCoded {
        try self.host.listAccountsMissingCredentialsJson(lang: lang)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("setAccountSecret") { (accountId: String, secret: String) in
      try self.hostCoded {
        try self.host.setAccountSecret(accountId: accountId, secret: secret)
      }
    }

    // ─── Calendars + events (local + external adapters) ───
    // JSON passthrough; routing happens Rust-side. Mirrors the Android module.

    AsyncFunction("listCalendarsJson") { () -> String in
      try self.hostCoded {
        try self.host.listCalendarsJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("createCalendarJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.createCalendarJson(requestJson: requestJson)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("deleteCalendar") { (id: String) in
      try self.hostCoded {
        try self.host.deleteCalendar(id: id)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("getEventsJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.getEventsJson(requestJson: requestJson)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("getEventByIdJson") { (id: String, calendarId: String?) -> String in
      try self.hostCoded {
        try self.host.getEventByIdJson(id: id, calendarId: calendarId)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("queryFreeBusyJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.queryFreeBusyJson(requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    // A series to be moved or copied, read whole. The provider may be asked:
    // lookupQueue hosts the network-bound reads somebody waits for.
    AsyncFunction("wholeSeriesJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.wholeSeriesJson(requestJson: requestJson)
      }
    }.runOnQueue(lookupQueue)

    // An invitation sent as a file (DESIGN-invitation-file.md, stage 5): the
    // core writes it under the app's caches folder, which the mail composer
    // attaches from. Slow: a Google series may be loaded first.
    AsyncFunction("invitationMailJson") { (requestJson: String) -> String in
      try self.hostCoded { () -> String in
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        return try self.host.invitationMailJson(requestJson: requestJson, dir: caches.path)
      }
    }.runOnQueue(slowQueue)

    // The guests' answers a reply file brought, entered at their meetings
    // (stage 6). Slow: an answer may be written to the provider.
    AsyncFunction("applyInvitationRepliesJson") { (repliesJson: String) -> String in
      try self.hostCoded { try self.host.applyInvitationRepliesJson(repliesJson: repliesJson) }
    }.runOnQueue(slowQueue)

    // The answers a meeting invited by file shows for its guests: a
    // preference read, no provider.
    AsyncFunction("invitationGuestAnswersJson") { (eventJson: String, occurrence: String?) -> String in
      try self.hostCoded {
        try self.host.invitationGuestAnswersJson(eventJson: eventJson, occurrence: occurrence)
      }
    }

    AsyncFunction("createEventJson") { (requestJson: String) -> String in
      try self.inBackgroundTask("createEventJson") {
        try self.hostCoded { try self.host.createEventJson(requestJson: requestJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("updateEventJson") { (eventJson: String, previousCalendarId: String?) -> String in
      try self.inBackgroundTask("updateEventJson") {
        try self.hostCoded {
          try self.host.updateEventJson(eventJson: eventJson, previousCalendarId: previousCalendarId)
        }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("deleteEventJson") { (id: String, calendarId: String?, sendCancellations: Bool?, withMeeting: Bool, mayWait: Bool) -> String? in
      try self.inBackgroundTask("aperio.deleteEvent") {
        try self.hostCoded {
          try self.host.deleteEventJson(
            id: id, calendarId: calendarId, sendCancellations: sendCancellations,
            withMeeting: withMeeting, mayWait: mayWait)
        }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("addEventExdateJson") { (id: String, occurrence: String, calendarId: String, sendCancellations: Bool, withMeeting: Bool, mayWait: Bool) -> String? in
      try self.inBackgroundTask("aperio.skipOccurrence") {
        try self.hostCoded {
          try self.host.addEventExdateJson(
            id: id, occurrence: occurrence, calendarId: calendarId,
            sendCancellations: sendCancellations, withMeeting: withMeeting, mayWait: mayWait)
        }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("detachOccurrenceJson") { (detachJson: String) -> String in
      try self.inBackgroundTask("aperio.detachOccurrence") {
        try self.hostCoded { try self.host.detachOccurrenceJson(detachJson: detachJson) }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("splitSeriesJson") { (splitJson: String) -> String in
      try self.inBackgroundTask("aperio.splitSeries") {
        try self.hostCoded { try self.host.splitSeriesJson(splitJson: splitJson) }
      }
    }.runOnQueue(sendQueue)

    // ─── Importing a file (DESIGN-file-import.md) ───
    // The formats the enabled plugins read (the document picker's filter), and
    // one file read through the plugin for its format. Nothing is written.

    AsyncFunction("fileImportFormatsJson") { (lang: String) -> String in
      try self.hostCoded { try self.host.fileImportFormatsJson(lang: lang) }
    }

    AsyncFunction("readImportFileJson") { (path: String) -> String in
      try self.hostCoded { try self.host.readImportFileJson(path: path) }
    }

    // ─── Sync ───

    // The sync SCREEN's verb: point this device at an account it already has.
    // Probes the target before it commits, so it belongs on the slow queue with
    // the other network-touching calls.
    AsyncFunction("selectSyncAccount") { (accountId: String) in
      try self.hostCoded { try self.host.selectSyncAccount(accountId: accountId) }
    }.runOnQueue(slowQueue)

    AsyncFunction("syncStatusJson") { () -> String in
      try self.hostCoded { try self.host.syncStatusJson() }
    }.runOnQueue(readQueue)

    AsyncFunction("syncNowJson") { (trigger: String) -> String in
      try self.hostCoded { try self.host.syncNowJson(trigger: trigger) }
    }.runOnQueue(slowQueue)

    AsyncFunction("disconnectSync") { () in
      try self.hostCoded {
        try self.host.disconnectSync()
      }
    }

    AsyncFunction("getSyncAdapterSummaryJson") { () -> String in
      try self.hostCoded {
        try self.host.getSyncAdapterSummaryJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("pushNow") { (trigger: String) -> Int in
      try self.hostCoded {
        Int(try self.host.pushNow(trigger: trigger))
      }
    }.runOnQueue(slowQueue)

    AsyncFunction("listSyncLogJson") { (limit: Int) -> String in
      try self.hostCoded {
        try self.host.listSyncLogJson(limit: UInt32(limit))
      }
    }.runOnQueue(readQueue)

    AsyncFunction("clearSyncLog") {
      try self.hostCoded {
        try self.host.clearSyncLog()
      }
    }

    AsyncFunction("compactNowJson") { () -> String in
      try self.hostCoded { try self.host.compactNowJson() }
    }.runOnQueue(slowQueue)

    // ─── The list of the pending changes ─────────────────────────────────────
    // DESIGN-write-operations.md §9.4.7.

    AsyncFunction("pendingChangesJson") { () -> String in
      try self.hostCoded {
        try self.host.pendingChangesJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("retryPendingChangeJson") { (id: String) -> String in
      try self.hostCoded {
        try self.host.retryPendingChangeJson(id: id)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("discardPendingChange") { (id: String) -> Bool in
      try self.hostCoded {
        try self.host.discardPendingChange(id: id)
      }
    }

    AsyncFunction("decidePendingChange") { (id: String, keepMine: Bool) -> Bool in
      try self.hostCoded {
        try self.host.decidePendingChange(id: id, keepMine: keepMine)
      }
    }

    AsyncFunction("pausePendingChanges") { (accountId: String, paused: Bool) in
      try self.hostCoded {
        try self.host.pausePendingChanges(accountId: accountId, paused: paused)
      }
    }

    // For an app that was left or woken in the background: it waits for the
    // providers, up to the time it is given.
    AsyncFunction("sendPendingWithin") { (withinMs: Int) -> [String: Any?] in
      try self.hostCoded {
        self.leftToJs(try self.host.sendPendingWithin(withinMs: UInt32(withinMs)))
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("pendingLeft") { () -> [String: Any?] in
      try self.hostCoded {
        self.leftToJs(try self.host.pendingLeft())
      }
    }.runOnQueue(readQueue)

    // iOS only: have the app go on for a while after it was left, until
    // `releaseBackgroundTime` or for as long as iOS grants. A plain `Function`:
    // it has to be held before the app is suspended.
    Function("holdBackgroundTime") { () -> Int in
      self.heldTime.hold()
    }

    Function("releaseBackgroundTime") { (id: Int) in
      self.heldTime.release(id)
    }

    AsyncFunction("pendingNewsJson") { () -> String in
      try self.hostCoded {
        try self.host.pendingNewsJson()
      }
    }

    AsyncFunction("refreshExternalCache") {
      try self.hostCoded {
        self.host.refreshExternalCache()
      }
    }

    AsyncFunction("refreshAccountCache") { (accountId: String) in
      try self.hostCoded {
        self.host.refreshAccountCache(accountId: accountId)
      }
    }

    AsyncFunction("refreshAccountsCacheJson") { (accountIdsJson: String) in
      try self.hostCoded {
        try self.host.refreshAccountsCacheJson(accountIdsJson: accountIdsJson)
      }
    }

    AsyncFunction("refreshExternalCacheInBackground") {
      try self.hostCoded {
        self.host.refreshExternalCacheInBackground()
      }
    }

    AsyncFunction("getCacheRefreshStatusJson") { () -> String in
      try self.hostCoded {
        try self.host.getCacheRefreshStatusJson()
      }
    }.runOnQueue(readQueue)

    // Per-account refresh-error surface (silent-staleness warning).
    AsyncFunction("refreshErrorsJson") { () -> String in
      try self.hostCoded {
        try self.host.refreshErrorsJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("warmCacheOnForeground") {
      try self.hostCoded {
        self.host.warmCacheOnForeground()
      }
    }

    AsyncFunction("warmCacheOnInterval") {
      try self.hostCoded {
        self.host.warmCacheOnInterval()
      }
    }

    // Contact sync (§10.5). The pass is driven from JS (manual button /
    // foreground); the interval + include-read-only prefs are device-local.
    AsyncFunction("syncContactsNow") { (includeReadOnly: Bool?) -> Bool in
      try self.hostCoded { try self.host.syncContactsNow(includeReadOnly: includeReadOnly) }
    }.runOnQueue(slowQueue)

    AsyncFunction("getContactsSyncStatusJson") { () -> String in
      try self.hostCoded {
        try self.host.getContactsSyncStatusJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("setContactsIncludeReadOnlyOnSync") { (enabled: Bool) in
      try self.hostCoded {
        try self.host.setContactsIncludeReadOnlyOnSync(enabled: enabled)
      }
    }

    AsyncFunction("clearContactsCache") { () -> Int in
      try self.hostCoded {
        Int(try self.host.clearContactsCache())
      }
    }

    // Diagnostics / logs (§ Diagnostics).
    AsyncFunction("getLogLevel") { () -> String in
      try self.hostCoded {
        try self.host.getLogLevel()
      }
    }

    AsyncFunction("setLogLevel") { (level: String) in
      try self.hostCoded {
        try self.host.setLogLevel(level: level)
      }
    }

    AsyncFunction("getRecentLogs") { (lines: Int?) -> String in
      try self.hostCoded {
        try self.host.getRecentLogs(lines: lines.map { UInt32($0) })
      }
    }

    AsyncFunction("collectLogs") { (redact: Bool?) -> String in
      try self.hostCoded {
        try self.host.collectLogs(redact: redact)
      }
    }

    AsyncFunction("clearLogs") {
      try self.hostCoded {
        try self.host.clearLogs()
      }
    }

    // Feedback form (host_core::feedback): JSON of the generated types in and
    // out, like the desktop's commands.
    AsyncFunction("feedbackInfoJson") { (detailsJson: String) -> String in
      try self.hostCoded {
        try self.host.feedbackInfoJson(detailsJson: detailsJson)
      }
    }

    // Reads, redacts and zips up to 32 MB of logs: seconds on a phone, so not
    // on the default queue either.
    AsyncFunction("feedbackLogs") { () -> String in
      try self.hostCoded {
        try self.host.feedbackLogs()
      }
    }.runOnQueue(lookupQueue)

    // What the send would refuse at once: no network, so the default queue.
    AsyncFunction("feedbackCheckJson") { (draftJson: String) -> String in
      try self.hostCoded {
        try self.host.feedbackCheckJson(draftJson: draftJson)
      }
    }

    // A send is two requests with 60 s timeouts each, and one more pair when
    // the captcha answer expired: never on the default queue, which every
    // short call shares. lookupQueue hosts the other network-bound calls.
    AsyncFunction("sendFeedbackJson") { (draftJson: String, detailsJson: String) -> String in
      try self.hostCoded {
        try self.host.sendFeedbackJson(draftJson: draftJson, detailsJson: detailsJson)
      }
    }.runOnQueue(lookupQueue)

    // The app's own version and build, for the feedback form's system line.
    // EAS assigns the build number at build time, so app.json does not know
    // it; the installed bundle does.
    Function("appVersion") { () -> [String: String] in
      let info = Bundle.main.infoDictionary
      return [
        "version": info?["CFBundleShortVersionString"] as? String ?? "",
        "build": info?["CFBundleVersion"] as? String ?? "",
      ]
    }

    AsyncFunction("syncConflictCount") { () -> Int in
      Int(try self.hostCoded { try self.host.syncConflictCount() })
    }.runOnQueue(readQueue)

    AsyncFunction("listSyncConflictsJson") { () -> String in
      try self.hostCoded {
        try self.host.listSyncConflictsJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("resolveSyncConflict") { (id: Int, choice: String) in
      try self.hostCoded {
        try self.host.resolveSyncConflict(id: Int64(id), choice: choice)
      }
    }.runOnQueue(writeQueue)

    // ─── Reminders ───
    // Upcoming reminder triggers (local + external) within a horizon, for the JS
    // layer to schedule as expo-notifications.

    AsyncFunction("upcomingRemindersJson") { (horizonMinutes: Int) -> String in
      try self.hostCoded {
        try self.host.upcomingRemindersJson(horizonMinutes: UInt32(horizonMinutes))
      }
    }.runOnQueue(remindersQueue)

    // Live Activities for events (DESIGN-live-activities.md): the notification
    // list AND the plan from one reminder scan, so on the same queue.
    AsyncFunction("liveActivityPlanJson") { (horizonMinutes: Int, hiddenCalendarsJson: String) -> String in
      try self.hostCoded {
        try self.host.liveActivityPlanJson(
          horizonMinutes: UInt32(horizonMinutes),
          hiddenCalendarsJson: hiddenCalendarsJson
        )
      }
    }.runOnQueue(remindersQueue)

    // "On next app start" reminders: what is due at this opening (a local read,
    // so not behind the slow reminder scan), and what the phone showed.
    AsyncFunction("appStartRemindersJson") { (hiddenCalendarsJson: String) -> String in
      try self.hostCoded {
        try self.host.appStartRemindersJson(hiddenCalendarsJson: hiddenCalendarsJson)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("markAppStartRung") { (rungJson: String) in
      try self.hostCoded {
        try self.host.markAppStartRung(rungJson: rungJson)
      }
    }.runOnQueue(writeQueue)

    // ─── Custom reminder sounds (§14.4 / §19.2.2) ─────────────────────────────
    // iOS can't use a runtime file as a notification sound, so here these drive
    // import + in-app preview + sync only; the notification falls back to default.

    AsyncFunction("importSoundJson") { (path: String) -> String in
      try self.hostCoded {
        try self.host.importSoundJson(path: path)
      }
    }

    AsyncFunction("listCustomSoundsJson") { () -> String in
      try self.hostCoded {
        try self.host.listCustomSoundsJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("customSoundPath") { (sha256: String) -> String? in
      try self.hostCoded {
        try self.host.customSoundPath(sha256: sha256)
      }
    }

    AsyncFunction("deleteCustomSound") { (sha256: String) in
      try self.hostCoded {
        try self.host.deleteCustomSound(sha256: sha256)
      }
    }

    // No-op on iOS: UNNotificationSound only plays sounds bundled into the app
    // at build time, so a runtime-imported custom sound can't drive a
    // notification here — the scheduler keeps the default sound. (Android creates
    // a per-sound channel; this stub keeps the JS surface uniform.)
    AsyncFunction("ensureCustomSoundChannel") { (_: String, _: String, _: String) in
    }

    // ─── User preferences (generic key/value; synced-key whitelist) ───
    AsyncFunction("getUserPref") { (key: String) -> String? in
      try self.hostCoded {
        try self.host.getUserPref(key: key)
      }
    }

    AsyncFunction("setUserPref") { (key: String, value: String) in
      try self.hostCoded {
        try self.host.setUserPref(key: key, value: value)
      }
    }

    AsyncFunction("deleteUserPref") { (key: String) in
      try self.hostCoded {
        try self.host.deleteUserPref(key: key)
      }
    }

    // ─── Day markers (what a day was like; local-only, always synced) ───

    AsyncFunction("listDayMarkersJson") { () -> String in
      try self.hostCoded {
        try self.host.listDayMarkersJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("createDayMarkerJson") { (name: String, symbol: String?, colorLabel: String?) -> String in
      try self.hostCoded {
        try self.host.createDayMarkerJson(name: name, symbol: symbol, colorLabel: colorLabel)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("updateDayMarkerJson") { (markerJson: String) -> String in
      try self.hostCoded {
        try self.host.updateDayMarkerJson(markerJson: markerJson)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("deleteDayMarker") { (id: String) in
      try self.hostCoded {
        try self.host.deleteDayMarker(id: id)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("dayLogJson") { (day: String) -> String in
      try self.hostCoded {
        try self.host.dayLogJson(day: day)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("dayLogsInRangeJson") { (from: String, to: String) -> String in
      try self.hostCoded {
        try self.host.dayLogsInRangeJson(from: from, to: to)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("setDayLogJson") { (logJson: String) -> String in
      try self.hostCoded {
        try self.host.setDayLogJson(logJson: logJson)
      }
    }.runOnQueue(writeQueue)

    // ─── Colour labels (app-wide palette; local-only, always synced) ───

    AsyncFunction("listColorLabelsJson") { () -> String in
      try self.hostCoded {
        try self.host.listColorLabelsJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("createColorLabelJson") { (name: String, hex: String) -> String in
      try self.hostCoded {
        try self.host.createColorLabelJson(name: name, hex: hex)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("updateColorLabelJson") { (labelJson: String) -> String in
      try self.hostCoded {
        try self.host.updateColorLabelJson(labelJson: labelJson)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("deleteColorLabel") { (id: String) in
      try self.hostCoded {
        try self.host.deleteColorLabel(id: id)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("groupEventsJson") { (membersJson: String) -> String in
      try self.groupCoded { try self.host.groupEventsJson(membersJson: membersJson) }
    }.runOnQueue(writeQueue)

    AsyncFunction("ungroupEventJson") { (calendarId: String, eventId: String, bookkeeping: Bool) -> String? in
      try self.hostCoded {
        try self.host.ungroupEventJson(
          calendarId: calendarId, eventId: eventId, bookkeeping: bookkeeping)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("dissolveEventGroup") { (groupId: String) in
      try self.hostCoded {
        try self.host.dissolveEventGroup(groupId: groupId)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("eventGroupsForEventsJson") { (eventsJson: String) -> String in
      try self.hostCoded {
        try self.host.eventGroupsForEventsJson(eventsJson: eventsJson)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("declineGroupSuggestionJson") { (firstJson: String, secondJson: String) in
      try self.hostCoded {
        try self.host.declineGroupSuggestionJson(firstJson: firstJson, secondJson: secondJson)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("groupSuggestionDeclinesJson") { () -> String in
      try self.hostCoded {
        try self.host.groupSuggestionDeclinesJson()
      }
    }.runOnQueue(readQueue)

    // Reminders Aperio keeps for one event and tells no provider about
    // (migration 0043).
    AsyncFunction("eventLocalRemindersJson") { () in
      try self.hostCoded {
        try self.host.eventLocalRemindersJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("setEventLocalRemindersJson") {
      (calendarId: String, eventId: String, remindersJson: String, title: String, startsAt: String) in
      try self.hostCoded {
        try self.host.setEventLocalRemindersJson(
          calendarId: calendarId,
          eventId: eventId,
          remindersJson: remindersJson,
          title: title,
          startsAt: startsAt)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("setContainerColorLabel") { (containerId: String, kind: String, colorLabelId: String?) in
      try self.hostCoded {
        try self.host.setContainerColorLabel(containerId: containerId, kind: kind, colorLabelId: colorLabelId)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("renameContainer") { (containerId: String, kind: String, name: String) in
      try self.hostCoded {
        try self.host.renameContainer(containerId: containerId, kind: kind, name: name)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("setSectionColor") { (sectionId: String, listId: String, colorLabelId: String?) in
      try self.hostCoded {
        try self.host.setSectionColor(sectionId: sectionId, listId: listId, colorLabelId: colorLabelId)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("setEventColor") { (eventId: String, calendarId: String, colorLabelId: String?) in
      try self.hostCoded {
        try self.host.setEventColor(eventId: eventId, calendarId: calendarId, colorLabelId: colorLabelId)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("searchJson") { (query: String, filtersJson: String) -> String in
      try self.hostCoded {
        try self.host.searchJson(query: query, filtersJson: filtersJson)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("searchContactsJson") { (query: String) -> String in
      try self.hostCoded {
        try self.host.searchContactsJson(query: query)
      }
    }.runOnQueue(lookupQueue)

    // ─── Contacts ───
    // JSON passthrough, routed Rust-side. Mirrors the Android module.

    AsyncFunction("contactListsJson") { () -> String in
      try self.hostCoded {
        try self.host.contactListsJson()
      }
    }.runOnQueue(readQueue)

    AsyncFunction("contactsJson") { (listId: String) -> String in
      try self.hostCoded {
        try self.host.contactsJson(listId: listId)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("createContactJson") { (listId: String, contactJson: String) -> String in
      try self.hostCoded {
        try self.host.createContactJson(listId: listId, contactJson: contactJson)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("updateContactJson") { (contactJson: String) -> String in
      try self.inBackgroundTask("aperio.updateContact") {
        try self.hostCoded {
          try self.host.updateContactJson(contactJson: contactJson)
        }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("contactLossesJson") { (contactJson: String, beforeJson: String) -> String in
      try self.hostCoded {
        try self.host.contactLossesJson(contactJson: contactJson, beforeJson: beforeJson)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("deleteContactJson") { (id: String, listId: String?) -> String? in
      try self.inBackgroundTask("aperio.deleteContact") {
        try self.hostCoded {
          try self.host.deleteContactJson(id: id, listId: listId)
        }
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("getContactPhotoJson") { (id: String, listId: String?) -> String in
      try self.hostCoded {
        try self.host.getContactPhotoJson(id: id, listId: listId)
      }
    }.runOnQueue(lookupQueue)

    AsyncFunction("setContactPhotoJson") { (id: String, listId: String?, photoJson: String) in
      try self.hostCoded {
        try self.host.setContactPhotoJson(id: id, listId: listId, photoJson: photoJson)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("deleteContactPhoto") { (id: String, listId: String?) in
      try self.hostCoded {
        try self.host.deleteContactPhoto(id: id, listId: listId)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("createContactListJson") { (name: String) -> String in
      try self.hostCoded {
        try self.host.createContactListJson(name: name)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("deleteContactList") { (id: String) in
      try self.hostCoded {
        try self.host.deleteContactList(id: id)
      }
    }.runOnQueue(sendQueue)

    // ─── Collaboration: RSVP (§7.3) + task-list members/sharing (§9.7) ────────
    // Routed Rust-side to the owning external adapter; reads degrade to empty /
    // null for local + unroutable accounts (the UI hides the affordance), writes
    // throw. An answer whose provider is out of reach waits.

    AsyncFunction("calendarCurrentUserEmail") { (calendarId: String) -> String? in
      try self.hostCoded {
        try self.host.calendarCurrentUserEmail(calendarId: calendarId)
      }
    }.runOnQueue(lookupQueue)

    AsyncFunction("ownAddressSuggestion") { (calendarId: String) -> String? in
      try self.hostCoded {
        try self.host.ownAddressSuggestion(calendarId: calendarId)
      }
    }.runOnQueue(lookupQueue)

    AsyncFunction("respondToEventJson") {
      (calendarId: String, eventId: String, status: String, seenJson: String?) -> String in
      try self.inBackgroundTask("aperio.respondToEvent") {
        try self.hostCoded {
          try self.host.respondToEventJson(
            calendarId: calendarId, eventId: eventId, status: status, seenJson: seenJson)
        }
      }
    }.runOnQueue(sendQueue)

    // Coded, so a refused read keeps its refusal (`cal_core::ReadRefusal`) and
    // the editor can say which permission the account's token lacks.
    AsyncFunction("taskListMembersJson") { (listId: String) -> String in
      try self.hostCoded { try self.host.taskListMembersJson(listId: listId) }
    }.runOnQueue(lookupQueue)

    AsyncFunction("taskCurrentUserJson") { (listId: String, opened: Bool) -> String in
      try self.hostCoded {
        try self.host.taskCurrentUserJson(listId: listId, opened: opened)
      }
    }.runOnQueue(lookupQueue)

    AsyncFunction("taskListSharesJson") { (listId: String) -> String in
      try self.hostCoded {
        try self.host.taskListSharesJson(listId: listId)
      }
    }.runOnQueue(lookupQueue)

    AsyncFunction("taskSearchUsersJson") { (listId: String, query: String) -> String in
      try self.hostCoded {
        try self.host.taskSearchUsersJson(listId: listId, query: query)
      }
    }.runOnQueue(lookupQueue)

    AsyncFunction("taskAddMember") { (listId: String, memberRef: String, right: String?) in
      try self.hostCoded {
        try self.host.taskAddMember(listId: listId, memberRef: memberRef, right: right)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("taskRemoveMember") { (listId: String, memberRef: String) in
      try self.hostCoded {
        try self.host.taskRemoveMember(listId: listId, memberRef: memberRef)
      }
    }.runOnQueue(sendQueue)

    AsyncFunction("taskSetMemberRight") { (listId: String, memberRef: String, right: String) in
      try self.hostCoded {
        try self.host.taskSetMemberRight(listId: listId, memberRef: memberRef, right: right)
      }
    }.runOnQueue(sendQueue)

    // ─── Schema-driven accounts ──────────────────────────────────────────────
    // The generic connect path: the adapter declares its form in its
    // plugin.json and the host executes the declaration, so adding an adapter
    // adds no code here either.

    // ─── Meetings (network: they talk to the provider) ───────────────────────

    AsyncFunction("attachMeetingJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.attachMeetingJson(requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    AsyncFunction("detachMeetingJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.detachMeetingJson(requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    // Network: it asks the provider about the meeting.
    AsyncFunction("inspectEventMeetingJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.inspectEventMeetingJson(requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    AsyncFunction("adoptMeetingJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.adoptMeetingJson(requestJson: requestJson)
      }
    }.runOnQueue(writeQueue)

    AsyncFunction("meetingBeforeDeletionJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.meetingBeforeDeletionJson(requestJson: requestJson)
      }
    }.runOnQueue(readQueue)

    AsyncFunction("listAdapterKindsJson") { (lang: String?) -> String in
      try self.hostCoded {
        try self.host.listAdapterKindsJson(lang: lang)
      }
    }

    AsyncFunction("accountFormSpecJson") { (adapterKind: String, lang: String?) -> String in
      try self.hostCoded {
        try self.host.accountFormSpecJson(adapterKind: adapterKind, lang: lang)
      }
    }

    // Pure (no network): builds the consent URL + PKCE verifier + state.
    AsyncFunction("beginAccountOauthJson") { (adapterKind: String, valuesJson: String) -> String in
      try self.hostCoded {
        try self.host.beginAccountOauthJson(adapterKind: adapterKind, valuesJson: valuesJson)
      }
    }

    // Network: the token exchange, then the row + keychain + registration.
    AsyncFunction("connectAccountJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.connectAccountJson(requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    // Re-sign-in for an EXISTING account. Both halves take only the account id:
    // everything else — which client, which redirect, whether there is a client
    // secret at all — the host reads off the account and its adapter's schema.
    // `hostCoded`, so `client_secret_required` reaches JS as error.code — the
    // second-device repair asks for the secret and retries on exactly that.
    AsyncFunction("beginAccountReconnectJson") { (accountId: String) -> String in
      try self.hostCoded { try self.host.beginAccountReconnectJson(accountId: accountId) }
    }

    AsyncFunction("completeAccountReconnectJson") { (accountId: String, requestJson: String) -> String in
      try self.hostCoded {
        try self.host.completeAccountReconnectJson(accountId: accountId, requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    // ─── E2E sync encryption (§19.7) ──────────────────────────────────────────

    AsyncFunction("enableSyncEncryptionJson") { (passphrase: String) -> String in
      try self.hostCoded { try self.host.enableSyncEncryptionJson(passphrase: passphrase) }
    }.runOnQueue(slowQueue)

    AsyncFunction("disableSyncEncryptionJson") { (passphrase: String) -> String in
      try self.hostCoded { try self.host.disableSyncEncryptionJson(passphrase: passphrase) }
    }.runOnQueue(slowQueue)

    AsyncFunction("changeSyncPassphraseJson") { (oldPassphrase: String, newPassphrase: String) in
      try self.hostCoded {
        try self.host.changeSyncPassphraseJson(
          oldPassphrase: oldPassphrase, newPassphrase: newPassphrase)
      }
    }.runOnQueue(slowQueue)

    AsyncFunction("adoptRemoteEncryptionJson") { (passphrase: String) in
      try self.hostCoded { try self.host.adoptRemoteEncryptionJson(passphrase: passphrase) }
    }.runOnQueue(slowQueue)

    // ─── Onboarding: preview + join an existing dataset (§19.11) ──────────────

    AsyncFunction("previewSyncTargetValuesJson") { (requestJson: String) -> String in
      try self.hostCoded {
        try self.host.previewSyncTargetValuesJson(requestJson: requestJson)
      }
    }.runOnQueue(slowQueue)

    // Joining and starting fresh, asked with the shared schema form's own
    // values and committing to an ACCOUNT ROW plus this device's pointer at it.
    // adoptLocalDatasetValuesJson initialises a FRESH dataset (the unified
    // Connect button's empty-target path), optionally enabling E2E at creation.
    AsyncFunction("acceptRemoteDatasetValuesJson") { (requestJson: String, deviceName: String?, passphrase: String?) -> String in
      try self.hostCoded {
        try self.host.acceptRemoteDatasetValuesJson(
          requestJson: requestJson, deviceName: deviceName, passphrase: passphrase)
      }
    }.runOnQueue(slowQueue)

    AsyncFunction("adoptLocalDatasetValuesJson") { (requestJson: String, deviceName: String?, passphrase: String?) -> String in
      try self.hostCoded {
        try self.host.adoptLocalDatasetValuesJson(
          requestJson: requestJson, deviceName: deviceName, passphrase: passphrase)
      }
    }.runOnQueue(slowQueue)

    AsyncFunction("resumeStaleDeviceJson") { () -> String in
      try self.hostCoded { try self.host.resumeStaleDeviceJson() }
    }.runOnQueue(slowQueue)

    // ─── SFTP host-key trust (§19.5 TOFU) ─────────────────────────────────────

    AsyncFunction("previewSftpHostKeyJson") { (argsJson: String) -> String in
      try self.hostCoded { try self.host.previewSftpHostKeyJson(argsJson: argsJson) }
    }.runOnQueue(slowQueue)

    // The same probe for an account the user is about to sync through — the
    // repair for a selectSyncAccount that refused an unconfirmed host key.
    // Returns the JSON `null` (no network) when the adapter pins no host key.
    AsyncFunction("previewSyncAccountHostKeyJson") { (accountId: String) -> String in
      try self.hostCoded { try self.host.previewSyncAccountHostKeyJson(accountId: accountId) }
    }.runOnQueue(slowQueue)

    // What is on the target an account reaches (network, writes nothing):
    // the sync screen asks before merging with a dataset already there.
    AsyncFunction("previewSyncAccountJson") { (accountId: String) -> String in
      try self.hostCoded { try self.host.previewSyncAccountJson(accountId: accountId) }
    }.runOnQueue(slowQueue)

    // Read-only, and no network: what this device already confirmed.
    AsyncFunction("syncAccountHostKeyPinJson") { (accountId: String) -> String in
      try self.hostCoded { try self.host.syncAccountHostKeyPinJson(accountId: accountId) }
    }

    AsyncFunction("trustSftpHostKey") { (hostPort: String, fingerprint: String) in
      try self.hostCoded { try self.host.trustSftpHostKey(hostPort: hostPort, fingerprint: fingerprint) }
    }

    AsyncFunction("forgetSftpHostKey") { (hostPort: String) in
      try self.hostCoded {
        try self.host.forgetSftpHostKey(hostPort: hostPort)
      }
    }

    // §19 device registry: this device's own name, and the list of everyone the
    // dataset still counts as a participant.
    AsyncFunction("syncDeviceNameJson") { () -> String in
      try self.hostCoded { try self.host.syncDeviceNameJson() }
    }

    AsyncFunction("setSyncDeviceName") { (name: String) in
      try self.hostCoded { try self.host.setSyncDeviceName(name: name) }
    }

    AsyncFunction("listSyncDevicesJson") { () -> String in
      try self.hostCoded { try self.host.listSyncDevicesJson() }
    }.runOnQueue(lookupQueue)

    AsyncFunction("forgetSyncDevice") { (deviceId: String) in
      try self.hostCoded { try self.host.forgetSyncDevice(deviceId: deviceId) }
    }.runOnQueue(slowQueue)

    // ── Widgets ──
    // The JS side derives WHAT the widget shows (it owns the per-device
    // visibility settings and the same helpers the views render from); this only
    // puts the finished document where the extension can reach it.
    AsyncFunction("writeWidgetSnapshot") { (json: String) in
      do {
        try WidgetSnapshotStore.write(json)
      } catch {
        // A build signed without the App Group has no container, and a phone
        // with no widget placed has nothing to reload. Neither is a reason to
        // fail a caller that is only keeping a convenience up to date.
        NSLog("[Aperio] the widget snapshot was not written: \(error)")
      }
    }

    // Taps queued by a widget button, which cannot perform them itself. The JS
    // side runs each through the app's ordinary completion path and then clears
    // it — see WidgetActionStore for why they arrive one file at a time.
    AsyncFunction("pendingWidgetActionsJson") { () -> String in
      WidgetActionStore.pendingJson()
    }

    AsyncFunction("clearWidgetAction") { (id: String) in
      WidgetActionStore.clear(id)
    }

    // ── Live Activities (DESIGN-live-activities.md) ──
    // `shared/liveActivityIos.ts` decides; these only carry it out
    // (LiveActivityBridge.swift). Start and schedule on the main queue, where
    // ActivityKit's requests are made in Apple's own samples.
    AsyncFunction("liveActivitySupportJson") { () async -> String in
      await LiveActivityBridge.supportJson()
    }

    AsyncFunction("liveActivityListJson") { () -> String in
      LiveActivityBridge.listJson()
    }

    AsyncFunction("liveActivityStart") { (chainKey: String, contentJson: String) throws -> String in
      try LiveActivityBridge.start(chainKey: chainKey, contentJson: contentJson)
    }.runOnQueue(.main)

    AsyncFunction("liveActivitySchedule") {
      (chainKey: String, contentJson: String, startAt: String, alertTitle: String, alertBody: String) throws -> String in
      try LiveActivityBridge.schedule(
        chainKey: chainKey,
        contentJson: contentJson,
        startAt: startAt,
        alertTitle: alertTitle,
        alertBody: alertBody
      )
    }.runOnQueue(.main)

    AsyncFunction("liveActivityUpdate") { (id: String, contentJson: String) async throws in
      try await LiveActivityBridge.update(id: id, contentJson: contentJson)
    }

    AsyncFunction("liveActivityEnd") { (id: String) async in
      await LiveActivityBridge.end(id: id)
    }

    // Only a running Aperio can end an activity: each one's end, kept for the
    // short background wake-up, which comes forward to the earliest and ends
    // the overdue ones first (BackgroundRefresh.swift).
    AsyncFunction("liveActivityEnds") { (endsJson: String) in
      BackgroundRefresh.follow(endsJson: endsJson)
    }

    // One line into the app's own rolling log — the file the Logs screen shows.
    // The background round is the one path a user cannot watch happen, so it has
    // to be able to say what it did.
    AsyncFunction("logLine") { (level: String, message: String) in
      try self.hostCoded {
        self.host.logLine(level: level, message: message)
      }
    }

    // ── The second background wake-up ──
    // See BackgroundRefresh.swift: expo-background-task only ever asks for the
    // overnight class, so this adds the short one that iOS schedules through the
    // day. Driven from JS so it follows the same preference as the sync task.
    AsyncFunction("enableBackgroundRefresh") { (minutes: Int) in
      BackgroundRefresh.enable(minutes: minutes)
    }

    AsyncFunction("disableBackgroundRefresh") {
      BackgroundRefresh.disable()
    }

    // The calendars and task lists a Siri intent may offer. Same handover as the
    // widget snapshot and for the same reason — the intent resolves "which
    // calendar?" before `perform()` runs, with no bridge and no database.
    AsyncFunction("writeVoicePickers") { (json: String) in
      do {
        try VoicePickerStore.write(json)
      } catch {
        // No container means a build signed without the App Group. The intents
        // then fall back to their built-in "Default" entry, which is exactly
        // what this list's first row says anyway.
        NSLog("[Aperio] the voice picker list was not written: \(error)")
      }
    }
  }
}
