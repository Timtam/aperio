package expo.modules.calffi

import android.Manifest
import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager
import android.database.Cursor
import android.database.sqlite.SQLiteException
import android.net.Uri
import android.provider.CalendarContract
import android.util.Log
import androidx.core.content.ContextCompat
import java.io.File
import java.time.Instant
import org.json.JSONArray
import org.json.JSONObject
import uniffi.cal_ffi.DeviceCalException
import uniffi.cal_ffi.DeviceEventStoreBridge

/**
 * Android implementation of the Rust [DeviceEventStoreBridge] foreign trait —
 * the platform half of the device-local calendar adapter, over the system
 * CalendarProvider. Calendar-only: Android has no system Reminders app, so
 * [supportsReminders] is `false` and the reminder methods are inert (the host
 * then registers no task surface for the account, see `register_device_adapter`
 * in crates/cal-ffi).
 *
 * It emits the same small intermediate shape the iOS bridge does
 * (`id`/`name`/`read_only`/`color_hex`/`end_zone`/`zone_names` for calendars; `id`/`calendar_id`/`title`/
 * `start`/`end`/… for events); the Rust adapter maps it onto `cal_core`. Dates
 * cross as RFC-3339 (UTC `Instant`s); CalendarProvider stores epoch millis.
 * An event's zones cross raw as `tzid` (`EVENT_TIMEZONE`) and `end_tzid`
 * (`EVENT_END_TIMEZONE`): the rule that reads them, and the one that decides
 * what to write, is the Rust adapter's. [applyZones] applies it, keeps the
 * stored zone where a write names none Android lists (A1), and gives a new
 * row UTC where the provider needs a zone.
 *
 * The runtime permission REQUEST happens in the RN layer (`PermissionsAndroid`)
 * — when the account is added, at start (once per device, decision 172) and on
 * the account's "Allow access…" — and every such request is noted here
 * ([noteAsked]). [requestAccess] only reports whether access is already
 * granted, and the data methods throw [DeviceCalException.PermissionDenied] if
 * it was revoked.
 */
class AndroidDeviceCalendar(private val context: Context) : DeviceEventStoreBridge {

  override fun requestAccess(events: Boolean, reminders: Boolean): Boolean = hasReadPermission()

  // Android has no system reminders app — the adapter stays calendar-only.
  override fun supportsReminders(): Boolean = false

  // What the OS allows right now. Calendars count as granted only when reading
  // AND writing are. Android itself cannot tell "never asked" from "refused";
  // Aperio's own record of having asked on this device does ([askedBefore]):
  // without it the core reads "not asked" and the start check asks once
  // (decision 172). After asking, "not_granted" reads as undetermined — the
  // user's answer, or a dialog Android will not show again — which the
  // account's "Allow access…" finds out by asking.
  //
  // A grant seen here settles the question on this device, so it is noted:
  // an install from before the record existed was asked when its account was
  // added, and a later revocation in the settings must not be asked about
  // unprompted at the next start.
  override fun accessStatus(): String {
    val events = when {
      hasReadPermission() && hasWritePermission() -> {
        if (!askedBefore(context)) noteAsked(context)
        "granted"
      }
      !askedBefore(context) -> "not_determined"
      else -> "not_granted"
    }
    return JSONObject()
      .put("events", events)
      .put("reminders", JSONObject.NULL)
      .toString()
  }

  companion object {
    private const val TAG = "CalFfi"

    /** The zone names this device's CalendarProvider can store: the ones Java
     *  lists (`java.util.TimeZone`, every API level), exactly as spelled. */
    private val listedZones: Set<String> by lazy { java.util.TimeZone.getAvailableIDs().toHashSet() }

    /** The same names, sorted, as every calendar row lists them for Rust: the
     *  zones an event here can keep (DESIGN-event-time-zone.md, P2;
     *  shared/contracts/deviceEventZones.json). */
    private val zoneNames: List<String> by lazy { listedZones.sorted() }

    /** Aperio's record that it asked for the calendar permission on THIS device.
     *  In noBackupFilesDir on purpose: Auto Backup and a move to a new phone must
     *  not carry it, because the grant does not travel either. */
    private const val ASKED_RECORD = "device_calendar_asked"

    fun askedBefore(context: Context): Boolean =
      File(context.noBackupFilesDir, ASKED_RECORD).exists()

    /** Note that Aperio asked — whatever the answer, and also when Android
     *  answered without showing its dialog. */
    fun noteAsked(context: Context) {
      runCatching { File(context.noBackupFilesDir, ASKED_RECORD).createNewFile() }
    }
  }

  // ── Calendar reads ──

