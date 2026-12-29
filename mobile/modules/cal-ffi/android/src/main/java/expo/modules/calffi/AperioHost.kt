package expo.modules.calffi

import android.content.Context
import java.io.File
import uniffi.cal_ffi.Host
import uniffi.cal_ffi.HostLane
import uniffi.cal_ffi.hostLane

/**
 * The one engine of this process, `<filesDir>/aperio.sqlite` behind it.
 *
 * The module opens it with the app; [PendingWorker] may need it in a process
 * Android started for that job alone, where there is no module and no
 * JavaScript. Whoever comes first opens it. Two of them would keep two sets of
 * accounts, tokens and refreshes over one database.
 */
internal object AperioHost {
  private var opened: Host? = null

  @Synchronized
  fun get(context: Context): Host =
    opened ?: touching { open(context.applicationContext).also { opened = it } }

  /** The queue the call `name` belongs on. Opens nothing. */
  fun laneOf(name: String): HostLane = touching { hostLane(name) }

  // Every failure is routed through NativeBridgeDiagnosis, because these are
  // the first things in the process to touch the UniFFI bindings — and the
  // first touch is the only one that carries a usable error. If `UniffiLib`'s
  // static initialiser throws here, the JVM reports it once and then answers
  // every later attempt with a bare `NoClassDefFoundError` that names nothing.
  // A failed open is tried again by the next caller, so without this the second
  // call is already the uninformative one.
  private inline fun <T> touching(bindings: () -> T): T =
    try {
      bindings()
    } catch (error: Throwable) {
      // Only a bindings failure is recorded. A first attempt that fails for an
      // unrelated reason — a corrupt database, a missing Android context — must
      // travel on untouched, or its text would be pinned as THE diagnosis and
      // the retry's real cause would never be seen.
      if (!NativeBridgeDiagnosis.isBridgeFailure(error)) throw error
      throw IllegalStateException(NativeBridgeDiagnosis.record(error), error)
    }

  private fun open(context: Context): Host {
    val host = Host.open(
      File(context.filesDir, "aperio.sqlite").absolutePath,
      AndroidKeychain(context),
    )
    // Install the device calendar bridge (CalendarProvider). Android has no
    // system Reminders app, so it's calendar-only (supportsReminders=false). The
    // Host registers any persisted device-calendar account against it. Mirrors
    // the iOS module's IosDeviceEventStore injection.
    host.setDeviceEventStore(AndroidDeviceCalendar(context))
    // From here on it sends what waits by itself, and reads and syncs once JavaScript
    // says the app is in front.
    host.runByItself()
    return host
  }
}
