import ExpoModulesCore
import Foundation
import UIKit

// Calls Rust (`cal_ffi`) through the UniFFI-generated Swift bindings
// (cal_ffi.swift, compiled into this module) backed by CalFfi.xcframework: the
// same core the desktop and the Android build use. Mirrors the Android
// CalFfiModule.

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
  // Every call goes to the host by its name (`hostCall`), and the host says
  // which of these it runs on (`HostLane` in cal-ffi). Expo runs EVERY
  // AsyncFunction body on ONE shared serial queue, so a seconds-long sync round
  // there makes every read wait behind it: on app open the views then sat on
  // "Loading…" until the launch sync was through. The host is Send+Sync, so
  // every queue may call into it at the same time. The Android module has the
  // same lanes.
  //
  // Reads of what the host already holds run side by side; its read pool bounds
  // how many reach the database at once. So do the changes that may go to a
  // provider and wait for its answer, up to a minute for a long series:
  // JavaScript awaits one before it sends another that builds on it, and
  // changes of one item keep their order in the core. The rest goes one after
  // another in the order JavaScript sent it.
  private let queues: [HostLane: DispatchQueue] = [
    .read: CalFfiModule.lane("read", side: .concurrent),
    .write: CalFfiModule.lane("write"),
    .send: CalFfiModule.lane("send", side: .concurrent),
    .lookup: CalFfiModule.lane("lookup"),
    .slow: CalFfiModule.lane("slow"),
    .reminders: CalFfiModule.lane("reminders", qos: .utility),
    .prompt: CalFfiModule.lane("prompt"),
    .short: CalFfiModule.lane("short"),
  ]

  // Where a call comes in, only to be handed to its queue. Without it, every one
  // would wait on Expo's queue behind what else runs there.
  private let door = CalFfiModule.lane("door")

  private static func lane(
    _ name: String, qos: DispatchQoS = .userInitiated, side: DispatchQueue.Attributes = []
  ) -> DispatchQueue {
    DispatchQueue(label: "expo.modules.calffi.\(name)", qos: qos, attributes: side)
  }

  // The full on-device engine: accounts + the statically-embedded adapter
  // registry, opened at the app-sandbox database path. Credentials route
  // through IosKeychain (Security-framework Keychain). Mirrors the Android
  // module's `host`.
  //
  // Opening is EXPENSIVE (DB open + migrations + read pool + 17 static
  // plugin registrations + tokio runtime + orchestrator build + cache
  // reconcile). `OnCreate` below kicks it on the slow queue while the JS bundle
  // is still loading, so the first call pays at most the REMAINDER of it. A
  // `lazy var` is not thread-safe, hence the explicit lock-guarded once-init.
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

  /// The background time JavaScript asked for (`holdBackgroundTime`).
  private let heldTime = HeldBackgroundTime()

  /// Ask the host for `name` on the queue it belongs to. The answer is JSON
  /// either way, what went wrong in it as well.
  ///
  /// A change that may go to a provider runs as an iOS background task (decision
  /// 229): a new series writes its deleted and changed occurrences one by one
  /// (Exchange, Google, Microsoft 365), and a write the system suspends halfway
  /// leaves a series that may stand. iOS grants about half a minute after the app
  /// leaves the foreground, and does not promise it: a long write can outlast it.
  private func ask(_ name: String, _ argumentsJson: String, _ promise: Promise) {
    let lane = hostLane(name: name)
    queues[lane]!.async {
      let time = lane == .send ? BackgroundTime("aperio.\(name)") : nil
      defer { time?.end() }
      promise.resolve(self.host.call(name: name, argumentsJson: argumentsJson))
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
    // queue keeps the others free; the lock in the accessor makes a racing
    // first call simply wait for the remainder.
    OnCreate {
      self.queues[.slow]!.async {
        // Native lines (the background wake-up's) go to the Host's log from
        // here on, including those written while it was still opening.
        let host = self.host
        NativeLog.install { level, message in
          host.logLine(level: level, message: message)
        }
      }
    }

    // ─── The core's rules, by name (`cal_core::rule_call`) ───
    // `Function`, not `AsyncFunction`: a view asks while it is drawn, and a
    // sort cannot wait. `shared/core.ts` is the one caller.
    Function("coreRule") { (name: String, argumentsJson: String) -> String in
      try coreRule(name: name, argumentsJson: argumentsJson)
    }

    Function("compareNames") { (a: String, b: String, languageTag: String) -> Int32 in
      compareNames(a: a, b: b, languageTag: languageTag)
    }

    Function("compareTitles") { (a: String, b: String, languageTag: String) -> Int32 in
      compareTitles(a: a, b: b, languageTag: languageTag)
    }

    // ─── The host, by name (`aperio_host::calls`) ───
    // `shared/hostCall.ts` is the one caller.
    AsyncFunction("hostCall") { (name: String, argumentsJson: String, promise: Promise) in
      self.ask(name, argumentsJson, promise)
    }.runOnQueue(door)

    // Where the host writes the files of an invitation for the mail composer.
    Function("cacheDirectory") { () -> String in
      FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].path
    }

    // Android's record of having asked (decision 172). iOS says "never asked"
    // itself (authorizationStatus), so there is nothing to note.
    Function("noteDeviceCalendarAsked") { () -> Void in
    }

    // iOS only: have the app go on for a while after it was left, until
    // `releaseBackgroundTime` or for as long as iOS grants. A plain `Function`:
    // it has to be held before the app is suspended.
    Function("holdBackgroundTime") { () -> Int in
      self.heldTime.hold()
    }

    Function("releaseBackgroundTime") { (id: Int) in
      self.heldTime.release(id)
    }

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

    // No-op on iOS: UNNotificationSound only plays sounds bundled into the app
    // at build time, so a runtime-imported custom sound can't drive a
    // notification here — the scheduler keeps the default sound. (Android creates
    // a per-sound channel; this stub keeps the JS surface uniform.)
    AsyncFunction("ensureCustomSoundChannel") { (_: String, _: String, _: String) in
    }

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
  }
}
