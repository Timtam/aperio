package expo.modules.calffi

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import android.util.Log
import androidx.core.content.FileProvider
// An extension function on GlanceAppWidget — see AperioWidget.kt.
import androidx.glance.appwidget.updateAll
import expo.modules.kotlin.Promise
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import java.io.File
import org.json.JSONObject
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import expo.modules.kotlin.exception.CodedException
import uniffi.cal_ffi.BridgeException
import uniffi.cal_ffi.Host
import uniffi.cal_ffi.HostLane
import uniffi.cal_ffi.compareNames as uniffiCompareNames
import uniffi.cal_ffi.compareTitles as uniffiCompareTitles
import uniffi.cal_ffi.coreRule as uniffiCoreRule

/** One byte past the most an import reads (`host_core::file_import::
 *  MAX_IMPORT_BYTES`, 25 MiB): enough for the read to call a file too large. */
private const val INCOMING_CAP: Long = 25L * 1024 * 1024 + 1

/** Where the launch intents last taken are remembered, across processes: a
 *  calendar file's and an appointment link's, each by task and URI. */
private const val INCOMING_PREFS = "aperio_incoming_file"
private const val TAKEN_LAUNCH = "taken_launch"
private const val TAKEN_LAUNCH_LINK = "taken_launch_link"

/** The scheme of the links Aperio builds itself (app.json `scheme`). */
private const val APP_SCHEME = "aperio"

class CalFfiModule : Module() {
  /** A place calls of the host run on, on `threads` of its own. */
  private class Lane(name: String, threads: Int = 1) {
    private val dispatcher =
      Executors.newFixedThreadPool(threads) { r -> Thread(r, "calffi.$name") }
        .asCoroutineDispatcher()
    val scope = CoroutineScope(dispatcher + SupervisorJob() + CoroutineName("calffi.$name"))

    /** Expo cancels only its own queues on teardown: without this every
     *  re-creation of the React host (a dev reload) would leak the threads. */
    fun close() {
      scope.cancel()
      dispatcher.close()
    }
  }

  // Every call goes to the host by its name (`hostCall`), and the host says
  // which of these it runs on (`HostLane` in cal-ffi). Expo runs EVERY
  // AsyncFunction body on ONE thread, so a seconds-long sync round there makes
  // every read wait behind it: on app open the views then sat on "Loading…"
  // until the launch sync was through. The host is Send+Sync, so every lane may
  // call into it at the same time. The iOS module has the same ones.
  //
  // Reads of what the host already holds run side by side, as many as its read
  // pool has connections. So do the changes that may go to a provider and wait
  // for its answer, up to a minute for a long series: JavaScript awaits one
  // before it sends another that builds on it, and changes of one item keep
  // their order in the core. The rest goes one after another in the order
  // JavaScript sent it.
  private val slow = Lane("slow")

  // Where a call comes in, only to be handed to its lane. Without it, every one
  // would wait on Expo's thread behind what else runs there: a shared file that
  // is copied, say, which its app may have to download first.
  private val door = Lane("door")
  private val lanes: Map<HostLane, Lane> = mapOf(
    HostLane.READ to Lane("read", threads = 4),
    HostLane.WRITE to Lane("write"),
    HostLane.SEND to Lane("send", threads = 8),
    HostLane.LOOKUP to Lane("lookup"),
    HostLane.SLOW to slow,
    HostLane.REMINDERS to Lane("reminders"),
    HostLane.PROMPT to Lane("prompt"),
    HostLane.SHORT to Lane("short"),
  )

  /**
   * Ask the host for [name] on the lane it belongs to. The answer is JSON either
   * way, what went wrong in it as well; it rejects only where there is no host.
   */
  private fun ask(name: String, argumentsJson: String, promise: Promise) {
    val lane = runCatching { AperioHost.laneOf(name) }
      .getOrElse { return promise.reject(noHost(it)) }
    lanes.getValue(lane).scope.launch {
      try {
        promise.resolve(host.call(name, argumentsJson))
      } catch (error: Throwable) {
        promise.reject(noHost(error))
      }
    }
  }

  /** Why there is no host, for a screen to say. UniFFI makes the message of an
   *  error out of its fields' names as well. */
  private fun noHost(error: Throwable): CodedException =
    CodedException("internal", (error as? BridgeException.Open)?.detail ?: error.message, error)