  override fun listCalendars(): String {
    requireRead()
    val projection = arrayOf(
      CalendarContract.Calendars._ID,
      CalendarContract.Calendars.CALENDAR_DISPLAY_NAME,
      CalendarContract.Calendars.CALENDAR_COLOR,
      CalendarContract.Calendars.CALENDAR_ACCESS_LEVEL,
      // Which device account the calendar belongs to. Not shown unless it
      // DISAMBIGUATES — see below.
      CalendarContract.Calendars.ACCOUNT_NAME,
    )
    // No selection, deliberately: every account the provider exposes, of every
    // type. A phone with two Google accounts should yield both. Where it does
    // not, the calendars are not being shared with this device at all — either
    // the account's calendar sync is off, or Google Calendar's own
    // "share Google Calendar data with other apps" toggle is. Neither is
    // visible to us: an account withheld that way is indistinguishable from an
    // account with no calendars, and there is no API to detect or request it.
    val rows = mutableListOf<JSONObject>()
    val accounts = mutableSetOf<String>()
    context.contentResolver.query(
      CalendarContract.Calendars.CONTENT_URI, projection, null, null, null,
    )?.use { cursor ->
      while (cursor.moveToNext()) {
        val account = cursor.getString(4) ?: ""
        if (account.isNotEmpty()) accounts.add(account)
        val obj = JSONObject()
        obj.put("id", cursor.getLong(0).toString())
        obj.put("name", cursor.getString(1) ?: "")
        obj.put("account", account)
        obj.put(
          "read_only",
          cursor.getInt(3) < CalendarContract.Calendars.CAL_ACCESS_CONTRIBUTOR,
        )
        if (!cursor.isNull(2)) obj.put("color_hex", hexColor(cursor.getInt(2)))
        // EVENT_END_TIMEZONE: an event's end keeps a zone of its own
        // (DESIGN-event-time-zone.md, T8; shared/contracts/deviceEventZones.json).
        obj.put("end_zone", true)
        obj.put("zone_names", JSONArray(zoneNames))
        rows.add(obj)
      }
    }
    // The account is appended to the name ONLY when more than one is present.
    // Two accounts routinely carry identically named calendars — "Events",
    // "Birthdays" — and a list of duplicates is unusable, especially read
    // aloud. With a single account the same suffix would be noise on every
    // row, so it is left off: the name earns its length or it does not appear.
    val out = JSONArray()
    for (obj in rows) {
      if (accounts.size > 1) {
        val account = obj.optString("account", "")
        if (account.isNotEmpty()) {
          obj.put("name", "${obj.optString("name", "")} ($account)")
        }
      }
      obj.remove("account")
      out.put(obj)
    }
    return out.toString()
  }

  override fun getEvents(calendarId: String, start: String, end: String): String {
    requireRead()
    val startMs = parseInstant(start)
    val endMs = parseInstant(end)
    val builder = CalendarContract.Instances.CONTENT_URI.buildUpon()
    ContentUris.appendId(builder, startMs)
    ContentUris.appendId(builder, endMs)
    val projection = arrayOf(
      CalendarContract.Instances.EVENT_ID,
      CalendarContract.Instances.TITLE,
      CalendarContract.Instances.DESCRIPTION,
      CalendarContract.Instances.EVENT_LOCATION,
      CalendarContract.Instances.BEGIN,
      CalendarContract.Instances.END,
      CalendarContract.Instances.ALL_DAY,
    )
    val out = JSONArray()
    // The Instances table is already recurrence-expanded for the window (the
    // CalendarProvider analogue of EventKit's predicate fetch).
    queryInstances(builder.build(), projection, calendarId)?.use { cursor ->
      val startZone = cursor.getColumnIndex(CalendarContract.Instances.EVENT_TIMEZONE)
      val endZone = cursor.getColumnIndex(CalendarContract.Instances.EVENT_END_TIMEZONE)
      while (cursor.moveToNext()) {
        val eventId = cursor.getLong(0)
        val begin = cursor.getLong(4)
        val obj = JSONObject()
        // Suffix the occurrence start so a recurring series' instances stay
        // distinct cal_core ids (baseEventId strips it back off for writes).
        obj.put("id", "$eventId#${begin / 1000}")
        obj.put("calendar_id", calendarId)
        obj.put("title", cursor.getString(1) ?: "")
        if (!cursor.isNull(2)) obj.put("description", cursor.getString(2))
        if (!cursor.isNull(3)) obj.put("location", cursor.getString(3))
        obj.put("start", iso(begin))
        obj.put("end", iso(cursor.getLong(5)))
        obj.put("all_day", cursor.getInt(6) == 1)
        putZone(obj, "tzid", cursor, startZone)
        putZone(obj, "end_tzid", cursor, endZone)
        out.put(obj)
      }
    }
    return out.toString()
  }

