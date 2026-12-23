import UIKit

/// Time iOS grants an app that was just left: about half a minute, and it does
/// not promise it. The span ends with `end`, or when the grant runs out; both
/// may come from different threads, so it is ended once, under a lock.
final class BackgroundTime: @unchecked Sendable {
  private let lock = NSLock()
  private var task = UIBackgroundTaskIdentifier.invalid

  init(_ name: String) {
    lock.lock()
    task = UIApplication.shared.beginBackgroundTask(withName: name) { self.end() }
    lock.unlock()
  }

  func end() {
    lock.lock()
    defer { lock.unlock() }
    if task != .invalid {
      UIApplication.shared.endBackgroundTask(task)
      task = .invalid
    }
  }
}

/// The spans JavaScript holds, each by the number it was given.
final class HeldBackgroundTime: @unchecked Sendable {
  private let lock = NSLock()
  private var spans: [Int: BackgroundTime] = [:]
  private var last = 0

  func hold() -> Int {
    lock.lock()
    defer { lock.unlock() }
    last += 1
    spans[last] = BackgroundTime("aperio.leave")
    return last
  }

  func release(_ id: Int) {
    lock.lock()
    let span = spans.removeValue(forKey: id)
    lock.unlock()
    span?.end()
  }
}
