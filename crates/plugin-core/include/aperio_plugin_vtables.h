/*
 * aperio_plugin_vtables.h — Aperio plugin per-type vtable layouts
 * (DESIGN.md §20.3).
 *
 * This header is the C mirror of the Rust vtable structs in
 * `crates/plugin-core/src/vtables/*.rs`. `aperio_plugin.h` defines the
 * descriptor (`AperioPlugin`) whose `vtable` field ALWAYS points at an
 * `AperioAdapterVtable` — one pointer per feature family, NULL for each
 * family the plugin does not serve. There is nothing to select on: a
 * calendar adapter, a sync backend and a plugin that is both have the
 * same outer shape.
 *
 * Every slot is a function pointer of type `AperioVtableMethodFn`. A
 * plugin that doesn't implement a method leaves the slot NULL; the host
 * then surfaces `cal_core::Error::Unsupported` (or the sync/vc
 * equivalent) — the same UX as the default-`Unsupported` trait methods.
 *
 * ── Calling convention ────────────────────────────────────────────────
 * Each method takes the opaque per-instance handle returned by
 * `AperioPlugin.open_instance` as its first argument, followed by a
 * JSON-encoded argument buffer (`args_ptr` + `args_len`; `(NULL, 0)` for
 * no-arg methods). The argument object's keys mirror the Rust parameter
 * names. The method returns a `PluginCallResult`: on
 * `APERIO_PLUGIN_CALL_OK` the payload is the JSON-encoded return value
 * (empty for void-returning methods); on any non-zero status the payload
 * is one JSON error object. See `aperio_plugin.h` for its shape and for
 * the buffer ownership + threading rules.
 *
 * ── Stability ─────────────────────────────────────────────────────────
 * Every struct here is `#[repr(C)]` on the Rust side; field order and
 * types below MUST match it byte-for-byte.
 *
 * `vtable_version` and `struct_size` are the FIRST TWO fields of every
 * vtable, and they are the only two the host reads before it knows the
 * layout. Set both: the version to `APERIO_PLUGIN_ABI_VERSION`, the size
 * to `sizeof` the struct you are filling in.
 *
 * New methods are APPENDED at the end of a vtable, and appending no
 * longer requires a version bump. The host copies `struct_size` bytes of
 * your vtable into a zeroed one of its own, so a slot you predate arrives
 * as NULL and is reported as unsupported. Your plugin keeps loading.
 *
 * That is what `struct_size` bought. Before it, the host had no way to
 * tell a shorter struct from a longer one, so the only safe answer was to
 * refuse anything whose version did not match exactly — and one appended
 * method meant every plugin in the world had to be rebuilt before it
 * could load again.
 *
 * Revision 4 is the one that added the field, into the alignment padding
 * that already followed `vtable_version` on 64-bit targets. Removing,
 * reordering or resizing a slot still needs a new revision, and the host
 * stops loading the older ones: revision 5 removed slots, so it reads
 * neither 3 nor 4. Changing what a payload means needs one too: revision 6
 * answers a failure with an error object and names a moved event's failed
 * read back as one, where a 5 sent a `code: text` string; a 6 reads no 5.
 *
 * Keep this file in sync with `crates/plugin-core/src/vtables/*.rs`
 * whenever a slot is added.
 */

#ifndef APERIO_PLUGIN_VTABLES_H
#define APERIO_PLUGIN_VTABLES_H

#include <stdint.h>
#include <stddef.h>

#include "aperio_plugin.h" /* PluginCallResult, APERIO_PLUGIN_ABI_VERSION */

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Method-pointer type used by every vtable slot. `instance` is the
 * handle `AperioPlugin.open_instance` returned for this account (may be
 * NULL for instance-less plugins). `args_ptr`/`args_len` carry the
 * JSON-encoded arguments. A NULL slot means "method not implemented".
 */
typedef PluginCallResult (*AperioVtableMethodFn)(
    void          *instance,
    const uint8_t *args_ptr,
    size_t         args_len
);