  /**
   * The window's instances with their zones (3e). The Instances view carries
   * every Events column, the two zones among them; should a provider refuse
   * them all the same (unmeasured: a projection map refuses a column with an
   * IllegalArgumentException, SQLite itself with an SQLiteException), the
   * rows are read without zones, and the Rust adapter then writes none either
   * (A1): a calendar read without its zones, never a calendar not read.
   */
  private fun queryInstances(uri: Uri, projection: Array<String>, calendarId: String): Cursor? {
    val selection = "${CalendarContract.Instances.CALENDAR_ID} = ?"
    val args = arrayOf(calendarId)
    val zones = arrayOf(
      CalendarContract.Instances.EVENT_TIMEZONE,
      CalendarContract.Instances.EVENT_END_TIMEZONE,
    )
    fun withoutZones(refusal: RuntimeException): Cursor? {
      Log.w(TAG, "the calendar provider refused the zone columns; reading without them", refusal)
      return context.contentResolver.query(uri, projection, selection, args, null)
    }
    return try {
      context.contentResolver.query(uri, projection + zones, selection, args, null)
    } catch (e: IllegalArgumentException) {
      withoutZones(e)
    } catch (e: SQLiteException) {
      withoutZones(e)
    }
  }

  // ── Calendar writes ──

  override fun createEvent(calendarId: String, eventJson: String): String {
    requireWrite()
    val write = JSONObject(eventJson)
    val values = ContentValues()
    values.put(CalendarContract.Events.CALENDAR_ID, calendarId.toLong())
    applyEventValues(write, values, creating = true)
    val uri = context.contentResolver.insert(CalendarContract.Events.CONTENT_URI, values)
      ?: throw DeviceCalException.Backend("insert event failed")
    return readEventById(ContentUris.parseId(uri), calendarId)
  }

  override fun updateEvent(eventJson: String): String {
    requireWrite()
    val write = JSONObject(eventJson)
    val id = baseEventId(write.optString("id", ""))
      ?: throw DeviceCalException.Backend("event id required for update")
    val calendarId = write.getString("calendar_id")
    val values = ContentValues()
    applyEventValues(write, values, creating = false)
    context.contentResolver.update(
      ContentUris.withAppendedId(CalendarContract.Events.CONTENT_URI, id), values, null, null,
    )
    return readEventById(id, calendarId)
  }

  override fun deleteEvent(eventId: String) {
    requireWrite()
    val id = baseEventId(eventId) ?: return // Malformed / already gone — idempotent.
    context.contentResolver.delete(
      ContentUris.withAppendedId(CalendarContract.Events.CONTENT_URI, id), null, null,
    )
  }

  // ── Reminders: unsupported on Android (no system reminders app) ──

  override fun listReminderLists(): String = "[]"
  override fun getReminders(listId: String): String = "[]"
  override fun createReminder(listId: String, taskJson: String): String =
    throw DeviceCalException.Unavailable()
  override fun updateReminder(taskJson: String): String =
    throw DeviceCalException.Unavailable()
  override fun deleteReminder(taskId: String) {
    throw DeviceCalException.Unavailable()
  }

  // ── Helpers ──

  private fun applyEventValues(write: JSONObject, values: ContentValues, creating: Boolean) {
    values.put(CalendarContract.Events.TITLE, write.getString("title"))
    if (write.has("description")) {
      values.put(CalendarContract.Events.DESCRIPTION, write.getString("description"))
    }
    if (write.has("location")) {
      values.put(CalendarContract.Events.EVENT_LOCATION, write.getString("location"))
    }
    values.put(CalendarContract.Events.DTSTART, parseInstant(write.getString("start")))
    values.put(CalendarContract.Events.DTEND, parseInstant(write.getString("end")))
    val allDay = write.optBoolean("all_day", false)
    values.put(CalendarContract.Events.ALL_DAY, if (allDay) 1 else 0)
    applyZones(write, values, allDay, creating)
  }

