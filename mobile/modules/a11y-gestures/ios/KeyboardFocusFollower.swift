import UIKit

// VoiceOver with the software keyboard up. VoiceOver drops every view that
// lies wholly behind the keyboard from its swipe order and sorts the app's
// elements and the keys together by their place on screen (decompiled UIKit
// accessibility of iOS 18.2 and 26.1, research wf_4b33d7c5-1ce). So in a
// form, the swipe after the last field above the keyboard landed on a key,
// and the fields below it (the task's effort and priority, say) could only
// be reached by scrolling by hand (Toni, builds 72-78). Apple's own forms
// escape it as tables, which list their rows themselves.
//
// Of the four fixes diagnostic build 78 carried, only this one got VoiceOver
// through the whole task form, segmented controls included (Toni,
// 2026-12-01): when VoiceOver focus lands in a scrolling view while the
// keyboard is up, the view scrolls so the focused element sits a little
// below the middle of the part above the keyboard. The next element is then
// on screen, and the swipe reaches it. It runs only while VoiceOver does.
enum KeyboardFocusFollower {
  private static var started = false
  private static var observers: [NSObjectProtocol] = []
  /// The keyboard's end frame in screen coordinates; nil while it is hidden.
  private static var keyboardFrame: CGRect?

  /// Once, on the main queue: follows VoiceOver being turned on and off.
  static func start() {
    guard !started else { return }
    started = true
    NotificationCenter.default.addObserver(
      forName: UIAccessibility.voiceOverStatusDidChangeNotification, object: nil, queue: .main
    ) { _ in
      KeyboardFocusFollower.update()
    }
    update()
  }

  private static func update() {
    if UIAccessibility.isVoiceOverRunning { observe() } else { stopObserving() }
  }

  private static func stopObserving() {
    observers.forEach { NotificationCenter.default.removeObserver($0) }
    observers = []
    keyboardFrame = nil
  }

  private static func observe() {
    guard observers.isEmpty else { return }
    let center = NotificationCenter.default
    observers.append(
      center.addObserver(
        forName: UIResponder.keyboardWillChangeFrameNotification, object: nil, queue: .main
      ) { note in
        guard let frame = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue
        else { return }
        // A keyboard that slides away ends below the screen with its full
        // height: on screen only while its top is above the screen's bottom.
        let screenBottom = (note.object as? UIScreen)?.bounds.maxY ?? .greatestFiniteMagnitude
        KeyboardFocusFollower.keyboardFrame =
          frame.height > 0 && frame.minY < screenBottom - 1 ? frame : nil
      })
    for name in [UIResponder.keyboardWillHideNotification, UIResponder.keyboardDidHideNotification] {
      observers.append(
        center.addObserver(forName: name, object: nil, queue: .main) { _ in
          KeyboardFocusFollower.keyboardFrame = nil
        })
    }
    // The keyboard came up, or changed its height, under the element that
    // already has the focus (the text field it opened for).
    for name in [UIResponder.keyboardDidShowNotification, UIResponder.keyboardDidChangeFrameNotification] {
      observers.append(
        center.addObserver(forName: name, object: nil, queue: .main) { _ in
          guard KeyboardFocusFollower.keyboardFrame != nil else { return }
          KeyboardFocusFollower.follow(UIAccessibility.focusedElement(using: .notificationVoiceOver))
        })
    }
    observers.append(
      center.addObserver(
        forName: UIAccessibility.elementFocusedNotification, object: nil, queue: .main
      ) { note in
        KeyboardFocusFollower.follow(note.userInfo?[UIAccessibility.focusedElementUserInfoKey])
      })
  }

  /// Scroll the focused element's scrolling view so the element ends a
  /// little below the middle of the part above the keyboard.
  private static func follow(_ element: Any?) {
    guard let keyboard = keyboardFrame, let view = viewOf(element),
      let scroll = enclosingScroll(view), let window = scroll.window, window.isKeyWindow
    else { return }
    let rect = scroll.convert(view.bounds, from: view)
    // The keyboard's frame is in screen coordinates; an app window covers the
    // screen, so they are the window's too (a page sheet is a view in it).
    let keyboardInScroll = scroll.convert(keyboard, from: nil as UIView?)
    let visibleTop = scroll.bounds.minY
    let visibleBottom = min(scroll.bounds.maxY, keyboardInScroll.minY)
    let room = visibleBottom - visibleTop
    guard room > 60, rect.maxY > visibleTop + 0.5 * room else { return }
    let lowest = -scroll.adjustedContentInset.top
    let highest = max(
      lowest, scroll.contentSize.height - scroll.bounds.height + scroll.adjustedContentInset.bottom)
    let target = min(max(rect.maxY - 0.45 * room, lowest), highest)
    guard target > scroll.contentOffset.y + 1 else { return }
    scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: target), animated: false)
  }

  /// The view behind an accessibility element: the element itself, or the
  /// first view up its container chain (a text paragraph's element, a SwiftUI
  /// node such as a segment).
  private static func viewOf(_ element: Any?) -> UIView? {
    var current: Any? = element
    var hops = 0
    while let object = current, hops < 12 {
      if let view = object as? UIView { return view }
      guard let node = object as? NSObject,
        node.responds(to: NSSelectorFromString("accessibilityContainer"))
      else { return nil }
      current = node.value(forKey: "accessibilityContainer")
      hops += 1
    }
    return nil
  }

  /// The scrolling view to move: the first one above the element that
  /// scrolls up and down. A multiline input (a UITextView, itself a scroll
  /// view) and a row that scrolls sideways are passed over.
  private static func enclosingScroll(_ view: UIView) -> UIScrollView? {
    var current = view.superview
    while let candidate = current {
      if let scroll = candidate as? UIScrollView, !(scroll is UITextView), scroll.window === view.window {
        let inset = scroll.adjustedContentInset
        if scroll.contentSize.height + inset.top + inset.bottom > scroll.bounds.height + 1 {
          return scroll
        }
      }
      current = candidate.superview
    }
    return nil
  }
}