/*
 * ── CalendarVtable ────────────────────────────────────────────────────
 * Mirrors `cal_core::CalendarFeature`. JSON responses:
 *   list_calendars → Vec<Calendar>; get_events → Vec<Event>;
 *   create_event/update_event → Event; delete_event/add_event_exdate/
 *   rename_calendar → null; get_free_busy → Vec<FreeBusy> ("slots" null
 *   where nothing is known of somebody, [] where they are free);
 *   get_events_delta → ChangeSet<Event>;
 *   current_user_email → Option<String>; respond_to_event → null;
 *   get_series_rows → Vec<Event> (args { "master": Event });
 *   move_event → MovedEvent (args { "event_id", "from_calendar_id",
 *   "to_calendar_id" });
 *   record_guest_answer → bool (args { "meeting": Event, "address",
 *   "status", "occurrence"? });
 *   respond_to_occurrence → null (args { "series": ItemRef, "occurrence",
 *   "status", "send_response" });
 *   created_event_id → string or null (args { "calendar_id",
 *   "event": NewEvent }).
 * An ItemRef is { "id", "container_id", "version"? }: an event and the
 * calendar the user saw it in. Look for it there and nowhere else; the same
 * id may stand in another calendar and be somebody else's. delete_event takes
 * { "event": ItemRef, "send_cancellations" }, add_event_exdate { "series":
 * ItemRef, "occurrence", "send_cancellations" }.
 * "version" is the etag of the event as the user saw it, and so is the etag
 * of the event update_event gets. Where you hold another by now, write and
 * delete nothing and answer 8 (conflict): the host reads the event again
 * (get_series_rows) and decides. Without one, go ahead.
 */
typedef struct AperioCalendarVtable {
    uint32_t vtable_version;

    /* Size of THIS struct as you built it: sizeof(the struct).
     * The host copies this many bytes and finds NULL in every slot
     * you did not have, so a method appended after your build does
     * not stop your plugin from loading. Set it; anything smaller
     * than the two-uint32 header is a plugin the host refuses. */
    uint32_t struct_size;

    /* CalendarFeature methods. */
    AperioVtableMethodFn list_calendars;
    AperioVtableMethodFn get_events;
    AperioVtableMethodFn create_event;
    AperioVtableMethodFn update_event;
    AperioVtableMethodFn delete_event;
    AperioVtableMethodFn get_free_busy;
    AperioVtableMethodFn add_event_exdate; /* default-Unsupported */
    AperioVtableMethodFn rename_calendar;  /* default-Unsupported */
    /* get_events_delta(calendar_id, range, since_token) ->
       ChangeSet<Event> (CACHE-4). NULL ⇒ host falls back to a full
       get_events. */
    AperioVtableMethodFn get_events_delta;
    /* current_user_email() -> Option<String> (RSVP identity gate).
       NULL ⇒ host treats it as Ok(None) ("identity unknown"). */
    AperioVtableMethodFn current_user_email;
    /* respond_to_event(event: ItemRef, status, send_response) (RSVP).
       NULL ⇒ default-Unsupported. */
    AperioVtableMethodFn respond_to_event;
    /* get_series_rows(master) -> Vec<Event>: every stored event of the
       series as the provider holds it now, head and changed and cancelled
       occurrences, wherever they lie. NULL ⇒ default-Unsupported; the host
       then refuses to move the series into another calendar, and, where its
       cache is not current, to copy it or to send it as a file. */
    AperioVtableMethodFn get_series_rows;
    /* move_event(event_id, from_calendar_id, to_calendar_id) -> MovedEvent
       (the id and calendar it has there, the event read back or why not): into
       another calendar of the same account as the provider moves it,
       keeping the UID. NULL ⇒ default-Unsupported; the host creates at the
       target and deletes at the source. */
    AperioVtableMethodFn move_event;
    /* record_guest_answer(meeting, address, status, occurrence) -> bool: a
       guest's answer from a reply file entered where the provider keeps it,
       silently; false when it holds no row to keep it at. NULL ⇒
       default-Unsupported; the host keeps the answer itself. */
    AperioVtableMethodFn record_guest_answer;
    /* respond_to_occurrence(series: ItemRef, occurrence, status, send_response):
       RSVP to one occurrence of a series, by its slot. NULL ⇒
       default-Unsupported: the answer is refused, never sent to the whole
       series. */
    AperioVtableMethodFn respond_to_occurrence;
    /* created_event_id(calendar_id, event: NewEvent) -> string or null: the id
       of the event an earlier create_event of "event" made, found by its "key"
       alone; null where it made none. NULL ⇒ default-Unsupported: a create
       whose answer was lost is never sent again by itself. */
    AperioVtableMethodFn created_event_id;
} AperioCalendarVtable;