  // The full on-device engine: tasks + lists + sections + accounts + the
  // statically-embedded adapter registry + cross-device sync, all over one
  // `<filesDir>/aperio.sqlite` (the same schema the desktop migrates). Tasks
  // used to be served by a separate `LocalStore`; they now fold into the Host
  // so every local mutation appends to the sync log and round-trips between
  // devices. Credentials route through AndroidKeychain (Keystore-backed
  // EncryptedSharedPreferences). The process has one (`AperioHost`), which the
  // job that sends without the app shares. `by lazy` is SYNCHRONIZED, so the
  // concurrent background threads `AsyncFunction` dispatches on take it safely;
  // the Rust engine serialises its own SQLite access behind a mutex.
  private val host: Host by lazy {
    val context = appContext.reactContext?.applicationContext
      ?: throw IllegalStateException(
        "CalFfi: no Android application context to resolve the data directory",
      )
    val opened = AperioHost.get(context)
    // Wire the external-cache observer to JS: a finished background refresh /
    // warm pass calls back here, and we forward it as an Expo event the RN layer
    // subscribes to (live-update the open view + a polite announcement).
    opened.setCacheObserver(JsCacheObserver())
    // Wire the contact-sync observer to JS: a finished pass forwards its payload
    // as an Expo event the RN layer subscribes to (update the "last synced"
    // footer + re-read the contact views).
    opened.setContactSyncObserver(JsContactSyncObserver())
    opened
  }

  /// Tell JavaScript. The host outlives the React context it was opened from, and
  /// `sendEvent` throws once that is gone. Thrown on into the core, which calls
  /// this, it would end the process.
  private fun tell(event: String, values: Map<String, Any>) {
    runCatching { sendEvent(event, values) }.onFailure {
      Log.w("CalFfi", "$event reached nobody", it)
    }
  }

  /// Adapts the UniFFI `CacheObserverBridge` callback to Expo events. Fired on a
  /// background (tokio) thread; `sendEvent` marshals to JS.
  private inner class JsCacheObserver : uniffi.cal_ffi.CacheObserverBridge {
    override fun cacheUpdated(payloadJson: String) {
      tell("onCacheUpdated", mapOf("payload" to payloadJson))
    }

    override fun refreshStatus(statusJson: String) {
      tell("onCacheRefreshStatus", mapOf("status" to statusJson))
    }

    override fun pendingChanged() {
      tell("onPendingChanges", emptyMap())
    }
  }

  /// Adapts the UniFFI `ContactSyncObserverBridge` callback to an Expo event.
  /// Fired on a background thread when a contact-sync pass finishes; `sendEvent`
  /// marshals to JS. Mirrors `JsCacheObserver`.
  private inner class JsContactSyncObserver : uniffi.cal_ffi.ContactSyncObserverBridge {
    override fun contactsSynced(payloadJson: String) {
      tell("onContactsSynced", mapOf("payload" to payloadJson))
    }
  }

