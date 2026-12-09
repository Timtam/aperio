//! XML response parsers for EWS.
//!
//! EWS streams its results in a fixed envelope shape:
//!
//! ```xml
//! <soap:Envelope>
//!   <soap:Body>
//!     <m:FindFolderResponse>
//!       <m:ResponseMessages>
//!         <m:FindFolderResponseMessage ResponseClass="Success">
//!           <m:ResponseCode>NoError</m:ResponseCode>
//!           <m:RootFolder>
//!             <t:Folders>
//!               <t:CalendarFolder> … </t:CalendarFolder>
//!               <t:CalendarFolder> … </t:CalendarFolder>
//!             </t:Folders>
//!           </m:RootFolder>
//!         </m:FindFolderResponseMessage>
//!       </m:ResponseMessages>
//!     </m:FindFolderResponse>
//!   </soap:Body>
//! </soap:Envelope>
//! ```
//!
//! Item responses follow the same skeleton with `m:FindItemResponse` /
//! `<t:Items>` / `<t:CalendarItem>`. We walk the stream with quick-xml
//! tracking element local-names (ignoring the `t:` / `m:` / `soap:`
//! prefixes since servers occasionally emit unbound default-namespace
//! versions of the same names).
//!
//! Fault detection happens in `soap.rs` *before* this module runs, so
//! by the time we get here the body is guaranteed to be a success.
//! That keeps the parsers below straightforward — they only need to
//! handle the happy-path schema.

use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use quick_xml::events::Event as XmlEvent;
use quick_xml::reader::Reader;
use serde::{Deserialize, Serialize};

use cal_core::event_diff::EventField;
use cal_core::{
    AttendeeStatus, Calendar, Event, EventRecurrence, FreeBusy, FreeBusySlot, Reminder,
    ReminderKind,
};

use crate::error::{EwsError, EwsResult};
use crate::windows_tz::ServerTimeZones;

/// One calendar folder pulled from a `FindFolder` response.
#[derive(Debug, Clone)]
pub struct ParsedFolder {
    pub folder_id: String,
    pub change_key: Option<String>,
    pub display_name: String,
}

/// Walk a `FindFolderResponse` body and yield one `ParsedFolder` per
/// `<t:CalendarFolder>` block. The caller wraps the result in
/// `cal_core::Calendar` via `to_calendar`.
pub fn parse_find_folder_response(xml: &str) -> EwsResult<Vec<ParsedFolder>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut folders = Vec::new();
    let mut inside_folder = false;
    let mut current = ParsedFolder {
        folder_id: String::new(),
        change_key: None,
        display_name: String::new(),
    };
    // Track which simple element we're collecting text for. EWS
    // surfaces `DisplayName` as a child element, not an attribute.
    let mut text_target: Option<&'static str> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                // Start vs Empty doesn't matter here — `FolderId` is
                // always an empty element (attribute-only), while
                // `DisplayName` is always non-empty with a text child.
                // Both arms match into the same handling below.

                if local == b"calendarfolder" {
                    inside_folder = true;
                    current = ParsedFolder {
                        folder_id: String::new(),
                        change_key: None,
                        display_name: String::new(),
                    };
                }
                if inside_folder && local == b"folderid" {
                    // FolderId is an empty element with `Id` + `ChangeKey`
                    // attributes — we read them off the start tag.
                    for a in e.attributes().flatten() {
                        let key = a.key.as_ref();
                        if key.eq_ignore_ascii_case(b"Id") {
                            current.folder_id = String::from_utf8_lossy(&a.value).into_owned();
                        } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                            current.change_key =
                                Some(String::from_utf8_lossy(&a.value).into_owned());
                        }
                    }
                }
                if inside_folder && local == b"displayname" {
                    text_target = Some("name");
                }
            }
            Ok(XmlEvent::End(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"displayname" {
                    text_target = None;
                }
                if local == b"calendarfolder" {
                    if !current.folder_id.is_empty() {
                        folders.push(current.clone());
                    }
                    inside_folder = false;
                }
            }
            Ok(XmlEvent::Text(t)) if text_target == Some("name") => {
                let s = t.unescape().map(|c| c.to_string()).unwrap_or_default();
                current.display_name.push_str(&s);
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!("xml parse: {err}")));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(folders)
}

/// Translate a parsed folder into a cal-core `Calendar`. We encode the
/// folder id and (optional) change key into a single Aperio id so the
/// downstream commands can pass it back to us as a flat string. The
/// separator `|` is illegal in EWS-emitted base64 ids.
pub fn to_calendar(folder: ParsedFolder, read_only: bool) -> Calendar {
    // The calendar id is the STABLE folder EntryID only — NOT
    // `folder_id|change_key`. A folder's ChangeKey is volatile:
    // Exchange bumps it whenever the folder changes (including on item
    // add/remove, via properties like ItemCount). Embedding it would
    // rotate the calendar id on every change, orphaning the host
    // snapshot cache (and any per-calendar settings) keyed by that id
    // and forcing a synchronous cold EWS fetch on every app open.
    // Writes that genuinely need a ChangeKey (UpdateFolder, i.e.
    // rename) harvest a fresh one at write time instead — see
    // `api::rename_calendar`.
    Calendar {
        // EWS/Exchange always performs server-side meeting scheduling when
        // the CreateItem/UpdateItem send-disposition asks for it.
        supports_scheduling: true,
        // No RFC 7986 per-event COLOR round-trip on EWS; per-event colors
        // stay host-local overrides.
        supports_event_color: false,
        always_notifies_attendees: false,
        invitations_reply_only: false,
        // FALSE for now, and not because Exchange cannot: `UpdateItem` against
        // an `OccurrenceItemId` makes an exception of any occurrence. But
        // `resolve_override_target` looks a `::rid::` id up among the
        // `ModifiedOccurrences` ONLY, so an occurrence nobody has changed yet
        // is "no longer an exception in the series" and the write is refused.
        // Declaring the capability before that path exists would promise a
        // write this adapter cannot address (79b; the index machinery is next
        // door in `delete_series_occurrence`, verified per index against the
        // server, and TODO says so).
        stores_occurrence_exceptions: false,
        // The editors name it: "Invitation by Exchange" (E5).
        notifier_name: Some("Exchange".into()),
        // A meeting saved with `SendToNone` keeps its attendees and nobody is
        // told, on a create, a change or a delete (live test ews-invite, X1,
        // 2026-11-28): its invitations can go out as a file.
        invites_by_file: true,
        color_label: None,
        id: folder.folder_id,
        name: if folder.display_name.is_empty() {
            "Calendar".into()
        } else {
            folder.display_name
        },
        color: None,
        read_only,
        default_sound: None,
        // Someone else's meeting from a file goes in as their request, made
        // an appointment by a tentative reply: the mailbox's answer reads
        // tentative afterwards (I6, live rounds ICS-3 and ICS-4).
        invitation_import: cal_core::InvitationImport::KeptTentative,
        keeps_uid: true,
        // The zones the Windows table writes (97a, T8); a zone one server
        // does not know refuses a series when it is written (41a, 98a) and
        // falls away from a single (F3).
        time_zones: cal_core::CalendarZones::Only(crate::windows_tz::stored_zones().to_vec()),
        // `StartTimeZone` and `EndTimeZone` (3d).
        end_zone: true,
        // A changed occurrence keeps the series' zones (E11).
        occurrence_zone: false,
        clears_zone: true,
    }
}

/// Split a calendar id minted by `to_calendar` back into its
/// (folder_id, change_key) components.
pub fn split_calendar_id(id: &str) -> (String, Option<String>) {
    match id.split_once('|') {
        Some((fid, ck)) => (fid.to_string(), Some(ck.to_string())),
        None => (id.to_string(), None),
    }
}

// ── Event id encoding ───────────────────────────────────────────────────
//
// EWS surfaces four flavours of CalendarItem and Aperio's write side
// needs to tell them apart:
//
//   - **Single**: a standalone non-recurring event.
//   - **RecurringMaster**: the series template that owns the
//     recurrence rule.
//   - **Occurrence**: one expanded instance of a series, returned by
//     `CalendarView`. Has its own ItemId distinct from the master's.
//   - **Exception**: an occurrence that already carries an override
//     (someone moved its time, changed its subject, etc.). Also
//     distinct from the master.
//
// Aperio's event ids carry the type as a one-character prefix so the
// adapter knows where to route writes:
//
//   `S:id|ck` → Single (delete / update target the row directly)
//   `O:id|ck` → Occurrence (target the master for series-wide writes;
//                target the row for per-occurrence EXDATE)
//   `E:id|ck` → Exception (same routing as Occurrence)
//   `M:id|ck` → RecurringMaster (target the row directly; affects
//                the whole series by definition)
//
// Decoder is backwards-compatible: an unprefixed `id|ck` reads as
// Single. That keeps any persisted ids minted before this change
// (e.g. in the local override store) working without a migration.

/// Kind of EWS CalendarItem behind an Aperio event id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventIdKind {
    Single,
    Occurrence,
    Exception,
    RecurringMaster,
}

impl EventIdKind {
    fn prefix(self) -> char {
        match self {
            EventIdKind::Single => 'S',
            EventIdKind::Occurrence => 'O',
            EventIdKind::Exception => 'E',
            EventIdKind::RecurringMaster => 'M',
        }
    }

    fn from_prefix(c: char) -> Option<Self> {
        Some(match c {
            'S' => EventIdKind::Single,
            'O' => EventIdKind::Occurrence,
            'E' => EventIdKind::Exception,
            'M' => EventIdKind::RecurringMaster,
            _ => return None,
        })
    }

    /// Parse from the EWS `<t:CalendarItemType>` element value.
    pub fn from_calendar_item_type(s: &str) -> Self {
        match s {
            "Single" => EventIdKind::Single,
            "Occurrence" => EventIdKind::Occurrence,
            "Exception" => EventIdKind::Exception,
            "RecurringMaster" => EventIdKind::RecurringMaster,
            // EWS occasionally returns blank values for items the
            // server didn't fully expand. Fall through to Single as
            // the least-surprising default; non-recurring is the
            // common case.
            _ => EventIdKind::Single,
        }
    }

    pub fn is_occurrence_like(self) -> bool {
        matches!(self, EventIdKind::Occurrence | EventIdKind::Exception)
    }
}

/// Pack an EWS ItemId + ChangeKey + type into the Aperio-facing
/// event id string. Matches the decoder in [`decode_event_id`].
pub fn encode_event_id(kind: EventIdKind, id: &str, change_key: Option<&str>) -> String {
    let prefix = kind.prefix();
    match change_key {
        Some(ck) => format!("{prefix}:{id}|{ck}"),
        None => format!("{prefix}:{id}"),
    }
}

/// Separates a series id from the occurrence instant an override replaces.
///
/// The SAME string the CalDAV adapter uses (`mapping::RECURRENCE_ID_MARKER`
/// there) and the same one the shared frontend reads
/// (`RECURRENCE_ID_MARKER` in `shared/recurrence.ts`). That is the entire
/// point: an override id is only an override if every layer agrees on how to
/// spot one.
///
/// This adapter used to write `#override:` here — a marker written in one place
/// and read in none. The consequences were not cosmetic. The frontend saw a
/// plain standalone event, so opening an edited occurrence never offered the
/// "this one or the series?" prompt; and because the suffix was glued onto an
/// id that still carried the MASTER's change key, `decode_event_id` handed the
/// write path `ck#override:2026-05-30T08:00:00+00:00` as a ChangeKey — a
/// corrupt optimistic-concurrency token aimed at the series head.
pub const RECURRENCE_ID_MARKER: &str = "::rid::";

/// Pack an override's id: the MASTER's encoded id, then the marker, then the
/// occurrence it replaces.
///
/// The master id goes in front deliberately. The frontend derives the series
/// from everything before the marker (`overrideSeriesId`), and that is what
/// makes "edit the whole series" reachable from an occurrence the user opened.
/// The exception's own ItemId is NOT in here — it is resolved at write time
/// from the master's `ModifiedOccurrences`, keyed by this instant, because a
/// ChangeKey baked into an id goes stale the moment anything else touches the
/// item.
pub fn encode_override_event_id(master_event_id: &str, original_start: DateTime<Utc>) -> String {
    format!(
        "{master_event_id}{RECURRENCE_ID_MARKER}{}",
        original_start.to_rfc3339()
    )
}

/// Decoded Aperio event id: split apart into a CalendarItem kind,
/// the raw ItemId, and the optional ChangeKey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedEventId {
    pub kind: EventIdKind,
    pub item_id: String,
    pub change_key: Option<String>,
    /// The occurrence instant this id overrides, for a
    /// `…::rid::<rfc3339>` override id; `None` for a master, a plain
    /// occurrence or a single event.
    ///
    /// When set, `item_id`/`change_key` still address the SERIES — the
    /// exception's own item is resolved from it. Writers must branch on this
    /// before deciding what they are about to overwrite.
    pub recurrence_id: Option<DateTime<Utc>>,
}

/// Decode an Aperio event id. Falls back to `Single` if the string
/// has no prefix (compat path for ids minted before 6f.1c).
pub fn decode_event_id(s: &str) -> DecodedEventId {
    // The override suffix comes OFF FIRST, before anything looks for the
    // change-key separator. It sits at the very end of an id whose change key
    // is in the middle, so splitting on `|` first swallows the marker into the
    // ChangeKey — which is exactly the bug this function used to have, and it
    // aimed a malformed concurrency token at the series head.
    let (base, recurrence_id) = match s.split_once(RECURRENCE_ID_MARKER) {
        Some((base, iso)) => (
            base,
            DateTime::parse_from_rfc3339(iso)
                .ok()
                .map(|dt| dt.with_timezone(&Utc)),
        ),
        None => (s, None),
    };
    // An id that carries the marker but not a readable timestamp is NOT
    // silently treated as a master: the base is still the series, and
    // `recurrence_id: None` would tell a writer it may overwrite the whole
    // thing. Keeping the base and losing only the instant means the write path
    // refuses (it cannot find an occurrence to target) instead of guessing.

    // The prefix is one character followed by `:`. Anything else is
    // treated as an un-prefixed legacy id.
    let mut chars = base.chars();
    let first = chars.next();
    let second = chars.next();
    if let (Some(p), Some(':')) = (first, second) {
        if let Some(kind) = EventIdKind::from_prefix(p) {
            let rest = &base[2..];
            let (item_id, change_key) = match rest.split_once('|') {
                Some((id, ck)) => (id.to_string(), Some(ck.to_string())),
                None => (rest.to_string(), None),
            };
            return DecodedEventId {
                kind,
                item_id,
                change_key,
                recurrence_id,
            };
        }
    }
    // Legacy / unprefixed path.
    let (item_id, change_key) = match base.split_once('|') {
        Some((id, ck)) => (id.to_string(), Some(ck.to_string())),
        None => (base.to_string(), None),
    };
    DecodedEventId {
        kind: EventIdKind::Single,
        item_id,
        change_key,
        recurrence_id,
    }
}

/// Whether an id names one occurrence of a series rather than the series.
///
/// True for a `…::rid::…` override AND for the `O:`/`E:` ids the server hands
/// back from a `CalendarView`. Writers that must not touch a whole series ask
/// this, not the kind alone.
pub fn addresses_single_occurrence(decoded: &DecodedEventId) -> bool {
    decoded.recurrence_id.is_some() || decoded.kind.is_occurrence_like()
}

/// One calendar item pulled from a `FindItem` response.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedItem {
    pub item_id: String,
    pub change_key: Option<String>,
    pub subject: String,
    pub body: Option<String>,
    pub location: Option<String>,
    pub start: Option<DateTime<Utc>>,
    pub end: Option<DateTime<Utc>>,
    pub is_all_day: bool,
    pub is_recurring: bool,
    /// `<t:IsCancelled>` — the meeting was cancelled by its organizer.
    /// Exchange keeps the item in the calendar (with a "Canceled:" subject)
    /// rather than deleting it, so Aperio surfaces it but never schedules
    /// reminders for it. `#[serde(default)]` so sync-state files written before
    /// this field existed load as `false` without forcing a re-sync.
    #[serde(default)]
    pub cancelled: bool,
    /// `<t:AppointmentState>` — a bitmask (asfMeeting=1, asfReceived=2,
    /// asfCanceled=4). Some Exchange configs leave `IsCancelled=false` on an
    /// attendee's copy of a cancelled meeting yet still flip the `asfCanceled`
    /// bit here, so `to_event` ORs it into the cancelled flag as a fallback
    /// signal. `None` when the server omits the property (older servers, or a
    /// read shape that doesn't request it). `#[serde(default)]` so persisted
    /// sync state written before this field existed loads as `None` without
    /// forcing a re-sync.
    #[serde(default)]
    pub appointment_state: Option<i32>,
    pub reminder_is_set: bool,
    pub reminder_minutes_before_start: Option<i64>,
    pub created: Option<DateTime<Utc>>,
    pub last_modified: Option<DateTime<Utc>>,
    /// `<t:CalendarItemType>` element value, normalised. Defaults to
    /// `Single` when EWS omits it (e.g. older servers that don't
    /// honour the property request).
    pub item_type: Option<String>,
    /// Windows zone id from `<t:StartTimeZone>` (e.g. "Eastern Standard Time"),
    /// when requested + present. Translated to IANA for the start's zone of
    /// every timed event (`Event::tzid`), on which a series expands
    /// DST-correctly. `#[serde(default)]` so older persisted sync state loads
    /// without forcing a full re-sync.
    #[serde(default)]
    pub start_time_zone: Option<String>,
    /// Windows zone id from `<t:EndTimeZone>`, the end's zone of every timed
    /// event (`Event::end_tzid`). Exchange writes `tzone://Microsoft/Utc` here
    /// for an item created without a zone, while its start zone reads
    /// `Greenwich Standard Time` (decision 43b).
    /// `#[serde(default)]` so older persisted state loads; that state is
    /// drained again anyway (`api::ITEM_PARSER`).
    #[serde(default)]
    pub end_time_zone: Option<String>,
    /// The full definitions Exchange sends inside `<t:StartTimeZone>` and
    /// `<t:EndTimeZone>`, read for a zone the CLDR table does not know (a
    /// custom one such as `Customized Time Zone`, decision 232). `None` where
    /// the element carried only its id. `#[serde(default)]` so older
    /// persisted state loads; that state is drained again anyway
    /// (`api::ITEM_PARSER` 5).
    #[serde(default)]
    pub start_zone_definition: Option<crate::zone_definition::ZoneDefinition>,
    #[serde(default)]
    pub end_zone_definition: Option<crate::zone_definition::ZoneDefinition>,
    /// `<t:OriginalStart>` on an occurrence or exception read by itself (the
    /// occurrence probe): the slot of the series it fills, which stays put when
    /// an exception is moved. `None` elsewhere. `#[serde(default)]` so older
    /// persisted state loads.
    #[serde(default)]
    pub original_start: Option<DateTime<Utc>>,
    /// On a RecurringMaster row from `SyncFolderItems`, the
    /// `<t:Recurrence>` element parses to this. `None` on singles
    /// and on read paths that don't request the field (the legacy
    /// `FindItem + CalendarView` parser leaves this empty).
    pub recurrence: Option<EwsRecurrence>,
    /// `<t:DeletedOccurrences>` start datetimes on a RecurringMaster
    /// row — translates to EXDATE entries in
    /// `cal_core::EventRecurrence::exceptions` on the way down.
    /// `#[serde(default)]` so a future schema where this field
    /// is absent in older persisted state files loads cleanly
    /// instead of triggering a full re-sync.
    #[serde(default)]
    pub deleted_occurrence_starts: Vec<DateTime<Utc>>,
    /// `<t:ModifiedOccurrences>` on a RecurringMaster row — one
    /// entry per instance whose time was moved or content was
    /// edited server-side. The server inlines just the new
    /// time + original time + the override's item id; the
    /// override's actual subject/location would require a
    /// follow-up GetItem (deferred). The adapter currently
    /// EXDATEs out the original slot and emits a synthetic
    /// standalone event at the moved time, inheriting the
    /// master's content — gets the time right, may show stale
    /// title/location for the small minority of overrides that
    /// also edited the content fields.
    #[serde(default)]
    pub modified_occurrences: Vec<ModifiedOccurrence>,
    /// `<t:Organizer><t:Mailbox><t:EmailAddress>` — the meeting
    /// organizer's SMTP address. Populated only by the detail GetItem
    /// fan-out (the `SyncFolderItems`/`FindItem` shapes omit it).
    #[serde(default)]
    pub organizer: Option<String>,
    /// `<t:MyResponseType>` — the connected mailbox's own response, which is
    /// `Organizer` exactly when it organizes the item (decision 70a). Same
    /// detail-fetch caveat as `organizer`.
    #[serde(default)]
    pub my_response_type: Option<String>,
    /// `<t:UID>` — the appointment's iCalendar UID, which a series' occurrences
    /// share. Same detail-fetch caveat as `organizer`: only the master
    /// enrichment asks for it, and a changed occurrence takes its series'.
    #[serde(default)]
    pub uid: Option<String>,
    /// Aperio's marker of a meeting whose invitations the user sends as a
    /// file (`invites_by_file_field_uri`). Same detail-fetch caveat as
    /// `organizer`.
    #[serde(default)]
    pub invites_by_file: bool,
    /// `<t:RequiredAttendees>` + `<t:OptionalAttendees>` — the invitees
    /// with their `<t:ResponseType>`. Same detail-fetch caveat as
    /// `organizer`.
    #[serde(default)]
    pub attendees: Vec<EwsAttendee>,
    /// True once the per-item detail GetItem fan-out has populated
    /// this row's `body` (and, for masters, `recurrence`). The
    /// `SyncFolderItems` shape never carries `<t:Body>` or
    /// `<t:Recurrence>`, so a freshly Created/Updated row starts
    /// `false` and gets enriched once; the flag stops every
    /// subsequent sync from re-fetching the (often empty) body of
    /// every item. `#[serde(default)]` → persisted state files
    /// written before this field existed load as `false` and
    /// re-enrich once on the next launch.
    #[serde(default)]
    pub detail_fetched: bool,
}

/// One entry from a master row's `<t:ModifiedOccurrences>` list.
/// Carries the override's identity + new time slot + the original
/// time slot the override displaces.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModifiedOccurrence {
    /// The override's own ItemId — addressable directly for a
    /// future per-override GetItem fan-out.
    pub item_id: String,
    pub change_key: Option<String>,
    /// Where the override actually appears on the calendar.
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Which RRULE-generated slot the override displaces; we use
    /// this as the master's EXDATE so the expander skips the
    /// vacated slot.
    pub original_start: DateTime<Utc>,
    /// Whether this override is a CANCELLED occurrence: the organizer
    /// withdrew just this instance of the series. The inline
    /// `<t:ModifiedOccurrences>` shape carries no cancelled flag — this
    /// is filled by the per-override GetItem enrichment from the
    /// exception item's own `IsCancelled`/`AppointmentState`/subject
    /// (`resolve_cancelled`). `#[serde(default)]` so persisted state
    /// written before this field existed loads as `false`.
    #[serde(default)]
    pub cancelled: bool,
    /// The exception's OWN item, as its per-occurrence `GetItem` answered.
    ///
    /// A changed occurrence is an item of its own on the server, with its own
    /// subject, body, location, reminder and times. The enrichment used to
    /// read all of that and keep one boolean; the row then showed the SERIES'
    /// content under the occurrence's slot (decision 58a, measured in live
    /// round 5).
    ///
    /// `None` when that GetItem has not run, failed, or answered for another
    /// slot: the emitted row then inherits the series' content exactly as it
    /// always did, because a row with a guessed subject would be worse than a
    /// row with an inherited one. `#[serde(default)]` keeps persisted state
    /// written before this field existed loadable.
    #[serde(default)]
    pub own: Option<Box<ParsedItem>>,
}

/// One invitee from a CalendarItem's `RequiredAttendees` /
/// `OptionalAttendees` list. `response_type` is the raw EWS value
/// (`Accept`, `Decline`, `Tentative`, `Organizer`, `NoResponseReceived`,
/// `Unknown`), normalised to [`cal_core::AttendeeStatus`] in `to_event`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EwsAttendee {
    pub email: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub response_type: Option<String>,
}

/// Walk a `FindItemResponse` body and yield one `ParsedItem` per
/// `<t:CalendarItem>` block.
pub fn parse_find_item_response(xml: &str) -> EwsResult<Vec<ParsedItem>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut items = Vec::new();
    let mut inside_item = false;
    let mut current = ParsedItem::default();
    let mut text_target: Option<&'static str> = None;
    // EWS nests two distinct `Body` elements: the item's text body
    // (`<t:Body BodyType="HTML">…</t:Body>`) and the SOAP `<soap:Body>`
    // envelope. We only collect text when we're inside a CalendarItem,
    // which sidesteps the ambiguity.

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"calendaritem" {
                    inside_item = true;
                    current = ParsedItem::default();
                    continue;
                }
                if !inside_item {
                    continue;
                }
                match local.as_slice() {
                    b"itemid" => {
                        for a in e.attributes().flatten() {
                            let key = a.key.as_ref();
                            if key.eq_ignore_ascii_case(b"Id") {
                                current.item_id = String::from_utf8_lossy(&a.value).into_owned();
                            } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                                current.change_key =
                                    Some(String::from_utf8_lossy(&a.value).into_owned());
                            }
                        }
                    }
                    b"subject" => text_target = Some("subject"),
                    b"body" => text_target = Some("body"),
                    b"location" => text_target = Some("location"),
                    b"start" => text_target = Some("start"),
                    b"end" => text_target = Some("end"),
                    b"isalldayevent" => text_target = Some("all_day"),
                    b"isrecurring" => text_target = Some("recurring"),
                    b"iscancelled" => text_target = Some("cancelled"),
                    b"appointmentstate" => text_target = Some("appointment_state"),
                    b"reminderisset" => text_target = Some("reminder_on"),
                    b"reminderminutesbeforestart" => text_target = Some("reminder_mins"),
                    b"datetimecreated" => text_target = Some("created"),
                    b"lastmodifiedtime" => text_target = Some("modified"),
                    b"calendaritemtype" => text_target = Some("item_type"),
                    _ => {}
                }
            }
            Ok(XmlEvent::End(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"calendaritem" {
                    if !current.item_id.is_empty() {
                        items.push(std::mem::take(&mut current));
                    }
                    inside_item = false;
                    continue;
                }
                text_target = None;
            }
            Ok(XmlEvent::Text(t)) if text_target.is_some() => {
                let raw = match t.unescape() {
                    Ok(c) => c.to_string(),
                    Err(_) => continue,
                };
                let s = raw.trim();
                if s.is_empty() {
                    continue;
                }
                match text_target {
                    Some("subject") => current.subject.push_str(s),
                    Some("body") => {
                        let acc = current.body.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    Some("location") => {
                        let acc = current.location.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    Some("start") => current.start = parse_ews_datetime(s),
                    Some("end") => current.end = parse_ews_datetime(s),
                    Some("all_day") => {
                        current.is_all_day = s.eq_ignore_ascii_case("true");
                    }
                    Some("recurring") => {
                        current.is_recurring = s.eq_ignore_ascii_case("true");
                    }
                    Some("cancelled") => {
                        current.cancelled = s.eq_ignore_ascii_case("true");
                    }
                    Some("appointment_state") => {
                        current.appointment_state = s.parse::<i32>().ok();
                    }
                    Some("reminder_on") => {
                        current.reminder_is_set = s.eq_ignore_ascii_case("true");
                    }
                    Some("reminder_mins") => {
                        current.reminder_minutes_before_start = s.parse::<i64>().ok();
                    }
                    Some("created") => current.created = parse_ews_datetime(s),
                    Some("modified") => current.last_modified = parse_ews_datetime(s),
                    Some("item_type") => {
                        let acc = current.item_type.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!("xml parse: {err}")));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(items)
}

// ── SyncFolderItems response ───────────────────────────────────────────────

/// One change reported by `SyncFolderItems`. The server groups
/// per-item notifications under `<m:Changes>`:
///
/// ```xml
/// <m:Changes>
///   <t:Create><t:CalendarItem>…</t:CalendarItem></t:Create>
///   <t:Update><t:CalendarItem>…</t:CalendarItem></t:Update>
///   <t:Delete><t:ItemId Id="…"/></t:Delete>
///   <t:ReadFlagChange>…</t:ReadFlagChange>  (calendar items don't emit this)
/// </m:Changes>
/// ```
///
/// We map Create/Update to the same `ParsedItem` shape the
/// FindItem path produces so the downstream cal-core conversion
/// stays single-source. Delete carries only the item id — the
/// caller drops the corresponding row from its local cache.
#[derive(Debug, Clone)]
pub enum SyncChange {
    Create(ParsedItem),
    Update(ParsedItem),
    Delete(String),
}

/// Result of one `SyncFolderItems` round-trip. The caller stashes
/// `new_sync_state` for the next call and uses `includes_last` to
/// decide whether to keep paging.
#[derive(Debug, Clone)]
pub struct SyncFolderItemsResult {
    pub changes: Vec<SyncChange>,
    pub new_sync_state: String,
    pub includes_last: bool,
}

/// Walk a `SyncFolderItemsResponse` body. Returns one
/// `SyncFolderItemsResult` per call — the caller loops on
/// `includes_last == false` to drain the rest of the deltas with
/// the freshly-returned `new_sync_state`.
///
/// Field plumbing inside each `<t:CalendarItem>` mirrors
/// [`parse_find_item_response`] so the data shape stays uniform
/// across read paths. (The duplication is intentional — extracting
/// a shared walker would couple the two responses' state machines
/// without removing meaningful logic.)
pub fn parse_sync_folder_items_response(xml: &str) -> EwsResult<SyncFolderItemsResult> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut changes: Vec<SyncChange> = Vec::new();
    let mut new_sync_state = String::new();
    let mut includes_last = false;

    // Where in the response tree are we?
    //   - inside_change_kind: Some("create"|"update"|"delete") while
    //     we're inside a t:Create/t:Update/t:Delete block.
    //   - inside_item: true while inside a <t:CalendarItem> (Create
    //     and Update wrap one; Delete just carries an ItemId).
    //   - recurrence_walker: Some(_) while inside a <t:Recurrence>
    //     subtree. The walker accumulates pattern/range state; the
    //     outer End triggers finish + assignment to ParsedItem.
    //   - inside_deleted_occurrence: bumped on each
    //     <t:DeletedOccurrence> Start so the inner <t:Start> text
    //     routes to the right collection.
    let mut inside_change_kind: Option<&'static str> = None;
    let mut inside_item = false;
    let mut current = ParsedItem::default();
    let mut text_target: Option<&'static str> = None;
    let mut recurrence_walker: Option<RecurrenceWalker> = None;
    // `<t:StartTimeZone>` / `<t:EndTimeZone>` carry their Windows zone id and,
    // inside, the zone's full definition: a walker reads that subtree, as the
    // recurrence walker reads `<t:Recurrence>`. `true` for the start zone.
    let mut zone_walker: Option<(bool, crate::zone_definition::ZoneDefinitionWalker)> = None;
    let mut inside_deleted_occurrences = false;
    let mut inside_deleted_occurrence = false;
    // ModifiedOccurrences mirrors the DeletedOccurrences shape but
    // each child carries multiple fields (item_id, start, end,
    // original_start) — we accumulate into `current_override` and
    // push to the master on End.
    let mut inside_modified_occurrences = false;
    let mut inside_modified_occurrence = false;
    let mut current_override = ModifiedOccurrenceBuilder::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(event @ (XmlEvent::Start(_) | XmlEvent::Empty(_))) => {
                let empty = matches!(event, XmlEvent::Empty(_));
                let (XmlEvent::Start(e) | XmlEvent::Empty(e)) = event else {
                    unreachable!()
                };
                let local = e.local_name().as_ref().to_ascii_lowercase();
                // Recurrence subtree: route to the shared walker
                // instead of the outer item state machine, so the
                // pattern/range elements don't collide with
                // CalendarItem's `<t:Start>` / `<t:End>` text fields.
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_start(local.as_slice());
                    continue;
                }
                // A zone's definition subtree goes to its own walker.
                if let Some((_, walker)) = zone_walker.as_mut() {
                    walker.observe_start(local.as_slice(), &e, empty);
                    continue;
                }
                match local.as_slice() {
                    b"create" => inside_change_kind = Some("create"),
                    b"update" => inside_change_kind = Some("update"),
                    b"delete" => inside_change_kind = Some("delete"),
                    b"syncstate" => text_target = Some("sync_state"),
                    b"includeslastiteminrange" => {
                        text_target = Some("includes_last");
                    }
                    b"calendaritem" if inside_change_kind.is_some() => {
                        inside_item = true;
                        current = ParsedItem::default();
                    }
                    // Delete carries the ItemId directly under the
                    // wrapping `t:Delete`. Capture it as the change
                    // payload and emit on the End of the Delete block.
                    b"itemid" if inside_change_kind == Some("delete") => {
                        for a in e.attributes().flatten() {
                            if a.key.as_ref().eq_ignore_ascii_case(b"Id") {
                                current.item_id = String::from_utf8_lossy(&a.value).into_owned();
                            }
                        }
                    }
                    // `inside_modified_occurrence` is technically a
                    // SUBSET of `inside_item` — both are true while
                    // we're walking a master's override list. Guard
                    // this arm explicitly so the override's nested
                    // ItemId doesn't silently overwrite the
                    // master's. The override-specific arm sits
                    // below (with the same `inside_modified_occurrence`
                    // condition) and captures it correctly.
                    b"itemid" if inside_item && !inside_modified_occurrence => {
                        for a in e.attributes().flatten() {
                            let key = a.key.as_ref();
                            if key.eq_ignore_ascii_case(b"Id") {
                                current.item_id = String::from_utf8_lossy(&a.value).into_owned();
                            } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                                current.change_key =
                                    Some(String::from_utf8_lossy(&a.value).into_owned());
                            }
                        }
                    }
                    // Recurrence subtree start — hand off to the
                    // shared walker until matching End.
                    b"recurrence" if inside_item => {
                        recurrence_walker = Some(RecurrenceWalker::default());
                    }
                    // DeletedOccurrences block — each child carries
                    // a `<t:Start>` that we want to collect as an
                    // EXDATE. Track depth so the inner `<t:Start>`
                    // text doesn't accidentally rewrite the master's
                    // own start/end.
                    b"deletedoccurrences" if inside_item => {
                        inside_deleted_occurrences = true;
                    }
                    b"deletedoccurrence" if inside_deleted_occurrences => {
                        inside_deleted_occurrence = true;
                    }
                    b"modifiedoccurrences" if inside_item => {
                        inside_modified_occurrences = true;
                    }
                    b"occurrence" if inside_modified_occurrences => {
                        inside_modified_occurrence = true;
                        current_override = ModifiedOccurrenceBuilder::default();
                    }
                    // ItemId nested inside <t:Occurrence> carries the
                    // override's address. Capture it BEFORE the
                    // outer `b"itemid" if inside_item` arm — that
                    // arm would overwrite the master's id with the
                    // occurrence's id (catastrophic — every
                    // subsequent push targets the wrong row).
                    b"itemid" if inside_modified_occurrence => {
                        for a in e.attributes().flatten() {
                            let key = a.key.as_ref();
                            if key.eq_ignore_ascii_case(b"Id") {
                                current_override.item_id =
                                    String::from_utf8_lossy(&a.value).into_owned();
                            } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                                current_override.change_key =
                                    Some(String::from_utf8_lossy(&a.value).into_owned());
                            }
                        }
                    }
                    // Per-field text targets — only honoured while
                    // we're inside a CalendarItem block.
                    b"subject" if inside_item => text_target = Some("subject"),
                    b"body" if inside_item => text_target = Some("body"),
                    b"location" if inside_item => text_target = Some("location"),
                    b"start" if inside_deleted_occurrence => {
                        text_target = Some("deleted_occurrence_start");
                    }
                    b"start" if inside_modified_occurrence => {
                        text_target = Some("override_start");
                    }
                    b"end" if inside_modified_occurrence => {
                        text_target = Some("override_end");
                    }
                    b"originalstart" if inside_modified_occurrence => {
                        text_target = Some("override_original_start");
                    }
                    // An occurrence or exception read on its own: the slot it
                    // fills (see `ParsedItem::original_start`).
                    b"originalstart" if inside_item => text_target = Some("original_start"),
                    b"start" if inside_item => text_target = Some("start"),
                    b"end" if inside_item => text_target = Some("end"),
                    b"isalldayevent" if inside_item => {
                        text_target = Some("all_day");
                    }
                    b"isrecurring" if inside_item => {
                        text_target = Some("recurring");
                    }
                    b"iscancelled" if inside_item => {
                        text_target = Some("cancelled");
                    }
                    b"appointmentstate" if inside_item => {
                        text_target = Some("appointment_state");
                    }
                    b"reminderisset" if inside_item => {
                        text_target = Some("reminder_on");
                    }
                    b"reminderminutesbeforestart" if inside_item => {
                        text_target = Some("reminder_mins");
                    }
                    b"datetimecreated" if inside_item => {
                        text_target = Some("created");
                    }
                    b"lastmodifiedtime" if inside_item => {
                        text_target = Some("modified");
                    }
                    b"calendaritemtype" if inside_item => {
                        text_target = Some("item_type");
                    }
                    b"starttimezone" if inside_item => {
                        if !empty {
                            zone_walker = Some((
                                true,
                                crate::zone_definition::ZoneDefinitionWalker::default(),
                            ));
                        }
                        // Simple form: <t:StartTimeZone Id="Eastern Standard Time" .../>.
                        current.start_time_zone = crate::zone_definition::element_zone_id(&e);
                    }
                    // The end zone's own id, where Exchange marks a series
                    // created without a zone as `tzone://Microsoft/Utc`
                    // (decision 43b), and its own definition (decision 233).
                    b"endtimezone" if inside_item => {
                        current.end_time_zone = crate::zone_definition::element_zone_id(&e);
                        if !empty {
                            zone_walker = Some((
                                false,
                                crate::zone_definition::ZoneDefinitionWalker::default(),
                            ));
                        }
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::End(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                // Recurrence outer-end → finish walker, assign to
                // current ParsedItem (or drop with a Protocol error
                // if the subtree was malformed). We DON'T forward
                // this End to the walker — the walker handles
                // inner Ends only via observe_end_generic, which
                // we already routed in the bottom branch.
                if local.as_slice() == b"recurrence" {
                    if let Some(walker) = recurrence_walker.take() {
                        // Swallow `finish()` errors deliberately —
                        // unsupported shapes (Relative*) or malformed
                        // subtrees should only nuke THIS row's
                        // recurrence, not the whole sync drain.
                        // The row stays in the cache as a single
                        // event at its master start; the user can
                        // still see / dismiss it.
                        if let Ok(rec) = walker.finish() {
                            current.recurrence = Some(rec);
                        }
                    }
                    text_target = None;
                    continue;
                }
                // Inside the recurrence subtree all other Ends just
                // clear the walker's text target.
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_end_generic();
                    continue;
                }
                if let Some((_, walker)) = zone_walker.as_mut() {
                    if walker.observe_end(local.as_slice()) {
                        if let Some((is_start, walker)) = zone_walker.take() {
                            finish_zone(&mut current, is_start, walker);
                        }
                    }
                    text_target = None;
                    continue;
                }
                match local.as_slice() {
                    b"deletedoccurrences" => {
                        inside_deleted_occurrences = false;
                    }
                    b"deletedoccurrence" => {
                        inside_deleted_occurrence = false;
                    }
                    b"modifiedoccurrences" => {
                        inside_modified_occurrences = false;
                    }
                    b"occurrence" if inside_modified_occurrence => {
                        inside_modified_occurrence = false;
                        if let Some(o) = std::mem::take(&mut current_override).finish() {
                            current.modified_occurrences.push(o);
                        }
                    }
                    b"create" => {
                        if !current.item_id.is_empty() {
                            changes.push(SyncChange::Create(std::mem::take(&mut current)));
                        }
                        inside_change_kind = None;
                        inside_item = false;
                    }
                    b"update" => {
                        if !current.item_id.is_empty() {
                            changes.push(SyncChange::Update(std::mem::take(&mut current)));
                        }
                        inside_change_kind = None;
                        inside_item = false;
                    }
                    b"delete" => {
                        if !current.item_id.is_empty() {
                            let id = std::mem::take(&mut current.item_id);
                            current = ParsedItem::default();
                            changes.push(SyncChange::Delete(id));
                        }
                        inside_change_kind = None;
                    }
                    b"calendaritem" => {
                        // Item completes inside Create/Update — the
                        // wrapping End above is what actually emits
                        // the change.
                        inside_item = false;
                    }
                    _ => {}
                }
                text_target = None;
            }
            Ok(XmlEvent::Text(t)) => {
                let raw = match t.unescape() {
                    Ok(c) => c.to_string(),
                    Err(_) => continue,
                };
                let s = raw.trim();
                if s.is_empty() {
                    continue;
                }
                // Recurrence subtree text routes to the walker,
                // bypassing the outer item field map entirely.
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_text(s);
                    continue;
                }
                if let Some((_, walker)) = zone_walker.as_mut() {
                    walker.observe_text(s);
                    continue;
                }
                if text_target.is_none() {
                    continue;
                }
                match text_target {
                    Some("sync_state") => new_sync_state.push_str(s),
                    Some("includes_last") => {
                        includes_last = s.eq_ignore_ascii_case("true");
                    }
                    Some("subject") => current.subject.push_str(s),
                    Some("body") => {
                        let acc = current.body.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    Some("location") => {
                        let acc = current.location.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    Some("start") => current.start = parse_ews_datetime(s),
                    Some("end") => current.end = parse_ews_datetime(s),
                    Some("original_start") => current.original_start = parse_ews_datetime(s),
                    Some("deleted_occurrence_start") => {
                        if let Some(dt) = parse_ews_datetime(s) {
                            current.deleted_occurrence_starts.push(dt);
                        }
                    }
                    Some("override_start") => {
                        current_override.start = parse_ews_datetime(s);
                    }
                    Some("override_end") => {
                        current_override.end = parse_ews_datetime(s);
                    }
                    Some("override_original_start") => {
                        current_override.original_start = parse_ews_datetime(s);
                    }
                    Some("all_day") => {
                        current.is_all_day = s.eq_ignore_ascii_case("true");
                    }
                    Some("recurring") => {
                        current.is_recurring = s.eq_ignore_ascii_case("true");
                    }
                    Some("cancelled") => {
                        current.cancelled = s.eq_ignore_ascii_case("true");
                    }
                    Some("appointment_state") => {
                        current.appointment_state = s.parse::<i32>().ok();
                    }
                    Some("reminder_on") => {
                        current.reminder_is_set = s.eq_ignore_ascii_case("true");
                    }
                    Some("reminder_mins") => {
                        current.reminder_minutes_before_start = s.parse::<i64>().ok();
                    }
                    Some("created") => current.created = parse_ews_datetime(s),
                    Some("modified") => current.last_modified = parse_ews_datetime(s),
                    Some("item_type") => {
                        let acc = current.item_type.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!(
                    "SyncFolderItems xml parse: {err}"
                )));
            }
            _ => {}
        }
        buf.clear();
    }

    if new_sync_state.is_empty() {
        return Err(EwsError::Protocol(
            "SyncFolderItems response missing SyncState".into(),
        ));
    }

    Ok(SyncFolderItemsResult {
        changes,
        new_sync_state,
        includes_last,
    })
}

/// Result of one IdOnly `SyncFolderItems` probe page. The Tasks/Contacts
/// delta read only needs to know "did anything change?" and the fresh
/// cookie — not the item details — so this skips per-item parsing and
/// just counts the Create/Update/Delete wrappers.
#[derive(Debug, Clone)]
pub struct SyncProbe {
    /// Number of Create/Update/Delete changes on this page (ReadFlagChange
    /// — mail-only — is deliberately not counted).
    pub change_count: usize,
    pub new_sync_state: String,
    pub includes_last: bool,
}

/// Walk an IdOnly `SyncFolderItemsResponse` and report only the change
/// count + cookie + last-page flag. Item-type agnostic: it counts the
/// `<t:Create>` / `<t:Update>` / `<t:Delete>` wrappers without caring
/// whether they hold a Task, Contact or anything else, so the same probe
/// drives both the Tasks and Contacts delta paths.
pub fn parse_sync_folder_items_counts(xml: &str) -> EwsResult<SyncProbe> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut change_count = 0usize;
    let mut new_sync_state = String::new();
    let mut includes_last = false;
    let mut text_target: Option<&'static str> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                match local.as_slice() {
                    b"create" | b"update" | b"delete" => change_count += 1,
                    b"syncstate" => text_target = Some("sync_state"),
                    b"includeslastiteminrange" => text_target = Some("includes_last"),
                    _ => {}
                }
            }
            Ok(XmlEvent::End(_)) => text_target = None,
            Ok(XmlEvent::Text(t)) if text_target.is_some() => {
                let raw = match t.unescape() {
                    Ok(c) => c.to_string(),
                    Err(_) => continue,
                };
                let s = raw.trim();
                if s.is_empty() {
                    continue;
                }
                match text_target {
                    Some("sync_state") => new_sync_state.push_str(s),
                    Some("includes_last") => {
                        includes_last = s.eq_ignore_ascii_case("true");
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!(
                    "SyncFolderItems probe xml parse: {err}"
                )));
            }
            _ => {}
        }
        buf.clear();
    }

    if new_sync_state.is_empty() {
        return Err(EwsError::Protocol(
            "SyncFolderItems probe response missing SyncState".into(),
        ));
    }

    Ok(SyncProbe {
        change_count,
        new_sync_state,
        includes_last,
    })
}

// ── GetItem (recurrence enrichment) ──────────────────────────────────────
//
// `SyncFolderItems` honours most of `AdditionalProperties` but *drops*
// the complex calendar properties (`Recurrence`, `ModifiedOccurrences`,
// `DeletedOccurrences`) from the response regardless of what we ask
// for — a well-known EWS quirk. To pick those up we follow Outlook's
// own playbook: after each sync drain, do a batched `GetItem` against
// every RecurringMaster id and merge the recurrence shape back into
// the cached state.
//
// The walker below mirrors `parse_sync_folder_items_response`'s
// inner-item state machine (recurrence subtree + modified/deleted
// occurrence collection) but skips the Create/Update/Delete framing
// since GetItem just streams `<m:Items>/<t:CalendarItem>` blocks
// directly under each `<m:GetItemResponseMessage>`.

/// Walk a `GetItemResponse` body and yield one `ParsedItem` per
/// `<t:CalendarItem>` block. Designed for the recurrence-enrichment
/// fan-out — populates `recurrence`, `modified_occurrences`, and
/// `deleted_occurrence_starts` on every master in the batch.
///
/// The base CalendarItem fields (subject, start, end, …) come back
/// populated too because we always re-request the small set in
/// `get_calendar_items_with_recurrence`'s ItemShape; the caller
/// typically discards them and only keeps the recurrence fields.
pub fn parse_get_calendar_items_response(xml: &str) -> EwsResult<Vec<ParsedItem>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut items: Vec<ParsedItem> = Vec::new();
    let mut inside_item = false;
    let mut current = ParsedItem::default();
    let mut text_target: Option<&'static str> = None;
    let mut recurrence_walker: Option<RecurrenceWalker> = None;
    // `<t:StartTimeZone>` / `<t:EndTimeZone>` carry their Windows zone id and,
    // inside, the zone's full definition: a walker reads that subtree, as the
    // recurrence walker reads `<t:Recurrence>`. `true` for the start zone.
    let mut zone_walker: Option<(bool, crate::zone_definition::ZoneDefinitionWalker)> = None;
    let mut inside_deleted_occurrences = false;
    let mut inside_deleted_occurrence = false;
    let mut inside_modified_occurrences = false;
    let mut inside_modified_occurrence = false;
    let mut current_override = ModifiedOccurrenceBuilder::default();
    // Attendee / organizer subtree state.
    let mut inside_attendees = false;
    let mut inside_attendee = false;
    let mut inside_organizer = false;
    let mut inside_mailbox = false;
    let mut current_attendee = EwsAttendee::default();
    // Inside an `<t:ExtendedProperty>`, and whether its field is the
    // invitations-by-file marker.
    let mut inside_extended = false;
    let mut extended_is_marker = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(event @ (XmlEvent::Start(_) | XmlEvent::Empty(_))) => {
                let empty = matches!(event, XmlEvent::Empty(_));
                let (XmlEvent::Start(e) | XmlEvent::Empty(e)) = event else {
                    unreachable!()
                };
                let local = e.local_name().as_ref().to_ascii_lowercase();
                // Recurrence subtree gets routed to the shared walker
                // — same logic as in `parse_sync_folder_items_response`.
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_start(local.as_slice());
                    continue;
                }
                // A zone's definition subtree goes to its own walker.
                if let Some((_, walker)) = zone_walker.as_mut() {
                    walker.observe_start(local.as_slice(), &e, empty);
                    continue;
                }
                match local.as_slice() {
                    b"calendaritem" => {
                        inside_item = true;
                        current = ParsedItem::default();
                    }
                    // Master's ItemId. The `!inside_modified_occurrence`
                    // guard mirrors the SyncFolderItems parser — the
                    // override's nested ItemId must not clobber it.
                    b"itemid" if inside_item && !inside_modified_occurrence => {
                        for a in e.attributes().flatten() {
                            let key = a.key.as_ref();
                            if key.eq_ignore_ascii_case(b"Id") {
                                current.item_id = String::from_utf8_lossy(&a.value).into_owned();
                            } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                                current.change_key =
                                    Some(String::from_utf8_lossy(&a.value).into_owned());
                            }
                        }
                    }
                    b"recurrence" if inside_item => {
                        recurrence_walker = Some(RecurrenceWalker::default());
                    }
                    b"deletedoccurrences" if inside_item => {
                        inside_deleted_occurrences = true;
                    }
                    b"deletedoccurrence" if inside_deleted_occurrences => {
                        inside_deleted_occurrence = true;
                    }
                    b"modifiedoccurrences" if inside_item => {
                        inside_modified_occurrences = true;
                    }
                    b"occurrence" if inside_modified_occurrences => {
                        inside_modified_occurrence = true;
                        current_override = ModifiedOccurrenceBuilder::default();
                    }
                    b"itemid" if inside_modified_occurrence => {
                        for a in e.attributes().flatten() {
                            let key = a.key.as_ref();
                            if key.eq_ignore_ascii_case(b"Id") {
                                current_override.item_id =
                                    String::from_utf8_lossy(&a.value).into_owned();
                            } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                                current_override.change_key =
                                    Some(String::from_utf8_lossy(&a.value).into_owned());
                            }
                        }
                    }
                    b"subject" if inside_item => text_target = Some("subject"),
                    b"body" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("body");
                    }
                    // What an OCCURRENCE owns beside its times. The shape only
                    // began asking for these with decision 58a: an exception
                    // read here used to keep the series' location, reminder and
                    // all-day flag because nothing ever parsed its own.
                    b"location" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("location");
                    }
                    b"isalldayevent" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("all_day");
                    }
                    b"reminderisset" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("reminder_on");
                    }
                    b"reminderminutesbeforestart" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("reminder_mins");
                    }
                    b"datetimecreated" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("created");
                    }
                    b"lastmodifiedtime" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("modified");
                    }
                    b"start" if inside_deleted_occurrence => {
                        text_target = Some("deleted_occurrence_start");
                    }
                    b"start" if inside_modified_occurrence => {
                        text_target = Some("override_start");
                    }
                    b"end" if inside_modified_occurrence => {
                        text_target = Some("override_end");
                    }
                    b"originalstart" if inside_modified_occurrence => {
                        text_target = Some("override_original_start");
                    }
                    // An occurrence or exception read on its own: the slot it
                    // fills (see `ParsedItem::original_start`).
                    b"originalstart" if inside_item => text_target = Some("original_start"),
                    b"start" if inside_item => text_target = Some("start"),
                    b"end" if inside_item => text_target = Some("end"),
                    b"isrecurring" if inside_item => text_target = Some("recurring"),
                    b"iscancelled" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("cancelled");
                    }
                    b"appointmentstate" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("appointment_state");
                    }
                    b"calendaritemtype" if inside_item => text_target = Some("item_type"),
                    // Organizer + attendee subtree. The `Mailbox`
                    // (EmailAddress/Name) is shared by both, so the
                    // text targets are scoped by the enclosing flag.
                    b"organizer" if inside_item => inside_organizer = true,
                    b"myresponsetype" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("my_response_type");
                    }
                    b"uid" if inside_item && !inside_modified_occurrence => {
                        text_target = Some("uid");
                    }
                    b"extendedproperty" if inside_item && !inside_modified_occurrence => {
                        inside_extended = true;
                        extended_is_marker = false;
                    }
                    b"extendedfielduri" if inside_extended => {
                        extended_is_marker = names_invites_by_file(&e);
                    }
                    b"value" if inside_extended && extended_is_marker => {
                        text_target = Some("invites_by_file");
                    }
                    b"requiredattendees" | b"optionalattendees" if inside_item => {
                        inside_attendees = true;
                    }
                    b"attendee" if inside_attendees => {
                        inside_attendee = true;
                        current_attendee = EwsAttendee::default();
                    }
                    b"mailbox" if inside_attendee || inside_organizer => {
                        inside_mailbox = true;
                    }
                    b"emailaddress" if inside_mailbox && inside_attendee => {
                        text_target = Some("attendee_email");
                    }
                    b"emailaddress" if inside_mailbox && inside_organizer => {
                        text_target = Some("organizer_email");
                    }
                    b"name" if inside_mailbox && inside_attendee => {
                        text_target = Some("attendee_name");
                    }
                    b"responsetype" if inside_attendee => {
                        text_target = Some("attendee_response");
                    }
                    b"starttimezone" if inside_item => {
                        if !empty {
                            zone_walker = Some((
                                true,
                                crate::zone_definition::ZoneDefinitionWalker::default(),
                            ));
                        }
                        current.start_time_zone = crate::zone_definition::element_zone_id(&e);
                    }
                    // As in the sync parser: the end zone's own id and
                    // definition.
                    b"endtimezone" if inside_item => {
                        current.end_time_zone = crate::zone_definition::element_zone_id(&e);
                        if !empty {
                            zone_walker = Some((
                                false,
                                crate::zone_definition::ZoneDefinitionWalker::default(),
                            ));
                        }
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::End(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local.as_slice() == b"recurrence" {
                    if let Some(walker) = recurrence_walker.take() {
                        // Server occasionally hands back a malformed
                        // recurrence (e.g. an unsupported Relative*
                        // shape). Swallow the error so one bad master
                        // doesn't blow up the whole batch — the
                        // caller will just see `recurrence=None` for
                        // that row and render it as a single event.
                        if let Ok(rec) = walker.finish() {
                            current.recurrence = Some(rec);
                        }
                    }
                    text_target = None;
                    continue;
                }
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_end_generic();
                    continue;
                }
                if let Some((_, walker)) = zone_walker.as_mut() {
                    if walker.observe_end(local.as_slice()) {
                        if let Some((is_start, walker)) = zone_walker.take() {
                            finish_zone(&mut current, is_start, walker);
                        }
                    }
                    text_target = None;
                    continue;
                }
                match local.as_slice() {
                    b"deletedoccurrences" => inside_deleted_occurrences = false,
                    b"deletedoccurrence" => inside_deleted_occurrence = false,
                    b"modifiedoccurrences" => inside_modified_occurrences = false,
                    b"occurrence" if inside_modified_occurrence => {
                        inside_modified_occurrence = false;
                        if let Some(o) = std::mem::take(&mut current_override).finish() {
                            current.modified_occurrences.push(o);
                        }
                    }
                    b"attendee" if inside_attendee => {
                        inside_attendee = false;
                        if !current_attendee.email.trim().is_empty() {
                            current
                                .attendees
                                .push(std::mem::take(&mut current_attendee));
                        }
                    }
                    b"mailbox" => inside_mailbox = false,
                    b"requiredattendees" | b"optionalattendees" => inside_attendees = false,
                    b"organizer" => inside_organizer = false,
                    b"extendedproperty" => {
                        inside_extended = false;
                        extended_is_marker = false;
                    }
                    b"calendaritem" => {
                        if !current.item_id.is_empty() {
                            items.push(std::mem::take(&mut current));
                        }
                        inside_item = false;
                    }
                    _ => {}
                }
                text_target = None;
            }
            Ok(XmlEvent::Text(t)) => {
                let raw = match t.unescape() {
                    Ok(c) => c.to_string(),
                    Err(_) => continue,
                };
                let s = raw.trim();
                if s.is_empty() {
                    continue;
                }
                if let Some(walker) = recurrence_walker.as_mut() {
                    walker.observe_text(s);
                    continue;
                }
                if let Some((_, walker)) = zone_walker.as_mut() {
                    walker.observe_text(s);
                    continue;
                }
                if text_target.is_none() {
                    continue;
                }
                match text_target {
                    Some("attendee_email") => current_attendee.email.push_str(s),
                    Some("attendee_name") => {
                        current_attendee
                            .name
                            .get_or_insert_with(String::new)
                            .push_str(s);
                    }
                    Some("attendee_response") => {
                        current_attendee
                            .response_type
                            .get_or_insert_with(String::new)
                            .push_str(s);
                    }
                    Some("organizer_email") => {
                        current
                            .organizer
                            .get_or_insert_with(String::new)
                            .push_str(s);
                    }
                    Some("my_response_type") => {
                        current
                            .my_response_type
                            .get_or_insert_with(String::new)
                            .push_str(s);
                    }
                    Some("uid") => current.uid.get_or_insert_with(String::new).push_str(s),
                    Some("invites_by_file") => {
                        current.invites_by_file = s.eq_ignore_ascii_case("true");
                    }
                    Some("subject") => current.subject.push_str(s),
                    Some("body") => {
                        let acc = current.body.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    Some("start") => current.start = parse_ews_datetime(s),
                    Some("end") => current.end = parse_ews_datetime(s),
                    Some("original_start") => current.original_start = parse_ews_datetime(s),
                    Some("deleted_occurrence_start") => {
                        if let Some(dt) = parse_ews_datetime(s) {
                            current.deleted_occurrence_starts.push(dt);
                        }
                    }
                    Some("override_start") => {
                        current_override.start = parse_ews_datetime(s);
                    }
                    Some("override_end") => {
                        current_override.end = parse_ews_datetime(s);
                    }
                    Some("override_original_start") => {
                        current_override.original_start = parse_ews_datetime(s);
                    }
                    Some("recurring") => {
                        current.is_recurring = s.eq_ignore_ascii_case("true");
                    }
                    Some("cancelled") => {
                        current.cancelled = s.eq_ignore_ascii_case("true");
                    }
                    Some("appointment_state") => {
                        current.appointment_state = s.parse::<i32>().ok();
                    }
                    Some("location") => {
                        let acc = current.location.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    Some("all_day") => {
                        current.is_all_day = s.eq_ignore_ascii_case("true");
                    }
                    Some("reminder_on") => {
                        current.reminder_is_set = s.eq_ignore_ascii_case("true");
                    }
                    Some("reminder_mins") => {
                        current.reminder_minutes_before_start = s.parse::<i64>().ok();
                    }
                    Some("created") => current.created = parse_ews_datetime(s),
                    Some("modified") => current.last_modified = parse_ews_datetime(s),
                    Some("item_type") => {
                        let acc = current.item_type.get_or_insert_with(String::new);
                        acc.push_str(s);
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!("GetItem xml parse: {err}")));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(items)
}

/// EWS serialises timestamps as `YYYY-MM-DDTHH:MM:SSZ` (or
/// `YYYY-MM-DDTHH:MM:SS.fffZ`). Both parse cleanly through
/// `DateTime::parse_from_rfc3339`.
fn parse_ews_datetime(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// Parse a `GetUserAvailability` `CalendarEvent` timestamp.
///
/// Unlike the `Z`-suffixed timestamps the item read path sees,
/// availability times come back **naive** (no offset) — they're
/// expressed in the time zone the request supplied, which we pin to
/// UTC. We accept the rare `Z`-suffixed variant too, then fall back
/// to the naive `YYYY-MM-DDTHH:MM:SS` (optionally with fractional
/// seconds) form, treating it as UTC.
fn parse_availability_datetime(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc));
        }
    }
    None
}

/// Parse a `GetUserAvailabilityResponse` into one [`FreeBusy`] per
/// requested address.
///
/// EWS returns a `FreeBusyResponseArray` with one `FreeBusyResponse`
/// per mailbox **in request order** — the address itself is never
/// echoed back, so we map results to `emails` by position. Each
/// response carries a `FreeBusyView` whose `CalendarEventArray` lists
/// the mailbox's busy blocks (`StartTime`/`EndTime`/`BusyType`).
///
/// Tolerance is deliberate: a mailbox we aren't allowed to see (or
/// that doesn't resolve) comes back as a `ResponseMessage` tagged
/// `Error` with no `CalendarEventArray`. Rather than abort the whole
/// query, that mailbox simply yields an empty slot list — "availability
/// unknown" — matching the graceful-degradation contract the other
/// providers honour. Genuine transport faults are caught earlier by
/// the HTTP status check; this parser is fed the raw body without the
/// per-message fault check so partial results survive.
///
/// `BusyType` values `Free` and `NoData` are dropped; everything else
/// (`Busy`, `Tentative`, `OOF`, `WorkingElsewhere`) counts as a busy
/// slot.
pub fn parse_get_user_availability(xml: &str, emails: &[&str]) -> EwsResult<Vec<FreeBusy>> {
    // One slot list per requested mailbox, filled by position.
    let mut per_mailbox: Vec<Vec<FreeBusySlot>> = vec![Vec::new(); emails.len()];

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    // -1 until the first `<m:FreeBusyResponse>` bumps it to 0.
    let mut idx: isize = -1;
    let mut in_event = false;
    let mut start: Option<DateTime<Utc>> = None;
    let mut end: Option<DateTime<Utc>> = None;
    let mut busy_type = String::new();
    let mut text_target: Option<&'static str> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                match local.as_slice() {
                    b"freebusyresponse" => idx += 1,
                    b"calendarevent" => {
                        in_event = true;
                        start = None;
                        end = None;
                        busy_type.clear();
                    }
                    b"starttime" if in_event => text_target = Some("start"),
                    b"endtime" if in_event => text_target = Some("end"),
                    b"busytype" if in_event => text_target = Some("busy"),
                    _ => {}
                }
            }
            Ok(XmlEvent::Text(t)) => {
                if let Some(target) = text_target {
                    let s = t.unescape().map(|c| c.to_string()).unwrap_or_default();
                    match target {
                        "start" => start = parse_availability_datetime(&s),
                        "end" => end = parse_availability_datetime(&s),
                        "busy" => busy_type.push_str(s.trim()),
                        _ => {}
                    }
                }
            }
            Ok(XmlEvent::End(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                text_target = None;
                if local.as_slice() == b"calendarevent" {
                    in_event = false;
                    let busy = !matches!(busy_type.as_str(), "Free" | "NoData" | "");
                    if busy {
                        if let (Some(s), Some(en)) = (start, end) {
                            if idx >= 0 && (idx as usize) < per_mailbox.len() {
                                per_mailbox[idx as usize].push(FreeBusySlot { start: s, end: en });
                            }
                        }
                    }
                    start = None;
                    end = None;
                    busy_type.clear();
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => return Err(EwsError::Protocol(format!("xml parse: {err}"))),
            _ => {}
        }
        buf.clear();
    }

    Ok(emails
        .iter()
        .zip(per_mailbox)
        .map(|(email, slots)| FreeBusy {
            email: (*email).to_string(),
            slots,
        })
        .collect())
}

/// Translate a parsed item into a cal-core `Event`. The calendar id is
/// supplied by the caller (the API layer knows which folder we just
/// listed). Recurrence is left as `None` for now — EWS returns
/// `CalendarView` results already expanded, so each row is an
/// individual occurrence rather than a master + RRULE pair.
///
/// **Known gap (deferred):** every occurrence of a recurring series
/// currently arrives in cal-core as an independent single event
/// rather than as a master with an RRULE. The frontend's local
/// expander (`src/intl/recurrence.ts`) therefore never sees a
/// series and series-aware UX (chip, bulk edit, EXDATE skip) doesn't
/// fire on EWS.
///
/// Planned fix: switch the read path away from `FindItem` +
/// `CalendarView` (server-side expansion, no master visible) to
/// `SyncFolderItems` with a persisted sync-state cookie per folder
/// — what Outlook itself uses. A single delta-sync request returns
/// masters with `<t:Recurrence>` inline, plus their
/// `ModifiedOccurrences` (exception overrides) and
/// `DeletedOccurrences` (EXDATEs), with no GetItem fan-out. Local
/// expansion via the existing rrule.js path matches the
/// CalDAV/iCal behaviour. Tracked as its own iteration — needs a
/// sync-state cache, an EWS-Recurrence → RRULE parser (inverse of
/// `rrule_to_ews_recurrence`), and exception/EXDATE handling.
pub fn to_event(item: ParsedItem, calendar_id: &str) -> EwsResult<Event> {
    let start = item
        .start
        .ok_or_else(|| EwsError::Protocol("CalendarItem missing Start".into()))?;
    let end = item
        .end
        .ok_or_else(|| EwsError::Protocol("CalendarItem missing End".into()))?;
    // All-day boundaries re-anchor at LOCAL midnight of their calendar day,
    // read in the item's own zone (the app-internal convention; see
    // all_day_anchor).
    let (day_zone, end_zone) = if item.is_all_day {
        (all_day_zone(&item), all_day_end_zone(&item))
    } else {
        (None, None)
    };
    let (start, end) = if item.is_all_day {
        (
            all_day_anchor(start, day_zone.as_ref()),
            all_day_anchor(end, end_zone.as_ref()),
        )
    } else {
        (start, end)
    };

    // Resolve cancelled up front, before `item`'s Vec/Option fields are moved
    // out into the Event below (attendees/organizer takes leave `item` partially
    // moved, which would block a later `&item` borrow).
    let cancelled = resolve_cancelled(&item);

    // Prefix the id with the CalendarItemType so writes know how to
    // route — series-wide ops resolve the master from an Occurrence
    // id via a lazy GetItem; the EXDATE path stays on the raw row.
    let kind = item
        .item_type
        .as_deref()
        .map(EventIdKind::from_calendar_item_type)
        .unwrap_or(EventIdKind::Single);
    let id = encode_event_id(kind, &item.item_id, item.change_key.as_deref());

    let reminders = if item.reminder_is_set {
        let minutes = item.reminder_minutes_before_start.unwrap_or(15);
        vec![Reminder {
            kind: ReminderKind::Relative {
                minutes_before: minutes,
            },
            sound: None,
        }]
    } else {
        Vec::new()
    };

    // Two paths produce ParsedItem today:
    //
    //  - Legacy FindItem+CalendarView (parse_find_item_response):
    //    `is_recurring=true` means "this row is one expanded
    //    occurrence". The master's RRULE isn't visible here, so we
    //    fall through with `recurrence = None`.
    //  - SyncFolderItems (parse_sync_folder_items_response): rows
    //    with `is_recurring=true` are masters carrying their
    //    `<t:Recurrence>` element, which the parser already shaped
    //    into `item.recurrence`. We translate it to a cal_core
    //    RRULE + EXDATE list so the frontend expander handles the
    //    series exactly like CalDAV/iCal.
    // Both zones of an event with times, each edge on its own
    // (DESIGN-event-time-zone.md, T3). An all-day event has none (T2), and an
    // item typed as an occurrence or a changed one none: Exchange keeps no
    // zone of an occurrence's own (E11), and a changed occurrence's row takes
    // its series' zones in `override_event` (4e, P3). A series repeats on its
    // start's zone.
    let (tzid, end_tzid) = if item.is_all_day || kind.is_occurrence_like() {
        (None, None)
    } else {
        event_zones(&item, start, || iana_time_zone::get_timezone().ok())
    };
    let recurrence: Option<EventRecurrence> = item.recurrence.as_ref().map(|r| {
        // Each modified occurrence DISPLACES the RRULE slot at
        // `original_start`; the moved instance is emitted as a
        // standalone event by the caller (refresh_and_read_events).
        // We add the original slot to the EXDATE list so the
        // expander doesn't double-render — once at the original
        // (wrong) time and once at the moved time.
        let mut exceptions: Vec<DateTime<Utc>> = Vec::with_capacity(
            item.deleted_occurrence_starts.len() + item.modified_occurrences.len(),
        );
        // For an all-day master, `start`/`end` above are re-anchored to LOCAL
        // midnight, but `deleted_occurrence_starts` / `original_start` arrive as
        // raw "some-zone midnight" instants. The frontend expander anchors the
        // series on the re-anchored `start` and matches EXDATEs by exact instant,
        // so un-anchored exceptions miss on any non-UTC device → the vacated slot
        // isn't suppressed and renders alongside its override (a duplicate row).
        // Anchor the exceptions the same way so they line up with the grid.
        let anchor = |dt: DateTime<Utc>| {
            if item.is_all_day {
                all_day_anchor(dt, day_zone.as_ref())
            } else {
                dt
            }
        };
        exceptions.extend(item.deleted_occurrence_starts.iter().map(|d| anchor(*d)));
        for o in &item.modified_occurrences {
            exceptions.push(anchor(o.original_start));
        }
        EventRecurrence {
            rrule: spelled_end(r.to_rrule(), &r.range, start, item.is_all_day, tzid),
            exceptions,
        }
    });

    // Attendees → editable flat list ("Name <email>" / bare) + RSVP state,
    // without the organizer (decision 67a). Exchange lists the organizer as a
    // row whose ResponseType is "Organizer" — for an appointment made in
    // Outlook, as the only row — and says through MyResponseType whether the
    // connected mailbox organizes the item (decision 70a). "Unknown" says
    // nothing, so it counts as no answer.
    let organized_by_me = item
        .my_response_type
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty() && *r != "Unknown")
        .map(|r| r == "Organizer");
    let people = cal_core::attendee::people_from_read(
        item.organizer,
        organized_by_me,
        item.attendees.into_iter().map(|a| {
            let status = a
                .response_type
                .as_deref()
                .map(ews_response_type)
                .unwrap_or_default();
            cal_core::attendee::ReadAttendee {
                is_organizer: a.response_type.as_deref().map(str::trim) == Some("Organizer"),
                email: a.email,
                name: a.name,
                status,
            }
        }),
    );

    // Aperio's marker: a meeting whose invitations the user sends as a file.
    // Nothing else on the item says so — `IsMeeting` is false for any
    // appointment saved without sending (X1). Read as the item holds it, guests
    // or not, so an update compares with what is stored; the surfaces ask for
    // guests themselves.
    let invites_by_file = item.invites_by_file;
    Ok(Event {
        original_left_in: None,
        keep_attendees: false,
        keep_fields: Vec::new(),
        clear_attendees: false,
        clear_recurrence: false,
        clear_zone: false,
        clear_end_zone: false,
        zone_changed: false,
        end_zone_changed: false,
        zones_read_only: false,
        organized_elsewhere: people.organized_elsewhere,
        send_invitations: false,
        truncate_tail_overrides: false,
        accepts_exception_loss: false,
        occurrence_shift_minutes: None,
        deletions_not_restored: Vec::new(),
        id,
        calendar_id: calendar_id.to_string(),
        title: item.subject,
        description: item.body,
        location: item.location,
        start,
        end,
        all_day: item.is_all_day,
        recurrence,
        tzid: tzid.map(str::to_string),
        end_tzid: end_tzid.map(str::to_string),
        color_label: None,
        // EWS has no native COLOR; per-event colors are host-local overrides.
        color_hex: None,
        reminders,
        sound: None,
        attendees: people.attendees,
        created_at: item.created.unwrap_or_else(Utc::now),
        updated_at: item.last_modified.unwrap_or_else(Utc::now),
        etag: item.change_key,
        organizer: people.organizer,
        attendee_responses: people.attendee_responses,
        cancelled,
        scheduling_silenced: false,
        invites_by_file,
        ical_uid: item
            .uid
            .map(|uid| uid.trim().to_string())
            .filter(|uid| !uid.is_empty()),
    })
}

/// A series' rule with its `EndDate` spelled as the end of that day on the
/// series' clock (READ_RULE 7, DESIGN-series-time-zone.md 107b):
/// `cal_core::until_through`, so no reader needs the 105a guard for it.
///
/// [`EwsRecurrence::to_rrule`] spells an `EndDate` D as `DT235959Z`. On a
/// zone's clock that text reads as a cut wherever the second after it is the
/// series' time of day: west of UTC at 24:00 less the zone's offset (New York
/// 19:00, 20:00 in summer; Los Angeles 16:00, 17:00), east of UTC at the
/// hour UTC's midnight falls on (Berlin 01:00 in winter, 02:00 in summer).
/// There the end is respelled as the last instant of D on the series' clock
/// (`…T045959Z` in New York, `…T225959Z` of D in Berlin), which every reader
/// counts through D. Everywhere else, and for an all-day series, a series
/// without a zone, a count or no end, the rule stays as built.
fn spelled_end(
    rrule: String,
    range: &EwsRecurrenceRange,
    start: DateTime<Utc>,
    all_day: bool,
    tzid: Option<&str>,
) -> String {
    let EwsRecurrenceRange::EndDate { end } = range else {
        return rrule;
    };
    if all_day || tzid.is_none() {
        return rrule;
    }
    let Ok(day) = chrono::NaiveDate::parse_from_str(range_date(end), "%Y-%m-%d") else {
        return rrule;
    };
    cal_core::with_until(
        &rrule,
        &cal_core::rule_until_text(cal_core::until_through(day, &rrule, start, false, tzid)),
    )
}

/// Whether a parsed calendar item is cancelled, from the two authoritative EWS
/// signals: the `IsCancelled` flag and the `asfCanceled` (0x4) bit in
/// `AppointmentState`. Shared by `to_event` (whole meetings) and the
/// occurrence-exception enrichment (a single cancelled occurrence of a recurring
/// series — the organizer cancelled just that instance, which arrives as a
/// cancelled exception item; the mailbox auto-processing that records the
/// cancellation sets `IsCancelled` on that exception just as on a whole meeting).
///
/// We deliberately do NOT infer cancellation from a localized "Canceled:" /
/// "Abgesagt:" subject prefix. Exchange's auto-processing that prepends that
/// prefix is the same that flips `IsCancelled`, so the prefix never catches a
/// cancellation the flags miss — it would only ever FALSE-positive on a
/// user-authored title like "Abgesagt: Vertretung klären", wrongly dimming a
/// live meeting and suppressing its reminders.
pub(crate) fn resolve_cancelled(item: &ParsedItem) -> bool {
    let state_cancelled = item
        .appointment_state
        .map(|s| s & 0x4 != 0)
        .unwrap_or(false);
    item.cancelled || state_cancelled
}

/// Map EWS `<t:ResponseType>` to the normalised RSVP enum. `Organizer`
/// (the organizer's own row) reads as an implicit acceptance;
/// `Unknown` / `NoResponseReceived` are "no reply yet".
fn ews_response_type(s: &str) -> AttendeeStatus {
    match s {
        "Accept" => AttendeeStatus::Accepted,
        "Decline" => AttendeeStatus::Declined,
        "Tentative" => AttendeeStatus::Tentative,
        "Organizer" => AttendeeStatus::Accepted,
        _ => AttendeeStatus::NeedsAction,
    }
}

// ── Write side ──────────────────────────────────────────────────────────
//
// The write paths build SOAP request bodies field-by-field rather
// than serialising a single struct, because EWS's update-shape is
// asymmetric: each field changed becomes its own
// `<t:SetItemField>` block with the FieldURI repeated inside a
// stub `<t:CalendarItem>`. We render those blocks into raw strings
// here and let `soap::update_calendar_item` wrap them in an envelope.

use cal_core::{named_clock, NewEvent};

use crate::soap::escape_xml;

/// Build the `<t:CalendarItem>` body that goes inside a `CreateItem`
/// envelope. Mirrors the shape of a CalendarView response row but
/// only the fields Aperio actually supports on the write side.
///
/// Reminders: EWS models a single relative reminder per item, so
/// we pull the first `Relative` entry and ignore the rest. Aperio's
/// UI already enforces a single reminder per event today, so the
/// "ignore the rest" branch is mostly defensive.
///
/// Recurrence: translated by [`rrule_to_ews_recurrence`]; an error
/// in the RRULE bubbles out as a Protocol error so the user gets a
/// clear "this rule isn't supported by EWS" message rather than a
/// silently-non-recurring event.
pub fn new_event_to_calendar_item_xml(event: &NewEvent) -> EwsResult<String> {
    new_event_to_calendar_item_xml_on(event, None)
}

/// [`new_event_to_calendar_item_xml`] for a server whose known Windows zone
/// ids are `server_zones` (decision 41a); `None` when they are unknown.
pub fn new_event_to_calendar_item_xml_on(
    event: &NewEvent,
    server_zones: Option<&ServerTimeZones>,
) -> EwsResult<String> {
    new_event_to_calendar_item_xml_in(event, server_zones, &Local)
}

/// [`new_event_to_calendar_item_xml_on`] on a given device clock, so tests can
/// pin one: an all-day boundary is the device's day.
pub(crate) fn new_event_to_calendar_item_xml_in<D: TimeZone>(
    event: &NewEvent,
    server_zones: Option<&ServerTimeZones>,
    device: &D,
) -> EwsResult<String> {
    // The zones are looked up once: the start's decides the rule's first day
    // as well as what is written, and a zone Exchange cannot store refuses
    // the create of a series and falls away from a single.
    let zones = created_zones(event, server_zones)?;
    let written = zones.ids.map(|(start, _)| start);
    let mut out = String::new();
    out.push_str("        <t:CalendarItem>\n");
    out.push_str(&format!(
        "          <t:Subject>{}</t:Subject>\n",
        escape_xml(&event.title)
    ));
    if let Some(desc) = event.description.as_deref().filter(|s| !s.is_empty()) {
        out.push_str(&format!(
            "          <t:Body BodyType=\"Text\">{}</t:Body>\n",
            escape_xml(desc)
        ));
    }
    // Single relative reminder, if any. EWS requires both fields
    // (`ReminderIsSet=true` *and* `ReminderMinutesBeforeStart`) or
    // it ignores the value silently.
    let reminder_minutes = first_relative_reminder_minutes(&event.reminders);
    if let Some(minutes) = reminder_minutes {
        out.push_str("          <t:ReminderIsSet>true</t:ReminderIsSet>\n");
        out.push_str(&format!(
            "          <t:ReminderMinutesBeforeStart>{minutes}</t:ReminderMinutesBeforeStart>\n",
        ));
    } else {
        out.push_str("          <t:ReminderIsSet>false</t:ReminderIsSet>\n");
    }
    // A meeting whose invitations the user sends as a file carries Aperio's
    // marker. An item field, so its place is after the reminder and before
    // the calendar fields.
    if event.invites_by_file && !event.attendees.is_empty() {
        out.push_str("          ");
        out.push_str(&invites_by_file_property_xml());
        out.push('\n');
    }
    // An imported appointment keeps its file's UID (I4); Exchange keeps one
    // given on create (live round ICS, ICS-6). Its place is the first of the
    // calendar fields, before Start.
    if let Some(uid) = event
        .uid_to_keep
        .as_deref()
        .map(str::trim)
        .filter(|uid| !uid.is_empty())
    {
        out.push_str(&format!("          <t:UID>{}</t:UID>\n", escape_xml(uid)));
    }
    // An all-day event goes out as UTC midnights of the device's days: Aperio
    // creates it without a zone, so Exchange stores it in UTC
    // ([`all_day_boundary`] in UTC). Timed events write the instant verbatim.
    let (wire_start, wire_end) = if event.all_day {
        let utc = DayZone::Tz(cal_core::Zone::UTC);
        (
            all_day_boundary(event.start, Some(&utc), device)?,
            all_day_boundary(event.end, Some(&utc), device)?,
        )
    } else {
        (event.start, event.end)
    };
    out.push_str(&format!(
        "          <t:Start>{}</t:Start>\n",
        format_ews_datetime(wire_start)
    ));
    out.push_str(&format!(
        "          <t:End>{}</t:End>\n",
        format_ews_datetime(wire_end)
    ));
    if event.all_day {
        out.push_str("          <t:IsAllDayEvent>true</t:IsAllDayEvent>\n");
    }
    if let Some(location) = event.location.as_deref().filter(|s| !s.is_empty()) {
        out.push_str(&format!(
            "          <t:Location>{}</t:Location>\n",
            escape_xml(location)
        ));
    }
    // Attendees are written whenever present (turning the item into a
    // meeting) regardless of the send flag — whether Exchange EMAILS them is
    // controlled separately by the CreateItem `SendMeetingInvitations`
    // disposition. `RequiredAttendees` must precede `Recurrence` in the EWS
    // CalendarItem element order.
    out.push_str(&required_attendees_xml(&event.attendees));
    if let Some(rec) = &event.recurrence {
        let clock = written_clock(event.all_day, event.series_zone(), written);
        let first_day = rule_first_day(event.start, event.all_day, clock.as_ref(), device);
        // Aperio creates a series in UTC where it writes no zone, so its end
        // is counted on UTC's clock there.
        let end_clock =
            clock.or_else(|| (!event.all_day).then_some(DayZone::Tz(cal_core::Zone::UTC)));
        let rec_xml = rrule_to_ews_recurrence_ending(
            &rec.rrule,
            first_day,
            end_date_on(
                &rec.rrule,
                event.start,
                event.all_day,
                end_clock.as_ref(),
                false,
            )?,
        )?;
        out.push_str("          ");
        out.push_str(&rec_xml);
        out.push('\n');
    }
    // Each edge's zone as a Windows id (DESIGN-event-time-zone.md, T4, 3d); a
    // series expands on its start's clock server-side. Per the EWS
    // CalendarItemType element order, StartTimeZone/EndTimeZone follow
    // <t:Recurrence>.
    if let Some((start, end)) = zones.ids {
        out.push_str(&format!(
            "          <t:StartTimeZone Id=\"{}\"/>\n",
            escape_xml(start)
        ));
        out.push_str(&format!(
            "          <t:EndTimeZone Id=\"{}\"/>\n",
            escape_xml(end)
        ));
    }
    out.push_str("        </t:CalendarItem>");
    Ok(out)
}

/// Exchange's own UTC zone, written for an edge without a zone beside one with
/// a zone (DESIGN-event-time-zone.md, T4), and where a zone is taken away
/// (decision 99a). The read side takes it for no zone.
const UTC_WINDOWS_ZONE: &str = "UTC";

/// What Exchange gets for one edge's stored zone, by `windows_tz`'s rule. An
/// all-day item writes none (the core's `written_zone`, decision 46a):
/// Exchange would move it to the zone's midnights and stretch it over more
/// days.
fn edge_zone_write(
    all_day: bool,
    zone: Option<&str>,
    server_zones: Option<&ServerTimeZones>,
) -> crate::windows_tz::WindowsZoneWrite {
    let tzid = cal_core::written_zone(zone, all_day);
    crate::windows_tz::windows_zone_for(tzid, server_zones)
}

/// The zones a create writes (DESIGN-event-time-zone.md, T4, 3d).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CreatedZones {
    /// The Windows ids of `StartTimeZone` and `EndTimeZone`; `None` writes
    /// neither (26a).
    pub(crate) ids: Option<(&'static str, &'static str)>,
    /// The event's zones as created ([`Event::tzid`], [`Event::end_tzid`]),
    /// for the row a create returns: none where a zone fell away or went out
    /// as `UTC`, the other edge's where an edge took it.
    pub(crate) tzid: Option<String>,
    pub(crate) end_tzid: Option<String>,
}

/// The zones a create writes, each edge its own ([`CreatedZones`]).
///
/// - A zone Exchange cannot store, here or on this server, refuses the create
///   of a series by name, at its start (98a: written without it, the series
///   would slide by the zone's daylight saving) and at its end (3d, D4); it
///   falls away from a single, with a log line (F3).
/// - Neither edge with a zone: none is written (26a).
/// - An edge without a zone beside one with a zone goes out as Exchange's own
///   `UTC` (T4). A server that does not list `UTC` refuses that at a series'
///   start; elsewhere the edge takes the other edge's zone, with a log line.
pub(crate) fn created_zones(
    event: &NewEvent,
    server_zones: Option<&ServerTimeZones>,
) -> EwsResult<CreatedZones> {
    use crate::windows_tz::WindowsZoneWrite;
    use microsoft_zones::Edge;
    let repeats = event.recurrence.is_some();
    let edge_of = |zone: Option<&str>, edge: Edge| -> EwsResult<Option<(&'static str, String)>> {
        match edge_zone_write(event.all_day, zone, server_zones) {
            WindowsZoneWrite::Id(id) => Ok(zone.map(|zone| (id, zone.to_string()))),
            WindowsZoneWrite::NoZone => Ok(None),
            WindowsZoneWrite::NotStorable { zone, reason } if repeats => {
                Err(EwsError::Protocol(reason.refusal(zone)))
            }
            WindowsZoneWrite::NotStorable { zone, reason } => {
                tracing::warn!(
                    target: "adapter_ews::zones",
                    ?edge,
                    zone,
                    reason = reason.token(),
                    "a zone Exchange cannot store falls away from a single",
                );
                Ok(None)
            }
        }
    };
    let start = edge_of(event.tzid.as_deref(), Edge::Start)?;
    let end = edge_of(event.end_tzid.as_deref(), Edge::End)?;
    if start.is_none() && end.is_none() {
        return Ok(CreatedZones::default());
    }
    let utc_listed =
        server_zones.is_none_or(|known| known.is_empty() || known.knows(UTC_WINDOWS_ZONE));
    let fill = |own: &Option<(&'static str, String)>,
                other: &Option<(&'static str, String)>,
                edge: Edge|
     -> EwsResult<(&'static str, Option<String>)> {
        match (own, other) {
            (Some((id, zone)), _) => Ok((id, Some(zone.clone()))),
            (None, _) if utc_listed => Ok((UTC_WINDOWS_ZONE, None)),
            (None, _) if repeats && edge == Edge::Start => Err(EwsError::Protocol(
                crate::windows_tz::NotStorable::NotOnServer {
                    windows: UTC_WINDOWS_ZONE,
                }
                .refusal("UTC"),
            )),
            (None, Some((id, zone))) => {
                tracing::warn!(
                    target: "adapter_ews::zones",
                    ?edge,
                    zone = zone.as_str(),
                    "this server does not list `UTC`; the edge without a zone takes the other edge's",
                );
                Ok((id, Some(zone.clone())))
            }
            (None, None) => Ok((UTC_WINDOWS_ZONE, None)),
        }
    };
    let (start_id, tzid) = fill(&start, &end, Edge::Start)?;
    let (end_id, end_tzid) = fill(&end, &start, Edge::End)?;
    Ok(CreatedZones {
        ids: Some((start_id, end_id)),
        tzid,
        end_tzid,
    })
}

/// One edge's zone after an update: the edit's, unless the edit takes away a
/// zone the server holds there without the host's proof that the user removed
/// it (`unproven`; DESIGN-event-time-zone.md, 3d, D1), then the server's. The
/// outer `None` where that is unknown: there is no server copy to keep it
/// from.
fn edge_after_update<'a>(
    edit: Option<&'a str>,
    server: Option<Option<&'a str>>,
    unproven: bool,
) -> Option<Option<&'a str>> {
    if !unproven || named_clock(edit).is_some() {
        return Some(edit);
    }
    match server {
        Some(server) if named_clock(server).is_some() => Some(server),
        Some(_) => Some(edit),
        None => None,
    }
}

/// The Windows ids an update writes at the two edges, `(start, end)`, or
/// `None` where it writes no zone (DESIGN-event-time-zone.md, T4, 3d).
/// `zones` are the edges' zones after the update ([`edge_after_update`]; an
/// unknown one writes none), `server` the server's copy, `stored` the zones
/// Exchange stores the copy's edges in, `repeats` whether the item is a series
/// after it, `needs_proof` whether an edge without a zone stands on the host's
/// proof (3d, D1) rather than on a series that stays one (99a).
///
/// - An all-day item gets none (46a).
/// - A zone Exchange cannot store: where the server already holds it at that
///   edge, in its own form (an id this server does not list, a definition,
///   232, or tzdata's own name, 236), the pair stays as the server holds it; a
///   series refuses the update by name, at its start (98a) and at its end (3d,
///   D4); a single keeps the server's zone at that edge, `UTC` where the server
///   stores it so, with a log line (F3). An edge the server stores in a form
///   Aperio cannot name keeps the pair as the server holds it.
/// - Neither edge with a zone: none, unless the server's copy has one, which is
///   then taken away as Exchange's own `UTC` at both edges (99a): an update
///   that names no zone leaves the old one standing (live round 1, B3).
///   Without the copy, both edges reach here only on the host's proof
///   ([`edge_after_update`], 3d, D1), and are taken away the same way.
/// - One edge without a zone: `UTC` there (T4). A server that does not list
///   `UTC` refuses that at a series' start (99a); elsewhere the edge keeps the
///   server's zone, else takes the other edge's, with a log line.
fn zone_pair_for_update(
    zones: (Option<Option<&str>>, Option<Option<&str>>),
    server: Option<&Event>,
    stored: &StoredZones,
    all_day: bool,
    repeats: bool,
    needs_proof: bool,
    server_zones: Option<&ServerTimeZones>,
) -> EwsResult<Option<(&'static str, &'static str)>> {
    use crate::windows_tz::WindowsZoneWrite;
    use microsoft_zones::Edge;
    enum EdgeId {
        Id(&'static str),
        NoZone,
        Held,
    }
    let (Some(start), Some(end)) = zones else {
        return Ok(None);
    };
    if all_day {
        return Ok(None);
    }
    let servers = |edge: Edge| {
        server.map(|server| match edge {
            Edge::Start => server.tzid.as_deref(),
            Edge::End => server.end_tzid.as_deref(),
        })
    };
    let stored_as_utc = |edge: Edge| {
        let stored = match edge {
            Edge::Start => stored.start.as_ref(),
            Edge::End => stored.end.as_ref(),
        };
        stored == Some(&DayZone::Tz(cal_core::Zone::UTC))
    };
    let id_of = |zone: Option<&str>| match edge_zone_write(false, zone, server_zones) {
        WindowsZoneWrite::Id(id) => EdgeId::Id(id),
        WindowsZoneWrite::NoZone => EdgeId::NoZone,
        WindowsZoneWrite::NotStorable { .. } => EdgeId::Held,
    };
    let edge_id = |zone: Option<&str>, edge: Edge| -> EwsResult<EdgeId> {
        let WindowsZoneWrite::NotStorable { zone, reason } =
            edge_zone_write(false, zone, server_zones)
        else {
            return Ok(id_of(zone));
        };
        let held = servers(edge);
        if held.is_some_and(|held| named_clock(held) == Some(zone)) {
            return Ok(EdgeId::Held);
        }
        if repeats {
            return Err(EwsError::Protocol(reason.refusal(zone)));
        }
        tracing::warn!(
            target: "adapter_ews::zones",
            ?edge,
            zone,
            reason = reason.token(),
            "a zone Exchange cannot store does not go out; the edge keeps the server's",
        );
        Ok(match held {
            Some(held) if named_clock(held).is_some() => id_of(held),
            // Stored as `UTC`: the edge stays without a zone.
            Some(None) if stored_as_utc(edge) => EdgeId::NoZone,
            _ => EdgeId::Held,
        })
    };
    let start_id = edge_id(start, Edge::Start)?;
    let end_id = edge_id(end, Edge::End)?;
    let (start_id, end_id) = match (start_id, end_id) {
        (EdgeId::Held, _) | (_, EdgeId::Held) => {
            tracing::debug!(
                target: "adapter_ews::zones",
                "an edge Exchange holds in its own form keeps the pair as it is",
            );
            return Ok(None);
        }
        (EdgeId::NoZone, EdgeId::NoZone) => {
            let taken_away = match server {
                Some(server) => {
                    named_clock(server.tzid.as_deref()).is_some()
                        || named_clock(server.end_tzid.as_deref()).is_some()
                }
                None => needs_proof,
            };
            if !taken_away {
                return Ok(None);
            }
            (None, None)
        }
        (EdgeId::Id(start), EdgeId::NoZone) => (Some(start), None),
        (EdgeId::NoZone, EdgeId::Id(end)) => (None, Some(end)),
        (EdgeId::Id(start), EdgeId::Id(end)) => (Some(start), Some(end)),
    };
    let utc_listed =
        server_zones.is_none_or(|known| known.is_empty() || known.knows(UTC_WINDOWS_ZONE));
    let fill = |own: Option<&'static str>,
                other: Option<&'static str>,
                edge: Edge|
     -> EwsResult<Option<&'static str>> {
        if let Some(id) = own {
            return Ok(Some(id));
        }
        if utc_listed {
            return Ok(Some(UTC_WINDOWS_ZONE));
        }
        if repeats && edge == Edge::Start {
            return Err(EwsError::Protocol(
                crate::windows_tz::NotStorable::NotOnServer {
                    windows: UTC_WINDOWS_ZONE,
                }
                .refusal("UTC"),
            ));
        }
        let kept = match servers(edge).flatten().map(Some).map(id_of) {
            Some(EdgeId::Id(id)) => Some(id),
            _ => other,
        };
        tracing::warn!(
            target: "adapter_ews::zones",
            ?edge,
            kept,
            "this server does not list `UTC`; the edge without a zone keeps the server's, else the other edge's",
        );
        Ok(kept)
    };
    let start = fill(start_id, end_id, Edge::Start)?;
    let end = fill(end_id, start_id, Edge::End)?;
    Ok(start.zip(end))
}

/// Render the `<t:RequiredAttendees>` block for a CalendarItem from Aperio's
/// flat attendee list (`"Name <email>"` or bare email). Returns an empty
/// string when there are no usable entries, so callers can splice it in
/// unconditionally. EWS is order-sensitive: inside `<t:CalendarItem>` this
/// belongs after `Location` and before `Recurrence`.
pub(crate) fn required_attendees_xml(attendees: &[String]) -> String {
    let mut inner = String::new();
    for entry in attendees {
        let (name, email) = cal_core::attendee::parse(entry);
        if email.is_empty() {
            continue;
        }
        inner.push_str("            <t:Attendee>\n              <t:Mailbox>\n");
        if let Some(name) = name {
            inner.push_str(&format!(
                "                <t:Name>{}</t:Name>\n",
                escape_xml(&name)
            ));
        }
        inner.push_str(&format!(
            "                <t:EmailAddress>{}</t:EmailAddress>\n",
            escape_xml(&email)
        ));
        inner.push_str("              </t:Mailbox>\n            </t:Attendee>\n");
    }
    if inner.is_empty() {
        return String::new();
    }
    format!("          <t:RequiredAttendees>\n{inner}          </t:RequiredAttendees>\n")
}

/// Build the `<t:Updates>` body that goes inside an `UpdateItem`
/// envelope's `<t:ItemChange>`. Returns `(set_fields, delete_fields)`
/// — every field that has a value becomes a `<t:SetItemField>`, and
/// every field that was set on the previous version but is now empty
/// becomes a `<t:DeleteItemField>` so EWS clears it server-side.
///
/// For a single item or a series head; an exception takes
/// [`event_to_update_field_xml_on`] with [`EventIdKind::Exception`].
pub fn event_to_update_field_xml(event: &Event) -> EwsResult<(String, String)> {
    event_to_update_field_xml_on(event, None, None, EventIdKind::Single)
}

/// [`event_to_update_field_xml`] for a server whose known Windows zone ids are
/// `server_zones` (decision 41a); `None` when they are unknown. `target` is the
/// kind of item the update is written to, as `resolve_write_target` found it.
///
/// `before` is the PROVIDER's current copy, read at write time
/// (`api::read_before`). With it, only the fields whose value differs from that
/// copy are written (decision 58a): an update used to set every field it had,
/// so a save that moved an occurrence by an hour also wrote back its title, its
/// body and its reminder, and a save that changed nothing still went out.
///
/// That comparison alone is TWO-way, edit against server: it cannot tell a
/// field the user changed from one this device holds stale. The third side is
/// the copy the editor opened (decision 106): the host marks the fields the
/// edit left as that copy has them ([`Event::keep_fields`]), and those are not
/// written — the provider's value, whatever it is now, stays — with one
/// exception: a kept rule that must go along with a start this update writes.
/// With `before`, that is the server's rule and zone, rebuilt on that start.
/// Without it the server's rule is unknown, and this device's goes along, as
/// in #89's blind write: another device's COUNT, UNTIL or zone can then go.
///
/// Without `before`, every field not kept is written, and so is a kept rule
/// whose slot is written; a zone the edit takes away without the host's
/// proof is not (3d, D1): that edge is unknown, and no zone goes out. With
/// `before`, what is emitted is a SUBSET of what the same event emits
/// without — never a superset, and never another value — except that a kept
/// rule and its zone are the server's own, written with a slot that takes
/// them along even where the edit has no rule (an all-day series given a
/// time always takes its rule, M7), so is a slot written only because the
/// zone moves the clock (decision 240), a zone and a rule written over a slot
/// the edit keeps are read from that kept slot: its all-day flag (a timed
/// server item gets its zone, an all-day one none, 46a) and its first day, a
/// series switched to no zone writes Exchange's own `UTC` (99a), and only the
/// copy knows the zone an edge holds (3d): an edge the edit empties without
/// the proof, or whose zone it keeps (106), takes the server's, and the pair,
/// the insurance pair too (D3), can then go out where a write without the
/// copy sends none. So a field the COMPARISON suppresses is one whose value
/// the server already has; a field `keep_fields` suppresses may differ from
/// the server's, on purpose.
///
/// It takes every item as stored in UTC, as Aperio creates them, on this
/// device's clock: the production path, `api::update_event`, calls
/// `event_to_update_field_xml_in` with the zones the copy is stored in.
pub fn event_to_update_field_xml_on(
    event: &Event,
    before: Option<&Event>,
    server_zones: Option<&ServerTimeZones>,
    target: EventIdKind,
) -> EwsResult<(String, String)> {
    event_to_update_field_xml_in(
        event,
        before,
        &StoredZones::utc(),
        server_zones,
        target,
        &Local,
    )
}

/// [`event_to_update_field_xml_on`] for an item Exchange stores in `stored`
/// (read with `before`, `api::read_before`), on a given device clock.
///
/// An all-day slot goes out as midnights in the stored zones (decision 47a,
/// each boundary in its own, 233), refused where one is unknown (237). A
/// written zone goes first, and where it names another clock than the stored
/// one the slot follows it (240); an all-day item given a time writes its
/// timed slot ahead of the zone as well, and its rule after (the zone-first
/// live test, M7). A series' rule starts on its first day as
/// Exchange will read it: the device's day for an all-day series, the stored
/// start zone's day for a timed one (234), the written zone's day where the
/// clock moves, a stored zone that is unknown or a missing copy included
/// (241), UTC where none is known; and it is written only when that changes
/// what goes on the wire.
pub(crate) fn event_to_update_field_xml_in<D: TimeZone>(
    event: &Event,
    before: Option<&Event>,
    stored: &StoredZones,
    server_zones: Option<&ServerTimeZones>,
    target: EventIdKind,
    device: &D,
) -> EwsResult<(String, String)> {
    plan_update_in(event, before, stored, server_zones, target, device)
        .map(|plan| (plan.set, plan.del))
}

/// An update as [`plan_update_in`] builds it: the fields it sets and deletes,
/// and what it writes again that makes Exchange drop the series' changed and
/// deleted occurrences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdatePlan {
    pub(crate) set: String,
    pub(crate) del: String,
    /// `Some` when the update writes a series' start and end at new instants,
    /// the clock of its start's zone or its pattern again: Exchange then drops
    /// every changed and deleted occurrence of it (the zone-first live test,
    /// L3a, M3, M6; round 6, P1, P2), or its end's zone where Exchange
    /// stores the edges in a form no round measured (an edge Aperio cannot
    /// name, only defines or stores as UTC, or an end with no zone of its
    /// own). `None` for anything else — its range, its end's zone alone
    /// where both edges are named (live round F7, B8, C1 to C4) —,
    /// for an exception, for a copy that is no series or one that is
    /// unknown, and for an edit that ends the series (decisions 243-253).
    pub(crate) rewrite: Option<cal_core::SeriesRewrite>,
    /// Where the series' deleted occurrences stand once the update has
    /// written it again, so they can be deleted again (decision 253).
    pub(crate) placement: Placement,
    /// The first start the update writes, as it goes on the wire; `None`
    /// where it writes no slot.
    pub(crate) written_start: Option<DateTime<Utc>>,
    /// Whether the series is all-day once the update has landed, and the
    /// clock it is stored on then: where a deleted occurrence stands is read
    /// on them when the series cannot be read again.
    pub(crate) written_all_day: bool,
    pub(crate) written_clock: Option<DayZone>,
    /// Whether the item repeats once the update has landed, where the update
    /// writes its rule (`Some(true)`) or deletes it (`Some(false)`); `None`
    /// where the rule is left as it was.
    pub(crate) recurs: Option<bool>,
}

/// Where a deleted occurrence of a series stands after an update that made
/// Exchange bring it back (decision 253).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placement {
    /// Every occurrence moved as the first one did, the same distance on the
    /// series' clock: a move, a zone switch, a rule shifted with its start
    /// (`cal_core::shift_series`), with or without a week start that changes
    /// no day. An occurrence keeps its place in the pattern, which is how
    /// Exchange numbers them (round 6, R1-R3).
    Shifted,
    /// The pattern changed under the same slot: a deleted occurrence stands
    /// where it stood, if the new pattern has it at all.
    Same,
    /// No deleted occurrence can be placed: the pattern changed together with
    /// the slot, `cal_core::shift_series` would not shift the rule, a clock
    /// the move is read on cannot be read, or the change is no rewrite.
    Unknown,
}

/// The pattern part of a built Exchange rule: everything before its range
/// (`NumberedRecurrence`, `EndDateRecurrence`, `NoEndRecurrence`). How many
/// times and until when a series runs is its range, and changing that keeps
/// its changed and deleted occurrences (the zone-first live test, M5; round 8,
/// U1-U3; round 9, V1 and V2, cuts by UNTIL and by COUNT); the pattern is the
/// frequency, the days and the interval it repeats on, and a new one drops
/// them (round 6, P1, P2).
fn pattern_of(rule_xml: &str) -> &str {
    [
        "<t:NumberedRecurrence",
        "<t:EndDateRecurrence",
        "<t:NoEndRecurrence",
    ]
    .iter()
    .filter_map(|range| rule_xml.find(range))
    .min()
    .map_or(rule_xml, |at| &rule_xml[..at])
}

/// A rule as Exchange keeps it, to tell whether an edit changes it: its parts
/// in one order, and each `BY…` list as the set it is — the editor puts a
/// weekday ticked off and on again last, and Exchange keeps the days as a set
/// ([`rrule_byday_to_ews_days`]). Text the parts do not hold stays as it is.
fn rule_as_kept(rrule: &str) -> String {
    let body = rrule.trim();
    let body = body.strip_prefix("RRULE:").unwrap_or(body);
    let mut parts: Vec<String> = body
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let Some((key, value)) = part.split_once('=') else {
                return part.to_string();
            };
            let key = key.trim().to_ascii_uppercase();
            let mut values: Vec<String> = value
                .split(',')
                .map(|v| v.trim().to_ascii_uppercase())
                .collect();
            if key.starts_with("BY") {
                values.sort();
                values.dedup();
            }
            format!("{key}={}", values.join(","))
        })
        .collect();
    parts.sort();
    parts.join(";")
}

/// [`pattern_of`] without its `FirstDayOfWeek` where `rrule`'s week start
/// changes no day it repeats on from `day`
/// (`cal_core::series_shift::week_start_matters`): every other Tuesday from a
/// Tuesday, or weekly with weeks from Sunday, is the same series whichever
/// day its weeks begin on.
fn pattern_on_its_days(rule_xml: &str, rrule: &str, day: chrono::NaiveDate) -> String {
    let pattern = pattern_of(rule_xml);
    if cal_core::series_shift::week_start_matters(rrule, day) {
        return pattern.to_string();
    }
    const CLOSE: &str = "</t:FirstDayOfWeek>";
    match (pattern.find("<t:FirstDayOfWeek>"), pattern.find(CLOSE)) {
        (Some(open), Some(close)) if open < close => {
            format!("{}{}", &pattern[..open], &pattern[close + CLOSE.len()..])
        }
        _ => pattern.to_string(),
    }
}

/// [`event_to_update_field_xml_in`], with what the update rewrites.
pub(crate) fn plan_update_in<D: TimeZone>(
    event: &Event,
    before: Option<&Event>,
    stored: &StoredZones,
    server_zones: Option<&ServerTimeZones>,
    target: EventIdKind,
    device: &D,
) -> EwsResult<UpdatePlan> {
    let mut set = String::new();
    let mut del = String::new();

    // `None` means "no copy to compare with": then everything the edit did not
    // leave alone is written.
    let changed = before.map(|b| cal_core::event_diff::changed_fields(event, b));
    // Decision 106: a field the edit left exactly as the editor opened it is
    // the provider's. Where the provider's value differs from this device's,
    // that difference is somebody else's change — another device, or an
    // occurrence's own content under a row that inherited the series' — and
    // writing the stale copy back would undo it. The host marks these fields
    // (`Event::keep_fields`); an empty list means nothing is known.
    let may = |field: EventField| !event.keep_fields.contains(&field);
    let touches = |field: EventField| {
        may(field)
            && changed
                .as_ref()
                .is_none_or(|fields| fields.contains(&field))
    };
    // A series' zone is part of its rule as Exchange writes it: a change to
    // either is a change to the rule, and a rule is kept only with its zone.
    let may_rule = may(EventField::Recurrence) || may(EventField::Zone);
    let touches_rule = may_rule
        && changed.as_ref().is_none_or(|fields| {
            fields.contains(&EventField::Recurrence) || fields.contains(&EventField::Zone)
        });

    if touches(EventField::Title) {
        push_set_string(&mut set, "item:Subject", "Subject", &event.title);
    }
    // Body is SET when present, but NEVER deleted. `SyncFolderItems`
    // doesn't return `<t:Body>`, so the description is loaded lazily
    // via the GetItem enrichment fan-out — and the grid drag-move
    // path edits the cached row directly. If enrichment hasn't run
    // (or the server genuinely has no body), `description` is None,
    // and emitting `DeleteItemField item:Body` would wipe the real
    // server-side description on every such edit. Only push a Set
    // when we actually have a body to write; a deliberate "clear the
    // description" therefore doesn't propagate to EWS (acceptable —
    // far better than silent data loss).
    if touches(EventField::Description) {
        if let Some(desc) = event.description.as_deref().filter(|s| !s.is_empty()) {
            push_set_body(&mut set, desc);
        }
    }
    // The location is the second half of the round-5 defect: an unchanged one
    // was written back on every save, and an absent one was DELETED on every
    // save — including the save of an occurrence that never had one of its own.
    if touches(EventField::Location) {
        match event.location.as_deref().filter(|s| !s.is_empty()) {
            Some(loc) => {
                push_set_string(&mut set, "calendar:Location", "Location", loc);
            }
            None => {
                del.push_str(delete_item_field_xml("calendar:Location").as_str());
            }
        }
    }
    // Whether the start this update would put on the server is not the one
    // already there. Without a copy to compare with, it may be.
    let start_moves = before.is_none_or(|b| b.start != event.start);
    // Whether the edit changes the series' rule as an update writes it: the
    // rule as Exchange keeps it (`rule_as_kept`) or its zone. Its exceptions
    // are not part of that — an update never writes them, a deleted or
    // changed occurrence is an item of its own — so
    // a copy that differs from the server's only in them, as a stale one does
    // once another occurrence was deleted, changes no rule here and opens
    // neither the zone nor the slot below (the sixth check of the zone PR: a
    // title-only save from such a copy was refused under 245).
    fn written_rule_of(ev: &Event) -> Option<(String, Option<&str>)> {
        ev.recurrence
            .as_ref()
            .map(|rec| (rule_as_kept(&rec.rrule), ev.tzid.as_deref()))
    }
    let rule_changed = touches_rule
        && before.is_none_or(|server| written_rule_of(event) != written_rule_of(server));
    // The slot is ONE fact, written as one group: `all_day_boundary`
    // rewrites both boundaries from `all_day`, and Exchange validates a Start
    // against the End it has stored. Writing one of the three without the
    // others is how a whole update faults, or how a stored instant is silently
    // re-read. Predictable beats minimal.
    //
    // A rule the user changed is built from the edit's start (below), so it
    // brings the slot along when that start is not the server's — a kept start
    // another device has since moved. Otherwise the new rule's first day and
    // the server's start would name different days.
    let slot_changed = touches(EventField::Start)
        || touches(EventField::End)
        || touches(EventField::AllDay)
        || (rule_changed && event.recurrence.is_some() && start_moves);

    // A KEPT rule is the server's (decision 106): when the slot takes it along,
    // the server's rule is rebuilt on the start being written, never this
    // device's copy of it, which may be stale — another device's COUNT or
    // UNTIL would go. Its zone with it (`may_rule`). And a server copy
    // without a rule stays without one.
    let rule_of: &Event = match before {
        Some(server) if !may_rule => server,
        _ => event,
    };
    // The slot the server holds after this update: the edit's where the slot
    // changes, the server's where it does not — then it is not written, or is
    // written only because the clock moves, and a boundary another device has
    // since moved and this edit kept is not put back (decision 106). The zone
    // and the rule are read from it, so they agree with what the server keeps.
    let landed: &Event = match before {
        Some(server) if !slot_changed => server,
        _ => event,
    };
    // The zones the update leaves at the two edges (DESIGN-event-time-zone.md,
    // T4, 3d). The start's comes from the same copy as the rule (`rule_of`), as
    // a series repeats on it; the end's is the edit's unless the edit left it
    // alone, then the server's (decision 106). Where the edit left both alone
    // and a rule change takes the edit's start zone with it while the server
    // now holds another start, the end comes from the edit too: an end from
    // the server beside it would mix two copies, as when another device
    // changed the zones meanwhile. Beside the server's own start the server's
    // end stays, even where this device's copy holds another.
    let repeats = rule_of.recurrence.is_some();
    let end_zone = match before {
        Some(server)
            if !may(EventField::EndZone)
                && !may(EventField::Zone)
                && named_clock(rule_of.tzid.as_deref()) != named_clock(server.tzid.as_deref()) =>
        {
            rule_of.end_tzid.as_deref()
        }
        Some(server) if !may(EventField::EndZone) => server.end_tzid.as_deref(),
        _ => event.end_tzid.as_deref(),
    };
    // A zone the edit takes away goes out only on the host's proof that the
    // user removed it (`Event::clear_zone`, `Event::clear_end_zone`; 3d, D1): a
    // copy read before the reader named zones carries none either, and
    // Exchange keeps a zone an update does not name. A series that stays one
    // needs no proof (99a): its zone was always read.
    let needs_proof = !(target == EventIdKind::RecurringMaster && repeats);
    let start_zone = edge_after_update(
        rule_of.tzid.as_deref(),
        before.map(|server| server.tzid.as_deref()),
        needs_proof && !event.clear_zone,
    );
    let end_zone = edge_after_update(
        end_zone,
        before.map(|server| server.end_tzid.as_deref()),
        needs_proof && !event.clear_end_zone,
    );
    // Whether the zones change, compared as the clocks they run. Without the
    // server's copy they may, wherever the host did not mark them left alone
    // (decision 106): a title saved blind writes no zone.
    let zones_change = match before {
        Some(server) => {
            named_clock(start_zone.flatten()) != named_clock(server.tzid.as_deref())
                || named_clock(end_zone.flatten()) != named_clock(server.end_tzid.as_deref())
        }
        None => may(EventField::Zone) || may(EventField::EndZone),
    };
    // The zones ride along where the slot or the all-day flag is written, as
    // insurance for the claim that a server-side edit can drop a zone
    // (measured for an all-day single, DESIGN-series-time-zone.md round 3;
    // 3d, D3; a timed single keeps its zone through a move without one, and
    // the insurance is harmless: live round F7, Z9, B10); the all-day flag
    // read is the one the server keeps after this update (`landed`), and an
    // all-day item never gets a zone (46a).
    // Never over an edge Exchange stores in a form Aperio cannot name (an id
    // it cannot read): only where each edge has a zone or is stored as UTC. A
    // start Exchange defines in full keeps its definition while the clocks
    // stay (279, `keeps_its_definition` below). A series' rule change writes
    // them as before: a rule and its zone go together.
    let utc = DayZone::Tz(cal_core::Zone::UTC);
    let named_or_utc = |zone: Option<Option<&str>>, stored: Option<&DayZone>| {
        named_clock(zone.flatten()).is_some() || stored == Some(&utc)
    };
    let insurance = (slot_changed || touches(EventField::AllDay))
        && named_or_utc(start_zone, stored.start.as_ref())
        && named_or_utc(end_zone, stored.end.as_ref());
    let rule_rides = rule_changed && repeats;
    // Never on an occurrence or a changed one: Exchange keeps no zone of an
    // occurrence's own (E11), and this gate stays closed (P3). The views hand
    // an expanded occurrence its series' zones, the reader gives a changed
    // one's row its series' zones too (4e), and the editors send them back
    // (4b): this gate keeps them off the wire.
    let pair = if !target.is_occurrence_like() && (rule_rides || zones_change || insurance) {
        zone_pair_for_update(
            (start_zone, end_zone),
            before,
            stored,
            landed.all_day,
            repeats,
            needs_proof,
            server_zones,
        )?
    } else {
        None
    };
    // A pair that is the server's own goes out only as insurance or with a
    // series' rule: a zone that fell back to the server's (one Exchange
    // cannot store, a server without `UTC`) changes nothing.
    let servers_pair = |server: &Event| {
        let id = |zone: Option<&str>| match edge_zone_write(false, zone, server_zones) {
            crate::windows_tz::WindowsZoneWrite::Id(id) => Some(id),
            crate::windows_tz::WindowsZoneWrite::NoZone => Some(UTC_WINDOWS_ZONE),
            crate::windows_tz::WindowsZoneWrite::NotStorable { .. } => None,
        };
        id(server.tzid.as_deref()).zip(id(server.end_tzid.as_deref()))
    };
    let pair = pair.filter(|ids| {
        insurance || rule_rides || before.is_none_or(|server| Some(*ids) != servers_pair(server))
    });
    // An item whose start zone Exchange defines in full (232) reads as the
    // zone that runs that clock, and keeps its zones while the zones written
    // would run the same clocks, each edge its own (Toni, 2026-11-09; 279):
    // the clock does not change, and to Exchange an id in place of the
    // definition is a new zone, which may drop a series' exceptions
    // (unmeasured for this case, 245).
    let end_changes = before.is_some_and(|server| {
        named_clock(end_zone.flatten()) != named_clock(server.end_tzid.as_deref())
    });
    let pair = pair.filter(|(start, end)| {
        !keeps_its_definition(stored, start, end, end_changes, landed.start)
    });
    let zone_written = pair.is_some();
    // An update that writes a NEW zone keeps the item's stored wall clock and
    // relabels it in that zone, so the item moves by the offset (live round 1,
    // B2; the 8a live test, step 9). The zones therefore go first, and when
    // the clock an edge's zone names is not the one Exchange stores that edge
    // on — compared as the read side maps an id, so W. Europe and a stored
    // `Europe/Berlin` are the same clock (decision 240) — the slot follows them
    // even where it did not change, putting the instants the server keeps
    // (`landed`, decision 106) on the new clocks. A stored zone Aperio cannot
    // read counts as another clock. The rule is written on the start's.
    let new_clock = pair.and_then(|(start, _)| boundary_zone(Some(start), None));
    let end_clock = pair.and_then(|(_, end)| boundary_zone(Some(end), None));
    let start_clock_moves =
        zone_written && (new_clock.is_none() || new_clock.as_ref() != stored.start.as_ref());
    let end_clock_moves =
        zone_written && (end_clock.is_none() || end_clock.as_ref() != stored.end.as_ref());
    let clock_moves = start_clock_moves || end_clock_moves;
    // An all-day item given a time of day (the zone-first live test): a zone
    // written first onto an all-day daily series makes Exchange put its days
    // on the new zone's midnights, two days long, and refuse the whole update
    // (`ErrorOccurrenceTimeSpanTooBig`, L2). So the flag and the timed slot go
    // first, then the zone, then the slot again on the zone's clock, then the
    // rule (M7, M8). The rule always: without it Exchange moves the range's
    // StartDate, read from the all-day day stored in UTC, a day later (M1, M2).
    let leaves_all_day = zone_written && before.is_some_and(|b| b.all_day) && !landed.all_day;
    let mut written_start = None;
    if slot_changed || clock_moves {
        // A slot written only because the clock moves is the server's.
        let slot = landed;
        // An all-day boundary is midnight of its day in the zone Exchange
        // stores it in (47a, 233); a timed one is its instant.
        let (wire_start, wire_end) = if slot.all_day {
            (
                all_day_boundary(slot.start, stored.start.as_ref(), device)?,
                all_day_boundary(slot.end, stored.end.as_ref(), device)?,
            )
        } else {
            (slot.start, slot.end)
        };
        push_set_datetime(&mut set, "calendar:Start", "Start", wire_start);
        written_start = Some(wire_start);
        push_set_datetime(&mut set, "calendar:End", "End", wire_end);
        // Leaving all-day, the flag went ahead of the zone, once, as measured.
        if !leaves_all_day {
            push_set_bool(
                &mut set,
                "calendar:IsAllDayEvent",
                "IsAllDayEvent",
                slot.all_day,
            );
        }
    }

    if touches(EventField::Reminders) {
        let reminder_minutes = first_relative_reminder_minutes(&event.reminders);
        push_set_bool(
            &mut set,
            "item:ReminderIsSet",
            "ReminderIsSet",
            reminder_minutes.is_some(),
        );
        if let Some(minutes) = reminder_minutes {
            // ReminderMinutesBeforeStart is an integer field, not a string.
            push_set_raw(
                &mut set,
                "item:ReminderMinutesBeforeStart",
                "ReminderMinutesBeforeStart",
                &minutes.to_string(),
            );
        }
    }
    // NB: when there's no reminder we DON'T `DeleteItemField`
    // ReminderMinutesBeforeStart. EWS refuses that delete with
    // `ErrorInvalidPropertyDelete` — the property always carries a
    // value server-side (a default), so it isn't deletable. Setting
    // `ReminderIsSet=false` above is the canonical way to turn a
    // reminder off; the stale minutes value is then ignored by the
    // server and by Outlook. (Deleting it was the cause of the
    // "Die Löschaktion wird für diese Eigenschaft nicht unterstützt"
    // failure when editing a recurring series.)

    // Attendees: SET when present (stored as a meeting). An empty list alone
    // emits no DeleteItemField, so an edit that never touched the attendee
    // list cannot mass-uninvite. Whether attendees are EMAILED is governed by
    // the envelope's SendMeetingInvitationsOrCancellations.
    // Not at all when the edit left the invitees alone (decision 71a): the list
    // on the server keeps what Aperio does not show, the organizer's own row.
    // Cleared, both collections the read merges, only when the host says the
    // edit removed every invitee it had read (decision 74a).
    let attendees_xml = if event.keep_attendees {
        String::new()
    } else {
        required_attendees_xml(&event.attendees)
    };
    if !attendees_xml.is_empty() {
        set.push_str(&format!(
            "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"calendar:RequiredAttendees\"/>\n              <t:CalendarItem>\n{attendees_xml}              </t:CalendarItem>\n            </t:SetItemField>\n"
        ));
    } else if event.clear_attendees && !event.keep_attendees {
        del.push_str(delete_item_field_xml("calendar:RequiredAttendees").as_str());
        del.push_str(delete_item_field_xml("calendar:OptionalAttendees").as_str());
    }
    // Aperio's marker follows the user's choice of who invites (E1): set where
    // the edit makes the meeting one whose invitations go out as a file,
    // removed where it stops being one, and left alone where the item holds
    // it already (`before.invites_by_file` is the stored marker itself). Not
    // on an occurrence: the series carries it.
    if matches!(target, EventIdKind::Single | EventIdKind::RecurringMaster) {
        // The guests the item keeps: the edit's, or the copy's where the edit
        // left them alone with a list read without them.
        let guests = if event.keep_attendees && event.attendees.is_empty() {
            before.map_or(0, |b| b.attendees.len())
        } else {
            event.attendees.len()
        };
        let by_file = event.invites_by_file && guests > 0;
        let was = before.map(|b| b.invites_by_file);
        if by_file && was != Some(true) {
            set.push_str(&format!(
                "            <t:SetItemField>\n              {uri}\n              <t:CalendarItem>\n                {property}\n              </t:CalendarItem>\n            </t:SetItemField>\n",
                uri = invites_by_file_field_uri(),
                property = invites_by_file_property_xml(),
            ));
        } else if !by_file
            && (was == Some(true) || (was.is_none() && matches!(target, EventIdKind::Single)))
        {
            // Without the copy the marker may be there: it goes, which is no
            // harm where it is not (review round 2, finding 6). A series head
            // is never written without its copy.
            del.push_str(&format!(
                "            <t:DeleteItemField>\n              {}\n            </t:DeleteItemField>\n",
                invites_by_file_field_uri(),
            ));
        }
    }
    // The rule Exchange stores is the BUILT one, and that depends on the start
    // as well: the range's StartDate is the start's first day
    // ([`rule_first_day`]), and a rule without BYDAY, BYMONTHDAY or BYMONTH
    // takes those from that day too. The rrule text carries none of it, so a
    // series dragged to another day compares equal on the text alone and would
    // keep its old StartDate on the server. So the rule is compared as what
    // would go on the wire: the server's built on the clock it is stored on
    // (234), the edit's on the clock this update leaves it on — the same one,
    // unless the clock moves, and then the new zone's (decision 241).
    //
    // Who may cause a rewrite: the rule itself when the edit did not leave it
    // alone; or a slot that moves the rule's first day, for an event that has a
    // rule — a kept rule is then rebuilt from the start it now stands on, and a
    // moving clock counts as such a slot. A kept rule under a first day that
    // stays is left as the server has it, so another device's COUNT or UNTIL
    // survives. A zone change writes no rule while the rule's first day and
    // weekday stay the same on the new clock, and rewrites it where the switch
    // moves them; an all-day series given a time always rewrites it
    // (`leaves_all_day`). A rule that only changes its range keeps the
    // series' exceptions (the zone-first live test, M5; round 8, U1-U3; round
    // 9, V1, V2: a cut), and a new pattern drops them (round 6, P1, P2):
    // see the plan's `rewrite` below. The slot never
    // deletes a rule: an edit without one says nothing about the server's. A
    // missing copy's rule is unknown, not equal: a blind write writes the
    // edit's rule, or deletes the server's. And an edited rule that no longer
    // builds is written, so the save fails with it instead of passing for an
    // unchanged one.
    let old_clock = stored.start.as_ref();
    let rule_clock = if clock_moves {
        new_clock.as_ref()
    } else {
        old_clock
    };
    let first_day_before = |ev: &Event| rule_first_day(ev.start, ev.all_day, old_clock, device);
    let first_day_written = |ev: &Event| rule_first_day(ev.start, ev.all_day, rule_clock, device);
    // The server's rule as it was built, its end on the clock it is stored
    // on, and the edit's as it is written, its end on the clock the rule is
    // written on (decisions 235, 241; `end_date_on`): an end read back as the
    // end of its day compares equal to itself.
    let built_rule = |ev: &Event| {
        ev.recurrence.as_ref().map(|rec| {
            end_date_on(&rec.rrule, ev.start, ev.all_day, old_clock, false)
                .ok()
                .and_then(|end| {
                    rrule_to_ews_recurrence_ending(&rec.rrule, first_day_before(ev), end).ok()
                })
        })
    };
    let written_end = match rule_of.recurrence.as_ref() {
        Some(rec) => end_date_on(
            &rec.rrule,
            landed.start,
            landed.all_day,
            rule_clock,
            event.truncate_tail_overrides,
        )?,
        None => None,
    };
    let written_rule = rule_of.recurrence.as_ref().map(|rec| {
        rrule_to_ews_recurrence_ending(&rec.rrule, first_day_written(landed), written_end).ok()
    });
    // A written slot takes a kept rule along when it moves the rule's first
    // day: when the start moves, and also when only the all-day flag flips
    // under the same instant or the clock moves, because the two read the day
    // on different clocks (`rule_first_day`).
    let first_day_moves =
        start_moves || before.is_some_and(|b| first_day_before(b) != first_day_written(landed));
    let rule_follows_slot =
        (slot_changed || clock_moves) && first_day_moves && event.recurrence.is_some();
    let rule_written = (before.is_none() && rule_changed)
        || (rule_changed && written_rule == Some(None))
        || ((may_rule || rule_follows_slot) && written_rule != before.and_then(built_rule))
        || (leaves_all_day && rule_of.recurrence.is_some());
    // Two locks on the rule, on purpose. The diff is one: an exception has no
    // rule on either side, so nothing is emitted. The `target` check below is
    // the other, and it is the one that still holds when there is no `before`.
    // Together they also stop an ordinary single's save from carrying a
    // pointless `DeleteItemField calendar:Recurrence` every time.
    let mut recurs = None;
    if rule_written {
        if let Some(rec) = &rule_of.recurrence {
            recurs = Some(true);
            let rec_xml =
                rrule_to_ews_recurrence_ending(&rec.rrule, first_day_written(landed), written_end)?;
            // Wrap the recurrence element in a SetItemField against
            // calendar:Recurrence. EWS expects the body's inner shape to
            // start with `<t:CalendarItem>` containing the recurrence.
            set.push_str(&format!(
                "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"calendar:Recurrence\"/>\n              <t:CalendarItem>\n                {rec_xml}\n              </t:CalendarItem>\n            </t:SetItemField>\n",
            ));
        } else if target != EventIdKind::Exception {
            // An exception has no rule of its own to clear. Exchange refuses to
            // delete one there (`ErrorInvalidPropertyDelete`, live test round 3),
            // and the whole update fails with it.
            del.push_str(delete_item_field_xml("calendar:Recurrence").as_str());
            recurs = Some(false);
        }
    }
    // The zone goes FIRST: Exchange applies an update's fields in order, and a
    // new zone relabels whatever wall clock is stored when it arrives (round
    // 1, B2: Start and End before the zone moved them; round 2, B4: the zone
    // first left the series clean). The slot and the rule that follow are then
    // read on it. Only an item leaving all-day puts its timed slot ahead of it
    // (`leaves_all_day`). A create writes it last, in schema order, which is
    // fine there: CreateItem sets everything at once.
    if let Some((start_id, end_id)) = pair {
        let (start_id, end_id) = (escape_xml(start_id), escape_xml(end_id));
        let zones_xml = format!(
            "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"calendar:StartTimeZone\"/>\n              <t:CalendarItem>\n                <t:StartTimeZone Id=\"{start_id}\"/>\n              </t:CalendarItem>\n            </t:SetItemField>\n            <t:SetItemField>\n              <t:FieldURI FieldURI=\"calendar:EndTimeZone\"/>\n              <t:CalendarItem>\n                <t:EndTimeZone Id=\"{end_id}\"/>\n              </t:CalendarItem>\n            </t:SetItemField>\n",
        );
        set.insert_str(0, &zones_xml);
        if leaves_all_day {
            let mut lead = String::new();
            push_set_bool(&mut lead, "calendar:IsAllDayEvent", "IsAllDayEvent", false);
            push_set_datetime(&mut lead, "calendar:Start", "Start", landed.start);
            push_set_datetime(&mut lead, "calendar:End", "End", landed.end);
            set.insert_str(0, &lead);
        }
    }

    // What the update writes again that makes Exchange drop the series'
    // changed and deleted occurrences: its start and end at new instants
    // (L3a, M3, M6), its start's clock (245), or its pattern under the same
    // slot (round 6, P1, P2). Exchange drops them where the series' start
    // time on its start zone, its length or its pattern changes (live round
    // F7). Its range alone keeps them (M5; round 8, U1-U3; round 9, V1, V2;
    // F7: C4, C5, f7d D1, f7d D2), and so does its end's clock alone: the
    // slot then goes out again at the instants it had, so start time and
    // length stay (F7: B8, C1 to C4, f7d D3: an end east or west of the
    // start, over a switch, its zone taken away, beside a new count, beside
    // a start whose zone was a name only; a moved occurrence stays moved).
    // Only a series the server holds, written as a series again, and never an
    // exception.
    let server_rule = before.and_then(|b| b.recurrence.as_ref());
    let stays_a_series =
        server_rule.is_some() && rule_of.recurrence.is_some() && target != EventIdKind::Exception;
    let written_pattern = written_rule
        .as_ref()
        .and_then(|rule| rule.as_deref())
        .map(pattern_of);
    let server_pattern = before
        .and_then(built_rule)
        .and_then(|rule| rule.map(|xml| pattern_of(&xml).to_string()));
    let pattern_changes =
        rule_written && written_pattern.is_some() && written_pattern != server_pattern.as_deref();
    // The end's clock alone was measured where Exchange stores both edges on
    // a zone Aperio names, other than UTC, and the end under its own id (F7:
    // B8, C1 to C4 from Eastern, f7d D3 from a start named `Europe/Berlin`
    // and an end with that id). Any other stored form still asks first, as
    // no round started there: an edge Aperio cannot name or that Exchange
    // only defines, one stored as UTC under any of tzdata's names for it or
    // under the 43b marker, and an end with no zone of its own, which reads
    // as the start's.
    let named = |zone: &Option<DayZone>| {
        matches!(zone, Some(DayZone::Tz(zone))
            if cal_core::series_clock_zone(Some(zone.name())).is_some())
    };
    let end_named = named(&stored.start) && named(&stored.end) && !stored.end_borrowed;
    let rewrite = if !stays_a_series {
        None
    } else if slot_changed {
        Some(cal_core::SeriesRewrite::Slot)
    } else if start_clock_moves || (end_clock_moves && !end_named) {
        Some(cal_core::SeriesRewrite::Zone)
    } else if pattern_changes {
        Some(cal_core::SeriesRewrite::Pattern)
    } else {
        None
    };
    // Where the deleted ones stand again (decision 253). A move keeps every
    // occurrence's place in the pattern where the written rule is the
    // server's, shifted with its first day as a drag shifts it, or as the
    // editor writes it without a needless week start; a new pattern under the
    // same slot keeps every instant; anything else cannot be told.
    let placement = match (rewrite, before, server_rule) {
        (Some(cal_core::SeriesRewrite::Pattern), _, _) => Placement::Same,
        (Some(_), Some(server), Some(server_rule)) => {
            let old_day = first_day_before(server);
            let new_day = first_day_written(landed);
            let wall_time = |when: DateTime<Utc>, clock: Option<&DayZone>| {
                clock
                    .and_then(|zone| zone.wall(when))
                    .map(|wall| wall.time())
            };
            let time_changes = server.all_day != landed.all_day
                || (!landed.all_day
                    && wall_time(server.start, old_clock) != wall_time(landed.start, rule_clock));
            let days = i32::try_from((new_day - old_day).num_days()).unwrap_or(i32::MAX);
            // The rule as it stays on the server, on the days it repeats on:
            // the editor leaves out a week start that changes no day, where a
            // drag moves it along (`cal_core::begin_series_anew`), and either
            // way every occurrence keeps its place.
            let staying = match (written_rule.as_ref(), rule_of.recurrence.as_ref()) {
                (Some(Some(xml)), Some(rec)) => Some(pattern_on_its_days(xml, &rec.rrule, new_day)),
                _ => before
                    .and_then(built_rule)
                    .flatten()
                    .map(|xml| pattern_on_its_days(&xml, &server_rule.rrule, old_day)),
            };
            let shifted =
                match cal_core::shift_series(&server_rule.rrule, old_day, days, time_changes, None)
                {
                    cal_core::SeriesShift::Shifted { rrule } => {
                        rrule_to_ews_recurrence(&rrule, new_day)
                            .ok()
                            .is_some_and(|xml| {
                                Some(pattern_on_its_days(&xml, &rrule, new_day)) == staying
                            })
                    }
                    cal_core::SeriesShift::Refused { .. } => false,
                };
            // The restore finds them by the wall clock the first occurrence
            // moved on, so both clocks have to say it; where one cannot, they
            // cannot be placed and the question counts them.
            let walls_known = wall_time(server.start, old_clock).is_some()
                && wall_time(landed.start, rule_clock).is_some();
            if shifted && walls_known {
                Placement::Shifted
            } else {
                Placement::Unknown
            }
        }
        _ => Placement::Unknown,
    };

    Ok(UpdatePlan {
        set,
        del,
        rewrite,
        placement,
        written_start,
        written_all_day: landed.all_day,
        written_clock: rule_clock.cloned(),
        recurs,
    })
}

/// The `EndDate` a series' rule is written with (decisions 235, 140a), or
/// `None` where the `UNTIL`'s own date stands (`parse_until_date`): an
/// all-day series, whose end and cut already name a date (round 10a, M6), a
/// rule without an `UNTIL`, and where no clock can say for an end that is no
/// cut.
///
/// Exchange counts a series' `EndDate` as a whole day on the series' clock
/// (live round 10a, M1, M2). Every end of a timed series is therefore written
/// as the day `cal_core::written_end_day` gives on `clock`, the clock the rule
/// is written on: the last day whose occurrence, at the series' wall time,
/// starts at or before the `UNTIL`. That is what the views read, with one
/// exception: an unflagged `…T235959Z` counts as its own date, as the repeat
/// field has always written it for one (the manifest's
/// `recurrence.ends_by_date`), even where the 105a guard reads it as a cut.
///
/// A cut — "this and all following", in the editors, the carry dialogs and a
/// delete from one occurrence on, all of which set `truncate_tail_overrides`
/// (`cut`) — ends the old series with an `UNTIL` before the occurrence it is
/// cut at. Its `UTC` date mostly kept the cut's own day: it stood in both
/// series (the 8a live test, step 8), and a delete from one occurrence on
/// left it standing (round 10a, M5). A cut counted on a clock that cannot
/// say is refused (237), rather than keep the day twice.
fn end_date_on(
    rrule: &str,
    start: DateTime<Utc>,
    all_day: bool,
    clock: Option<&DayZone>,
    cut: bool,
) -> EwsResult<Option<chrono::NaiveDate>> {
    if all_day || !rrule_has_until(rrule) {
        return Ok(None);
    }
    let cut_needs_a_clock = cut && cal_core::utc_until(rrule).is_some();
    let refuse_or_digits = |detail: &str| {
        if cut_needs_a_clock {
            Err(day_zone_refusal(detail))
        } else {
            Ok(None)
        }
    };
    let Some(clock) = clock else {
        return refuse_or_digits("no-zone");
    };
    let Some(wall) = clock.wall(start) else {
        return refuse_or_digits("no-wall");
    };
    match cal_core::written_end_day(
        rrule,
        wall.time(),
        cut,
        |when| clock.wall(when),
        |local| clock.instant_of(local),
    ) {
        Some(day) => Ok(Some(day)),
        None => refuse_or_digits("no-wall"),
    }
}

/// Whether a rule names an `UNTIL`, by the same reading as
/// [`rrule_to_ews_recurrence_ending`].
fn rrule_has_until(rrule: &str) -> bool {
    parse_rrule(rrule).contains_key("UNTIL")
}

/// The one reminder Exchange keeps: the first relative one BEFORE the start.
/// `ReminderMinutesBeforeStart` is schema-bound to 0 and up, so a reminder
/// after the start (negative) would fail the whole write; it is left out and
/// named in the log, as decided 2026-11-07 (TODO B7 222). The next relative
/// reminder takes the slot.
fn first_relative_reminder_minutes(reminders: &[Reminder]) -> Option<i64> {
    reminders.iter().find_map(|r| match &r.kind {
        ReminderKind::Relative { minutes_before } if *minutes_before < 0 => {
            tracing::warn!(
                minutes_after_start = -*minutes_before,
                "reminder after the start left out: Exchange keeps only reminders before it"
            );
            None
        }
        ReminderKind::Relative { minutes_before } => Some(*minutes_before),
        ReminderKind::RelativeToEnd { minutes_before } => {
            tracing::warn!(
                minutes_before_end = *minutes_before,
                "reminder relative to the end left out: Exchange counts only from the start"
            );
            None
        }
        _ => None,
    })
}

/// Format a `DateTime<Utc>` as `YYYY-MM-DDTHH:MM:SSZ`. EWS accepts
/// the optional fractional-second form too, but the no-fraction form
/// is what Outlook itself sends, so we stay on the well-trodden path.
fn format_ews_datetime(ts: DateTime<Utc>) -> String {
    ts.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Store a zone walker's result on the item: the definition, and the id a
/// nested `TimeZoneDefinition` named where the element itself carried none.
fn finish_zone(
    item: &mut ParsedItem,
    is_start: bool,
    walker: crate::zone_definition::ZoneDefinitionWalker,
) {
    let (definition, nested_id) = walker.finish();
    let (id, slot) = if is_start {
        (&mut item.start_time_zone, &mut item.start_zone_definition)
    } else {
        (&mut item.end_time_zone, &mut item.end_zone_definition)
    };
    if id.is_none() {
        *id = nested_id;
    }
    // Kept only where it is read: an id that names a clock by itself never
    // needs it, and every item of a W. Europe mailbox would otherwise carry
    // two definitions through the cache.
    *slot = definition.filter(|_| !id_names_a_clock(id.as_deref()));
}

/// Both zones of an event with times, from the zones Exchange names its item
/// with, each edge on its own (`microsoft_zones::read_edges`,
/// DESIGN-event-time-zone.md T3): the end zone `tzone://Microsoft/Utc` marks
/// an item created without a zone and clears both edges (43b); otherwise an
/// edge's Windows id, or an id that is tzdata's own name (236). Where an edge's
/// id names no clock and Exchange sends that zone's definition (232), the zone
/// that runs that clock from the event's start, the device's zone first
/// (`windows_tz::read_series_definition`; `device` is asked at most once, and
/// only then). An end with the start's id but no definition of its own reads
/// the start's (3d, D5): whether Exchange sends one for both is not measured.
/// The id `UTC`, an id nothing reads, or none at all: no zone at that edge;
/// a missing end has the start's.
fn event_zones(
    item: &ParsedItem,
    start: DateTime<Utc>,
    device: impl FnOnce() -> Option<String>,
) -> (Option<&'static str>, Option<&'static str>) {
    use crate::windows_tz::{read_series_definition, WindowsZoneRead};
    use microsoft_zones::Edge;
    let (start_id, end_id) = (
        item.start_time_zone.as_deref(),
        item.end_time_zone.as_deref(),
    );
    let start_beside_same_id = start_definition_for_the_end(item);
    let mut ask = Some(device);
    let mut known: Option<Option<String>> = None;
    let define = |edge: Edge| {
        let (id, definition) = match edge {
            Edge::Start => (start_id, item.start_zone_definition.as_ref()),
            Edge::End => (
                end_id,
                item.end_zone_definition.as_ref().or(start_beside_same_id),
            ),
        };
        let read = match definition {
            Some(definition) => {
                let device = known.get_or_insert_with(|| ask.take().and_then(|ask| ask()));
                read_series_definition(definition, start, device.as_deref())
            }
            None => WindowsZoneRead::Unknown,
        };
        if read == WindowsZoneRead::Unknown && id.is_some_and(|id| !id.trim().is_empty()) {
            // Debug, not warn: this runs for every cached item on every
            // reminder scan.
            tracing::debug!(
                target: "adapter_ews::zones",
                item_id = %item.item_id,
                ?edge,
                windows_zone = ?id,
                defined = definition.is_some(),
                "no zone runs this edge's clock; it reads as none",
            );
        }
        read
    };
    microsoft_zones::read_edges(start_id, end_id, define)
}

/// The start's definition, for an end with the start's id but no definition of
/// its own (trimmed, any ASCII case; DESIGN-event-time-zone.md, 3d, D5).
/// ONE rule for the reader ([`event_zones`]) and the stored zones
/// ([`all_day_end_zone`]): if they differed, a change at the end would be
/// compared with a clock the reader did not read.
fn start_definition_for_the_end(
    item: &ParsedItem,
) -> Option<&crate::zone_definition::ZoneDefinition> {
    let same_id = match (
        item.start_time_zone.as_deref(),
        item.end_time_zone.as_deref(),
    ) {
        (Some(start), Some(end)) => start.trim().eq_ignore_ascii_case(end.trim()),
        _ => false,
    };
    item.start_zone_definition.as_ref().filter(|_| same_id)
}

/// Whether a zone id names a clock by itself — through the CLDR table, as the
/// end zone Exchange marks an item made without a zone with (43b), or as
/// tzdata's own name (236) — so a definition beside it is never read.
fn id_names_a_clock(id: Option<&str>) -> bool {
    use crate::windows_tz::{read_windows_zone, WindowsZoneRead};
    let Some(id) = id.map(str::trim) else {
        return false;
    };
    microsoft_zones::is_no_zone_marker(id)
        || !matches!(read_windows_zone(id), WindowsZoneRead::Unknown)
        || tzdata_own_zone(id).is_some()
}

/// An id that is tzdata's own name (236): exact case, links kept as
/// themselves, the id trimmed. ONE predicate for [`id_names_a_clock`] and
/// [`boundary_zone`]: if they differed, a definition would be dropped while
/// the name beside it could not be read. Never `cal_core::zone_of`, which
/// folds case and follows links and would change which items keep Exchange's
/// own definition.
fn tzdata_own_zone(id: &str) -> Option<cal_core::Zone> {
    cal_core::Zone::named(id.trim())
}

/// Re-anchor an all-day boundary read from EWS at LOCAL midnight of the
/// intended calendar day — the app-internal all-day convention.
///
/// The `Event` for ONE changed occurrence of a series.
///
/// With the occurrence's own item in hand (`ov.own`, read by the enrichment),
/// every field the OCCURRENCE owns comes from it — through the same
/// [`to_event`] every other row goes through, so the all-day anchor, the
/// organizer and attendee rules (67a, 70a) and the timestamp fallbacks are the
/// ones already written down, not a second copy of them. Only what the SERIES
/// owns, or what no provider stores, is taken from the master: its zones among
/// them, as Exchange keeps none of an occurrence's own (E11, P3; step 4e).
///
/// Without it the row is the master's content at the occurrence's own slot,
/// exactly as before decision 58a: a row with an INHERITED subject is wrong,
/// but a row with a GUESSED one would be worse.
pub fn override_event(
    master_ev: &Event,
    master_item: &ParsedItem,
    ov: &ModifiedOccurrence,
    calendar_id: &str,
) -> EwsResult<Event> {
    let Some(own) = ov.own.as_deref() else {
        return Ok(inherited_override_event(master_ev, master_item, ov));
    };
    let mut row = to_event(own.clone(), calendar_id)?;
    row.id = encode_override_event_id(&master_ev.id, override_slot(master_item, ov));
    // An exception carries no rule of its own; the master keeps the series.
    row.recurrence = None;
    // Its zones are the series' (DESIGN-event-time-zone.md, T9, P3; step 4e):
    // Exchange keeps none of an occurrence's own (E11). Its own item is read
    // typed `Exception`, which reads none, and one read without its type
    // reads as a single, whose zones are not the occurrence's either. An
    // all-day occurrence has none (T2), and neither has an occurrence of an
    // all-day series given a time of day: the series has none to give.
    (row.tzid, row.end_tzid) = if row.all_day {
        (None, None)
    } else {
        (master_ev.tzid.clone(), master_ev.end_tzid.clone())
    };
    // The slot comes from the master's own list, which is what the expander
    // vacated. All-day is read off the OCCURRENCE now, so a row's flag and its
    // boundaries always agree — the master's flag decided this before, and a
    // series can hold an occurrence that is not all-day.
    if row.all_day {
        row.start = all_day_anchor(ov.start, all_day_zone(master_item).as_ref());
        row.end = all_day_anchor(ov.end, all_day_end_zone(master_item).as_ref());
    } else {
        row.start = ov.start;
        row.end = ov.end;
    }
    row.etag = ov.change_key.clone();
    // Cancelled from either side: the organizer withdrew this one instance, or
    // the whole series is gone.
    row.cancelled = master_ev.cancelled || ov.cancelled || row.cancelled;
    // Device-local or series-owned, and never stored per occurrence: EWS keeps
    // no colour at all, and the calendar is the master's. The occurrence's
    // own item is read without its UID, which is the series' anyway.
    row.calendar_id = master_ev.calendar_id.clone();
    row.ical_uid = master_ev.ical_uid.clone();
    row.color_label = master_ev.color_label.clone();
    row.color_hex = master_ev.color_hex.clone();
    row.scheduling_silenced = master_ev.scheduling_silenced;
    // Whose invitations go out as a file is the series' choice.
    row.invites_by_file = master_ev.invites_by_file;
    // `to_event` falls back to "now" for a missing timestamp, which would make
    // an occurrence's `updated_at` churn on every read and beat the cache. A
    // timestamp the server did not give is the master's.
    if own.created.is_none() {
        row.created_at = master_ev.created_at;
    }
    if own.last_modified.is_none() {
        row.updated_at = master_ev.updated_at;
    }
    Ok(row)
}

/// The pre-58a row: the master's content at the occurrence's own slot. Used
/// where the occurrence's own item could not be read.
fn inherited_override_event(
    master_ev: &Event,
    master_item: &ParsedItem,
    ov: &ModifiedOccurrence,
) -> Event {
    let mut row = master_ev.clone();
    row.id = encode_override_event_id(&master_ev.id, override_slot(master_item, ov));
    row.recurrence = None;
    // The series' zones stay, as on the row of the occurrence's own item
    // (DESIGN-event-time-zone.md, T9, P3; step 4e); an all-day series has
    // none (T2).
    if master_item.is_all_day {
        row.start = all_day_anchor(ov.start, all_day_zone(master_item).as_ref());
        row.end = all_day_anchor(ov.end, all_day_end_zone(master_item).as_ref());
    } else {
        row.start = ov.start;
        row.end = ov.end;
    }
    // Its content is the SERIES', so its version must be too. The occurrence's
    // own key alone would give this row and the row of the occurrence's own
    // copy the same ETag, though they say different things — and the host
    // takes an equal ETag as proof that the editor opened this very content
    // (decision 106). Marked, and naming the master's key, so a flip between
    // the two, or a change to the series, is never the same version. Nothing
    // sends a row's ETag to Exchange: a write reads the item first and uses
    // the key that read returns.
    row.etag = match (ov.change_key.as_deref(), master_ev.etag.as_deref()) {
        (Some(own), Some(series)) => Some(format!("inherited:{own}:{series}")),
        _ => None,
    };
    row.cancelled = master_ev.cancelled || ov.cancelled;
    row
}

/// The slot a single change names in its id: the instant the master's own
/// exception names for it (`to_event`). On an all-day series that is the
/// local midnight of the intended day, read in the series' zone
/// ([`all_day_anchor`]), not the raw midnight in the mailbox's zone EWS
/// sends: read by the day it is nearest to, as the views and the reminders
/// read an all-day slot (decision 95), the raw instant named the neighbouring
/// day wherever the mailbox's zone lies more than twelve hours from the
/// device's — the views hid that day, and its reminder fell silent once the
/// reminders honoured single changes too (decision 215).
pub(crate) fn override_slot(master_item: &ParsedItem, ov: &ModifiedOccurrence) -> DateTime<Utc> {
    if master_item.is_all_day {
        all_day_anchor(ov.original_start, all_day_zone(master_item).as_ref())
    } else {
        ov.original_start
    }
}

/// Whether an override id's slot names this single change: as the id is minted
/// now ([`override_slot`]), or raw, as an id minted before decision 215 names
/// it. Exact on purpose: an all-day slot is the local midnight of the device
/// that read it, and a device that moves to another zone reads the folder
/// again ([`crate::EwsAdapter`]'s events token names the zone), so its ids
/// follow. A slot from another zone is refused, never read as a guessed day.
pub(crate) fn names_override(
    master_item: &ParsedItem,
    ov: &ModifiedOccurrence,
    slot: DateTime<Utc>,
) -> bool {
    override_slot(master_item, ov) == slot || ov.original_start == slot
}

/// The zone an all-day boundary's instants are midnights in, as Exchange
/// names it: a zone the CLDR table maps, or one whose id is tzdata's own name
/// (`Europe/Berlin`, decision 236), or one Exchange defines in full (a
/// custom zone such as `Customized Time Zone`, decision 232).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DayZone {
    Tz(cal_core::Zone),
    Rules(std::sync::Arc<crate::zone_definition::ZoneRules>),
}

impl DayZone {
    /// The wall time at an instant; `None` where a definition cannot say.
    pub(crate) fn wall(&self, when: DateTime<Utc>) -> Option<NaiveDateTime> {
        match self {
            Self::Tz(tz) => Some(tz.wall(when)),
            Self::Rules(rules) => rules.wall(when),
        }
    }

    /// The instant of midnight on `day`: the first one where the clock reaches
    /// it twice, and the first hour after it where a change skips it.
    pub(crate) fn midnight(&self, day: chrono::NaiveDate) -> Option<DateTime<Utc>> {
        match self {
            Self::Tz(tz) => local_midnight_in(day, tz),
            Self::Rules(rules) => rules.midnight(day),
        }
    }

    /// The instant a wall time stands at: the first one where the clock
    /// reaches it twice, and an hour later where a change skips it, as a
    /// series' occurrence is pushed past the gap.
    pub(crate) fn instant_of(&self, local: NaiveDateTime) -> Option<DateTime<Utc>> {
        match self {
            Self::Tz(tz) => tz.to_utc(local, cal_core::WallPolicy::EarlierElseHourLater),
            Self::Rules(rules) => rules.instant_of(local).or_else(|| {
                rules.instant_of(local.checked_add_signed(chrono::Duration::hours(1))?)
            }),
        }
    }
}

/// Midnight on `day` in a chrono zone, the first hour after it where a
/// change skips it: cal-core's `WallPolicy::EarlierElseHourLater`.
pub(crate) fn local_midnight_in<Z: TimeZone>(
    day: chrono::NaiveDate,
    zone: &Z,
) -> Option<DateTime<Utc>> {
    cal_core::WallPolicy::EarlierElseHourLater.resolve(zone, day.and_hms_opt(0, 0, 0)?)
}

/// One boundary's zone from its id and definition: the CLDR table first (as
/// the series' zone is read, [`crate::windows_tz::read_windows_zone`]), then
/// an id that is tzdata's own name, then the definition. `None` where none of
/// them gives a clock.
fn boundary_zone(
    id: Option<&str>,
    definition: Option<&crate::zone_definition::ZoneDefinition>,
) -> Option<DayZone> {
    use crate::windows_tz::{read_windows_zone, WindowsZoneRead};
    // Trimmed, as `id_names_a_clock` and `tzdata_own_zone` read it: one that
    // read it untrimmed dropped the definition beside an id this could not
    // read.
    let id = id.map(str::trim);
    match id.map(read_windows_zone) {
        Some(WindowsZoneRead::Zone(zone)) => return cal_core::Zone::named(zone).map(DayZone::Tz),
        Some(WindowsZoneRead::Utc) => return Some(DayZone::Tz(cal_core::Zone::UTC)),
        Some(WindowsZoneRead::Unknown) | None => {}
    }
    if let Some(tz) = id.and_then(tzdata_own_zone) {
        return Some(DayZone::Tz(tz));
    }
    let definition = definition?;
    match crate::zone_definition::ZoneRules::try_from(definition) {
        Ok(rules) => Some(DayZone::Rules(std::sync::Arc::new(rules))),
        Err(error) => {
            tracing::warn!(
                target: "adapter_ews::zones",
                id = id.unwrap_or(""),
                %error,
                "an Exchange zone definition cannot be read",
            );
            None
        }
    }
}

/// Whether an item whose START zone Exchange defines in full (232) keeps its
/// stored zones when `start_id` and `end_id` would be written: the start's
/// definition runs the clock of the zone behind `start_id` over the item's
/// [`cal_core::clock_window`] (`cal_core::first_clock_difference`), and the
/// end's zone, a definition or a named one, runs the clock of the zone behind
/// `end_id` (each edge its own, 3d). An end that cannot be read at all counts
/// as the same clock only where the update leaves the end's zone as the
/// server's copy reads it (`end_changes` false): a change the user made there
/// goes out. Writing the ids would then change no time, and leaving the zones
/// alone writes what this item wrote before it read as a zone: none. An item
/// whose start zone is named keeps the rule it always had (it writes its
/// zones again, N3).
fn keeps_its_definition(
    stored: &StoredZones,
    start_id: &str,
    end_id: &str,
    end_changes: bool,
    from: DateTime<Utc>,
) -> bool {
    let window = cal_core::clock_window(from);
    let same_clock = |boundary: &DayZone, windows: &str| {
        let Some(DayZone::Tz(zone)) = boundary_zone(Some(windows), None) else {
            return false;
        };
        let written = cal_core::TzClock(zone);
        match boundary {
            DayZone::Rules(rules) => {
                cal_core::first_clock_difference(rules.as_ref(), &written, window).is_none()
            }
            DayZone::Tz(tz) => {
                cal_core::first_clock_difference(&cal_core::TzClock(*tz), &written, window)
                    .is_none()
            }
        }
    };
    matches!(&stored.start, Some(start @ DayZone::Rules(_)) if same_clock(start, start_id))
        && stored
            .end
            .as_ref()
            .map_or(!end_changes, |end| same_clock(end, end_id))
}

/// Whether Exchange marks an item as made without a zone: the end zone
/// `tzone://Microsoft/Utc`, whatever the start zone says (decision 43b).
fn made_without_zone(item: &ParsedItem) -> bool {
    item.end_time_zone
        .as_deref()
        .is_some_and(microsoft_zones::is_no_zone_marker)
}

/// The zone an all-day item's START (and its slots) are midnights in:
/// [`boundary_zone`] of its start zone, and UTC for one made without a zone.
/// `None` where Exchange names none Aperio can read.
pub(crate) fn all_day_zone(item: &ParsedItem) -> Option<DayZone> {
    if made_without_zone(item) {
        return Some(DayZone::Tz(cal_core::Zone::UTC));
    }
    boundary_zone(
        item.start_time_zone.as_deref(),
        item.start_zone_definition.as_ref(),
    )
}

/// The zone an all-day item's END is a midnight in: its own end zone where
/// Exchange names one (an item can carry two, and Exchange rounds each
/// boundary in its own, decision 233), else the start's. An end with the
/// start's id but no definition of its own has the start's (3d, D5), and so
/// has one with a blank id and no definition, as the reader reads it
/// (`microsoft_zones::read_edges`).
pub(crate) fn all_day_end_zone(item: &ParsedItem) -> Option<DayZone> {
    if made_without_zone(item) {
        return Some(DayZone::Tz(cal_core::Zone::UTC));
    }
    if end_borrows_the_start(item) {
        return all_day_zone(item);
    }
    boundary_zone(
        item.end_time_zone.as_deref(),
        item.end_zone_definition
            .as_ref()
            .or(start_definition_for_the_end(item)),
    )
}

/// Whether Exchange stores no zone of the end's own: a blank id and no
/// definition, outside the 43b marker. The end then reads as the start's.
fn end_borrows_the_start(item: &ParsedItem) -> bool {
    !made_without_zone(item)
        && item
            .end_time_zone
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
        && item.end_zone_definition.is_none()
}

/// The zones Exchange stores an item's two boundaries in, read with its copy
/// at write time (`api::read_before`): [`all_day_zone`] and
/// [`all_day_end_zone`]. `None` where Exchange names none Aperio can read, or
/// where the copy could not be read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct StoredZones {
    pub(crate) start: Option<DayZone>,
    pub(crate) end: Option<DayZone>,
    /// Exchange stores no zone of the end's own (a blank id and no
    /// definition), so `end` is the start's, as the reader reads it.
    pub(crate) end_borrowed: bool,
}

impl StoredZones {
    pub(crate) fn of(item: &ParsedItem) -> Self {
        Self {
            start: all_day_zone(item),
            end: all_day_end_zone(item),
            end_borrowed: end_borrows_the_start(item),
        }
    }

    /// An item Exchange stores in UTC, as Aperio creates every item.
    pub(crate) fn utc() -> Self {
        Self {
            start: Some(DayZone::Tz(cal_core::Zone::UTC)),
            end: Some(DayZone::Tz(cal_core::Zone::UTC)),
            end_borrowed: false,
        }
    }
}

/// The calendar day an all-day boundary names: Aperio keeps it as the
/// device's midnight of that day.
pub(crate) fn device_day<D: TimeZone>(when: DateTime<Utc>, device: &D) -> chrono::NaiveDate {
    when.with_timezone(device).date_naive()
}

/// The day a series' rule starts on, on the clock Exchange repeats it on: an
/// all-day series on the device's days (48a); a timed one on `clock`, the
/// zone Exchange expands it in — the zone a create writes with it; on an
/// update, the zone the item is stored in where the clock stays (decision
/// 234, inferred from live round 1, where Exchange applied an update's
/// fields in order) and the zone the update writes where it moves (241): the
/// update then writes that zone first and the slot after it (240), so the
/// rule, written last, is read on it. UTC where there is none.
pub(crate) fn rule_first_day<D: TimeZone>(
    start: DateTime<Utc>,
    all_day: bool,
    clock: Option<&DayZone>,
    device: &D,
) -> chrono::NaiveDate {
    if all_day {
        return device_day(start, device);
    }
    clock
        .and_then(|zone| zone.wall(start))
        .map_or_else(|| start.date_naive(), |wall| wall.date())
}

/// The instant an all-day boundary is written as: midnight, in the zone
/// Exchange stores that boundary in, of the day the device names (decision
/// 47a; each boundary in its own zone, 233). Exchange rounds an item with one
/// stored zone in that zone (live round 3, R3-5b-u), so UTC midnights
/// stretched an item in any other zone over two days; that it rounds each
/// boundary in its own zone when the two differ is decision 233, which R3-2
/// suggests and nobody has measured. Refused where the zone is unknown (237).
fn all_day_boundary<D: TimeZone>(
    when: DateTime<Utc>,
    zone: Option<&DayZone>,
    device: &D,
) -> EwsResult<DateTime<Utc>> {
    let zone = zone.ok_or_else(|| day_zone_refusal("no-zone"))?;
    zone.midnight(device_day(when, device))
        .ok_or_else(|| day_zone_refusal("no-midnight"))
}

fn day_zone_refusal(detail: &str) -> EwsError {
    EwsError::Protocol(cal_core::WriteRefusal::DayZoneUnreadable.message(detail))
}

/// The zone a create writes a series with, as a clock: the tzdata zone behind
/// the Windows id [`created_zones`] wrote at its start. `None` where it wrote
/// none.
fn written_clock(all_day: bool, zone: Option<&str>, written: Option<&str>) -> Option<DayZone> {
    written?;
    let tzid = cal_core::written_zone(zone, all_day);
    cal_core::series_clock_zone(tzid)
        .and_then(cal_core::zone_of)
        .map(DayZone::Tz)
}

/// The local midnight of the day an all-day instant names.
///
/// EWS hands back a plain instant that is midnight of the intended day in
/// the item's zone (the mailbox's, or UTC for boundaries we wrote ourselves)
/// — mostly: after a write by Aperio before PR 8a, which sent UTC midnights
/// without a zone, Exchange rounded in the item's old zone and labelled it
/// UTC (live round 3). So the day is sampled 13:45 INTO it, in the zone
/// Exchange names ([`all_day_zone`], decision 217): exact for a midnight that
/// zone names, and the intended day for a label off by any offset in
/// (−10:15, +13:45] — New Zealand's summer, the Chatham Islands, Tonga and
/// Samoa among them, which twelve hours read as the day before; the same
/// window `cal_core`'s anchor repair reads days in. Where Exchange names no
/// zone Aperio can read, the sample is taken in UTC, with the same window.
/// DST edge: a device zone that skips midnight that day gets the first hour
/// after it, where the views place the day too.
pub(crate) fn all_day_anchor(when: DateTime<Utc>, zone: Option<&DayZone>) -> DateTime<Utc> {
    all_day_anchor_in(when, zone, &Local)
}

/// [`all_day_anchor`] on a given device clock, so tests can pin one.
pub(crate) fn all_day_anchor_in<D: TimeZone>(
    when: DateTime<Utc>,
    zone: Option<&DayZone>,
    device: &D,
) -> DateTime<Utc> {
    let into_the_day = chrono::Duration::minutes(13 * 60 + 45);
    let wall = zone
        .and_then(|zone| zone.wall(when))
        .unwrap_or_else(|| when.naive_utc());
    let day = (wall + into_the_day).date();
    local_midnight_in(day, device).unwrap_or(when)
}

fn push_set_string(out: &mut String, field_uri: &str, tag: &str, value: &str) {
    out.push_str(&format!(
        "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"{field_uri}\"/>\n              <t:CalendarItem>\n                <t:{tag}>{value}</t:{tag}>\n              </t:CalendarItem>\n            </t:SetItemField>\n",
        value = escape_xml(value),
    ));
}

fn push_set_raw(out: &mut String, field_uri: &str, tag: &str, raw_inner: &str) {
    out.push_str(&format!(
        "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"{field_uri}\"/>\n              <t:CalendarItem>\n                <t:{tag}>{raw_inner}</t:{tag}>\n              </t:CalendarItem>\n            </t:SetItemField>\n",
    ));
}

fn push_set_bool(out: &mut String, field_uri: &str, tag: &str, value: bool) {
    let raw = if value { "true" } else { "false" };
    push_set_raw(out, field_uri, tag, raw);
}

fn push_set_datetime(out: &mut String, field_uri: &str, tag: &str, value: DateTime<Utc>) {
    let raw = format_ews_datetime(value);
    push_set_raw(out, field_uri, tag, &raw);
}

fn push_set_body(out: &mut String, value: &str) {
    out.push_str(&format!(
        "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"item:Body\"/>\n              <t:CalendarItem>\n                <t:Body BodyType=\"Text\">{value}</t:Body>\n              </t:CalendarItem>\n            </t:SetItemField>\n",
        value = escape_xml(value),
    ));
}

/// Aperio's marker of a meeting whose invitations the user sends as a file
/// (DESIGN-invitation-file.md, E10): a named property in Aperio's own
/// property set. Exchange keeps it, and with `SendToNone` nobody is told of
/// a create, a change or a delete (live test ews-invite, X1, 2026-11-28).
const INVITES_BY_FILE_PROPNAME: &str = "AperioInvitesByFile";

/// The `<t:ExtendedFieldURI>` naming that marker — shared by the read shape,
/// the create body and the update.
pub(crate) fn invites_by_file_field_uri() -> String {
    format!(
        r#"<t:ExtendedFieldURI PropertySetId="{}" PropertyName="{INVITES_BY_FILE_PROPNAME}" PropertyType="Boolean"/>"#,
        crate::tasks::APERIO_EXTRAS_PROPSET,
    )
}

/// The marker as an item carries it.
fn invites_by_file_property_xml() -> String {
    format!(
        "<t:ExtendedProperty>{}<t:Value>true</t:Value></t:ExtendedProperty>",
        invites_by_file_field_uri()
    )
}

/// Whether an `<t:ExtendedFieldURI>` names the marker. Exchange answers with
/// the set id in its own spelling, so case and braces do not count.
fn names_invites_by_file(e: &quick_xml::events::BytesStart<'_>) -> bool {
    let mut set = false;
    let mut name = false;
    for a in e.attributes().flatten() {
        let key = a.key.as_ref();
        let value = String::from_utf8_lossy(&a.value);
        if key.eq_ignore_ascii_case(b"PropertySetId") {
            set = value
                .trim_matches(['{', '}'])
                .eq_ignore_ascii_case(crate::tasks::APERIO_EXTRAS_PROPSET);
        } else if key.eq_ignore_ascii_case(b"PropertyName") {
            name = value == INVITES_BY_FILE_PROPNAME;
        }
    }
    set && name
}

fn delete_item_field_xml(field_uri: &str) -> String {
    format!(
        "            <t:DeleteItemField>\n              <t:FieldURI FieldURI=\"{field_uri}\"/>\n            </t:DeleteItemField>\n",
    )
}

// ── RRULE ⇄ EWS recurrence ──────────────────────────────────────────────
//
// EWS models recurrence as a structured pattern + range, much like
// Microsoft Graph. The patterns we support:
//
//   - DAILY                       → DailyRecurrence
//   - WEEKLY [+ BYDAY=…]          → WeeklyRecurrence
//   - MONTHLY + BYMONTHDAY=15     → AbsoluteMonthlyRecurrence
//   - MONTHLY + BYDAY=3WE         → RelativeMonthlyRecurrence
//   - YEARLY  + BYMONTH=3 BYMONTHDAY=15 → AbsoluteYearlyRecurrence
//   - YEARLY  + BYMONTH=3 BYDAY=1FR      → RelativeYearlyRecurrence
//
// And the three ranges:
//
//   - default (no UNTIL/COUNT)    → NoEndRecurrence
//   - COUNT=N                     → NumberedRecurrence
//   - UNTIL=YYYYMMDD[THHMMSSZ]    → EndDateRecurrence, on the UNTIL's date;
//                                   a cut's on the day before the cut on
//                                   the series' clock (decision 254)
//
// Relative monthly / yearly ("third Wednesday of the month",
// "last weekday of the month") are covered too: a single ordinal
// BYDAY token (`3WE`, `-1FR`) maps straight to DayOfWeekIndex +
// DaysOfWeek, and a multi-day BYDAY + BYSETPOS collapses into one
// of EWS's composite tokens (Day / Weekday / WeekendDay). This is
// the exact inverse of the read path's `push_relative_byday`, so a
// series round-trips EWS → RRULE → EWS without drift.

/// Translate an RFC-5545 RRULE into an EWS `<t:Recurrence>` block.
/// `first_day` is the day the series starts on, on the clock Exchange repeats
/// it on (`rule_first_day`): the range's StartDate (EWS requires one on
/// every range type), and the weekday, day of the month and month a rule
/// without BYDAY, BYMONTHDAY or BYMONTH takes. Read off a UTC instant, as
/// before PR 8a, it named the day before for an all-day series east of UTC,
/// and a series really started there (live round 3, R3-6).
pub fn rrule_to_ews_recurrence(rrule: &str, first_day: chrono::NaiveDate) -> EwsResult<String> {
    rrule_to_ews_recurrence_ending(rrule, first_day, None)
}

/// [`rrule_to_ews_recurrence`], ending on `end` where the rule has an `UNTIL`:
/// the day the end is counted through on the series' clock ([`end_date_on`],
/// decisions 235, 140a). Without one the `EndDate` is the `UNTIL`'s own date.
fn rrule_to_ews_recurrence_ending(
    rrule: &str,
    first_day: chrono::NaiveDate,
    end: Option<chrono::NaiveDate>,
) -> EwsResult<String> {
    let parts = parse_rrule(rrule);
    let freq = parts
        .get("FREQ")
        .cloned()
        .ok_or_else(|| EwsError::Protocol(format!("RRULE missing FREQ: {rrule}")))?;
    let interval = parts
        .get("INTERVAL")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(1)
        .max(1);

    let pattern_xml = match freq.as_str() {
        "DAILY" => {
            format!("<t:DailyRecurrence><t:Interval>{interval}</t:Interval></t:DailyRecurrence>",)
        }
        "WEEKLY" => {
            let days = parts
                .get("BYDAY")
                .map(|v| v.as_str())
                .map(rrule_byday_to_ews_days)
                .transpose()?
                .unwrap_or_else(|| weekday_for(first_day));
            // Pin the week-start explicitly (honouring WKST, default Monday) so
            // Exchange doesn't expand an INTERVAL>=2 series with the mailbox's
            // own FirstDayOfWeek — which would drift from the RRULE we stored.
            // EWS schema order: Interval, DaysOfWeek, FirstDayOfWeek.
            let first_day = parts
                .get("WKST")
                .map(|w| rrule_byday_to_ews_days(w.as_str()))
                .transpose()?
                .unwrap_or_else(|| "Monday".to_string());
            format!(
                "<t:WeeklyRecurrence><t:Interval>{interval}</t:Interval><t:DaysOfWeek>{days}</t:DaysOfWeek><t:FirstDayOfWeek>{first_day}</t:FirstDayOfWeek></t:WeeklyRecurrence>",
            )
        }
        "MONTHLY" => {
            // Two monthly shapes:
            //   - BYDAY present → relative ("third Wednesday")
            //   - else          → absolute ("the 15th")
            if let Some(byday) = parts.get("BYDAY") {
                let (days_token, index_word) =
                    rrule_relative_byday_to_ews(byday, parts.get("BYSETPOS").map(|s| s.as_str()))?;
                // EWS schema order: Interval, DaysOfWeek, DayOfWeekIndex.
                format!(
                    "<t:RelativeMonthlyRecurrence><t:Interval>{interval}</t:Interval><t:DaysOfWeek>{days_token}</t:DaysOfWeek><t:DayOfWeekIndex>{index_word}</t:DayOfWeekIndex></t:RelativeMonthlyRecurrence>",
                )
            } else {
                let day = parts
                    .get("BYMONTHDAY")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or_else(|| {
                        use chrono::Datelike;
                        first_day.day() as u8
                    });
                format!(
                    "<t:AbsoluteMonthlyRecurrence><t:Interval>{interval}</t:Interval><t:DayOfMonth>{day}</t:DayOfMonth></t:AbsoluteMonthlyRecurrence>",
                )
            }
        }
        "YEARLY" => {
            use chrono::Datelike;
            let month_num = parts
                .get("BYMONTH")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or_else(|| first_day.month());
            let month_name = month_number_to_name(month_num).ok_or_else(|| {
                EwsError::Protocol(format!("RRULE BYMONTH out of range: {month_num}"))
            })?;
            if let Some(byday) = parts.get("BYDAY") {
                let (days_token, index_word) =
                    rrule_relative_byday_to_ews(byday, parts.get("BYSETPOS").map(|s| s.as_str()))?;
                // EWS schema order: DaysOfWeek, DayOfWeekIndex, Month.
                format!(
                    "<t:RelativeYearlyRecurrence><t:DaysOfWeek>{days_token}</t:DaysOfWeek><t:DayOfWeekIndex>{index_word}</t:DayOfWeekIndex><t:Month>{month_name}</t:Month></t:RelativeYearlyRecurrence>",
                )
            } else {
                let day = parts
                    .get("BYMONTHDAY")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or_else(|| first_day.day() as u8);
                format!(
                    "<t:AbsoluteYearlyRecurrence><t:DayOfMonth>{day}</t:DayOfMonth><t:Month>{month_name}</t:Month></t:AbsoluteYearlyRecurrence>",
                )
            }
        }
        other => {
            return Err(EwsError::Protocol(format!(
                "RRULE FREQ '{other}' is not supported by Aperio's EWS writer"
            )));
        }
    };

    let start_date = first_day.format("%Y-%m-%d").to_string();
    let range_xml = if let Some(count_str) = parts.get("COUNT") {
        let count = count_str
            .parse::<u32>()
            .map_err(|_| EwsError::Protocol(format!("RRULE COUNT not numeric: {count_str}")))?;
        format!(
            "<t:NumberedRecurrence><t:StartDate>{start_date}</t:StartDate><t:NumberOfOccurrences>{count}</t:NumberOfOccurrences></t:NumberedRecurrence>",
        )
    } else if let Some(until_str) = parts.get("UNTIL") {
        let end_date = match end {
            Some(day) => day.format("%Y-%m-%d").to_string(),
            None => parse_until_date(until_str).ok_or_else(|| {
                EwsError::Protocol(format!("RRULE UNTIL not parseable: {until_str}"))
            })?,
        };
        format!(
            "<t:EndDateRecurrence><t:StartDate>{start_date}</t:StartDate><t:EndDate>{end_date}</t:EndDate></t:EndDateRecurrence>",
        )
    } else {
        format!("<t:NoEndRecurrence><t:StartDate>{start_date}</t:StartDate></t:NoEndRecurrence>",)
    };

    Ok(format!(
        "<t:Recurrence>{pattern_xml}{range_xml}</t:Recurrence>"
    ))
}

/// Naive RFC-5545 RRULE tokeniser. Splits on `;`, then on `=`. We
/// only ever read a handful of keys (FREQ, INTERVAL, BYDAY, …) and
/// the values themselves don't contain `;` or `=`, so a full parser
/// would be overkill.
fn parse_rrule(rrule: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let trimmed = rrule
        .trim()
        .strip_prefix("RRULE:")
        .unwrap_or_else(|| rrule.trim());
    for part in trimmed.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            out.insert(k.trim().to_ascii_uppercase(), v.trim().to_string());
        }
    }
    out
}

/// Translate RRULE's BYDAY (MO,WE,FR) to EWS's space-separated
/// full day names (Monday Wednesday Friday), in week order from Monday and
/// each once. Exchange keeps the days as a set, so their order says nothing;
/// a fixed one lets two spellings of one rule build alike — a weekday
/// ticked off and on again comes last in the editor's rule — so a save that
/// keeps the days is no new pattern (decisions 243, 249).
fn rrule_byday_to_ews_days(byday: &str) -> EwsResult<String> {
    let mut out = Vec::new();
    for raw in byday.split(',') {
        let tok = raw.trim();
        // BYDAY can carry an ordinal prefix ("1MO", "-1FR"); the
        // weekly branch above doesn't accept those, but the early
        // bail lives in the caller — here we just strip the ordinal
        // off so a stray prefix doesn't crash the day-name lookup.
        let stripped: &str =
            tok.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-' || c == '+');
        let day = match stripped {
            "MO" => (0, "Monday"),
            "TU" => (1, "Tuesday"),
            "WE" => (2, "Wednesday"),
            "TH" => (3, "Thursday"),
            "FR" => (4, "Friday"),
            "SA" => (5, "Saturday"),
            "SU" => (6, "Sunday"),
            other => {
                return Err(EwsError::Protocol(format!(
                    "RRULE BYDAY token not recognised: {other}"
                )));
            }
        };
        out.push(day);
    }
    if out.is_empty() {
        return Err(EwsError::Protocol("RRULE BYDAY is empty".into()));
    }
    out.sort_unstable();
    out.dedup();
    Ok(out
        .into_iter()
        .map(|(_, name)| name)
        .collect::<Vec<_>>()
        .join(" "))
}

/// Translate the BYDAY (+ optional BYSETPOS) of a *relative*
/// monthly/yearly RRULE into EWS's `(DaysOfWeek, DayOfWeekIndex)`
/// pair. Inverse of the read path's `push_relative_byday`.
///
/// Two input shapes, matching exactly what the read path emits:
///   - **Single ordinal token** (`3WE`, `-1FR`): the ordinal
///     prefix carries the position; DaysOfWeek is the single day.
///   - **Multi-day list + BYSETPOS** (`MO,TU,WE,TH,FR` +
///     `BYSETPOS=-1`): the day-set is collapsed back into a
///     composite token (`Weekday` / `WeekendDay` / `Day`) — EWS's
///     relative recurrence takes ONE `DaysOfWeekType` value, not a
///     list, so a multi-day set is only representable when it
///     matches a known composite. A non-composite multi-day set
///     (rare; not something Aperio's UI authors) surfaces Protocol.
///
/// Position mapping: 1→First … 4→Fourth; anything ≥5 or negative
/// (RRULE's `-1` "from the end") → Last, since EWS has no "Fifth".
fn rrule_relative_byday_to_ews(byday: &str, bysetpos: Option<&str>) -> EwsResult<(String, String)> {
    let tokens: Vec<&str> = byday
        .split(',')
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Err(EwsError::Protocol("RRULE BYDAY is empty".into()));
    }

    // Single-token case: ordinal prefix lives on the token itself.
    if tokens.len() == 1 {
        let (ordinal, weekday2) = split_byday_ordinal(tokens[0]);
        let pos = ordinal
            .or_else(|| bysetpos.and_then(|s| s.parse::<i32>().ok()))
            .ok_or_else(|| {
                EwsError::Protocol(format!(
                    "relative recurrence BYDAY '{}' has no ordinal and no BYSETPOS",
                    tokens[0]
                ))
            })?;
        let day_name = byday_weekday_to_ews_name(weekday2)?;
        return Ok((day_name.to_string(), ordinal_to_index_word(pos).to_string()));
    }

    // Multi-token case: every token is a bare weekday; the position
    // comes from BYSETPOS. Collapse the day-set into a composite.
    let pos = bysetpos
        .and_then(|s| s.parse::<i32>().ok())
        .ok_or_else(|| {
            EwsError::Protocol("relative recurrence with a multi-day BYDAY needs BYSETPOS".into())
        })?;
    let mut days: Vec<EwsDay> = Vec::with_capacity(tokens.len());
    for tok in &tokens {
        let (_, weekday2) = split_byday_ordinal(tok);
        let name = byday_weekday_to_ews_name(weekday2)?;
        days.push(EwsDay::from_wire(name).expect("name came from the fixed lookup"));
    }
    let composite = ews_days_to_composite(&days).ok_or_else(|| {
        EwsError::Protocol(
            "relative recurrence day-set doesn't match an EWS composite (Day/Weekday/WeekendDay)"
                .into(),
        )
    })?;
    Ok((
        composite.to_string(),
        ordinal_to_index_word(pos).to_string(),
    ))
}

/// Split a BYDAY token into its optional leading ordinal and the
/// two-letter weekday. `"3WE"` → `(Some(3), "WE")`, `"-1FR"` →
/// `(Some(-1), "FR")`, `"WE"` → `(None, "WE")`.
fn split_byday_ordinal(tok: &str) -> (Option<i32>, &str) {
    let split_at = tok
        .char_indices()
        .find(|(_, c)| c.is_ascii_alphabetic())
        .map(|(i, _)| i)
        .unwrap_or(0);
    let (prefix, weekday) = tok.split_at(split_at);
    let ordinal = if prefix.is_empty() {
        None
    } else {
        prefix.parse::<i32>().ok()
    };
    (ordinal, weekday)
}

fn byday_weekday_to_ews_name(weekday2: &str) -> EwsResult<&'static str> {
    Ok(match weekday2 {
        "MO" => "Monday",
        "TU" => "Tuesday",
        "WE" => "Wednesday",
        "TH" => "Thursday",
        "FR" => "Friday",
        "SA" => "Saturday",
        "SU" => "Sunday",
        other => {
            return Err(EwsError::Protocol(format!(
                "RRULE BYDAY weekday not recognised: {other}"
            )));
        }
    })
}

/// EWS DayOfWeekIndex word for an RRULE ordinal. EWS tops out at
/// "Fourth" + "Last", so a fifth occurrence (`5`) or any negative
/// (`-1` = "from the end") maps to "Last".
fn ordinal_to_index_word(pos: i32) -> &'static str {
    match pos {
        1 => "First",
        2 => "Second",
        3 => "Third",
        4 => "Fourth",
        _ => "Last",
    }
}

/// Collapse a weekday set into an EWS composite token, or `None`
/// if it doesn't match one of the three EWS recognises. A single
/// day returns its own name so the caller can use one code path.
fn ews_days_to_composite(days: &[EwsDay]) -> Option<&'static str> {
    use EwsDay::*;
    // Dedup + sort into a discriminant bitmask so order/repeats in the
    // input don't matter. EwsDay is a fieldless enum (discriminants
    // 0..=6), so `1 << (d as u8)` gives a stable per-day bit.
    let mask: u8 = days.iter().fold(0u8, |acc, d| acc | (1u8 << (*d as u8)));
    let bit = |d: EwsDay| 1u8 << (d as u8);
    let weekday = bit(Monday) | bit(Tuesday) | bit(Wednesday) | bit(Thursday) | bit(Friday);
    let weekend = bit(Saturday) | bit(Sunday);
    if days.len() == 1 {
        return Some(ews_day_name(days[0]));
    }
    if mask == weekday {
        return Some("Weekday");
    }
    if mask == weekend {
        return Some("WeekendDay");
    }
    if mask == weekday | weekend {
        return Some("Day");
    }
    None
}

fn ews_day_name(d: EwsDay) -> &'static str {
    match d {
        EwsDay::Monday => "Monday",
        EwsDay::Tuesday => "Tuesday",
        EwsDay::Wednesday => "Wednesday",
        EwsDay::Thursday => "Thursday",
        EwsDay::Friday => "Friday",
        EwsDay::Saturday => "Saturday",
        EwsDay::Sunday => "Sunday",
    }
}

fn weekday_for(day: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    match day.weekday() {
        chrono::Weekday::Mon => "Monday",
        chrono::Weekday::Tue => "Tuesday",
        chrono::Weekday::Wed => "Wednesday",
        chrono::Weekday::Thu => "Thursday",
        chrono::Weekday::Fri => "Friday",
        chrono::Weekday::Sat => "Saturday",
        chrono::Weekday::Sun => "Sunday",
    }
    .to_string()
}

fn month_number_to_name(n: u32) -> Option<&'static str> {
    Some(match n {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => return None,
    })
}

/// RRULE UNTIL comes in three shapes: `YYYYMMDD`, `YYYYMMDDTHHMMSS`,
/// `YYYYMMDDTHHMMSSZ`. EWS's EndDate wants `YYYY-MM-DD` — we trim
/// time/timezone and reformat: the day an end the user typed names, and
/// the one the reader's `…T235959Z` names. Where the series' clock is known,
/// every end of a timed series is counted on it instead ([`end_date_on`]).
fn parse_until_date(until: &str) -> Option<String> {
    let trimmed = until.trim().trim_end_matches('Z');
    let date_part = trimmed.split('T').next()?;
    if date_part.len() != 8 || !date_part.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!(
        "{}-{}-{}",
        &date_part[0..4],
        &date_part[4..6],
        &date_part[6..8]
    ))
}

// ── CreateItem / UpdateItem response parsers ─────────────────────────────

// ── EWS recurrence → RRULE (inverse of rrule_to_ews_recurrence) ───────────
//
// The Outlook-style read path (SyncFolderItems / FindItem without
// CalendarView) delivers recurring series as a single master with a
// `<t:Recurrence>` child carrying the structured pattern + range.
// cal-core's `Event.recurrence.rrule` holds RFC-5545 RRULE strings,
// matching what CalDAV/iCal produce — so the bridge below
// translates the structured EWS shape into an RRULE so the frontend
// expander (`src/intl/recurrence.ts`) renders EWS series the same
// way as the other adapters.
//
// Coverage tracks the writer (rrule_to_ews_recurrence) one-to-one:
//
//   - DailyRecurrence            ↔  FREQ=DAILY[;INTERVAL=n]
//   - WeeklyRecurrence           ↔  FREQ=WEEKLY[;INTERVAL=n][;BYDAY=...]
//   - AbsoluteMonthlyRecurrence  ↔  FREQ=MONTHLY[;INTERVAL=n];BYMONTHDAY=n
//   - RelativeMonthlyRecurrence  ↔  FREQ=MONTHLY[;INTERVAL=n];BYDAY=Nxx
//   - AbsoluteYearlyRecurrence   ↔  FREQ=YEARLY;BYMONTH=n;BYMONTHDAY=n
//   - RelativeYearlyRecurrence   ↔  FREQ=YEARLY;BYMONTH=n;BYDAY=Nxx
//   - NoEndRecurrence            ↔  (no UNTIL / COUNT)
//   - NumberedRecurrence         ↔  COUNT=n
//   - EndDateRecurrence          ↔  UNTIL=YYYYMMDDT235959Z (UTC, to
//                                    match the UTC DTSTART)
//
// Relative monthly/yearly ("first Monday", "last weekday") round-trip
// in both directions now — single-day rules via the BYDAY ordinal
// prefix, composites (Day/Weekday/WeekendDay) via BYDAY + BYSETPOS.

/// Structured `<t:Recurrence>` parsed straight out of EWS XML. Each
/// pattern + range variant carries only the fields RFC 5545 needs;
/// the conversion to RRULE happens via [`Self::to_rrule`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EwsRecurrence {
    pub pattern: EwsRecurrencePattern,
    pub range: EwsRecurrenceRange,
}

/// Pattern half of an EWS recurrence (the "how often" part).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EwsRecurrencePattern {
    Daily {
        interval: u32,
    },
    Weekly {
        interval: u32,
        days_of_week: Vec<EwsDay>,
        /// EWS `<t:FirstDayOfWeek>`. Governs which day starts the week for an
        /// `INTERVAL>=2` weekly rule, so it must reach the RRULE as `WKST=` or a
        /// series that straddles the week boundary expands (and indexes) on the
        /// wrong dates. Exchange defaults it per mailbox (Sunday for en-US);
        /// absent → Monday (the RFC-5545 default).
        first_day_of_week: EwsDay,
    },
    AbsoluteMonthly {
        interval: u32,
        day_of_month: u8,
    },
    AbsoluteYearly {
        day_of_month: u8,
        month: EwsMonth,
    },
    /// "Third Wednesday of every month", "last Friday of every
    /// other month", etc. EWS's RelativeMonthlyRecurrence
    /// element. `days_of_week` is *already* expanded if the wire
    /// carried one of the composite tokens (`Day`, `Weekday`,
    /// `WeekendDay`) — single-day rules end up with one entry,
    /// composites with the set they stand for. The RRULE
    /// translation branches on the length to emit `BYDAY=Nxx`
    /// (single) or `BYDAY=xx,yy,…+BYSETPOS=N` (multi).
    RelativeMonthly {
        interval: u32,
        days_of_week: Vec<EwsDay>,
        day_of_week_index: EwsDayOfWeekIndex,
    },
    /// "Third Wednesday of March every year", etc. Yearly twin of
    /// `RelativeMonthly` — adds the `Month` element.
    RelativeYearly {
        days_of_week: Vec<EwsDay>,
        day_of_week_index: EwsDayOfWeekIndex,
        month: EwsMonth,
    },
}

/// Range half (the "when does it stop" part).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EwsRecurrenceRange {
    NoEnd,
    Numbered { occurrences: u32 },
    EndDate { end: String },
}

/// Day-of-week as EWS spells it. Carrying the variant rather than
/// the wire string keeps the RRULE translation total.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EwsDay {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl EwsDay {
    fn from_wire(s: &str) -> Option<Self> {
        Some(match s {
            "Monday" => Self::Monday,
            "Tuesday" => Self::Tuesday,
            "Wednesday" => Self::Wednesday,
            "Thursday" => Self::Thursday,
            "Friday" => Self::Friday,
            "Saturday" => Self::Saturday,
            "Sunday" => Self::Sunday,
            _ => return None,
        })
    }
    fn to_rrule(self) -> &'static str {
        match self {
            Self::Monday => "MO",
            Self::Tuesday => "TU",
            Self::Wednesday => "WE",
            Self::Thursday => "TH",
            Self::Friday => "FR",
            Self::Saturday => "SA",
            Self::Sunday => "SU",
        }
    }
}

/// Parse a `<t:DaysOfWeek>` token list into a vector of concrete
/// weekdays. EWS allows three composite shortcuts in addition to
/// the seven specific days:
///
///   - `Day` — any day of the week (all 7)
///   - `Weekday` — Mon-Fri
///   - `WeekendDay` — Sat+Sun
///
/// We expand them in-place so downstream RRULE generation only
/// ever sees a flat list of concrete days. Unknown tokens are
/// dropped silently (no crash on a future composite we haven't
/// seen — the worst case is a less-specific recurrence than the
/// server intended).
fn parse_days_of_week(s: &str) -> Vec<EwsDay> {
    use EwsDay::*;
    let mut out: Vec<EwsDay> = Vec::new();
    for tok in s.split_whitespace() {
        match tok {
            "Day" => out.extend([
                Monday, Tuesday, Wednesday, Thursday, Friday, Saturday, Sunday,
            ]),
            "Weekday" => out.extend([Monday, Tuesday, Wednesday, Thursday, Friday]),
            "WeekendDay" => out.extend([Saturday, Sunday]),
            other => {
                if let Some(d) = EwsDay::from_wire(other) {
                    out.push(d);
                }
            }
        }
    }
    out
}

/// Position-within-month for relative recurrences. EWS spells
/// these out as words on the wire; the RRULE translation maps
/// to BYSETPOS / the BYDAY ordinal prefix:
///
///   - First → 1, Second → 2, Third → 3, Fourth → 4
///   - Last → -1 (RRULE convention for "from the end")
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EwsDayOfWeekIndex {
    First,
    Second,
    Third,
    Fourth,
    Last,
}

impl EwsDayOfWeekIndex {
    fn from_wire(s: &str) -> Option<Self> {
        Some(match s {
            "First" => Self::First,
            "Second" => Self::Second,
            "Third" => Self::Third,
            "Fourth" => Self::Fourth,
            "Last" => Self::Last,
            _ => return None,
        })
    }
    fn to_rrule_pos(self) -> i32 {
        match self {
            Self::First => 1,
            Self::Second => 2,
            Self::Third => 3,
            Self::Fourth => 4,
            Self::Last => -1,
        }
    }
}

/// Calendar month as EWS spells it (full English name).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EwsMonth {
    January,
    February,
    March,
    April,
    May,
    June,
    July,
    August,
    September,
    October,
    November,
    December,
}

impl EwsMonth {
    fn from_wire(s: &str) -> Option<Self> {
        Some(match s {
            "January" => Self::January,
            "February" => Self::February,
            "March" => Self::March,
            "April" => Self::April,
            "May" => Self::May,
            "June" => Self::June,
            "July" => Self::July,
            "August" => Self::August,
            "September" => Self::September,
            "October" => Self::October,
            "November" => Self::November,
            "December" => Self::December,
            _ => return None,
        })
    }
    fn to_rrule_number(self) -> u32 {
        match self {
            Self::January => 1,
            Self::February => 2,
            Self::March => 3,
            Self::April => 4,
            Self::May => 5,
            Self::June => 6,
            Self::July => 7,
            Self::August => 8,
            Self::September => 9,
            Self::October => 10,
            Self::November => 11,
            Self::December => 12,
        }
    }
}

impl EwsRecurrence {
    /// Translate to an RFC 5545 RRULE string. Inverse of
    /// [`rrule_to_ews_recurrence`]; roundtrip-checked in tests.
    pub fn to_rrule(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        match &self.pattern {
            EwsRecurrencePattern::Daily { interval } => {
                parts.push("FREQ=DAILY".into());
                if *interval > 1 {
                    parts.push(format!("INTERVAL={interval}"));
                }
            }
            EwsRecurrencePattern::Weekly {
                interval,
                days_of_week,
                first_day_of_week,
            } => {
                parts.push("FREQ=WEEKLY".into());
                if *interval > 1 {
                    parts.push(format!("INTERVAL={interval}"));
                }
                if !days_of_week.is_empty() {
                    let csv = days_of_week
                        .iter()
                        .map(|d| d.to_rrule())
                        .collect::<Vec<_>>()
                        .join(",");
                    parts.push(format!("BYDAY={csv}"));
                }
                // WKST only changes expansion for INTERVAL>=2, but the RFC-5545
                // default is Monday, so only emit it when it actually differs —
                // keeps the common rule byte-identical to what the frontend
                // builds and validates.
                if *first_day_of_week != EwsDay::Monday {
                    parts.push(format!("WKST={}", first_day_of_week.to_rrule()));
                }
            }
            EwsRecurrencePattern::AbsoluteMonthly {
                interval,
                day_of_month,
            } => {
                parts.push("FREQ=MONTHLY".into());
                if *interval > 1 {
                    parts.push(format!("INTERVAL={interval}"));
                }
                parts.push(format!("BYMONTHDAY={day_of_month}"));
            }
            EwsRecurrencePattern::AbsoluteYearly {
                day_of_month,
                month,
            } => {
                parts.push("FREQ=YEARLY".into());
                parts.push(format!("BYMONTH={}", month.to_rrule_number()));
                parts.push(format!("BYMONTHDAY={day_of_month}"));
            }
            EwsRecurrencePattern::RelativeMonthly {
                interval,
                days_of_week,
                day_of_week_index,
            } => {
                parts.push("FREQ=MONTHLY".into());
                if *interval > 1 {
                    parts.push(format!("INTERVAL={interval}"));
                }
                push_relative_byday(&mut parts, days_of_week, *day_of_week_index);
            }
            EwsRecurrencePattern::RelativeYearly {
                days_of_week,
                day_of_week_index,
                month,
            } => {
                parts.push("FREQ=YEARLY".into());
                parts.push(format!("BYMONTH={}", month.to_rrule_number()));
                push_relative_byday(&mut parts, days_of_week, *day_of_week_index);
            }
        }
        match &self.range {
            EwsRecurrenceRange::NoEnd => {}
            EwsRecurrenceRange::Numbered { occurrences } => {
                parts.push(format!("COUNT={occurrences}"));
            }
            EwsRecurrenceRange::EndDate { end } => {
                // EWS sends EndDate as a date, possibly with a zone
                // appended (`Z` was measured on StartDate in rounds 2 and
                // 3, `+01:00` on both dates of a W. Europe series in the 8a
                // live test; a west offset such as `-05:00` is the schema's
                // form, unmeasured); `range_date` keeps the date. The series' DTSTART
                // is a UTC date-time, and RFC 5545 requires UNTIL to
                // share that value type — i.e. a UTC date-time too. A
                // bare date-only UNTIL is read as floating/local, and
                // the strict `rrule` crate used by the reminder
                // expander rejects the whole rule with
                // `DtStartUntilMismatchTimezone`, degrading the series
                // to just its master start. Emit an end-of-day UTC
                // instant so the rule validates AND the final day's
                // occurrences stay included (UNTIL is inclusive).
                // Matches the frontend's `buildRRule` (`…T235959Z`).
                // `range_date` again here: an item cached before READ_RULE 3
                // still holds the date with Exchange's zone appended.
                let compact: String = range_date(end).chars().filter(|c| *c != '-').collect();
                parts.push(format!("UNTIL={compact}T235959Z"));
            }
        }
        parts.join(";")
    }
}

/// The 1-based EWS `OccurrenceItemId` InstanceIndex of the occurrence of a
/// recurring master (recurrence `rec`, anchored at `start`) that is nearest
/// `target`.
///
/// Critically, this expands the NOMINAL pattern with NO EXDATEs: EWS
/// InstanceIndex is the position in the ORIGINAL pattern and does NOT renumber
/// when an occurrence is deleted (a deleted occurrence leaves an index "hole").
/// So the ordinal here is stable regardless of prior per-occurrence deletions —
/// which is exactly why a date-based search over live occurrences was wrong.
///
/// Expansion is in UTC to match the UTC `UNTIL` that [`EwsRecurrence::to_rrule`]
/// emits (the `rrule` crate rejects a DTSTART/UNTIL timezone mismatch). A
/// master in a non-UTC zone can therefore land the "nearest" occurrence one
/// index off at a UTC day boundary — the caller GetItem-verifies index ± 1
/// against the server, which recovers that and confirms the real date before
/// deleting. Returns `None` if the rule can't be parsed/expanded.
pub(crate) fn nominal_occurrence_index(
    rec: &EwsRecurrence,
    start: DateTime<Utc>,
    target: DateTime<Utc>,
) -> Option<u32> {
    use rrule::{RRule, RRuleSet, Tz as RruleTz};
    let body = rec.to_rrule();
    let body = body.strip_prefix("RRULE:").unwrap_or(body.as_str());
    let unvalidated: RRule<rrule::Unvalidated> = body.parse().ok()?;
    let dt_start = start.with_timezone(&RruleTz::UTC);
    let validated = unvalidated.validate(dt_start).ok()?;
    // Bound the expansion just past the target so a long series doesn't
    // over-expand; 2 days of slack absorbs any zone/DST skew at the boundary.
    let bound = (target + chrono::Duration::days(2)).with_timezone(&RruleTz::UTC);
    let set = RRuleSet::new(dt_start).rrule(validated).before(bound);
    // The expansion is already date-bounded to just past the target, so this
    // count cap only matters for an absurdly long series; 50k daily occurrences
    // is ~136 years — well past any real meeting, while still bounding a
    // pathological sub-daily rule.
    let dates = set.all(50_000).dates;
    let (pos, _) = dates
        .iter()
        .enumerate()
        .min_by_key(|(_, d)| (d.with_timezone(&Utc) - target).num_seconds().abs())?;
    u32::try_from(pos + 1).ok()
}

/// Emit the BYDAY (+ optional BYSETPOS) parts for a relative
/// monthly / yearly recurrence. Branches on the day-list size:
///
///   - **Single day** (e.g. Wednesday + Third) → `BYDAY=3WE`.
///     The ordinal prefix is RRULE's compact form and rrule.js
///     handles it identically to BYDAY=WE + BYSETPOS=3 but with
///     fewer parts.
///   - **Multiple days** (e.g. Weekday-composite + First → all
///     five workdays) → `BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1`. The
///     BYSETPOS modifier picks the chosen ordinal among the
///     candidates the month yields; that's the only way to
///     express "first weekday of the month" in RRULE.
///   - **Empty** (parser saw an unknown DaysOfWeek token) →
///     nothing pushed. The recurrence won't actually expand on
///     the frontend; better that than a malformed RRULE.
fn push_relative_byday(parts: &mut Vec<String>, days_of_week: &[EwsDay], index: EwsDayOfWeekIndex) {
    let pos = index.to_rrule_pos();
    if days_of_week.len() == 1 {
        parts.push(format!("BYDAY={pos}{}", days_of_week[0].to_rrule()));
        return;
    }
    if days_of_week.is_empty() {
        return;
    }
    let csv = days_of_week
        .iter()
        .map(|d| d.to_rrule())
        .collect::<Vec<_>>()
        .join(",");
    parts.push(format!("BYDAY={csv}"));
    parts.push(format!("BYSETPOS={pos}"));
}

/// Parse a `<t:Recurrence>...</t:Recurrence>` block (the full XML
/// fragment including the wrapping element) into a structured
/// [`EwsRecurrence`]. Returns `Err(Protocol)` only on shapes that
/// genuinely can't be represented (e.g. the response is missing
/// the pattern or range half, or carries an incomplete pattern
/// like `RelativeMonthly` without a `DayOfWeekIndex`). All six
/// EWS recurrence-pattern variants — Daily, Weekly,
/// AbsoluteMonthly, AbsoluteYearly, RelativeMonthly, RelativeYearly
/// — translate to valid RRULE on the read side.
///
/// Shares its actual walking logic with `RecurrenceWalker` so the
/// `SyncFolderItems` parser can re-use it inline (no XML-slicing
/// gymnastics required to carve out the subtree).
pub fn parse_ews_recurrence(xml: &str) -> EwsResult<EwsRecurrence> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut walker = RecurrenceWalker::default();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                walker.observe_start(local.as_slice());
            }
            Ok(XmlEvent::Text(t)) => {
                let raw = match t.unescape() {
                    Ok(c) => c.to_string(),
                    Err(_) => continue,
                };
                let s = raw.trim();
                if !s.is_empty() {
                    walker.observe_text(s);
                }
            }
            Ok(XmlEvent::End(_)) => walker.observe_end_generic(),
            Ok(XmlEvent::Eof) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(EwsError::Protocol(format!(
                    "Recurrence XML parse error: {err}"
                )));
            }
        }
        buf.clear();
    }
    walker.finish()
}

/// Convenience: parse + translate to RRULE in one step. Used by
/// callers that don't need the structured form (most read-path code).
pub fn parse_ews_recurrence_to_rrule(xml: &str) -> EwsResult<String> {
    Ok(parse_ews_recurrence(xml)?.to_rrule())
}

/// The date of a range's `EndDate`, without a zone Exchange may append to
/// it: UTC ("2026-12-31Z", measured on StartDate in rounds 2 and 3) or an
/// offset ("2026-12-31+01:00", measured on both dates of a W. Europe series
/// in the 8a live test; "2026-12-31-05:00", the schema's west form,
/// unmeasured). A value that does not open with a date is kept as it came.
fn range_date(s: &str) -> &str {
    match s.get(..10) {
        Some(day) if chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok() => day,
        _ => s,
    }
}

// ── builders (mutable scratch types used during XML walk) ─────────────────

/// Stateful walker over the contents of a `<t:Recurrence>` block.
/// Both the standalone [`parse_ews_recurrence`] and the
/// `SyncFolderItems` walker route events through this so the
/// pattern/range accumulation logic lives in exactly one place.
///
/// Usage: feed every Start/Text/End event you see while you're
/// inside the Recurrence subtree; on the matching outer End, call
/// [`Self::finish`] for the assembled value.
#[derive(Default)]
pub(crate) struct RecurrenceWalker {
    pattern: Option<PatternBuilder>,
    range: Option<RangeBuilder>,
    text_target: Option<&'static str>,
    /// Set when we encounter a recurrence shape Aperio can't
    /// translate (currently nothing — all six EWS pattern variants
    /// are supported on the read path). Kept as a hook so future
    /// EWS extensions can flag themselves here without changing
    /// the walker's signature: the walker keeps consuming the
    /// rest of the subtree quietly and surfaces the error from
    /// [`Self::finish`] instead, so one bad row doesn't abort the
    /// whole batch parse.
    unsupported: Option<&'static str>,
}

impl RecurrenceWalker {
    /// Handle a Start (or Empty) event's local-name. Infallible:
    /// unsupported recurrence shapes are recorded internally and
    /// surfaced at [`Self::finish`] time.
    ///
    /// **Why infallible matters**: a GetItem batch can carry dozens
    /// of masters and one Relative*Recurrence (e.g. "every third
    /// Wednesday") would otherwise propagate out of the parser and
    /// nuke the entire response — including all the singles and
    /// every other series in the same payload. Letting `finish`
    /// surface the error lets the caller localise the failure to
    /// the single offending row.
    pub(crate) fn observe_start(&mut self, local: &[u8]) {
        match local {
            b"dailyrecurrence" => {
                self.pattern = Some(PatternBuilder::Daily { interval: 1 });
            }
            b"weeklyrecurrence" => {
                self.pattern = Some(PatternBuilder::Weekly {
                    interval: 1,
                    days_of_week: Vec::new(),
                    // RFC-5545 default until an explicit <t:FirstDayOfWeek> arrives.
                    first_day_of_week: EwsDay::Monday,
                });
            }
            b"absolutemonthlyrecurrence" => {
                self.pattern = Some(PatternBuilder::AbsoluteMonthly {
                    interval: 1,
                    day_of_month: 1,
                });
            }
            b"absoluteyearlyrecurrence" => {
                self.pattern = Some(PatternBuilder::AbsoluteYearly {
                    day_of_month: 1,
                    month: None,
                });
            }
            b"relativemonthlyrecurrence" => {
                self.pattern = Some(PatternBuilder::RelativeMonthly {
                    interval: 1,
                    days_of_week: Vec::new(),
                    day_of_week_index: None,
                });
            }
            b"relativeyearlyrecurrence" => {
                self.pattern = Some(PatternBuilder::RelativeYearly {
                    days_of_week: Vec::new(),
                    day_of_week_index: None,
                    month: None,
                });
            }
            b"noendrecurrence" => self.range = Some(RangeBuilder::NoEnd),
            b"numberedrecurrence" => {
                self.range = Some(RangeBuilder::Numbered { occurrences: 0 });
            }
            b"enddaterecurrence" => {
                self.range = Some(RangeBuilder::EndDate { end: String::new() });
            }
            b"interval" => self.text_target = Some("interval"),
            b"daysofweek" => self.text_target = Some("days_of_week"),
            b"firstdayofweek" => self.text_target = Some("first_day_of_week"),
            b"dayofweekindex" => self.text_target = Some("day_of_week_index"),
            b"dayofmonth" => self.text_target = Some("day_of_month"),
            b"month" => self.text_target = Some("month"),
            b"numberofoccurrences" => {
                self.text_target = Some("number_of_occurrences");
            }
            b"enddate" => self.text_target = Some("end_date"),
            _ => {}
        }
    }

    /// Feed text content (already trimmed + non-empty). Routed to
    /// whichever element's child text is currently active.
    pub(crate) fn observe_text(&mut self, s: &str) {
        match self.text_target {
            Some("interval") => {
                let v = s.parse::<u32>().unwrap_or(1).max(1);
                match self.pattern.as_mut() {
                    Some(PatternBuilder::Daily { interval })
                    | Some(PatternBuilder::Weekly { interval, .. })
                    | Some(PatternBuilder::AbsoluteMonthly { interval, .. })
                    | Some(PatternBuilder::RelativeMonthly { interval, .. }) => {
                        *interval = v;
                    }
                    _ => {}
                }
            }
            Some("days_of_week") => {
                // `parse_days_of_week` honours the composite tokens
                // ("Day"/"Weekday"/"WeekendDay") and expands them
                // to the matching list of concrete weekdays — used
                // by Relative* recurrences and (in principle) by
                // any future Weekly composite shape too.
                let expanded = parse_days_of_week(s);
                match self.pattern.as_mut() {
                    Some(PatternBuilder::Weekly { days_of_week, .. })
                    | Some(PatternBuilder::RelativeMonthly { days_of_week, .. })
                    | Some(PatternBuilder::RelativeYearly { days_of_week, .. }) => {
                        days_of_week.extend(expanded);
                    }
                    _ => {}
                }
            }
            Some("first_day_of_week") => {
                if let (
                    Some(PatternBuilder::Weekly {
                        first_day_of_week, ..
                    }),
                    Some(day),
                ) = (self.pattern.as_mut(), EwsDay::from_wire(s))
                {
                    *first_day_of_week = day;
                }
            }
            Some("day_of_week_index") => {
                let idx = EwsDayOfWeekIndex::from_wire(s);
                match self.pattern.as_mut() {
                    Some(PatternBuilder::RelativeMonthly {
                        day_of_week_index, ..
                    })
                    | Some(PatternBuilder::RelativeYearly {
                        day_of_week_index, ..
                    }) => {
                        *day_of_week_index = idx;
                    }
                    _ => {}
                }
            }
            Some("day_of_month") => {
                let v = s.parse::<u8>().unwrap_or(1).clamp(1, 31);
                match self.pattern.as_mut() {
                    Some(PatternBuilder::AbsoluteMonthly { day_of_month, .. })
                    | Some(PatternBuilder::AbsoluteYearly { day_of_month, .. }) => {
                        *day_of_month = v;
                    }
                    _ => {}
                }
            }
            Some("month") => match self.pattern.as_mut() {
                Some(PatternBuilder::AbsoluteYearly { month, .. })
                | Some(PatternBuilder::RelativeYearly { month, .. }) => {
                    *month = EwsMonth::from_wire(s);
                }
                _ => {}
            },
            Some("number_of_occurrences") => {
                if let Some(RangeBuilder::Numbered { occurrences }) = self.range.as_mut() {
                    *occurrences = s.parse::<u32>().unwrap_or(0);
                }
            }
            Some("end_date") => {
                if let Some(RangeBuilder::EndDate { end }) = self.range.as_mut() {
                    *end = range_date(s).to_string();
                }
            }
            _ => {}
        }
    }

    /// Handle any End event by clearing the active text target.
    /// The caller is responsible for tracking when the OUTER
    /// `</t:Recurrence>` arrives.
    pub(crate) fn observe_end_generic(&mut self) {
        self.text_target = None;
    }

    /// Assemble the parsed recurrence. Errors on:
    ///   - unsupported shapes recorded during the walk
    ///     (Relative* recurrences),
    ///   - missing pattern element (server didn't include one,
    ///     or only included an unsupported one),
    ///   - missing / incomplete range element.
    pub(crate) fn finish(self) -> EwsResult<EwsRecurrence> {
        if let Some(name) = self.unsupported {
            return Err(EwsError::Protocol(format!(
                "{name} is not supported by Aperio yet",
            )));
        }
        let pattern = self
            .pattern
            .ok_or_else(|| EwsError::Protocol("Recurrence missing pattern element".into()))?
            .finish()?;
        let range = self
            .range
            .ok_or_else(|| EwsError::Protocol("Recurrence missing range element".into()))?
            .finish()?;
        Ok(EwsRecurrence { pattern, range })
    }
}

enum PatternBuilder {
    Daily {
        interval: u32,
    },
    Weekly {
        interval: u32,
        days_of_week: Vec<EwsDay>,
        /// EWS `<t:FirstDayOfWeek>`. Governs which day starts the week for an
        /// `INTERVAL>=2` weekly rule, so it must reach the RRULE as `WKST=` or a
        /// series that straddles the week boundary expands (and indexes) on the
        /// wrong dates. Exchange defaults it per mailbox (Sunday for en-US);
        /// absent → Monday (the RFC-5545 default).
        first_day_of_week: EwsDay,
    },
    AbsoluteMonthly {
        interval: u32,
        day_of_month: u8,
    },
    AbsoluteYearly {
        day_of_month: u8,
        month: Option<EwsMonth>,
    },
    RelativeMonthly {
        interval: u32,
        days_of_week: Vec<EwsDay>,
        day_of_week_index: Option<EwsDayOfWeekIndex>,
    },
    RelativeYearly {
        days_of_week: Vec<EwsDay>,
        day_of_week_index: Option<EwsDayOfWeekIndex>,
        month: Option<EwsMonth>,
    },
}

impl PatternBuilder {
    fn finish(self) -> EwsResult<EwsRecurrencePattern> {
        match self {
            Self::Daily { interval } => Ok(EwsRecurrencePattern::Daily { interval }),
            Self::Weekly {
                interval,
                days_of_week,
                first_day_of_week,
            } => Ok(EwsRecurrencePattern::Weekly {
                interval,
                days_of_week,
                first_day_of_week,
            }),
            Self::AbsoluteMonthly {
                interval,
                day_of_month,
            } => Ok(EwsRecurrencePattern::AbsoluteMonthly {
                interval,
                day_of_month,
            }),
            Self::AbsoluteYearly {
                day_of_month,
                month,
            } => {
                let month = month.ok_or_else(|| {
                    EwsError::Protocol("AbsoluteYearlyRecurrence missing Month".into())
                })?;
                Ok(EwsRecurrencePattern::AbsoluteYearly {
                    day_of_month,
                    month,
                })
            }
            Self::RelativeMonthly {
                interval,
                days_of_week,
                day_of_week_index,
            } => {
                let day_of_week_index = day_of_week_index.ok_or_else(|| {
                    EwsError::Protocol("RelativeMonthlyRecurrence missing DayOfWeekIndex".into())
                })?;
                if days_of_week.is_empty() {
                    return Err(EwsError::Protocol(
                        "RelativeMonthlyRecurrence missing DaysOfWeek".into(),
                    ));
                }
                Ok(EwsRecurrencePattern::RelativeMonthly {
                    interval,
                    days_of_week,
                    day_of_week_index,
                })
            }
            Self::RelativeYearly {
                days_of_week,
                day_of_week_index,
                month,
            } => {
                let day_of_week_index = day_of_week_index.ok_or_else(|| {
                    EwsError::Protocol("RelativeYearlyRecurrence missing DayOfWeekIndex".into())
                })?;
                let month = month.ok_or_else(|| {
                    EwsError::Protocol("RelativeYearlyRecurrence missing Month".into())
                })?;
                if days_of_week.is_empty() {
                    return Err(EwsError::Protocol(
                        "RelativeYearlyRecurrence missing DaysOfWeek".into(),
                    ));
                }
                Ok(EwsRecurrencePattern::RelativeYearly {
                    days_of_week,
                    day_of_week_index,
                    month,
                })
            }
        }
    }
}

enum RangeBuilder {
    NoEnd,
    Numbered { occurrences: u32 },
    EndDate { end: String },
}

/// Scratch type used while walking a single `<t:Occurrence>`
/// child of `<t:ModifiedOccurrences>`. Becomes a
/// [`ModifiedOccurrence`] on completion.
#[derive(Default)]
struct ModifiedOccurrenceBuilder {
    item_id: String,
    change_key: Option<String>,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    original_start: Option<DateTime<Utc>>,
}

impl ModifiedOccurrenceBuilder {
    fn finish(self) -> Option<ModifiedOccurrence> {
        // All three time fields + item_id are mandatory per the EWS
        // schema. A missing one means a malformed response — drop
        // the override rather than emitting a half-built event that
        // would surface at the wrong time.
        Some(ModifiedOccurrence {
            item_id: if self.item_id.is_empty() {
                return None;
            } else {
                self.item_id
            },
            change_key: self.change_key,
            start: self.start?,
            end: self.end?,
            original_start: self.original_start?,
            // Both filled later by the per-occurrence GetItem enrichment; the
            // inline ModifiedOccurrences shape carries neither the cancelled
            // flag nor anything the occurrence owns.
            cancelled: false,
            own: None,
        })
    }
}

impl RangeBuilder {
    fn finish(self) -> EwsResult<EwsRecurrenceRange> {
        match self {
            Self::NoEnd => Ok(EwsRecurrenceRange::NoEnd),
            Self::Numbered { occurrences } => {
                if occurrences == 0 {
                    return Err(EwsError::Protocol(
                        "NumberedRecurrence missing or zero NumberOfOccurrences".into(),
                    ));
                }
                Ok(EwsRecurrenceRange::Numbered { occurrences })
            }
            Self::EndDate { end } => {
                if end.is_empty() {
                    return Err(EwsError::Protocol(
                        "EndDateRecurrence missing EndDate".into(),
                    ));
                }
                Ok(EwsRecurrenceRange::EndDate { end })
            }
        }
    }
}

/// Pulled-out version of the ItemId attribute pair so the api layer
/// can hand the ChangeKey back to the caller as the new ETag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRef {
    pub id: String,
    pub change_key: Option<String>,
}

/// Parse a `CreateItemResponse` / `UpdateItemResponse` and return
/// the first item's `<t:ItemId>` attributes. Both responses share
/// the same envelope shape (`m:*Response` → `m:ResponseMessages` →
/// `m:*ResponseMessage` → `m:Items` → `t:CalendarItem` →
/// `t:ItemId`), so one parser covers both.
///
/// `check_for_fault` already ran by the time we get here, so the
/// `ResponseClass="Success"` invariant holds. We only have to walk
/// to the first ItemId, read attributes, and return.
pub fn parse_first_item_id(xml: &str) -> EwsResult<ItemRef> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                let local = e.local_name().as_ref().to_ascii_lowercase();
                if local == b"itemid" {
                    let mut id = String::new();
                    let mut ck: Option<String> = None;
                    for a in e.attributes().flatten() {
                        let key = a.key.as_ref();
                        if key.eq_ignore_ascii_case(b"Id") {
                            id = String::from_utf8_lossy(&a.value).into_owned();
                        } else if key.eq_ignore_ascii_case(b"ChangeKey") {
                            ck = Some(String::from_utf8_lossy(&a.value).into_owned());
                        }
                    }
                    if id.is_empty() {
                        return Err(EwsError::Protocol(
                            "ItemId element missing Id attribute".into(),
                        ));
                    }
                    return Ok(ItemRef { id, change_key: ck });
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!("xml parse: {err}")));
            }
            _ => {}
        }
        buf.clear();
    }
    Err(EwsError::Protocol(
        "response did not contain an ItemId".into(),
    ))
}

/// Parse a `GetServerTimeZonesResponse` into the Windows zone ids the server
/// knows: the `Id` of every `<t:TimeZoneDefinition>`. The display `Name` is in
/// the server's language and is not read. `check_for_fault` already ran.
pub fn parse_server_time_zones(xml: &str) -> EwsResult<ServerTimeZones> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut ids = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => {
                if e.local_name()
                    .as_ref()
                    .eq_ignore_ascii_case(b"TimeZoneDefinition")
                {
                    let id = e
                        .attributes()
                        .flatten()
                        .find(|a| a.key.as_ref().eq_ignore_ascii_case(b"Id"))
                        .map(|a| String::from_utf8_lossy(&a.value).into_owned());
                    match id {
                        Some(id) if !id.is_empty() => ids.push(id),
                        _ => {
                            return Err(EwsError::Protocol(
                                "TimeZoneDefinition element missing Id attribute".into(),
                            ));
                        }
                    }
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(err) => {
                return Err(EwsError::Protocol(format!("xml parse: {err}")));
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(ServerTimeZones::new(ids))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── reminders after the start (TODO B7 222) ───────────────────────────
    fn after_start_rel(minutes_before: i64) -> Reminder {
        Reminder {
            kind: ReminderKind::Relative { minutes_before },
            sound: None,
        }
    }

    #[test]
    fn the_one_exchange_reminder_is_never_after_the_start() {
        // ReminderMinutesBeforeStart is 0 and up; the first reminder BEFORE
        // the start takes the slot, one after it is left out.
        assert_eq!(
            first_relative_reminder_minutes(&[after_start_rel(-10), after_start_rel(15)]),
            Some(15)
        );
        assert_eq!(
            first_relative_reminder_minutes(&[after_start_rel(0)]),
            Some(0)
        );
        assert_eq!(
            first_relative_reminder_minutes(&[after_start_rel(-10)]),
            None
        );
    }

    #[test]
    fn parses_get_user_availability_busy_blocks_by_mailbox_order() {
        // Two mailboxes, in request order. The first has a busy and a
        // tentative block (both count) plus a Free block (dropped); the
        // second errored (no CalendarEventArray) and must degrade to an
        // empty slot list rather than abort the whole parse.
        let xml = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:GetUserAvailabilityResponse>
      <m:FreeBusyResponseArray>
        <m:FreeBusyResponse>
          <m:ResponseMessage ResponseClass="Success">
            <m:ResponseCode>NoError</m:ResponseCode>
          </m:ResponseMessage>
          <m:FreeBusyView>
            <t:FreeBusyViewType>Detailed</t:FreeBusyViewType>
            <t:CalendarEventArray>
              <t:CalendarEvent>
                <t:StartTime>2026-06-01T09:00:00</t:StartTime>
                <t:EndTime>2026-06-01T10:00:00</t:EndTime>
                <t:BusyType>Busy</t:BusyType>
              </t:CalendarEvent>
              <t:CalendarEvent>
                <t:StartTime>2026-06-01T12:00:00</t:StartTime>
                <t:EndTime>2026-06-01T12:30:00</t:EndTime>
                <t:BusyType>Tentative</t:BusyType>
              </t:CalendarEvent>
              <t:CalendarEvent>
                <t:StartTime>2026-06-01T15:00:00</t:StartTime>
                <t:EndTime>2026-06-01T16:00:00</t:EndTime>
                <t:BusyType>Free</t:BusyType>
              </t:CalendarEvent>
            </t:CalendarEventArray>
          </m:FreeBusyView>
        </m:FreeBusyResponse>
        <m:FreeBusyResponse>
          <m:ResponseMessage ResponseClass="Error">
            <m:MessageText>Unable to resolve e-mail address.</m:MessageText>
            <m:ResponseCode>ErrorMailRecipientNotFound</m:ResponseCode>
          </m:ResponseMessage>
        </m:FreeBusyResponse>
      </m:FreeBusyResponseArray>
    </m:GetUserAvailabilityResponse>
  </s:Body>
</s:Envelope>"#;
        let emails = ["alice@example.com", "ghost@example.com"];
        let fb = parse_get_user_availability(xml, &emails).expect("parse availability");
        assert_eq!(fb.len(), 2);
        // First mailbox: Busy + Tentative kept, Free dropped → 2 slots,
        // mapped to the address by position.
        assert_eq!(fb[0].email, "alice@example.com");
        assert_eq!(fb[0].slots.len(), 2);
        assert_eq!(
            fb[0].slots[0].start,
            "2026-06-01T09:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert_eq!(
            fb[0].slots[0].end,
            "2026-06-01T10:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert_eq!(
            fb[0].slots[1].start,
            "2026-06-01T12:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        // Second mailbox errored → empty, but still present and labelled.
        assert_eq!(fb[1].email, "ghost@example.com");
        assert!(fb[1].slots.is_empty());
    }

    #[test]
    fn parses_find_folder_response_with_multiple_folders() {
        let xml = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:FindFolderResponse>
      <m:ResponseMessages>
        <m:FindFolderResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:RootFolder>
            <t:Folders>
              <t:CalendarFolder>
                <t:FolderId Id="AAMkAGI2TH" ChangeKey="CQAAABYAAA"/>
                <t:DisplayName>Kalender</t:DisplayName>
              </t:CalendarFolder>
              <t:CalendarFolder>
                <t:FolderId Id="AAMkAGI2WORK"/>
                <t:DisplayName>Arbeit</t:DisplayName>
              </t:CalendarFolder>
            </t:Folders>
          </m:RootFolder>
        </m:FindFolderResponseMessage>
      </m:ResponseMessages>
    </m:FindFolderResponse>
  </s:Body>
</s:Envelope>"#;
        let parsed = parse_find_folder_response(xml).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].folder_id, "AAMkAGI2TH");
        assert_eq!(parsed[0].change_key.as_deref(), Some("CQAAABYAAA"));
        assert_eq!(parsed[0].display_name, "Kalender");
        assert_eq!(parsed[1].folder_id, "AAMkAGI2WORK");
        assert!(parsed[1].change_key.is_none());
        assert_eq!(parsed[1].display_name, "Arbeit");
    }

    #[test]
    fn to_calendar_uses_stable_folder_id_ignoring_change_key() {
        // Even when the folder reports a ChangeKey, the calendar id is
        // the bare folder EntryID — the volatile ChangeKey is kept out
        // of the identity so the id stays stable across sessions.
        let folder = ParsedFolder {
            folder_id: "FID".into(),
            change_key: Some("CK".into()),
            display_name: "Work".into(),
        };
        let cal = to_calendar(folder, false);
        assert_eq!(cal.id, "FID");
        assert_eq!(cal.name, "Work");
        assert!(!cal.read_only);
        // Both ways to invite, the provider's named (DESIGN-invitation-file.md).
        assert!(cal.supports_scheduling && cal.invites_by_file);
        assert_eq!(cal.notifier_name.as_deref(), Some("Exchange"));
    }

    /// Decision 97a, T8: a calendar Exchange lists keeps exactly the zones
    /// the adapter writes with a Windows id, over every zone tzdata names, in
    /// their canonical names; of the zones the list offers, the four the
    /// design names are left out (22a). Its end keeps a zone of its own (3d),
    /// a changed occurrence none (E11).
    #[test]
    fn a_calendar_lists_the_zones_the_adapter_writes() {
        use crate::windows_tz::{windows_zone_for, WindowsZoneWrite};
        use std::collections::BTreeSet;

        let folder = ParsedFolder {
            folder_id: "FID".into(),
            change_key: None,
            display_name: "Work".into(),
        };
        let cal = to_calendar(folder, false);
        let cal_core::CalendarZones::Only(listed) = &cal.time_zones else {
            panic!("Exchange stores only some zones");
        };
        let listed: BTreeSet<&str> = listed.iter().map(String::as_str).collect();
        let written: BTreeSet<&str> = cal_core::Zone::all()
            .filter_map(|zone| cal_core::canonical_zone(zone.name()))
            .filter(|zone| matches!(windows_zone_for(Some(zone), None), WindowsZoneWrite::Id(_)))
            .collect();
        assert_eq!(listed, written);
        for zone in &listed {
            assert_eq!(
                cal_core::canonical_zone(zone),
                Some(*zone),
                "{zone} is canonical"
            );
        }
        let left_out: BTreeSet<&str> = cal_core::listed_zones()
            .iter()
            .copied()
            .filter(|zone| !cal.time_zones.stores(zone))
            .collect();
        assert_eq!(
            left_out,
            BTreeSet::from([
                "America/Scoresbysund",
                "Antarctica/Casey",
                "Antarctica/Troll",
                "Antarctica/Vostok"
            ])
        );
        assert!(cal.end_zone);
        assert!(!cal.occurrence_zone);
    }

    #[test]
    fn split_calendar_id_roundtrips() {
        let (fid, ck) = split_calendar_id("FID|CK");
        assert_eq!(fid, "FID");
        assert_eq!(ck.as_deref(), Some("CK"));
        let (fid, ck) = split_calendar_id("BAREFID");
        assert_eq!(fid, "BAREFID");
        assert!(ck.is_none());
    }

    #[test]
    fn parses_find_item_response_with_full_payload() {
        let xml = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:FindItemResponse>
      <m:ResponseMessages>
        <m:FindItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:RootFolder TotalItemsInView="1">
            <t:Items>
              <t:CalendarItem>
                <t:ItemId Id="IID-1" ChangeKey="ICK-1"/>
                <t:Subject>Sync</t:Subject>
                <t:Body BodyType="Text">Standup notes</t:Body>
                <t:DateTimeCreated>2026-05-19T08:00:00Z</t:DateTimeCreated>
                <t:LastModifiedTime>2026-05-19T09:30:00Z</t:LastModifiedTime>
                <t:ReminderIsSet>true</t:ReminderIsSet>
                <t:ReminderMinutesBeforeStart>10</t:ReminderMinutesBeforeStart>
                <t:Start>2026-05-20T08:00:00Z</t:Start>
                <t:End>2026-05-20T08:30:00Z</t:End>
                <t:Location>Online</t:Location>
                <t:IsAllDayEvent>false</t:IsAllDayEvent>
                <t:IsRecurring>false</t:IsRecurring>
                <t:IsCancelled>true</t:IsCancelled>
                <t:AppointmentState>7</t:AppointmentState>
              </t:CalendarItem>
            </t:Items>
          </m:RootFolder>
        </m:FindItemResponseMessage>
      </m:ResponseMessages>
    </m:FindItemResponse>
  </s:Body>
</s:Envelope>"#;
        let items = parse_find_item_response(xml).unwrap();
        assert_eq!(items.len(), 1);
        let it = &items[0];
        assert_eq!(it.item_id, "IID-1");
        assert_eq!(it.change_key.as_deref(), Some("ICK-1"));
        assert_eq!(it.subject, "Sync");
        assert_eq!(it.body.as_deref(), Some("Standup notes"));
        assert_eq!(it.location.as_deref(), Some("Online"));
        assert!(!it.is_all_day);
        assert!(!it.is_recurring);
        assert!(it.cancelled);
        assert_eq!(it.appointment_state, Some(7));
        assert!(it.reminder_is_set);
        assert_eq!(it.reminder_minutes_before_start, Some(10));
        assert_eq!(it.start.unwrap().to_rfc3339(), "2026-05-20T08:00:00+00:00");
        assert_eq!(it.end.unwrap().to_rfc3339(), "2026-05-20T08:30:00+00:00");
    }

    #[test]
    fn parses_find_item_response_with_zero_items() {
        let xml = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:FindItemResponse>
      <m:ResponseMessages>
        <m:FindItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:RootFolder TotalItemsInView="0">
            <t:Items/>
          </m:RootFolder>
        </m:FindItemResponseMessage>
      </m:ResponseMessages>
    </m:FindItemResponse>
  </s:Body>
</s:Envelope>"#;
        let items = parse_find_item_response(xml).unwrap();
        assert!(items.is_empty());
    }

    #[test]
    fn to_event_maps_reminder_and_etag() {
        let item = ParsedItem {
            my_response_type: None,
            uid: None,
            invites_by_file: false,
            item_id: "IID".into(),
            change_key: Some("ICK".into()),
            subject: "Lunch".into(),
            body: None,
            location: Some("Cafe".into()),
            start: Some("2026-05-20T11:30:00Z".parse().unwrap()),
            end: Some("2026-05-20T12:30:00Z".parse().unwrap()),
            is_all_day: false,
            is_recurring: false,
            reminder_is_set: true,
            reminder_minutes_before_start: Some(15),
            created: Some("2026-05-19T08:00:00Z".parse().unwrap()),
            last_modified: Some("2026-05-19T09:00:00Z".parse().unwrap()),
            item_type: None,
            start_time_zone: None,
            end_time_zone: None,
            start_zone_definition: None,
            end_zone_definition: None,
            original_start: None,
            recurrence: None,
            deleted_occurrence_starts: Vec::new(),
            modified_occurrences: Vec::new(),
            organizer: None,
            attendees: Vec::new(),
            detail_fetched: false,
            cancelled: false,
            appointment_state: None,
        };
        let ev = to_event(item, "FID|CK").unwrap();
        // No `<t:CalendarItemType>` element → defaults to Single,
        // which encodes with the `S:` prefix in the Aperio id.
        assert_eq!(ev.id, "S:IID|ICK");
        assert_eq!(ev.calendar_id, "FID|CK");
        assert_eq!(ev.title, "Lunch");
        assert_eq!(ev.reminders.len(), 1);
        match &ev.reminders[0].kind {
            ReminderKind::Relative { minutes_before } => assert_eq!(*minutes_before, 15),
            other => panic!("expected Relative reminder, got {other:?}"),
        }
        assert_eq!(ev.etag.as_deref(), Some("ICK"));
    }

    #[test]
    fn to_event_maps_cancelled() {
        // A cancelled EWS meeting (IsCancelled=true) carries the flag onto the
        // Event so the host suppresses its reminders + can hide it.
        let item = ParsedItem {
            item_id: "IID".into(),
            subject: "Canceled: Sync".into(),
            start: Some("2026-05-20T12:00:00Z".parse().unwrap()),
            end: Some("2026-05-20T12:30:00Z".parse().unwrap()),
            cancelled: true,
            ..Default::default()
        };
        let ev = to_event(item, "FID|CK").unwrap();
        assert!(ev.cancelled);
    }

    #[test]
    fn to_event_maps_cancelled_via_appointment_state() {
        // Some Exchange configs leave IsCancelled=false on the attendee's copy
        // but flip the asfCanceled (0x4) bit in AppointmentState. The 0x5 here
        // = asfMeeting(1) | asfCanceled(4).
        let item = ParsedItem {
            item_id: "IID".into(),
            subject: "Team Standup".into(),
            start: Some("2026-05-20T12:00:00Z".parse().unwrap()),
            end: Some("2026-05-20T12:30:00Z".parse().unwrap()),
            cancelled: false,
            appointment_state: Some(5),
            ..Default::default()
        };
        let ev = to_event(item, "FID|CK").unwrap();
        assert!(ev.cancelled);
    }

    #[test]
    fn to_event_subject_prefix_alone_is_not_cancelled() {
        // A localized "Abgesagt:" prefix WITHOUT IsCancelled or the asfCanceled
        // bit must NOT be treated as cancelled: Exchange's auto-processing that
        // prepends the prefix also sets IsCancelled, so a prefix-only subject is
        // a user-authored title ("Abgesagt: Vertretung klären"), not a real
        // cancellation. Flagging it would wrongly dim a live meeting and suppress
        // its reminders.
        let item = ParsedItem {
            item_id: "IID".into(),
            subject: "Abgesagt: Vertretung klären".into(),
            start: Some("2026-05-20T12:00:00Z".parse().unwrap()),
            end: Some("2026-05-20T12:30:00Z".parse().unwrap()),
            cancelled: false,
            appointment_state: Some(3), // asfMeeting|asfReceived, no cancel bit
            ..Default::default()
        };
        let ev = to_event(item, "FID|CK").unwrap();
        assert!(!ev.cancelled);
    }

    #[test]
    fn to_event_not_cancelled_for_ordinary_meeting() {
        // A normal received meeting: no cancel bit, ordinary subject.
        let item = ParsedItem {
            item_id: "IID".into(),
            subject: "Termin abgesagt? bitte klären".into(),
            start: Some("2026-05-20T12:00:00Z".parse().unwrap()),
            end: Some("2026-05-20T12:30:00Z".parse().unwrap()),
            cancelled: false,
            appointment_state: Some(3),
            ..Default::default()
        };
        let ev = to_event(item, "FID|CK").unwrap();
        assert!(!ev.cancelled);
    }

    #[test]
    fn to_event_errors_when_start_missing() {
        let item = ParsedItem {
            item_id: "IID".into(),
            subject: "Bad".into(),
            ..Default::default()
        };
        let err = to_event(item, "FID").unwrap_err();
        match err {
            EwsError::Protocol(m) => assert!(m.contains("Start")),
            other => panic!("expected Protocol, got {other:?}"),
        }
    }

    // ── Write-side tests ─────────────────────────────────────────────────

    fn new_event_min(title: &str) -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: title.into(),
            description: None,
            location: None,
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            keeps_invitation: false,
            invites_by_file: false,
        }
    }

    #[test]
    fn new_event_to_calendar_item_xml_renders_required_fields() {
        let ev = new_event_min("Standup");
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(xml.contains("<t:Subject>Standup</t:Subject>"));
        assert!(xml.contains("<t:Start>2026-05-20T08:00:00Z</t:Start>"));
        assert!(xml.contains("<t:End>2026-05-20T09:00:00Z</t:End>"));
        // No description / location / reminder → those tags must
        // be absent so EWS doesn't choke on empty values.
        assert!(!xml.contains("<t:Body"));
        assert!(!xml.contains("<t:Location>"));
        assert!(xml.contains("<t:ReminderIsSet>false</t:ReminderIsSet>"));
    }

    /// An imported appointment keeps its file's UID (I4), written before Start
    /// as the schema orders it; a create without one writes none, and the
    /// event the create hands back carries the one written.
    #[test]
    fn a_kept_uid_is_written_before_the_start() {
        let mut ev = new_event_min("Imported");
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(!xml.contains("<t:UID>"), "{xml}");
        ev.uid_to_keep = Some("  ".into());
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(!xml.contains("<t:UID>"), "a blank one is none: {xml}");
        ev.uid_to_keep = Some(" a&b@example.test ".into());
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        let uid = xml
            .find("<t:UID>a&amp;b@example.test</t:UID>")
            .expect("the UID");
        assert!(uid < xml.find("<t:Start>").unwrap(), "{xml}");
        let created = crate::api::build_event_from_new(
            &ev,
            "cal",
            EventIdKind::Single,
            "ITEM",
            Some("CK".into()),
        );
        assert_eq!(created.ical_uid.as_deref(), Some("a&b@example.test"));
    }

    #[test]
    fn new_event_to_calendar_item_xml_emits_reminder_minutes() {
        let mut ev = new_event_min("Sync");
        ev.reminders = vec![Reminder {
            kind: ReminderKind::Relative { minutes_before: 10 },
            sound: None,
        }];
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(xml.contains("<t:ReminderIsSet>true</t:ReminderIsSet>"));
        assert!(xml.contains("<t:ReminderMinutesBeforeStart>10</t:ReminderMinutesBeforeStart>"));
    }

    #[test]
    fn new_event_to_calendar_item_xml_emits_start_time_zone_for_zoned_master() {
        let mut ev = new_event_min("OAGDU");
        ev.recurrence = Some(EventRecurrence {
            rrule: "FREQ=MONTHLY;BYDAY=2SU".into(),
            exceptions: Vec::new(),
        });
        ev.tzid = Some("America/New_York".into());
        ev.end_tzid = ev.tzid.clone();
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        // IANA → the Windows id Exchange expects, emitted AFTER <t:Recurrence>
        // (the CalendarItemType element order).
        assert!(
            xml.contains(r#"<t:StartTimeZone Id="Eastern Standard Time"/>"#),
            "{xml}"
        );
        assert!(xml.contains(r#"<t:EndTimeZone Id="Eastern Standard Time"/>"#));
        let rec_pos = xml.find("<t:Recurrence>").expect("recurrence present");
        let tz_pos = xml.find("<t:StartTimeZone").expect("StartTimeZone present");
        assert!(tz_pos > rec_pos, "StartTimeZone must follow Recurrence");
    }

    /// A weekly master with `tzid`, for the update tests.
    fn zoned_master(tzid: Option<&str>) -> Event {
        Event {
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            zones_read_only: false,
            organized_elsewhere: false,
            id: "IID|CK".into(),
            calendar_id: "FID|FK".into(),
            title: "Weekly".into(),
            description: None,
            location: None,
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            tzid: tzid.map(str::to_string),
            end_tzid: tzid.map(str::to_string),
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            created_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            updated_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            etag: Some("CK".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    /// A create and an update write the zone by `windows_tz`'s one rule: a
    /// device spelling resolves first, a merged place writes its target's id,
    /// the ids the hand table got wrong are CLDR's, and a UTC name writes none.
    /// A zone Exchange cannot store refuses both by name (decision 98a).
    #[test]
    fn create_and_update_write_the_zone_by_the_one_rule() {
        for (tzid, detail) in [
            ("Antarctica/Troll", "Antarctica/Troll no-windows-zone"),
            ("America/Scoresbysund", "America/Scoresbysund other-clock"),
        ] {
            let mut create = new_event_min("Zoned");
            create.recurrence = Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            });
            create.tzid = Some(tzid.into());
            create.end_tzid = create.tzid.clone();
            let want = cal_core::WriteRefusal::SeriesZoneNotStorable.message(detail);
            match new_event_to_calendar_item_xml(&create) {
                Err(EwsError::Protocol(message)) => assert_eq!(message, want, "create {tzid}"),
                other => panic!("create {tzid}: {other:?}"),
            }
            match event_to_update_field_xml(&zoned_master(Some(tzid))) {
                Err(EwsError::Protocol(message)) => assert_eq!(message, want, "update {tzid}"),
                other => panic!("update {tzid}: {other:?}"),
            }
        }
        let cases = [
            ("Asia/Calcutta", Some("India Standard Time")),
            ("Asia/Beirut", Some("Middle East Standard Time")),
            ("Europe/Amsterdam", Some("Romance Standard Time")),
            ("UTC", None),
            ("Etc/UTC", None),
        ];
        for (tzid, windows) in cases {
            let mut create = new_event_min("Zoned");
            create.recurrence = Some(EventRecurrence {
                rrule: "FREQ=MONTHLY;BYDAY=2SU".into(),
                exceptions: Vec::new(),
            });
            create.tzid = Some(tzid.into());
            create.end_tzid = create.tzid.clone();
            let xml = new_event_to_calendar_item_xml(&create).unwrap();
            let (set, del) = event_to_update_field_xml(&zoned_master(Some(tzid))).unwrap();
            // Whatever the zone, an update never deletes the zone fields: what
            // Exchange keeps when none is sent is the live test's question.
            assert!(!del.contains("TimeZone"), "update {tzid} deletes: {del}");
            match windows {
                Some(windows) => {
                    let start = format!(r#"<t:StartTimeZone Id="{windows}"/>"#);
                    let end = format!(r#"<t:EndTimeZone Id="{windows}"/>"#);
                    assert!(
                        xml.contains(&start) && xml.contains(&end),
                        "create {tzid}: {xml}"
                    );
                    assert!(
                        set.contains(&start) && set.contains(&end),
                        "update {tzid}: {set}"
                    );
                }
                None => {
                    assert!(!xml.contains("TimeZone"), "create {tzid}: {xml}");
                    assert!(!set.contains("TimeZone"), "update {tzid}: {set}");
                }
            }
        }
    }

    /// Decision 46a: an all-day series writes no zone on create or update,
    /// whatever zone it stores (Outlook's, or one kept from a timed series).
    /// Live test round 2: a zone makes Exchange stretch it over more days.
    #[test]
    fn an_all_day_series_writes_no_zone() {
        for tzid in ["Europe/Berlin", "America/Los_Angeles", "Asia/Calcutta"] {
            let mut create = new_event_min("All-day");
            create.all_day = true;
            create.start = "2026-10-18T22:00:00Z".parse().unwrap();
            create.end = "2026-10-19T22:00:00Z".parse().unwrap();
            create.recurrence = Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
                exceptions: Vec::new(),
            });
            create.tzid = Some(tzid.into());
            create.end_tzid = create.tzid.clone();
            let xml = new_event_to_calendar_item_xml(&create).unwrap();
            assert!(
                xml.contains("<t:IsAllDayEvent>true</t:IsAllDayEvent>"),
                "{xml}"
            );
            assert!(!xml.contains("TimeZone"), "create all-day {tzid}: {xml}");

            let mut master = zoned_master(Some(tzid));
            master.all_day = true;
            let (set, del) = event_to_update_field_xml(&master).unwrap();
            assert!(!set.contains("TimeZone"), "update all-day {tzid}: {set}");
            assert!(
                !del.contains("TimeZone"),
                "update all-day {tzid} deletes: {del}"
            );

            // The same series with a time still writes its zone.
            master.all_day = false;
            let (set, _) = event_to_update_field_xml(&master).unwrap();
            assert!(
                set.contains("<t:StartTimeZone Id="),
                "update timed {tzid}: {set}"
            );
        }
    }

    /// Decision 41a: the server is asked which ids it knows, because Exchange
    /// 2019 refuses the whole save over one it does not (live test A9). The
    /// ids it knows are written, in the server's case or not. One it does not
    /// know refuses the create and an update that writes the zone, by name
    /// (decision 98a); an update that writes no zone still saves. A server
    /// that could not be asked, or knows none, gets the CLDR ids.
    #[test]
    fn a_zone_the_server_does_not_know_refuses_the_write() {
        let server = ServerTimeZones::new(["w. europe standard time", "UTC"]);
        let written = |tzid: &str, zones: Option<&ServerTimeZones>| {
            let mut create = new_event_min("Zoned");
            create.recurrence = Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            });
            create.tzid = Some(tzid.into());
            create.end_tzid = create.tzid.clone();
            let xml = new_event_to_calendar_item_xml_on(&create, zones);
            let set = event_to_update_field_xml_on(
                &zoned_master(Some(tzid)),
                None,
                zones,
                EventIdKind::RecurringMaster,
            )
            .map(|(set, _)| set);
            (xml, set)
        };

        let (xml, set) = written("Europe/Berlin", Some(&server));
        let (xml, set) = (xml.unwrap(), set.unwrap());
        let start = r#"<t:StartTimeZone Id="W. Europe Standard Time"/>"#;
        assert!(xml.contains(start), "create Berlin: {xml}");
        assert!(set.contains(start), "update Berlin: {set}");

        let want =
            cal_core::WriteRefusal::SeriesZoneNotStorable.message("Africa/Sao_Tome not-on-server");
        let (xml, set) = written("Africa/Sao_Tome", Some(&server));
        match (xml, set) {
            (Err(EwsError::Protocol(create)), Err(EwsError::Protocol(update))) => {
                assert_eq!(create, want, "create Sao Tome");
                assert_eq!(update, want, "update Sao Tome");
            }
            other => panic!("Sao Tome: {other:?}"),
        }

        for zones in [None, Some(&ServerTimeZones::default())] {
            let (xml, _) = written("Africa/Sao_Tome", zones);
            let xml = xml.unwrap();
            assert!(
                xml.contains(r#"<t:StartTimeZone Id="Sao Tome Standard Time"/>"#),
                "create Sao Tome, server list {zones:?}: {xml}"
            );
        }
    }

    /// The shape Exchange 2019 answered in the live test: each definition
    /// carries (empty) child elements and a display name in the server's
    /// language. Only the ids are kept.
    #[test]
    fn parse_server_time_zones_reads_the_definition_ids() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">
  <s:Body>
    <m:GetServerTimeZonesResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
      <m:ResponseMessages>
        <m:GetServerTimeZonesResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:TimeZoneDefinitions>
            <t:TimeZoneDefinition Name="(UTC-12:00) Internationale Datumsgrenze West" Id="Dateline Standard Time"><t:Periods/><t:TransitionsGroups/></t:TimeZoneDefinition>
            <t:TimeZoneDefinition Name="(UTC+01:00) Amsterdam, Berlin" Id="W. Europe Standard Time"><t:Periods/><t:TransitionsGroups/></t:TimeZoneDefinition>
            <t:TimeZoneDefinition Name="(UTC) Koordinierte Weltzeit" Id="UTC"/>
          </m:TimeZoneDefinitions>
        </m:GetServerTimeZonesResponseMessage>
      </m:ResponseMessages>
    </m:GetServerTimeZonesResponse>
  </s:Body>
</s:Envelope>"#;
        let zones = parse_server_time_zones(xml).unwrap();
        assert_eq!(zones.len(), 3);
        for id in ["Dateline Standard Time", "W. Europe Standard Time", "UTC"] {
            assert!(zones.knows(id), "{id}");
        }
        assert!(!zones.knows("Sao Tome Standard Time"));
        assert!(
            !zones.knows("(UTC) Koordinierte Weltzeit"),
            "names are not ids"
        );

        let missing = xml.replace(r#" Id="UTC""#, "");
        assert!(parse_server_time_zones(&missing).is_err());
    }

    /// Writes the create and update requests of the live Exchange test
    /// (DESIGN-series-time-zone.md, stage 4, decision 38a) as Aperio builds
    /// them, into the directory `APERIO_LIVE_TEST_DIR` names:
    ///
    /// `APERIO_LIVE_TEST_DIR=<dir> cargo test -p adapter-ews --lib live_test_requests -- --ignored`
    ///
    /// Three changes from Aperio's bytes: the series go into the mailbox's own
    /// calendar (`DistinguishedFolderId calendar`) instead of a folder id, the
    /// updates carry `ITEM_ID` and `CHANGEKEY` placeholders, and each file
    /// starts with an XML comment naming its step. A9 is not Aperio's rule at
    /// all: the A1 request with an invented id, to see what an unknown id gets.
    ///
    /// Historical since the zone-first PR (decisions 240, 241): the updates are
    /// built with today's code, which writes the zone before the slot, so B2
    /// no longer reproduces round 1's request (Start and End before the zone).
    /// B3 and B4 build their order explicitly and still do.
    #[test]
    #[ignore = "writes the live Exchange test requests; see the doc comment"]
    fn live_test_requests() {
        let dir = std::path::PathBuf::from(
            std::env::var("APERIO_LIVE_TEST_DIR")
                .expect("APERIO_LIVE_TEST_DIR names the output directory"),
        );
        std::fs::create_dir_all(&dir).unwrap();
        // Mondays from 19 October 2026, four of them: on a Berlin clock the
        // last three fall after the change on 25 October.
        let rule = || EventRecurrence {
            rrule: "FREQ=WEEKLY;BYDAY=MO;COUNT=4".into(),
            exceptions: Vec::new(),
        };
        let series = |subject: &str, tzid: Option<&str>| NewEvent {
            start: "2026-10-19T08:00:00Z".parse().unwrap(),
            end: "2026-10-19T09:00:00Z".parse().unwrap(),
            recurrence: Some(rule()),
            tzid: tzid.map(str::to_string),
            end_tzid: tzid.map(str::to_string),
            ..new_event_min(subject)
        };
        let write = |name: &str, comment: String, envelope: String| {
            let prelude = "<?xml version=\"1.0\" encoding=\"utf-8\"?>";
            let envelope = envelope.replacen(prelude, &format!("{prelude}\n<!-- {comment} -->"), 1);
            std::fs::write(dir.join(name), envelope).unwrap();
        };
        let create = |name: &str, what: &str, event: NewEvent| {
            let tzid = event.series_zone().map(str::to_string);
            let zone = crate::windows_tz::windows_zone_for(
                cal_core::written_zone(tzid.as_deref(), event.all_day),
                None,
            );
            let envelope = crate::soap::create_calendar_item(
                "CALENDAR",
                None,
                &new_event_to_calendar_item_xml(&event).unwrap(),
                false,
            )
            .replace(
                r#"<t:FolderId Id="CALENDAR"/>"#,
                r#"<t:DistinguishedFolderId Id="calendar"/>"#,
            );
            write(
                name,
                format!(
                    "{what} Subject: {}. Aperio's zone: {tzid:?} -> {zone:?}.",
                    event.title
                ),
                envelope,
            );
        };
        let update = |name: &str, what: &str, event: Event| {
            let tzid = event.series_zone().map(str::to_string);
            let zone = crate::windows_tz::windows_zone_for(
                cal_core::written_zone(tzid.as_deref(), event.all_day),
                None,
            );
            let (set, del) = event_to_update_field_xml(&event).unwrap();
            let envelope =
                crate::soap::update_calendar_item("ITEM_ID", Some("CHANGEKEY"), &set, &del, false);
            write(
                name,
                format!(
                    "{what} Aperio's zone: {tzid:?} -> {zone:?}. Replace ITEM_ID and CHANGEKEY."
                ),
                envelope,
            );
        };

        create(
            "A1-create-berlin.xml",
            "Step A1: a weekly Berlin series as Aperio creates it.",
            series("Aperio zone test A1 Berlin", Some("Europe/Berlin")),
        );
        create(
            "A2-create-no-zone.xml",
            "Step A2: a series without a zone, as Aperio creates one for every UTC name.",
            series("Aperio zone test A2 no zone", None),
        );
        create(
            "A3-create-beirut.xml",
            "Step A3: Beirut, which the old table wrote as the invented id Lebanon Standard Time.",
            series("Aperio zone test A3 Beirut", Some("Asia/Beirut")),
        );
        for (name, subject, tzid) in [
            (
                "A4-create-volgograd.xml",
                "Aperio zone test A4 Volgograd",
                "Europe/Volgograd",
            ),
            (
                "A5-create-juba.xml",
                "Aperio zone test A5 Juba",
                "Africa/Juba",
            ),
            (
                "A6-create-qyzylorda.xml",
                "Aperio zone test A6 Qyzylorda",
                "Asia/Qyzylorda",
            ),
            (
                "A7-create-punta-arenas.xml",
                "Aperio zone test A7 Punta Arenas",
                "America/Punta_Arenas",
            ),
        ] {
            create(
                name,
                "A Windows id Aperio writes for the first time: does this server know it?",
                series(subject, Some(tzid)),
            );
        }
        // All-day as the app sends it: the local midnights of 19 and 20 October
        // on the machine that writes the file, whose offset the comment names.
        let offset = Local.offset_from_utc_datetime(&local_midnight(2026, 10, 19).naive_utc());
        create(
            "A8-create-allday-los-angeles.xml",
            &format!(
                "Step A8: an all-day weekly series with a zone, written on a machine at UTC{offset}. \
                 Which weekday does OWA show, and which Start values come back?"
            ),
            NewEvent {
                start: local_midnight(2026, 10, 19),
                end: local_midnight(2026, 10, 20),
                all_day: true,
                recurrence: Some(rule()),
                tzid: Some("America/Los_Angeles".into()),
                end_tzid: Some("America/Los_Angeles".into()),
                ..new_event_min("Aperio zone test A8 all-day")
            },
        );
        // Not Aperio's rule: the A1 request with an id no server knows.
        let invented = new_event_to_calendar_item_xml(&series(
            "Aperio zone test A9 invented id",
            Some("Europe/Berlin"),
        ))
        .unwrap()
        .replace(
            r#"Id="W. Europe Standard Time""#,
            r#"Id="Lebanon Standard Time""#,
        );
        assert!(invented.contains(r#"<t:StartTimeZone Id="Lebanon Standard Time"/>"#));
        write(
            "A9-create-invented-id.xml",
            "Step A9: NOT Aperio's rule. The A1 request with the invented id Lebanon Standard Time, \
             which the old table wrote for Beirut. Which ResponseCode does an unknown id get?"
                .to_string(),
            crate::soap::create_calendar_item("CALENDAR", None, &invented, false).replace(
                r#"<t:FolderId Id="CALENDAR"/>"#,
                r#"<t:DistinguishedFolderId Id="calendar"/>"#,
            ),
        );
        update(
            "B1-update-berlin-without-zone.xml",
            "Step B1: update the A1 Berlin series as Aperio does for a series that now has no zone. Is the zone kept?",
            Event {
                id: "ITEM_ID|CHANGEKEY".into(),
                title: "Aperio zone test A1 Berlin (updated without zone)".into(),
                start: "2026-10-19T08:00:00Z".parse().unwrap(),
                end: "2026-10-19T09:00:00Z".parse().unwrap(),
                recurrence: Some(rule()),
                tzid: None,
                end_tzid: None,
                ..zoned_master(None)
            },
        );
        update(
            "B2-update-no-zone-to-bangkok.xml",
            "Step B2: update the A2 series with a zone. Round 1 sent it in Aperio's field order of the time (Start and End before the zone); since the zone-first PR Aperio writes the zone first, so this file is no longer round 1's request. Do the occurrences stay at 08:00Z?",
            Event {
                id: "ITEM_ID|CHANGEKEY".into(),
                title: "Aperio zone test A2 no zone (updated to Bangkok)".into(),
                start: "2026-10-19T08:00:00Z".parse().unwrap(),
                end: "2026-10-19T09:00:00Z".parse().unwrap(),
                recurrence: Some(rule()),
                tzid: Some("Asia/Bangkok".into()),
                end_tzid: Some("Asia/Bangkok".into()),
                ..zoned_master(None)
            },
        );

        // Second round (decision 42a): which all-day series keep their day.
        let envelope = |item_xml: &str| {
            crate::soap::create_calendar_item("CALENDAR", None, item_xml, false).replace(
                r#"<t:FolderId Id="CALENDAR"/>"#,
                r#"<t:DistinguishedFolderId Id="calendar"/>"#,
            )
        };
        let all_day = |subject: &str, tzid: Option<&str>| NewEvent {
            start: local_midnight(2026, 10, 19),
            end: local_midnight(2026, 10, 20),
            all_day: true,
            recurrence: Some(rule()),
            tzid: tzid.map(str::to_string),
            end_tzid: tzid.map(str::to_string),
            ..new_event_min(subject)
        };
        let zone_fields = |id: &str| {
            format!(
                "            <t:SetItemField>\n              <t:FieldURI FieldURI=\"calendar:StartTimeZone\"/>\n              <t:CalendarItem>\n                <t:StartTimeZone Id=\"{id}\"/>\n              </t:CalendarItem>\n            </t:SetItemField>\n            <t:SetItemField>\n              <t:FieldURI FieldURI=\"calendar:EndTimeZone\"/>\n              <t:CalendarItem>\n                <t:EndTimeZone Id=\"{id}\"/>\n              </t:CalendarItem>\n            </t:SetItemField>\n"
            )
        };
        create(
            "A10-create-allday-no-zone.xml",
            &format!(
                "Step A10: an all-day weekly series without a zone, written on a machine at \
                 UTC{offset}. Which weekday does OWA show?"
            ),
            all_day("Aperio zone test A10 all-day no zone", None),
        );
        let utc = new_event_to_calendar_item_xml(&all_day("Aperio zone test A11 all-day UTC", None))
            .unwrap()
            .replace(
                "        </t:CalendarItem>",
                "          <t:StartTimeZone Id=\"UTC\"/>\n          <t:EndTimeZone Id=\"UTC\"/>\n        </t:CalendarItem>",
            );
        assert!(utc.contains(r#"<t:StartTimeZone Id="UTC"/>"#));
        write(
            "A11-create-allday-utc.xml",
            format!(
                "Step A11: NOT Aperio's rule yet. The A10 request with the zone UTC written \
                 explicitly, on a machine at UTC{offset}. Which weekday does OWA show?"
            ),
            envelope(&utc),
        );
        create(
            "A12-create-abidjan.xml",
            "Step A12: a series in Africa/Abidjan (Greenwich Standard Time), to see whether a real \
             Greenwich series keeps Greenwich as its EndTimeZone, unlike A2 without a zone.",
            series("Aperio zone test A12 Abidjan", Some("Africa/Abidjan")),
        );
        create(
            "A13-create-allday-los-angeles-again.xml",
            "Step A13: a second all-day series with a zone, like A8, for step B4.",
            all_day("Aperio zone test A13 all-day", Some("America/Los_Angeles")),
        );
        let repaired = |title: &str| Event {
            id: "ITEM_ID|CHANGEKEY".into(),
            title: title.into(),
            start: local_midnight(2026, 10, 19),
            end: local_midnight(2026, 10, 20),
            all_day: true,
            recurrence: Some(rule()),
            tzid: None,
            end_tzid: None,
            ..zoned_master(None)
        };
        let (set, del) =
            event_to_update_field_xml(&repaired("Aperio zone test A8 all-day (UTC after start)"))
                .unwrap();
        write(
            "B3-update-allday-utc-after-start.xml",
            "Step B3: NOT Aperio's rule yet. Update the A8 series with all-day Start and End and \
             the zone UTC set after them, in Aperio's field order. Replace ITEM_ID and CHANGEKEY. \
             Which weekday does OWA show afterwards?"
                .to_string(),
            crate::soap::update_calendar_item(
                "ITEM_ID",
                Some("CHANGEKEY"),
                &format!("{set}{}", zone_fields("UTC")),
                &del,
                false,
            ),
        );
        let (set, del) =
            event_to_update_field_xml(&repaired("Aperio zone test A13 all-day (UTC before start)"))
                .unwrap();
        write(
            "B4-update-allday-utc-before-start.xml",
            "Step B4: NOT Aperio's rule yet. Update the A13 series with the zone UTC set BEFORE \
             the all-day Start and End. Replace ITEM_ID and CHANGEKEY. Which weekday does OWA \
             show afterwards?"
                .to_string(),
            crate::soap::update_calendar_item(
                "ITEM_ID",
                Some("CHANGEKEY"),
                &format!("{}{set}", zone_fields("UTC")),
                &del,
                false,
            ),
        );
    }

    /// Writes the requests of live test round 3 (decisions 47a and 49a) as
    /// Aperio builds them, into the directory `APERIO_LIVE_TEST_DIR` names, for
    /// the owner's `R3-run.ps1`:
    ///
    /// `APERIO_LIVE_TEST_DIR=<dir> cargo test -p adapter-ews --lib live_test_requests_round_3 -- --ignored`
    ///
    /// The owner creates all-day series and singles in Outlook on a Berlin clock.
    /// The updates start from Aperio's own read of that planned stored shape (a
    /// SyncFolderItems row through `parse_sync_folder_items_response` and
    /// `to_event`), so they are what Aperio sends after reading those items as
    /// the owner is asked to create them: no reminder, location or body. In
    /// round 3, the requests marked "NOT Aperio's rule" differed on purpose:
    /// - the 47a prototype put Start and End on midnights of the stored zone
    ///   instead of the UTC midnights of the day;
    /// - the Tokyo items carry a zone on an all-day single;
    /// - R3-7b left out the Recurrence delete.
    ///
    /// Only the Tokyo items (R3-5, R3-5b) are still marked so. Historical
    /// since PR 8a: the files reproduce round 3's requests, built with
    /// today's code. The "today's rule" steps (R3-2, R3-4, R3-5b-u) put Start
    /// and End where round 3's build did, on UTC midnights through
    /// `event_to_update_field_xml`, which reads every item as stored in UTC;
    /// an 8a build writes an Outlook item's stored-zone midnights instead. One
    /// field differs from round 3: the series' rule in R3-1 and R3-2 starts on
    /// 8a's first day, the device's, StartDate 2026-10-19 on a Berlin device,
    /// where round 3 sent 2026-10-18 (as R3-6 says). The 47a prototype as
    /// round 3 measured it (R3-1, R3-3, R3-7b) is Aperio's rule since 8a;
    /// R3-7 also carries the Recurrence delete Exchange refused.
    #[test]
    #[ignore = "writes the live Exchange test requests of round 3; see the doc comment"]
    fn live_test_requests_round_3() {
        const BERLIN: &str = "W. Europe Standard Time";
        const TOKYO: &str = "Tokyo Standard Time";
        const WEEKLY: &str = "<t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek><t:FirstDayOfWeek>Monday</t:FirstDayOfWeek></t:WeeklyRecurrence><t:NumberedRecurrence><t:StartDate>2026-10-19+02:00</t:StartDate><t:NumberOfOccurrences>4</t:NumberOfOccurrences></t:NumberedRecurrence></t:Recurrence>";
        const REPLACE: &str = "Replace ITEM_ID and CHANGEKEY.";

        let dir = std::path::PathBuf::from(
            std::env::var("APERIO_LIVE_TEST_DIR")
                .expect("APERIO_LIVE_TEST_DIR names the output directory"),
        );
        std::fs::create_dir_all(&dir).unwrap();
        let utc = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        // The owner's items are stored in W. Europe, so "midnight in the stored
        // zone" is the Berlin clock these files must be written on.
        assert_eq!(
            local_midnight(2026, 10, 19),
            utc("2026-10-18T22:00:00Z"),
            "write round 3 on a Berlin clock"
        );
        assert_eq!(
            local_midnight(2026, 10, 26),
            utc("2026-10-25T23:00:00Z"),
            "write round 3 on a Berlin clock"
        );

        let write = |name: &str, comment: &str, envelope: String| {
            let prelude = "<?xml version=\"1.0\" encoding=\"utf-8\"?>";
            assert!(envelope.contains(prelude), "{name}");
            assert!(
                !comment.contains("--"),
                "an XML comment cannot hold --: {comment}"
            );
            let envelope = envelope.replacen(prelude, &format!("{prelude}\n<!-- {comment} -->"), 1);
            std::fs::write(dir.join(name), envelope).unwrap();
        };

        // Aperio's read of an item stored in the planned shape. The cache takes
        // an item's all-day flag, zones and type from its SyncFolderItems row
        // (the GetItem parser reads no IsAllDayEvent), so the item goes through
        // that parser, with the recurrence GetItem would add already in the row.
        let read = |kind: &str, start: &str, end: &str, zone: &str, recurrence: &str| {
            let xml = format!(
                r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">
  <s:Body>
    <m:SyncFolderItemsResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:SyncState>ROUND-3</m:SyncState>
          <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
          <m:Changes>
            <t:Create>
            <t:CalendarItem>
              <t:ItemId Id="ITEM" ChangeKey="CK"/>
              <t:Subject>Outlook</t:Subject>
              <t:Start>{start}</t:Start>
              <t:End>{end}</t:End>
              <t:IsAllDayEvent>true</t:IsAllDayEvent>
              <t:CalendarItemType>{kind}</t:CalendarItemType>
              {recurrence}
              <t:StartTimeZone Id="{zone}"/>
              <t:EndTimeZone Id="{zone}"/>
            </t:CalendarItem>
            </t:Create>
          </m:Changes>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </s:Body>
</s:Envelope>"#
            );
            let mut result = parse_sync_folder_items_response(&xml).unwrap();
            assert_eq!(result.changes.len(), 1, "{kind}");
            match result.changes.remove(0) {
                SyncChange::Create(item) => to_event(item, "CALENDAR").unwrap(),
                other => panic!("expected a Create for {kind}, got {other:?}"),
            }
        };
        let master = read(
            "RecurringMaster",
            "2026-10-18T22:00:00Z",
            "2026-10-19T22:00:00Z",
            BERLIN,
            WEEKLY,
        );
        assert!(master.all_day);
        assert_eq!(
            (master.start, master.end),
            (utc("2026-10-18T22:00:00Z"), utc("2026-10-19T22:00:00Z"))
        );
        let rule = master
            .recurrence
            .clone()
            .expect("a master reads with its rule");
        // An all-day series reads no zone (DESIGN-event-time-zone.md, T2).
        assert_eq!(master.tzid, None);
        for part in ["FREQ=WEEKLY", "BYDAY=MO", "COUNT=4"] {
            assert!(rule.rrule.contains(part), "{}", rule.rrule);
        }
        let single = read(
            "Single",
            "2026-10-18T22:00:00Z",
            "2026-10-19T22:00:00Z",
            BERLIN,
            "",
        );
        assert!(single.all_day && single.recurrence.is_none());
        let exception = read(
            "Exception",
            "2026-10-25T23:00:00Z",
            "2026-10-26T23:00:00Z",
            BERLIN,
            "",
        );
        assert!(exception.all_day && exception.recurrence.is_none());
        assert_eq!(
            (exception.start, exception.end),
            (utc("2026-10-25T23:00:00Z"), utc("2026-10-26T23:00:00Z"))
        );
        let tokyo = read(
            "Single",
            "2026-10-18T15:00:00Z",
            "2026-10-19T15:00:00Z",
            TOKYO,
            "",
        );
        assert_eq!(
            (tokyo.start, tokyo.end),
            (utc("2026-10-18T22:00:00Z"), utc("2026-10-19T22:00:00Z")),
            "the anchor reads Tokyo's day on the Berlin clock"
        );

        // Aperio's update fields for an edited item; no all-day write names a zone (46a).
        let fields = |event: &Event| {
            let (set, del) = event_to_update_field_xml(event).unwrap();
            assert!(
                !set.contains("TimeZone") && !del.contains("TimeZone"),
                "{set}{del}"
            );
            (set, del)
        };
        // The 47a prototype: Start and End on midnights of the stored zone (for
        // these items, this Berlin clock) instead of the UTC midnights of the day.
        let on_stored_midnights = |event: &Event, mut set: String| {
            for (tag, when) in [("Start", event.start), ("End", event.end)] {
                let today = format!(
                    "<t:{tag}>{}</t:{tag}>",
                    format_ews_datetime(
                        local_midnight_in(device_day(when, &Local), &cal_core::Zone::UTC).unwrap()
                    )
                );
                let prototype = format!("<t:{tag}>{}</t:{tag}>", format_ews_datetime(when));
                assert_eq!(set.matches(&today).count(), 1, "{tag} in {set}");
                set = set.replace(&today, &prototype);
            }
            set
        };
        let update = |set: &str, del: &str| {
            crate::soap::update_calendar_item("ITEM_ID", Some("CHANGEKEY"), set, del, false)
        };
        let edited = |event: &Event, title: &str| Event {
            title: title.into(),
            ..event.clone()
        };

        let s1 = edited(&master, "Aperio zone test S1 series (47a)");
        let (set, del) = fields(&s1);
        write(
            "R3-1-update-s1-47a.xml",
            &format!(
                "Step R3-1: the 47a prototype, Aperio's rule since PR 8a. Aperio's update of Outlook's S1 \
                 series with a new title, Start and End moved to midnights of the stored zone. Its rule \
                 starts on 2026-10-19 since PR 8a (round 3 sent 2026-10-18). {REPLACE}"
            ),
            update(&on_stored_midnights(&s1, set), &del),
        );
        let s2 = edited(&master, "Aperio zone test S2 series (today's rule)");
        let (set, del) = fields(&s2);
        write(
            "R3-2-update-s2-today.xml",
            &format!(
                "Step R3-2: Aperio's update of Outlook's S2 series with a new title, as round 3's \
                 build sent it, before PR 8a (all-day series write no zone, 46a), but with the rule's \
                 StartDate 2026-10-19 of PR 8a (round 3 sent 2026-10-18). {REPLACE}"
            ),
            update(&set, &del),
        );
        let t1 = Event {
            start: local_midnight(2026, 10, 20),
            end: local_midnight(2026, 10, 21),
            ..edited(&single, "Aperio zone test T1 single (47a, Tuesday)")
        };
        let (set, del) = fields(&t1);
        write(
            "R3-3-update-t1-47a.xml",
            &format!(
                "Step R3-3: the 47a prototype, Aperio's rule since PR 8a. Aperio's update of Outlook's T1 \
                 single moved to Tuesday 20 October, Start and End on midnights of the stored zone. {REPLACE}"
            ),
            update(&on_stored_midnights(&t1, set), &del),
        );
        let t2 = edited(&single, "Aperio zone test T2 single (today's rule)");
        let (set, del) = fields(&t2);
        write(
            "R3-4-update-t2-today.xml",
            &format!(
                "Step R3-4: Aperio's update of Outlook's T2 single with a new title, for the planned item (no reminder, location or body) byte for byte as \
                 round 3's main sent it, before PR 8a. {REPLACE}"
            ),
            update(&set, &del),
        );
        let tokyo_update = edited(&tokyo, "Aperio zone test R3-5b Tokyo update (today's rule)");
        let (set, del) = fields(&tokyo_update);
        assert!(
            set.contains("<t:Start>2026-10-19T00:00:00Z</t:Start>"),
            "{set}"
        );
        write(
            "R3-5b-u-update-tokyo-today.xml",
            &format!(
                "Step R3-5b-u: Aperio's update of the Tokyo single R3-5b with a new title, as round \
                 3's build sent it, before PR 8a. In which zone does Exchange round its UTC midnights? {REPLACE}"
            ),
            update(&set, &del),
        );
        let moved = Event {
            start: local_midnight(2026, 10, 27),
            end: local_midnight(2026, 10, 28),
            ..edited(&exception, "Aperio zone test S3 exception (47a, Tuesday)")
        };
        let (set, del) = fields(&moved);
        assert!(del.contains(r#"FieldURI="calendar:Recurrence""#), "{del}");
        write(
            "R3-7-update-s3-exception-47a.xml",
            &format!(
                "Step R3-7: the 47a prototype. Aperio's override update of the S3 \
                 exception moved to Tuesday 27 October, Start and End on midnights of the stored zone, \
                 with the Recurrence delete the override path sent until PR #77; Exchange refused it \
                 (ErrorInvalidPropertyDelete). {REPLACE}"
            ),
            update(&on_stored_midnights(&moved, set.clone()), &del),
        );
        let at = del.find(r#"FieldURI="calendar:Recurrence""#).unwrap();
        let open = del[..at].rfind("<t:DeleteItemField>").unwrap();
        let close =
            at + del[at..].find("</t:DeleteItemField>").unwrap() + "</t:DeleteItemField>".len();
        let del_without_rule = format!("{}{}", &del[..open], &del[close..]);
        assert!(
            !del_without_rule.contains("calendar:Recurrence"),
            "{del_without_rule}"
        );
        assert!(
            del_without_rule.contains("calendar:Location"),
            "{del_without_rule}"
        );
        write(
            "R3-7b-update-s3-exception-no-recurrence-delete.xml",
            &format!(
                "Step R3-7b: R3-7 without the Recurrence delete, as the override path writes since PR #77: \
                 the 47a prototype round 3 measured, Aperio's rule since PR 8a; sent only if \
                 Exchange refuses R3-7. {REPLACE}"
            ),
            update(&on_stored_midnights(&moved, set), &del_without_rule),
        );

        let envelope = |item_xml: &str| {
            crate::soap::create_calendar_item("CALENDAR", None, item_xml, false).replace(
                r#"<t:FolderId Id="CALENDAR"/>"#,
                r#"<t:DistinguishedFolderId Id="calendar"/>"#,
            )
        };
        let all_day_single = |subject: &str| NewEvent {
            start: local_midnight(2026, 10, 19),
            end: local_midnight(2026, 10, 20),
            all_day: true,
            ..new_event_min(subject)
        };
        let tokyo_create = |subject: &str| {
            let xml = new_event_to_calendar_item_xml(&all_day_single(subject))
                .unwrap()
                .replace(
                    "<t:Start>2026-10-19T00:00:00Z</t:Start>",
                    "<t:Start>2026-10-18T15:00:00Z</t:Start>",
                )
                .replace(
                    "<t:End>2026-10-20T00:00:00Z</t:End>",
                    "<t:End>2026-10-19T15:00:00Z</t:End>",
                )
                .replace(
                    "        </t:CalendarItem>",
                    &format!(
                        "          <t:StartTimeZone Id=\"{TOKYO}\"/>\n          <t:EndTimeZone Id=\"{TOKYO}\"/>\n        </t:CalendarItem>"
                    ),
                );
            for part in [
                "<t:Start>2026-10-18T15:00:00Z</t:Start>",
                "<t:End>2026-10-19T15:00:00Z</t:End>",
                "<t:StartTimeZone Id=\"Tokyo Standard Time\"/>",
            ] {
                assert!(xml.contains(part), "{part}: {xml}");
            }
            envelope(&xml)
        };
        write(
            "R3-5-create-tokyo-display.xml",
            "Step R3-5: NOT Aperio's rule (a zone on an all-day single). An all-day single on the \
             midnights of Monday 19 October in Tokyo. Which weekday and how many days does Outlook \
             show in Berlin?",
            tokyo_create("Aperio zone test R3-5 Tokyo display"),
        );
        write(
            "R3-5b-create-tokyo-update.xml",
            "Step R3-5b: NOT Aperio's rule. The same Tokyo single, as the item R3-5b-u updates.",
            tokyo_create("Aperio zone test R3-5b Tokyo update"),
        );
        let daily = NewEvent {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=DAILY;COUNT=4".into(),
                exceptions: Vec::new(),
            }),
            ..all_day_single("Aperio zone test R3-6 daily")
        };
        let daily_xml = new_event_to_calendar_item_xml(&daily).unwrap();
        // Since PR 8a the series starts on the day it names. The builder in
        // round 3 sent StartDate 2026-10-18 here, and Exchange started the
        // series on Sunday 18 (R3-6, DESIGN-series-time-zone.md).
        assert!(
            daily_xml.contains("<t:StartDate>2026-10-19</t:StartDate>"),
            "{daily_xml}"
        );
        write(
            "R3-6-create-daily.xml",
            "Step R3-6: a daily all-day series from Aperio's create builder: StartDate \
             2026-10-19 for Monday 19 October (round 3 sent 2026-10-18). On which day \
             does Exchange start it?",
            envelope(&daily_xml),
        );
    }

    #[test]
    fn event_to_update_field_xml_sets_start_time_zone_for_zoned_master() {
        let ev = Event {
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            zones_read_only: false,
            organized_elsewhere: false,
            id: "IID|CK".into(),
            calendar_id: "FID|FK".into(),
            title: "Weekly".into(),
            description: None,
            location: None,
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            created_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            updated_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            etag: Some("CK".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let (set, _del) = event_to_update_field_xml(&ev).unwrap();
        assert!(
            set.contains(r#"FieldURI="calendar:StartTimeZone""#),
            "{set}"
        );
        assert!(set.contains(r#"<t:StartTimeZone Id="W. Europe Standard Time"/>"#));
    }

    #[test]
    fn new_event_to_calendar_item_xml_emits_all_day_flag() {
        let mut ev = new_event_min("Holiday");
        ev.all_day = true;
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(xml.contains("<t:IsAllDayEvent>true</t:IsAllDayEvent>"));
    }

    /// All-day instants the way the frontend produces them: LOCAL
    /// midnights (end exclusive), expressed in UTC. Keeps the asserted
    /// wire dates timezone-agnostic.
    fn local_midnight(y: i32, m: u32, d: u32) -> DateTime<Utc> {
        Local
            .from_local_datetime(
                &chrono::NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap(),
            )
            .earliest()
            .unwrap()
            .with_timezone(&Utc)
    }

    /// The off-by-one guard: a two-day all-day event (June 10–11, end
    /// exclusive June 12) must hit the wire pinned to UTC midnights of
    /// the LOCAL days — not the raw boundary instants, which for a UTC+2
    /// user serialise as 22:00Z of the previous day and make Exchange
    /// pin the event to the wrong day.
    #[test]
    fn all_day_write_pins_local_days_to_utc_midnight() {
        let mut ev = new_event_min("Conference");
        ev.all_day = true;
        ev.start = local_midnight(2026, 6, 10);
        ev.end = local_midnight(2026, 6, 12);
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(
            xml.contains("<t:Start>2026-06-10T00:00:00Z</t:Start>"),
            "{xml}"
        );
        assert!(xml.contains("<t:End>2026-06-12T00:00:00Z</t:End>"), "{xml}");
    }

    /// Read side: all-day boundaries re-anchor at LOCAL midnight, so the
    /// instant renders on the same LOCAL calendar day Exchange pinned.
    #[test]
    fn all_day_read_anchors_local_midnight() {
        let item = ParsedItem {
            item_id: "IID".into(),
            subject: "Conference".into(),
            start: Some("2026-06-10T00:00:00Z".parse().unwrap()),
            end: Some("2026-06-12T00:00:00Z".parse().unwrap()),
            is_all_day: true,
            ..Default::default()
        };
        let ev = to_event(item, "FID").unwrap();
        assert!(ev.all_day);
        // Round-trip stability: writing the read event reproduces the
        // same wire days (no drift on repeated edits).
        let xml = new_event_to_calendar_item_xml(&NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: ev.title.clone(),
            description: None,
            location: None,
            start: ev.start,
            end: ev.end,
            all_day: true,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            keeps_invitation: false,
            invites_by_file: false,
        })
        .unwrap();
        assert!(
            xml.contains("<t:Start>2026-06-10T00:00:00Z</t:Start>"),
            "{xml}"
        );
        assert!(xml.contains("<t:End>2026-06-12T00:00:00Z</t:End>"), "{xml}");
    }

    #[test]
    fn new_event_to_calendar_item_xml_escapes_subject_specials() {
        let mut ev = new_event_min("Sync & lunch");
        ev.location = Some("Room <A>".into());
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(xml.contains("Sync &amp; lunch"));
        assert!(xml.contains("Room &lt;A&gt;"));
    }

    /// The marker goes on a meeting whose invitations the user sends as a
    /// file, after the reminder and before the calendar fields, and on
    /// nothing else.
    #[test]
    fn a_meeting_invited_by_file_is_created_with_the_marker() {
        let mut ev = new_event_min("Planning");
        ev.attendees = vec!["ana@example.org".into()];
        ev.invites_by_file = true;
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        let marker = xml
            .find(r#"PropertyName="AperioInvitesByFile""#)
            .expect("the marker");
        assert!(xml.find("<t:ReminderIsSet>").unwrap() < marker, "{xml}");
        assert!(marker < xml.find("<t:Start>").unwrap(), "{xml}");
        assert!(xml.contains("<t:Value>true</t:Value>"), "{xml}");
        // Nobody to invite, or the provider invites: no marker.
        ev.attendees.clear();
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(!xml.contains("AperioInvitesByFile"), "{xml}");
        ev.attendees = vec!["ana@example.org".into()];
        ev.invites_by_file = false;
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(!xml.contains("AperioInvitesByFile"), "{xml}");
    }

    #[test]
    fn new_event_to_calendar_item_xml_emits_required_attendees() {
        let mut ev = new_event_min("Review");
        ev.attendees = vec![
            "Alice Smith <alice@example.com>".into(),
            "bob@example.com".into(),
        ];
        // Attendees are written whenever present, independent of send_invitations.
        let xml = new_event_to_calendar_item_xml(&ev).unwrap();
        assert!(xml.contains("<t:RequiredAttendees>"));
        assert!(xml.contains("<t:Name>Alice Smith</t:Name>"));
        assert!(xml.contains("<t:EmailAddress>alice@example.com</t:EmailAddress>"));
        assert!(xml.contains("<t:EmailAddress>bob@example.com</t:EmailAddress>"));
        // No attendees → no RequiredAttendees block at all.
        let none = new_event_to_calendar_item_xml(&new_event_min("Solo")).unwrap();
        assert!(!none.contains("<t:RequiredAttendees>"));
    }

    #[test]
    fn rrule_daily_translates_to_daily_recurrence() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence("FREQ=DAILY;INTERVAL=2", start.date_naive()).unwrap();
        assert!(xml.contains("<t:DailyRecurrence>"));
        assert!(xml.contains("<t:Interval>2</t:Interval>"));
        assert!(xml.contains("<t:NoEndRecurrence>"));
        assert!(xml.contains("<t:StartDate>2026-05-20</t:StartDate>"));
    }

    #[test]
    fn rrule_weekly_with_byday_translates_day_names() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml =
            rrule_to_ews_recurrence("FREQ=WEEKLY;BYDAY=MO,WE,FR", start.date_naive()).unwrap();
        assert!(xml.contains("<t:WeeklyRecurrence>"));
        assert!(xml.contains("<t:DaysOfWeek>Monday Wednesday Friday</t:DaysOfWeek>"));
    }

    #[test]
    fn rrule_monthly_with_bymonthday_translates_to_absolute_monthly() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml =
            rrule_to_ews_recurrence("FREQ=MONTHLY;BYMONTHDAY=15", start.date_naive()).unwrap();
        assert!(xml.contains("<t:AbsoluteMonthlyRecurrence>"));
        assert!(xml.contains("<t:DayOfMonth>15</t:DayOfMonth>"));
    }

    #[test]
    fn rrule_yearly_with_bymonth_translates_to_absolute_yearly() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml =
            rrule_to_ews_recurrence("FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=15", start.date_naive())
                .unwrap();
        assert!(xml.contains("<t:AbsoluteYearlyRecurrence>"));
        assert!(xml.contains("<t:Month>March</t:Month>"));
        assert!(xml.contains("<t:DayOfMonth>15</t:DayOfMonth>"));
    }

    #[test]
    fn rrule_count_translates_to_numbered_recurrence() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence("FREQ=DAILY;COUNT=5", start.date_naive()).unwrap();
        assert!(xml.contains("<t:NumberedRecurrence>"));
        assert!(xml.contains("<t:NumberOfOccurrences>5</t:NumberOfOccurrences>"));
    }

    #[test]
    fn rrule_until_translates_to_end_date_recurrence() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence(
            "FREQ=WEEKLY;BYDAY=TU;UNTIL=20260901T235959Z",
            start.date_naive(),
        )
        .unwrap();
        assert!(xml.contains("<t:EndDateRecurrence>"));
        assert!(xml.contains("<t:EndDate>2026-09-01</t:EndDate>"));
    }

    #[test]
    fn rrule_relative_monthly_single_day_translates_to_relative_monthly() {
        // "Second Wednesday of every month" → RelativeMonthly with
        // a single DaysOfWeek + DayOfWeekIndex=Second.
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence("FREQ=MONTHLY;BYDAY=2WE", start.date_naive()).unwrap();
        assert!(xml.contains("<t:RelativeMonthlyRecurrence>"));
        assert!(xml.contains("<t:DaysOfWeek>Wednesday</t:DaysOfWeek>"));
        assert!(xml.contains("<t:DayOfWeekIndex>Second</t:DayOfWeekIndex>"));
    }

    #[test]
    fn rrule_relative_monthly_last_maps_negative_ordinal() {
        // BYDAY=-1FR ("last Friday") → DayOfWeekIndex=Last.
        let start: DateTime<Utc> = "2026-05-29T08:00:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence("FREQ=MONTHLY;BYDAY=-1FR", start.date_naive()).unwrap();
        assert!(xml.contains("<t:RelativeMonthlyRecurrence>"));
        assert!(xml.contains("<t:DaysOfWeek>Friday</t:DaysOfWeek>"));
        assert!(xml.contains("<t:DayOfWeekIndex>Last</t:DayOfWeekIndex>"));
    }

    #[test]
    fn rrule_relative_monthly_weekday_composite_via_bysetpos() {
        // "Last weekday of the month": multi-day BYDAY + BYSETPOS=-1
        // collapses back into the EWS composite token `Weekday`.
        let start: DateTime<Utc> = "2026-05-29T08:00:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence(
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            start.date_naive(),
        )
        .unwrap();
        assert!(xml.contains("<t:RelativeMonthlyRecurrence>"));
        assert!(xml.contains("<t:DaysOfWeek>Weekday</t:DaysOfWeek>"));
        assert!(xml.contains("<t:DayOfWeekIndex>Last</t:DayOfWeekIndex>"));
    }

    #[test]
    fn rrule_relative_yearly_translates_to_relative_yearly() {
        // "First Friday of March every year".
        let start: DateTime<Utc> = "2026-03-06T08:00:00Z".parse().unwrap();
        let xml =
            rrule_to_ews_recurrence("FREQ=YEARLY;BYMONTH=3;BYDAY=1FR", start.date_naive()).unwrap();
        assert!(xml.contains("<t:RelativeYearlyRecurrence>"));
        assert!(xml.contains("<t:DaysOfWeek>Friday</t:DaysOfWeek>"));
        assert!(xml.contains("<t:DayOfWeekIndex>First</t:DayOfWeekIndex>"));
        assert!(xml.contains("<t:Month>March</t:Month>"));
    }

    #[test]
    fn rrule_relative_recurrence_round_trips_through_read_path() {
        // Writer → reader → writer must be stable. Author "third
        // Wednesday monthly", parse the emitted XML back, and the
        // re-derived RRULE must equal the input.
        let start: DateTime<Utc> = "2024-05-15T10:30:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence("FREQ=MONTHLY;BYDAY=3WE", start.date_naive()).unwrap();
        let reparsed = parse_ews_recurrence(&xml).unwrap();
        assert_rrule_equivalent(&reparsed.to_rrule(), "FREQ=MONTHLY;BYDAY=3WE");
    }

    #[test]
    fn rrule_with_unknown_freq_rejected() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let err = rrule_to_ews_recurrence("FREQ=HOURLY", start.date_naive()).unwrap_err();
        match err {
            EwsError::Protocol(m) => assert!(m.contains("HOURLY")),
            other => panic!("expected Protocol, got {other:?}"),
        }
    }

    #[test]
    fn event_to_update_field_xml_deletes_empty_optional_fields() {
        let ev = Event {
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            zones_read_only: false,
            organized_elsewhere: false,
            id: "IID|CK".into(),
            calendar_id: "FID|FK".into(),
            title: "Updated".into(),
            description: None,
            location: None,
            start: "2026-05-20T08:00:00Z".parse().unwrap(),
            end: "2026-05-20T09:00:00Z".parse().unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            created_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            updated_at: "2026-05-19T00:00:00Z".parse().unwrap(),
            etag: Some("CK".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let (set, del) = event_to_update_field_xml(&ev).unwrap();
        assert!(set.contains("<t:Subject>Updated</t:Subject>"));
        // No reminder → ReminderIsSet=false (NOT a delete of the
        // minutes field, which EWS rejects with
        // ErrorInvalidPropertyDelete).
        assert!(set.contains("<t:ReminderIsSet>false</t:ReminderIsSet>"));
        assert!(
            !del.contains("FieldURI=\"item:ReminderMinutesBeforeStart\""),
            "ReminderMinutesBeforeStart must not be deleted: {del}",
        );
        // Body is never deleted on EWS — it's loaded lazily and would
        // otherwise be wiped when absent from our cached read model.
        assert!(
            !del.contains("FieldURI=\"item:Body\""),
            "Body must not be deleted (lazy-loaded, would cause data loss): {del}",
        );
        // Location + Recurrence ARE genuinely deletable and still
        // become DeleteItemField blocks when cleared.
        assert!(del.contains("FieldURI=\"calendar:Location\""));
        assert!(del.contains("FieldURI=\"calendar:Recurrence\""));
    }

    /// A saved single, as an editor hands it back.
    fn saved_single(title: &str) -> Event {
        Event {
            id: "S:IID|CK".into(),
            title: title.into(),
            recurrence: None,
            ..zoned_master(None)
        }
    }

    /// A 15-minute reminder.
    fn quarter_hour() -> Vec<Reminder> {
        vec![Reminder {
            kind: ReminderKind::Relative { minutes_before: 15 },
            sound: None,
        }]
    }

    /// Every `FieldURI="…"` a built update names, in order.
    fn field_uris(xml: &str) -> Vec<String> {
        xml.split(r#"FieldURI=""#)
            .skip(1)
            .filter_map(|rest| rest.split('"').next().map(str::to_string))
            .collect()
    }

    /// **The D6/H2 proof** (decision 58a, live round 5). Moving an occurrence
    /// by half an hour writes the slot and nothing else: not the title, and
    /// not the location — which, on an occurrence that has none of its own,
    /// used to go out as a DELETE on every single save.
    #[test]
    fn an_update_that_changed_only_the_time_leaves_the_location_alone() {
        let before = Event {
            location: Some("Room 2".into()),
            ..saved_single("Standup")
        };
        let edit = Event {
            start: before.start + chrono::Duration::minutes(30),
            end: before.end + chrono::Duration::minutes(30),
            ..before.clone()
        };
        let (set, del) =
            event_to_update_field_xml_on(&edit, Some(&before), None, EventIdKind::Exception)
                .unwrap();
        assert_eq!(
            field_uris(&set),
            ["calendar:Start", "calendar:End", "calendar:IsAllDayEvent"],
            "the slot, and only the slot: {set}",
        );
        assert!(del.is_empty(), "and nothing is deleted: {del}");
    }

    /// The marker follows the user's choice of who invites (E1): set where an
    /// edit makes the meeting one whose invitations go out as a file, removed
    /// where it stops being one, untouched where nothing changes, and never on
    /// an occurrence, as the series carries it.
    #[test]
    fn an_update_sets_or_removes_the_invitations_by_file_marker() {
        const MARKER: &str = r#"PropertyName="AperioInvitesByFile""#;
        let provider = Event {
            attendees: vec!["ana@example.org".into()],
            ..saved_single("Planning")
        };
        let by_file = Event {
            invites_by_file: true,
            ..provider.clone()
        };
        let plan = |edit: &Event, before: Option<&Event>, kind| {
            event_to_update_field_xml_on(edit, before, None, kind).unwrap()
        };

        for before in [Some(&provider), None] {
            let (set, del) = plan(&by_file, before, EventIdKind::Single);
            assert!(set.contains(MARKER), "{set}");
            assert!(set.contains("<t:Value>true</t:Value>"), "{set}");
            assert!(!del.contains(MARKER), "{del}");
        }

        let (set, del) = plan(&provider, Some(&by_file), EventIdKind::Single);
        assert!(!set.contains(MARKER), "{set}");
        assert!(del.contains(MARKER), "{del}");
        // Every invitee removed: no meeting left to mark.
        let nobody = Event {
            attendees: Vec::new(),
            clear_attendees: true,
            ..by_file.clone()
        };
        let (set, del) = plan(&nobody, Some(&by_file), EventIdKind::Single);
        assert!(!set.contains(MARKER), "{set}");
        assert!(del.contains(MARKER), "{del}");

        let (set, del) = plan(&by_file, Some(&by_file), EventIdKind::Single);
        assert!(!set.contains(MARKER) && !del.contains(MARKER), "{set}{del}");
        // Without the copy, the provider's way removes a marker that may be
        // there (review round 2, finding 6).
        let (set, del) = plan(&provider, None, EventIdKind::Single);
        assert!(!set.contains(MARKER) && del.contains(MARKER), "{set}{del}");
        let (set, del) = plan(&by_file, Some(&provider), EventIdKind::Exception);
        assert!(!set.contains(MARKER) && !del.contains(MARKER), "{set}{del}");

        // A stale marker on an item without guests goes once the provider's
        // way gets guests (review round 1, finding 5).
        let stale = Event {
            attendees: Vec::new(),
            invites_by_file: true,
            ..provider.clone()
        };
        let (_, del) = plan(&provider, Some(&stale), EventIdKind::Single);
        assert!(del.contains(MARKER), "{del}");
        // An edit that left the guests alone, read without them, keeps the
        // marker the item holds.
        let untouched = Event {
            attendees: Vec::new(),
            keep_attendees: true,
            ..by_file.clone()
        };
        let (set, del) = plan(&untouched, Some(&by_file), EventIdKind::Single);
        assert!(!set.contains(MARKER) && !del.contains(MARKER), "{set}{del}");
    }

    /// Clearing a location still clears it: "not changed" and "emptied" are
    /// different facts.
    #[test]
    fn an_update_that_cleared_the_location_deletes_it() {
        let before = Event {
            location: Some("Room 2".into()),
            ..saved_single("Standup")
        };
        let edit = Event {
            location: None,
            ..before.clone()
        };
        let (set, del) =
            event_to_update_field_xml_on(&edit, Some(&before), None, EventIdKind::Single).unwrap();
        assert!(set.is_empty(), "nothing is set: {set}");
        assert_eq!(field_uris(&del), ["calendar:Location"], "{del}");
    }

    /// Without a copy to compare with, every field goes out exactly as it
    /// always did. This is what an unreadable `before` falls back to on a
    /// single or a series head (decision 102).
    #[test]
    fn an_update_without_a_before_writes_every_field_as_it_always_did() {
        let edit = Event {
            location: Some("Room 2".into()),
            reminders: quarter_hour(),
            ..saved_single("Standup")
        };
        let (set, del) =
            event_to_update_field_xml_on(&edit, None, None, EventIdKind::Single).unwrap();
        assert_eq!(
            field_uris(&set),
            [
                "item:Subject",
                "calendar:Location",
                "calendar:Start",
                "calendar:End",
                "calendar:IsAllDayEvent",
                "item:ReminderIsSet",
                "item:ReminderMinutesBeforeStart",
            ],
            "{set}",
        );
        assert_eq!(field_uris(&del), ["calendar:Recurrence"], "{del}");
    }

    /// Every `SetItemField` and `DeleteItemField` block a built update holds,
    /// whole: the field AND the value it writes.
    fn update_blocks(xml: &str) -> Vec<String> {
        let mut blocks = Vec::new();
        for (open, close) in [
            ("<t:SetItemField>", "</t:SetItemField>"),
            ("<t:DeleteItemField>", "</t:DeleteItemField>"),
        ] {
            let mut rest = xml;
            while let Some(at) = rest.find(open) {
                let tail = &rest[at..];
                let end = tail.find(close).expect("a closed block") + close.len();
                blocks.push(tail[..end].to_string());
                rest = &tail[end..];
            }
        }
        blocks
    }

    /// The Windows id a series' start zone went out with before 3d, for the
    /// subset invariant's exceptions: a zone Exchange cannot store refuses.
    fn series_windows_zone(
        all_day: bool,
        zone: Option<&str>,
        server_zones: Option<&ServerTimeZones>,
    ) -> EwsResult<Option<&'static str>> {
        use crate::windows_tz::WindowsZoneWrite;
        match edge_zone_write(all_day, zone, server_zones) {
            WindowsZoneWrite::Id(windows) => Ok(Some(windows)),
            WindowsZoneWrite::NoZone => Ok(None),
            WindowsZoneWrite::NotStorable { zone, reason } => {
                Err(EwsError::Protocol(reason.refusal(zone)))
            }
        }
    }

    /// **The subset invariant.** Whatever the pair and whatever the target,
    /// every block an update holds WITH a before — field and value — is one the
    /// same update holds WITHOUT one. The comparison can make an update
    /// smaller; it can never add a field, and never write a field with another
    /// value.
    ///
    /// It cannot see a gate that is missing or wired to the wrong field: that
    /// only writes MORE, or less, of the same blocks.
    /// `each_field_is_written_exactly_when_it_changed` watches the gates.
    #[test]
    fn no_update_writes_a_field_it_would_not_write_without_a_before() {
        let base = Event {
            location: Some("Room 2".into()),
            description: Some("Bring the notes".into()),
            attendees: vec!["alice@example.com".into()],
            reminders: quarter_hour(),
            ..saved_single("Standup")
        };
        let weekly = |rrule: &str| {
            Some(EventRecurrence {
                rrule: rrule.into(),
                exceptions: Vec::new(),
            })
        };
        let variants: Vec<(&str, Event)> = vec![
            ("unchanged", base.clone()),
            (
                "retitled",
                Event {
                    title: "Standup, later".into(),
                    ..base.clone()
                },
            ),
            (
                "moved",
                Event {
                    start: base.start + chrono::Duration::hours(1),
                    end: base.end + chrono::Duration::hours(1),
                    ..base.clone()
                },
            ),
            (
                "a day later",
                Event {
                    start: base.start + chrono::Duration::days(1),
                    end: base.end + chrono::Duration::days(1),
                    ..base.clone()
                },
            ),
            (
                "all day",
                Event {
                    all_day: true,
                    ..base.clone()
                },
            ),
            (
                "no location",
                Event {
                    location: None,
                    ..base.clone()
                },
            ),
            (
                "no description",
                Event {
                    description: None,
                    ..base.clone()
                },
            ),
            (
                "no reminder",
                Event {
                    reminders: Vec::new(),
                    ..base.clone()
                },
            ),
            (
                "no invitee",
                Event {
                    attendees: Vec::new(),
                    clear_attendees: true,
                    clear_recurrence: false,
                    clear_zone: false,
                    clear_end_zone: false,
                    zone_changed: false,
                    end_zone_changed: false,
                    ..base.clone()
                },
            ),
            (
                "invitees kept",
                Event {
                    keep_attendees: true,
                    keep_fields: Vec::new(),
                    ..base.clone()
                },
            ),
            (
                "weekly in Berlin",
                Event {
                    recurrence: weekly("FREQ=WEEKLY"),
                    tzid: Some("Europe/Berlin".into()),
                    end_tzid: Some("Europe/Berlin".into()),
                    ..base.clone()
                },
            ),
            (
                "daily in Berlin",
                Event {
                    recurrence: weekly("FREQ=DAILY"),
                    tzid: Some("Europe/Berlin".into()),
                    end_tzid: Some("Europe/Berlin".into()),
                    ..base.clone()
                },
            ),
            (
                "weekly, no zone",
                Event {
                    recurrence: weekly("FREQ=WEEKLY"),
                    tzid: None,
                    end_tzid: None,
                    ..base.clone()
                },
            ),
            (
                "weekly in Berlin, a day later",
                Event {
                    start: base.start + chrono::Duration::days(1),
                    end: base.end + chrono::Duration::days(1),
                    recurrence: weekly("FREQ=WEEKLY"),
                    tzid: Some("Europe/Berlin".into()),
                    end_tzid: Some("Europe/Berlin".into()),
                    ..base.clone()
                },
            ),
            (
                // An all-day series whose rule carries a zone: the zone a
                // write reads from a kept all-day flag (46a, `landed`).
                "all-day weekly in Berlin",
                Event {
                    all_day: true,
                    recurrence: weekly("FREQ=WEEKLY"),
                    tzid: Some("Europe/Berlin".into()),
                    end_tzid: Some("Europe/Berlin".into()),
                    ..base.clone()
                },
            ),
            (
                // The same start, a later end: a kept end that differs.
                "longer, weekly in Berlin",
                Event {
                    end: base.end + chrono::Duration::hours(1),
                    recurrence: weekly("FREQ=WEEKLY"),
                    tzid: Some("Europe/Berlin".into()),
                    end_tzid: Some("Europe/Berlin".into()),
                    ..base.clone()
                },
            ),
            // Every timed event has its zones (3d).
            (
                "in Berlin",
                Event {
                    tzid: Some("Europe/Berlin".into()),
                    end_tzid: Some("Europe/Berlin".into()),
                    ..base.clone()
                },
            ),
            (
                "flight",
                Event {
                    tzid: Some("Europe/Berlin".into()),
                    end_tzid: Some("America/New_York".into()),
                    ..base.clone()
                },
            ),
            (
                // Taken away, on the host's proof (3d, D1).
                "zones taken away",
                Event {
                    clear_zone: true,
                    clear_end_zone: true,
                    ..base.clone()
                },
            ),
        ];
        let server =
            ServerTimeZones::new(["w. europe standard time", "eastern standard time", "UTC"]);
        // What the host may mark kept (decision 106): nothing, some, all.
        let keeps: [Vec<EventField>; 6] = [
            Vec::new(),
            vec![
                EventField::Title,
                EventField::Location,
                EventField::Reminders,
            ],
            vec![EventField::Start, EventField::End, EventField::AllDay],
            vec![EventField::Recurrence, EventField::Zone, EventField::Start],
            vec![EventField::Zone, EventField::EndZone, EventField::Title],
            EventField::ALL
                .into_iter()
                .filter(|f| !matches!(f, EventField::Attendees | EventField::ColorHex))
                .collect(),
        ];
        for keep in &keeps {
            for (before_name, before) in &variants {
                for (edit_name, edit) in &variants {
                    let edit = &Event {
                        keep_fields: keep.clone(),
                        ..edit.clone()
                    };
                    for kind in [
                        EventIdKind::Single,
                        EventIdKind::Exception,
                        EventIdKind::RecurringMaster,
                    ] {
                        let blocks = |(set, del): (String, String)| -> Vec<String> {
                            update_blocks(&set)
                                .into_iter()
                                .chain(update_blocks(&del))
                                .collect()
                        };
                        let with = blocks(
                            event_to_update_field_xml_on(edit, Some(before), Some(&server), kind)
                                .unwrap(),
                        );
                        let without = blocks(
                            event_to_update_field_xml_on(edit, None, Some(&server), kind).unwrap(),
                        );
                        // `_on` stores every item in UTC, so a written W. Europe
                        // zone moves the clock: the rule is then built on
                        // Berlin's, the start's (decision 241), and a zone at
                        // either edge moves the slot (3d).
                        let start_moved = with.iter().any(|b| {
                            b.contains(r#"FieldURI="calendar:StartTimeZone""#)
                                && !b.contains(r#"<t:StartTimeZone Id="UTC"/>"#)
                        });
                        let clock_moved = start_moved
                            || with.iter().any(|b| {
                                b.contains(r#"FieldURI="calendar:EndTimeZone""#)
                                    && !b.contains(r#"<t:EndTimeZone Id="UTC"/>"#)
                            });
                        let rule_clock = if start_moved {
                            DayZone::Tz(crate::test_zone("Europe/Berlin"))
                        } else {
                            DayZone::Tz(cal_core::Zone::UTC)
                        };
                        // A series the server holds on a named zone and this
                        // edit puts on UTC (or on none).
                        let switched_to_utc = kind == EventIdKind::RecurringMaster
                            && !before.all_day
                            && !edit.all_day
                            && edit.recurrence.is_some()
                            && cal_core::series_clock_zone(before.series_zone()).is_some()
                            && cal_core::series_clock_zone(edit.series_zone()).is_none();
                        for block in with {
                            // The fifth exception, on purpose: Exchange's own
                            // UTC zone, which only the server's copy can ask
                            // for — it says the series repeated on a zone the
                            // edit leaves (decision 99a).
                            let zone_field = block.contains(r#"FieldURI="calendar:StartTimeZone""#)
                                || block.contains(r#"FieldURI="calendar:EndTimeZone""#);
                            if zone_field && switched_to_utc && block.contains(r#"Id="UTC""#) {
                                continue;
                            }
                            // The sixth and seventh exceptions, on purpose (3d):
                            // only the server's copy knows the zone an edge
                            // holds. Where the edit takes it away on the host's
                            // proof (D1), it goes as Exchange's own `UTC`; where
                            // it takes it away without that proof, or keeps the
                            // edge's zone (decision 106), the edge keeps the
                            // SERVER's, and the pair goes with it. Without the
                            // copy, a zone goes only on that proof.
                            let windows = |zone: Option<&str>| {
                                series_windows_zone(false, zone, Some(&server))
                                    .ok()
                                    .flatten()
                                    .unwrap_or("UTC")
                            };
                            let named = |zone: Option<&str>| named_clock(zone).is_some();
                            let edges = [
                                (
                                    before.tzid.as_deref(),
                                    edit.tzid.as_deref(),
                                    EventField::Zone,
                                ),
                                (
                                    before.end_tzid.as_deref(),
                                    edit.end_tzid.as_deref(),
                                    EventField::EndZone,
                                ),
                            ];
                            let servers_somewhere = edges.iter().any(|(held, edited, field)| {
                                (named(*held) && !named(*edited)) || keep.contains(field)
                            });
                            if zone_field
                                && servers_somewhere
                                && edges.iter().any(|(held, edited, _)| {
                                    block.contains(&format!(r#"Id="{}""#, windows(*held)))
                                        || block.contains(&format!(r#"Id="{}""#, windows(*edited)))
                                })
                            {
                                continue;
                            }
                            // The second exception, on purpose: a slot written
                            // only because the clock moves is the SERVER's
                            // (decisions 106, 240), not this device's kept one.
                            let slot_field = [
                                "calendar:Start\"",
                                "calendar:End\"",
                                "calendar:IsAllDayEvent\"",
                            ]
                            .iter()
                            .any(|f| block.contains(&format!(r#"FieldURI="{f}"#)));
                            let servers_slot = block.contains(&format_ews_datetime(before.start))
                                || block.contains(&format_ews_datetime(before.end))
                                || block.contains(&format!(
                                    "<t:IsAllDayEvent>{}</t:IsAllDayEvent>",
                                    before.all_day
                                ));
                            if slot_field
                                && clock_moved
                                && servers_slot
                                && [EventField::Start, EventField::End, EventField::AllDay]
                                    .iter()
                                    .any(|f| keep.contains(f))
                            {
                                continue;
                            }
                            // The third exception, on purpose: where the edit
                            // keeps the server's slot, the edit's rule starts on
                            // THAT slot's first day — the one the server keeps —
                            // which a write without the copy, writing the edit's
                            // slot, cannot know.
                            let slot_kept =
                                [EventField::Start, EventField::End, EventField::AllDay]
                                    .iter()
                                    .any(|f| keep.contains(f));
                            let rule_on_servers_slot = edit.recurrence.as_ref().and_then(|r| {
                                rrule_to_ews_recurrence(
                                    &r.rrule,
                                    rule_first_day(
                                        before.start,
                                        before.all_day,
                                        Some(&rule_clock),
                                        &Local,
                                    ),
                                )
                                .ok()
                            });
                            if slot_kept
                                && block.contains(r#"FieldURI="calendar:Recurrence""#)
                                && rule_on_servers_slot.is_some_and(|rule| block.contains(&rule))
                            {
                                continue;
                            }
                            // The fourth exception, on purpose: where the edit
                            // keeps the all-day flag of a server item that is
                            // timed, the zone is the one a timed item takes —
                            // read from the kept slot, like the rule — which a
                            // write without the copy, writing this device's
                            // all-day flag, never names (46a).
                            let zone_field = block.contains(r#"FieldURI="calendar:StartTimeZone""#)
                                || block.contains(r#"FieldURI="calendar:EndTimeZone""#);
                            let timed_servers_zone =
                                series_windows_zone(false, edit.series_zone(), Some(&server))
                                    .unwrap();
                            if zone_field
                                && keep.contains(&EventField::AllDay)
                                && !before.all_day
                                && timed_servers_zone.is_some_and(|id| block.contains(id))
                            {
                                continue;
                            }
                            // The first exception, on purpose: a kept rule and
                            // its zone are the SERVER's, rebuilt on the start
                            // being written (decision 106) — so they are the
                            // server's own values, not this device's.
                            // The end's zone is kept on its own (3d): with the
                            // rule only where the edit left it alone too.
                            let rule_or_zone = ["calendar:Recurrence", "calendar:StartTimeZone"]
                                .iter()
                                .any(|f| block.contains(&format!(r#"FieldURI="{f}""#)))
                                || (keep.contains(&EventField::EndZone)
                                    && block.contains(r#"FieldURI="calendar:EndTimeZone""#));
                            if rule_or_zone && keep.contains(&EventField::Recurrence) {
                                let rule = before.recurrence.as_ref().map(|r| {
                                    rrule_to_ews_recurrence(
                                        &r.rrule,
                                        rule_first_day(
                                            edit.start,
                                            edit.all_day,
                                            Some(&rule_clock),
                                            &Local,
                                        ),
                                    )
                                    .unwrap()
                                });
                                let zone = series_windows_zone(
                                    edit.all_day,
                                    before.series_zone(),
                                    Some(&server),
                                )
                                .unwrap();
                                // Each edge its own (3d): the server's zone at
                                // either edge, or its `UTC` where it has none.
                                let servers_edge =
                                    [before.tzid.as_deref(), before.end_tzid.as_deref()]
                                        .into_iter()
                                        .any(|held| {
                                            block.contains(&format!(r#"Id="{}""#, windows(held)))
                                        });
                                assert!(
                                    rule.is_some_and(|rule| block.contains(&rule))
                                        || zone.is_some_and(|zone| block.contains(zone))
                                        || servers_edge,
                                    "{kind:?}, {before_name} -> {edit_name}, kept {keep:?}: a \
                                     kept rule or zone that is not the server's:\n{block}",
                                );
                                // Its VALUE may be the server's; whether it is
                                // written at all is still the no-before
                                // write's call — except the server's zone,
                                // which rides along with a written slot where
                                // the edit's own rule carries none, and the
                                // server's rule, which an all-day series given
                                // a time always rewrites (M7), where the edit
                                // has none for the no-before write to write.
                                let uri_of = |b: &str| {
                                    b.split(r#"FieldURI=""#)
                                        .nth(1)
                                        .and_then(|rest| rest.split('"').next())
                                        .map(str::to_owned)
                                };
                                let uri = uri_of(&block);
                                let servers_zone_only =
                                    uri.as_deref().is_some_and(|u| u.ends_with("TimeZone"))
                                        && series_windows_zone(
                                            edit.all_day,
                                            edit.series_zone(),
                                            Some(&server),
                                        )
                                        .unwrap()
                                        .is_none();
                                let servers_rule_only = uri.as_deref()
                                    == Some("calendar:Recurrence")
                                    && before.all_day
                                    && !edit.all_day
                                    && edit.recurrence.is_none();
                                assert!(
                                    servers_zone_only
                                        || servers_rule_only
                                        || without.iter().any(|b| uri_of(b) == uri),
                                    "{kind:?}, {before_name} -> {edit_name}, kept {keep:?}: a \
                                     kept rule or zone written with a before but not without \
                                     one:\n{block}",
                                );
                                continue;
                            }
                            assert!(
                                without.contains(&block),
                                "{kind:?}, {before_name} -> {edit_name}, kept {keep:?}: written \
                             with a before but not without one, or with another value:\n{block}",
                            );
                        }
                    }
                }
            }
        }
    }

    /// Each gated field, both ways: changed against the before, it is written;
    /// equal to it, it is not. A gate that is dropped, inverted or wired to
    /// the wrong field fails here, by the name of the case.
    #[test]
    fn each_field_is_written_exactly_when_it_changed() {
        let before = Event {
            description: Some("Bring the notes".into()),
            location: Some("Room 2".into()),
            reminders: quarter_hour(),
            ..zoned_master(Some("Europe/Berlin"))
        };
        let slot: &[&str] = &["calendar:Start", "calendar:End", "calendar:IsAllDayEvent"];
        let zone: &[&str] = &["calendar:StartTimeZone", "calendar:EndTimeZone"];
        let cases: Vec<(&str, Event, Vec<&str>)> = vec![
            ("nothing", before.clone(), vec![]),
            (
                "title",
                Event {
                    title: "Weekly sync".into(),
                    ..before.clone()
                },
                vec!["item:Subject"],
            ),
            (
                "description",
                Event {
                    description: Some("Bring the minutes".into()),
                    ..before.clone()
                },
                vec!["item:Body"],
            ),
            (
                "location",
                Event {
                    location: Some("Room 3".into()),
                    ..before.clone()
                },
                vec!["calendar:Location"],
            ),
            (
                "no location",
                Event {
                    location: None,
                    ..before.clone()
                },
                vec!["calendar:Location"],
            ),
            (
                "reminder",
                Event {
                    reminders: vec![Reminder {
                        kind: ReminderKind::Relative { minutes_before: 30 },
                        sound: None,
                    }],
                    ..before.clone()
                },
                vec!["item:ReminderIsSet", "item:ReminderMinutesBeforeStart"],
            ),
            (
                "no reminder",
                Event {
                    reminders: Vec::new(),
                    ..before.clone()
                },
                vec!["item:ReminderIsSet"],
            ),
            (
                // Same day, same weekday: the rule as built is the same, so it
                // stays; the zone rides with the slot, ahead of it.
                "an hour later",
                Event {
                    start: before.start + chrono::Duration::hours(1),
                    end: before.end + chrono::Duration::hours(1),
                    ..before.clone()
                },
                [zone, slot].concat(),
            ),
            (
                "daily",
                Event {
                    recurrence: Some(EventRecurrence {
                        rrule: "FREQ=DAILY".into(),
                        exceptions: Vec::new(),
                    }),
                    tzid: Some("Europe/Berlin".into()),
                    end_tzid: Some("Europe/Berlin".into()),
                    ..before.clone()
                },
                [zone, &["calendar:Recurrence"][..]].concat(),
            ),
            (
                // Another clock (decision 240): the zone, then the slot on it;
                // 10:00 in Berlin is the same Wednesday in New York, so the
                // rule as built stays (decision 241).
                "zone only",
                Event {
                    recurrence: Some(EventRecurrence {
                        rrule: "FREQ=WEEKLY".into(),
                        exceptions: Vec::new(),
                    }),
                    tzid: Some("America/New_York".into()),
                    end_tzid: Some("America/New_York".into()),
                    ..before.clone()
                },
                [zone, slot].concat(),
            ),
            (
                "no rule",
                Event {
                    recurrence: None,
                    ..before.clone()
                },
                vec!["calendar:Recurrence"],
            ),
            (
                // Each edge its own (3d): the end's zone alone opens the
                // zones, and its clock moves the slot.
                "end zone only",
                Event {
                    end_tzid: Some("America/New_York".into()),
                    ..before.clone()
                },
                [zone, slot].concat(),
            ),
        ];
        for (name, edit, expected) in cases {
            // Stored as Exchange stores a Berlin series: in W. Europe.
            let (set, del) = event_to_update_field_xml_in(
                &edit,
                Some(&before),
                &w_europe_zones(),
                None,
                EventIdKind::RecurringMaster,
                &crate::test_zone("Europe/Berlin"),
            )
            .unwrap();
            let written: Vec<String> = field_uris(&set)
                .into_iter()
                .chain(field_uris(&del))
                .collect();
            assert_eq!(written, expected, "{name}:\nset: {set}\ndel: {del}");
        }
    }

    /// A series dragged to another day keeps its rule's TEXT, but not the rule
    /// Exchange stores: the range's StartDate is the start's date, and a weekly
    /// rule without BYDAY repeats on the start's weekday. Both go out again, or
    /// the server keeps the old first day (review of #89).
    #[test]
    fn a_series_moved_to_another_day_rewrites_its_rule() {
        let weekly = zoned_master(Some("Europe/Berlin"));
        let ten_days = Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=DAILY;COUNT=10".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            ..zoned_master(Some("Europe/Berlin"))
        };
        for (before, days, first_day, also) in [
            (
                weekly,
                1,
                "2026-05-21",
                "<t:DaysOfWeek>Thursday</t:DaysOfWeek>",
            ),
            (
                ten_days,
                7,
                "2026-05-27",
                "<t:NumberOfOccurrences>10</t:NumberOfOccurrences>",
            ),
        ] {
            let edit = Event {
                start: before.start + chrono::Duration::days(days),
                end: before.end + chrono::Duration::days(days),
                ..before.clone()
            };
            let (set, _) = event_to_update_field_xml_on(
                &edit,
                Some(&before),
                None,
                EventIdKind::RecurringMaster,
            )
            .unwrap();
            let rrule = &before.recurrence.as_ref().unwrap().rrule;
            assert!(
                field_uris(&set).contains(&"calendar:Recurrence".to_string()),
                "{rrule}: {set}"
            );
            assert!(
                set.contains(&format!("<t:StartDate>{first_day}</t:StartDate>")),
                "{rrule}: {set}"
            );
            assert!(set.contains(also), "{rrule}: {set}");
        }
    }

    /// Every field but the slot, as the host marks an edit that only moved it.
    fn all_but_the_slot() -> Vec<EventField> {
        EventField::ALL
            .into_iter()
            .filter(|f| {
                !matches!(
                    f,
                    EventField::Start
                        | EventField::End
                        | EventField::Attendees
                        | EventField::ColorHex
                )
            })
            .collect()
    }

    /// Decision 106, the round-5 remnant. A row that inherited the SERIES'
    /// content (#88's fallback), moved by the user. What the user did not
    /// touch is kept, so the occurrence's own title, place and reminder —
    /// which differ from the row's — are not overwritten with the series'.
    #[test]
    fn an_inherited_occurrence_writes_only_what_the_user_moved() {
        let opened = Event {
            etag: Some("inherited:ECK:MCK".into()),
            location: Some("Room 1".into()),
            ..saved_single("Standup")
        };
        let own = Event {
            title: "Kickoff".into(),
            location: Some("Room 7".into()),
            reminders: quarter_hour(),
            ..opened.clone()
        };
        let mut moved = Event {
            start: opened.start + chrono::Duration::hours(2),
            end: opened.end + chrono::Duration::hours(2),
            ..opened.clone()
        };
        moved.keep_fields = cal_core::event_diff::kept_fields(&moved, Some(&opened), true);

        let (set, del) =
            event_to_update_field_xml_on(&moved, Some(&own), None, EventIdKind::Exception).unwrap();
        assert_eq!(
            field_uris(&set),
            ["calendar:Start", "calendar:End", "calendar:IsAllDayEvent"],
            "{set}"
        );
        assert!(del.is_empty(), "{del}");

        // Without the host's proof, the comparison with the server alone writes
        // the row's stale content back — what #89 did, and still does then.
        let blind = Event {
            keep_fields: Vec::new(),
            ..moved.clone()
        };
        let (set, _) =
            event_to_update_field_xml_on(&blind, Some(&own), None, EventIdKind::Exception).unwrap();
        assert!(set.contains("<t:Subject>Standup</t:Subject>"), "{set}");
    }

    /// A zoned weekly series (no BYDAY), which another device has since moved
    /// from Wednesday to Thursday; this device's copy still says Wednesday.
    fn series_moved_elsewhere() -> (Event, Event) {
        let opened = zoned_master(Some("Europe/Berlin"));
        let server = Event {
            start: opened.start + chrono::Duration::days(1),
            end: opened.end + chrono::Duration::days(1),
            ..opened.clone()
        };
        (opened, server)
    }

    /// A slot that puts a start on the server that is not the server's takes
    /// the rule along, rebuilt from that start — even a kept rule. Otherwise
    /// the start says Wednesday and the stored rule's first day Thursday.
    #[test]
    fn a_slot_that_moves_the_servers_start_rebuilds_a_kept_rule() {
        let (opened, server) = series_moved_elsewhere();
        let mut longer = Event {
            end: opened.end + chrono::Duration::minutes(30),
            ..opened.clone()
        };
        longer.keep_fields = cal_core::event_diff::kept_fields(&longer, Some(&opened), true);
        assert!(longer.keep_fields.contains(&EventField::Start));
        assert!(longer.keep_fields.contains(&EventField::Recurrence));

        let (set, _) = event_to_update_field_xml_on(
            &longer,
            Some(&server),
            None,
            EventIdKind::RecurringMaster,
        )
        .unwrap();
        assert!(
            field_uris(&set).contains(&"calendar:Recurrence".to_string()),
            "{set}"
        );
        assert!(
            set.contains("<t:StartDate>2026-05-20</t:StartDate>"),
            "{set}"
        );
        assert!(
            set.contains("<t:DaysOfWeek>Wednesday</t:DaysOfWeek>"),
            "{set}"
        );
    }

    /// A kept rule under a start that stays where the server has it is the
    /// server's: another device's COUNT survives a change to the duration.
    #[test]
    fn a_kept_rule_under_a_start_that_stays_is_left_as_the_server_has_it() {
        let opened = zoned_master(Some("Europe/Berlin"));
        let server = Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;COUNT=5".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            ..opened.clone()
        };
        let mut longer = Event {
            end: opened.end + chrono::Duration::minutes(30),
            ..opened.clone()
        };
        longer.keep_fields = cal_core::event_diff::kept_fields(&longer, Some(&opened), true);

        let (set, _) = event_to_update_field_xml_on(
            &longer,
            Some(&server),
            None,
            EventIdKind::RecurringMaster,
        )
        .unwrap();
        assert!(
            !field_uris(&set).contains(&"calendar:Recurrence".to_string()),
            "{set}"
        );
    }

    /// And the other way round: a rule the user changed, built from a kept
    /// start another device has since moved, brings its slot along.
    #[test]
    fn a_changed_rule_on_a_start_the_server_moved_brings_the_slot_along() {
        let (opened, server) = series_moved_elsewhere();
        let mut daily = Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=DAILY".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            ..opened.clone()
        };
        daily.keep_fields = cal_core::event_diff::kept_fields(&daily, Some(&opened), true);
        assert!(daily.keep_fields.contains(&EventField::Start));

        let (set, _) =
            event_to_update_field_xml_on(&daily, Some(&server), None, EventIdKind::RecurringMaster)
                .unwrap();
        let written = field_uris(&set);
        for field in ["calendar:Start", "calendar:End", "calendar:Recurrence"] {
            assert!(written.contains(&field.to_string()), "{field}: {set}");
        }
    }

    /// Without a copy to compare with, a moved series still writes its rule —
    /// a missing copy's rule is unknown, not equal — and a moved single never
    /// deletes one.
    #[test]
    fn a_blind_write_that_moves_a_series_writes_its_rule() {
        let series = zoned_master(Some("Europe/Berlin"));
        let moved = Event {
            start: series.start + chrono::Duration::days(1),
            end: series.end + chrono::Duration::days(1),
            keep_fields: all_but_the_slot(),
            ..series.clone()
        };
        let (set, del) =
            event_to_update_field_xml_on(&moved, None, None, EventIdKind::RecurringMaster).unwrap();
        assert!(
            set.contains("<t:StartDate>2026-05-21</t:StartDate>"),
            "{set}"
        );
        assert!(del.is_empty(), "{del}");

        let single = Event {
            keep_fields: all_but_the_slot(),
            ..saved_single("Standup")
        };
        let moved = Event {
            start: single.start + chrono::Duration::days(1),
            end: single.end + chrono::Duration::days(1),
            ..single
        };
        let (set, del) =
            event_to_update_field_xml_on(&moved, None, None, EventIdKind::Single).unwrap();
        assert_eq!(
            field_uris(&set),
            ["calendar:Start", "calendar:End", "calendar:IsAllDayEvent"],
            "{set}"
        );
        // No field is deleted; Aperio's marker may be, as the copy is unknown
        // (review round 2, finding 6).
        assert!(field_uris(&del).is_empty(), "no rule is deleted: {del}");
    }

    /// A kept rule that must go along with a moved start is the SERVER's rule,
    /// rebuilt on that start: another device's end-after-five survives a drag
    /// of the series to another day.
    #[test]
    fn a_kept_rule_is_the_servers_when_the_slot_takes_it_along() {
        let opened = zoned_master(Some("Europe/Berlin"));
        let server = Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;COUNT=5".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            ..opened.clone()
        };
        let mut dragged = Event {
            start: opened.start + chrono::Duration::days(1),
            end: opened.end + chrono::Duration::days(1),
            ..opened.clone()
        };
        dragged.keep_fields = cal_core::event_diff::kept_fields(&dragged, Some(&opened), true);
        assert!(dragged.keep_fields.contains(&EventField::Recurrence));

        let (set, del) = event_to_update_field_xml_on(
            &dragged,
            Some(&server),
            None,
            EventIdKind::RecurringMaster,
        )
        .unwrap();
        assert!(
            set.contains("<t:NumberOfOccurrences>5</t:NumberOfOccurrences>"),
            "the server's end: {set}"
        );
        assert!(
            set.contains("<t:StartDate>2026-05-21</t:StartDate>"),
            "{set}"
        );
        assert!(del.is_empty(), "{del}");
    }

    /// A series another device has since made a single stays a single when
    /// this one moves it: a kept rule is rebuilt only onto a rule that is there.
    #[test]
    fn a_moved_series_never_restores_a_rule_the_server_dropped() {
        let opened = Event {
            etag: Some("v1".into()),
            ..zoned_master(Some("Europe/Berlin"))
        };
        let server = Event {
            recurrence: None,
            ..opened.clone()
        };
        let mut moved = Event {
            start: opened.start + chrono::Duration::hours(1),
            end: opened.end + chrono::Duration::hours(1),
            ..opened.clone()
        };
        moved.keep_fields = cal_core::event_diff::kept_fields(&moved, Some(&opened), true);

        let (set, del) =
            event_to_update_field_xml_on(&moved, Some(&server), None, EventIdKind::RecurringMaster)
                .unwrap();
        assert!(set.contains(r#"FieldURI="calendar:Start""#), "{set}");
        assert!(!set.contains("calendar:Recurrence"), "{set}");
        assert!(!del.contains("calendar:Recurrence"), "{del}");
        // The single's own zones ride along with its slot (3d, D3).
        assert!(
            set.contains(r#"<t:StartTimeZone Id="W. Europe Standard Time"/>"#),
            "{set}"
        );
    }

    /// A kept rule's zone is the server's too: another device moved the series
    /// to New York, and lengthening it here does not put it back in Berlin.
    #[test]
    fn a_kept_rules_zone_is_the_servers() {
        let opened = zoned_master(Some("Europe/Berlin"));
        let server = Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("America/New_York".into()),
            end_tzid: Some("America/New_York".into()),
            ..opened.clone()
        };
        let mut longer = Event {
            end: opened.end + chrono::Duration::minutes(30),
            ..opened.clone()
        };
        longer.keep_fields = cal_core::event_diff::kept_fields(&longer, Some(&opened), true);

        let (set, _) = event_to_update_field_xml_on(
            &longer,
            Some(&server),
            None,
            EventIdKind::RecurringMaster,
        )
        .unwrap();
        assert!(
            set.contains(r#"<t:StartTimeZone Id="Eastern Standard Time"/>"#),
            "{set}"
        );
        assert!(!set.contains("W. Europe"), "{set}");
    }

    /// An event the user moved but whose rule they never touched — there was
    /// none when they opened it — does not delete the rule another device has
    /// since given it.
    #[test]
    fn a_moved_event_never_deletes_a_rule_it_did_not_touch() {
        let opened = Event {
            etag: Some("v1".into()),
            ..saved_single("Standup")
        };
        let server = Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            ..opened.clone()
        };
        let mut moved = Event {
            start: opened.start + chrono::Duration::days(1),
            end: opened.end + chrono::Duration::days(1),
            ..opened.clone()
        };
        moved.keep_fields = cal_core::event_diff::kept_fields(&moved, Some(&opened), true);

        let (_, del) =
            event_to_update_field_xml_on(&moved, Some(&server), None, EventIdKind::Single).unwrap();
        assert!(!del.contains("calendar:Recurrence"), "{del}");
    }

    /// A rule that did not change is neither written nor deleted — and a
    /// title-only save on a zoned series carries no zone pair either.
    #[test]
    fn an_unchanged_recurrence_is_neither_set_nor_deleted() {
        let before = zoned_master(Some("Europe/Berlin"));
        let edit = Event {
            title: "Weekly sync".into(),
            ..before.clone()
        };
        let (set, del) =
            event_to_update_field_xml_on(&edit, Some(&before), None, EventIdKind::RecurringMaster)
                .unwrap();
        assert_eq!(field_uris(&set), ["item:Subject"], "{set}");
        assert!(del.is_empty(), "{del}");
    }

    /// The zone rides with the RULE, not with the clock: weekly to daily
    /// without moving the series still carries the zone the series repeats in
    /// (decision 41a), because a rule written without one re-expands in UTC.
    /// It goes first, and the stored clock stays, so no slot follows it.
    #[test]
    fn a_rule_change_carries_the_zone_even_when_the_time_stands_still() {
        let before = zoned_master(Some("Europe/Berlin"));
        let edit = Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=DAILY".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            ..before.clone()
        };
        let (set, _) = event_to_update_field_xml_in(
            &edit,
            Some(&before),
            &w_europe_zones(),
            None,
            EventIdKind::RecurringMaster,
            &crate::test_zone("Europe/Berlin"),
        )
        .unwrap();
        assert_eq!(
            field_uris(&set),
            [
                "calendar:StartTimeZone",
                "calendar:EndTimeZone",
                "calendar:Recurrence",
            ],
            "{set}",
        );
    }

    /// The slot is one fact: turning an event into an all-day one writes both
    /// boundaries with it, because `all_day_boundary` rewrites them from the
    /// flag, in the stored zones, and Exchange validates a Start against the
    /// End it has stored.
    #[test]
    fn the_slot_is_written_as_one() {
        let before = saved_single("Trip");
        let edit = Event {
            all_day: true,
            ..before.clone()
        };
        let (set, _) =
            event_to_update_field_xml_on(&edit, Some(&before), None, EventIdKind::Single).unwrap();
        assert_eq!(
            field_uris(&set),
            ["calendar:Start", "calendar:End", "calendar:IsAllDayEvent"],
            "{set}",
        );
    }

    /// The invitee rules keep their authority: what goes out is decided by
    /// `keep_attendees` and `clear_attendees` (decisions 71a, 74a), never by
    /// the field diff. The host knows whether the edit touched the list; the
    /// diff only knows that this device's copy of it looks the same.
    #[test]
    fn attendees_are_not_suppressed_by_the_field_diff() {
        let before = Event {
            attendees: vec!["alice@example.com".into()],
            ..saved_single("Review")
        };
        let edit = Event {
            title: "Review, moved room".into(),
            ..before.clone()
        };
        let (set, _) =
            event_to_update_field_xml_on(&edit, Some(&before), None, EventIdKind::Single).unwrap();
        assert_eq!(
            field_uris(&set),
            ["item:Subject", "calendar:RequiredAttendees"],
            "{set}",
        );
    }

    /// Live test round 3: Exchange refuses `DeleteItemField calendar:Recurrence`
    /// on an exception (`ErrorInvalidPropertyDelete`) and fails the whole
    /// update. An override edit carries no rule, so the delete must stay out
    /// for an exception target, and stay in for every other kind.
    #[test]
    fn an_update_of_an_exception_never_deletes_its_rule() {
        let override_edit = Event {
            recurrence: None,
            ..zoned_master(None)
        };
        let (_, del) =
            event_to_update_field_xml_on(&override_edit, None, None, EventIdKind::Exception)
                .unwrap();
        assert!(!del.contains("calendar:Recurrence"), "{del}");
        // Without a copy to compare with, an absent location is still cleared.
        assert!(del.contains(r#"FieldURI="calendar:Location""#), "{del}");
        // With one, it is not touched at all: it never differed (58a). This
        // half is the round-5 defect; the rule half above is round 3's.
        let (set, del) = event_to_update_field_xml_on(
            &override_edit,
            Some(&override_edit),
            None,
            EventIdKind::Exception,
        )
        .unwrap();
        assert!(
            !set.contains("calendar:Location") && !del.contains("calendar:Location"),
            "set: {set}\ndel: {del}",
        );
        for kind in [EventIdKind::Single, EventIdKind::RecurringMaster] {
            let (_, del) = event_to_update_field_xml_on(&override_edit, None, None, kind).unwrap();
            assert!(
                del.contains(r#"FieldURI="calendar:Recurrence""#),
                "{kind:?}: {del}"
            );
        }
    }

    #[test]
    fn encode_then_decode_event_id_roundtrips() {
        let cases = [
            (EventIdKind::Single, "I1", Some("C1")),
            (EventIdKind::Occurrence, "I2", Some("C2")),
            (EventIdKind::Exception, "I3", Some("C3")),
            (EventIdKind::RecurringMaster, "I4", None),
        ];
        for (kind, id, ck) in cases {
            let encoded = encode_event_id(kind, id, ck);
            let decoded = decode_event_id(&encoded);
            assert_eq!(decoded.kind, kind);
            assert_eq!(decoded.item_id, id);
            assert_eq!(decoded.change_key.as_deref(), ck);
        }
    }

    #[test]
    fn decode_event_id_falls_back_to_single_for_unprefixed_legacy_ids() {
        // ids minted before 6f.1c land as "id|ck" without a prefix —
        // decoder should treat them as Single so persisted local-only
        // EXDATE rows etc keep resolving.
        let decoded = decode_event_id("RAW-ID|RAW-CK");
        assert_eq!(decoded.kind, EventIdKind::Single);
        assert_eq!(decoded.item_id, "RAW-ID");
        assert_eq!(decoded.change_key.as_deref(), Some("RAW-CK"));
    }

    #[test]
    fn decode_event_id_handles_id_without_change_key() {
        let decoded = decode_event_id("O:JUST-ID");
        assert_eq!(decoded.kind, EventIdKind::Occurrence);
        assert_eq!(decoded.item_id, "JUST-ID");
        assert!(decoded.change_key.is_none());
    }

    #[test]
    fn to_event_picks_kind_from_calendar_item_type() {
        let mk = |item_type: Option<&str>| ParsedItem {
            my_response_type: None,
            uid: None,
            invites_by_file: false,
            item_id: "IID".into(),
            change_key: Some("ICK".into()),
            subject: "X".into(),
            body: None,
            location: None,
            start: Some("2026-05-20T08:00:00Z".parse().unwrap()),
            end: Some("2026-05-20T09:00:00Z".parse().unwrap()),
            is_all_day: false,
            is_recurring: false,
            reminder_is_set: false,
            reminder_minutes_before_start: None,
            created: None,
            last_modified: None,
            item_type: item_type.map(String::from),
            start_time_zone: None,
            end_time_zone: None,
            start_zone_definition: None,
            end_zone_definition: None,
            original_start: None,
            recurrence: None,
            deleted_occurrence_starts: Vec::new(),
            modified_occurrences: Vec::new(),
            organizer: None,
            attendees: Vec::new(),
            detail_fetched: false,
            cancelled: false,
            appointment_state: None,
        };
        assert_eq!(to_event(mk(Some("Single")), "FID").unwrap().id, "S:IID|ICK");
        assert_eq!(
            to_event(mk(Some("Occurrence")), "FID").unwrap().id,
            "O:IID|ICK"
        );
        assert_eq!(
            to_event(mk(Some("Exception")), "FID").unwrap().id,
            "E:IID|ICK"
        );
        assert_eq!(
            to_event(mk(Some("RecurringMaster")), "FID").unwrap().id,
            "M:IID|ICK",
        );
        // Missing element → Single (defensive default).
        assert_eq!(to_event(mk(None), "FID").unwrap().id, "S:IID|ICK");
    }

    #[test]
    fn parse_first_item_id_extracts_attrs() {
        let xml = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body>
    <m:CreateItemResponse>
      <m:ResponseMessages>
        <m:CreateItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="NEWID" ChangeKey="NEWCK"/>
            </t:CalendarItem>
          </m:Items>
        </m:CreateItemResponseMessage>
      </m:ResponseMessages>
    </m:CreateItemResponse>
  </s:Body>
</s:Envelope>"#;
        let r = parse_first_item_id(xml).unwrap();
        assert_eq!(r.id, "NEWID");
        assert_eq!(r.change_key.as_deref(), Some("NEWCK"));
    }

    // ── EWS recurrence parser ────────────────────────────────────

    /// Each test below runs the same script: hand-craft the
    /// expected RRULE → `rrule_to_ews_recurrence` to obtain the
    /// XML the server would send → `parse_ews_recurrence` →
    /// `to_rrule()`. The roundtrip must produce a semantically
    /// equivalent rule string (same key/value pairs, order may
    /// differ — we compare after normalising).
    fn normalise_rrule(s: &str) -> Vec<String> {
        let mut parts: Vec<String> = s.split(';').map(str::to_string).collect();
        parts.sort();
        parts
    }
    fn assert_rrule_equivalent(a: &str, b: &str) {
        assert_eq!(
            normalise_rrule(a),
            normalise_rrule(b),
            "RRULE not equivalent: {a} vs {b}",
        );
    }

    #[test]
    fn parse_daily_recurrence_roundtrips() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence("FREQ=DAILY;INTERVAL=3", start.date_naive()).unwrap();
        let rec = parse_ews_recurrence(&xml).unwrap();
        assert_eq!(rec.pattern, EwsRecurrencePattern::Daily { interval: 3 },);
        assert_eq!(rec.range, EwsRecurrenceRange::NoEnd);
        assert_rrule_equivalent(&rec.to_rrule(), "FREQ=DAILY;INTERVAL=3");
    }

    #[test]
    fn parse_weekly_with_byday_roundtrips() {
        let start: DateTime<Utc> = "2026-05-20T08:00:00Z".parse().unwrap();
        let xml =
            rrule_to_ews_recurrence("FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=10", start.date_naive())
                .unwrap();
        let rec = parse_ews_recurrence(&xml).unwrap();
        assert_eq!(
            rec.pattern,
            EwsRecurrencePattern::Weekly {
                interval: 1,
                days_of_week: vec![EwsDay::Monday, EwsDay::Wednesday, EwsDay::Friday],
                first_day_of_week: EwsDay::Monday,
            },
        );
        assert_eq!(rec.range, EwsRecurrenceRange::Numbered { occurrences: 10 },);
        assert_rrule_equivalent(&rec.to_rrule(), "FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=10");
    }

    #[test]
    fn weekly_first_day_of_week_round_trips_through_wkst() {
        let start: DateTime<Utc> = "2026-07-05T09:00:00Z".parse().unwrap();

        // WRITE: a WKST=SU rule pins the wire FirstDayOfWeek to Sunday.
        let xml = rrule_to_ews_recurrence(
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,MO,TU;WKST=SU",
            start.date_naive(),
        )
        .unwrap();
        assert!(
            xml.contains("<t:FirstDayOfWeek>Sunday</t:FirstDayOfWeek>"),
            "expected Sunday first-day on the wire, got {xml}",
        );

        // READ back: the pattern carries Sunday, and to_rrule re-emits WKST=SU so
        // the frontend expands the straddling series on the right week grid.
        let rec = parse_ews_recurrence(&xml).unwrap();
        assert!(matches!(
            rec.pattern,
            EwsRecurrencePattern::Weekly {
                first_day_of_week: EwsDay::Sunday,
                ..
            }
        ));
        assert!(
            rec.to_rrule().contains("WKST=SU"),
            "expected WKST=SU, got {}",
            rec.to_rrule(),
        );

        // A Monday-week rule: FirstDayOfWeek=Monday on the wire, but NO WKST in
        // the RRULE (the RFC-5545 default — keeps the common rule byte-identical).
        let mon = rrule_to_ews_recurrence("FREQ=WEEKLY;BYDAY=TH", start.date_naive()).unwrap();
        assert!(mon.contains("<t:FirstDayOfWeek>Monday</t:FirstDayOfWeek>"));
        assert!(!parse_ews_recurrence(&mon)
            .unwrap()
            .to_rrule()
            .contains("WKST"));
    }

    #[test]
    fn parse_absolute_monthly_with_enddate_roundtrips() {
        let start: DateTime<Utc> = "2026-05-15T08:00:00Z".parse().unwrap();
        let xml = rrule_to_ews_recurrence(
            "FREQ=MONTHLY;BYMONTHDAY=15;UNTIL=20271231T000000Z",
            start.date_naive(),
        )
        .unwrap();
        let rec = parse_ews_recurrence(&xml).unwrap();
        assert_eq!(
            rec.pattern,
            EwsRecurrencePattern::AbsoluteMonthly {
                interval: 1,
                day_of_month: 15,
            },
        );
        assert_eq!(
            rec.range,
            EwsRecurrenceRange::EndDate {
                end: "2027-12-31".into(),
            },
        );
        // Reader re-emits UNTIL as an end-of-day UTC instant so the
        // rule validates against a UTC DTSTART (the strict `rrule`
        // crate rejects a date-only UNTIL there).
        assert_rrule_equivalent(
            &rec.to_rrule(),
            "FREQ=MONTHLY;BYMONTHDAY=15;UNTIL=20271231T235959Z",
        );
    }

    #[test]
    fn parse_absolute_yearly_roundtrips() {
        let start: DateTime<Utc> = "2026-03-21T09:00:00Z".parse().unwrap();
        let xml =
            rrule_to_ews_recurrence("FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=21", start.date_naive())
                .unwrap();
        let rec = parse_ews_recurrence(&xml).unwrap();
        assert_eq!(
            rec.pattern,
            EwsRecurrencePattern::AbsoluteYearly {
                day_of_month: 21,
                month: EwsMonth::March,
            },
        );
        assert_eq!(rec.range, EwsRecurrenceRange::NoEnd);
        assert_rrule_equivalent(&rec.to_rrule(), "FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=21");
    }

    #[test]
    fn parse_recurrence_relative_monthly_single_day() {
        // "Third Wednesday of every month" — single-day Relative
        // shape. The RRULE form folds the index prefix into the
        // BYDAY token (`BYDAY=3WE`) rather than emitting a
        // separate BYSETPOS; rrule.js handles both forms
        // identically but the single-token form is what
        // we ship.
        let xml = r#"<t:Recurrence>
            <t:RelativeMonthlyRecurrence>
              <t:Interval>1</t:Interval>
              <t:DaysOfWeek>Wednesday</t:DaysOfWeek>
              <t:DayOfWeekIndex>Third</t:DayOfWeekIndex>
            </t:RelativeMonthlyRecurrence>
            <t:NoEndRecurrence>
              <t:StartDate>2024-05-15</t:StartDate>
            </t:NoEndRecurrence>
          </t:Recurrence>"#;
        let rec = parse_ews_recurrence(xml).unwrap();
        assert_eq!(
            rec.pattern,
            EwsRecurrencePattern::RelativeMonthly {
                interval: 1,
                days_of_week: vec![EwsDay::Wednesday],
                day_of_week_index: EwsDayOfWeekIndex::Third,
            },
        );
        assert_rrule_equivalent(&rec.to_rrule(), "FREQ=MONTHLY;BYDAY=3WE");
    }

    #[test]
    fn parse_recurrence_relative_monthly_last_weekday_composite() {
        // "Last weekday of every other month" — composite DaysOfWeek
        // token (`Weekday`) + Last index. Expansion: Weekday → MO-FR,
        // multi-day branch → BYDAY=MO,TU,WE,TH,FR + BYSETPOS=-1.
        let xml = r#"<t:Recurrence>
            <t:RelativeMonthlyRecurrence>
              <t:Interval>2</t:Interval>
              <t:DaysOfWeek>Weekday</t:DaysOfWeek>
              <t:DayOfWeekIndex>Last</t:DayOfWeekIndex>
            </t:RelativeMonthlyRecurrence>
            <t:NoEndRecurrence>
              <t:StartDate>2026-01-30</t:StartDate>
            </t:NoEndRecurrence>
          </t:Recurrence>"#;
        let rec = parse_ews_recurrence(xml).unwrap();
        match &rec.pattern {
            EwsRecurrencePattern::RelativeMonthly {
                interval,
                days_of_week,
                day_of_week_index,
            } => {
                assert_eq!(*interval, 2);
                assert_eq!(
                    days_of_week,
                    &vec![
                        EwsDay::Monday,
                        EwsDay::Tuesday,
                        EwsDay::Wednesday,
                        EwsDay::Thursday,
                        EwsDay::Friday,
                    ],
                );
                assert_eq!(*day_of_week_index, EwsDayOfWeekIndex::Last);
            }
            other => panic!("expected RelativeMonthly, got {other:?}"),
        }
        assert_rrule_equivalent(
            &rec.to_rrule(),
            "FREQ=MONTHLY;INTERVAL=2;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
        );
    }

    #[test]
    fn parse_recurrence_relative_yearly() {
        // "First Friday of March every year".
        let xml = r#"<t:Recurrence>
            <t:RelativeYearlyRecurrence>
              <t:DaysOfWeek>Friday</t:DaysOfWeek>
              <t:DayOfWeekIndex>First</t:DayOfWeekIndex>
              <t:Month>March</t:Month>
            </t:RelativeYearlyRecurrence>
            <t:NoEndRecurrence>
              <t:StartDate>2026-03-06</t:StartDate>
            </t:NoEndRecurrence>
          </t:Recurrence>"#;
        let rec = parse_ews_recurrence(xml).unwrap();
        assert_eq!(
            rec.pattern,
            EwsRecurrencePattern::RelativeYearly {
                days_of_week: vec![EwsDay::Friday],
                day_of_week_index: EwsDayOfWeekIndex::First,
                month: EwsMonth::March,
            },
        );
        assert_rrule_equivalent(&rec.to_rrule(), "FREQ=YEARLY;BYMONTH=3;BYDAY=1FR");
    }

    #[test]
    fn parse_recurrence_relative_monthly_requires_day_of_week_index() {
        // Server returns RelativeMonthly without the required
        // DayOfWeekIndex element — surface as Protocol so the
        // caller drops just this row's recurrence (consistent with
        // the AbsoluteYearly + missing-Month case).
        let xml = r#"<t:Recurrence>
            <t:RelativeMonthlyRecurrence>
              <t:Interval>1</t:Interval>
              <t:DaysOfWeek>Monday</t:DaysOfWeek>
            </t:RelativeMonthlyRecurrence>
            <t:NoEndRecurrence>
              <t:StartDate>2026-01-01</t:StartDate>
            </t:NoEndRecurrence>
          </t:Recurrence>"#;
        let err = parse_ews_recurrence(xml).unwrap_err();
        match err {
            EwsError::Protocol(m) => assert!(m.contains("DayOfWeekIndex"), "got {m}"),
            other => panic!("expected Protocol, got {other:?}"),
        }
    }

    #[test]
    fn parse_recurrence_handles_unprefixed_namespaces() {
        // Some servers (or aggressive XML stripping intermediaries)
        // drop the `t:` namespace prefix on element names. The
        // walker compares on local names already, so this should
        // still parse — guard the invariant with a test.
        let xml = r#"<Recurrence>
            <DailyRecurrence>
              <Interval>2</Interval>
            </DailyRecurrence>
            <NoEndRecurrence>
              <StartDate>2026-01-01</StartDate>
            </NoEndRecurrence>
          </Recurrence>"#;
        let rec = parse_ews_recurrence(xml).unwrap();
        assert_eq!(rec.pattern, EwsRecurrencePattern::Daily { interval: 2 });
    }

    #[test]
    fn parse_recurrence_rejects_missing_pattern() {
        let xml = r#"<t:Recurrence>
            <t:NoEndRecurrence>
              <t:StartDate>2026-01-01</t:StartDate>
            </t:NoEndRecurrence>
          </t:Recurrence>"#;
        let err = parse_ews_recurrence(xml).unwrap_err();
        assert!(matches!(err, EwsError::Protocol(_)));
    }

    #[test]
    fn parse_recurrence_rejects_missing_range() {
        let xml = r#"<t:Recurrence>
            <t:DailyRecurrence><t:Interval>1</t:Interval></t:DailyRecurrence>
          </t:Recurrence>"#;
        let err = parse_ews_recurrence(xml).unwrap_err();
        assert!(matches!(err, EwsError::Protocol(_)));
    }

    /// Exchange may append a zone to a range's dates: `Z` was measured live
    /// on StartDate (rounds 2 and 3), and api.rs's master fixture uses that
    /// shape; `+01:00` on both dates of a W. Europe series (the 8a live test);
    /// a west offset is the schema's form, unmeasured. Every spelling ends on
    /// its own date, and the rule stays one the expanders accept.
    #[test]
    fn an_end_date_reads_as_its_date_whatever_zone_exchange_appends() {
        for end in [
            "2026-11-05",
            "2026-11-05Z",
            "2026-11-05+02:00",
            "2026-11-05-05:00",
            "2026-11-05T00:00:00Z",
        ] {
            let xml = format!(
                "<t:Recurrence>\
                   <t:DailyRecurrence><t:Interval>1</t:Interval></t:DailyRecurrence>\
                   <t:EndDateRecurrence>\
                     <t:StartDate>2026-11-02Z</t:StartDate><t:EndDate>{end}</t:EndDate>\
                   </t:EndDateRecurrence>\
                 </t:Recurrence>"
            );
            let rec = parse_ews_recurrence(&xml).unwrap();
            assert_eq!(
                rec.range,
                EwsRecurrenceRange::EndDate {
                    end: "2026-11-05".into()
                },
                "EndDate {end} is stored as its date",
            );
            assert_eq!(
                rec.to_rrule(),
                "FREQ=DAILY;UNTIL=20261105T235959Z",
                "EndDate {end}"
            );
        }
    }

    /// An item cached before READ_RULE 3 holds the date as Exchange sent it.
    /// Emitting it again must mend the rule, not repeat the broken UNTIL.
    #[test]
    fn a_cached_end_date_with_its_zone_still_emits_a_valid_rule() {
        for end in ["2026-11-05Z", "2026-11-05-05:00", "2026-11-05+02:00"] {
            let rec = EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 1 },
                range: EwsRecurrenceRange::EndDate {
                    end: end.to_string(),
                },
            };
            assert_eq!(
                rec.to_rrule(),
                "FREQ=DAILY;UNTIL=20261105T235959Z",
                "cached {end}"
            );
            // The rrule crate reads the rule too: deleting one occurrence
            // finds its InstanceIndex through it (third of 2-5 Nov).
            let at = |d: &str| d.parse::<DateTime<Utc>>().unwrap();
            assert_eq!(
                nominal_occurrence_index(
                    &rec,
                    at("2026-11-02T08:00:00Z"),
                    at("2026-11-04T08:00:00Z")
                ),
                Some(3),
                "cached {end}",
            );
        }
    }

    // ── SyncFolderItems response parser ──────────────────────────

    #[test]
    fn parse_sync_response_with_create_update_delete() {
        // Exercises all three change kinds in one batch + the
        // SyncState + IncludesLastItemInRange tail. Folder/IDs
        // come from a real EWS log so the shape matches what
        // Exchange Online actually emits.
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:SyncFolderItemsResponse>
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:SyncState>STATE-COOKIE-VALUE</m:SyncState>
          <m:IncludesLastItemInRange>false</m:IncludesLastItemInRange>
          <m:Changes>
            <t:Create>
              <t:CalendarItem>
                <t:ItemId Id="NEW-1" ChangeKey="CK-1"/>
                <t:Subject>Brand new</t:Subject>
                <t:Start>2026-05-20T08:00:00Z</t:Start>
                <t:End>2026-05-20T09:00:00Z</t:End>
                <t:IsAllDayEvent>false</t:IsAllDayEvent>
                <t:IsRecurring>false</t:IsRecurring>
                <t:IsCancelled>false</t:IsCancelled>
                <t:AppointmentState>5</t:AppointmentState>
                <t:CalendarItemType>Single</t:CalendarItemType>
              </t:CalendarItem>
            </t:Create>
            <t:Update>
              <t:CalendarItem>
                <t:ItemId Id="UPD-1" ChangeKey="CK-2"/>
                <t:Subject>Edited</t:Subject>
                <t:Start>2026-05-21T10:00:00Z</t:Start>
                <t:End>2026-05-21T11:00:00Z</t:End>
                <t:IsAllDayEvent>false</t:IsAllDayEvent>
                <t:IsRecurring>true</t:IsRecurring>
                <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
              </t:CalendarItem>
            </t:Update>
            <t:Delete>
              <t:ItemId Id="DEL-1" ChangeKey="CK-3"/>
            </t:Delete>
          </m:Changes>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </soap:Body>
</soap:Envelope>"#;
        let r = parse_sync_folder_items_response(xml).unwrap();
        assert_eq!(r.new_sync_state, "STATE-COOKIE-VALUE");
        assert!(!r.includes_last);
        assert_eq!(r.changes.len(), 3);
        match &r.changes[0] {
            SyncChange::Create(item) => {
                assert_eq!(item.item_id, "NEW-1");
                assert_eq!(item.change_key.as_deref(), Some("CK-1"));
                assert_eq!(item.subject, "Brand new");
                assert_eq!(item.item_type.as_deref(), Some("Single"));
                // AppointmentState is parsed off the SyncFolderItems shape
                // (the asfCanceled 0x4 bit drives cancelled detection).
                assert!(!item.cancelled);
                assert_eq!(item.appointment_state, Some(5));
            }
            other => panic!("expected Create, got {other:?}"),
        }
        match &r.changes[1] {
            SyncChange::Update(item) => {
                assert_eq!(item.item_id, "UPD-1");
                assert_eq!(item.subject, "Edited");
                assert!(item.is_recurring);
                assert_eq!(item.item_type.as_deref(), Some("RecurringMaster"));
            }
            other => panic!("expected Update, got {other:?}"),
        }
        match &r.changes[2] {
            SyncChange::Delete(id) => assert_eq!(id, "DEL-1"),
            other => panic!("expected Delete, got {other:?}"),
        }
    }

    #[test]
    fn parse_sync_response_includes_last_true_signals_end_of_pagination() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:SyncFolderItemsResponse>
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:SyncState>FINAL-COOKIE</m:SyncState>
          <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
          <m:Changes/>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </soap:Body>
</soap:Envelope>"#;
        let r = parse_sync_folder_items_response(xml).unwrap();
        assert_eq!(r.new_sync_state, "FINAL-COOKIE");
        assert!(r.includes_last);
        assert!(r.changes.is_empty());
    }

    #[test]
    fn parse_sync_response_rejects_missing_sync_state() {
        // A response without `<m:SyncState>` is malformed — the
        // caller would otherwise persist an empty cookie and
        // accidentally restart the sync from scratch.
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:SyncFolderItemsResponse>
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
          <m:Changes/>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </soap:Body>
</soap:Envelope>"#;
        let err = parse_sync_folder_items_response(xml).unwrap_err();
        assert!(matches!(err, EwsError::Protocol(_)));
    }

    // ── SOAP envelope (sync_folder_items) ────────────────────────

    #[test]
    fn sync_folder_items_envelope_includes_recurrence_fields_and_sync_state() {
        let body = crate::soap::sync_folder_items(
            "FOLDER-ID",
            Some("FOLDER-CK"),
            Some("PRIOR-COOKIE"),
            512,
        );
        // SyncFolderItems wrapper + folder id + change key.
        assert!(body.contains("<m:SyncFolderItems>"));
        assert!(body.contains(r#"<t:FolderId Id="FOLDER-ID" ChangeKey="FOLDER-CK"/>"#));
        // Prior state cookie is echoed back so the server replies
        // with deltas only.
        assert!(body.contains("<m:SyncState>PRIOR-COOKIE</m:SyncState>"));
        // MaxChangesReturned matches what we asked for.
        assert!(body.contains("<m:MaxChangesReturned>512</m:MaxChangesReturned>"));
        // Recurrence + exception field URIs requested — otherwise
        // EWS would drop them from the default shape.
        assert!(body.contains(r#"FieldURI="calendar:Recurrence""#));
        assert!(body.contains(r#"FieldURI="calendar:ModifiedOccurrences""#));
        assert!(body.contains(r#"FieldURI="calendar:DeletedOccurrences""#));
    }

    #[test]
    fn parse_sync_response_captures_recurrence_and_deleted_occurrences() {
        // A master row carrying a `<t:Recurrence>` block PLUS a
        // `<t:DeletedOccurrences>` list — the two pieces of
        // metadata the read path needs to render the series
        // correctly. The walker has to handle them inline (no
        // collision with the master's own `<t:Start>`).
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:SyncFolderItemsResponse>
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:SyncState>NEW-STATE</m:SyncState>
          <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
          <m:Changes>
            <t:Create>
              <t:CalendarItem>
                <t:ItemId Id="MASTER-1" ChangeKey="CK-A"/>
                <t:Subject>Wöchentliches Standup</t:Subject>
                <t:Start>2026-05-04T09:00:00Z</t:Start>
                <t:End>2026-05-04T09:30:00Z</t:End>
                <t:IsAllDayEvent>false</t:IsAllDayEvent>
                <t:IsRecurring>true</t:IsRecurring>
                <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
                <t:Recurrence>
                  <t:WeeklyRecurrence>
                    <t:Interval>1</t:Interval>
                    <t:DaysOfWeek>Monday</t:DaysOfWeek>
                  </t:WeeklyRecurrence>
                  <t:NoEndRecurrence>
                    <t:StartDate>2026-05-04</t:StartDate>
                  </t:NoEndRecurrence>
                </t:Recurrence>
                <t:DeletedOccurrences>
                  <t:DeletedOccurrence>
                    <t:Start>2026-05-18T09:00:00Z</t:Start>
                  </t:DeletedOccurrence>
                  <t:DeletedOccurrence>
                    <t:Start>2026-06-15T09:00:00Z</t:Start>
                  </t:DeletedOccurrence>
                </t:DeletedOccurrences>
              </t:CalendarItem>
            </t:Create>
          </m:Changes>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </soap:Body>
</soap:Envelope>"#;
        let r = parse_sync_folder_items_response(xml).unwrap();
        assert_eq!(r.changes.len(), 1);
        let item = match &r.changes[0] {
            SyncChange::Create(i) => i,
            other => panic!("expected Create, got {other:?}"),
        };
        // Master fields survived the recurrence subtree walk —
        // critical guard: the inner `<t:Start>` in DeletedOccurrence
        // must NOT overwrite the master's own start.
        assert_eq!(item.item_id, "MASTER-1");
        assert_eq!(item.subject, "Wöchentliches Standup");
        assert_eq!(
            item.start.unwrap().to_rfc3339(),
            "2026-05-04T09:00:00+00:00",
        );
        // Recurrence assembled.
        let rec = item.recurrence.as_ref().expect("recurrence parsed");
        assert_eq!(
            rec.pattern,
            EwsRecurrencePattern::Weekly {
                interval: 1,
                days_of_week: vec![EwsDay::Monday],
                first_day_of_week: EwsDay::Monday,
            },
        );
        assert_eq!(rec.range, EwsRecurrenceRange::NoEnd);
        // Deleted occurrences captured as datetimes — the master's
        // own start (May 4) is NOT in this list.
        assert_eq!(item.deleted_occurrence_starts.len(), 2);
        assert_eq!(
            item.deleted_occurrence_starts[0].to_rfc3339(),
            "2026-05-18T09:00:00+00:00",
        );
        assert_eq!(
            item.deleted_occurrence_starts[1].to_rfc3339(),
            "2026-06-15T09:00:00+00:00",
        );
    }

    #[test]
    fn parse_sync_response_captures_start_time_zone() {
        // A recurring master carries its WINDOWS zone in <t:StartTimeZone>; the
        // walker must capture it (and NOT confuse it with EndTimeZone) so the
        // mapper can translate it to IANA for DST-correct expansion.
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:SyncFolderItemsResponse>
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:SyncState>NEW-STATE</m:SyncState>
          <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
          <m:Changes>
            <t:Create>
              <t:CalendarItem>
                <t:ItemId Id="MASTER-TZ" ChangeKey="CK"/>
                <t:Subject>OAGDU</t:Subject>
                <t:Start>2025-12-15T00:00:00Z</t:Start>
                <t:End>2025-12-15T01:00:00Z</t:End>
                <t:IsRecurring>true</t:IsRecurring>
                <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
                <t:StartTimeZone Id="Eastern Standard Time" Name="Eastern Standard Time"/>
                <t:EndTimeZone Id="Eastern Standard Time"/>
                <t:Recurrence>
                  <t:WeeklyRecurrence>
                    <t:Interval>1</t:Interval>
                    <t:DaysOfWeek>Sunday</t:DaysOfWeek>
                  </t:WeeklyRecurrence>
                  <t:NoEndRecurrence>
                    <t:StartDate>2025-12-15</t:StartDate>
                  </t:NoEndRecurrence>
                </t:Recurrence>
              </t:CalendarItem>
            </t:Create>
          </m:Changes>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </soap:Body>
</soap:Envelope>"#;
        let r = parse_sync_folder_items_response(xml).unwrap();
        let item = match &r.changes[0] {
            SyncChange::Create(i) => i,
            other => panic!("expected Create, got {other:?}"),
        };
        // Captured from StartTimeZone (the master's own Start also survived).
        assert_eq!(
            item.start_time_zone.as_deref(),
            Some("Eastern Standard Time")
        );
        // The end zone is captured on its own: it tells a series created
        // without a zone (`tzone://Microsoft/Utc`) from a Greenwich one.
        assert_eq!(item.end_time_zone.as_deref(), Some("Eastern Standard Time"));
        assert_eq!(
            item.start.unwrap().to_rfc3339(),
            "2025-12-15T00:00:00+00:00"
        );
        // …and it reads as tzdata's zone for the frontend expander.
        assert_eq!(
            crate::windows_tz::read_windows_zone(item.start_time_zone.as_deref().unwrap()),
            crate::windows_tz::WindowsZoneRead::Zone("America/New_York")
        );
    }

    /// A custom zone's definition with W. Europe's rules, under the id Toni's
    /// mailbox shows for a custom zone (`Customized Time Zone`, Name empty).
    /// Synthetic rules. The 8a live test captured Exchange 2019 echoing a
    /// definition the test wrote: Name empty, period ids rewritten to
    /// `trule:Microsoft/Registry/Customized Time Zone/1-Standard`. No
    /// definition from an iPhone or an invitation has been captured.
    const CUSTOM_ZONE_BODY: &str = r#"<t:Periods>
                    <t:Period Bias="-PT1H" Name="Standard" Id="custom/std"/>
                    <t:Period Bias="-PT2H" Name="Daylight" Id="custom/dst"/>
                  </t:Periods>
                  <t:TransitionsGroups>
                    <t:TransitionsGroup Id="0">
                      <t:RecurringDayTransition>
                        <t:To Kind="Period">custom/dst</t:To>
                        <t:TimeOffset>PT2H</t:TimeOffset>
                        <t:Month>3</t:Month>
                        <t:DayOfWeek>Sunday</t:DayOfWeek>
                        <t:Occurrence>-1</t:Occurrence>
                      </t:RecurringDayTransition>
                      <t:RecurringDayTransition>
                        <t:To Kind="Period">custom/std</t:To>
                        <t:TimeOffset>PT3H</t:TimeOffset>
                        <t:Month>10</t:Month>
                        <t:DayOfWeek>Sunday</t:DayOfWeek>
                        <t:Occurrence>-1</t:Occurrence>
                      </t:RecurringDayTransition>
                    </t:TransitionsGroup>
                  </t:TransitionsGroups>
                  <t:Transitions>
                    <t:Transition><t:To Kind="Group">0</t:To></t:Transition>
                  </t:Transitions>"#;

    fn zone_item(start_zone: &str, end_zone: &str) -> String {
        format!(
            r#"<t:CalendarItem>
                <t:ItemId Id="ZONED" ChangeKey="CK"/>
                <t:Subject>Zone</t:Subject>
                <t:Start>2026-10-11T22:00:00Z</t:Start>
                <t:End>2026-10-12T22:00:00Z</t:End>
                <t:IsAllDayEvent>true</t:IsAllDayEvent>
                <t:CalendarItemType>Single</t:CalendarItemType>
                {start_zone}
                {end_zone}
              </t:CalendarItem>"#
        )
    }

    fn in_sync_response(item: &str) -> ParsedItem {
        let xml = format!(
            r#"<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body><m:SyncFolderItemsResponse><m:ResponseMessages>
    <m:SyncFolderItemsResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:SyncState>S</m:SyncState>
      <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
      <m:Changes><t:Create>{item}</t:Create></m:Changes>
    </m:SyncFolderItemsResponseMessage>
  </m:ResponseMessages></m:SyncFolderItemsResponse></soap:Body>
</soap:Envelope>"#
        );
        match parse_sync_folder_items_response(&xml)
            .unwrap()
            .changes
            .remove(0)
        {
            SyncChange::Create(item) => item,
            other => panic!("expected Create, got {other:?}"),
        }
    }

    fn in_get_item_response(item: &str) -> ParsedItem {
        let xml = format!(
            r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:Items>{item}</m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#
        );
        parse_get_calendar_items_response(&xml).unwrap().remove(0)
    }

    /// A meeting whose invitations the user sends as a file: Aperio's marker
    /// on the item and someone to invite (DESIGN-invitation-file.md, X1).
    /// Exchange answers with the set id in its own spelling.
    #[test]
    fn the_invitations_by_file_marker_reads_as_such() {
        let item = |marker: &str, attendees: &str| {
            format!(
                r#"<t:CalendarItem>
        <t:ItemId Id="IID" ChangeKey="ICK"/>
        <t:Subject>Planning</t:Subject>
        {marker}
        <t:Start>2026-12-14T09:00:00Z</t:Start>
        <t:End>2026-12-14T10:00:00Z</t:End>
        <t:CalendarItemType>Single</t:CalendarItemType>
        <t:MyResponseType>Organizer</t:MyResponseType>
        {attendees}
      </t:CalendarItem>"#
            )
        };
        let marker = r#"<t:ExtendedProperty><t:ExtendedFieldURI PropertySetId="{1a9b2c8d-4e6f-4a7b-8c9d-0e1f2a3b4c5d}" PropertyName="AperioInvitesByFile" PropertyType="Boolean"/><t:Value>true</t:Value></t:ExtendedProperty>"#;
        let other = r#"<t:ExtendedProperty><t:ExtendedFieldURI PropertySetId="1a9b2c8d-4e6f-4a7b-8c9d-0e1f2a3b4c5d" PropertyName="Other" PropertyType="Boolean"/><t:Value>true</t:Value></t:ExtendedProperty>"#;
        let ana = r#"<t:RequiredAttendees><t:Attendee><t:Mailbox><t:Name>Ana</t:Name><t:EmailAddress>ana@example.org</t:EmailAddress></t:Mailbox><t:ResponseType>Unknown</t:ResponseType></t:Attendee></t:RequiredAttendees>"#;

        let parsed = in_get_item_response(&item(marker, ana));
        assert!(parsed.invites_by_file);
        let event = to_event(parsed, "cal").unwrap();
        assert!(event.invites_by_file);
        assert_eq!(event.attendees.len(), 1);

        // Another property, or no marker: not one.
        for (m, a) in [(other, ana), ("", ana)] {
            let event = to_event(in_get_item_response(&item(m, a)), "cal").unwrap();
            assert!(!event.invites_by_file, "{m} / {a}");
        }
        // The marker as the item holds it, guests or not: an update compares
        // with what is stored (review round 1, finding 5).
        let bare = to_event(in_get_item_response(&item(marker, "")), "cal").unwrap();
        assert!(bare.invites_by_file);
        assert!(bare.attendees.is_empty());
    }

    /// Both item parsers put a zone's definition on its own boundary, after a
    /// self-closing zone on the other one. The flag the walker replaced stayed
    /// set after a self-closing start zone; it fed only a nested definition's
    /// id, so it never misread an item, but a definition read through it would
    /// have landed on the start.
    #[test]
    fn a_zone_definition_lands_on_its_own_boundary() {
        let id_only = r#"<t:StartTimeZone Id="W. Europe Standard Time"/>"#;
        let custom_end = format!(
            r#"<t:EndTimeZone Id="Customized Time Zone" Name="">{CUSTOM_ZONE_BODY}</t:EndTimeZone>"#
        );
        let custom_start = format!(
            r#"<t:StartTimeZone Id="Customized Time Zone" Name="">{CUSTOM_ZONE_BODY}</t:StartTimeZone>"#
        );
        let id_only_end = r#"<t:EndTimeZone Id="W. Europe Standard Time"/>"#;
        for parse in [in_sync_response, in_get_item_response] {
            let item = parse(&zone_item(id_only, &custom_end));
            assert_eq!(
                item.start_time_zone.as_deref(),
                Some("W. Europe Standard Time")
            );
            assert_eq!(item.start_zone_definition, None);
            assert_eq!(item.end_time_zone.as_deref(), Some("Customized Time Zone"));
            let def = item.end_zone_definition.expect("the end zone's definition");
            assert_eq!(def.periods.len(), 2);
            assert_eq!(def.groups.len(), 1);
            assert_eq!(def.groups[0].transitions.len(), 2);
            assert_eq!(def.transitions.len(), 1);
            let rules = crate::zone_definition::ZoneRules::try_from(&def).unwrap();
            assert_eq!(
                rules.midnight("2026-10-12".parse().unwrap()),
                Some("2026-10-11T22:00:00Z".parse().unwrap())
            );
            // The item's own fields after the zones are still read.
            assert_eq!(item.subject, "Zone");

            let item = parse(&zone_item(&custom_start, id_only_end));
            assert_eq!(
                item.start_time_zone.as_deref(),
                Some("Customized Time Zone")
            );
            assert!(item.start_zone_definition.is_some());
            assert_eq!(
                item.end_time_zone.as_deref(),
                Some("W. Europe Standard Time")
            );
            assert_eq!(item.end_zone_definition, None);

            // An id that names a clock by itself keeps no definition: it is
            // never read, and the cache would carry it for every item.
            for id in [
                "W. Europe Standard Time",
                "Europe/Berlin",
                "tzone://Microsoft/Utc",
            ] {
                let named =
                    format!(r#"<t:StartTimeZone Id="{id}">{CUSTOM_ZONE_BODY}</t:StartTimeZone>"#);
                let item = parse(&zone_item(&named, ""));
                assert_eq!(item.start_zone_definition, None, "{id}");
            }
        }
    }

    /// An id holding a character XML escapes reads the same in an attribute
    /// and in a `<To>` target, so the definition still makes a clock. The
    /// zone's own id is decoded too.
    #[test]
    fn ids_with_escaped_characters_match_their_targets() {
        let body = CUSTOM_ZONE_BODY
            .replace("custom/", "Pacific (US &amp; Canada)/")
            .replace(
                r#"TransitionsGroup Id="0""#,
                r#"TransitionsGroup Id="g &amp; 0""#,
            )
            .replace(
                r#"<t:To Kind="Group">0</t:To>"#,
                r#"<t:To Kind="Group">g &amp; 0</t:To>"#,
            );
        assert!(
            body.contains(r#"<t:To Kind="Group">g &amp; 0</t:To>"#),
            "{body}"
        );
        let start = format!(
            r#"<t:StartTimeZone Id="Pacific Time (US &amp; Canada)" Name="">{body}</t:StartTimeZone>"#
        );
        let end = r#"<t:EndTimeZone Id="W. Europe Standard Time"/>"#;
        for parse in [in_sync_response, in_get_item_response] {
            let item = parse(&zone_item(&start, end));
            assert_eq!(
                item.start_time_zone.as_deref(),
                Some("Pacific Time (US & Canada)")
            );
            let def = item
                .start_zone_definition
                .expect("the start zone's definition");
            assert_eq!(def.periods[0].id, "Pacific (US & Canada)/std");
            let rules = crate::zone_definition::ZoneRules::try_from(&def).unwrap();
            assert_eq!(
                rules.midnight("2026-10-12".parse().unwrap()),
                Some("2026-10-11T22:00:00Z".parse().unwrap())
            );
        }
    }

    /// A server that wraps the definition in a `TimeZoneDefinition` names the
    /// id there; it still reaches the item.
    #[test]
    fn a_nested_definition_gives_its_id() {
        let nested = format!(
            r#"<t:StartTimeZone><t:TimeZoneDefinition Id="Customized Time Zone">{CUSTOM_ZONE_BODY}</t:TimeZoneDefinition></t:StartTimeZone>"#
        );
        for parse in [in_sync_response, in_get_item_response] {
            let item = parse(&zone_item(&nested, ""));
            assert_eq!(
                item.start_time_zone.as_deref(),
                Some("Customized Time Zone")
            );
            assert!(item.start_zone_definition.is_some());
        }
    }

    /// The zones of an imported invitation's series as Exchange 2019 stored
    /// them (live run 130307): the start zone under the file's TZID as its
    /// name beside an empty id, the end zone the other way round. Both read as
    /// tzdata's `Europe/Berlin`, and the series repeats in it, not in UTC.
    #[test]
    fn an_imported_series_reads_its_zone_from_the_name() {
        let series = |start: &str, end: &str| {
            format!(
                r#"<t:CalendarItem>
                <t:ItemId Id="SERIES" ChangeKey="CK"/>
                <t:Subject>Jour fixe</t:Subject>
                <t:Start>2026-11-02T09:00:00Z</t:Start>
                <t:End>2026-11-02T10:00:00Z</t:End>
                <t:IsAllDayEvent>false</t:IsAllDayEvent>
                <t:IsRecurring>true</t:IsRecurring>
                <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
                <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek><t:FirstDayOfWeek>Monday</t:FirstDayOfWeek></t:WeeklyRecurrence><t:NumberedRecurrence><t:StartDate>2026-11-02+01:00</t:StartDate><t:NumberOfOccurrences>4</t:NumberOfOccurrences></t:NumberedRecurrence></t:Recurrence>
                {start}
                {end}
              </t:CalendarItem>"#
            )
        };
        let imported = series(
            &format!(
                r#"<t:StartTimeZone Name="Europe/Berlin" Id="">{CUSTOM_ZONE_BODY}</t:StartTimeZone>"#
            ),
            &format!(
                r#"<t:EndTimeZone Name="" Id="Europe/Berlin">{CUSTOM_ZONE_BODY}</t:EndTimeZone>"#
            ),
        );
        for parse in [in_sync_response, in_get_item_response] {
            let item = parse(&imported);
            assert_eq!(item.start_time_zone.as_deref(), Some("Europe/Berlin"));
            assert_eq!(item.end_time_zone.as_deref(), Some("Europe/Berlin"));
            // A name that is a clock by itself keeps no definition either.
            assert_eq!(item.start_zone_definition, None);
            // The end has an id of its own (f7d, D3 started here).
            assert!(!StoredZones::of(&item).end_borrowed);
            let event = to_event(item, "FID|CK").unwrap();
            let recurrence = event.recurrence.expect("the series' rule");
            assert_eq!(recurrence.rrule, "FREQ=WEEKLY;BYDAY=MO;COUNT=4");
            assert_eq!(event.tzid.as_deref(), Some("Europe/Berlin"));
            assert_eq!(event.end_tzid.as_deref(), Some("Europe/Berlin"));
        }

        // A zone Exchange knows by its id keeps it; the display name beside
        // it is never read. An empty id with no name stays empty, as before.
        let registry = series(
            r#"<t:StartTimeZone Id="W. Europe Standard Time" Name="(UTC+01:00) Amsterdam, Berlin, Bern, Rom, Stockholm, Wien"/>"#,
            r#"<t:EndTimeZone Id="" Name=""/>"#,
        );
        for parse in [in_sync_response, in_get_item_response] {
            let item = parse(&registry);
            assert_eq!(
                item.start_time_zone.as_deref(),
                Some("W. Europe Standard Time")
            );
            assert_eq!(item.end_time_zone.as_deref(), Some(""));
            // No zone of the end's own: it is stored as the start's.
            let stored = StoredZones::of(&item);
            assert!(stored.end_borrowed);
            assert_eq!(stored.end, stored.start);
        }
    }

    /// An exception read on its own carries the slot it fills as its own
    /// `OriginalStart`; a master's `OriginalStart`s belong to its modified
    /// occurrences and must not leak onto the master.
    /// Decision 58a: the GetItem parser knew neither the location, nor the
    /// reminder, nor the all-day flag, nor the timestamps — the shape never
    /// asked for them, so an occurrence read through it could only inherit the
    /// series'. Both are fixed; this is the parser half.
    #[test]
    fn get_item_reads_what_an_occurrence_owns() {
        let dt = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="EXC" ChangeKey="ECK"/>
        <t:Subject>Nur dieser Termin</t:Subject>
        <t:Body BodyType="Text">Agenda der Ausnahme</t:Body>
        <t:DateTimeCreated>2026-07-01T09:00:00Z</t:DateTimeCreated>
        <t:LastModifiedTime>2026-08-19T08:00:00Z</t:LastModifiedTime>
        <t:ReminderIsSet>true</t:ReminderIsSet>
        <t:ReminderMinutesBeforeStart>5</t:ReminderMinutesBeforeStart>
        <t:Location>Raum 2</t:Location>
        <t:Start>2026-08-20T15:00:00Z</t:Start>
        <t:End>2026-08-20T15:30:00Z</t:End>
        <t:IsAllDayEvent>false</t:IsAllDayEvent>
        <t:CalendarItemType>Exception</t:CalendarItemType>
        <t:OriginalStart>2026-08-20T12:00:00Z</t:OriginalStart>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let items = parse_get_calendar_items_response(xml).expect("parses");
        let exc = items.iter().find(|i| i.item_id == "EXC").expect("the item");
        assert_eq!(exc.location.as_deref(), Some("Raum 2"));
        assert!(exc.reminder_is_set);
        assert_eq!(exc.reminder_minutes_before_start, Some(5));
        assert!(!exc.is_all_day);
        assert_eq!(exc.created, Some(dt("2026-07-01T09:00:00Z")));
        assert_eq!(exc.last_modified, Some(dt("2026-08-19T08:00:00Z")));
        assert_eq!(exc.subject, "Nur dieser Termin");
        assert_eq!(exc.body.as_deref(), Some("Agenda der Ausnahme"));
    }

    /// The same names occur INSIDE `<t:ModifiedOccurrences>`, where they
    /// describe the slot rather than the master. A master's own location must
    /// not be overwritten by a nested one.
    #[test]
    fn a_masters_own_fields_survive_its_occurrence_list() {
        let dt = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="MCK"/>
        <t:Subject>Serie</t:Subject>
        <t:Location>Raum 1</t:Location>
        <t:IsAllDayEvent>false</t:IsAllDayEvent>
        <t:ReminderIsSet>true</t:ReminderIsSet>
        <t:ReminderMinutesBeforeStart>60</t:ReminderMinutesBeforeStart>
        <t:Start>2026-07-06T09:00:00Z</t:Start>
        <t:End>2026-07-06T10:00:00Z</t:End>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="EXC" ChangeKey="ECK"/>
          <t:Start>2026-07-23T15:00:00Z</t:Start>
          <t:End>2026-07-23T16:00:00Z</t:End>
          <t:OriginalStart>2026-07-20T09:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let items = parse_get_calendar_items_response(xml).expect("parses");
        let master = items.first().expect("the master");
        assert_eq!(master.location.as_deref(), Some("Raum 1"));
        assert_eq!(master.reminder_minutes_before_start, Some(60));
        assert_eq!(master.modified_occurrences.len(), 1);
        assert_eq!(
            master.modified_occurrences[0].start,
            dt("2026-07-23T15:00:00Z")
        );
        // The list carries no item of its own until the enrichment reads one.
        assert!(master.modified_occurrences[0].own.is_none());
    }

    #[test]
    fn get_item_reads_an_exceptions_own_original_start() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"
            xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
            xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <s:Body><m:GetItemResponse><m:ResponseMessages>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="EXC" ChangeKey="ECK"/>
        <t:Start>2026-07-23T15:00:00Z</t:Start>
        <t:End>2026-07-23T16:00:00Z</t:End>
        <t:CalendarItemType>Exception</t:CalendarItemType>
        <t:OriginalStart>2026-07-20T09:00:00Z</t:OriginalStart>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
    <m:GetItemResponseMessage ResponseClass="Success">
      <m:ResponseCode>NoError</m:ResponseCode>
      <m:Items><t:CalendarItem>
        <t:ItemId Id="MASTER" ChangeKey="MCK"/>
        <t:Start>2026-07-06T09:00:00Z</t:Start>
        <t:End>2026-07-06T10:00:00Z</t:End>
        <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
        <t:ModifiedOccurrences><t:Occurrence>
          <t:ItemId Id="EXC" ChangeKey="ECK"/>
          <t:Start>2026-07-23T15:00:00Z</t:Start>
          <t:End>2026-07-23T16:00:00Z</t:End>
          <t:OriginalStart>2026-07-20T09:00:00Z</t:OriginalStart>
        </t:Occurrence></t:ModifiedOccurrences>
      </t:CalendarItem></m:Items>
    </m:GetItemResponseMessage>
  </m:ResponseMessages></m:GetItemResponse></s:Body>
</s:Envelope>"#;
        let items = parse_get_calendar_items_response(xml).unwrap();
        assert_eq!(items.len(), 2);
        let slot: DateTime<Utc> = "2026-07-20T09:00:00Z".parse().unwrap();
        assert_eq!(items[0].original_start, Some(slot));
        assert_eq!(
            items[0].start,
            Some("2026-07-23T15:00:00Z".parse().unwrap())
        );
        assert_eq!(
            items[1].original_start, None,
            "the master has no slot of its own"
        );
        assert_eq!(items[1].modified_occurrences[0].original_start, slot);
    }

    /// 43b through `to_event`: the master's zone comes from both zone fields.
    /// A series Exchange stored without a zone (Greenwich start, the
    /// `tzone://Microsoft/Utc` end) repeats in UTC; the same start with a
    /// Greenwich end is an Abidjan series.
    #[test]
    fn to_event_reads_the_series_zone_from_start_and_end_zone() {
        let master = |end: &str| ParsedItem {
            item_id: "M".into(),
            change_key: Some("CK".into()),
            subject: "Weekly".into(),
            start: Some("2026-05-20T08:00:00Z".parse().unwrap()),
            end: Some("2026-05-20T09:00:00Z".parse().unwrap()),
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            start_time_zone: Some("Greenwich Standard Time".into()),
            end_time_zone: Some(end.into()),
            recurrence: Some(EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 7 },
                range: EwsRecurrenceRange::NoEnd,
            }),
            ..ParsedItem::default()
        };
        let tzid = |end: &str| {
            let event = to_event(master(end), "FID|CK").unwrap();
            assert!(event.recurrence.is_some(), "a master keeps its recurrence");
            assert_eq!(event.end_tzid, event.tzid, "{end}");
            event.tzid
        };
        assert_eq!(tzid("tzone://Microsoft/Utc"), None);
        assert_eq!(
            tzid("Greenwich Standard Time").as_deref(),
            Some("Africa/Abidjan")
        );
    }

    /// A series Exchange stores on a zone it defines in full (232) repeats on
    /// the zone that runs that clock: the device's own where it does, else the
    /// Windows table's first (Toni, 2026-11-09). Before, it repeated in UTC.
    #[test]
    fn a_series_in_a_custom_zone_repeats_on_the_zone_that_runs_its_clock() {
        use crate::zone_definition::{PeriodDef, TransitionDef, ZoneDefinition};
        let start = utc("2026-05-20T08:00:00Z");
        let master = |definition: Option<ZoneDefinition>, end: &str| ParsedItem {
            item_id: "M".into(),
            change_key: Some("CK".into()),
            subject: "Weekly".into(),
            start: Some(start),
            end: Some(start + chrono::Duration::hours(1)),
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            start_time_zone: Some("Customized Time Zone".into()),
            end_time_zone: Some(end.into()),
            start_zone_definition: definition,
            recurrence: Some(EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 7 },
                range: EwsRecurrenceRange::NoEnd,
            }),
            ..ParsedItem::default()
        };
        let fixed = |bias: &str| ZoneDefinition {
            periods: vec![PeriodDef {
                id: "only".into(),
                bias: bias.into(),
            }],
            groups: vec![],
            transitions: vec![TransitionDef::Plain {
                to_kind: "Period".into(),
                to: "only".into(),
            }],
        };
        let zone = |definition: Option<ZoneDefinition>, device: Option<&str>| {
            let (start_zone, end_zone) =
                event_zones(&master(definition, "Customized Time Zone"), start, || {
                    device.map(str::to_string)
                });
            // The end names the start's id without a definition of its own,
            // so it reads the start's (3d, D5).
            assert_eq!(end_zone, start_zone);
            start_zone
        };
        let runs_the_clock_of = |zone: &str, other: cal_core::Zone| {
            cal_core::first_clock_difference(
                &cal_core::TzClock(crate::test_zone(zone)),
                &cal_core::TzClock(other),
                cal_core::clock_window(start),
            )
            .is_none()
        };

        // W. Europe's rules under a name of their own.
        let w_europe = crate::zone_definition::tests::w_europe();
        assert_eq!(
            zone(Some(w_europe.clone()), Some("Europe/Berlin")),
            Some("Europe/Berlin")
        );
        assert_eq!(
            zone(Some(w_europe.clone()), Some("Europe/Paris")),
            Some("Europe/Paris")
        );
        // A device on another clock, or one that names none: the Windows
        // table's first zone on it, Central Europe Standard Time's.
        assert_eq!(
            zone(Some(w_europe.clone()), Some("America/New_York")),
            Some("Europe/Budapest")
        );
        assert_eq!(zone(Some(w_europe.clone()), None), Some("Europe/Budapest"));

        // The custom zone measured on Exchange 2019: UTC+03:00 all year.
        let plus_three = zone(Some(fixed("-PT3H")), None).expect("+03:00 is a zone's clock");
        assert!(
            runs_the_clock_of(plus_three, crate::test_zone("Europe/Moscow")),
            "{plus_three}"
        );
        assert_eq!(
            zone(Some(fixed("-PT14H")), None),
            Some("Pacific/Kiritimati")
        );

        // The series' own first start decides too (decision 232 with tzdata
        // 2026f): a fixed -06:00 or -07:00 clock first used in December 2025
        // is Regina's or Mazatlan's, not Edmonton's or Vancouver's, which ran
        // another offset then.
        let winter = utc("2025-12-01T15:00:00Z");
        let fixed_since_winter = |bias: &str| {
            event_zones(
                &master(Some(fixed(bias)), "Customized Time Zone"),
                winter,
                || None,
            )
            .0
        };
        assert_eq!(fixed_since_winter("PT6H"), Some("America/Regina"));
        assert_eq!(fixed_since_winter("PT7H"), Some("America/Mazatlan"));

        // +00:00 throughout is no zone, whatever the device runs.
        assert_eq!(zone(Some(fixed("PT0S")), Some("Africa/Abidjan")), None);
        // A clock no zone runs, and an id without a definition: no zone, as
        // before.
        assert_eq!(zone(Some(fixed("-PT3H17M")), Some("Europe/Berlin")), None);
        assert_eq!(zone(None, Some("Europe/Berlin")), None);
        // Made without a zone (43b) whatever the definition says.
        assert_eq!(
            event_zones(
                &master(Some(w_europe.clone()), "tzone://Microsoft/Utc"),
                start,
                || { Some("Europe/Berlin".into()) }
            ),
            (None, None)
        );

        // to_event asks this device's own zone; whichever it is, the series'
        // zone runs Berlin's clock.
        let event = to_event(master(Some(w_europe), "Customized Time Zone"), "FID|CK").unwrap();
        assert!(event.recurrence.is_some(), "a master keeps its recurrence");
        assert_eq!(event.end_tzid, event.tzid);
        let tzid = event.tzid.expect("a zone runs the definition's clock");
        assert!(
            runs_the_clock_of(&tzid, crate::test_zone("Europe/Berlin")),
            "{tzid}"
        );
    }

    /// A timed item as Exchange reads it, of one type, with its two zone ids.
    fn timed_item(kind: &str, start_id: Option<&str>, end_id: Option<&str>) -> ParsedItem {
        ParsedItem {
            item_id: "S".into(),
            change_key: Some("CK".into()),
            subject: "Call".into(),
            start: Some(utc("2026-05-20T08:00:00Z")),
            end: Some(utc("2026-05-20T09:00:00Z")),
            item_type: Some(kind.into()),
            start_time_zone: start_id.map(str::to_string),
            end_time_zone: end_id.map(str::to_string),
            ..ParsedItem::default()
        }
    }

    fn read_zones(item: ParsedItem) -> (Option<String>, Option<String>) {
        let event = to_event(item, "FID|CK").unwrap();
        (event.tzid, event.end_tzid)
    }

    fn named(start: Option<&str>, end: Option<&str>) -> (Option<String>, Option<String>) {
        (start.map(str::to_string), end.map(str::to_string))
    }

    const W_EUROPE: &str = "W. Europe Standard Time";

    /// 3d: every timed event reads both zones, each edge on its own, through
    /// the rule Exchange shares with Microsoft 365 (`read_edges`): a missing
    /// end has the start's, an end `UTC` has none, the 43b marker clears both
    /// (DESIGN-event-time-zone.md, T3). Before, a single read none.
    #[test]
    fn a_timed_single_reads_both_zones() {
        let zones =
            |start: Option<&str>, end: Option<&str>| read_zones(timed_item("Single", start, end));
        let berlin = Some("Europe/Berlin");
        assert_eq!(zones(Some(W_EUROPE), Some(W_EUROPE)), named(berlin, berlin));
        assert_eq!(
            zones(Some(W_EUROPE), Some("Eastern Standard Time")),
            named(berlin, Some("America/New_York"))
        );
        assert_eq!(
            zones(
                Some("Greenwich Standard Time"),
                Some("tzone://Microsoft/Utc")
            ),
            named(None, None)
        );
        assert_eq!(zones(Some(W_EUROPE), Some("UTC")), named(berlin, None));
        assert_eq!(zones(Some(W_EUROPE), None), named(berlin, berlin));
        assert_eq!(
            zones(
                Some("Greenwich Standard Time"),
                Some("Greenwich Standard Time")
            ),
            named(Some("Africa/Abidjan"), Some("Africa/Abidjan"))
        );
        assert_eq!(zones(None, None), named(None, None));
        // An item without its type is a single.
        let mut untyped = timed_item("Single", Some(W_EUROPE), Some(W_EUROPE));
        untyped.item_type = None;
        assert_eq!(read_zones(untyped), named(berlin, berlin));
    }

    /// 3d: a series' end reads its own zone; the rule, its end date included,
    /// stays on the start's clock.
    #[test]
    fn a_series_end_reads_its_own_zone() {
        let master = |end_id: &str| ParsedItem {
            is_recurring: true,
            recurrence: Some(EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 7 },
                range: EwsRecurrenceRange::EndDate {
                    end: "2026-06-30".into(),
                },
            }),
            ..timed_item("RecurringMaster", Some(W_EUROPE), Some(end_id))
        };
        let read = |end_id: &str| to_event(master(end_id), "FID|CK").unwrap();
        let same = read(W_EUROPE);
        let flight = read("Eastern Standard Time");
        assert_eq!(
            (flight.tzid.clone(), flight.end_tzid.clone()),
            named(Some("Europe/Berlin"), Some("America/New_York"))
        );
        let utc_end = read("UTC");
        assert_eq!(
            (utc_end.tzid.clone(), utc_end.end_tzid.clone()),
            named(Some("Europe/Berlin"), None)
        );
        assert_eq!(flight.recurrence, same.recurrence);
        assert_eq!(utc_end.recurrence, same.recurrence);
        let rule = same.recurrence.expect("a master keeps its rule").rrule;
        assert!(rule.contains("UNTIL="), "{rule}");
    }

    /// A zone definition with one fixed offset all year (`bias` as Exchange
    /// spells it: the minutes WEST of UTC).
    fn fixed_definition(bias: &str) -> crate::zone_definition::ZoneDefinition {
        use crate::zone_definition::{PeriodDef, TransitionDef, ZoneDefinition};
        ZoneDefinition {
            periods: vec![PeriodDef {
                id: "only".into(),
                bias: bias.into(),
            }],
            groups: vec![],
            transitions: vec![TransitionDef::Plain {
                to_kind: "Period".into(),
                to: "only".into(),
            }],
        }
    }

    fn custom_item(
        start_definition: Option<crate::zone_definition::ZoneDefinition>,
        end_id: Option<&str>,
        end_definition: Option<crate::zone_definition::ZoneDefinition>,
    ) -> ParsedItem {
        ParsedItem {
            start_zone_definition: start_definition,
            end_zone_definition: end_definition,
            ..timed_item("Single", Some("Customized Time Zone"), end_id)
        }
    }

    /// 3d: each edge of an item in zones Exchange defines in full (232) is
    /// named by its own definition.
    #[test]
    fn each_edge_reads_its_own_definition() {
        let item = custom_item(
            Some(crate::zone_definition::tests::w_europe()),
            Some("Customized Time Zone"),
            Some(fixed_definition("-PT3H")),
        );
        let start = utc("2026-05-20T08:00:00Z");
        let (start_zone, end_zone) = event_zones(&item, start, || Some("Europe/Berlin".into()));
        assert_eq!(start_zone, Some("Europe/Berlin"));
        let end_zone = end_zone.expect("+03:00 is a zone's clock");
        assert!(
            cal_core::first_clock_difference(
                &cal_core::TzClock(crate::test_zone(end_zone)),
                &cal_core::TzClock(crate::test_zone("Europe/Moscow")),
                cal_core::clock_window(start),
            )
            .is_none(),
            "{end_zone}"
        );
    }

    /// 3d, D5: an end that names the start's own id without a definition of
    /// its own reads the start's, as before 3d; an end with another unknown
    /// id reads none, and a missing end the start's.
    #[test]
    fn a_custom_end_without_its_definition_reads_as_the_start() {
        let start = utc("2026-05-20T08:00:00Z");
        let zones = |end_id: Option<&str>| {
            event_zones(
                &custom_item(
                    Some(crate::zone_definition::tests::w_europe()),
                    end_id,
                    None,
                ),
                start,
                || Some("Europe/Berlin".into()),
            )
        };
        let berlin = Some("Europe/Berlin");
        assert_eq!(zones(Some("Customized Time Zone")), (berlin, berlin));
        assert_eq!(zones(Some(" customized time zone ")), (berlin, berlin));
        assert_eq!(zones(Some("Kamchatka Standard Time")), (berlin, None));
        assert_eq!(zones(None), (berlin, berlin));
    }

    /// The device's zone is asked at most once, and only for a definition: the
    /// reminder scan reads every cached item every few minutes.
    #[test]
    fn the_device_is_asked_only_for_a_defined_zone() {
        let start = utc("2026-05-20T08:00:00Z");
        let asked = |item: &ParsedItem| {
            let count = std::cell::Cell::new(0);
            let _ = event_zones(item, start, || {
                count.set(count.get() + 1);
                Some("Europe/Berlin".into())
            });
            count.get()
        };
        assert_eq!(
            asked(&timed_item("Single", Some(W_EUROPE), Some(W_EUROPE))),
            0
        );
        let w_europe = crate::zone_definition::tests::w_europe;
        assert_eq!(
            asked(&custom_item(
                Some(w_europe()),
                Some("Customized Time Zone"),
                Some(w_europe())
            )),
            1
        );
        assert_eq!(
            asked(&custom_item(
                Some(w_europe()),
                Some("Customized Time Zone"),
                None
            )),
            1
        );
        assert_eq!(
            asked(&custom_item(
                Some(w_europe()),
                Some("tzone://Microsoft/Utc"),
                None
            )),
            0
        );
    }

    /// An all-day event has no zone (T2), a single or a series, whatever its
    /// item names.
    #[test]
    fn an_all_day_event_reads_no_zone() {
        for (kind, recurrence) in [
            ("Single", None),
            (
                "RecurringMaster",
                Some(EwsRecurrence {
                    pattern: EwsRecurrencePattern::Daily { interval: 7 },
                    range: EwsRecurrenceRange::NoEnd,
                }),
            ),
        ] {
            let item = ParsedItem {
                start: Some(utc("2026-10-18T22:00:00Z")),
                end: Some(utc("2026-10-19T22:00:00Z")),
                is_all_day: true,
                is_recurring: recurrence.is_some(),
                recurrence,
                ..timed_item(kind, Some(W_EUROPE), Some(W_EUROPE))
            };
            let event = to_event(item, "FID|CK").unwrap();
            assert!(event.all_day, "{kind}");
            assert_eq!((event.tzid, event.end_tzid), (None, None), "{kind}");
        }
    }

    /// E11, P3: an item typed as an occurrence or a changed one reads no zone
    /// of its own; a changed occurrence's row takes its series' zones in
    /// `override_event` (4e).
    #[test]
    fn an_exception_or_occurrence_item_reads_no_zone() {
        for kind in ["Exception", "Occurrence"] {
            assert_eq!(
                read_zones(timed_item(kind, Some(W_EUROPE), Some(W_EUROPE))),
                named(None, None),
                "{kind}"
            );
        }
    }

    #[test]
    fn parse_sync_response_captures_modified_occurrences() {
        // A master with one moved instance. Critical regression
        // guards:
        //   - the override's nested ItemId does NOT overwrite the
        //     master's ItemId (would silently retarget every
        //     subsequent push at the wrong row);
        //   - the override's nested Start/End/OriginalStart land
        //     in the right collection, NOT in the master's own
        //     start/end fields.
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:SyncFolderItemsResponse>
      <m:ResponseMessages>
        <m:SyncFolderItemsResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:SyncState>STATE</m:SyncState>
          <m:IncludesLastItemInRange>true</m:IncludesLastItemInRange>
          <m:Changes>
            <t:Create>
              <t:CalendarItem>
                <t:ItemId Id="MASTER-X" ChangeKey="CK-MX"/>
                <t:Subject>Daily standup</t:Subject>
                <t:Start>2026-06-01T09:00:00Z</t:Start>
                <t:End>2026-06-01T09:30:00Z</t:End>
                <t:IsRecurring>true</t:IsRecurring>
                <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
                <t:Recurrence>
                  <t:DailyRecurrence><t:Interval>1</t:Interval></t:DailyRecurrence>
                  <t:NumberedRecurrence>
                    <t:StartDate>2026-06-01</t:StartDate>
                    <t:NumberOfOccurrences>10</t:NumberOfOccurrences>
                  </t:NumberedRecurrence>
                </t:Recurrence>
                <t:ModifiedOccurrences>
                  <t:Occurrence>
                    <t:ItemId Id="OCC-MOVED" ChangeKey="CK-OM"/>
                    <t:Start>2026-06-03T14:00:00Z</t:Start>
                    <t:End>2026-06-03T14:30:00Z</t:End>
                    <t:OriginalStart>2026-06-03T09:00:00Z</t:OriginalStart>
                  </t:Occurrence>
                </t:ModifiedOccurrences>
              </t:CalendarItem>
            </t:Create>
          </m:Changes>
        </m:SyncFolderItemsResponseMessage>
      </m:ResponseMessages>
    </m:SyncFolderItemsResponse>
  </soap:Body>
</soap:Envelope>"#;
        let r = parse_sync_folder_items_response(xml).unwrap();
        let item = match &r.changes[0] {
            SyncChange::Create(i) => i,
            other => panic!("expected Create, got {other:?}"),
        };
        // Master fields preserved.
        assert_eq!(item.item_id, "MASTER-X");
        assert_eq!(item.change_key.as_deref(), Some("CK-MX"));
        assert_eq!(
            item.start.unwrap().to_rfc3339(),
            "2026-06-01T09:00:00+00:00",
        );
        // One override captured with correct fields.
        assert_eq!(item.modified_occurrences.len(), 1);
        let ov = &item.modified_occurrences[0];
        assert_eq!(ov.item_id, "OCC-MOVED");
        assert_eq!(ov.change_key.as_deref(), Some("CK-OM"));
        assert_eq!(ov.start.to_rfc3339(), "2026-06-03T14:00:00+00:00");
        assert_eq!(ov.original_start.to_rfc3339(), "2026-06-03T09:00:00+00:00");
    }

    #[test]
    fn to_event_folds_override_original_start_into_exdate_list() {
        // Modified occurrences displace the RRULE slot at their
        // OriginalStart — the master's EXDATE list must include
        // that slot so the frontend expander doesn't render two
        // events (the wrongly-placed master-expanded one + the
        // override). The deleted-occurrence list survives the
        // merge intact.
        let mut item = ParsedItem {
            item_id: "M".into(),
            subject: "X".into(),
            start: Some("2026-01-01T08:00:00Z".parse().unwrap()),
            end: Some("2026-01-01T08:30:00Z".parse().unwrap()),
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            ..ParsedItem::default()
        };
        item.recurrence = Some(EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 1 },
            range: EwsRecurrenceRange::Numbered { occurrences: 30 },
        });
        item.deleted_occurrence_starts = vec!["2026-01-05T08:00:00Z".parse().unwrap()];
        item.modified_occurrences = vec![ModifiedOccurrence {
            item_id: "OCC".into(),
            change_key: None,
            start: "2026-01-10T15:00:00Z".parse().unwrap(),
            end: "2026-01-10T15:30:00Z".parse().unwrap(),
            original_start: "2026-01-10T08:00:00Z".parse().unwrap(),
            cancelled: false,
            own: None,
        }];

        let ev = to_event(item, "cal").unwrap();
        let rec = ev.recurrence.expect("master has recurrence");
        // Both the deleted slot AND the displaced slot land in
        // exceptions; the deleted-only one keeps its place.
        assert_eq!(rec.exceptions.len(), 2);
        assert_eq!(rec.exceptions[0].to_rfc3339(), "2026-01-05T08:00:00+00:00");
        assert_eq!(rec.exceptions[1].to_rfc3339(), "2026-01-10T08:00:00+00:00");
    }

    #[test]
    fn to_event_anchors_allday_exdates_like_the_master_start() {
        // For an all-day master, `start` is re-anchored to LOCAL midnight; the
        // EXDATEs (deleted + displaced slots) must be anchored the SAME way, or
        // the frontend expander — which anchors on `start` and matches EXDATEs by
        // exact instant — won't suppress the vacated slot on a non-UTC device,
        // rendering it as a duplicate. Zone-generic: asserts the exceptions equal
        // `all_day_anchor` of the raw instants (identity under UTC, shifted
        // under any other zone), matching whatever transform hit `start`.
        let del: DateTime<Utc> = "2026-01-05T00:00:00Z".parse().unwrap();
        let orig: DateTime<Utc> = "2026-01-10T00:00:00Z".parse().unwrap();
        let mut item = ParsedItem {
            item_id: "M".into(),
            subject: "All-day standup".into(),
            start: Some("2026-01-01T00:00:00Z".parse().unwrap()),
            end: Some("2026-01-02T00:00:00Z".parse().unwrap()),
            is_all_day: true,
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            ..ParsedItem::default()
        };
        item.recurrence = Some(EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 1 },
            range: EwsRecurrenceRange::Numbered { occurrences: 30 },
        });
        item.deleted_occurrence_starts = vec![del];
        item.modified_occurrences = vec![ModifiedOccurrence {
            item_id: "OCC".into(),
            change_key: None,
            start: "2026-01-10T00:00:00Z".parse().unwrap(),
            end: "2026-01-11T00:00:00Z".parse().unwrap(),
            original_start: orig,
            cancelled: false,
            own: None,
        }];

        let ev = to_event(item, "cal").unwrap();
        let rec = ev.recurrence.expect("master has recurrence");
        assert_eq!(rec.exceptions.len(), 2);
        assert_eq!(rec.exceptions[0], all_day_anchor(del, None));
        assert_eq!(rec.exceptions[1], all_day_anchor(orig, None));
        // The master start got the same transform, so grid + EXDATEs line up.
        assert_eq!(
            ev.start,
            all_day_anchor("2026-01-01T00:00:00Z".parse().unwrap(), None)
        );
    }

    /// Decision 215: a single change of an all-day series names its slot as
    /// the series' own exception does — the local midnight of its day — so the
    /// views and the reminders read the same day for both. The raw instant is
    /// midnight in the mailbox's zone (here New York), which a device more than
    /// twelve hours away read as the neighbouring day. Zone-generic: asserts
    /// against `all_day_anchor`, as the test above does.
    #[test]
    fn an_all_day_single_change_names_its_slot_as_the_series_does() {
        let orig: DateTime<Utc> = "2026-05-26T04:00:00Z".parse().unwrap();
        let mut item = ParsedItem {
            item_id: "M".into(),
            subject: "Daily all-day".into(),
            start: Some("2026-05-20T04:00:00Z".parse().unwrap()),
            end: Some("2026-05-21T04:00:00Z".parse().unwrap()),
            is_all_day: true,
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            ..ParsedItem::default()
        };
        item.recurrence = Some(EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 1 },
            range: EwsRecurrenceRange::Numbered { occurrences: 30 },
        });
        let ov = ModifiedOccurrence {
            item_id: "OCC".into(),
            change_key: None,
            start: "2026-05-27T04:00:00Z".parse().unwrap(),
            end: "2026-05-28T04:00:00Z".parse().unwrap(),
            original_start: orig,
            cancelled: false,
            own: None,
        };
        item.modified_occurrences = vec![ov.clone()];
        let master = to_event(item.clone(), "cal").unwrap();
        let row = override_event(&master, &item, &ov, "cal").unwrap();
        let (series, slot) = cal_core::split_override_id(&row.id).unwrap().unwrap();
        assert_eq!(series, master.id);
        assert_eq!(slot, all_day_anchor(orig, None));
        assert!(master.recurrence.unwrap().exceptions.contains(&slot));
        // Writing finds the change by the id's slot, and by the raw one an
        // older id carries; never by another day's.
        assert!(names_override(&item, &ov, slot));
        assert!(names_override(&item, &ov, orig));
        assert!(!names_override(
            &item,
            &ov,
            all_day_anchor("2026-05-27T04:00:00Z".parse().unwrap(), None)
        ));
        // A timed series keeps its exact instant.
        item.is_all_day = false;
        assert_eq!(override_slot(&item, &ov), orig);
    }

    /// An all-day item with these start and end zone ids.
    fn all_day_item(start_zone: Option<&str>, end_zone: Option<&str>) -> ParsedItem {
        ParsedItem {
            is_all_day: true,
            start_time_zone: start_zone.map(str::to_string),
            end_time_zone: end_zone.map(str::to_string),
            ..Default::default()
        }
    }

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    /// An id that is tzdata's own name reads as that zone (decision 236). 18
    /// of Toni's items carry `Europe/Berlin`, all timed singles in a snapshot
    /// of 15 September; it counts for one made all-day.
    #[test]
    fn an_all_day_item_in_a_zone_named_by_tzdata_reads_its_day() {
        let item = all_day_item(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let zone = all_day_zone(&item);
        assert_eq!(zone, Some(DayZone::Tz(crate::test_zone("Europe/Berlin"))));
        // Berlin's midnight of 12 October reads as that day on any device.
        for device in [
            crate::test_zone("Europe/Berlin"),
            crate::test_zone("Asia/Tokyo"),
            crate::test_zone("Pacific/Honolulu"),
        ] {
            let anchored = all_day_anchor_in(utc("2026-10-11T22:00:00Z"), zone.as_ref(), &device);
            assert_eq!(
                anchored,
                local_midnight_in("2026-10-12".parse().unwrap(), &device).unwrap(),
                "{device}"
            );
        }
    }

    /// A zone Exchange defines in full reads by its definition (decisions 232
    /// and 239): a custom +14 zone's midnight, which a sample in UTC reads as
    /// the day before.
    #[test]
    fn an_all_day_item_in_a_custom_zone_reads_its_day_by_the_definition() {
        use crate::zone_definition::{PeriodDef, TransitionDef, ZoneDefinition};
        let mut item = all_day_item(Some("Customized Time Zone"), None);
        item.start_zone_definition = Some(ZoneDefinition {
            periods: vec![PeriodDef {
                id: "line".into(),
                bias: "-PT14H".into(),
            }],
            groups: vec![],
            transitions: vec![TransitionDef::Plain {
                to_kind: "Period".into(),
                to: "line".into(),
            }],
        });
        let zone = all_day_zone(&item);
        assert!(matches!(zone, Some(DayZone::Rules(_))));
        // The end has no zone of its own and reads in the start's.
        assert_eq!(all_day_end_zone(&item), zone);
        let device = crate::test_zone("Europe/Berlin");
        let day = |d: &str| local_midnight_in(d.parse().unwrap(), &device).unwrap();
        // Midnight of 12 October at +14 is 10:00Z on the 11th.
        assert_eq!(
            all_day_anchor_in(utc("2026-10-11T10:00:00Z"), zone.as_ref(), &device),
            day("2026-10-12")
        );
        // Without the definition the sample in UTC names the 11th.
        assert_eq!(
            all_day_anchor_in(utc("2026-10-11T10:00:00Z"), None, &device),
            day("2026-10-11")
        );
        // W. Europe's rules as a custom definition read Berlin's midnights.
        item.start_zone_definition = Some(crate::zone_definition::tests::w_europe());
        let zone = all_day_zone(&item);
        assert_eq!(
            all_day_anchor_in(utc("2026-10-24T22:00:00Z"), zone.as_ref(), &device),
            day("2026-10-25")
        );
        // An id-only custom zone has no clock.
        item.start_zone_definition = None;
        assert_eq!(all_day_zone(&item), None);
    }

    /// Each boundary reads in its own zone (decision 233): an end Exchange
    /// rounded in a zone far from the start's names its own day.
    #[test]
    fn an_all_day_end_reads_in_the_end_zone() {
        let item = all_day_item(Some("Tokyo Standard Time"), Some("Hawaiian Standard Time"));
        assert_eq!(
            all_day_zone(&item),
            Some(DayZone::Tz(crate::test_zone("Asia/Tokyo")))
        );
        assert_eq!(
            all_day_end_zone(&item),
            Some(DayZone::Tz(crate::test_zone("Pacific/Honolulu")))
        );
        let device = crate::test_zone("Europe/Berlin");
        // Honolulu's midnight of 20 October: read in Tokyo it is the 21st.
        let end = utc("2026-10-20T10:00:00Z");
        assert_eq!(
            all_day_anchor_in(end, all_day_end_zone(&item).as_ref(), &device),
            local_midnight_in("2026-10-20".parse().unwrap(), &device).unwrap()
        );
        assert_eq!(
            all_day_anchor_in(end, all_day_zone(&item).as_ref(), &device),
            local_midnight_in("2026-10-21".parse().unwrap(), &device).unwrap()
        );
        // An item made without a zone reads both boundaries in UTC.
        let made_without = all_day_item(
            Some("Greenwich Standard Time"),
            Some("tzone://Microsoft/Utc"),
        );
        assert_eq!(
            all_day_end_zone(&made_without),
            Some(DayZone::Tz(cal_core::Zone::UTC))
        );
    }

    /// Decision 233 through the read paths: a single's row and an exception's
    /// row, inherited or its own, read the end in the end zone. Honolulu's
    /// midnight of 20 October read in Tokyo, the start's zone, would be the
    /// 21st.
    #[test]
    fn the_read_rows_take_the_end_from_the_end_zone() {
        let local = |d: &str| local_midnight_in(d.parse().unwrap(), &Local).unwrap();
        let tokyo_19 = utc("2026-10-18T15:00:00Z");
        let honolulu_20 = utc("2026-10-20T10:00:00Z");
        let single = ParsedItem {
            item_id: "S".into(),
            subject: "Two zones".into(),
            start: Some(tokyo_19),
            end: Some(honolulu_20),
            item_type: Some("Single".into()),
            ..all_day_item(Some("Tokyo Standard Time"), Some("Hawaiian Standard Time"))
        };
        let row = to_event(single.clone(), "cal").unwrap();
        assert_eq!(
            (row.start, row.end),
            (local("2026-10-19"), local("2026-10-20"))
        );

        let mut master = ParsedItem {
            item_id: "M".into(),
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            ..single.clone()
        };
        master.recurrence = Some(EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 1 },
            range: EwsRecurrenceRange::NoEnd,
        });
        let master_ev = to_event(master.clone(), "cal").unwrap();
        let inherited = ModifiedOccurrence {
            item_id: "OCC".into(),
            change_key: None,
            start: tokyo_19,
            end: honolulu_20,
            original_start: tokyo_19,
            cancelled: false,
            own: None,
        };
        let own = ModifiedOccurrence {
            own: Some(Box::new(ParsedItem {
                item_id: "OCC".into(),
                item_type: Some("Exception".into()),
                ..single
            })),
            ..inherited.clone()
        };
        for ov in [inherited, own] {
            let row = override_event(&master_ev, &master, &ov, "cal").unwrap();
            assert_eq!(
                (row.start, row.end),
                (local("2026-10-19"), local("2026-10-20")),
                "own copy: {}",
                ov.own.is_some()
            );
        }
    }

    /// An occurrence's row, inherited from the series or its own, carries its
    /// series' zones, each edge its own (DESIGN-event-time-zone.md, T9, P3;
    /// step 4e): Exchange keeps none of an occurrence's own (E11), so the ids
    /// its own item names, read without its type, are not taken either. An
    /// all-day one has none (T2).
    #[test]
    fn an_occurrence_row_carries_its_series_zones() {
        let mut master = ParsedItem {
            item_id: "M".into(),
            subject: "Weekly".into(),
            start: Some(utc("2026-01-05T08:00:00Z")),
            end: Some(utc("2026-01-05T09:00:00Z")),
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            start_time_zone: Some("W. Europe Standard Time".into()),
            end_time_zone: Some("Eastern Standard Time".into()),
            ..ParsedItem::default()
        };
        master.recurrence = Some(EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 1 },
            range: EwsRecurrenceRange::NoEnd,
        });
        let master_ev = to_event(master.clone(), "cal").unwrap();
        let series = (Some("Europe/Berlin"), Some("America/New_York"));
        assert_eq!(
            (master_ev.tzid.as_deref(), master_ev.end_tzid.as_deref()),
            series,
            "the series has its zones"
        );
        let inherited = ModifiedOccurrence {
            item_id: "OCC".into(),
            change_key: None,
            start: utc("2026-01-07T10:00:00Z"),
            end: utc("2026-01-07T11:00:00Z"),
            original_start: utc("2026-01-07T08:00:00Z"),
            cancelled: false,
            own: None,
        };
        let own = ModifiedOccurrence {
            own: Some(Box::new(ParsedItem {
                item_id: "OCC".into(),
                subject: "Weekly".into(),
                start: Some(utc("2026-01-07T10:00:00Z")),
                end: Some(utc("2026-01-07T11:00:00Z")),
                item_type: Some("Exception".into()),
                start_time_zone: Some("W. Europe Standard Time".into()),
                ..ParsedItem::default()
            })),
            ..inherited.clone()
        };
        // Its own item read without its type reads as a single, with zones of
        // its own; the row still carries the series'.
        let untyped = ModifiedOccurrence {
            own: own.own.clone().map(|item| {
                Box::new(ParsedItem {
                    item_type: None,
                    start_time_zone: Some("Tokyo Standard Time".into()),
                    end_time_zone: Some("Hawaiian Standard Time".into()),
                    ..*item
                })
            }),
            ..inherited.clone()
        };
        for (what, ov) in [("inherited", inherited), ("own", own), ("untyped", untyped)] {
            let row = override_event(&master_ev, &master, &ov, "cal").unwrap();
            assert_eq!(
                (row.tzid.as_deref(), row.end_tzid.as_deref()),
                series,
                "{what}"
            );
        }

        // An occurrence changed to all day has none.
        let local = |d: &str| local_midnight_in(d.parse().unwrap(), &Local).unwrap();
        let all_day = ModifiedOccurrence {
            start: local("2026-01-07"),
            end: local("2026-01-08"),
            own: Some(Box::new(ParsedItem {
                item_id: "OCC".into(),
                subject: "Weekly".into(),
                start: Some(local("2026-01-07")),
                end: Some(local("2026-01-08")),
                item_type: Some("Exception".into()),
                ..all_day_item(
                    Some("W. Europe Standard Time"),
                    Some("Eastern Standard Time"),
                )
            })),
            ..own_template()
        };
        let row = override_event(&master_ev, &master, &all_day, "cal").unwrap();
        assert!(row.all_day);
        assert_eq!((row.tzid, row.end_tzid), (None, None), "all day");

        // An all-day series has none to give, inherited or to a changed
        // occurrence that has a time of day.
        let all_day_master = ParsedItem {
            item_id: "M".into(),
            subject: "Weekly".into(),
            start: Some(local("2026-01-05")),
            end: Some(local("2026-01-06")),
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            recurrence: master.recurrence.clone(),
            ..all_day_item(
                Some("W. Europe Standard Time"),
                Some("W. Europe Standard Time"),
            )
        };
        let all_day_master_ev = to_event(all_day_master.clone(), "cal").unwrap();
        assert!(all_day_master_ev.all_day);
        for (what, ov) in [("inherited", own_template()), ("timed own", own_timed())] {
            let row = override_event(&all_day_master_ev, &all_day_master, &ov, "cal").unwrap();
            assert_eq!(
                (row.tzid.as_deref(), row.end_tzid.as_deref()),
                (None, None),
                "all-day series, {what}"
            );
        }

        fn own_template() -> ModifiedOccurrence {
            ModifiedOccurrence {
                item_id: "OCC".into(),
                change_key: None,
                start: utc("2026-01-07T10:00:00Z"),
                end: utc("2026-01-07T11:00:00Z"),
                original_start: utc("2026-01-07T08:00:00Z"),
                cancelled: false,
                own: None,
            }
        }

        fn own_timed() -> ModifiedOccurrence {
            ModifiedOccurrence {
                own: Some(Box::new(ParsedItem {
                    item_id: "OCC".into(),
                    subject: "Weekly".into(),
                    start: Some(utc("2026-01-07T10:00:00Z")),
                    end: Some(utc("2026-01-07T11:00:00Z")),
                    item_type: Some("Exception".into()),
                    ..ParsedItem::default()
                })),
                ..own_template()
            }
        }
    }

    /// Decision 217: an all-day item's instants are midnights in its own zone,
    /// and read in it the day is exact. An Auckland series begun in winter has
    /// its January slots at 11:00 UTC the day before; the 12-hour sample read
    /// them as that day before. Its start, its exceptions and the slot in its
    /// single changes' ids now name the day itself.
    #[test]
    fn an_all_day_series_is_read_in_its_own_zone() {
        let auckland = crate::test_zone("Pacific/Auckland");
        let slot: DateTime<Utc> = "2027-01-14T11:00:00Z".parse().unwrap();
        let day = chrono::NaiveDate::from_ymd_opt(2027, 1, 15).unwrap();
        let local_midnight = Local
            .from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .unwrap()
            .with_timezone(&Utc);
        let mut item = ParsedItem {
            item_id: "M".into(),
            subject: "Daily all-day".into(),
            start: Some("2026-05-31T12:00:00Z".parse().unwrap()),
            end: Some("2026-06-01T12:00:00Z".parse().unwrap()),
            is_all_day: true,
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            start_time_zone: Some("New Zealand Standard Time".into()),
            end_time_zone: Some("New Zealand Standard Time".into()),
            ..ParsedItem::default()
        };
        item.recurrence = Some(EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 1 },
            range: EwsRecurrenceRange::NoEnd,
        });
        let ov = ModifiedOccurrence {
            item_id: "OCC".into(),
            change_key: None,
            start: slot,
            end: "2027-01-15T11:00:00Z".parse().unwrap(),
            original_start: slot,
            cancelled: false,
            own: None,
        };
        item.modified_occurrences = vec![ov.clone()];
        assert_eq!(all_day_zone(&item), Some(DayZone::Tz(auckland)));
        assert_eq!(
            all_day_anchor(slot, Some(&DayZone::Tz(auckland))),
            local_midnight
        );
        let master = to_event(item.clone(), "cal").unwrap();
        assert_eq!(
            master.recurrence.as_ref().unwrap().exceptions,
            vec![local_midnight]
        );
        assert_eq!(override_slot(&item, &ov), local_midnight);
        let row = override_event(&master, &item, &ov, "cal").unwrap();
        assert_eq!(row.start, local_midnight);
        // A series made without a zone reads its UTC midnights in UTC.
        item.start_time_zone = Some("Greenwich Standard Time".into());
        item.end_time_zone = Some("tzone://Microsoft/Utc".into());
        assert_eq!(all_day_zone(&item), Some(DayZone::Tz(cal_core::Zone::UTC)));
        // No zone Aperio can read: the day is sampled, as before.
        item.start_time_zone = None;
        item.end_time_zone = None;
        assert_eq!(all_day_zone(&item), None);
        assert_eq!(override_slot(&item, &ov), all_day_anchor(slot, None));
    }

    /// Live round 3, T2: an Outlook all-day single in Berlin, re-dated by
    /// Aperio's writer (UTC midnights, no zone), came back as 18 Oct 22:00 UTC
    /// to 20 Oct 22:00 UTC with both zones `tzone://Microsoft/Utc` — Berlin's
    /// midnights labelled UTC. Outlook shows Monday 19 and Tuesday 20. Read
    /// 13:45 into the day in the zone Exchange names, so are they; read as the
    /// UTC date, Sunday and Monday.
    #[test]
    fn a_relabelled_all_day_item_keeps_its_days() {
        let midnight = |d: u32| {
            Local
                .from_local_datetime(
                    &chrono::NaiveDate::from_ymd_opt(2026, 10, d)
                        .unwrap()
                        .and_hms_opt(0, 0, 0)
                        .unwrap(),
                )
                .earliest()
                .unwrap()
                .with_timezone(&Utc)
        };
        let item = ParsedItem {
            item_id: "T2".into(),
            subject: "Outlook all-day".into(),
            start: Some("2026-10-18T22:00:00Z".parse().unwrap()),
            end: Some("2026-10-20T22:00:00Z".parse().unwrap()),
            is_all_day: true,
            start_time_zone: Some("tzone://Microsoft/Utc".into()),
            end_time_zone: Some("tzone://Microsoft/Utc".into()),
            ..ParsedItem::default()
        };
        let ev = to_event(item.clone(), "cal").unwrap();
        assert_eq!((ev.start, ev.end), (midnight(19), midnight(21)));
        // The same from an Auckland mailbox in its summer (+13): dragged to
        // Saturday 16 January, Exchange keeps Auckland's midnights, 11:00 UTC
        // the day before, and labels them UTC. Twelve hours in read Friday.
        let auckland_day = |d: u32| {
            Local
                .from_local_datetime(
                    &chrono::NaiveDate::from_ymd_opt(2027, 1, d)
                        .unwrap()
                        .and_hms_opt(0, 0, 0)
                        .unwrap(),
                )
                .earliest()
                .unwrap()
                .with_timezone(&Utc)
        };
        let auckland = ParsedItem {
            start: Some("2027-01-15T11:00:00Z".parse().unwrap()),
            end: Some("2027-01-17T11:00:00Z".parse().unwrap()),
            ..item
        };
        let ev = to_event(auckland, "cal").unwrap();
        assert_eq!((ev.start, ev.end), (auckland_day(16), auckland_day(18)));
    }

    #[test]
    fn nominal_occurrence_index_maps_dates_to_ews_instance_index() {
        let dt = |s: &str| s.parse::<DateTime<Utc>>().unwrap();

        // Weekly Monday, no end, anchored 2026-07-06 → 07-06(1), 07-13(2),
        // 07-20(3), 07-27(4).
        let weekly = EwsRecurrence {
            pattern: EwsRecurrencePattern::Weekly {
                interval: 1,
                days_of_week: vec![EwsDay::Monday],
                first_day_of_week: EwsDay::Monday,
            },
            range: EwsRecurrenceRange::NoEnd,
        };
        let start = dt("2026-07-06T09:00:00Z");
        assert_eq!(
            nominal_occurrence_index(&weekly, start, dt("2026-07-06T09:00:00Z")),
            Some(1)
        );
        assert_eq!(
            nominal_occurrence_index(&weekly, start, dt("2026-07-20T09:00:00Z")),
            Some(3)
        );

        // Toni's actual series: biweekly Thursday, anchored 2026-07-23 →
        // 07-23(1), 08-06(2), 08-20(3), 09-03(4). The InstanceIndex is the
        // NOMINAL position — even if 08-06 were already deleted, 08-20 stays 3.
        let biweekly = EwsRecurrence {
            pattern: EwsRecurrencePattern::Weekly {
                interval: 2,
                days_of_week: vec![EwsDay::Thursday],
                first_day_of_week: EwsDay::Monday,
            },
            range: EwsRecurrenceRange::NoEnd,
        };
        let ts = dt("2026-07-23T12:00:00Z");
        assert_eq!(
            nominal_occurrence_index(&biweekly, ts, dt("2026-08-06T12:00:00Z")),
            Some(2)
        );
        assert_eq!(
            nominal_occurrence_index(&biweekly, ts, dt("2026-09-03T12:00:00Z")),
            Some(4)
        );

        // Daily, interval 1, anchored 2026-07-01 → the Nth day is index N.
        let daily = EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 1 },
            range: EwsRecurrenceRange::NoEnd,
        };
        let ds = dt("2026-07-01T08:00:00Z");
        assert_eq!(
            nominal_occurrence_index(&daily, ds, dt("2026-07-10T08:00:00Z")),
            Some(10)
        );
    }

    #[test]
    fn to_event_translates_master_with_recurrence_into_rrule() {
        // End-to-end: ParsedItem with recurrence + EXDATEs
        // round-trips through `to_event` into a cal-core Event
        // whose `recurrence` field carries the RRULE the frontend
        // expander expects.
        let mut item = ParsedItem {
            item_id: "MASTER-2".into(),
            change_key: Some("CK-B".into()),
            subject: "Daily standup".into(),
            start: Some("2026-01-01T08:00:00Z".parse().unwrap()),
            end: Some("2026-01-01T08:15:00Z".parse().unwrap()),
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            ..ParsedItem::default()
        };
        item.recurrence = Some(EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 1 },
            range: EwsRecurrenceRange::Numbered { occurrences: 20 },
        });
        item.deleted_occurrence_starts = vec!["2026-01-05T08:00:00Z".parse().unwrap()];

        let ev = to_event(item, "cal-id").unwrap();
        let rec = ev.recurrence.expect("event carries recurrence");
        assert_rrule_equivalent(&rec.rrule, "FREQ=DAILY;COUNT=20");
        assert_eq!(rec.exceptions.len(), 1);
    }

    #[test]
    fn sync_folder_items_envelope_omits_sync_state_on_initial_sync() {
        let body = crate::soap::sync_folder_items("FOLDER-ID", None, None, 100);
        // Initial sync has no prior cookie — the SyncState
        // element MUST be absent (sending an empty one makes EWS
        // think the cookie is invalid).
        assert!(!body.contains("<m:SyncState>"));
        // FolderId without ChangeKey.
        assert!(body.contains(r#"<t:FolderId Id="FOLDER-ID"/>"#));
    }

    #[test]
    fn parse_get_items_response_extracts_recurrence_and_overrides() {
        // Shape of a real `GetItemResponse` body that the recurrence
        // enrichment fan-out parses: two CalendarItem rows side by
        // side, each a RecurringMaster with its own recurrence shape
        // — one weekly with a deleted occurrence, one daily-numbered
        // with a modified occurrence. The parser must surface both
        // rows independently with their full recurrence + overrides.
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="MASTER-W" ChangeKey="CK-W"/>
              <t:Subject>Weekly</t:Subject>
              <t:Start>2026-05-04T09:00:00Z</t:Start>
              <t:End>2026-05-04T09:30:00Z</t:End>
              <t:IsRecurring>true</t:IsRecurring>
              <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
              <t:Recurrence>
                <t:WeeklyRecurrence>
                  <t:Interval>1</t:Interval>
                  <t:DaysOfWeek>Monday</t:DaysOfWeek>
                </t:WeeklyRecurrence>
                <t:NoEndRecurrence>
                  <t:StartDate>2026-05-04</t:StartDate>
                </t:NoEndRecurrence>
              </t:Recurrence>
              <t:DeletedOccurrences>
                <t:DeletedOccurrence>
                  <t:Start>2026-05-18T09:00:00Z</t:Start>
                </t:DeletedOccurrence>
              </t:DeletedOccurrences>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="MASTER-D" ChangeKey="CK-D"/>
              <t:Subject>Daily</t:Subject>
              <t:Start>2026-06-01T09:00:00Z</t:Start>
              <t:End>2026-06-01T09:30:00Z</t:End>
              <t:IsRecurring>true</t:IsRecurring>
              <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
              <t:Recurrence>
                <t:DailyRecurrence><t:Interval>1</t:Interval></t:DailyRecurrence>
                <t:NumberedRecurrence>
                  <t:StartDate>2026-06-01</t:StartDate>
                  <t:NumberOfOccurrences>10</t:NumberOfOccurrences>
                </t:NumberedRecurrence>
              </t:Recurrence>
              <t:ModifiedOccurrences>
                <t:Occurrence>
                  <t:ItemId Id="OCC-MOVED" ChangeKey="CK-OM"/>
                  <t:Start>2026-06-03T14:00:00Z</t:Start>
                  <t:End>2026-06-03T14:30:00Z</t:End>
                  <t:OriginalStart>2026-06-03T09:00:00Z</t:OriginalStart>
                </t:Occurrence>
              </t:ModifiedOccurrences>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        let parsed = parse_get_calendar_items_response(xml).unwrap();
        assert_eq!(parsed.len(), 2);

        // First master: weekly + one EXDATE.
        let weekly = parsed.iter().find(|i| i.item_id == "MASTER-W").unwrap();
        assert_eq!(weekly.change_key.as_deref(), Some("CK-W"));
        let rec = weekly.recurrence.as_ref().expect("weekly recurrence");
        assert_eq!(
            rec.pattern,
            EwsRecurrencePattern::Weekly {
                interval: 1,
                days_of_week: vec![EwsDay::Monday],
                first_day_of_week: EwsDay::Monday,
            },
        );
        assert_eq!(weekly.deleted_occurrence_starts.len(), 1);
        assert_eq!(
            weekly.deleted_occurrence_starts[0].to_rfc3339(),
            "2026-05-18T09:00:00+00:00",
        );

        // Second master: daily-numbered + one moved override. The
        // override's nested ItemId must NOT have overwritten the
        // master's id (same regression guard as the SyncFolderItems
        // parser).
        let daily = parsed.iter().find(|i| i.item_id == "MASTER-D").unwrap();
        assert_eq!(daily.change_key.as_deref(), Some("CK-D"));
        assert!(matches!(
            daily.recurrence.as_ref().unwrap().range,
            EwsRecurrenceRange::Numbered { occurrences: 10 },
        ));
        assert_eq!(daily.modified_occurrences.len(), 1);
        let ov = &daily.modified_occurrences[0];
        assert_eq!(ov.item_id, "OCC-MOVED");
        assert_eq!(ov.start.to_rfc3339(), "2026-06-03T14:00:00+00:00");
        assert_eq!(ov.original_start.to_rfc3339(), "2026-06-03T09:00:00+00:00");
    }

    #[test]
    fn parse_get_items_response_reads_cancelled_exception() {
        // The occurrence-exception fan-out GetItems the exception item behind a
        // ModifiedOccurrence. When the organizer cancelled just that instance,
        // the exception carries IsCancelled=true (and/or the asfCanceled bit).
        // The GetItem parser must surface those so `resolve_cancelled` flags it.
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="OCC-CANCELLED" ChangeKey="CK-X"/>
              <t:Subject>Austausch Frank - Toni</t:Subject>
              <t:Start>2026-08-06T12:00:00Z</t:Start>
              <t:End>2026-08-06T12:30:00Z</t:End>
              <t:IsCancelled>true</t:IsCancelled>
              <t:AppointmentState>7</t:AppointmentState>
              <t:CalendarItemType>Exception</t:CalendarItemType>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        let parsed = parse_get_calendar_items_response(xml).unwrap();
        assert_eq!(parsed.len(), 1);
        let exc = &parsed[0];
        assert_eq!(exc.item_id, "OCC-CANCELLED");
        assert!(exc.cancelled);
        assert_eq!(exc.appointment_state, Some(7));
        assert!(resolve_cancelled(exc));
    }

    #[test]
    fn parse_get_items_response_tolerates_per_item_error() {
        // The occurrence-exception fan-out POSTs via post_soap_raw (no fault
        // check), so a batch can come back with a per-item ResponseClass="Error"
        // (a deleted/inaccessible exception) alongside the successes. The parser
        // must return the successful row and simply omit the errored id — never
        // Err — so one bad exception can't poison cancelled-state for the rest.
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Error">
          <m:MessageText>The specified object was not found in the store.</m:MessageText>
          <m:ResponseCode>ErrorItemNotFound</m:ResponseCode>
          <m:DescriptiveLinkKey>0</m:DescriptiveLinkKey>
          <m:Items/>
        </m:GetItemResponseMessage>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="OCC-OK" ChangeKey="CK-OK"/>
              <t:Subject>Austausch Frank - Toni</t:Subject>
              <t:Start>2026-08-20T12:00:00Z</t:Start>
              <t:End>2026-08-20T12:30:00Z</t:End>
              <t:IsCancelled>true</t:IsCancelled>
              <t:CalendarItemType>Exception</t:CalendarItemType>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        let parsed = parse_get_calendar_items_response(xml).unwrap();
        assert_eq!(parsed.len(), 1, "only the successful row survives");
        assert_eq!(parsed[0].item_id, "OCC-OK");
        assert!(parsed[0].cancelled);
    }

    #[test]
    fn parse_get_items_response_reads_organizer_and_attendees() {
        let xml = r#"<?xml version="1.0"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <soap:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="MTG-1" ChangeKey="CK"/>
              <t:Subject>Planning</t:Subject>
              <t:Organizer>
                <t:Mailbox>
                  <t:Name>The Boss</t:Name>
                  <t:EmailAddress>boss@example.com</t:EmailAddress>
                </t:Mailbox>
              </t:Organizer>
              <t:MyResponseType>Tentative</t:MyResponseType>
              <t:RequiredAttendees>
                <t:Attendee>
                  <t:Mailbox>
                    <t:Name>The Boss</t:Name>
                    <t:EmailAddress>boss@example.com</t:EmailAddress>
                  </t:Mailbox>
                  <t:ResponseType>Organizer</t:ResponseType>
                </t:Attendee>
                <t:Attendee>
                  <t:Mailbox>
                    <t:Name>Me</t:Name>
                    <t:EmailAddress>me@example.com</t:EmailAddress>
                  </t:Mailbox>
                  <t:ResponseType>Tentative</t:ResponseType>
                </t:Attendee>
              </t:RequiredAttendees>
              <t:OptionalAttendees>
                <t:Attendee>
                  <t:Mailbox>
                    <t:EmailAddress>maybe@example.com</t:EmailAddress>
                  </t:Mailbox>
                  <t:ResponseType>Decline</t:ResponseType>
                </t:Attendee>
              </t:OptionalAttendees>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        let parsed = parse_get_calendar_items_response(xml).unwrap();
        assert_eq!(parsed.len(), 1);
        let item = &parsed[0];
        assert_eq!(item.organizer.as_deref(), Some("boss@example.com"));
        // Required + optional attendees collected in document order.
        assert_eq!(item.attendees.len(), 3);
        assert_eq!(item.attendees[0].email, "boss@example.com");
        assert_eq!(item.attendees[0].name.as_deref(), Some("The Boss"));
        assert_eq!(
            item.attendees[0].response_type.as_deref(),
            Some("Organizer")
        );
        assert_eq!(item.attendees[1].email, "me@example.com");
        assert_eq!(
            item.attendees[1].response_type.as_deref(),
            Some("Tentative")
        );
        assert_eq!(item.attendees[2].email, "maybe@example.com");
        assert_eq!(item.attendees[2].response_type.as_deref(), Some("Decline"));

        assert_eq!(item.my_response_type.as_deref(), Some("Tentative"));

        // The cal-core mapping normalises the response types and leaves the
        // organizer out of the invitees (decision 67a). The mailbox answered
        // Tentative, so someone else organizes this meeting (decision 70a).
        let mut full = item.clone();
        full.start = Some("2026-05-25T10:00:00Z".parse().unwrap());
        full.end = Some("2026-05-25T11:00:00Z".parse().unwrap());
        let ev = to_event(full, "cal-1").unwrap();
        assert_eq!(ev.organizer.as_deref(), Some("boss@example.com"));
        assert_eq!(ev.attendees, ["Me <me@example.com>", "maybe@example.com"]);
        assert_eq!(ev.attendee_responses[0].status, AttendeeStatus::Tentative);
        assert_eq!(ev.attendee_responses[1].status, AttendeeStatus::Declined);
        assert_eq!(ev.attendee_responses.len(), 2);
        assert!(ev.organized_elsewhere);
    }

    /// The iCalendar UID comes with the detail read (I4): an import finds by it
    /// what the calendar already holds. A changed occurrence's own item is read
    /// without it and takes its series'.
    #[test]
    fn the_detail_read_carries_the_uid_and_an_occurrence_takes_its_series() {
        let xml = r#"<?xml version="1.0"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
  <soap:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="M" ChangeKey="CK"/>
              <t:Subject>Weekly</t:Subject>
              <t:UID> imported-1@example.test </t:UID>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        let parsed = parse_get_calendar_items_response(xml).unwrap();
        assert_eq!(
            parsed[0].uid.as_deref().map(str::trim),
            Some("imported-1@example.test")
        );

        let mut item = ParsedItem {
            item_id: "M".into(),
            subject: "Weekly".into(),
            start: Some("2026-05-20T08:00:00Z".parse().unwrap()),
            end: Some("2026-05-20T09:00:00Z".parse().unwrap()),
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            uid: parsed[0].uid.clone(),
            ..ParsedItem::default()
        };
        item.recurrence = Some(EwsRecurrence {
            pattern: EwsRecurrencePattern::Daily { interval: 7 },
            range: EwsRecurrenceRange::Numbered { occurrences: 5 },
        });
        let own = ParsedItem {
            item_id: "OCC".into(),
            subject: "Weekly, moved".into(),
            start: Some("2026-05-27T10:00:00Z".parse().unwrap()),
            end: Some("2026-05-27T11:00:00Z".parse().unwrap()),
            item_type: Some("Exception".into()),
            ..ParsedItem::default()
        };
        let ov = ModifiedOccurrence {
            item_id: "OCC".into(),
            change_key: None,
            start: "2026-05-27T10:00:00Z".parse().unwrap(),
            end: "2026-05-27T11:00:00Z".parse().unwrap(),
            original_start: "2026-05-27T08:00:00Z".parse().unwrap(),
            cancelled: false,
            own: Some(Box::new(own)),
        };
        item.modified_occurrences = vec![ov.clone()];
        let master = to_event(item.clone(), "cal").unwrap();
        assert_eq!(master.ical_uid.as_deref(), Some("imported-1@example.test"));
        let row = override_event(&master, &item, &ov, "cal").unwrap();
        assert_eq!(row.title, "Weekly, moved", "the occurrence's own item");
        assert_eq!(row.ical_uid.as_deref(), Some("imported-1@example.test"));

        // A row read without the detail has none, rather than an empty one.
        item.uid = Some("  ".into());
        assert_eq!(to_event(item, "cal").unwrap().ical_uid, None);
    }

    /// An appointment made in Outlook: Exchange lists its organizer, the
    /// mailbox itself, as the only attendee (live round 4, D6-D8). It has no
    /// invitees, so an update writes no attendee list and a detach creates a
    /// plain appointment, not a meeting.
    #[test]
    fn an_outlook_appointment_has_no_invitees() {
        let mut item = ParsedItem {
            subject: "Aperio R4 Exchange geaendert".into(),
            start: Some("2026-10-06T07:00:00Z".parse().unwrap()),
            end: Some("2026-10-06T07:30:00Z".parse().unwrap()),
            organizer: Some("toni@example.com".into()),
            my_response_type: Some("Organizer".into()),
            ..ParsedItem::default()
        };
        item.item_id = "APPT-1".into();
        item.attendees = vec![EwsAttendee {
            email: "toni@example.com".into(),
            name: Some("Toni".into()),
            response_type: Some("Organizer".into()),
        }];
        let ev = to_event(item, "cal-1").unwrap();
        assert!(ev.attendees.is_empty(), "{:?}", ev.attendees);
        assert!(ev.attendee_responses.is_empty());
        assert!(!ev.organized_elsewhere, "the mailbox organizes it");

        let (set, _) = event_to_update_field_xml(&ev).unwrap();
        assert!(!set.contains("calendar:RequiredAttendees"), "{set}");
        let new = NewEvent {
            title: ev.title.clone(),
            description: None,
            location: None,
            start: ev.start,
            end: ev.end,
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: ev.attendees.clone(),
            send_invitations: false,
            organizer: None,
            organized_elsewhere: false,
            uid_to_keep: None,
            keeps_invitation: false,
            invites_by_file: false,
        };
        let xml = new_event_to_calendar_item_xml(&new).unwrap();
        assert!(!xml.contains("<t:RequiredAttendees>"), "{xml}");
    }

    /// An edit that left the invitees alone writes no attendee list, so the
    /// server keeps its own, the organizer's row included (decision 71a).
    #[test]
    fn an_unchanged_attendee_list_is_not_written() {
        let mut item = ParsedItem {
            start: Some("2026-10-06T07:00:00Z".parse().unwrap()),
            end: Some("2026-10-06T07:30:00Z".parse().unwrap()),
            ..ParsedItem::default()
        };
        item.item_id = "MTG-3".into();
        item.attendees = vec![EwsAttendee {
            email: "bob@example.com".into(),
            name: None,
            response_type: Some("Accept".into()),
        }];
        let mut ev = to_event(item, "cal-1").unwrap();
        let (set, _) = event_to_update_field_xml(&ev).unwrap();
        assert!(set.contains("calendar:RequiredAttendees"), "{set}");
        ev.keep_attendees = true;
        let (set, _) = event_to_update_field_xml(&ev).unwrap();
        assert!(!set.contains("calendar:RequiredAttendees"), "{set}");
    }

    /// Removing every invitee clears both collections the read merges, but
    /// only when the host says so (decision 74a): an empty list alone
    /// deletes nothing.
    #[test]
    fn removing_the_last_invitee_deletes_the_list() {
        let mut item = ParsedItem {
            start: Some("2026-10-06T07:00:00Z".parse().unwrap()),
            end: Some("2026-10-06T07:30:00Z".parse().unwrap()),
            ..ParsedItem::default()
        };
        item.item_id = "MTG-5".into();
        let mut ev = to_event(item, "cal-1").unwrap();
        assert!(ev.attendees.is_empty());
        let (set, del) = event_to_update_field_xml(&ev).unwrap();
        assert!(!set.contains("Attendees"), "{set}");
        assert!(!del.contains("Attendees"), "{del}");

        ev.clear_attendees = true;
        let (set, del) = event_to_update_field_xml(&ev).unwrap();
        assert!(!set.contains("Attendees"), "{set}");
        assert!(del.contains("calendar:RequiredAttendees"), "{del}");
        assert!(del.contains("calendar:OptionalAttendees"), "{del}");
    }

    /// The organizer's row is found by its flag, whatever address Exchange
    /// names the organizer by: an Exchange-internal (EX) address does not
    /// match the row's SMTP address.
    #[test]
    fn the_organizer_row_is_found_by_its_flag() {
        let mut item = ParsedItem {
            start: Some("2026-10-06T07:00:00Z".parse().unwrap()),
            end: Some("2026-10-06T07:30:00Z".parse().unwrap()),
            organizer: Some(
                "/o=ExchangeLabs/ou=Exchange Administrative Group/cn=Recipients/cn=boss".into(),
            ),
            ..ParsedItem::default()
        };
        item.item_id = "MTG-2".into();
        item.attendees = vec![
            EwsAttendee {
                email: "boss@example.com".into(),
                name: Some("The Boss".into()),
                response_type: Some("Organizer".into()),
            },
            EwsAttendee {
                email: "bob@example.com".into(),
                name: None,
                response_type: Some("Accept".into()),
            },
        ];
        let ev = to_event(item, "cal-1").unwrap();
        assert_eq!(ev.attendees, ["bob@example.com"]);
        assert!(ev.organized_elsewhere, "no MyResponseType: not confirmed");
    }

    /// MyResponseType is the mailbox's own answer and counts even when the
    /// item names no organizer address. "Unknown" answers nothing.
    #[test]
    fn my_response_type_decides_without_an_organizer_address() {
        let item_answering = |answer: &str| {
            let mut item = ParsedItem {
                start: Some("2026-10-06T07:00:00Z".parse().unwrap()),
                end: Some("2026-10-06T07:30:00Z".parse().unwrap()),
                my_response_type: Some(answer.into()),
                ..ParsedItem::default()
            };
            item.item_id = "MTG-4".into();
            item.attendees = vec![EwsAttendee {
                email: "bob@example.com".into(),
                name: None,
                response_type: Some("Accept".into()),
            }];
            to_event(item, "cal-1").unwrap()
        };
        assert!(item_answering("Accept").organized_elsewhere);
        assert!(!item_answering("Organizer").organized_elsewhere);
        assert!(
            !item_answering("Unknown").organized_elsewhere,
            "no answer and no organizer: the mailbox's own"
        );
    }

    #[test]
    fn parse_get_items_response_keeps_other_rows_when_one_master_has_malformed_recurrence() {
        // Regression for the production bug where ONE master with
        // a broken recurrence poisoned the whole GetItem fan-out
        // and caused zero events from the EWS calendar to render
        // — including singles in the same drain (which depend on
        // a successful sync state commit). The walker must
        // tolerate the bad row, leave its recurrence empty, and
        // continue parsing the rest.
        //
        // After EWS-H landed Relative*Recurrence is fully
        // supported, so the original repro (RelativeMonthly +
        // Third Wednesday) now parses fine. To keep the resilience
        // invariant under test we use a different broken shape:
        // a RelativeMonthlyRecurrence with no DayOfWeekIndex —
        // server response is incomplete and the PatternBuilder's
        // finish() surfaces a Protocol error, which the parser
        // must swallow for this single row.
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="MASTER-BAD" ChangeKey="CK-B"/>
              <t:Subject>Broken master</t:Subject>
              <t:Start>2024-05-15T10:30:00Z</t:Start>
              <t:End>2024-05-15T12:00:00Z</t:End>
              <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
              <t:Recurrence>
                <t:RelativeMonthlyRecurrence>
                  <t:Interval>1</t:Interval>
                  <t:DaysOfWeek>Wednesday</t:DaysOfWeek>
                </t:RelativeMonthlyRecurrence>
                <t:NoEndRecurrence>
                  <t:StartDate>2024-05-15</t:StartDate>
                </t:NoEndRecurrence>
              </t:Recurrence>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="MASTER-OK" ChangeKey="CK-OK"/>
              <t:Subject>Weekly OK</t:Subject>
              <t:Start>2026-05-04T09:00:00Z</t:Start>
              <t:End>2026-05-04T09:30:00Z</t:End>
              <t:CalendarItemType>RecurringMaster</t:CalendarItemType>
              <t:Recurrence>
                <t:WeeklyRecurrence>
                  <t:Interval>1</t:Interval>
                  <t:DaysOfWeek>Monday</t:DaysOfWeek>
                </t:WeeklyRecurrence>
                <t:NoEndRecurrence>
                  <t:StartDate>2026-05-04</t:StartDate>
                </t:NoEndRecurrence>
              </t:Recurrence>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        // The whole batch must parse cleanly — no propagated Err.
        let parsed = parse_get_calendar_items_response(xml).unwrap();
        assert_eq!(parsed.len(), 2, "both rows must survive");

        // Bad row is present but recurrence-less (so it'll render
        // as a single event rather than expanding wrong).
        let bad = parsed.iter().find(|i| i.item_id == "MASTER-BAD").unwrap();
        assert!(
            bad.recurrence.is_none(),
            "malformed recurrence must drop the recurrence",
        );
        assert_eq!(bad.subject, "Broken master");

        // Good row survived with its weekly RRULE intact.
        let good = parsed.iter().find(|i| i.item_id == "MASTER-OK").unwrap();
        let rec = good.recurrence.as_ref().expect("good row keeps recurrence");
        assert_eq!(
            rec.pattern,
            EwsRecurrencePattern::Weekly {
                interval: 1,
                days_of_week: vec![EwsDay::Monday],
                first_day_of_week: EwsDay::Monday,
            },
        );
    }

    #[test]
    fn update_field_xml_clears_reminder_without_deleting_minutes() {
        // Regression: editing an event (incl. a recurring master)
        // down to "no reminder" must NOT emit a DeleteItemField for
        // ReminderMinutesBeforeStart — EWS rejects that with
        // ErrorInvalidPropertyDelete ("Die Löschaktion wird für
        // diese Eigenschaft nicht unterstützt"). The reminder is
        // turned off via ReminderIsSet=false instead.
        let item = ParsedItem {
            item_id: "M".into(),
            subject: "Series".into(),
            start: Some("2026-06-05T08:00:00Z".parse().unwrap()),
            end: Some("2026-06-05T08:30:00Z".parse().unwrap()),
            item_type: Some("RecurringMaster".into()),
            ..ParsedItem::default()
        };
        let mut ev = to_event(item, "cal").unwrap();
        ev.reminders = Vec::new(); // user cleared / never had a reminder

        let (set, del) = event_to_update_field_xml(&ev).unwrap();
        // Reminder turned off by setting the flag, not by deleting
        // the minutes field.
        assert!(
            set.contains("<t:ReminderIsSet>false</t:ReminderIsSet>"),
            "expected ReminderIsSet=false in set fields: {set}",
        );
        assert!(
            !del.contains("ReminderMinutesBeforeStart"),
            "must NOT DeleteItemField ReminderMinutesBeforeStart: {del}",
        );
    }

    #[test]
    fn parse_get_items_response_captures_body() {
        // SyncFolderItems never carries <t:Body>; the detail GetItem
        // fan-out is what pulls the description. The parser must
        // capture it into ParsedItem.body so to_event maps it to
        // Event.description (and the edit path round-trips it instead
        // of wiping it).
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"
               xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"
               xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages">
  <soap:Body>
    <m:GetItemResponse>
      <m:ResponseMessages>
        <m:GetItemResponseMessage ResponseClass="Success">
          <m:ResponseCode>NoError</m:ResponseCode>
          <m:Items>
            <t:CalendarItem>
              <t:ItemId Id="WITH-BODY" ChangeKey="CK"/>
              <t:Subject>Has a description</t:Subject>
              <t:Body BodyType="Text">Bring the quarterly figures.</t:Body>
              <t:Start>2026-06-05T08:00:00Z</t:Start>
              <t:End>2026-06-05T08:30:00Z</t:End>
              <t:CalendarItemType>Single</t:CalendarItemType>
            </t:CalendarItem>
          </m:Items>
        </m:GetItemResponseMessage>
      </m:ResponseMessages>
    </m:GetItemResponse>
  </soap:Body>
</soap:Envelope>"#;
        let parsed = parse_get_calendar_items_response(xml).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].item_id, "WITH-BODY");
        assert_eq!(
            parsed[0].body.as_deref(),
            Some("Bring the quarterly figures."),
        );
    }

    #[test]
    fn get_calendar_items_envelope_lists_all_ids_and_requests_recurrence() {
        let ids = vec![
            ("ID-1".to_string(), Some("CK-1".to_string())),
            ("ID-2".to_string(), None),
        ];
        let body = crate::soap::get_calendar_items_with_recurrence(&ids);
        // Both ids should be present in the request, with ChangeKey
        // attached only for the first.
        assert!(body.contains(r#"<t:ItemId Id="ID-1" ChangeKey="CK-1"/>"#));
        assert!(body.contains(r#"<t:ItemId Id="ID-2"/>"#));
        // The whole point of this envelope is to ask for the complex
        // properties that SyncFolderItems silently drops: the
        // recurrence shape AND the plain-text body (description).
        assert!(body.contains(r#"<t:FieldURI FieldURI="calendar:Recurrence"/>"#));
        assert!(body.contains(r#"<t:FieldURI FieldURI="calendar:ModifiedOccurrences"/>"#));
        assert!(body.contains(r#"<t:FieldURI FieldURI="calendar:DeletedOccurrences"/>"#));
        assert!(body.contains(r#"<t:FieldURI FieldURI="item:Body"/>"#));
        assert!(body.contains("<t:BodyType>Text</t:BodyType>"));
    }

    // ── PR 8a: the date bug and 47a ─────────────────────────────────────
    //
    // Every test here pins the device clock through the `_in` builders, so it
    // reads the same on CI (UTC), on Toni's machine (Berlin) and anywhere else.

    fn midnight_on<D: TimeZone>(day: &str, device: &D) -> DateTime<Utc> {
        local_midnight_in(day.parse().unwrap(), device).unwrap()
    }

    /// The `<t:...>` text of the first element named `tag` in `xml`.
    fn element<'a>(xml: &'a str, tag: &str) -> &'a str {
        let open = format!("<t:{tag}>");
        let start = xml
            .find(&open)
            .unwrap_or_else(|| panic!("no {tag} in {xml}"))
            + open.len();
        let end = start + xml[start..].find("</t:").unwrap();
        &xml[start..end]
    }

    fn all_day_new(device: &cal_core::Zone, rrule: &str) -> NewEvent {
        let mut ev = new_event_min("Monday");
        ev.all_day = true;
        ev.start = midnight_on("2026-10-19", device);
        ev.end = midnight_on("2026-10-20", device);
        ev.recurrence = Some(EventRecurrence {
            rrule: rrule.into(),
            exceptions: Vec::new(),
        });
        ev
    }

    /// An all-day series starts on the day it names on every device: read
    /// off the UTC date, Monday 19 October named Sunday 18 east of UTC, and
    /// the series started there (live round 3, R3-6).
    #[test]
    fn an_all_day_series_starts_on_the_day_it_names() {
        for device in [
            crate::test_zone("Europe/Berlin"),
            crate::test_zone("Asia/Tokyo"),
            crate::test_zone("Pacific/Auckland"),
            crate::test_zone("Pacific/Honolulu"),
            crate::test_zone("America/New_York"),
        ] {
            let create = |rrule: &str| {
                new_event_to_calendar_item_xml_in(&all_day_new(&device, rrule), None, &device)
                    .unwrap()
            };
            let daily = create("FREQ=DAILY;COUNT=4");
            assert_eq!(element(&daily, "StartDate"), "2026-10-19", "{device}");
            // The day goes out as UTC midnight: Aperio creates it without a zone.
            assert_eq!(element(&daily, "Start"), "2026-10-19T00:00:00Z", "{device}");
            assert_eq!(element(&daily, "End"), "2026-10-20T00:00:00Z", "{device}");
            assert_eq!(
                element(&create("FREQ=WEEKLY"), "DaysOfWeek"),
                "Monday",
                "{device}"
            );
            assert_eq!(
                element(&create("FREQ=MONTHLY"), "DayOfMonth"),
                "19",
                "{device}"
            );
            let yearly = create("FREQ=YEARLY");
            assert_eq!(element(&yearly, "Month"), "October", "{device}");
            assert_eq!(element(&yearly, "DayOfMonth"), "19", "{device}");
        }
    }

    /// A zoned timed series starts on its wall clock's day: Monday 00:30 in
    /// Berlin is Sunday in UTC, Monday 20:00 in New York is Tuesday in UTC.
    #[test]
    fn a_zoned_series_starts_on_its_wall_clock_day() {
        let device = crate::test_zone("Europe/Berlin");
        for (tzid, start) in [
            ("Europe/Berlin", "2026-10-18T22:30:00Z"),
            ("America/New_York", "2026-10-20T00:00:00Z"),
            ("Asia/Tokyo", "2026-10-18T23:00:00Z"),
            ("Pacific/Honolulu", "2026-10-20T01:00:00Z"),
        ] {
            let mut ev = new_event_min("Weekly");
            ev.start = start.parse().unwrap();
            ev.end = ev.start + chrono::Duration::minutes(30);
            ev.recurrence = Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            });
            ev.tzid = Some(tzid.into());
            ev.end_tzid = ev.tzid.clone();
            let xml = new_event_to_calendar_item_xml_in(&ev, None, &device).unwrap();
            assert_eq!(element(&xml, "StartDate"), "2026-10-19", "{tzid}");
            assert_eq!(element(&xml, "DaysOfWeek"), "Monday", "{tzid}");
            assert!(xml.contains("<t:StartTimeZone Id="), "{tzid}: {xml}");
        }
    }

    /// A timed series written without a zone repeats on UTC, so its first day
    /// is the UTC date, whatever the device's day is.
    #[test]
    fn a_zoneless_timed_series_starts_on_the_utc_day() {
        let mut ev = new_event_min("Weekly");
        ev.start = "2026-10-18T23:30:00Z".parse().unwrap();
        ev.end = "2026-10-19T00:00:00Z".parse().unwrap();
        ev.recurrence = Some(EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        });
        let xml = new_event_to_calendar_item_xml_in(&ev, None, &crate::test_zone("Europe/Berlin"))
            .unwrap();
        assert_eq!(element(&xml, "StartDate"), "2026-10-18");
        assert_eq!(element(&xml, "DaysOfWeek"), "Sunday");
        assert!(!xml.contains("TimeZone"), "{xml}");
    }

    /// Decision 98a refuses only a zone that would go out new: an edit of a
    /// series whose server copy already repeats on a zone Exchange cannot
    /// store saves, a new title or a move alike, and writes no zone, so
    /// Exchange keeps its own (as before). Switching a series to such a zone,
    /// or moving one without the server's copy, is refused by name.
    #[test]
    fn only_a_new_unstorable_zone_is_refused() {
        let troll = zoned_master(Some("Antarctica/Troll"));
        let refusal = cal_core::WriteRefusal::SeriesZoneNotStorable
            .message("Antarctica/Troll no-windows-zone");
        let update = |edit: &Event, before: Option<&Event>| {
            event_to_update_field_xml_on(edit, before, None, EventIdKind::RecurringMaster)
        };

        let mut renamed = troll.clone();
        renamed.title = "Renamed".into();
        let (set, _) = update(&renamed, Some(&troll)).expect("a title alone saves");
        assert!(set.contains("Renamed"), "{set}");
        assert!(!set.contains("TimeZone"), "{set}");

        let mut moved = troll.clone();
        moved.start += chrono::Duration::hours(1);
        moved.end += chrono::Duration::hours(1);
        let (set, _) = update(&moved, Some(&troll)).expect("a move saves");
        assert!(set.contains("calendar:Start\""), "{set}");
        assert!(!set.contains("TimeZone"), "{set}");

        // Without the server's copy nothing says the zone is the server's.
        match update(&moved, None) {
            Err(EwsError::Protocol(message)) => assert_eq!(message, refusal),
            other => panic!("blind move: {other:?}"),
        }
        // A series switched to the zone is refused.
        let berlin = zoned_master(Some("Europe/Berlin"));
        match update(&troll, Some(&berlin)) {
            Err(EwsError::Protocol(message)) => assert_eq!(message, refusal),
            other => panic!("switch: {other:?}"),
        }
    }

    /// Decision 99a: a series Exchange holds on a zone and an edit puts on UTC
    /// gets Exchange's own `UTC` zone, first, and its slot on the new clock
    /// after it (240): an update without a zone leaves the old zone standing
    /// (live round 1, B3). Without the server's copy, or where the series
    /// already repeated on UTC, no zone is written, as before.
    #[test]
    fn a_series_switched_to_utc_gets_exchanges_utc_zone() {
        let server = ServerTimeZones::new(["W. Europe Standard Time", "UTC"]);
        let before = zoned_master(Some("Europe/Berlin"));
        let update = |edit: &Event, before: Option<&Event>, zones: Option<&ServerTimeZones>| {
            event_to_update_field_xml_in(
                edit,
                before,
                &w_europe_zones(),
                zones,
                EventIdKind::RecurringMaster,
                &crate::test_zone("Europe/Berlin"),
            )
        };
        for tzid in [Some("UTC"), Some("Etc/UTC"), None] {
            let edit = zoned_master(tzid);
            let (set, _) = update(&edit, Some(&before), Some(&server)).expect("switches");
            assert!(
                set.trim_start().starts_with(
                    "<t:SetItemField>\n              <t:FieldURI FieldURI=\"calendar:StartTimeZone\"/>"
                ),
                "{tzid:?}: the zone goes first: {set}"
            );
            assert!(
                set.contains(r#"<t:StartTimeZone Id="UTC"/>"#),
                "{tzid:?}: {set}"
            );
            assert!(
                set.contains(r#"<t:EndTimeZone Id="UTC"/>"#),
                "{tzid:?}: {set}"
            );
            // Berlin's clock to UTC's: the slot follows the zone (240).
            assert!(set.contains("calendar:Start\""), "{tzid:?}: {set}");

            // Without the server's copy nothing says the series had a zone.
            let (blind, _) = update(&edit, None, Some(&server)).expect("writes");
            assert!(
                !blind.contains("TimeZone"),
                "{tzid:?} without a copy: {blind}"
            );
        }
        // A series that already repeated on UTC writes no zone.
        let utc_before = zoned_master(Some("UTC"));
        let mut moved = zoned_master(None);
        moved.start += chrono::Duration::hours(1);
        moved.end += chrono::Duration::hours(1);
        let (set, _) = update(&moved, Some(&utc_before), Some(&server)).expect("moves");
        assert!(!set.contains("TimeZone"), "{set}");
        // A server that does not know `UTC` refuses the switch by name.
        let without_utc = ServerTimeZones::new(["W. Europe Standard Time"]);
        match update(
            &zoned_master(Some("UTC")),
            Some(&before),
            Some(&without_utc),
        ) {
            Err(EwsError::Protocol(message)) => assert_eq!(
                message,
                cal_core::WriteRefusal::SeriesZoneNotStorable.message("UTC not-on-server")
            ),
            other => panic!("{other:?}"),
        }
        // A new series in UTC still writes none (26a).
        let mut create = new_event_min("UTC series");
        create.recurrence = zoned_master(Some("UTC")).recurrence;
        let xml = new_event_to_calendar_item_xml_on(&create, Some(&server)).unwrap();
        assert!(!xml.contains("TimeZone"), "{xml}");
    }

    /// A zone this server cannot store refuses the create (decision 98a).
    /// Written without one, as before, the series repeated on UTC and started
    /// on the UTC day: Tokyo's Monday 08:00 stood on Sunday 23:00.
    #[test]
    fn a_zone_the_server_cannot_store_refuses_the_create() {
        let server = ServerTimeZones::new(["W. Europe Standard Time"]);
        let mut ev = new_event_min("Weekly");
        ev.start = "2026-10-18T23:00:00Z".parse().unwrap();
        ev.end = "2026-10-18T23:30:00Z".parse().unwrap();
        ev.recurrence = Some(EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        });
        ev.tzid = Some("Asia/Tokyo".into());
        ev.end_tzid = ev.tzid.clone();
        match new_event_to_calendar_item_xml_in(
            &ev,
            Some(&server),
            &crate::test_zone("Europe/Berlin"),
        ) {
            Err(EwsError::Protocol(message)) => assert_eq!(
                message,
                cal_core::WriteRefusal::SeriesZoneNotStorable.message("Asia/Tokyo not-on-server")
            ),
            other => panic!("{other:?}"),
        }
    }

    fn w_europe_zones() -> StoredZones {
        StoredZones {
            start: Some(DayZone::Tz(crate::test_zone("Europe/Berlin"))),
            end: Some(DayZone::Tz(crate::test_zone("Europe/Berlin"))),
            end_borrowed: false,
        }
    }

    /// An item stored on W. Europe's rules under a name of their own
    /// (`Customized Time Zone`, decision 232), at both boundaries.
    fn defined_w_europe_zones() -> StoredZones {
        let rules = std::sync::Arc::new(
            crate::zone_definition::ZoneRules::try_from(&crate::zone_definition::tests::w_europe())
                .unwrap(),
        );
        StoredZones {
            start: Some(DayZone::Rules(rules.clone())),
            end: Some(DayZone::Rules(rules)),
            end_borrowed: false,
        }
    }

    fn all_day_master(device: &cal_core::Zone, rrule: &str) -> Event {
        let mut ev = zoned_master(None);
        ev.all_day = true;
        ev.start = midnight_on("2026-10-19", device);
        ev.end = midnight_on("2026-10-20", device);
        ev.recurrence = Some(EventRecurrence {
            rrule: rrule.into(),
            exceptions: Vec::new(),
        });
        ev
    }

    /// An Outlook all-day series whose rule alone changes starts on its day:
    /// the start does not move, so no slot is written, but the rule carries
    /// the right StartDate.
    #[test]
    fn a_rule_only_edit_of_an_all_day_series_starts_on_its_day() {
        for device in [
            crate::test_zone("Europe/Berlin"),
            crate::test_zone("Asia/Tokyo"),
            crate::test_zone("Pacific/Auckland"),
        ] {
            let before = all_day_master(&device, "FREQ=WEEKLY;BYDAY=MO");
            let mut edit = before.clone();
            edit.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;COUNT=4".into();
            let (set, _) = event_to_update_field_xml_in(
                &edit,
                Some(&before),
                &w_europe_zones(),
                None,
                EventIdKind::RecurringMaster,
                &device,
            )
            .unwrap();
            assert_eq!(element(&set, "StartDate"), "2026-10-19", "{device}: {set}");
            assert!(
                !set.contains("calendar:Start\""),
                "{device}: no slot: {set}"
            );
        }
    }

    /// A zoned timed series whose rule alone changes starts on the day its
    /// stored zone reads (decision 234, the clock stays): Monday 00:30 in
    /// Berlin is Sunday in UTC.
    #[test]
    fn a_rule_only_edit_of_a_zoned_series_starts_on_the_stored_zones_day() {
        let device = crate::test_zone("Asia/Tokyo");
        let mut before = zoned_master(Some("Europe/Berlin"));
        before.start = "2026-10-18T22:30:00Z".parse().unwrap();
        before.end = "2026-10-18T23:00:00Z".parse().unwrap();
        let mut edit = before.clone();
        edit.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=4".into();
        let (set, _) = event_to_update_field_xml_in(
            &edit,
            Some(&before),
            &w_europe_zones(),
            None,
            EventIdKind::RecurringMaster,
            &device,
        )
        .unwrap();
        assert_eq!(element(&set, "StartDate"), "2026-10-19", "{set}");
        assert_eq!(element(&set, "DaysOfWeek"), "Monday", "{set}");
    }

    /// Without the copy, a zoned timed series starts on the day of the zone
    /// the update writes beside its rule, as a create does: Monday 00:30 in
    /// Berlin, not the UTC Sunday, on a device in Honolulu where it is Sunday
    /// too. A series without a zone keeps the UTC day.
    #[test]
    fn a_blind_update_of_a_zoned_series_starts_on_its_written_zones_day() {
        let device = crate::test_zone("Pacific/Honolulu");
        for (tzid, day, weekday) in [
            (Some("Europe/Berlin"), "2026-10-19", "Monday"),
            (None, "2026-10-18", "Sunday"),
        ] {
            let mut edit = zoned_master(tzid);
            edit.start = "2026-10-18T22:30:00Z".parse().unwrap();
            edit.end = "2026-10-18T23:00:00Z".parse().unwrap();
            edit.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=10".into();
            let (set, _) = event_to_update_field_xml_in(
                &edit,
                None,
                &StoredZones::default(),
                None,
                EventIdKind::RecurringMaster,
                &device,
            )
            .unwrap();
            assert_eq!(element(&set, "StartDate"), day, "{tzid:?}: {set}");
            assert_eq!(element(&set, "DaysOfWeek"), weekday, "{tzid:?}: {set}");
            assert_eq!(
                set.contains("<t:StartTimeZone Id=\"W. Europe Standard Time\"/>"),
                tzid.is_some(),
                "{tzid:?}: {set}"
            );
        }
    }

    /// A title-only save of an all-day series writes no rule: both sides of
    /// the comparison build the rule on the same first day.
    #[test]
    fn a_title_only_save_of_an_all_day_series_writes_no_rule() {
        for device in [
            crate::test_zone("Europe/Berlin"),
            crate::test_zone("Asia/Tokyo"),
            crate::test_zone("Pacific/Auckland"),
            crate::test_zone("Pacific/Honolulu"),
        ] {
            for stored in [w_europe_zones(), StoredZones::utc()] {
                let before = all_day_master(&device, "FREQ=WEEKLY");
                let mut edit = before.clone();
                edit.title = "Renamed".into();
                let (set, del) = event_to_update_field_xml_in(
                    &edit,
                    Some(&before),
                    &stored,
                    None,
                    EventIdKind::RecurringMaster,
                    &device,
                )
                .unwrap();
                assert!(set.contains("item:Subject"), "{device}: {set}");
                assert!(
                    !set.contains("Recurrence") && !del.contains("Recurrence"),
                    "{device}: {set}"
                );
            }
        }
    }

    /// Flipping all-day under the same instant moves a series' first day
    /// (device day against the stored zone's day), so a kept rule goes along
    /// with the new day. Without it the kept StartDate named the other clock's
    /// day: Sunday for an all-day series on Monday 2 November.
    #[test]
    fn flipping_all_day_takes_a_kept_rule_to_the_new_first_day() {
        let device = crate::test_zone("Europe/Berlin");
        let monday = midnight_on("2026-11-02", &device);
        let mut timed = zoned_master(None);
        timed.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY".into();
        timed.start = monday;
        timed.end = monday + chrono::Duration::hours(1);
        let mut all_day = timed.clone();
        all_day.all_day = true;
        all_day.end = midnight_on("2026-11-03", &device);
        for (before, mut edit, first_day) in [
            (timed.clone(), all_day.clone(), "2026-11-02"),
            (all_day, timed, "2026-11-01"),
        ] {
            edit.keep_fields = vec![EventField::Recurrence, EventField::Title];
            let (set, _) = event_to_update_field_xml_in(
                &edit,
                Some(&before),
                &StoredZones::utc(),
                None,
                EventIdKind::RecurringMaster,
                &device,
            )
            .unwrap();
            assert_eq!(element(&set, "StartDate"), first_day, "{set}");
        }
    }

    fn moved_single(device: &cal_core::Zone) -> (Event, Event) {
        let mut before = zoned_master(None);
        before.recurrence = None;
        before.all_day = true;
        before.start = midnight_on("2026-10-19", device);
        before.end = midnight_on("2026-10-20", device);
        let mut edit = before.clone();
        edit.start = midnight_on("2026-10-20", device);
        edit.end = midnight_on("2026-10-21", device);
        (before, edit)
    }

    fn slot_of(set: &str) -> (&str, &str) {
        (element(set, "Start"), element(set, "End"))
    }

    /// Decision 47a: an all-day day moves on the midnights of the zone
    /// Exchange stores the item in, on any device; each boundary in its own
    /// zone (233). Stored in UTC, the bytes are what Aperio always wrote.
    #[test]
    fn an_all_day_day_moves_on_the_stored_zones_midnights() {
        let zones = |start: cal_core::Zone, end: cal_core::Zone| StoredZones {
            start: Some(DayZone::Tz(start)),
            end: Some(DayZone::Tz(end)),
            end_borrowed: false,
        };
        let cases = [
            // Measured good live (R3-3): W. Europe, Berlin device.
            (
                crate::test_zone("Europe/Berlin"),
                zones(
                    crate::test_zone("Europe/Berlin"),
                    crate::test_zone("Europe/Berlin"),
                ),
                "2026-10-19T22:00:00Z",
                "2026-10-20T22:00:00Z",
            ),
            // The Tokyo item edited in Berlin.
            (
                crate::test_zone("Europe/Berlin"),
                zones(
                    crate::test_zone("Asia/Tokyo"),
                    crate::test_zone("Asia/Tokyo"),
                ),
                "2026-10-19T15:00:00Z",
                "2026-10-20T15:00:00Z",
            ),
            // Devices far from the stored zone.
            (
                crate::test_zone("Pacific/Auckland"),
                zones(
                    crate::test_zone("Europe/Berlin"),
                    crate::test_zone("Europe/Berlin"),
                ),
                "2026-10-19T22:00:00Z",
                "2026-10-20T22:00:00Z",
            ),
            (
                crate::test_zone("Pacific/Honolulu"),
                zones(
                    crate::test_zone("Europe/Berlin"),
                    crate::test_zone("Europe/Berlin"),
                ),
                "2026-10-19T22:00:00Z",
                "2026-10-20T22:00:00Z",
            ),
            // Two zones: each boundary on its own (233).
            (
                crate::test_zone("Europe/Berlin"),
                zones(
                    crate::test_zone("Asia/Tokyo"),
                    crate::test_zone("Pacific/Honolulu"),
                ),
                "2026-10-19T15:00:00Z",
                "2026-10-21T10:00:00Z",
            ),
            // Stored in UTC: unchanged bytes.
            (
                crate::test_zone("Europe/Berlin"),
                StoredZones::utc(),
                "2026-10-20T00:00:00Z",
                "2026-10-21T00:00:00Z",
            ),
        ];
        for (device, stored, start, end) in cases {
            let (before, edit) = moved_single(&device);
            let (set, _) = event_to_update_field_xml_in(
                &edit,
                Some(&before),
                &stored,
                None,
                EventIdKind::Single,
                &device,
            )
            .unwrap();
            assert_eq!(slot_of(&set), (start, end), "{device} {stored:?}: {set}");
            assert!(!set.contains("TimeZone"), "no zone is written: {set}");
        }
    }

    /// A zone Exchange defines in full moves the day as its named twin does.
    #[test]
    fn an_all_day_day_in_a_custom_zone_moves_on_its_definitions_midnights() {
        let device = crate::test_zone("Europe/Berlin");
        let rules =
            crate::zone_definition::ZoneRules::try_from(&crate::zone_definition::tests::w_europe())
                .unwrap();
        let custom = DayZone::Rules(std::sync::Arc::new(rules));
        let stored = StoredZones {
            start: Some(custom.clone()),
            end: Some(custom),
            end_borrowed: false,
        };
        let (before, edit) = moved_single(&device);
        let (set, _) = event_to_update_field_xml_in(
            &edit,
            Some(&before),
            &stored,
            None,
            EventIdKind::Single,
            &device,
        )
        .unwrap();
        assert_eq!(
            slot_of(&set),
            ("2026-10-19T22:00:00Z", "2026-10-20T22:00:00Z"),
            "{set}"
        );
    }

    /// Switching a timed appointment to all-day goes on the stored zone's
    /// midnights too (decision 235).
    #[test]
    fn a_timed_appointment_made_all_day_lands_on_the_stored_zones_midnights() {
        let device = crate::test_zone("Europe/Berlin");
        let mut before = zoned_master(None);
        before.recurrence = None;
        before.start = "2026-10-19T08:00:00Z".parse().unwrap();
        before.end = "2026-10-19T09:00:00Z".parse().unwrap();
        let mut edit = before.clone();
        edit.all_day = true;
        edit.start = midnight_on("2026-10-19", &device);
        edit.end = midnight_on("2026-10-20", &device);
        let (set, _) = event_to_update_field_xml_in(
            &edit,
            Some(&before),
            &w_europe_zones(),
            None,
            EventIdKind::Single,
            &device,
        )
        .unwrap();
        assert_eq!(
            slot_of(&set),
            ("2026-10-18T22:00:00Z", "2026-10-19T22:00:00Z"),
            "{set}"
        );
    }

    /// Decision 237: an all-day day in a zone Aperio cannot read is refused,
    /// by name; a save that leaves the day alone still goes out.
    #[test]
    fn an_all_day_day_in_an_unknown_zone_is_refused_and_a_title_is_not() {
        let device = crate::test_zone("Europe/Berlin");
        let unknown = StoredZones::default();
        let (before, edit) = moved_single(&device);
        let err = event_to_update_field_xml_in(
            &edit,
            Some(&before),
            &unknown,
            None,
            EventIdKind::Single,
            &device,
        )
        .unwrap_err();
        let EwsError::Protocol(message) = err else {
            panic!("expected a refusal, got {err:?}");
        };
        assert_eq!(
            cal_core::WriteRefusal::parse(&message),
            Some((cal_core::WriteRefusal::DayZoneUnreadable, "no-zone"))
        );
        let mut renamed = before.clone();
        renamed.title = "Renamed".into();
        let (set, _) = event_to_update_field_xml_in(
            &renamed,
            Some(&before),
            &unknown,
            None,
            EventIdKind::Single,
            &device,
        )
        .unwrap();
        assert!(
            set.contains("item:Subject") && !set.contains("calendar:Start"),
            "{set}"
        );
    }

    const ZONE: [&str; 2] = ["calendar:StartTimeZone", "calendar:EndTimeZone"];
    const SLOT: [&str; 3] = ["calendar:Start", "calendar:End", "calendar:IsAllDayEvent"];

    /// A timed series at `start`, an hour long, with `rrule` in `tzid`.
    fn timed_series(start: &str, rrule: &str, tzid: &str) -> Event {
        let mut ev = zoned_master(Some(tzid));
        ev.start = start.parse().unwrap();
        ev.end = ev.start + chrono::Duration::hours(1);
        ev.recurrence.as_mut().unwrap().rrule = rrule.into();
        ev
    }

    /// `edit` saved against `before`, with the fields it left alone kept as
    /// the host marks them, on a Berlin device.
    fn saved(
        edit: &Event,
        before: &Event,
        stored: &StoredZones,
        kind: EventIdKind,
    ) -> (String, String) {
        let mut edit = edit.clone();
        edit.keep_fields = cal_core::event_diff::kept_fields(&edit, Some(before), true);
        event_to_update_field_xml_in(
            &edit,
            Some(before),
            stored,
            None,
            kind,
            &crate::test_zone("Europe/Berlin"),
        )
        .unwrap()
    }

    /// The 8a live test, step 9: a single Aperio created (stored in UTC),
    /// Monday 2 November 00:30 in Berlin, made weekly in one save. The zone
    /// goes first, the slot follows it on the new clock (decision 240), and
    /// the rule starts on the new zone's Monday (241). 8a wrote the rule on
    /// the stored zone's Sunday and the zone last, without the slot, and the
    /// series landed on Sundays at 23:30. Tokyo as well: Monday 07:00 there is
    /// Sunday in UTC and in Berlin.
    #[test]
    fn a_single_made_a_series_writes_the_zone_then_the_slot_then_the_rule() {
        for (tzid, start, windows) in [
            (
                "Europe/Berlin",
                "2026-11-01T23:30:00Z",
                "W. Europe Standard Time",
            ),
            ("Asia/Tokyo", "2026-11-01T22:00:00Z", "Tokyo Standard Time"),
        ] {
            let mut before = timed_series(start, "FREQ=WEEKLY", tzid);
            before.recurrence = None;
            let mut edit = before.clone();
            edit.recurrence = Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;COUNT=3".into(),
                exceptions: Vec::new(),
            });
            edit.tzid = Some(tzid.into());
            edit.end_tzid = edit.tzid.clone();
            let (set, del) = saved(&edit, &before, &StoredZones::utc(), EventIdKind::Single);
            assert_eq!(
                field_uris(&set),
                [&ZONE[..], &SLOT[..], &["calendar:Recurrence"][..]].concat(),
                "{tzid}: {set}"
            );
            assert!(del.is_empty(), "{tzid}: {del}");
            assert!(
                set.contains(&format!(r#"<t:StartTimeZone Id="{windows}"/>"#)),
                "{tzid}: {set}"
            );
            assert_eq!(element(&set, "Start"), start, "{tzid}");
            assert_eq!(element(&set, "StartDate"), "2026-11-02", "{tzid}: {set}");
            assert_eq!(element(&set, "DaysOfWeek"), "Monday", "{tzid}");
        }
    }

    /// An all-day series (stored without a zone, so in UTC) given a time of
    /// day, as the zone-first live test measured it (M7): the flag and the
    /// timed slot, the zone, the slot again, then the rule — even though it
    /// builds the same, the same Monday, because Exchange otherwise moves its
    /// StartDate a day later (M1, M2). The zone first is refused whole (L2).
    #[test]
    fn an_all_day_series_given_a_time_writes_the_slot_the_zone_the_slot_and_the_rule() {
        let mut before = timed_series(
            "2026-11-01T23:00:00Z",
            "FREQ=DAILY;COUNT=3",
            "Europe/Berlin",
        );
        before.all_day = true;
        before.end = "2026-11-02T23:00:00Z".parse().unwrap();
        before.tzid = None;
        let mut edit = before.clone();
        edit.all_day = false;
        edit.start = "2026-11-01T23:30:00Z".parse().unwrap();
        edit.end = "2026-11-02T00:30:00Z".parse().unwrap();
        edit.tzid = Some("Europe/Berlin".into());
        let (set, _) = saved(
            &edit,
            &before,
            &StoredZones::utc(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(
            field_uris(&set),
            [
                "calendar:IsAllDayEvent",
                "calendar:Start",
                "calendar:End",
                ZONE[0],
                ZONE[1],
                "calendar:Start",
                "calendar:End",
                "calendar:Recurrence",
            ],
            "{set}"
        );
        assert_eq!(element(&set, "IsAllDayEvent"), "false", "{set}");
        // Both slots are the same instants.
        for start in set.split("<t:Start>").skip(1) {
            assert!(start.starts_with("2026-11-01T23:30:00Z<"), "{set}");
        }
        for end in set.split("<t:End>").skip(1) {
            assert!(end.starts_with("2026-11-02T00:30:00Z<"), "{set}");
        }
        assert_eq!(element(&set, "StartDate"), "2026-11-02", "{set}");
        assert_eq!(element(&set, "NumberOfOccurrences"), "3", "{set}");
    }

    /// The plan says whether the item repeats once it has landed, so the id
    /// it comes back under names what the next read mints: a single given a
    /// rule is a series, a series whose rule went a single (Toni's manual
    /// round, 2026-11-28: a group followed an id no read produced).
    #[test]
    fn the_plan_says_whether_the_item_repeats_after_the_update() {
        let series = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
            "Europe/Berlin",
        );
        let stored = w_europe_zones();
        let mut single = series.clone();
        single.recurrence = None;

        let mut given_a_rule = single.clone();
        given_a_rule.recurrence = series.recurrence.clone();
        let plan = planned(&given_a_rule, &single, &stored, EventIdKind::Single);
        assert_eq!(plan.recurs, Some(true), "{}", plan.set);

        let mut rule_gone = series.clone();
        rule_gone.recurrence = None;
        let plan = planned(&rule_gone, &series, &stored, EventIdKind::RecurringMaster);
        assert_eq!(plan.recurs, Some(false), "{}", plan.del);

        let mut renamed = series.clone();
        renamed.title = "Renamed".into();
        let plan = planned(&renamed, &series, &stored, EventIdKind::RecurringMaster);
        assert_eq!(plan.recurs, None, "{}", plan.set);
    }

    /// A series Exchange stores on a zone it defines in full reads as the zone
    /// that runs that clock, and keeps its definition while what is written
    /// runs the same clock (Toni, 2026-11-09): no zone goes out, so nothing
    /// moves and Exchange is not asked to swap its definition for an id. A
    /// zone on another clock is a zone change as from any stored zone.
    #[test]
    fn a_series_on_a_defined_zone_keeps_it_while_the_clock_stays() {
        let before = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
            "Europe/Berlin",
        );
        let defined = defined_w_europe_zones();
        let zone_fields = |set: &str| {
            field_uris(set)
                .iter()
                .filter(|uri| ZONE.contains(&uri.as_str()))
                .count()
        };

        // A longer rule: the rule alone, nothing rewritten.
        let mut longer = before.clone();
        longer.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO;COUNT=6".into();
        let plan = planned(&longer, &before, &defined, EventIdKind::RecurringMaster);
        assert_eq!(
            field_uris(&plan.set),
            ["calendar:Recurrence"],
            "{}",
            plan.set
        );
        assert_eq!(plan.rewrite, None);
        // The same edit on a series stored under W. Europe's id writes the
        // zone again, as it always has (N3).
        let plan = planned(
            &longer,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(zone_fields(&plan.set), 2, "{}", plan.set);

        // A move writes the slot, without a zone.
        let mut moved = before.clone();
        moved.start += chrono::Duration::hours(1);
        moved.end += chrono::Duration::hours(1);
        let plan = planned(&moved, &before, &defined, EventIdKind::RecurringMaster);
        assert_eq!(zone_fields(&plan.set), 0, "{}", plan.set);
        assert_eq!(plan.rewrite, Some(cal_core::SeriesRewrite::Slot));

        // Paris runs the same clock: still no zone.
        let mut paris = longer.clone();
        paris.tzid = Some("Europe/Paris".into());
        let plan = planned(&paris, &before, &defined, EventIdKind::RecurringMaster);
        assert_eq!(zone_fields(&plan.set), 0, "{}", plan.set);

        // Tokyo does not: the zone goes first, and the series is written again
        // on it.
        let mut tokyo = before.clone();
        tokyo.tzid = Some("Asia/Tokyo".into());
        let plan = planned(&tokyo, &before, &defined, EventIdKind::RecurringMaster);
        assert_eq!(field_uris(&plan.set)[..2], ZONE, "{}", plan.set);
        assert!(plan
            .set
            .contains(r#"<t:StartTimeZone Id="Tokyo Standard Time"/>"#));
        assert_eq!(plan.rewrite, Some(cal_core::SeriesRewrite::Zone));

        // A defined start beside a named end on the same clock (the shape
        // `a_zone_definition_lands_on_its_own_boundary` parses), or beside an
        // end that cannot be read: still only the rule.
        let start = defined.start.clone();
        for end in [Some(DayZone::Tz(crate::test_zone("Europe/Berlin"))), None] {
            let mixed = StoredZones {
                start: start.clone(),
                end: end.clone(),
                end_borrowed: false,
            };
            let plan = planned(&longer, &before, &mixed, EventIdKind::RecurringMaster);
            assert_eq!(field_uris(&plan.set), ["calendar:Recurrence"], "{end:?}");
            assert_eq!(plan.rewrite, None, "{end:?}");
        }
        // An end on another clock is not kept: the zone goes out.
        let far_end = StoredZones {
            start,
            end: Some(DayZone::Tz(crate::test_zone("Asia/Tokyo"))),
            end_borrowed: false,
        };
        let plan = planned(&longer, &before, &far_end, EventIdKind::RecurringMaster);
        assert_eq!(zone_fields(&plan.set), 2, "{}", plan.set);
    }

    /// Exchange drops a series' changed and deleted occurrences when a save
    /// moves its start time on its start zone (the zone-first live test, L3a,
    /// M3), and a zone switch that moves the start's clock does: the plan says
    /// it rewrites the zone, so the write path asks first (decisions 245, 247). Paris shows Berlin's
    /// time, but Exchange stores it as another zone (`Romance Standard Time`),
    /// which counts as another clock (240): a rewrite too. Every occurrence
    /// moves as the first one, so a deleted one keeps its place (253). Under
    /// the same id (Vienna) nothing moves and the zone alone goes out; a save
    /// that moves the series rewrites its slot.
    #[test]
    fn a_zone_switch_rewrites_the_zone_and_keeps_every_place() {
        let mut before = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
            "Europe/Berlin",
        );
        before.recurrence.as_mut().unwrap().exceptions =
            vec!["2026-11-09T09:00:00Z".parse().unwrap()];
        for zone in ["America/New_York", "Asia/Tokyo", "Europe/Paris"] {
            let mut edit = before.clone();
            edit.tzid = Some(zone.into());
            let plan = planned(
                &edit,
                &before,
                &w_europe_zones(),
                EventIdKind::RecurringMaster,
            );
            assert_eq!(
                (plan.rewrite, plan.placement),
                (Some(cal_core::SeriesRewrite::Zone), Placement::Shifted),
                "{zone}"
            );
        }

        let mut vienna = before.clone();
        vienna.tzid = Some("Europe/Vienna".into());
        let (set, _) = saved(
            &vienna,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(field_uris(&set), ZONE, "{set}");

        let mut moved = before.clone();
        moved.start += chrono::Duration::hours(1);
        moved.end += chrono::Duration::hours(1);
        moved.tzid = Some("America/New_York".into());
        let (set, _) = saved(
            &moved,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(field_uris(&set), [&ZONE[..], &SLOT[..]].concat(), "{set}");
        let plan = planned(
            &vienna,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(plan.rewrite, None);
        let plan = planned(
            &moved,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(plan.rewrite, Some(cal_core::SeriesRewrite::Slot));
    }

    /// `edit` planned against `before`, kept fields marked as the host marks
    /// them, on a Berlin device.
    fn planned(
        edit: &Event,
        before: &Event,
        stored: &StoredZones,
        kind: EventIdKind,
    ) -> UpdatePlan {
        let mut edit = edit.clone();
        edit.keep_fields = cal_core::event_diff::kept_fields(&edit, Some(before), true);
        plan_update_in(
            &edit,
            Some(before),
            stored,
            None,
            kind,
            &crate::test_zone("Europe/Berlin"),
        )
        .unwrap()
    }

    /// `before`'s rule with its COUNT replaced by `until`, as a cut writes it
    /// (`truncate_tail_overrides`) or as an end the user typed.
    fn ended(before: &Event, until: &str, cut: bool) -> Event {
        let mut edit = before.clone();
        let rec = edit.recurrence.as_mut().unwrap();
        let kept: Vec<&str> = rec
            .rrule
            .split(';')
            .filter(|p| !p.starts_with("COUNT="))
            .collect();
        rec.rrule = format!("{};UNTIL={until}", kept.join(";"));
        edit.truncate_tail_overrides = cut;
        edit
    }

    fn new_york_zones() -> StoredZones {
        StoredZones {
            start: Some(DayZone::Tz(crate::test_zone("America/New_York"))),
            end: Some(DayZone::Tz(crate::test_zone("America/New_York"))),
            end_borrowed: false,
        }
    }

    /// Decision 235: a cut of a timed series ends the old series on the day
    /// before the cut on its clock. Exchange counts EndDate as a whole day
    /// there (live round 10a, M1, M2), and the UNTIL's UTC date mostly kept
    /// the cut's own day: in both series after a split (the 8a live test, step
    /// 8), in the only one after a delete from one occurrence on (round 10a,
    /// M5), and west of UTC, after 24:00 less the zone's distance from UTC
    /// (New York after 19:00, M2), the day after it too. A weekly cut on a
    /// Monday ends on the Sunday before, the same occurrences (round 10a, M3).
    /// At 19:00 New York the cut's UNTIL is the very text of an end typed for
    /// the cut's day: only the flag tells them apart. Still only a new range:
    /// no question, the exceptions stay.
    #[test]
    fn a_cut_ends_the_old_series_on_the_day_before_the_cut() {
        let berlin = w_europe_zones();
        let new_york = new_york_zones();
        let daily = "FREQ=DAILY;COUNT=10";
        let cases: [(&str, &str, &str, &str, &StoredZones, &str, &str); 10] = [
            (
                "daily 08:00 Berlin, cut on Thu 5.11.",
                "2026-11-02T07:00:00Z",
                daily,
                "Europe/Berlin",
                &berlin,
                "20261105T065959Z",
                "2026-11-04",
            ),
            (
                "the 8a shape, 10:00 Berlin, cut on Wed 4.11.",
                "2026-11-02T09:00:00Z",
                daily,
                "Europe/Berlin",
                &berlin,
                "20261104T085959Z",
                "2026-11-03",
            ),
            (
                "23:30 Berlin, cut on Wed 4.11.",
                "2026-11-02T22:30:00Z",
                daily,
                "Europe/Berlin",
                &berlin,
                "20261104T222959Z",
                "2026-11-03",
            ),
            (
                "00:30 Berlin, cut on Wed 4.11. (round 10a, M1; right on main too)",
                "2026-11-01T23:30:00Z",
                daily,
                "Europe/Berlin",
                &berlin,
                "20261103T232959Z",
                "2026-11-03",
            ),
            (
                "01:00 Berlin, cut on Wed 4.11. (right on main too)",
                "2026-11-02T00:00:00Z",
                daily,
                "Europe/Berlin",
                &berlin,
                "20261103T235959Z",
                "2026-11-03",
            ),
            (
                "19:00 New York, cut on Wed 4.11.: the UNTIL a typed end has",
                "2026-11-03T00:00:00Z",
                daily,
                "America/New_York",
                &new_york,
                "20261104T235959Z",
                "2026-11-03",
            ),
            (
                "Mondays 08:00 Berlin, cut on Mon 16.11.",
                "2026-11-02T07:00:00Z",
                "FREQ=WEEKLY;BYDAY=MO;COUNT=5",
                "Europe/Berlin",
                &berlin,
                "20261116T065959Z",
                "2026-11-15",
            ),
            (
                "20:00 New York, cut on Wed 4.11. (round 10a, M2)",
                "2026-11-03T01:00:00Z",
                daily,
                "America/New_York",
                &new_york,
                "20261105T005959Z",
                "2026-11-03",
            ),
            (
                "02:30 Berlin, cut on 29.3.2026, where the clock skips 02:30",
                "2026-03-25T01:30:00Z",
                daily,
                "Europe/Berlin",
                &berlin,
                "20260329T012959Z",
                "2026-03-28",
            ),
            (
                "02:30 Berlin, cut on 25.10.2026, where the clock reads 02:30 twice",
                "2026-10-20T00:30:00Z",
                daily,
                "Europe/Berlin",
                &berlin,
                "20261025T002959Z",
                "2026-10-24",
            ),
        ];
        for (label, start, rule, tzid, stored, until, end) in cases {
            let before = timed_series(start, rule, tzid);
            let edit = ended(&before, until, true);
            let (set, _) = saved(&edit, &before, stored, EventIdKind::RecurringMaster);
            assert_eq!(element(&set, "EndDate"), end, "{label}: {set}");
            assert_eq!(
                planned(&edit, &before, stored, EventIdKind::RecurringMaster).rewrite,
                None,
                "{label}: a cut is a new range only"
            );
        }
    }

    /// An end the user typed is no cut, and keeps the day typed, whatever the
    /// series' time of day; an all-day cut already names the day before as a
    /// date (round 10a, M6).
    #[test]
    fn an_end_that_is_no_cut_keeps_its_own_date() {
        let berlin = w_europe_zones();
        let new_york = new_york_zones();
        let typed: [(&str, &str, &str, &StoredZones); 4] = [
            (
                "08:00 Berlin",
                "2026-11-02T07:00:00Z",
                "Europe/Berlin",
                &berlin,
            ),
            (
                "00:30 Berlin",
                "2026-11-01T23:30:00Z",
                "Europe/Berlin",
                &berlin,
            ),
            (
                "20:00 New York",
                "2026-11-03T01:00:00Z",
                "America/New_York",
                &new_york,
            ),
            (
                "19:00 New York, the text a cut there writes too",
                "2026-11-03T00:00:00Z",
                "America/New_York",
                &new_york,
            ),
        ];
        for (label, start, tzid, stored) in typed {
            let before = timed_series(start, "FREQ=DAILY;COUNT=10", tzid);
            let edit = ended(&before, "20261104T235959Z", false);
            let (set, _) = saved(&edit, &before, stored, EventIdKind::RecurringMaster);
            assert_eq!(element(&set, "EndDate"), "2026-11-04", "{label}: {set}");
        }
        let device = crate::test_zone("Europe/Berlin");
        let before = all_day_master(&device, "FREQ=DAILY;COUNT=6");
        let edit = ended(&before, "20261021", true);
        let (set, _) = saved(&edit, &before, &berlin, EventIdKind::RecurringMaster);
        assert_eq!(
            element(&set, "EndDate"),
            "2026-10-21",
            "an all-day cut: {set}"
        );
    }

    /// A cut whose update writes the series' zone anew is counted on the new
    /// clock, the one the rule is written on (decision 241), and still asked
    /// about as a new zone.
    #[test]
    fn a_cut_that_moves_the_clock_ends_on_the_new_clock() {
        let before = timed_series(
            "2026-11-02T07:00:00Z",
            "FREQ=DAILY;COUNT=10",
            "Europe/Berlin",
        );
        let edit = ended(&before, "20261105T065959Z", true);
        let plan = planned(
            &edit,
            &before,
            &StoredZones::default(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(element(&plan.set, "EndDate"), "2026-11-04", "{}", plan.set);
        assert_eq!(plan.rewrite, Some(cal_core::SeriesRewrite::Zone));
    }

    /// A cut of a series whose clock Aperio cannot read is refused (decision
    /// 237) rather than keep the cut's day twice.
    #[test]
    fn a_cut_on_a_clock_aperio_cannot_read_is_refused() {
        let before = timed_series(
            "2026-11-02T07:00:00Z",
            "FREQ=DAILY;COUNT=10",
            "Mars/Olympus",
        );
        let mut edit = ended(&before, "20261105T065959Z", true);
        edit.keep_fields = cal_core::event_diff::kept_fields(&edit, Some(&before), true);
        let err = event_to_update_field_xml_in(
            &edit,
            Some(&before),
            &StoredZones::default(),
            None,
            EventIdKind::RecurringMaster,
            &crate::test_zone("Europe/Berlin"),
        )
        .unwrap_err();
        let EwsError::Protocol(message) = err else {
            panic!("expected a refusal, got {err:?}");
        };
        assert_eq!(
            cal_core::WriteRefusal::parse(&message),
            Some((cal_core::WriteRefusal::DayZoneUnreadable, "no-zone"))
        );
    }

    /// A raw master as Exchange sends it: daily at `start`, an hour long, on
    /// `start_zone`/`end_zone`, with `range`.
    fn daily_master(
        start: &str,
        start_zone: &str,
        end_zone: &str,
        all_day: bool,
        range: EwsRecurrenceRange,
    ) -> ParsedItem {
        let start: DateTime<Utc> = start.parse().unwrap();
        ParsedItem {
            item_id: "M".into(),
            change_key: Some("CK".into()),
            subject: "Daily".into(),
            start: Some(start),
            end: Some(start + chrono::Duration::hours(if all_day { 24 } else { 1 })),
            is_all_day: all_day,
            is_recurring: true,
            item_type: Some("RecurringMaster".into()),
            start_time_zone: Some(start_zone.into()),
            end_time_zone: Some(end_zone.into()),
            recurrence: Some(EwsRecurrence {
                pattern: EwsRecurrencePattern::Daily { interval: 1 },
                range,
            }),
            ..ParsedItem::default()
        }
    }

    fn read_rule(item: ParsedItem) -> String {
        to_event(item, "FID|CK")
            .unwrap()
            .recurrence
            .expect("a master keeps its rule")
            .rrule
    }

    fn end_date(day: &str) -> EwsRecurrenceRange {
        EwsRecurrenceRange::EndDate { end: day.into() }
    }

    /// READ_RULE 7 (107b): an EndDate reads back as the end of that day on
    /// the series' clock, so no reader needs the 105a guard for it. That
    /// changes the text only where `…T235959Z` would read as a cut: west of
    /// UTC at 24:00 less the zone's offset, east of it at the hour UTC's
    /// midnight falls on (D8).
    #[test]
    fn an_end_date_reads_back_as_the_end_of_that_day_on_the_series_clock() {
        const EASTERN: &str = "Eastern Standard Time";
        const W_EUROPE: &str = "W. Europe Standard Time";
        let cases = [
            (
                "19:00 New York",
                "2026-11-03T00:00:00Z",
                EASTERN,
                EASTERN,
                false,
                "20261111T045959Z",
            ),
            (
                "18:00 New York",
                "2026-11-02T23:00:00Z",
                EASTERN,
                EASTERN,
                false,
                "20261110T235959Z",
            ),
            (
                "10:00 Berlin",
                "2026-11-03T09:00:00Z",
                W_EUROPE,
                W_EUROPE,
                false,
                "20261110T235959Z",
            ),
            (
                "00:30 Berlin",
                "2026-11-02T23:30:00Z",
                W_EUROPE,
                W_EUROPE,
                false,
                "20261110T235959Z",
            ),
            (
                "01:00 Berlin, east of UTC",
                "2026-11-03T00:00:00Z",
                W_EUROPE,
                W_EUROPE,
                false,
                "20261110T225959Z",
            ),
            (
                "all-day",
                "2026-11-02T00:00:00Z",
                "UTC",
                "UTC",
                true,
                "20261110T235959Z",
            ),
            (
                "no zone",
                "2026-11-03T00:00:00Z",
                "Greenwich Standard Time",
                "tzone://Microsoft/Utc",
                false,
                "20261110T235959Z",
            ),
            (
                "a zone Aperio cannot read",
                "2026-11-03T00:00:00Z",
                "Mars Standard Time",
                "Mars Standard Time",
                false,
                "20261110T235959Z",
            ),
        ];
        for (label, start, start_zone, end_zone, all_day, until) in cases {
            let rule = read_rule(daily_master(
                start,
                start_zone,
                end_zone,
                all_day,
                end_date("2026-11-10+01:00"),
            ));
            assert_eq!(rule, format!("FREQ=DAILY;UNTIL={until}"), "{label}");
        }
    }

    #[test]
    fn a_summer_end_date_at_20_00_new_york_reads_back_on_the_day() {
        let rule = read_rule(daily_master(
            "2026-10-20T00:00:00Z",
            "Eastern Standard Time",
            "Eastern Standard Time",
            false,
            end_date("2026-10-27-04:00"),
        ));
        assert_eq!(rule, "FREQ=DAILY;UNTIL=20261028T035959Z");
    }

    #[test]
    fn a_series_without_end_or_with_a_count_reads_as_before() {
        for (range, rule) in [
            (EwsRecurrenceRange::NoEnd, "FREQ=DAILY"),
            (
                EwsRecurrenceRange::Numbered { occurrences: 5 },
                "FREQ=DAILY;COUNT=5",
            ),
        ] {
            assert_eq!(
                read_rule(daily_master(
                    "2026-11-03T00:00:00Z",
                    "Eastern Standard Time",
                    "Eastern Standard Time",
                    false,
                    range,
                )),
                rule
            );
        }
    }

    /// Daily 19:00 New York ending through 10 November, as READ_RULE 7 reads
    /// it back.
    fn read_back_at_the_blind_spot() -> Event {
        timed_series(
            "2026-11-03T00:00:00Z",
            "FREQ=DAILY;UNTIL=20261111T045959Z",
            "America/New_York",
        )
    }

    /// `edit` planned against `before` with nothing known of the copy the
    /// editor opened (`keep_fields` empty, as after a write with no refresh
    /// since), on a Berlin device: the rule is written only where the edit's
    /// differs from the server's as built (`built_rule`, `written_rule`).
    fn planned_unproven(edit: &Event, before: &Event, stored: &StoredZones) -> UpdatePlan {
        let mut edit = edit.clone();
        edit.keep_fields.clear();
        plan_update_in(
            &edit,
            Some(before),
            stored,
            None,
            EventIdKind::RecurringMaster,
            &crate::test_zone("Europe/Berlin"),
        )
        .unwrap()
    }

    /// A title-only save at the blind spot sends no rule because both ends
    /// are 10 November, not because the rule was kept: with nothing known of
    /// the opened copy the comparison decides. The editor's copy that still
    /// holds the end typed before READ_RULE 7 (`…T235959Z`, its own date,
    /// 140a) names the same day, so it sends no rule either (its differing
    /// text writes the zone along, as any changed rule text does). A server
    /// copy through the 9th is not the edit's, and the rule goes out.
    #[test]
    fn a_title_only_save_at_the_blind_spot_sends_no_recurrence() {
        let before = read_back_at_the_blind_spot();
        let mut edit = before.clone();
        edit.title = "Renamed".into();
        let plan = planned_unproven(&edit, &before, &new_york_zones());
        assert_eq!(field_uris(&plan.set), ["item:Subject"], "{}", plan.set);
        assert_eq!(plan.rewrite, None);

        edit.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;UNTIL=20261110T235959Z".into();
        let plan = planned_unproven(&edit, &before, &new_york_zones());
        assert!(
            !field_uris(&plan.set).contains(&"calendar:Recurrence".to_string()),
            "{}",
            plan.set
        );
        assert_eq!(plan.rewrite, None);
        // The comparison runs: the same save against a server copy that ends
        // a day earlier writes the edit's end.
        let server = timed_series(
            "2026-11-03T00:00:00Z",
            "FREQ=DAILY;UNTIL=20261110T045959Z",
            "America/New_York",
        );
        let mut edit = before.clone();
        edit.title = "Renamed".into();
        let plan = planned_unproven(&edit, &server, &new_york_zones());
        assert!(
            field_uris(&plan.set).contains(&"calendar:Recurrence".to_string()),
            "{}",
            plan.set
        );
        assert_eq!(element(&plan.set, "EndDate"), "2026-11-10", "{}", plan.set);
    }

    #[test]
    fn an_interval_change_at_the_blind_spot_keeps_end_date_2026_11_10() {
        let before = read_back_at_the_blind_spot();
        let mut edit = before.clone();
        edit.recurrence.as_mut().unwrap().rrule =
            "FREQ=DAILY;INTERVAL=2;UNTIL=20261111T045959Z".into();
        let (set, _) = saved(
            &edit,
            &before,
            &new_york_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(element(&set, "EndDate"), "2026-11-10", "{set}");
    }

    /// An end typed for 10 November before READ_RULE 7 (`…T235959Z`,
    /// unflagged) keeps its own date (140a), even at 19:00 New York, where
    /// the 105a guard reads the text as a cut.
    #[test]
    fn a_stale_end_of_utc_day_keeps_its_own_date() {
        let before = read_back_at_the_blind_spot();
        let mut edit = before.clone();
        edit.recurrence.as_mut().unwrap().rrule =
            "FREQ=DAILY;INTERVAL=2;UNTIL=20261110T235959Z".into();
        let (set, _) = saved(
            &edit,
            &before,
            &new_york_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(element(&set, "EndDate"), "2026-11-10", "{set}");
    }

    /// The rule built from a read-back end is the rule written for it: a save
    /// that changes the series elsewhere (here its location) sends no rule,
    /// with nothing known of the opened copy, so the comparison decides. The
    /// end is the one READ_RULE 7 reads Exchange's EndDate 10 November back
    /// as; the editor's copy holds it or the end typed for that day before
    /// READ_RULE 7 (`…T235959Z`, its own date, 140a). A server copy through
    /// the 9th is not the edit's, and the rule goes out ending on the 10th.
    #[test]
    fn an_end_read_back_compares_equal_to_itself() {
        for (start, windows_zone, until, day_before, zones, tzid) in [
            (
                "2026-11-03T00:00:00Z",
                "Eastern Standard Time",
                "20261111T045959Z",
                "20261110T045959Z",
                new_york_zones(),
                "America/New_York",
            ),
            (
                "2026-11-03T00:00:00Z",
                "W. Europe Standard Time",
                "20261110T225959Z",
                "20261109T225959Z",
                w_europe_zones(),
                "Europe/Berlin",
            ),
            (
                "2026-11-03T09:00:00Z",
                "W. Europe Standard Time",
                "20261110T235959Z",
                "20261109T235959Z",
                w_europe_zones(),
                "Europe/Berlin",
            ),
        ] {
            let rule = format!("FREQ=DAILY;UNTIL={until}");
            assert_eq!(
                read_rule(daily_master(
                    start,
                    windows_zone,
                    windows_zone,
                    false,
                    end_date("2026-11-10+01:00"),
                )),
                rule,
                "{tzid} {until}: read back"
            );
            let before = timed_series(start, &rule, tzid);
            for copy in [until, "20261110T235959Z"] {
                let mut edit = before.clone();
                edit.location = Some("Room 2".into());
                edit.recurrence.as_mut().unwrap().rrule = format!("FREQ=DAILY;UNTIL={copy}");
                let plan = planned_unproven(&edit, &before, &zones);
                assert!(
                    !field_uris(&plan.set).contains(&"calendar:Recurrence".to_string()),
                    "{tzid} {until} {copy}: {}",
                    plan.set
                );
                assert_eq!(plan.rewrite, None, "{tzid} {until} {copy}");
            }
            let server = timed_series(start, &format!("FREQ=DAILY;UNTIL={day_before}"), tzid);
            let mut edit = before.clone();
            edit.location = Some("Room 2".into());
            let plan = planned_unproven(&edit, &server, &zones);
            assert!(
                field_uris(&plan.set).contains(&"calendar:Recurrence".to_string()),
                "{tzid} {until}: {}",
                plan.set
            );
            assert_eq!(
                element(&plan.set, "EndDate"),
                "2026-11-10",
                "{tzid} {until}: {}",
                plan.set
            );
        }
    }

    /// Decision 241: a series moved from Berlin to New York at the same
    /// instant (01:00 Berlin, 19:00 New York) writes its end on the new
    /// clock: the end of 10 November in New York is 11 November in Berlin.
    #[test]
    fn a_moving_clock_writes_the_end_on_the_new_clock() {
        let before = timed_series(
            "2026-11-03T00:00:00Z",
            "FREQ=DAILY;UNTIL=20261111T045959Z",
            "Europe/Berlin",
        );
        let mut edit = before.clone();
        edit.tzid = Some("America/New_York".into());
        let plan = planned(
            &edit,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(element(&plan.set, "EndDate"), "2026-11-10", "{}", plan.set);
    }

    /// The 106a cut before 8 November's occurrence at 19:00 New York is two
    /// seconds before it, and ends the series on the 6th.
    #[test]
    fn a_cut_two_seconds_before_the_blind_spot_ends_the_day_before() {
        let before = timed_series(
            "2026-11-03T00:00:00Z",
            "FREQ=DAILY;COUNT=10",
            "America/New_York",
        );
        let edit = ended(&before, "20261107T235958Z", true);
        let (set, _) = saved(
            &edit,
            &before,
            &new_york_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(element(&set, "EndDate"), "2026-11-06", "{set}");
    }

    /// The own-date rule never reaches a flagged cut: without a clock it is
    /// still refused (237), whether it spells the end of a UTC day or not.
    /// An unflagged end on that clock keeps its digits.
    #[test]
    fn a_flagged_cut_without_a_clock_still_refuses() {
        let before = timed_series(
            "2026-11-02T07:00:00Z",
            "FREQ=DAILY;COUNT=10",
            "Mars/Olympus",
        );
        let write = |until: &str, cut: bool| {
            let mut edit = ended(&before, until, cut);
            edit.keep_fields = cal_core::event_diff::kept_fields(&edit, Some(&before), true);
            event_to_update_field_xml_in(
                &edit,
                Some(&before),
                &StoredZones::default(),
                None,
                EventIdKind::RecurringMaster,
                &crate::test_zone("Europe/Berlin"),
            )
        };
        for until in ["20261105T065959Z", "20261104T235959Z"] {
            let err = write(until, true).unwrap_err();
            let EwsError::Protocol(message) = err else {
                panic!("{until}: expected a refusal, got {err:?}");
            };
            assert_eq!(
                cal_core::WriteRefusal::parse(&message),
                Some((cal_core::WriteRefusal::DayZoneUnreadable, "no-zone")),
                "{until}"
            );
        }
        let (set, _) = write("20261105T065959Z", false).unwrap();
        assert_eq!(element(&set, "EndDate"), "2026-11-05", "{set}");
    }

    /// A series created with an `UNTIL`, written by `rrule` at `start` on
    /// `tzid` (none: UTC), its EndDate.
    fn created_end_date(start: &str, rrule: &str, tzid: Option<&str>) -> String {
        let mut ev = new_event_min("Daily");
        ev.start = start.parse().unwrap();
        ev.end = ev.start + chrono::Duration::hours(1);
        ev.recurrence = Some(EventRecurrence {
            rrule: rrule.into(),
            exceptions: Vec::new(),
        });
        ev.tzid = tzid.map(str::to_string);
        ev.end_tzid = ev.tzid.clone();
        let xml = new_event_to_calendar_item_xml_in(&ev, None, &crate::test_zone("Europe/Berlin"))
            .unwrap();
        element(&xml, "EndDate").to_string()
    }

    /// Every end a create writes is the day it reaches on the clock the
    /// series is written on: a read-back end, keepingLength's instant, a
    /// copy of a cut series.
    #[test]
    fn a_created_series_writes_an_instant_end_as_its_day_on_the_written_clock() {
        let new_york = Some("America/New_York");
        let berlin = Some("Europe/Berlin");
        for (label, start, until, tzid, day) in [
            (
                "19:00 New York, read back",
                "2026-11-03T00:00:00Z",
                "20261111T045959Z",
                new_york,
                "2026-11-10",
            ),
            (
                "20:00 New York, a cut",
                "2026-11-03T01:00:00Z",
                "20261117T005959Z",
                new_york,
                "2026-11-15",
            ),
            (
                "19:00 New York, keepingLength",
                "2026-11-03T00:00:00Z",
                "20261111T000000Z",
                new_york,
                "2026-11-10",
            ),
            (
                "00:30 Berlin",
                "2026-11-02T23:30:00Z",
                "20261109T233000Z",
                berlin,
                "2026-11-10",
            ),
            (
                "10:00 Berlin, a cut",
                "2026-11-03T09:00:00Z",
                "20261116T085959Z",
                berlin,
                "2026-11-15",
            ),
        ] {
            assert_eq!(
                created_end_date(start, &format!("FREQ=DAILY;UNTIL={until}"), tzid),
                day,
                "{label}"
            );
        }
    }

    #[test]
    fn a_created_series_keeps_the_own_date_of_an_end_of_utc_day() {
        assert_eq!(
            created_end_date(
                "2026-11-03T00:00:00Z",
                "FREQ=DAILY;UNTIL=20261110T235959Z",
                Some("America/New_York"),
            ),
            "2026-11-10"
        );
    }

    /// Aperio creates a series without a zone in UTC, so its end is counted
    /// on UTC's clock.
    #[test]
    fn a_created_series_without_a_zone_writes_its_day_on_utc() {
        let start = "2026-11-03T07:00:00Z";
        assert_eq!(
            created_end_date(start, "FREQ=DAILY;UNTIL=20261110T065959Z", None),
            "2026-11-09"
        );
        assert_eq!(
            created_end_date(start, "FREQ=DAILY;UNTIL=20261110T235959Z", None),
            "2026-11-10"
        );
    }

    #[test]
    fn an_all_day_series_keeps_its_digits() {
        let device = crate::test_zone("Europe/Berlin");
        let xml = new_event_to_calendar_item_xml_in(
            &all_day_new(&device, "FREQ=DAILY;UNTIL=20261110"),
            None,
            &device,
        )
        .unwrap();
        assert_eq!(element(&xml, "EndDate"), "2026-11-10", "{xml}");
    }

    /// What each kind of save rewrites that makes Exchange drop a series'
    /// changed and deleted occurrences, and where the deleted ones stand
    /// again (decisions 243-253). Start and end — a move by time, by a day
    /// with the weekday shifted as a drag shifts it, a new length — rewrite
    /// the slot and keep every occurrence's place; a day move that keeps the
    /// old weekday cannot be placed. The days or the interval alone rewrite
    /// the pattern, and a deleted occurrence stays at its instant (round 6,
    /// P1, P2). A start on another clock rewrites the zone and keeps every
    /// place (245). How many times or until when (M5; round 8, U1-U3; round
    /// 9, V1, V2), the end's zone alone (live round F7, B8, C1 to C3) or
    /// beside a new count (C4; beside an end date it is derived from C4 and
    /// round 8, unmeasured), the title, a rule removed, an exception and a
    /// single made a series rewrite nothing.
    #[test]
    fn each_save_says_what_it_rewrites_and_where_deleted_ones_stand() {
        use cal_core::SeriesRewrite::{Pattern, Slot, Zone};
        let before = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
            "Europe/Berlin",
        );
        let with = |change: &dyn Fn(&mut Event)| {
            let mut edit = before.clone();
            change(&mut edit);
            edit
        };
        let rule = |rrule: &'static str| {
            move |e: &mut Event| e.recurrence.as_mut().unwrap().rrule = rrule.into()
        };
        let cases: Vec<(&str, Event, Option<cal_core::SeriesRewrite>, Placement)> = vec![
            (
                "an hour later",
                with(&|e| {
                    e.start += chrono::Duration::hours(1);
                    e.end += chrono::Duration::hours(1);
                }),
                Some(Slot),
                Placement::Shifted,
            ),
            (
                "a day later, Tuesdays",
                with(&|e| {
                    e.start += chrono::Duration::days(1);
                    e.end += chrono::Duration::days(1);
                    e.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=TU;COUNT=4".into();
                }),
                Some(Slot),
                Placement::Shifted,
            ),
            (
                "a day later, still Mondays",
                with(&|e| {
                    e.start += chrono::Duration::days(1);
                    e.end += chrono::Duration::days(1);
                }),
                Some(Slot),
                Placement::Unknown,
            ),
            (
                "longer",
                with(&|e| e.end += chrono::Duration::hours(1)),
                Some(Slot),
                Placement::Shifted,
            ),
            (
                "Mondays and Wednesdays",
                with(&rule("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4")),
                Some(Pattern),
                Placement::Same,
            ),
            (
                "every other Monday",
                with(&rule("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;COUNT=4")),
                Some(Pattern),
                Placement::Same,
            ),
            (
                "five times",
                with(&rule("FREQ=WEEKLY;BYDAY=MO;COUNT=5")),
                None,
                Placement::Unknown,
            ),
            (
                "until the 16th",
                with(&rule("FREQ=WEEKLY;BYDAY=MO;UNTIL=20261116T225959Z")),
                None,
                Placement::Unknown,
            ),
            (
                "its start in Tokyo",
                with(&|e| e.tzid = Some("Asia/Tokyo".into())),
                Some(Zone),
                Placement::Shifted,
            ),
            (
                "its end in New York",
                with(&|e| e.end_tzid = Some("America/New_York".into())),
                None,
                Placement::Unknown,
            ),
            (
                "its end in London",
                with(&|e| e.end_tzid = Some("Europe/London".into())),
                None,
                Placement::Unknown,
            ),
            (
                "its end without a zone",
                with(&|e| e.end_tzid = None),
                None,
                Placement::Unknown,
            ),
            (
                "its end in New York, five times",
                with(&|e| {
                    e.end_tzid = Some("America/New_York".into());
                    e.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO;COUNT=5".into();
                }),
                None,
                Placement::Unknown,
            ),
            (
                "its end in New York, until the 16th",
                with(&|e| {
                    e.end_tzid = Some("America/New_York".into());
                    e.recurrence.as_mut().unwrap().rrule =
                        "FREQ=WEEKLY;BYDAY=MO;UNTIL=20261116T225959Z".into();
                }),
                None,
                Placement::Unknown,
            ),
            (
                "its end in New York, Mondays and Wednesdays",
                with(&|e| {
                    e.end_tzid = Some("America/New_York".into());
                    e.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4".into();
                }),
                Some(Pattern),
                Placement::Same,
            ),
            (
                "its end in New York, an hour later",
                with(&|e| {
                    e.end_tzid = Some("America/New_York".into());
                    e.start += chrono::Duration::hours(1);
                    e.end += chrono::Duration::hours(1);
                }),
                Some(Slot),
                Placement::Shifted,
            ),
            (
                "its start in Tokyo, its end in New York",
                with(&|e| {
                    e.tzid = Some("Asia/Tokyo".into());
                    e.end_tzid = Some("America/New_York".into());
                }),
                Some(Zone),
                Placement::Shifted,
            ),
            (
                "renamed",
                with(&|e| e.title = "Renamed".into()),
                None,
                Placement::Unknown,
            ),
            (
                "no longer a series",
                with(&|e| e.recurrence = None),
                None,
                Placement::Unknown,
            ),
        ];
        for (name, edit, rewrite, placement) in cases {
            let plan = planned(
                &edit,
                &before,
                &w_europe_zones(),
                EventIdKind::RecurringMaster,
            );
            assert_eq!(
                (plan.rewrite, plan.placement),
                (rewrite, placement),
                "{name}"
            );
        }

        // A day move of a series whose week start the editor leaves out where
        // it changes no day (`begin_series_anew`), and a drag moves along:
        // the same occurrences on the same places either way. Where the week
        // start does change a day, the rule without it is another series.
        let week_starts = [
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;COUNT=4",
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU;COUNT=4",
                Placement::Shifted,
            ),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;COUNT=4",
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU;COUNT=4;WKST=TU",
                Placement::Shifted,
            ),
            (
                "FREQ=WEEKLY;BYDAY=MO;COUNT=4;WKST=SU",
                "FREQ=WEEKLY;BYDAY=TU;COUNT=4",
                Placement::Shifted,
            ),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SU;COUNT=4",
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,MO;COUNT=4",
                Placement::Unknown,
            ),
        ];
        for (from, to, placement) in week_starts {
            let before = timed_series("2026-11-02T09:00:00Z", from, "Europe/Berlin");
            let mut edit = before.clone();
            edit.start += chrono::Duration::days(1);
            edit.end += chrono::Duration::days(1);
            edit.recurrence.as_mut().unwrap().rrule = to.into();
            let plan = planned(
                &edit,
                &before,
                &w_europe_zones(),
                EventIdKind::RecurringMaster,
            );
            assert_eq!(
                (plan.rewrite, plan.placement),
                (Some(Slot), placement),
                "{from} -> {to}"
            );
        }

        // The same weekdays in another order — a day ticked off and on again
        // comes last — are the same days to Exchange, which keeps them as a
        // set: no new pattern and no rule written, and a move keeps every
        // place.
        let both_days = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4",
            "Europe/Berlin",
        );
        let mut reordered = both_days.clone();
        reordered.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=WE,MO;COUNT=4".into();
        // Also where writing the rule would open the zone: an end stored in
        // another zone (the zone-rewrite shape) and a zone Aperio cannot read.
        // The rule is unchanged, so nothing is written but the title.
        let end_in_utc = StoredZones {
            start: Some(DayZone::Tz(crate::test_zone("Europe/Berlin"))),
            end: Some(DayZone::Tz(cal_core::Zone::UTC)),
            end_borrowed: false,
        };
        for zones in [w_europe_zones(), end_in_utc, StoredZones::default()] {
            let mut renamed = reordered.clone();
            renamed.title = "Renamed".into();
            let plan = planned(&renamed, &both_days, &zones, EventIdKind::RecurringMaster);
            assert_eq!(
                (plan.rewrite, plan.placement),
                (None, Placement::Unknown),
                "{zones:?}"
            );
            for field in [
                "calendar:Recurrence",
                "calendar:StartTimeZone",
                "calendar:Start\"",
            ] {
                assert!(!plan.set.contains(field), "{field} in {}", plan.set);
            }
            assert!(plan.set.contains("item:Subject"), "{}", plan.set);
        }
        reordered.start += chrono::Duration::hours(1);
        reordered.end += chrono::Duration::hours(1);
        let plan = planned(
            &reordered,
            &both_days,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(
            (plan.rewrite, plan.placement),
            (Some(Slot), Placement::Shifted)
        );

        // An exception never rewrites its series.
        let mut moved = before.clone();
        moved.start += chrono::Duration::hours(1);
        moved.end += chrono::Duration::hours(1);
        let plan = planned(&moved, &before, &w_europe_zones(), EventIdKind::Exception);
        assert_eq!(plan.rewrite, None);

        // A single made a series has no occurrences to lose.
        let mut single = before.clone();
        single.recurrence = None;
        let plan = planned(&before, &single, &w_europe_zones(), EventIdKind::Single);
        assert_eq!(plan.rewrite, None);

        // A stored zone Aperio cannot read gives no wall clock to find a
        // deleted occurrence by: it cannot be placed, so the question counts
        // it rather than the restore missing it.
        let plan = planned(
            &moved,
            &before,
            &StoredZones::default(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(
            (plan.rewrite, plan.placement),
            (Some(Slot), Placement::Unknown)
        );
    }

    /// The zone picker on a stored series keeps the instant (DESIGN, "Die Zone
    /// wechseln"). Monday 00:30 in Berlin is Sunday 18:30 in New York: the
    /// zone, then the slot on the new clock (240), then the rule on New York's
    /// Sunday (241). Whether the edit carries no weekday or answers the
    /// weekday question with Sunday (15a), the rule is the same.
    #[test]
    fn a_zone_switch_that_changes_the_day_rewrites_the_rule_after_the_slot() {
        for (before_rule, edit_rule) in [
            ("FREQ=WEEKLY;COUNT=4", "FREQ=WEEKLY;COUNT=4"),
            (
                "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
                "FREQ=WEEKLY;BYDAY=SU;COUNT=4",
            ),
        ] {
            let before = timed_series("2026-11-01T23:30:00Z", before_rule, "Europe/Berlin");
            let mut edit = before.clone();
            edit.recurrence.as_mut().unwrap().rrule = edit_rule.into();
            edit.tzid = Some("America/New_York".into());
            edit.end_tzid = edit.tzid.clone();
            let (set, _) = saved(
                &edit,
                &before,
                &w_europe_zones(),
                EventIdKind::RecurringMaster,
            );
            assert_eq!(
                field_uris(&set),
                [&ZONE[..], &SLOT[..], &["calendar:Recurrence"][..]].concat(),
                "{edit_rule}: {set}"
            );
            assert!(
                set.contains(r#"<t:StartTimeZone Id="Eastern Standard Time"/>"#),
                "{set}"
            );
            assert_eq!(
                element(&set, "Start"),
                "2026-11-01T23:30:00Z",
                "{edit_rule}"
            );
            assert_eq!(element(&set, "DaysOfWeek"), "Sunday", "{edit_rule}: {set}");
            assert_eq!(
                element(&set, "StartDate"),
                "2026-11-01",
                "{edit_rule}: {set}"
            );
        }
    }

    /// 10:00 in Berlin is 04:00 in New York, the same Monday: the zone and the
    /// slot on the new clock, and no rule (decision 241). A series' exceptions
    /// do not survive the slot written again (the zone-first live test, L3a):
    /// the plan names the zone rewrite, so changed occurrences are asked about
    /// first (247) and deleted ones keep their place, to be deleted again
    /// (253; `a_zone_switch_rewrites_the_zone_and_keeps_every_place`).
    #[test]
    fn a_zone_switch_on_the_same_day_writes_no_rule() {
        let before = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
            "Europe/Berlin",
        );
        let mut edit = before.clone();
        edit.tzid = Some("America/New_York".into());
        let (set, del) = saved(
            &edit,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(field_uris(&set), [&ZONE[..], &SLOT[..]].concat(), "{set}");
        assert!(del.is_empty(), "{del}");
        assert_eq!(element(&set, "Start"), "2026-11-02T09:00:00Z");
    }

    /// The same clock under another name writes the zone and nothing it would
    /// not write anyway (decision 240): Vienna is written as W. Europe, the
    /// zone a Berlin series is stored in; and a series Exchange stores under
    /// tzdata's own name `Europe/Berlin` (236), read through the read side,
    /// is on W. Europe's clock too.
    #[test]
    fn the_same_clock_under_another_name_forces_no_slot() {
        let before = timed_series(
            "2026-11-01T23:30:00Z",
            "FREQ=WEEKLY;COUNT=4",
            "Europe/Berlin",
        );
        let mut vienna = before.clone();
        vienna.tzid = Some("Europe/Vienna".into());
        let (set, _) = saved(
            &vienna,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(field_uris(&set), ZONE, "{set}");
        assert!(
            set.contains(r#"<t:StartTimeZone Id="W. Europe Standard Time"/>"#),
            "{set}"
        );

        let item = ParsedItem {
            start_time_zone: Some("Europe/Berlin".into()),
            end_time_zone: Some("Europe/Berlin".into()),
            ..ParsedItem::default()
        };
        let stored = StoredZones::of(&item);
        let mut daily = before.clone();
        daily.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;COUNT=4".into();
        let (set, _) = saved(&daily, &before, &stored, EventIdKind::RecurringMaster);
        assert_eq!(
            field_uris(&set),
            [&ZONE[..], &["calendar:Recurrence"][..]].concat(),
            "{set}"
        );
    }

    /// A title-only save near midnight writes the title alone, whichever clock
    /// the item is stored on and whether or not the host proved what was
    /// kept: no field opens the zone's gate, so no clock moves and no rule is
    /// rebuilt on another one.
    #[test]
    fn a_title_only_save_near_midnight_writes_the_title_alone() {
        let before = timed_series(
            "2026-11-01T23:30:00Z",
            "FREQ=WEEKLY;COUNT=4",
            "Europe/Berlin",
        );
        let mut edit = before.clone();
        edit.title = "Renamed".into();
        for stored in [w_europe_zones(), StoredZones::utc()] {
            for proven in [true, false] {
                let mut e = edit.clone();
                e.keep_fields = if proven {
                    cal_core::event_diff::kept_fields(&e, Some(&before), true)
                } else {
                    Vec::new()
                };
                let (set, del) = event_to_update_field_xml_in(
                    &e,
                    Some(&before),
                    &stored,
                    None,
                    EventIdKind::RecurringMaster,
                    &crate::test_zone("Europe/Berlin"),
                )
                .unwrap();
                assert_eq!(
                    field_uris(&set),
                    ["item:Subject"],
                    "{stored:?}, {proven}: {set}"
                );
                assert!(del.is_empty(), "{stored:?}, {proven}: {del}");
            }
        }
    }

    /// A slot that follows the zone only because the clock moves is the
    /// server's (decisions 106, 240): another device lengthened the meeting
    /// to 10:30 after this editor opened it at 10:00, and this edit only
    /// switches the zone, so the server's end is what follows the zone.
    #[test]
    fn a_slot_that_only_follows_the_zone_is_the_servers() {
        let opened = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
            "Europe/Berlin",
        );
        let mut server = opened.clone();
        server.end = "2026-11-02T10:30:00Z".parse().unwrap();
        let mut edit = opened.clone();
        edit.tzid = Some("America/New_York".into());
        edit.keep_fields = cal_core::event_diff::kept_fields(&edit, Some(&opened), true);
        let (set, _) = event_to_update_field_xml_in(
            &edit,
            Some(&server),
            &w_europe_zones(),
            None,
            EventIdKind::RecurringMaster,
            &crate::test_zone("Europe/Berlin"),
        )
        .unwrap();
        assert_eq!(field_uris(&set), [&ZONE[..], &SLOT[..]].concat(), "{set}");
        assert_eq!(element(&set, "End"), "2026-11-02T10:30:00Z", "{set}");
    }

    /// Without the copy every field goes out; the zone still goes first, the
    /// title and the slot after it, the rule last, on the new zone's Monday —
    /// on a device in Honolulu, where it is Sunday.
    #[test]
    fn a_blind_update_writes_the_zone_first() {
        let edit = timed_series(
            "2026-11-01T23:30:00Z",
            "FREQ=WEEKLY;COUNT=3",
            "Europe/Berlin",
        );
        let (set, _) = event_to_update_field_xml_in(
            &edit,
            None,
            &StoredZones::default(),
            None,
            EventIdKind::RecurringMaster,
            &crate::test_zone("Pacific/Honolulu"),
        )
        .unwrap();
        let uris = field_uris(&set);
        let at = |f: &str| {
            uris.iter()
                .position(|u| u == f)
                .unwrap_or_else(|| panic!("{f} missing: {set}"))
        };
        assert_eq!(at("calendar:StartTimeZone"), 0, "{set}");
        assert!(at("item:Subject") < at("calendar:Start"), "{set}");
        assert!(at("calendar:Start") < at("calendar:Recurrence"), "{set}");
        assert_eq!(element(&set, "StartDate"), "2026-11-02", "{set}");
    }

    /// An edited rule that no longer builds fails the save, as it did before
    /// the comparison of built rules: it is not taken for an unchanged one —
    /// not even where the server's did not build either.
    #[test]
    fn an_edited_rule_that_does_not_build_fails_the_save() {
        for server_rule in ["FREQ=WEEKLY", "FREQ=HOURLY;INTERVAL=2"] {
            let before = timed_series("2026-11-02T09:00:00Z", server_rule, "Europe/Berlin");
            let mut edit = before.clone();
            edit.recurrence.as_mut().unwrap().rrule = "FREQ=HOURLY".into();
            edit.keep_fields = cal_core::event_diff::kept_fields(&edit, Some(&before), true);
            assert!(
                event_to_update_field_xml_in(
                    &edit,
                    Some(&before),
                    &w_europe_zones(),
                    None,
                    EventIdKind::RecurringMaster,
                    &crate::test_zone("Europe/Berlin"),
                )
                .is_err(),
                "{server_rule}"
            );
        }
    }

    /// Both boundaries count (233): an end the edit puts on another clock
    /// than the stored one (here Berlin against a stored `UTC` end) moves the
    /// slot even on a rule-only change. A series read under READ_RULE 9 keeps
    /// its own `UTC` end instead
    /// (`a_series_keeps_its_own_utc_end_on_a_count_change`); this copy, with
    /// the start's zone at its end, is what READ_RULE 8 read.
    #[test]
    fn a_different_stored_end_zone_moves_the_clock() {
        let before = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;COUNT=4",
            "Europe/Berlin",
        );
        let mut daily = before.clone();
        daily.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;COUNT=4".into();
        let stored = StoredZones {
            end: Some(DayZone::Tz(cal_core::Zone::UTC)),
            ..w_europe_zones()
        };
        let (set, _) = saved(&daily, &before, &stored, EventIdKind::RecurringMaster);
        assert_eq!(
            field_uris(&set),
            [&ZONE[..], &SLOT[..], &["calendar:Recurrence"][..]].concat(),
            "{set}"
        );

        // Only the end's clock moves, but from an end stored as `UTC`: no
        // live round started from there (F7 changed ends from Eastern and
        // from `Europe/Berlin`), so the rule change still counts as a zone
        // rewrite and the write path asks first (245, 247). The cut of a
        // split is such a rule change too.
        for rrule in ["FREQ=WEEKLY;COUNT=5", "FREQ=WEEKLY;UNTIL=20261115T225959Z"] {
            let mut edit = before.clone();
            edit.recurrence.as_mut().unwrap().rrule = rrule.into();
            let plan = planned(&edit, &before, &stored, EventIdKind::RecurringMaster);
            assert_eq!(
                field_uris(&plan.set),
                [&ZONE[..], &SLOT[..], &["calendar:Recurrence"][..]].concat(),
                "{rrule}: {}",
                plan.set
            );
            assert_eq!(plan.rewrite, Some(cal_core::SeriesRewrite::Zone), "{rrule}");
        }
    }

    /// A copy that differs from the server only in its exceptions — a stale
    /// one, once another occurrence was deleted — changes no rule: an update
    /// never writes exceptions. A title-only save from it, with nothing proven
    /// kept, writes the title alone. Before the sixth check it opened the zone
    /// gate: on W. Europe storage it wrote the zone too, and where the stored
    /// end zone is not the start's, 245 refused the rename.
    #[test]
    fn a_copy_stale_only_in_its_exceptions_writes_the_title_alone() {
        let mut server = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;COUNT=4",
            "Europe/Berlin",
        );
        server.recurrence.as_mut().unwrap().exceptions = vec![
            "2026-11-09T09:00:00Z".parse().unwrap(),
            "2026-11-16T09:00:00Z".parse().unwrap(),
        ];
        let mut stale = server.clone();
        stale.recurrence.as_mut().unwrap().exceptions.truncate(1);
        stale.title = "Renamed".into();
        assert!(stale.keep_fields.is_empty(), "nothing proven kept");
        for stored in [
            w_europe_zones(),
            StoredZones {
                end: Some(DayZone::Tz(cal_core::Zone::UTC)),
                ..w_europe_zones()
            },
        ] {
            let (set, del) = event_to_update_field_xml_in(
                &stale,
                Some(&server),
                &stored,
                None,
                EventIdKind::RecurringMaster,
                &crate::test_zone("Europe/Berlin"),
            )
            .unwrap();
            assert_eq!(field_uris(&set), ["item:Subject"], "{stored:?}: {set}");
            assert!(del.is_empty(), "{del}");
        }
    }

    /// The zone-first live test, O1: an all-day series as Outlook stores it,
    /// already in W. Europe, given 10:00 in Berlin. The zone does not change,
    /// yet the series leaves all-day (244): the flag and the timed slot, the
    /// same zone, the slot again, and the rule on Berlin's Saturday.
    #[test]
    fn an_outlook_all_day_series_given_a_time_keeps_its_zone_in_the_measured_order() {
        let mut before = timed_series(
            "2026-10-23T22:00:00Z",
            "FREQ=DAILY;COUNT=3",
            "Europe/Berlin",
        );
        before.all_day = true;
        before.end = "2026-10-24T22:00:00Z".parse().unwrap();
        let mut edit = before.clone();
        edit.all_day = false;
        edit.start = "2026-10-24T08:00:00Z".parse().unwrap();
        edit.end = "2026-10-24T09:00:00Z".parse().unwrap();
        let (set, _) = saved(
            &edit,
            &before,
            &w_europe_zones(),
            EventIdKind::RecurringMaster,
        );
        assert_eq!(
            field_uris(&set),
            [
                "calendar:IsAllDayEvent",
                "calendar:Start",
                "calendar:End",
                ZONE[0],
                ZONE[1],
                "calendar:Start",
                "calendar:End",
                "calendar:Recurrence",
            ],
            "{set}"
        );
        assert!(
            set.contains(r#"<t:StartTimeZone Id="W. Europe Standard Time"/>"#),
            "{set}"
        );
        assert_eq!(element(&set, "StartDate"), "2026-10-24", "{set}");
    }

    /// The mirror: this device still holds a series all-day that another device
    /// made timed at the same start, and the edit changes only the rule while
    /// keeping the slot. The server stays timed, so it gets its zone first and,
    /// stored in UTC, its own timed slot after it on the new clock (240, 106).
    #[test]
    fn a_kept_timed_flag_gets_the_zone_and_the_servers_slot() {
        let server = timed_series(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;COUNT=4",
            "Europe/Berlin",
        );
        let mut edit = server.clone();
        edit.all_day = true;
        edit.end = "2026-11-03T09:00:00Z".parse().unwrap();
        edit.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=5".into();
        edit.keep_fields = vec![EventField::Start, EventField::End, EventField::AllDay];
        let (set, _) = event_to_update_field_xml_in(
            &edit,
            Some(&server),
            &StoredZones::utc(),
            None,
            EventIdKind::RecurringMaster,
            &crate::test_zone("Europe/Berlin"),
        )
        .unwrap();
        assert_eq!(
            field_uris(&set),
            [&ZONE[..], &SLOT[..], &["calendar:Recurrence"][..]].concat(),
            "{set}"
        );
        assert!(
            set.contains(r#"<t:StartTimeZone Id="W. Europe Standard Time"/>"#),
            "{set}"
        );
        assert_eq!(element(&set, "IsAllDayEvent"), "false", "{set}");
        assert_eq!(element(&set, "End"), "2026-11-02T10:00:00Z", "{set}");
    }

    /// The zone and the rule are read from the slot the server keeps: an edit
    /// that changes the rule but leaves the server's all-day flag and slot
    /// alone — another device made the series all-day after this one opened it
    /// — writes no zone onto the all-day series (46a), and its rule starts on
    /// the all-day series' own day, the device's Monday, not on the UTC date
    /// of this device's stale timed copy.
    #[test]
    fn a_kept_all_day_flag_gets_no_zone() {
        let mut server = timed_series(
            "2026-11-01T23:00:00Z",
            "FREQ=DAILY;COUNT=3",
            "Europe/Berlin",
        );
        server.all_day = true;
        server.end = "2026-11-02T23:00:00Z".parse().unwrap();
        server.tzid = None;
        let mut edit = timed_series(
            "2026-11-01T23:00:00Z",
            "FREQ=DAILY;COUNT=5",
            "Europe/Berlin",
        );
        edit.keep_fields = vec![EventField::Start, EventField::End, EventField::AllDay];
        let (set, _) = event_to_update_field_xml_in(
            &edit,
            Some(&server),
            &StoredZones::utc(),
            None,
            EventIdKind::RecurringMaster,
            &crate::test_zone("Europe/Berlin"),
        )
        .unwrap();
        assert!(!set.contains("TimeZone"), "{set}");
        assert!(!set.contains("calendar:Start\""), "{set}");
        assert_eq!(element(&set, "StartDate"), "2026-11-02", "{set}");
    }

    /// A Windows id with spaces around it is read through the CLDR table as
    /// `id_names_a_clock` reads it (trimmed), so the definition beside it is
    /// never dropped for an id this could not read.
    #[test]
    fn a_windows_id_with_spaces_is_read_trimmed() {
        let Some(DayZone::Tz(zone)) = boundary_zone(Some(" W. Europe Standard Time "), None) else {
            panic!("the CLDR table reads the trimmed id");
        };
        assert_eq!(zone.name(), "Europe/Berlin");
        assert!(id_names_a_clock(Some(" W. Europe Standard Time ")));
    }

    // ---- 3d: Exchange writes each edge's own zone (DESIGN-event-time-zone.md).

    /// The ids a create writes, `(StartTimeZone, EndTimeZone)`.
    fn written_ids(xml: &str) -> (Option<String>, Option<String>) {
        let id = |tag: &str| {
            xml.split(&format!("<t:{tag} Id=\""))
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .map(str::to_string)
        };
        (id("StartTimeZone"), id("EndTimeZone"))
    }

    fn new_in(start: Option<&str>, end: Option<&str>) -> NewEvent {
        NewEvent {
            tzid: start.map(str::to_string),
            end_tzid: end.map(str::to_string),
            ..new_event_min("Call")
        }
    }

    fn new_series_in(start: Option<&str>, end: Option<&str>) -> NewEvent {
        NewEvent {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            ..new_in(start, end)
        }
    }

    const EASTERN: &str = "Eastern Standard Time";

    fn without_utc() -> ServerTimeZones {
        ServerTimeZones::new([W_EUROPE, EASTERN])
    }

    fn create_xml(event: &NewEvent, server: Option<&ServerTimeZones>) -> EwsResult<String> {
        new_event_to_calendar_item_xml_on(event, server)
    }

    #[test]
    fn a_single_is_created_with_both_zones() {
        let both = create_xml(&new_in(Some("Europe/Berlin"), Some("Europe/Berlin")), None).unwrap();
        assert_eq!(written_ids(&both), named(Some(W_EUROPE), Some(W_EUROPE)));
        let flight = create_xml(
            &new_in(Some("Europe/Berlin"), Some("America/New_York")),
            None,
        )
        .unwrap();
        assert_eq!(written_ids(&flight), named(Some(W_EUROPE), Some(EASTERN)));
        // The instants stay exact.
        assert!(
            flight.contains("<t:Start>2026-05-20T08:00:00Z</t:Start>"),
            "{flight}"
        );
        assert!(
            flight.contains("<t:End>2026-05-20T09:00:00Z</t:End>"),
            "{flight}"
        );
    }

    #[test]
    fn a_single_without_a_zone_is_created_without_one() {
        for (start, end) in [(None, None), (Some("UTC"), Some("Etc/UTC"))] {
            let xml = create_xml(&new_in(start, end), None).unwrap();
            assert!(!xml.contains("TimeZone"), "{start:?} {end:?}: {xml}");
        }
    }

    /// T4: an edge without a zone beside one with a zone is Exchange's own
    /// `UTC`; a server that does not list it gives that edge the other's.
    #[test]
    fn an_edge_without_a_zone_beside_one_goes_out_as_utc() {
        let ids = |start: Option<&str>, end: Option<&str>, server: Option<&ServerTimeZones>| {
            written_ids(&create_xml(&new_in(start, end), server).unwrap())
        };
        assert_eq!(
            ids(Some("Europe/Berlin"), None, None),
            named(Some(W_EUROPE), Some("UTC"))
        );
        assert_eq!(
            ids(None, Some("America/New_York"), None),
            named(Some("UTC"), Some(EASTERN))
        );
        assert_eq!(
            ids(Some("Europe/Berlin"), None, Some(&without_utc())),
            named(Some(W_EUROPE), Some(W_EUROPE))
        );
        assert_eq!(
            ids(None, Some("America/New_York"), Some(&without_utc())),
            named(Some(EASTERN), Some(EASTERN))
        );
        // A series repeats on its start's zone: without `UTC` on the server,
        // one without a zone there is refused.
        match create_xml(
            &new_series_in(None, Some("America/New_York")),
            Some(&without_utc()),
        ) {
            Err(EwsError::Protocol(message)) => assert_eq!(
                message,
                cal_core::WriteRefusal::SeriesZoneNotStorable.message("UTC not-on-server")
            ),
            other => panic!("{other:?}"),
        }
    }

    /// F3: a zone Exchange cannot store falls away from a single, and the
    /// create goes ahead.
    #[test]
    fn a_single_drops_a_zone_exchange_cannot_store() {
        let troll = create_xml(
            &new_in(Some("Antarctica/Troll"), Some("Antarctica/Troll")),
            None,
        )
        .unwrap();
        assert!(!troll.contains("TimeZone"), "{troll}");
        let server = ServerTimeZones::new([W_EUROPE, "UTC"]);
        let tokyo = create_xml(
            &new_in(Some("Europe/Berlin"), Some("Asia/Tokyo")),
            Some(&server),
        )
        .unwrap();
        assert_eq!(written_ids(&tokyo), named(Some(W_EUROPE), Some("UTC")));
    }

    /// 3d, D4: a series whose end is in a zone Exchange cannot store is
    /// refused by name, as one whose start is (98a).
    #[test]
    fn a_series_end_exchange_cannot_store_refuses_the_create() {
        let server = ServerTimeZones::new([W_EUROPE, "UTC"]);
        for (start, end, server, detail) in [
            (
                "Europe/Berlin",
                "Asia/Tokyo",
                Some(&server),
                "Asia/Tokyo not-on-server",
            ),
            (
                "Europe/Berlin",
                "Antarctica/Troll",
                None,
                "Antarctica/Troll no-windows-zone",
            ),
            (
                "Antarctica/Troll",
                "Europe/Berlin",
                None,
                "Antarctica/Troll no-windows-zone",
            ),
        ] {
            match create_xml(&new_series_in(Some(start), Some(end)), server) {
                Err(EwsError::Protocol(message)) => assert_eq!(
                    message,
                    cal_core::WriteRefusal::SeriesZoneNotStorable.message(detail),
                    "{start} {end}"
                ),
                other => panic!("{start} {end}: {other:?}"),
            }
        }
        // Its own zones at both edges go out as they are.
        let flight = create_xml(
            &new_series_in(Some("Europe/Berlin"), Some("America/New_York")),
            None,
        )
        .unwrap();
        assert_eq!(written_ids(&flight), named(Some(W_EUROPE), Some(EASTERN)));
    }

    // ---- Updates.

    fn single_in(start: Option<&str>, end: Option<&str>) -> Event {
        Event {
            tzid: start.map(str::to_string),
            end_tzid: end.map(str::to_string),
            ..saved_single("Call")
        }
    }

    fn series_in(start: Option<&str>, end: Option<&str>) -> Event {
        Event {
            end_tzid: end.map(str::to_string),
            ..zoned_master(start)
        }
    }

    fn proven(edit: Event, before: &Event) -> Event {
        let keep_fields = cal_core::event_diff::kept_fields(&edit, Some(before), true);
        let (clear_zone, clear_end_zone) = cal_core::event_diff::clears_zones(&edit, Some(before));
        Event {
            keep_fields,
            clear_zone,
            clear_end_zone,
            ..edit
        }
    }

    fn moved(event: &Event) -> Event {
        Event {
            start: event.start + chrono::Duration::hours(1),
            end: event.end + chrono::Duration::hours(1),
            ..event.clone()
        }
    }

    fn plan_of(
        edit: &Event,
        before: &Event,
        stored: &StoredZones,
        server: Option<&ServerTimeZones>,
        target: EventIdKind,
    ) -> EwsResult<UpdatePlan> {
        plan_update_in(
            edit,
            Some(before),
            stored,
            server,
            target,
            &crate::test_zone("Europe/Berlin"),
        )
    }

    fn uris_of(plan: &UpdatePlan) -> Vec<String> {
        field_uris(&plan.set)
            .into_iter()
            .chain(field_uris(&plan.del))
            .collect()
    }

    fn zone_ids(plan: &UpdatePlan) -> (Option<String>, Option<String>) {
        written_ids(&plan.set)
    }

    const ZONES_THEN_SLOT: [&str; 5] = [
        "calendar:StartTimeZone",
        "calendar:EndTimeZone",
        "calendar:Start",
        "calendar:End",
        "calendar:IsAllDayEvent",
    ];

    fn berlin_and(end: Option<DayZone>) -> StoredZones {
        StoredZones {
            start: Some(DayZone::Tz(crate::test_zone("Europe/Berlin"))),
            end,
            end_borrowed: false,
        }
    }

    /// 240 for a single: a zone given to it goes first, and the slot it
    /// already has follows it onto the new clock.
    #[test]
    fn a_single_given_a_zone_writes_the_zone_then_the_slot() {
        let before = single_in(None, None);
        let edit = proven(
            single_in(Some("Europe/Berlin"), Some("Europe/Berlin")),
            &before,
        );
        let plan = plan_of(
            &edit,
            &before,
            &StoredZones::utc(),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{}", plan.set);
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(W_EUROPE)));
        assert!(
            plan.set.contains(&format_ews_datetime(before.start)),
            "{}",
            plan.set
        );
    }

    #[test]
    fn a_flight_writes_each_edge_on_its_own_clock() {
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(
            single_in(Some("Europe/Berlin"), Some("America/New_York")),
            &before,
        );
        let plan = plan_of(&edit, &before, &w_europe_zones(), None, EventIdKind::Single).unwrap();
        assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{}", plan.set);
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(EASTERN)));
    }

    /// 99a for a single, on the host's proof (3d, D1): Exchange's own `UTC`
    /// at both edges first, then the slot on it.
    #[test]
    fn a_proven_removal_writes_utc_first_then_the_slot() {
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(single_in(None, None), &before);
        assert!(edit.clear_zone && edit.clear_end_zone);
        let plan = plan_of(&edit, &before, &w_europe_zones(), None, EventIdKind::Single).unwrap();
        assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{}", plan.set);
        assert_eq!(zone_ids(&plan), named(Some("UTC"), Some("UTC")));
        // One edge alone.
        let end_only = proven(single_in(Some("Europe/Berlin"), None), &before);
        let plan = plan_of(
            &end_only,
            &before,
            &w_europe_zones(),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some("UTC")));
    }

    /// 3d, D1: without the host's proof a missing zone is no removal, and
    /// Exchange keeps the zone it holds.
    #[test]
    fn an_unproven_removal_keeps_the_servers_zone() {
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let retitled = Event {
            title: "Call, later".into(),
            ..single_in(None, None)
        };
        let plan = plan_of(
            &retitled,
            &before,
            &w_europe_zones(),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(uris_of(&plan), ["item:Subject"], "{}", plan.set);
        let plan = plan_of(
            &single_in(None, None),
            &before,
            &w_europe_zones(),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert!(plan.set.is_empty() && plan.del.is_empty(), "{}", plan.set);
    }

    /// Window W1 (3d, D2): a row read before the re-read names no zone, the
    /// server's copy does. A title-only save writes the title; a move writes
    /// the server's zones with its slot, as insurance (D3).
    #[test]
    fn a_save_from_a_row_read_before_the_re_read_writes_no_zone() {
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let row = single_in(None, None);
        let retitled = Event {
            title: "Call, later".into(),
            ..row.clone()
        };
        let plan = plan_of(
            &retitled,
            &before,
            &w_europe_zones(),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(uris_of(&plan), ["item:Subject"], "{}", plan.set);
        let plan = plan_of(
            &moved(&row),
            &before,
            &w_europe_zones(),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{}", plan.set);
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(W_EUROPE)));
    }

    /// 3d, D3: a moved single writes its zones again, the slot once.
    #[test]
    fn a_moved_single_writes_its_zones_again() {
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(moved(&before), &before);
        let plan = plan_of(&edit, &before, &w_europe_zones(), None, EventIdKind::Single).unwrap();
        assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{}", plan.set);
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(W_EUROPE)));
    }

    /// The insurance never writes over an edge Exchange stores in a form
    /// Aperio cannot name: here an end id it cannot read.
    #[test]
    fn a_moved_single_leaves_a_zone_aperio_cannot_name_alone() {
        let before = single_in(Some("Europe/Berlin"), None);
        let edit = proven(moved(&before), &before);
        let plan = plan_of(&edit, &before, &berlin_and(None), None, EventIdKind::Single).unwrap();
        assert_eq!(uris_of(&plan), SLOT, "{}", plan.set);
    }

    /// E11, P3: an occurrence, changed or not, writes no zone, whatever its
    /// copy carries.
    #[test]
    fn a_changed_occurrence_writes_no_zone() {
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        for kind in [EventIdKind::Exception, EventIdKind::Occurrence] {
            for edit in [
                moved(&single_in(None, None)),
                moved(&single_in(Some("Europe/Berlin"), Some("America/New_York"))),
            ] {
                let edit = proven(edit, &before);
                let plan = plan_of(&edit, &before, &w_europe_zones(), None, kind).unwrap();
                assert!(!plan.set.contains("TimeZone"), "{kind:?}: {}", plan.set);
            }
        }
    }

    /// 4e: a changed occurrence's row carries its series' zones, while the
    /// copy a write reads first (the exception's own item) carries none. That
    /// difference writes nothing: a retitle writes its title alone, a move
    /// its slot alone, also where Exchange defines the stored zone in full.
    #[test]
    fn a_changed_occurrence_row_with_its_series_zones_writes_only_what_changed() {
        let before = single_in(None, None);
        let row = single_in(Some("Europe/Berlin"), Some("America/New_York"));
        let retitled = Event {
            title: "Call, later".into(),
            ..row.clone()
        };
        for stored in [w_europe_zones(), defined_w_europe_zones()] {
            let plan = plan_of(
                &proven(retitled.clone(), &before),
                &before,
                &stored,
                None,
                EventIdKind::Exception,
            )
            .unwrap();
            assert_eq!(uris_of(&plan), ["item:Subject"], "{}", plan.set);
            let plan = plan_of(
                &proven(moved(&row), &before),
                &before,
                &stored,
                None,
                EventIdKind::Exception,
            )
            .unwrap();
            assert_eq!(uris_of(&plan), SLOT, "{}", plan.set);
        }
    }

    /// An end's zone alone: both zones, then the slot on the new clocks. A
    /// series does not ask first: the slot goes out at the instants it had,
    /// and Exchange keeps its changed and deleted occurrences (live round F7,
    /// B8, C1 to C3). Its start's zone is another matter (245, below in
    /// `each_save_says_what_it_rewrites_and_where_deleted_ones_stand`).
    #[test]
    fn an_end_zone_change_alone_writes_both_zones_then_the_slot() {
        let before = series_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(
            series_in(Some("Europe/Berlin"), Some("America/New_York")),
            &before,
        );
        let plan = plan_of(
            &edit,
            &before,
            &w_europe_zones(),
            None,
            EventIdKind::RecurringMaster,
        )
        .unwrap();
        assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{}", plan.set);
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(EASTERN)));
        assert_eq!(plan.rewrite, None);

        // Measured only for an end Exchange stores on a zone Aperio names
        // other than UTC: one it cannot name, only defines, or stores as
        // `UTC` (or under the 43b marker, which reads as UTC) still asks
        // first.
        for end in [
            None,
            defined_w_europe_zones().end,
            Some(DayZone::Tz(cal_core::Zone::UTC)),
        ] {
            let stored = StoredZones {
                end: end.clone(),
                ..w_europe_zones()
            };
            let plan =
                plan_of(&edit, &before, &stored, None, EventIdKind::RecurringMaster).unwrap();
            assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{end:?}: {}", plan.set);
            assert_eq!(plan.rewrite, Some(cal_core::SeriesRewrite::Zone), "{end:?}");
        }

        // A start Exchange only defines gets an id in place of its
        // definition when the end changes (279, unmeasured): still asks.
        let stored = StoredZones {
            end: Some(DayZone::Tz(crate::test_zone("Europe/Berlin"))),
            ..defined_w_europe_zones()
        };
        let plan = plan_of(&edit, &before, &stored, None, EventIdKind::RecurringMaster).unwrap();
        assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{}", plan.set);
        assert_eq!(plan.rewrite, Some(cal_core::SeriesRewrite::Zone));

        // Neither did a round start from an end under another of tzdata's
        // names for UTC, nor from an end with no zone of its own, read as
        // the start's.
        for stored in [
            StoredZones {
                end: Some(DayZone::Tz(crate::test_zone("Etc/UTC"))),
                ..w_europe_zones()
            },
            StoredZones {
                end: Some(DayZone::Tz(crate::test_zone("GMT"))),
                ..w_europe_zones()
            },
            StoredZones {
                end_borrowed: true,
                ..w_europe_zones()
            },
        ] {
            let plan =
                plan_of(&edit, &before, &stored, None, EventIdKind::RecurringMaster).unwrap();
            assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{stored:?}: {}", plan.set);
            assert_eq!(
                plan.rewrite,
                Some(cal_core::SeriesRewrite::Zone),
                "{stored:?}"
            );
        }

        // Nor from a start stored as UTC beside a named end.
        let before = series_in(None, Some("Europe/Berlin"));
        let edit = proven(series_in(None, Some("America/New_York")), &before);
        let stored = StoredZones {
            start: Some(DayZone::Tz(cal_core::Zone::UTC)),
            ..w_europe_zones()
        };
        let plan = plan_of(&edit, &before, &stored, None, EventIdKind::RecurringMaster).unwrap();
        assert_eq!(
            plan.rewrite,
            Some(cal_core::SeriesRewrite::Zone),
            "{}",
            plan.set
        );
    }

    /// Live round F7 (L-g, L-h): a zone written alone relabels the wall clock
    /// Exchange stores at its edge, and Exchange refuses a save that leaves
    /// the end before the start (`ErrorItemSavePropertyError`), judged on
    /// the saved state only. So wherever a pair goes out that moves either
    /// edge off the clock Exchange stores there, the slot follows the zones
    /// in the same update, whatever opened the pair. A pair that moves no
    /// clock may go alone: it relabels nothing (B1c, B9, B10).
    #[test]
    fn a_pair_that_moves_a_clock_always_brings_the_slot_after_it() {
        use EventIdKind::{RecurringMaster, Single};
        let (berlin, ny) = (Some("Europe/Berlin"), Some("America/New_York"));
        let single = single_in(berlin, berlin);
        let series = series_in(berlin, berlin);
        let count_change = |before: &Event| {
            let mut edit = before.clone();
            edit.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=7".into();
            edit
        };
        let utc_end = StoredZones {
            end: Some(DayZone::Tz(cal_core::Zone::UTC)),
            ..w_europe_zones()
        };
        let mut all_day = timed_series(
            "2026-11-01T23:00:00Z",
            "FREQ=DAILY;COUNT=3",
            "Europe/Berlin",
        );
        all_day.all_day = true;
        all_day.end = "2026-11-02T23:00:00Z".parse().unwrap();
        all_day.tzid = None;
        let mut timed = all_day.clone();
        timed.all_day = false;
        timed.start = "2026-11-01T23:30:00Z".parse().unwrap();
        timed.end = "2026-11-02T00:30:00Z".parse().unwrap();
        timed.tzid = berlin.map(str::to_string);
        let without_utc = ServerTimeZones::new([W_EUROPE]);
        let storable = ServerTimeZones::new([W_EUROPE, "UTC"]);
        // (case, edit, server copy, stored zones, server list, target, whether
        // the pair must move a clock: None where either is allowed).
        let cases: Vec<(
            &str,
            Event,
            Event,
            StoredZones,
            Option<&ServerTimeZones>,
            _,
            _,
        )> = vec![
            (
                "zone given",
                single.clone(),
                single_in(None, None),
                StoredZones::utc(),
                None,
                Single,
                Some(true),
            ),
            (
                "flight",
                single_in(berlin, ny),
                single.clone(),
                w_europe_zones(),
                None,
                Single,
                Some(true),
            ),
            (
                "removed",
                single_in(None, None),
                single.clone(),
                w_europe_zones(),
                None,
                Single,
                Some(true),
            ),
            (
                "end removed",
                single_in(berlin, None),
                single.clone(),
                w_europe_zones(),
                None,
                Single,
                Some(true),
            ),
            (
                "removed, no UTC listed",
                single_in(None, None),
                single.clone(),
                w_europe_zones(),
                Some(&without_utc),
                Single,
                None,
            ),
            (
                "end not storable",
                single_in(berlin, Some("Asia/Tokyo")),
                single.clone(),
                w_europe_zones(),
                Some(&storable),
                Single,
                None,
            ),
            (
                "moved",
                moved(&single),
                single.clone(),
                w_europe_zones(),
                None,
                Single,
                Some(false),
            ),
            (
                "moved, end unreadable",
                moved(&single_in(berlin, None)),
                single_in(berlin, None),
                berlin_and(None),
                None,
                Single,
                None,
            ),
            (
                "series end zone",
                series_in(berlin, ny),
                series.clone(),
                w_europe_zones(),
                None,
                RecurringMaster,
                Some(true),
            ),
            (
                "series count, stored end UTC",
                count_change(&series),
                series.clone(),
                utc_end,
                None,
                RecurringMaster,
                Some(true),
            ),
            (
                "series count",
                count_change(&series),
                series.clone(),
                w_europe_zones(),
                None,
                RecurringMaster,
                Some(false),
            ),
            (
                "series count, defined",
                count_change(&series),
                series.clone(),
                defined_w_europe_zones(),
                None,
                RecurringMaster,
                None,
            ),
            (
                "all-day series given a time",
                timed,
                all_day,
                StoredZones::utc(),
                None,
                RecurringMaster,
                Some(true),
            ),
        ];
        for (case, edit, before, stored, server, kind, must_move) in cases {
            let edit = proven(edit, &before);
            let plan = plan_of(&edit, &before, &stored, server, kind).unwrap();
            let uris = uris_of(&plan);
            let last_zone = uris.iter().rposition(|u| u.ends_with("TimeZone"));
            let (start_id, end_id) = zone_ids(&plan);
            let moves = last_zone.is_some()
                && (boundary_zone(start_id.as_deref(), None) != stored.start
                    || boundary_zone(end_id.as_deref(), None) != stored.end);
            if let Some(must_move) = must_move {
                assert_eq!(moves, must_move, "{case}: {uris:?}");
            }
            if let (true, Some(last_zone)) = (moves, last_zone) {
                let after = &uris[last_zone + 1..];
                assert!(
                    after.iter().any(|u| u == "calendar:Start")
                        && after.iter().any(|u| u == "calendar:End"),
                    "{case}: {uris:?}"
                );
            }
        }
    }

    /// A series whose end Exchange stores in `UTC` keeps it: a count change
    /// writes both zones as they are and the rule, but no slot, so nothing
    /// asks. Before 3d, the start's zone went on both edges and moved the end.
    #[test]
    fn a_series_keeps_its_own_utc_end_on_a_count_change() {
        let mut before = series_in(Some("Europe/Berlin"), None);
        before.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=4".into();
        let mut edit = before.clone();
        edit.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=5".into();
        let edit = proven(edit, &before);
        let plan = plan_of(
            &edit,
            &before,
            &berlin_and(Some(DayZone::Tz(cal_core::Zone::UTC))),
            None,
            EventIdKind::RecurringMaster,
        )
        .unwrap();
        assert_eq!(
            uris_of(&plan),
            [
                "calendar:StartTimeZone",
                "calendar:EndTimeZone",
                "calendar:Recurrence"
            ],
            "{}",
            plan.set
        );
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some("UTC")));
        assert_eq!(plan.rewrite, None);
    }

    /// F3 on an update: a single edge Exchange cannot store keeps the
    /// server's zone, and the save goes ahead.
    #[test]
    fn a_single_edge_exchange_cannot_store_keeps_the_servers_zone() {
        let server = ServerTimeZones::new([W_EUROPE, "UTC"]);
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(
            single_in(Some("Europe/Berlin"), Some("Asia/Tokyo")),
            &before,
        );
        let plan = plan_of(
            &edit,
            &before,
            &w_europe_zones(),
            Some(&server),
            EventIdKind::Single,
        )
        .unwrap();
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
        // Beside a start that does change, the end keeps the server's.
        let edit = proven(
            single_in(Some("America/New_York"), Some("Asia/Tokyo")),
            &before,
        );
        let server = ServerTimeZones::new([W_EUROPE, EASTERN, "UTC"]);
        let plan = plan_of(
            &edit,
            &before,
            &w_europe_zones(),
            Some(&server),
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(zone_ids(&plan), named(Some(EASTERN), Some(W_EUROPE)));
    }

    /// 3d, D4 on an update: a series' end Exchange cannot store refuses the
    /// save by name, unless the server already holds it there.
    #[test]
    fn a_series_end_exchange_cannot_store_refuses_the_update() {
        let server = ServerTimeZones::new([W_EUROPE, "UTC"]);
        let before = series_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(
            series_in(Some("Europe/Berlin"), Some("Asia/Tokyo")),
            &before,
        );
        match plan_of(
            &edit,
            &before,
            &w_europe_zones(),
            Some(&server),
            EventIdKind::RecurringMaster,
        ) {
            Err(EwsError::Protocol(message)) => assert_eq!(
                message,
                cal_core::WriteRefusal::SeriesZoneNotStorable.message("Asia/Tokyo not-on-server")
            ),
            other => panic!("{other:?}"),
        }
        let held = series_in(Some("Europe/Berlin"), Some("Asia/Tokyo"));
        let edit = proven(moved(&held), &held);
        let plan = plan_of(
            &edit,
            &held,
            &berlin_and(Some(DayZone::Tz(crate::test_zone("Asia/Tokyo")))),
            Some(&server),
            EventIdKind::RecurringMaster,
        )
        .unwrap();
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
    }

    /// A proven removal on a server without `UTC`: the edges keep the
    /// server's zones, so nothing changes and nothing is refused.
    #[test]
    fn a_single_removal_on_a_server_without_utc_keeps_its_zone() {
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(single_in(None, None), &before);
        let plan = plan_of(
            &edit,
            &before,
            &w_europe_zones(),
            Some(&without_utc()),
            EventIdKind::Single,
        )
        .unwrap();
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
    }

    /// 279 for a single: a zone Exchange defines in full stays while the
    /// clock stays.
    #[test]
    fn a_single_in_a_custom_zone_keeps_its_definition_while_the_clock_stays() {
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(moved(&before), &before);
        let plan = plan_of(
            &edit,
            &before,
            &defined_w_europe_zones(),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(uris_of(&plan), SLOT, "{}", plan.set);
    }

    /// 279 at each edge: a defined start beside a named end on another clock
    /// keeps both.
    #[test]
    fn a_defined_start_beside_a_named_end_keeps_both() {
        let before = series_in(Some("Europe/Berlin"), Some("America/New_York"));
        let stored = StoredZones {
            end: Some(DayZone::Tz(crate::test_zone("America/New_York"))),
            ..defined_w_europe_zones()
        };
        let edit = proven(moved(&before), &before);
        let plan = plan_of(&edit, &before, &stored, None, EventIdKind::RecurringMaster).unwrap();
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
    }

    /// 3d: without the server's copy a zone goes only on the host's proof
    /// (D1), as `UTC`. An edge the edit leaves without a zone, unproven, is
    /// unknown, and no pair goes out. A title saved blind on the host's proof
    /// writes the title alone (106).
    #[test]
    fn a_blind_single_takes_a_zone_away_only_on_proof() {
        let blind = |edit: &Event| {
            plan_update_in(
                edit,
                None,
                &StoredZones::default(),
                None,
                EventIdKind::Single,
                &crate::test_zone("Europe/Berlin"),
            )
            .unwrap()
        };
        let start_only = moved(&single_in(Some("Europe/Berlin"), None));
        let plan = blind(&start_only);
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
        let both = moved(&single_in(Some("Europe/Berlin"), Some("Europe/Berlin")));
        assert_eq!(
            zone_ids(&blind(&both)),
            named(Some(W_EUROPE), Some(W_EUROPE))
        );
        let cleared = Event {
            clear_end_zone: true,
            ..start_only
        };
        assert_eq!(
            zone_ids(&blind(&cleared)),
            named(Some(W_EUROPE), Some("UTC"))
        );
        let both_cleared = Event {
            clear_zone: true,
            clear_end_zone: true,
            ..moved(&single_in(None, None))
        };
        assert_eq!(
            zone_ids(&blind(&both_cleared)),
            named(Some("UTC"), Some("UTC"))
        );
        let opened = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let retitled = proven(
            Event {
                title: "Call, later".into(),
                ..opened.clone()
            },
            &opened,
        );
        assert_eq!(uris_of(&blind(&retitled)), ["item:Subject"]);
    }

    /// A race: another device moved the series to Tokyo after this edit was
    /// opened in Berlin, and the edit changes only the count. The rule takes
    /// the edit's start zone with it; the end comes from the same copy, so the
    /// pair is never Berlin beside Tokyo.
    #[test]
    fn a_rule_change_never_mixes_two_copies_zones() {
        let opened = series_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let server = series_in(Some("Asia/Tokyo"), Some("Asia/Tokyo"));
        let mut edit = opened.clone();
        edit.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=5".into();
        let edit = proven(edit, &opened);
        let tokyo = DayZone::Tz(crate::test_zone("Asia/Tokyo"));
        let stored = StoredZones {
            start: Some(tokyo.clone()),
            end: Some(tokyo),
            end_borrowed: false,
        };
        let plan = plan_of(&edit, &server, &stored, None, EventIdKind::RecurringMaster).unwrap();
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(W_EUROPE)));
    }

    /// W1 narrowed: a row read before READ_RULE 9 gives the series the
    /// start's zone at both edges, while Outlook stores its own end. Beside
    /// the server's own start, a rule change keeps that end, and a repeat
    /// removal writes no zone.
    #[test]
    fn a_rule_change_keeps_the_servers_end_beside_the_same_start() {
        let opened = series_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let server = series_in(Some("Europe/Berlin"), Some("America/New_York"));
        let stored = berlin_and(Some(DayZone::Tz(crate::test_zone("America/New_York"))));
        let mut count = opened.clone();
        count.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=5".into();
        let count = proven(count, &opened);
        let plan = plan_of(&count, &server, &stored, None, EventIdKind::RecurringMaster).unwrap();
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(EASTERN)));
        let single = proven(
            Event {
                recurrence: None,
                ..opened.clone()
            },
            &opened,
        );
        let plan = plan_of(
            &single,
            &server,
            &stored,
            None,
            EventIdKind::RecurringMaster,
        )
        .unwrap();
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
    }

    /// D5 for the zones Exchange stores: an end with the start's id but no
    /// definition of its own runs the start's clock, so a change at the end
    /// alone goes out.
    #[test]
    fn a_custom_end_without_its_definition_is_stored_on_the_starts_clock() {
        let item = custom_item(
            Some(crate::zone_definition::tests::w_europe()),
            Some("Customized Time Zone"),
            None,
        );
        let stored = StoredZones::of(&item);
        assert!(matches!(stored.end, Some(DayZone::Rules(_))), "{stored:?}");
        assert_eq!(stored.end, stored.start);
        let before = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        let edit = proven(
            single_in(Some("Europe/Berlin"), Some("America/New_York")),
            &before,
        );
        let plan = plan_of(&edit, &before, &stored, None, EventIdKind::Single).unwrap();
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(EASTERN)));
        // Another id without a definition stays unknown.
        let kamchatka = custom_item(
            Some(crate::zone_definition::tests::w_europe()),
            Some("Kamchatka Standard Time"),
            None,
        );
        assert_eq!(StoredZones::of(&kamchatka).end, None);
    }

    /// Beside a start Exchange defines in full, an end it stores in a form
    /// nobody can read keeps the definition only while the update leaves
    /// that end alone: a series' rule change writes no zone (245), and an
    /// end the user changed goes out.
    #[test]
    fn an_unreadable_end_keeps_the_definition_only_while_left_alone() {
        let kamchatka = custom_item(
            Some(crate::zone_definition::tests::w_europe()),
            Some("Kamchatka Standard Time"),
            None,
        );
        let stored = StoredZones::of(&kamchatka);
        assert_eq!(stored.end, None);
        let before = single_in(Some("Europe/Berlin"), None);
        let edit = proven(
            single_in(Some("Europe/Berlin"), Some("America/New_York")),
            &before,
        );
        let plan = plan_of(&edit, &before, &stored, None, EventIdKind::Single).unwrap();
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some(EASTERN)));
        let series = series_in(Some("Europe/Berlin"), None);
        let mut count = series.clone();
        count.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=5".into();
        let count = proven(count, &series);
        let plan = plan_of(&count, &series, &stored, None, EventIdKind::RecurringMaster).unwrap();
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
        assert_eq!(uris_of(&plan), ["calendar:Recurrence"], "{}", plan.set);
    }

    /// A blank end id without a definition is the start's zone, as the
    /// reader reads it, beside a named start and beside a defined one.
    #[test]
    fn a_blank_end_id_is_stored_on_the_starts_zone() {
        let named_start = ParsedItem {
            start_time_zone: Some("W. Europe Standard Time".into()),
            end_time_zone: Some(String::new()),
            ..ParsedItem::default()
        };
        let stored = StoredZones::of(&named_start);
        assert!(stored.end.is_some(), "{stored:?}");
        assert_eq!(stored.end, stored.start);
        let defined = custom_item(
            Some(crate::zone_definition::tests::w_europe()),
            Some(" "),
            None,
        );
        let stored = StoredZones::of(&defined);
        assert!(matches!(stored.end, Some(DayZone::Rules(_))), "{stored:?}");
        assert_eq!(stored.end, stored.start);
    }

    /// F3 beside an end the server stores as `UTC`: the start's change goes
    /// out, the end stays `UTC`.
    #[test]
    fn an_unstorable_edge_beside_a_utc_end_keeps_utc_there() {
        let before = single_in(Some("Europe/Berlin"), None);
        let edit = proven(
            single_in(Some("America/New_York"), Some("Antarctica/Troll")),
            &before,
        );
        let plan = plan_of(
            &edit,
            &before,
            &berlin_and(Some(DayZone::Tz(cal_core::Zone::UTC))),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(zone_ids(&plan), named(Some(EASTERN), Some("UTC")));
        // An end stored in a form Aperio cannot name keeps the pair as it is.
        let plan = plan_of(&edit, &before, &berlin_and(None), None, EventIdKind::Single).unwrap();
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
    }

    /// T4 beside an edge the server holds without a zone: a start moved to
    /// another zone, without any proof, writes `UTC` at that end.
    #[test]
    fn a_zone_change_beside_an_edge_without_one_writes_utc_there() {
        let before = single_in(Some("Europe/Berlin"), None);
        let edit = single_in(Some("America/New_York"), None);
        let plan = plan_of(
            &edit,
            &before,
            &berlin_and(Some(DayZone::Tz(cal_core::Zone::UTC))),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(zone_ids(&plan), named(Some(EASTERN), Some("UTC")));
    }

    /// D3 over an end Exchange stores as `UTC`: the insurance writes it again
    /// with the start's zone.
    #[test]
    fn a_moved_single_with_a_utc_end_writes_its_zones_again() {
        let before = single_in(Some("Europe/Berlin"), None);
        let edit = proven(moved(&before), &before);
        let plan = plan_of(
            &edit,
            &before,
            &berlin_and(Some(DayZone::Tz(cal_core::Zone::UTC))),
            None,
            EventIdKind::Single,
        )
        .unwrap();
        assert_eq!(uris_of(&plan), ZONES_THEN_SLOT, "{}", plan.set);
        assert_eq!(zone_ids(&plan), named(Some(W_EUROPE), Some("UTC")));
    }

    /// A proven end removal on a server without `UTC`: the end keeps the zone
    /// the server holds there, not the start's, so nothing changes.
    #[test]
    fn an_end_removal_on_a_server_without_utc_keeps_the_servers_end() {
        let before = single_in(Some("Europe/Berlin"), Some("America/New_York"));
        let edit = proven(single_in(Some("Europe/Berlin"), None), &before);
        assert!(edit.clear_end_zone);
        let plan = plan_of(
            &edit,
            &before,
            &berlin_and(Some(DayZone::Tz(crate::test_zone("America/New_York")))),
            Some(&without_utc()),
            EventIdKind::Single,
        )
        .unwrap();
        assert!(!plan.set.contains("TimeZone"), "{}", plan.set);
    }
}