/*
 * ── TasksVtable ───────────────────────────────────────────────────────
 * Mirrors `cal_core::TasksFeature`. JSON responses:
 *   list_task_lists → Vec<TaskList>; get_tasks → Vec<Task>;
 *   create_task/update_task → Task; delete_task → null (takes an ItemRef
 *   { "id", "container_id" }: the task and its list);
 *   rename_task_list/delete_task_list → null;
 *   list_sections → Vec<Section> (NULL slot ⇒ empty, not Unsupported);
 *   create_task_list → TaskList; get_tasks_delta → ChangeSet<Task>.
 */
typedef struct AperioTasksVtable {
    uint32_t vtable_version;

    /* Size of THIS struct as you built it: sizeof(the struct).
     * The host copies this many bytes and finds NULL in every slot
     * you did not have, so a method appended after your build does
     * not stop your plugin from loading. Set it; anything smaller
     * than the two-uint32 header is a plugin the host refuses. */
    uint32_t struct_size;

    AperioVtableMethodFn list_task_lists;
    AperioVtableMethodFn get_tasks;
    AperioVtableMethodFn create_task;
    AperioVtableMethodFn update_task;
    AperioVtableMethodFn delete_task;
    AperioVtableMethodFn rename_task_list; /* default-Unsupported */
    AperioVtableMethodFn list_sections;    /* NULL ⇒ no sections */
    AperioVtableMethodFn create_task_list; /* default-Unsupported */
    AperioVtableMethodFn delete_task_list; /* default-Unsupported */
    /* get_tasks_delta(list_id, since_token) -> ChangeSet<Task>
       (CACHE-4). NULL ⇒ host falls back to a full get_tasks. */
    AperioVtableMethodFn get_tasks_delta;
    /* list_task_list_members(list_id) -> Vec<TaskUser> — assignee pool
       of a list (DESIGN §9.7). NULL ⇒ empty (no one to assign to). */
    AperioVtableMethodFn list_task_list_members;
    /* current_user() -> Option<TaskUser> — the account's own identity.
       NULL ⇒ None (no remote identity, e.g. local adapter). */
    AperioVtableMethodFn current_user;
    /* Membership management (DESIGN §9.7): list_task_list_shares ->
       Vec<TaskListShare>; search_users -> Vec<TaskUser>; add / remove /
       set_right -> unit. NULL ⇒ empty / Unsupported. */
    AperioVtableMethodFn list_task_list_shares;
    AperioVtableMethodFn search_users;
    AperioVtableMethodFn add_task_list_member;
    AperioVtableMethodFn remove_task_list_member;
    AperioVtableMethodFn set_task_list_member_right;
    /* Section CRUD — appended at the end (additive ABI).
       create_section(list_id, name) -> Section;
       update_section(list_id, section_id, new_name) -> Section;
       delete_section(list_id, section_id) -> null.
       A section's color is never sent (it's a local override). */
    AperioVtableMethodFn create_section;
    AperioVtableMethodFn update_section;
    AperioVtableMethodFn delete_section;
    /* created_task_id(list_id, key) -> string or null: the id of the task an
       earlier create_task made whose "task" carried that "key"; null where it
       made none. NULL ⇒ default-Unsupported: the host looks for a task that
       says the same, and asks the user where one could be it. */
    AperioVtableMethodFn created_task_id;
} AperioTasksVtable;