  override fun definition() = ModuleDefinition {
    Name("CalFfi")

    // External-cache push events (the mobile analogue of the desktop's Tauri
    // cache-updated / cache-refresh-status events). onCacheUpdated carries
    // { payload: "<CacheUpdatedPayload JSON>" }; onCacheRefreshStatus carries
    // { status: "<CacheRefreshStatus JSON>" }. onPendingChanges carries nothing:
    // the list of the pending changes is read again.
    Events("onCacheUpdated", "onCacheRefreshStatus", "onContactsSynced", "onPendingChanges")

    // Eager engine open: the expensive Host construction (DB open +
    // migrations + plugin registrations + tokio runtime + orchestrator
    // build) used to hide inside the FIRST bridge call via `by lazy` —
    // every later call waited behind it. Kick it on the slow lane while the
    // JS bundle is still loading; `by lazy` is synchronized, so a racing first
    // call simply waits for the remainder. Mirrors the iOS module's OnCreate.
    OnCreate {
      slow.scope.launch {
        runCatching { host }.onFailure {
          // Do not widen this into a rethrow: the retry on the first real call
          // is the point of the eager open. The reason is not lost by swallowing
          // it here — NativeBridgeDiagnosis has already recorded and logged it,
          // and the retry will surface that same recorded text to the caller
          // rather than the `NoClassDefFoundError` the JVM would otherwise give.
          Log.w("CalFfi", "eager host open failed; first call will retry", it)
        }
      }
    }

    OnDestroy {
      door.close()
      lanes.values.forEach { it.close() }
    }

    // ─── The core's rules, by name (`cal_core::rule_call`) ───
    // `Function`, not `AsyncFunction`: a view asks while it is drawn, and a
    // sort cannot wait. `shared/core.ts` is the one caller.
    Function("coreRule") { name: String, argumentsJson: String ->
      uniffiCoreRule(name, argumentsJson)
    }

    Function("compareNames") { a: String, b: String, languageTag: String ->
      uniffiCompareNames(a, b, languageTag)
    }

    Function("compareTitles") { a: String, b: String, languageTag: String ->
      uniffiCompareTitles(a, b, languageTag)
    }

    // ─── The host, by name (`aperio_host::calls`) ───
    // `shared/hostCall.ts` is the one caller.
    AsyncFunction("hostCall") { name: String, argumentsJson: String, promise: Promise ->
      ask(name, argumentsJson, promise)
    }.runOnQueue(door.scope)

    // Where the host writes the files of an invitation for the mail composer.
    Function("cacheDirectory") {
      val context = appContext.reactContext?.applicationContext
        ?: throw CodedException("internal", "no app context for the cache folder", null)
      context.cacheDir.absolutePath
    }

    // Aperio asked for the calendar permission on this device (decision 172).
    // The record lives outside Auto Backup, so a new phone is asked again.
    Function("noteDeviceCalendarAsked") {
      appContext.reactContext?.applicationContext?.let { AndroidDeviceCalendar.noteAsked(it) }
      Unit
    }

    // The app's own version name and code, for the feedback form's system
    // line. The build number is assigned by EAS at build time, so app.json
    // does not know it; the installed package does.
    Function("appVersion") {
      val context = appContext.reactContext?.applicationContext
        ?: return@Function mapOf("version" to "", "build" to "")
      val pm = context.packageManager
      val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        pm.getPackageInfo(context.packageName, PackageManager.PackageInfoFlags.of(0))
      } else {
        @Suppress("DEPRECATION")
        pm.getPackageInfo(context.packageName, 0)
      }
      val build = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        info.longVersionCode.toString()
      } else {
        @Suppress("DEPRECATION")
        info.versionCode.toString()
      }
      mapOf("version" to (info.versionName ?: ""), "build" to build)
    }

    // Android only: a job of its own sends what waits once there is a network.
    AsyncFunction("planPendingSend") { anew: Boolean ->
      appContext.reactContext?.applicationContext?.let {
        PendingWorker.plan(it, host.nextPendingIn(), anew)
      }
      Unit
    }.runOnQueue(lanes.getValue(HostLane.READ).scope)

    // ─── Files and links that open the app ───
    OnNewIntent { intent ->
      incomingIntent = intent
    }

    AsyncFunction("takeIncomingFileJson") {
      takeIncomingFile()
    }

    // The appointment link that started the activity. A tap while Aperio runs
    // is a new intent, which reaches JavaScript as a link event instead.
    AsyncFunction("takeLaunchLink") {
      takeLaunchLink()
    }

    // ─── Notifications: the ongoing one of an appointment, and own sounds ───
    // The notifier takes the plan over (LiveActivityNotifier.kt). `rangJson`:
    // the past reminders Expo still held, and rang, so they count as rung.
    AsyncFunction("liveActivityHandOver") { planJson: String, rangJson: String ->
      val context = appContext.reactContext?.applicationContext
        ?: throw CodedException("unavailable", "no context to hand the plan to", null)
      LiveActivityNotifier.handOver(context, planJson, rangJson)
    }

    AsyncFunction("liveActivityClear") {
      appContext.reactContext?.applicationContext?.let { LiveActivityNotifier.clear(it) }
    }

    AsyncFunction("liveActivityPromotionJson") {
      appContext.reactContext?.applicationContext?.let { LiveActivityNotifier.promotionJson(it) }
        ?: "{\"supported\":false,\"allowed\":false}"
    }

    AsyncFunction("openLiveActivityPromotionSettings") {
      appContext.reactContext?.applicationContext?.let { LiveActivityNotifier.openPromotionSettings(it) }
    }

    // Create (once) a NotificationChannel whose sound is a user-imported custom
    // audio file. expo-notifications resolves only build-time res/raw sounds, so
    // a runtime file needs its own channel pointing at a FileProvider content://
    // URI the system-UI process can read. The channel id is stable per sound (the
    // sha), so this is create-once — Android makes the channel sound immutable
    // after creation. NOT a Rust/UniFFI call: pure Android. Any failure throws →
    // the JS scheduler catches it and falls back to the default sound. iOS can't
    // do this (UNNotificationSound is build-time-bundled), so it's Android-only;
    // the iOS module provides a harmless no-op.
    AsyncFunction("ensureCustomSoundChannel") {
        channelId: String, soundPath: String, channelName: String ->
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return@AsyncFunction
      val context = appContext.reactContext?.applicationContext
        ?: throw IllegalStateException("CalFfi: no Android context for the sound channel")
      val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
      val uri = FileProvider.getUriForFile(
        context,
        "${context.packageName}.remindersounds",
        File(soundPath),
      )
      // The system-UI process plays the channel sound — grant it read access to
      // our not-exported provider's URI. Re-issued on EVERY call (the scheduler
      // invokes this on each reschedule): the grant is transient + not guaranteed
      // to survive a reboot, so re-granting before the create-once guard keeps a
      // persisted channel's sound readable after a restart. Cheap + idempotent.
      context.grantUriPermission(
        "com.android.systemui",
        uri,
        Intent.FLAG_GRANT_READ_URI_PERMISSION,
      )
      // The channel's sound can't change after creation; the per-sound id means
      // we only need to create the channel once.
      if (nm.getNotificationChannel(channelId) != null) return@AsyncFunction
      val attrs = AudioAttributes.Builder()
        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
        .setUsage(AudioAttributes.USAGE_NOTIFICATION)
        .build()
      val channel =
        NotificationChannel(channelId, channelName, NotificationManager.IMPORTANCE_HIGH)
      channel.setSound(uri, attrs)
      nm.createNotificationChannel(channel)
    }

    // ─── Widgets ───
    AsyncFunction("writeWidgetSnapshot") { json: String ->
      val context = appContext.reactContext?.applicationContext
      if (context != null) {
        WidgetStore.writeSnapshot(context, json)
        // Redraw every placed instance. Without this the launcher would keep
        // showing the previous timeline until the system next asked on its own.
        slow.scope.launch {
          try {
            AperioWidget().updateAll(context)
          } catch (_: Throwable) {
            // No widget placed, or the launcher declined — neither is a reason
            // to fail a caller that is only keeping a convenience current.
          }
        }
      }
    }

    AsyncFunction("pendingWidgetActionsJson") { ->
      appContext.reactContext?.applicationContext?.let { WidgetStore.pendingJson(it) } ?: "[]"
    }

    AsyncFunction("clearWidgetAction") { id: String ->
      appContext.reactContext?.applicationContext?.let { WidgetStore.clearAction(it, id) }
    }
  }

  /** The intent a share or an "open with" brought while the app ran. */
  @Volatile private var incomingIntent: Intent? = null

  /** The intents already read in this process, by identity (`Intent` has no
   *  equals of its own), so the activity's launch intent is taken once, not on
   *  every return to the foreground. */
  private val takenIntents: MutableSet<Intent> =
    java.util.Collections.synchronizedSet(
      java.util.Collections.newSetFromMap(java.util.WeakHashMap<Intent, Boolean>()),
    )

  /**
   * The calendar file a share or an "open with" brought (DESIGN-file-import.md,
   * I5), copied into the cache, as JSON `{path, name}` — or `null` when there
   * is none, or it was taken already. A file that cannot be read or copied is
   * an `internal` error carrying the file's name, so the person hears that it
   * could not be opened rather than nothing.
   *
   * Android hands a `content://` URI, a stream without a path (a share puts it
   * in `EXTRA_STREAM`, an "open with" in the intent's data), and the plugin
   * reads a path with `std::fs`. So the bytes are copied first, at most one
   * past the import's limit (`host_core::file_import::MAX_IMPORT_BYTES`): the
   * read then refuses a larger file as too large without the whole of it on
   * disk. A VIEW intent of another scheme (the OAuth callback) is not a file.
   *
   * The activity's own intent is the file that started the app. It stays the
   * activity's intent when Android recreates the activity after the process
   * was ended — from Recents (`FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY`), or when
   * the task is brought back — so a launch intent once taken is remembered by
   * its task and URI across processes; a new share that starts the app makes
   * a new task.
   */
  private fun takeIncomingFile(): String? {
    val fresh = incomingIntent
    incomingIntent = null
    val activity = appContext.currentActivity
    val intent = fresh ?: activity?.intent ?: return null
    val uri: Uri = when (intent.action) {
      Intent.ACTION_VIEW -> intent.data
      // Android puts a share's EXTRA_STREAM into the intent's ClipData as it
      // starts the activity (Intent.migrateExtraStreamToClipData), readable
      // without the getParcelableExtra this androidx.core does not wrap.
      Intent.ACTION_SEND -> intent.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
      else -> null
    } ?: return null
    if (uri.scheme != "content" && uri.scheme != "file") return null
    if (!takenIntents.add(intent)) return null
    val context = appContext.reactContext?.applicationContext ?: return null
    if (fresh == null && !firstTakeOfLaunch(context, activity?.taskId, intent, uri, TAKEN_LAUNCH)) {
      return null
    }
    val name = incomingName(context, intent, uri)
    try {
      val dir = File(context.cacheDir, "incoming").apply { mkdirs() }
      val target = File(dir, name.replace('/', '_').replace('\\', '_'))
      val input = context.contentResolver.openInputStream(uri)
        ?: throw CodedException("internal", name, null)
      input.use {
        target.outputStream().use { output ->
          val buffer = ByteArray(64 * 1024)
          var left = INCOMING_CAP
          while (left > 0) {
            val read = input.read(buffer, 0, minOf(buffer.size.toLong(), left).toInt())
            if (read < 0) break
            output.write(buffer, 0, read)
            left -= read
          }
        }
      }
      return JSONObject().put("path", target.absolutePath).put("name", name).toString()
    } catch (e: CodedException) {
      throw e
    } catch (e: Exception) {
      // Not opened (no permission, gone, not a file): said with its name.
      throw CodedException("internal", name, e)
    }
  }

  /**
   * The `aperio:` link that started the activity (a tap on the ongoing
   * appointment notification, `LiveActivityNotifier`, while Aperio was not
   * running), or `null` when there is none or it was taken already.
   *
   * Taken once per launch, by the file import's rules (`firstTakeOfLaunch`):
   * Android hands the same intent to an activity it recreates (a font size,
   * display size or language change) and to a task it brings back after the
   * process was ended, and each would otherwise open the appointment again.
   * expo-linking records the intent's URL anew on every activity creation, so
   * its `getLinkingURL` cannot tell. A new tap after Back starts a new task,
   * so it still opens.
   */
  private fun takeLaunchLink(): String? {
    val activity = appContext.currentActivity ?: return null
    val intent = activity.intent ?: return null
    if (intent.action != Intent.ACTION_VIEW) return null
    val uri = intent.data ?: return null
    if (uri.scheme != APP_SCHEME) return null
    if (!takenIntents.add(intent)) return null
    val context = appContext.reactContext?.applicationContext ?: return null
    if (!firstTakeOfLaunch(context, activity.taskId, intent, uri, TAKEN_LAUNCH_LINK)) return null
    return uri.toString()
  }

  /**
   * Whether the activity's launch intent is taken for the first time, and if
   * so, remember it: not relaunched from Recents
   * (`FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY`), and not the one this task last
   * took, remembered under `key` by task and URI across processes.
   */
  private fun firstTakeOfLaunch(
    context: Context,
    taskId: Int?,
    intent: Intent,
    uri: Uri,
    key: String,
  ): Boolean {
    if ((intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return false
    val launch = "$taskId|$uri"
    val taken = context.getSharedPreferences(INCOMING_PREFS, Context.MODE_PRIVATE)
    if (taken.getString(key, null) == launch) return false
    taken.edit().putString(key, launch).apply()
    return true
  }

  /**
   * The name the file is known by: the one the sending app gives, else, for a
   * plain file, its own; with the extension of its MIME type where it has
   * none, since the import finds the plugin for a file by its extension. A
   * content URI's last segment is an opaque id, never a name.
   */
  private fun incomingName(context: Context, intent: Intent, uri: Uri): String {
    val given = displayName(context, uri)
      ?: (if (uri.scheme == "file") uri.lastPathSegment else null)?.takeIf { it.isNotBlank() }
      ?: "import"
    if (given.substringAfterLast('.', "").isNotEmpty()) return given
    val type = runCatching { context.contentResolver.getType(uri) }.getOrNull() ?: intent.type
    val extension = type?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
    return if (extension.isNullOrEmpty()) given else "$given.$extension"
  }

  /** The name the sending app gives the file, where it gives one. */
  private fun displayName(context: Context, uri: Uri): String? =
    runCatching {
      context.contentResolver
        .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
    }.getOrNull()?.takeIf { it.isNotBlank() }
}
