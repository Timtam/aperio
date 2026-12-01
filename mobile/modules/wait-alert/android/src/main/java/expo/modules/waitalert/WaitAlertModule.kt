package expo.modules.waitalert

import android.app.Activity
import android.app.Dialog
import androidx.appcompat.app.AlertDialog
import expo.modules.kotlin.Promise
import expo.modules.kotlin.functions.Queues
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

// The Android twin of the iOS WaitAlertModule: a "please wait" alert the
// system draws (Toni, 2026-12-01), without buttons, which neither the back
// button nor a tap outside closes; only the caller does, once the call it
// waits for is done. Built as React Native's own alerts are (AlertFragment):
// AppCompat's dialog where the activity has an AppCompat theme, the
// platform's otherwise. src/components/StepWriteWaitHost.tsx decides when it
// opens and closes.
class WaitAlertModule : Module() {
  private var dialog: Dialog? = null

  override fun definition() = ModuleDefinition {
    Name("WaitAlert")

    // Settles once the alert is on screen (or at once, with no activity to
    // show it in).
    AsyncFunction("show") { title: String, message: String, promise: Promise ->
      closeCurrent()
      val activity = appContext.currentActivity
      if (activity == null || activity.isFinishing || activity.isDestroyed) {
        promise.resolve()
        return@AsyncFunction
      }
      try {
        val next = build(activity, title, message)
        next.setCanceledOnTouchOutside(false)
        next.setOnShowListener { promise.resolve() }
        dialog = next
        next.show()
      } catch (error: Exception) {
        dialog = null
        promise.resolve()
      }
    }.runOnQueue(Queues.MAIN)

    // Settles once the alert is gone.
    AsyncFunction("hide") { promise: Promise ->
      val current = dialog
      dialog = null
      if (current == null || !current.isShowing) {
        promise.resolve()
        return@AsyncFunction
      }
      current.setOnDismissListener { promise.resolve() }
      try {
        current.dismiss()
      } catch (error: Exception) {
        promise.resolve()
      }
    }.runOnQueue(Queues.MAIN)
  }

  private fun build(activity: Activity, title: String, message: String): Dialog =
    if (isAppCompatTheme(activity)) {
      AlertDialog.Builder(activity)
        .setTitle(title)
        .setMessage(message)
        .setCancelable(false)
        .create()
    } else {
      android.app.AlertDialog.Builder(activity)
        .setTitle(title)
        .setMessage(message)
        .setCancelable(false)
        .create()
    }

  /** Whether the activity has an AppCompat theme, which AppCompat's dialog
   *  needs (the check React Native's AlertFragment makes). */
  private fun isAppCompatTheme(activity: Activity): Boolean {
    val attributes = activity.obtainStyledAttributes(androidx.appcompat.R.styleable.AppCompatTheme)
    val isAppCompat = attributes.hasValue(androidx.appcompat.R.styleable.AppCompatTheme_windowActionBar)
    attributes.recycle()
    return isAppCompat
  }

  private fun closeCurrent() {
    val current = dialog ?: return
    dialog = null
    try {
      if (current.isShowing) current.dismiss()
    } catch (error: Exception) {
      // Its activity is gone, and the dialog with it.
    }
  }
}