/*
 * ── ContactsVtable ────────────────────────────────────────────────────
 * Mirrors `cal_core::ContactsFeature`. JSON responses:
 *   list_contact_lists → Vec<ContactList>; get_contacts → Vec<Contact>;
 *   search_contacts → Vec<Contact>; create_contact/update_contact →
 *   Contact; delete_contact/rename_contact_list → null;
 *   get_contact_photo → Option<ContactPhoto>; set/delete_contact_photo →
 *   null; invalidate_contacts_cache → null (NULL slot ⇒ no-op);
 *   get_contacts_delta → ChangeSet<Contact>;
 *   whole_contact → Option<Contact>.
 * delete_contact and delete_contact_photo take an ItemRef { "id",
 * "container_id", "version"? }, the contact and its address book,
 * set_contact_photo { "contact": ItemRef, "photo": ContactPhoto }.
 * update_contact and delete_contact go over the version the user saw, the
 * contact's etag and "version", as for an event above; to decide after a
 * conflict, the host reads the whole book again.
 */
typedef struct AperioContactsVtable {
    uint32_t vtable_version;

    /* Size of THIS struct as you built it: sizeof(the struct).
     * The host copies this many bytes and finds NULL in every slot
     * you did not have, so a method appended after your build does
     * not stop your plugin from loading. Set it; anything smaller
     * than the two-uint32 header is a plugin the host refuses. */
    uint32_t struct_size;

    AperioVtableMethodFn list_contact_lists;
    AperioVtableMethodFn get_contacts;
    AperioVtableMethodFn search_contacts;
    AperioVtableMethodFn create_contact;
    AperioVtableMethodFn update_contact;
    AperioVtableMethodFn delete_contact;
    AperioVtableMethodFn rename_contact_list;     /* default-Unsupported */
    AperioVtableMethodFn get_contact_photo;       /* NULL ⇒ Ok(None) */
    AperioVtableMethodFn set_contact_photo;       /* default-Unsupported */
    AperioVtableMethodFn delete_contact_photo;    /* default-Unsupported */
    AperioVtableMethodFn invalidate_contacts_cache; /* NULL ⇒ no-op */
    /* get_contacts_delta(list_id, since_token) -> ChangeSet<Contact>
       (CACHE-4). NULL ⇒ host falls back to a full get_contacts. */
    AperioVtableMethodFn get_contacts_delta;
    /* whole_contact(Contact) -> Option<Contact>: the contact with
       everything the provider holds of it now, asked for before it is
       moved to another book. NULL ⇒ a listing tells everything. */
    AperioVtableMethodFn whole_contact;
    /* created_contact_id(list_id, key) -> string or null: as created_task_id
       above, for what create_contact made of a "contact" with that "key". */
    AperioVtableMethodFn created_contact_id;
} AperioContactsVtable;

/*
 * ── SyncVtable ────────────────────────────────────────────────────────
 * Mirrors `sync_core::SyncAdapter`. Reached through the `sync` slot of
 * AperioAdapterVtable. Minimum surface: fetch_meta + push_meta +
 * fetch_new_logs + push_log.
 */
typedef struct AperioSyncVtable {
    uint32_t vtable_version;

    /* Size of THIS struct as you built it: sizeof(the struct).
     * The host copies this many bytes and finds NULL in every slot
     * you did not have, so a method appended after your build does
     * not stop your plugin from loading. Set it; anything smaller
     * than the two-uint32 header is a plugin the host refuses. */
    uint32_t struct_size;

    AperioVtableMethodFn test_connection;
    AperioVtableMethodFn fetch_meta;       /* () -> Option<MetaJson> */
    AperioVtableMethodFn push_meta;
    AperioVtableMethodFn fetch_new_logs;   /* DeviceCursor -> Vec<LogFile> */
    AperioVtableMethodFn push_log;
    AperioVtableMethodFn fetch_snapshot;   /* () -> Option<Snapshot> */
    AperioVtableMethodFn push_snapshot;
    AperioVtableMethodFn delete_log;
    AperioVtableMethodFn push_sound_asset; /* (hash, bytes) */
    AperioVtableMethodFn fetch_sound_asset; /* hash -> Option<bytes> */
} AperioSyncVtable;

