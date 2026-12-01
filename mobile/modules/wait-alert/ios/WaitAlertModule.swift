import ExpoModulesCore
import UIKit

// A "please wait" alert the system draws (Toni, 2026-12-01: the phone asks
// and waits in the system's own pop-ups, with VoiceOver's alert sound). It
// has no button, and only the caller closes it: the call it waits for
// cannot be left halfway. It shows in a window of its own above every other,
// as React Native's own alerts do (RCTAlertController), so it appears above
// a screen shown as a sheet too. src/components/StepWriteWaitHost.tsx
// decides when it opens and closes.
public class WaitAlertModule: Module {
  private var window: UIWindow?
  private var alert: UIAlertController?
  /// The window that was key before ours, to hand the keyboard focus back.
  private weak var previousKey: UIWindow?
  /// Between `present` and its completion: a close asked for meanwhile
  /// waits for it, since UIKit drops a dismissal during a presentation.
  private var presenting = false
  private var afterPresent: [() -> Void] = []

  public func definition() -> ModuleDefinition {
    Name("WaitAlert")

    // Settles once the alert is on screen (or at once, with no scene to
    // show it in).
    AsyncFunction("show") { (title: String, message: String, promise: Promise) in
      self.close {
        guard let scene = WaitAlertModule.scene() else {
          promise.resolve()
          return
        }
        self.previousKey = scene.windows.first { $0.isKeyWindow }
        let window = UIWindow(windowScene: scene)
        // The light or dark theme Aperio pins (Appearance.setColorScheme)
        // is set on the windows there were then; a new one follows the
        // system unless it copies it, as RCTAlertController does.
        window.overrideUserInterfaceStyle =
          (self.previousKey ?? scene.windows.first)?.overrideUserInterfaceStyle ?? .unspecified
        window.windowLevel = .alert
        let root = UIViewController()
        window.rootViewController = root
        window.makeKeyAndVisible()
        let alert = UIAlertController(title: title, message: message, preferredStyle: .alert)
        self.window = window
        self.alert = alert
        self.presenting = true
        root.present(alert, animated: true) {
          self.presenting = false
          promise.resolve()
          let waiting = self.afterPresent
          self.afterPresent = []
          waiting.forEach { $0() }
        }
      }
    }.runOnQueue(.main)

    // Settles once the alert is gone.
    AsyncFunction("hide") { (promise: Promise) in
      self.close {
        promise.resolve()
      }
    }.runOnQueue(.main)
  }

  /// Dismiss the alert and take its window away, then `done`. A dismissal
  /// the system never completes ends after a second all the same, so the
  /// window cannot stay above the app.
  private func close(then done: @escaping () -> Void) {
    if presenting {
      afterPresent.append { self.close(then: done) }
      return
    }
    guard let window = window else {
      done()
      return
    }
    let alert = self.alert
    let previousKey = self.previousKey
    self.window = nil
    self.alert = nil
    self.previousKey = nil
    let finished = Flag()
    let finish = {
      if finished.isSet { return }
      finished.isSet = true
      window.isHidden = true
      window.rootViewController = nil
      if let previousKey = previousKey, previousKey.windowScene != nil {
        previousKey.makeKey()
      }
      done()
    }
    if let alert = alert, alert.presentingViewController != nil {
      alert.dismiss(animated: true, completion: finish)
      DispatchQueue.main.asyncAfter(deadline: .now() + 1.0, execute: finish)
    } else {
      finish()
    }
  }

  /// Whether a close has finished: a box, as the dismissal's completion and
  /// its fallback both look at it.
  private final class Flag {
    var isSet = false
  }

  /// The scene to show in: the one in front.
  private static func scene() -> UIWindowScene? {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    return scenes.first { $0.activationState == .foregroundActive }
      ?? scenes.first { $0.activationState == .foregroundInactive }
      ?? scenes.first
  }
}