  /**
   * The zones the Rust adapter decided (DESIGN-event-time-zone.md, 3e). An
   * all-day event is stored in UTC, as CalendarProvider asks, and has no end
   * zone: all-day has no zone (46a). A timed edge takes the zone sent where
   * Android lists that name; an edge sent without one, or with a name Android
   * does not list, keeps the zone the row stores, since nothing proves a zone
   * removed (A1). A new row without a start zone Android lists gets UTC
   * there, as the provider asks; beside a start it lists, an end without one
   * gets UTC too, since left empty it would read back as the start's.
   * Otherwise the end stays empty and reads as the start's, as before 3e.
   * The Rust adapter logs every zone the answer does not carry (F3).
   */
  private fun applyZones(
    write: JSONObject,
    values: ContentValues,
    allDay: Boolean,
    creating: Boolean,
  ) {
    if (allDay) {
      values.put(CalendarContract.Events.EVENT_TIMEZONE, "UTC")
      values.putNull(CalendarContract.Events.EVENT_END_TIMEZONE)
      return
    }
    val start = listedZone(write, "tzid")
    when {
      start != null -> values.put(CalendarContract.Events.EVENT_TIMEZONE, start)
      creating -> values.put(CalendarContract.Events.EVENT_TIMEZONE, "UTC")
    }
    val end = listedZone(write, "end_tzid")
    when {
      end != null -> values.put(CalendarContract.Events.EVENT_END_TIMEZONE, end)
      creating && start != null ->
        values.put(CalendarContract.Events.EVENT_END_TIMEZONE, "UTC")
    }
  }

  /** The zone a write names under [key], where Android lists it, exactly as
   *  written: the rule runs in Rust, which never sends a blank name, and a
   *  name with spaces is refused here as on the iPhone. A JSON null is
   *  checked first: org.json's `optString` turns it into the text "null". */
  private fun listedZone(write: JSONObject, key: String): String? {
    if (!write.has(key) || write.isNull(key)) return null
    val name = write.optString(key, "")
    return name.takeIf { it.isNotEmpty() && it in listedZones }
  }

  /** A zone column as the provider names it, raw, where the row has one. */
  private fun putZone(obj: JSONObject, key: String, cursor: Cursor, column: Int) {
    if (column >= 0 && !cursor.isNull(column)) obj.put(key, cursor.getString(column))
  }

  private fun readEventById(id: Long, calendarId: String): String {
    val projection = arrayOf(
      CalendarContract.Events.TITLE,
      CalendarContract.Events.DESCRIPTION,
      CalendarContract.Events.EVENT_LOCATION,
      CalendarContract.Events.DTSTART,
      CalendarContract.Events.DTEND,
      CalendarContract.Events.ALL_DAY,
      CalendarContract.Events.EVENT_TIMEZONE,
      CalendarContract.Events.EVENT_END_TIMEZONE,
    )
    context.contentResolver.query(
      ContentUris.withAppendedId(CalendarContract.Events.CONTENT_URI, id),
      projection, null, null, null,
    )?.use { cursor ->
      if (cursor.moveToFirst()) {
        val dtStart = cursor.getLong(3)
        val obj = JSONObject()
        obj.put("id", "$id#${dtStart / 1000}")
        obj.put("calendar_id", calendarId)
        obj.put("title", cursor.getString(0) ?: "")
        if (!cursor.isNull(1)) obj.put("description", cursor.getString(1))
        if (!cursor.isNull(2)) obj.put("location", cursor.getString(2))
        obj.put("start", iso(dtStart))
        obj.put("end", iso(if (cursor.isNull(4)) dtStart else cursor.getLong(4)))
        obj.put("all_day", cursor.getInt(5) == 1)
        // The answer carries the zones too: the host keeps it, and hands it
        // to the editor that saved.
        putZone(obj, "tzid", cursor, 6)
        putZone(obj, "end_tzid", cursor, 7)
        return obj.toString()
      }
    }
    throw DeviceCalException.Backend("event $id not found after write")
  }

  private fun hasReadPermission(): Boolean =
    ContextCompat.checkSelfPermission(context, Manifest.permission.READ_CALENDAR) ==
      PackageManager.PERMISSION_GRANTED

  private fun hasWritePermission(): Boolean =
    ContextCompat.checkSelfPermission(context, Manifest.permission.WRITE_CALENDAR) ==
      PackageManager.PERMISSION_GRANTED

  private fun requireRead() {
    if (!hasReadPermission()) throw DeviceCalException.PermissionDenied()
  }

  private fun requireWrite() {
    if (!hasWritePermission()) throw DeviceCalException.PermissionDenied()
  }

  /** RFC-3339 → epoch millis. */
  private fun parseInstant(value: String): Long =
    try {
      Instant.parse(value).toEpochMilli()
    } catch (e: Exception) {
      throw DeviceCalException.Backend("invalid instant $value: ${e.message}")
    }

  /** Epoch millis → RFC-3339 (UTC, e.g. `2026-06-21T09:00:00Z`). */
  private fun iso(epochMillis: Long): String = Instant.ofEpochMilli(epochMillis).toString()

  /** CalendarProvider colour int (ARGB) → `#RRGGBB`. */
  private fun hexColor(argb: Int): String = String.format("#%06X", 0xFFFFFF and argb)

  /** Strip the occurrence suffix `getEvents` appends, recovering the numeric id. */
  private fun baseEventId(id: String): Long? = id.substringBefore("#").toLongOrNull()
}