/*
 * ── VcVtable ──────────────────────────────────────────────────────────
 * Mirrors `vc_core::VcAdapter`. Reached through the `videoconference`
 * slot of AperioAdapterVtable. Minimum surface: create_meeting +
 * delete_meeting.
 */
typedef struct AperioVcVtable {
    uint32_t vtable_version;

    /* Size of THIS struct as you built it: sizeof(the struct).
     * The host copies this many bytes and finds NULL in every slot
     * you did not have, so a method appended after your build does
     * not stop your plugin from loading. Set it; anything smaller
     * than the two-uint32 header is a plugin the host refuses. */
    uint32_t struct_size;

    AperioVtableMethodFn create_meeting; /* NewMeeting -> Meeting */
    AperioVtableMethodFn get_meeting;    /* MeetingId -> Option<Meeting> */
    AperioVtableMethodFn delete_meeting; /* {id,notify_attendees} -> () */

    /* ── ABI 3 ─────────────────────────────────────────────────────────
     * delete_meeting's argument became an OBJECT in this revision — it
     * was a bare MeetingId string. Taking a meeting down is also a
     * question about the people who were invited: on a calendar that
     * cannot cancel server-side, the provider's mail is the only word
     * they get. notify_attendees defaults to false when absent.
     *
     * resolve_meeting: {join_url} -> Option<Meeting>. The link is the
     * only identifier that reaches the calendar — the provider's meeting
     * id does not travel in an event. Without it the host can manage
     * only meetings it created itself and still remembers locally.
     *
     * list_meetings: {start,end} -> Meeting[]. Lets the host surface
     * meetings that have no calendar entry at all, e.g. ones created in
     * the provider's own web UI.
     *
     * Both are NULL when the provider cannot do it; the host then omits
     * the corresponding affordance rather than failing. */
    AperioVtableMethodFn resolve_meeting;
    AperioVtableMethodFn list_meetings;

    /* Appended without a new ABI version.
     *
     * update_meeting: {id,title?,window?:{start_time,end_time},
     * notify_attendees} -> (). Gives the meeting the title and time its
     * event has now, once the event is saved. What is absent stays as it
     * is; the join link never changes. A meeting with neither title nor
     * time of its own, such as a permanent room, has nothing to change:
     * answer OK. NULL when the provider cannot change a meeting: it then
     * keeps what it was made with, and the host tells the user so. */
    AperioVtableMethodFn update_meeting;
} AperioVcVtable;

/*
 * ── AdapterVtable (the outer struct, always) ──────────────────────────
 * `AperioPlugin.vtable` points at one of these. Each family pointer is
 * NULL when the plugin doesn't declare the matching capability; the
 * manifest's `capabilities` array MUST match the non-NULL pointers (the
 * host cross-checks at load time). At least one must be non-NULL.
 *
 * Declared AFTER the family structs it points at, so the definitions are
 * complete — which is why it sits down here rather than at the top.
 */
typedef struct AperioAdapterVtable {
    uint32_t                       vtable_version;

    /* Size of THIS struct as you built it: sizeof(the struct).
     * The host copies this many bytes and finds NULL in every slot
     * you did not have, so a method appended after your build does
     * not stop your plugin from loading. Set it; anything smaller
     * than the two-uint32 header is a plugin the host refuses. */
    uint32_t struct_size;
    const AperioCalendarVtable    *calendar; /* NULL ⇒ no Calendar cap */
    const AperioTasksVtable       *tasks;    /* NULL ⇒ no Tasks cap */
    const AperioContactsVtable    *contacts; /* NULL ⇒ no Contacts cap */
    const AperioSyncVtable        *sync;     /* NULL ⇒ no Sync cap */
    const AperioVcVtable          *videoconference; /* NULL ⇒ no VC cap */
} AperioAdapterVtable;

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* APERIO_PLUGIN_VTABLES_H */
