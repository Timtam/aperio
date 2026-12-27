//! Range-bounded event read via CalDAV `REPORT calendar-query`
//! (RFC 4791 §7.8.1).
//!
//! Given an absolute calendar URL + a UTC date range, send a
//! `calendar-query` REPORT that asks the server to return every
//! VEVENT inside the window plus its ETag. The server may include
//! recurring masters whose RRULE has occurrences in the range — we
//! pass those through as-is so the rrule.js expansion on the
//! frontend can do its job.
//!
//! Tasks (VTODO) go through a separate path in 6b.3 since they have
//! a different component name on the filter side and a different
//! ID/etag tracking concern (completed_at vs start_utc).

use cal_core::series_cut::LastSlot;
use cal_core::{AttendeeStatus, DateRange, Event, NewEvent};
use chrono::{DateTime, Datelike, Utc};
use reqwest::{
    header::{HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE, ETAG, IF_MATCH, IF_NONE_MATCH},
    Client, Method, StatusCode,
};
use url::Url;
use uuid::Uuid;

use crate::auth::auth_header;
use crate::config::Credentials;
use crate::error::{CaldavError, CaldavResult};
use crate::http::SendRetrying;
use crate::ical_raw::{
    component_lines, component_ranges, fold, insert_after_head, insert_before_end, line_ending,
    unfold, with_missing_vtimezones, without_ranges,
};
use crate::identity::OwnIdentity;
use crate::mapping::{
    decode_event_id, dtstart_form, event_to_ical_preserving, format_utc_compact,
    mint_recurrence_id, new_event_to_ical, override_recurrence_id, override_to_vevent,
    parse_calendar_data_as, parse_calendar_data_on, same_calendar_user, series_years,
    strip_mailto_scheme, with_definitions_spanning, PriorAlarms, SlotForm, SlotRefusal,
};
use crate::scheduling::{
    apply_to_block, attendee_copy, attendee_line, invitees_of, plan_block,
    unscheduled_attendee_line, PeopleChange, WriteCtx,
};
use crate::xml::{parse_multistatus, ResponseEntry};
use crate::zone_definitions::ZoneDefinitions;
use cal_core::attendee::same_address;
use cal_core::event_diff::changed_fields;
use cal_core::invitation::{reply_only_verdict, ReplyOnlyVerdict};
use cal_core::{Reminder, ReminderKind, WriteRefusal};
use std::ops::{Range, RangeInclusive};

/// The `calendar-query` REPORT for every event in `range` of the calendar
/// collection at `calendar_url`: one entry per resource, with its href, ETag
/// and calendar-data. [`events_from_entries`] maps them; the adapter first
/// looks whether any of them names an ORGANIZER, because only then does it
/// need the account's own addresses.
pub async fn report_events(
    client: &Client,
    calendar_url: &Url,
    range: DateRange,
    credentials: &Credentials,
) -> CaldavResult<Vec<ResponseEntry>> {
    let body = build_calendar_query(range.start, range.end);
    let method = Method::from_bytes(b"REPORT").expect("REPORT");
    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    // Depth 1: scan the immediate children of the calendar collection.
    headers.insert(
        HeaderName::from_static("depth"),
        HeaderValue::from_static("1"),
    );
    let response = client
        .request(method, calendar_url.clone())
        .headers(headers)
        .body(body)
        .send_retrying()
        .await?;
    let status = response.status();
    if status != StatusCode::from_u16(207).unwrap() && !status.is_success() {
        return Err(crate::http::read_failure(response).await);
    }
    let text = response.text().await?;
    parse_multistatus(&text)
}

/// The events of REPORT or multiget `entries`, for the account `own` on the
/// device zone `device` (`mapping::parse_calendar_data_on`), one per VEVENT,
/// each with the `calendar_id` stamped to `calendar_id` and the server's ETag
/// so the write layer can use If-Match.
pub fn events_from_entries(
    entries: Vec<ResponseEntry>,
    calendar_id: &str,
    own: &OwnIdentity,
    device: Option<&str>,
) -> CaldavResult<Vec<Event>> {
    let mut out = Vec::new();
    for entry in entries {
        let Some(ical) = entry.calendar_data else {
            continue;
        };
        let mut events =
            parse_calendar_data_on(&ical, calendar_id, Some(&entry.href), own, device)?;
        if let Some(etag) = entry.etag {
            for ev in &mut events {
                ev.etag = Some(etag.clone());
            }
        }
        out.extend(events);
    }
    Ok(out)
}

fn build_calendar_query(start: DateTime<Utc>, end: DateTime<Utc>) -> String {
    // RFC 4791 §9.9 formats time-range bounds as UTC compact
    // YYYYMMDDTHHMMSSZ. icalendar's own formatter uses the same
    // pattern; we hand-format here to keep events.rs free of the
    // icalendar dependency.
    let fmt = |dt: DateTime<Utc>| dt.format("%Y%m%dT%H%M%SZ").to_string();
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data/>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="VEVENT">
        <c:time-range start="{}" end="{}"/>
      </c:comp-filter>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#,
        fmt(start),
        fmt(end),
    )
}

/// Create a new event on the server.
///
/// PUTs the iCal body to `<calendar_url>/<uid>.ics`, the UID made of the
/// event's key ([`NewEvent::key`]) where it has one. `If-None-Match: *`
/// makes the server reject the request (412) when a resource at that path
/// already exists: an earlier try of the same creation, or a copy of this very
/// request, made it, and nothing is written twice. There, and where no answer
/// says whether it was made, the resource is asked for
/// ([`stands_after_all`]). The returned [`Event`]
/// carries the newly assigned UID and, where the server returned one, the
/// freshly minted ETag.
///
/// A new event becomes a meeting only on a server that schedules, when the
/// user notifies and someone other than the account is invited: then it
/// names the account as its ORGANIZER and every invitee in a row, and the
/// server sends the invitations. Otherwise it is a plain appointment. The
/// event returned names the invitees that were written, and nobody else.
///
/// A series brings the occurrences changed on their own in the same PUT
/// (`with_changed_occurrences`): the resource stands with all of them or not
/// at all.
pub async fn create_event(
    client: &Client,
    calendar_url: &Url,
    mut event: NewEvent,
    credentials: &Credentials,
    ctx: &WriteCtx,
) -> CaldavResult<Event> {
    // The host withholds a colour from a calendar that stores none, but one
    // from elsewhere (a move into iCloud) must never reach a COLOR-bearing
    // PUT, in the series or in an occurrence it brings.
    if !ctx.writes_color {
        event.color_hex = None;
        for row in &mut event.changed_occurrences {
            row.color_hex = None;
        }
    }
    // An imported appointment keeps its file's UID (I4); every other create
    // mints one. A UID that is not a plain slug — a `/` some servers refuse
    // encoded in a path — names a fresh resource instead.
    let given = event
        .uid_to_keep
        .as_deref()
        .map(str::trim)
        .filter(|uid| !uid.is_empty())
        .map(str::to_string);
    let uid = given
        .clone()
        .unwrap_or_else(|| minted_uid(event.key.as_deref()));
    let own_slug = given.as_deref().is_none_or(is_plain_slug);
    let resource = if own_slug {
        resource_url(calendar_url, &uid)?
    } else {
        resource_url(calendar_url, &Uuid::new_v4().to_string())?
    };
    let id = encode_event_id(&resource, &uid);
    let NewBody {
        body,
        written,
        organizer,
        someone_elses,
        by_file,
    } = new_event_body(&id, &event, ctx)?;

    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    headers.insert(IF_NONE_MATCH, HeaderValue::from_static("*"));

    // The replay `send_write` makes reuses the SAME UID: if the first PUT
    // secretly landed before the connection died, the replay answers 412
    // (`If-None-Match: *` on an existing resource) — and since nobody else can
    // own a freshly minted UUID, a 412 after a replay of one simply means "our
    // first attempt succeeded". That turns the worst-case duplicate into a
    // clean success. Any other failure of that replay is unsure
    // (`WriteAnswer::settled`): a 429 may be the server throttling a second
    // copy of what it already stored, and must never say nothing was made.
    let sent = client
        .put(resource.clone())
        .headers(headers)
        .body(body)
        .send_write()
        .await;
    // Whether Aperio named the resource itself: after a minted UID, or a
    // fresh `{uuid}.ics` for a kept UID that is no plain name. Nobody else
    // can own that resource (review round 17 of #128).
    let minted_resource = given.is_none() || !own_slug;
    let there_already = match &sent {
        Ok(answer) if answer.response.status() == StatusCode::PRECONDITION_FAILED => {
            Some(answer.replayed)
        }
        _ => None,
    };
    let etag = if there_already == Some(true) && minted_resource {
        // The first PUT landed; a 412 carries no ETag — the next read
        // refreshes it. Only for a resource Aperio named: one a kept UID names
        // may be the calendar's own copy of the appointment, refused as taken
        // below, replay or not.
        None
    } else if there_already.is_some() && !minted_resource {
        // The resource a kept UID names is there already, so the calendar
        // holds this appointment.
        return Err(CaldavError::Refused {
            class: cal_core::ErrorClass::Conflict,
            refusal: WriteRefusal::UidTaken,
            detail: uid,
        });
    } else {
        let written = match sent {
            Ok(answer) => match answer.settled(resource.as_str()).await {
                Ok(response) => check_write(response).await,
                Err(err) => Err(err),
            },
            Err(err) => Err(err),
        };
        match written {
            Ok(etag) => etag,
            Err(err) if minted_resource => {
                stands_after_all(client, &resource, credentials, err).await?;
                None
            }
            Err(err) => return Err(err),
        }
    };
    let now = Utc::now();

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
        pending: None,
        was: None,
        zones_read_only: false,
        organized_elsewhere: someone_elses,
        send_invitations: false,
        truncate_tail_overrides: false,
        accepts_exception_loss: false,
        occurrence_shift_minutes: None,
        deletions_not_restored: Vec::new(),
        deletions_left: Vec::new(),
        last_look_error: None,
        id,
        calendar_id: calendar_url.to_string(),
        title: event.title,
        description: event.description,
        location: event.location,
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        recurrence: event.recurrence,
        tzid: event.tzid,
        end_tzid: event.end_tzid,
        color_label: event.color_label,
        // Echo the native color we just wrote back to the caller so the
        // post-create event carries it without a refetch.
        color_hex: event.color_hex,
        reminders: event.reminders,
        sound: event.sound,
        attendees: written,
        created_at: now,
        updated_at: now,
        etag,
        organizer,
        attendee_responses: Vec::new(),
        // Freshly created by us — never a cancellation.
        cancelled: false,
        // A kept invitation tells the server to stay out (`SCHEDULE-AGENT`).
        scheduling_silenced: someone_elses,
        invites_by_file: by_file,
        ical_uid: Some(uid),
    })
}

/// Whether a new event stands though its PUT ended as `err`. Where that
/// leaves it open — the answer was lost, the server failed, or it says that
/// one is there (a 412) —, its resource, which nobody but Aperio names, is
/// asked for once. Not there, the create ends as `err`; not to be asked, it may
/// stand.
async fn stands_after_all(
    client: &Client,
    resource: &Url,
    credentials: &Credentials,
    err: CaldavError,
) -> CaldavResult<()> {
    let there_already = match &err {
        CaldavError::Http { status: 412, .. } => true,
        CaldavError::Network(_)
        | CaldavError::Http {
            status: 500..=599, ..
        } => false,
        _ => return Err(err),
    };
    match resource_stands(client, resource, credentials).await {
        Ok(true) => {
            tracing::info!("a create without a clear answer was saved: its resource stands");
            Ok(())
        }
        Ok(false) => Err(err),
        Err(asked) if there_already => Err(CaldavError::Network(format!(
            "the server says that '{resource}' is there, and it could not be read ({asked}); \
             it may have been saved"
        ))),
        Err(_) => Err(err),
    }
}

/// Whether `resource` is there. What answers without a calendar in it (a proxy's own
/// page) says neither.
async fn resource_stands(
    client: &Client,
    resource: &Url,
    credentials: &Credentials,
) -> CaldavResult<bool> {
    match get_resource(client, resource, credentials).await {
        Ok((body, _)) if body.contains("BEGIN:VCALENDAR") => Ok(true),
        Ok(_) => Err(CaldavError::Protocol(format!(
            "'{resource}' was answered with no calendar in it"
        ))),
        Err(CaldavError::Http {
            status: 404 | 410, ..
        }) => Ok(false),
        Err(err) => Err(err),
    }
}

/// The UID of a new event no file gave one: its key, or a UUID drawn here.
fn minted_uid(key: Option<&str>) -> String {
    let name = key
        .and_then(|key| Uuid::parse_str(key).ok())
        .unwrap_or_else(Uuid::new_v4);
    format!("{name}@aperio")
}

/// The id a new event goes by: the one its calendar gives it when it is read, so that
/// whatever is tied to it here stays with it.
fn encode_event_id(resource: &Url, uid: &str) -> String {
    format!("{}|{uid}", resource.path())
}

/// Under which id the event stands that [`create_event`] made under `key`,
/// the one it returns: its resource, asked for by its name. `None`: there is
/// none, never made or deleted since.
pub async fn created_event_id(
    client: &Client,
    calendar_url: &Url,
    key: &str,
    credentials: &Credentials,
) -> CaldavResult<Option<String>> {
    let uid = minted_uid(Some(key));
    let resource = resource_url(calendar_url, &uid)?;
    let stands = resource_stands(client, &resource, credentials).await?;
    Ok(stands.then(|| encode_event_id(&resource, &uid)))
}

/// A new event's resource and what it says about the meeting.
struct NewBody {
    body: String,
    /// The invitees it names.
    written: Vec<String>,
    /// Its organizer as Aperio shows it, when it is a meeting.
    organizer: Option<String>,
    /// It is a meeting someone else organizes, kept from a file (I6).
    someone_elses: bool,
    /// Its invitations go out as a file: the rows are written without an
    /// ORGANIZER (DESIGN-invitation-file.md).
    by_file: bool,
}

/// Whom a new event's resource names, decided once for the series and for each
/// changed occurrence it brings: blocks that name different organizers are a
/// resource Aperio refuses to write again (`one_organizer`).
enum People<'a> {
    /// Nobody: a plain appointment.
    Nobody,
    /// The guests, without an ORGANIZER: the user sends the invitations as a
    /// file, and iCloud mails an own meeting's attendees whatever
    /// SCHEDULE-AGENT says (DESIGN-invitation-file.md, M1).
    ByFile,
    /// The account as the ORGANIZER and its guests: the server invites them.
    Own(&'a str),
    /// Someone else's meeting, kept from a file (I6): their ORGANIZER with
    /// `SCHEDULE-AGENT=CLIENT` and the account's own row with
    /// `SCHEDULE-AGENT=NONE` (RFC 6638 §7.1), so the server tells nobody.
    /// iCloud told nobody even without them (live run 100518).
    Theirs(&'a str),
}

impl<'a> People<'a> {
    /// The account's own meeting names people only where the server schedules
    /// and the create asks it to tell them; one whose organizer is the account
    /// itself is the account's own, whatever [`NewEvent::keeps_invitation`]
    /// says.
    fn of(event: &'a NewEvent, own: &OwnIdentity, ctx: &'a WriteCtx) -> Self {
        if event.keeps_invitation {
            let organizer = event
                .organizer
                .as_deref()
                .map(|o| strip_mailto_scheme(o).unwrap_or(o).trim())
                .filter(|o| !o.is_empty() && !own.names(o, None));
            if let Some(organizer) = organizer {
                return Self::Theirs(organizer);
            }
        }
        // One changed occurrence alone can have a guest.
        let invites = std::iter::once(&event.attendees)
            .chain(event.changed_occurrences.iter().map(|row| &row.attendees))
            .any(|attendees| !invitees_of(attendees, own).is_empty());
        if !invites {
            return Self::Nobody;
        }
        if event.invites_by_file {
            return Self::ByFile;
        }
        match ctx.organizer_address.as_deref() {
            Some(organizer) if ctx.schedules && event.send_invitations => Self::Own(organizer),
            _ => Self::Nobody,
        }
    }

    /// The lines of one block whose invitees are `attendees`, and the invitees
    /// they name.
    fn lines(
        &self,
        attendees: &[String],
        own: &OwnIdentity,
        ctx: &WriteCtx,
        ending: &str,
    ) -> (String, Vec<String>) {
        let guests = |mut lines: String| {
            let invitees = invitees_of(attendees, own);
            for entry in &invitees {
                lines.push_str(&attendee_line(entry, ending));
            }
            (lines, invitees)
        };
        match self {
            Self::Nobody => (String::new(), Vec::new()),
            Self::ByFile => guests(String::new()),
            Self::Own(organizer) => guests(fold(&format!("ORGANIZER:{organizer}"), ending)),
            Self::Theirs(organizer) => {
                kept_invitation_lines(organizer, attendees, own, ctx, ending)
            }
        }
    }

    /// The organizer as Aperio shows it, when the event is a meeting.
    fn organizer(&self) -> Option<String> {
        match self {
            Self::Nobody | Self::ByFile => None,
            Self::Own(organizer) | Self::Theirs(organizer) => Some(
                strip_mailto_scheme(organizer)
                    .unwrap_or(organizer)
                    .trim()
                    .to_string(),
            ),
        }
    }
}

/// A new event's body, the invitees it names, and its organizer as Aperio
/// shows it when it is a meeting. A series comes with its changed occurrences
/// ([`with_changed_occurrences`]), in the one resource the PUT creates.
fn new_event_body(id: &str, event: &NewEvent, ctx: &WriteCtx) -> CaldavResult<NewBody> {
    let own = ctx.identity.clone().unwrap_or_default();
    let people = People::of(event, &own, ctx);
    let vcal = new_event_to_ical(decode_event_id(id).1, event);
    let ending = line_ending(&vcal);
    let (lines, written) = people.lines(&event.attendees, &own, ctx, ending);
    let body = with_changed_occurrences(splice_into_vevent(&vcal, &lines), id, event, |row| {
        people.lines(&row.attendees, &own, ctx, ending).0
    })?;
    Ok(NewBody {
        body: with_apples_silent_alarm(body, ctx),
        organizer: people.organizer(),
        someone_elses: matches!(people, People::Theirs(_)),
        by_file: matches!(people, People::ByFile) && !written.is_empty(),
        written,
    })
}

/// `series`, a new event's calendar, with one VEVENT for each changed
/// occurrence `event` brings ([`NewEvent::changed_occurrences`]), its people
/// lines from `people`; unchanged when it brings none. `id` is the new event's
/// own.
///
/// Each names its occurrence in the form of the series' own DTSTART
/// ([`recurrence_id_at`]). One that cannot be named refuses the create before
/// anything is sent: left out, it would be back at its usual time, and the
/// surface asked about none.
fn with_changed_occurrences(
    series: String,
    id: &str,
    event: &NewEvent,
    people: impl Fn(&Event) -> String,
) -> CaldavResult<String> {
    if event.changed_occurrences.is_empty() {
        return Ok(series);
    }
    let refused = |why: &str| CaldavError::refused(WriteRefusal::OccurrenceNotWritable, why);
    // The resource defines each zone once for all its blocks, so each
    // definition serves the years of every one of them.
    let own = series_years(event.start, event.recurrence.as_ref());
    let years = event
        .changed_occurrences
        .iter()
        .map(|row| row.start.year())
        .fold(own, |years, year| {
            (*years.start()).min(year)..=(*years.end()).max(year)
        });
    let series = with_definitions_spanning(&series, years.clone());
    let master = component_ranges(&series, "VEVENT")
        .into_iter()
        .next()
        .ok_or_else(|| refused("no-master"))?;
    let ending = line_ending(&series);
    let zones = ZoneDefinitions::from_body(&series);
    let (mut blocks, mut definitions) = (String::new(), String::new());
    for row in &event.changed_occurrences {
        let slot = cal_core::split_override_id(&row.id)
            .ok()
            .flatten()
            .map(|(_, slot)| slot)
            .ok_or_else(|| refused("no-slot"))?;
        let recurrence_id = recurrence_id_at(&series[master.clone()], slot, ending, &zones)
            .map_err(|why| refused(slot_refusal(&why)))?;
        let rendered = override_to_vevent(
            row,
            id,
            &recurrence_id,
            PriorAlarms::default(),
            years.clone(),
        );
        blocks.push_str(&insert_after_head(&rendered.vevent, &people(row)));
        definitions.push_str(&rendered.vtimezones);
    }
    Ok(with_missing_vtimezones(
        insert_before_end(&series, &blocks),
        &definitions,
    ))
}

/// Why a series' DTSTART cannot name an occurrence, as the log says it.
fn slot_refusal(why: &SlotRefusal) -> &'static str {
    match why {
        SlotRefusal::NoStart => "master-without-start",
        SlotRefusal::UnknownZone(_) => "unknown-zone",
        SlotRefusal::AmbiguousLocalTime => "ambiguous-local-time",
    }
}

/// [`People::lines`] for someone else's meeting: their ORGANIZER, the invitees
/// as the file has them, and the account among them — added when the file
/// named it under another address or not at all (Toni, 2026-10-26).
fn kept_invitation_lines(
    organizer: &str,
    attendees: &[String],
    own: &OwnIdentity,
    ctx: &WriteCtx,
    ending: &str,
) -> (String, Vec<String>) {
    let mut lines = fold(
        &format!("ORGANIZER;SCHEDULE-AGENT=CLIENT:mailto:{organizer}"),
        ending,
    );
    let mut written = Vec::new();
    let mut named_own = false;
    for entry in attendees {
        let address = cal_core::attendee::parse(entry).1;
        if address.trim().is_empty() || same_address(&address, organizer) {
            continue;
        }
        if own.names(&address, None) {
            named_own = true;
            lines.push_str(&unscheduled_attendee_line(entry, ending));
        } else {
            lines.push_str(&attendee_line(entry, ending));
        }
        written.push(entry.clone());
    }
    if !named_own {
        if let Some(own_address) = ctx
            .organizer_address
            .as_deref()
            .map(|a| strip_mailto_scheme(a).unwrap_or(a).trim())
            .filter(|a| !a.is_empty())
        {
            lines.push_str(&unscheduled_attendee_line(own_address, ending));
            written.push(own_address.to_string());
        }
    }
    (lines, written)
}

/// `vcal` with `lines` inserted at the head of its first VEVENT.
fn splice_into_vevent(vcal: &str, lines: &str) -> String {
    if lines.is_empty() {
        return vcal.to_string();
    }
    let Some(range) = component_ranges(vcal, "VEVENT").into_iter().next() else {
        return vcal.to_string();
    };
    format!(
        "{}{}{}",
        &vcal[..range.start],
        insert_after_head(&vcal[range.clone()], lines),
        &vcal[range.end..]
    )
}

/// Update an existing event.
///
/// Every update reads the server's copy of the resource first and writes the
/// whole resource back: the event rebuilt from core fields, with its alarms
/// kept ([`PriorAlarms`]) and its meeting lines carried through as the
/// server's own text (`crate::scheduling`), and every other component byte
/// for byte. A read that fails refuses the save: without the copy, the PUT
/// would drop what it cannot see, a meeting's guests above all. A save that
/// would change nothing the server stores is not sent: on a scheduling
/// server it would mail every guest.
///
/// If-Match carries the caller's ETag when there is one: the question is
/// whether anything changed since the user last saw it.
///
/// An override id (`{href}|{uid}::rid::{slot}`) writes that one occurrence
/// and nothing else, see `update_override`. "This and all following"
/// (`truncate_tail_overrides`) drops the overrides behind the series' new end.
/// A series made single ([`Event::clear_recurrence`], decision 280) drops
/// every override. A series moved onto another zone
/// ([`Event::occurrence_shift_minutes`], 95a) moves each override to its
/// occurrence's new slot, see `merge_with_overrides`.
pub async fn update_event(
    client: &Client,
    event: Event,
    credentials: &Credentials,
    ctx: &WriteCtx,
) -> CaldavResult<Event> {
    // First, and never falling through: the master path below would write the
    // occurrence over its whole series' resource.
    if let Some((series_id, slot)) =
        cal_core::split_override_id(&event.id).map_err(|e| CaldavError::Config(e.to_string()))?
    {
        let series_id = series_id.to_string();
        return update_override(client, event, &series_id, slot, credentials, ctx).await;
    }
    let goes = if event.clear_recurrence && event.recurrence.is_none() {
        // The repeat taken away (decision 280): every changed occurrence goes
        // with it, or it would stand beside the single as a ghost. Only on the
        // host's word, as a series whose rule Aperio cannot read arrives
        // without one too.
        Some(Overrides::All)
    } else if event.truncate_tail_overrides {
        // The end as the views read it, on the series' clock (101b, 116a): an
        // earlier end the cut kept, `…T235959Z` in New York at 20:00, keeps
        // the overrides of its last day; the UTC reading of the digits dropped
        // them.
        LastSlot::of(&event).map(Overrides::Behind)
    } else {
        None
    };
    update_master(client, event, goes, credentials, ctx).await
}

/// The changed occurrences that go with what a save takes from their series.
#[derive(Clone, Copy)]
enum Overrides {
    All,
    Behind(LastSlot),
}

impl Overrides {
    fn include(self, slot: DateTime<Utc>) -> bool {
        match self {
            Self::All => true,
            Self::Behind(last) => last.is_before(slot),
        }
    }
}

/// Write a single event or a series master back into its resource; see
/// [`update_event`]. The overrides in `goes` are dropped.
async fn update_master(
    client: &Client,
    event: Event,
    goes: Option<Overrides>,
    credentials: &Credentials,
    ctx: &WriteCtx,
) -> CaldavResult<Event> {
    let cal_url = Url::parse(&event.calendar_id)
        .map_err(|e| CaldavError::Config(format!("event.calendar_id is not a URL: {e}")))?;
    let resource = resource_url_for_event(&cal_url, &event.id)?;
    let (body, server_etag) = get_resource(client, &resource, credentials).await?;
    // Nothing is written, and the caller must know it for certain: splitting a
    // series takes its new part back only after a refusal like this one
    // (decision 144), so it travels as one, not as a protocol error.
    let refused = |token: &str, why: &str| {
        tracing::warn!(event_id = %event.id, why, "refusing to write the event; nothing was saved");
        CaldavError::refused(WriteRefusal::UnsafeToWrite, token)
    };
    let own = ctx.identity.clone().unwrap_or_default();
    let blocks = vevent_blocks(&body, cal_url.as_str(), &own).ok_or_else(|| {
        refused(
            "unreadable-blocks",
            "its resource cannot be read block by block",
        )
    })?;
    let (_, uid) = decode_event_id(&event.id);
    let master = blocks
        .iter()
        .find(|b| {
            override_recurrence_id(&b.event.id).is_none() && decode_event_id(&b.event.id).1 == uid
        })
        .ok_or_else(|| refused("no-such-event", "its resource holds no such event"))?;
    if !one_organizer(&body, &blocks) {
        return Err(refused(
            "mixed-organizers",
            "its components name different organizers",
        ));
    }
    if ctx.schedules && attendee_copy(&body[master.range.clone()], ctx)? {
        return write_attendee_copy(
            client,
            &resource,
            &body,
            master.range.clone(),
            &master.event,
            event,
            server_etag,
            credentials,
            ctx,
        )
        .await;
    }
    let plan = plan_block(&body[master.range.clone()], &event, ctx)?;
    // Taking the ORGANIZER away cancels the meeting for every guest a
    // scheduling server knows (rounds 3 and 4 of `icloud-invite`). The editors
    // ask first, but only about the series' own guests: where it has none and
    // a changed occurrence does, nothing was asked, and nothing is written
    // (review round 2, finding 1).
    if ctx.schedules
        && matches!(plan.change, PeopleChange::Unorganized { .. })
        && master.event.attendees.is_empty()
        && blocks.iter().any(|b| {
            override_recurrence_id(&b.event.id).is_some()
                && cal_core::series_master_id(&b.event.id) == uid
                && !b.event.attendees.is_empty()
        })
    {
        return Err(refused(
            "would-cancel-occurrence-guests",
            "a changed occurrence has guests the series does not, and taking the ORGANIZER away would cancel it for them",
        ));
    }
    if goes.is_none()
        && plan.change == PeopleChange::Keep
        && changed_fields(&event, &master.event).is_empty()
    {
        return Ok(Event {
            etag: server_etag.or(event.etag.clone()),
            ..event
        });
    }
    // A zone change moved every occurrence by one wall shift (95a): each
    // changed occurrence goes to its occurrence's new slot, mapped from the
    // server's own copy of the series.
    let moves = override_slot_moves(&master.event, &event, &blocks).ok_or_else(|| {
        refused(
            "override-slot",
            "the changed occurrences cannot be moved with the series",
        )
    })?;
    // The master's zone definitions serve every block of the resource, the
    // series' own years included (L4): the server keeps ours for its zones
    // (`with_missing_vtimezones` adds only the ones the master lacks), and a
    // changed occurrence may start in a year the series' own do not reach.
    let series = series_years(event.start, event.recurrence.as_ref());
    let blocks_years = resource_years(&blocks, &event);
    let master_vcal = splice_into_vevent(
        &with_definitions_spanning(
            &event_to_ical_preserving(&event, PriorAlarms::read(&body)),
            (*series.start()).min(*blocks_years.start())..=(*series.end()).max(*blocks_years.end()),
        ),
        &plan.lines,
    );
    let new_body = merge_with_overrides(
        &body,
        &master_vcal,
        cal_url.as_str(),
        |rid| !goes.is_some_and(|goes| goes.include(rid)),
        |rid| {
            moves
                .iter()
                .find_map(|(from, to)| (*from == rid).then_some(*to))
        },
        |block| apply_to_block(block, &plan.change),
    )
    .map_err(|why| match why {
        MergeRefusal::Unreadable => refused(
            "unreadable-blocks",
            "its resource cannot be read block by block",
        ),
        MergeRefusal::OverrideSlot => refused(
            "override-slot",
            "a changed occurrence cannot be named at its new slot",
        ),
    })?;
    let new_body = with_apples_silent_alarm(new_body, ctx);
    let if_match = seen_or_read(&event.etag, &server_etag);
    if plan.clear_first {
        // Owned, as the edit itself goes along.
        let if_match = if_match.map(str::to_string);
        return write_in_two_steps(
            client,
            &resource,
            &body,
            new_body,
            if_match.as_deref(),
            server_etag.clone(),
            event,
            credentials,
        )
        .await;
    }
    let new_etag = put_resource(client, &resource, new_body, if_match, credentials).await?;

    Ok(Event {
        etag: new_etag.or(server_etag).or(event.etag.clone()),
        updated_at: Utc::now(),
        ..event
    })
}

/// A meeting invited by file that goes the provider's way now
/// (`BlockPlan::clear_first`): `body` without its guests first, then
/// `new_body`, so a scheduling server takes them as new and invites them
/// (round 4 of `icloud-invite`, W1). Should the second write fail, the first
/// is taken back with `body` as it was, so the guests are not lost, and the
/// second write's error is the answer; where that fails too, the meeting stands
/// without its guests, and the answer says so.
#[allow(clippy::too_many_arguments)]
async fn write_in_two_steps(
    client: &Client,
    resource: &Url,
    body: &str,
    new_body: String,
    if_match: Option<&str>,
    server_etag: Option<String>,
    event: Event,
    credentials: &Credentials,
) -> CaldavResult<Event> {
    let cleared = without_attendee_rows(body);
    let cleared_etag = match put_resource(client, resource, cleared, if_match, credentials).await {
        Ok(etag) => etag,
        Err(err) => {
            // The first write may have landed although its answer did not:
            // the guests are put back where the server now holds none.
            let guests = restore_guests(client, resource, body, credentials, &event.id).await;
            return Err(match guests {
                Guests::Gone => err.after_landed("guests"),
                // Nothing was changed, or nobody can say more than the
                // write's own answer does.
                Guests::There | Guests::Unread => err,
            });
        }
    };
    // A server that changed the body sends no ETag (RFC 4791 §5.3.4): the
    // second write is matched against the one it holds now.
    let cleared_etag = match cleared_etag {
        Some(etag) => Some(etag),
        None => get_resource(client, resource, credentials)
            .await
            .ok()
            .and_then(|(_, etag)| etag),
    };
    let second_match = match cleared_etag.as_deref() {
        Some(etag) => strong(etag),
        None => if_match,
    };
    match put_resource(client, resource, new_body, second_match, credentials).await {
        Ok(new_etag) => Ok(Event {
            etag: new_etag
                .or(cleared_etag)
                .or(server_etag)
                .or(event.etag.clone()),
            updated_at: Utc::now(),
            ..event
        }),
        Err(err) => {
            let guests = restore_guests(client, resource, body, credentials, &event.id).await;
            Err(match guests {
                Guests::There => err.after_a_sent_step(),
                // The first write landed, so without a look at the meeting
                // its guests count as gone.
                Guests::Gone | Guests::Unread => err.after_landed("guests"),
            })
        }
    }
}

/// Where a meeting's guests are after a two-step write that failed
/// ([`restore_guests`]).
enum Guests {
    /// The server holds them.
    There,
    /// The server held the meeting without them, and they could not be put
    /// back.
    Gone,
    /// The meeting could not be read.
    Unread,
}

/// After a two-step write that failed: where the server now holds the
/// resource without guests although `body` had some, `body` goes back,
/// matched against the version the server holds — read fresh, so neither a
/// lost answer nor a missing ETag leaves the meeting without its guests
/// (review round 2, finding 2). Where the guests are now; a failure is logged.
async fn restore_guests(
    client: &Client,
    resource: &Url,
    body: &str,
    credentials: &Credentials,
    event_id: &str,
) -> Guests {
    let Ok((current, etag)) = get_resource(client, resource, credentials).await else {
        tracing::warn!(
            event_id,
            "the meeting could not be read after a failed switch"
        );
        return Guests::Unread;
    };
    let had_guests = |text: &str| {
        crate::ical_raw::component_ranges(text, "VEVENT")
            .into_iter()
            .any(|block| {
                crate::ical_raw::component_lines(&text[block])
                    .iter()
                    .any(|line| line.name == "ATTENDEE")
            })
    };
    if had_guests(&current) || !had_guests(body) {
        return Guests::There;
    }
    let restored = put_resource(
        client,
        resource,
        body.to_string(),
        etag.as_deref(),
        credentials,
    )
    .await;
    if let Err(err) = &restored {
        tracing::warn!(
            event_id,
            %err,
            "the guests could not be written back after the switch failed",
        );
        return Guests::Gone;
    }
    Guests::There
}

/// `body` without the ATTENDEE rows of any of its VEVENTs.
fn without_attendee_rows(body: &str) -> String {
    let drop: Vec<Range<usize>> = crate::ical_raw::component_ranges(body, "VEVENT")
        .into_iter()
        .flat_map(|block| {
            crate::ical_raw::component_lines(&body[block.clone()])
                .into_iter()
                .filter(|line| line.name == "ATTENDEE")
                .map(move |line| block.start + line.range.start..block.start + line.range.end)
        })
        .collect();
    crate::ical_raw::without_ranges(body, &drop)
}

/// Write the account's own copy of someone else's meeting (decision 77a).
///
/// On a scheduling server an attendee may change its reply and its own alarms
/// and nothing else (RFC 6638 §3.2.2.1). So this writes the server's own block
/// back byte for byte with only its VALARMs replaced: the organizer's lines,
/// the zone spelling, `SEQUENCE`, `STATUS`, Apple's own properties and every
/// line Aperio does not model stay exactly as the organizer wrote them.
///
/// A change to anything else is refused before any PUT — unless the caller
/// edited a copy this account never saw, which makes it the organizer's change
/// and a conflict (see [`cal_core::invitation::reply_only_verdict`]).
#[allow(clippy::too_many_arguments)]
async fn write_attendee_copy(
    client: &Client,
    resource: &Url,
    body: &str,
    block: Range<usize>,
    fresh: &Event,
    mut edit: Event,
    server_etag: Option<String>,
    credentials: &Credentials,
    ctx: &WriteCtx,
) -> CaldavResult<Event> {
    // A colour the server sent back is not a change the account made when the
    // account cannot store one there anyway (iCloud keeps it on the device).
    if !ctx.writes_color {
        edit.color_hex = fresh.color_hex.clone();
    }
    let same_version = edit.etag.is_some() && edit.etag == server_etag;
    match reply_only_verdict(&edit, fresh, same_version) {
        ReplyOnlyVerdict::Refused(field) => {
            return Err(CaldavError::refused(
                WriteRefusal::ReplyOnlyInvitation,
                field.token(),
            ));
        }
        ReplyOnlyVerdict::Stale => {
            // The organizer changed the meeting between the read and this
            // save. Telling the user they may not change it would name the
            // wrong person and the wrong act.
            return Err(CaldavError::Http {
                status: 412,
                message: "the meeting changed on the server since it was read".into(),
            });
        }
        ReplyOnlyVerdict::Allowed => {}
    }
    let server_block = &body[block.clone()];
    let summary = component_lines(server_block)
        .iter()
        .find(|line| line.name == "SUMMARY")
        .map(|line| line.value.clone())
        .unwrap_or_default();
    let Some(new_block) = replace_alarms(server_block, &edit.reminders, &summary) else {
        // Every PUT of a scheduling object reaches the organizer's server.
        return Ok(Event {
            etag: server_etag.or(edit.etag.clone()),
            ..edit
        });
    };
    // The alarms are the account's own here too, so the iPhone gets the same
    // word as for any appointment — on the block this write changes only.
    let new_block = with_apples_silent_alarm(new_block, ctx);
    // If-Match is the CALLER's version, as on every other write: the alarms
    // are spliced into the copy just read, but the reminders being written
    // are the ones the caller saw, so writing them over a copy somebody else
    // changed would drop that change. `reply_only_verdict` lets a reminders-
    // only edit through whatever the version, because reminders are the
    // attendee's own — which is exactly why the ETag has to guard them here.
    let if_match = seen_or_read(&edit.etag, &server_etag);
    let new_body = replace_ranges(body, vec![(block, new_block)]);
    let new_etag = put_resource(client, resource, new_body, if_match, credentials).await?;
    Ok(Event {
        etag: new_etag.or(server_etag).or(edit.etag.clone()),
        updated_at: Utc::now(),
        ..edit
    })
}

/// `block` with its VALARMs replaced by `wanted`, or `None` when that changes
/// nothing.
///
/// Per alarm on the server, read as the user saw it
/// ([`crate::mapping::raw_alarm_reminder`]):
///
/// - a reminder the user still wants is **kept byte for byte**, with its UID,
///   its `X-APPLE-DEFAULT-ALARM` mark and everything else it carries;
/// - one they removed is dropped;
/// - an alarm Aperio never showed is kept: an edit here never deletes what it
///   could not display;
/// - a reminder with no alarm left to claim is rendered, with the SERVER's
///   summary, in the block's own line ending.
///
/// When alarms were added or removed, the event-level `X-APPLE-DEFAULT-ALARM`
/// goes: the alarms are no longer the account's default set. That is the rule
/// the rebuilding write follows too (`mapping::apply_common`).
fn replace_alarms(block: &str, wanted: &[Reminder], server_summary: &str) -> Option<String> {
    let ending = line_ending(block);
    let mut unclaimed: Vec<&Reminder> = wanted
        .iter()
        .filter(|r| !matches!(r.kind, ReminderKind::AppStart))
        .collect();
    let mut drop: Vec<Range<usize>> = Vec::new();
    for range in component_ranges(block, "VALARM") {
        let Some(shown) = crate::mapping::raw_alarm_reminder(&block[range.clone()]) else {
            continue;
        };
        match unclaimed.iter().position(|r| r.kind == shown.kind) {
            // Claimed: the server's own text stays.
            Some(index) => {
                unclaimed.remove(index);
            }
            None => drop.push(range),
        }
    }
    let added: String = unclaimed
        .iter()
        .filter_map(|reminder| render_alarm(reminder, server_summary, ending))
        .collect();
    if drop.is_empty() && added.is_empty() {
        return None;
    }
    // The block's own default-alarm mark, if it has one.
    if let Some(line) = component_lines(block)
        .iter()
        .find(|line| line.name == "X-APPLE-DEFAULT-ALARM")
    {
        drop.push(line.range.clone());
    }
    Some(insert_before_end(&without_ranges(block, &drop), &added))
}

/// One VALARM as text, in `ending`. `None` for a reminder no provider stores
/// (an app-start reminder).
fn render_alarm(reminder: &Reminder, summary: &str, ending: &str) -> Option<String> {
    use icalendar::{Component, EventLike};
    let alarm = crate::mapping::reminder_to_alarm(reminder, summary)?;
    let mut carrier = icalendar::Event::new();
    carrier.uid("alarm-carrier").alarm(alarm);
    let rendered = icalendar::Calendar::new()
        .push(carrier.done())
        .done()
        .to_string();
    let range = component_ranges(&rendered, "VALARM").into_iter().next()?;
    Some(
        rendered[range]
            .split_inclusive('\n')
            // The serialiser stamps every component it writes, but a VALARM
            // has no DTSTAMP (RFC 5545 §3.6.6), and a scheduling server may
            // refuse a property that does not belong there.
            .filter(|line| {
                !line
                    .trim_start()
                    .to_ascii_uppercase()
                    .starts_with("DTSTAMP")
            })
            .map(|line| format!("{}{ending}", line.trim_end_matches(['\r', '\n'])))
            .collect(),
    )
}

/// Whether the components of a resource name one organizer at most. RFC 6638
/// §3.2.4.2 wants every component of a scheduling object to name the same
/// one; a resource that does not is not written.
fn one_organizer(body: &str, blocks: &[VeventBlock]) -> bool {
    let mut seen: Option<String> = None;
    for block in blocks {
        for line in component_lines(&body[block.range.clone()]) {
            if line.name != "ORGANIZER" {
                continue;
            }
            match &seen {
                Some(first) if !same_calendar_user(first, &line.value) => return false,
                Some(_) => {}
                None => seen = Some(line.value.clone()),
            }
        }
    }
    true
}

/// Write one changed occurrence, `event`, into its series' resource.
///
/// The server keeps a changed occurrence as an override: a VEVENT of its own in
/// the series' resource, with the series' UID and a RECURRENCE-ID that names the
/// slot. A PUT replaces the whole resource, so this reads the resource, swaps
/// that one block for the rewritten occurrence, and puts everything else back
/// byte for byte: the master, the other overrides, the time zones. The
/// occurrence's own meeting lines are carried as for a master.
///
/// Refused rather than widened. If the resource cannot be read block by block,
/// or no override stands in the slot any more, nothing is written: the only
/// other write left would be one over the whole series.
///
/// If-Match carries the caller's ETag when there is one, as for a master: the
/// question is still whether anything changed since the user last saw it.
async fn update_override(
    client: &Client,
    event: Event,
    series_id: &str,
    slot: DateTime<Utc>,
    credentials: &Credentials,
    ctx: &WriteCtx,
) -> CaldavResult<Event> {
    let cal_url = Url::parse(&event.calendar_id)
        .map_err(|e| CaldavError::Config(format!("event.calendar_id is not a URL: {e}")))?;
    let resource = resource_url_for_event(&cal_url, series_id)?;
    let (body, server_etag) = get_resource(client, &resource, credentials).await?;
    let refused = |why: &str| {
        CaldavError::Protocol(format!(
            "the occurrence of {series_id} at {}: {why}; refusing to write the whole series instead",
            slot.to_rfc3339(),
        ))
    };
    let own = ctx.identity.clone().unwrap_or_default();
    let blocks = vevent_blocks(&body, cal_url.as_str(), &own)
        .ok_or_else(|| refused("its resource cannot be read block by block"))?;
    let (_, uid) = decode_event_id(series_id);
    let block = blocks.iter().find(|b| {
        override_recurrence_id(&b.event.id) == Some(slot)
            && cal_core::series_master_id(&b.event.id) == uid
    });
    let Some(block) = block else {
        // Nothing stands in the slot yet, so this save is the first change to
        // that one occurrence: write the exception the series does not have
        // (decision 79b). Until now every such save carved the occurrence out
        // of its series instead.
        return mint_override(
            client,
            &resource,
            &body,
            &blocks,
            event,
            uid,
            series_id,
            slot,
            server_etag,
            credentials,
            ctx,
        )
        .await;
    };
    let server_block = &body[block.range.clone()];
    if ctx.schedules && attendee_copy(server_block, ctx)? {
        return write_attendee_copy(
            client,
            &resource,
            &body,
            block.range.clone(),
            &block.event,
            event,
            server_etag,
            credentials,
            ctx,
        )
        .await;
    }
    // The way of inviting is the series': an occurrence of a series invited
    // by file is one too, whatever the occurrence row said (one without
    // guests of its own reads as none; review round 2, finding 3).
    let master = blocks.iter().find(|b| {
        override_recurrence_id(&b.event.id).is_none() && decode_event_id(&b.event.id).1 == uid
    });
    let mut event = event;
    if master.is_some_and(|m| m.event.invites_by_file) {
        event.invites_by_file = true;
    }
    let plan = plan_block(server_block, &event, ctx)?;
    // One occurrence never switches the way alone, and never invites alone
    // under a master without an ORGANIZER: a resource whose blocks name
    // different organizers is one `one_organizer` refuses to write again.
    let master_unorganized = master.is_some_and(|m| m.event.organizer.is_none());
    if plan.clear_first
        || (master_unorganized && matches!(plan.change, PeopleChange::Invite { .. }))
    {
        return Err(refused("would-invite"));
    }
    if plan.change == PeopleChange::Keep && changed_fields(&event, &block.event).is_empty() {
        return Ok(Event {
            etag: server_etag.or(event.etag.clone()),
            ..event
        });
    }
    let recurrence_id = recurrence_id_lines(server_block)
        .ok_or_else(|| refused("its block carries no RECURRENCE-ID"))?;
    let rendered = override_to_vevent(
        &event,
        series_id,
        &recurrence_id,
        PriorAlarms::read_occurrence(&body, slot),
        resource_years(&blocks, &event),
    );
    // The block names its own zones (T9): each one the resource does not
    // define yet gets its definition, built to serve every block of it, and
    // one it defines keeps the server's.
    let new_body = with_apples_silent_alarm(
        with_missing_vtimezones(
            format!(
                "{}{}{}",
                &body[..block.range.start],
                insert_after_head(&rendered.vevent, &plan.lines),
                &body[block.range.end..]
            ),
            &rendered.vtimezones,
        ),
        ctx,
    );
    let if_match = seen_or_read(&event.etag, &server_etag);
    let new_etag = put_resource(client, &resource, new_body, if_match, credentials).await?;

    Ok(Event {
        etag: new_etag.or(event.etag.clone()),
        updated_at: Utc::now(),
        ..event
    })
}

/// Add an exception for `slot` to the series' own resource: the write behind
/// "only this occurrence" where the provider can hold one (decision 79b).
///
/// A sibling of [`update_override`], not a branch inside it: that one swaps a
/// block the server already has, this one adds a block the resource has never
/// carried. They share the GET and the PUT and nothing else.
///
/// Refuses rather than writing something else. Every refusal here means the
/// same thing to the user — this occurrence could not be saved on its own, and
/// nothing was changed — so the reason travels as a machine token for the log
/// (decision 92: the carve-out is never done behind the user's back).
#[allow(clippy::too_many_arguments)]
async fn mint_override(
    client: &Client,
    resource: &Url,
    body: &str,
    blocks: &[VeventBlock],
    event: Event,
    uid: &str,
    series_id: &str,
    slot: DateTime<Utc>,
    server_etag: Option<String>,
    credentials: &Credentials,
    ctx: &WriteCtx,
) -> CaldavResult<Event> {
    let refused = |why: &str| CaldavError::refused(WriteRefusal::OccurrenceNotWritable, why);
    let master = blocks
        .iter()
        .find(|b| {
            override_recurrence_id(&b.event.id).is_none()
                && cal_core::series_master_id(&b.event.id) == uid
        })
        .ok_or_else(|| refused("no-master"))?;
    let master_block = &body[master.range.clone()];
    // An exception belongs to a RULE. Without one there is no occurrence to
    // stand in for, and the resource would grow a second event under one UID.
    if master.event.recurrence.is_none() {
        return Err(refused("not-recurring"));
    }
    // The occurrence was skipped; an exception would bring back a day the user
    // deleted. `add_event_exdate` is the other direction and stays that way.
    if master
        .event
        .recurrence
        .as_ref()
        .is_some_and(|r| r.exceptions.contains(&slot))
    {
        return Err(refused("already-skipped"));
    }
    // Someone else's meeting: RFC 6638 takes only this account's own reply and
    // alarms (decision 77a), and an exception is neither.
    if ctx.schedules && attendee_copy(master_block, ctx)? {
        return Err(CaldavError::refused(
            WriteRefusal::ReplyOnlyInvitation,
            "occurrence",
        ));
    }
    let plan = plan_block(master_block, &event, ctx)?;
    // Inviting people to ONE occurrence of a series that has none would give
    // the new block an ORGANIZER the master lacks, and a resource whose blocks
    // name different organizers is one `one_organizer` refuses to write again.
    if matches!(plan.change, PeopleChange::Invite { .. }) {
        return Err(refused("would-invite"));
    }
    let ending = line_ending(master_block);
    // The resource's own definitions name a zone only they define (L3).
    let zones = ZoneDefinitions::from_body(body);
    let recurrence_id = mint_recurrence_id(master_block, slot, ending, &zones)
        .map_err(|why| refused(slot_refusal(&why)))?;
    // A new block carries no alarms of its own yet: the reminders the edit
    // holds are rendered fresh, and the master's VALARMs stay the master's.
    let rendered = override_to_vevent(
        &event,
        series_id,
        &recurrence_id,
        PriorAlarms::default(),
        resource_years(blocks, &event),
    );
    let new_body = with_apples_silent_alarm(
        with_missing_vtimezones(
            insert_before_end(body, &insert_after_head(&rendered.vevent, &plan.lines)),
            &rendered.vtimezones,
        ),
        ctx,
    );
    let if_match = seen_or_read(&event.etag, &server_etag);
    let new_etag = put_resource(client, resource, new_body, if_match, credentials).await?;
    Ok(Event {
        // The id the next read will mint for this block, so the row the
        // surfaces hold after the save is the row they would load.
        id: format!(
            "{series_id}{}{}",
            cal_core::OVERRIDE_ID_MARKER,
            slot.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        ),
        etag: new_etag.or(server_etag).or(event.etag.clone()),
        updated_at: Utc::now(),
        recurrence: None,
        ..event
    })
}

/// The years the blocks of a resource start in, the one being written
/// (`event`) included. A resource defines each zone once for all its blocks,
/// so a definition a changed occurrence brings serves every one of them
/// (`vtimezone_spanning`; DESIGN-event-time-zone.md, 4c): built for the
/// occurrence's year alone, it could leave an earlier block in that zone
/// before its first onset.
fn resource_years(blocks: &[VeventBlock], event: &Event) -> RangeInclusive<i32> {
    let own = event.start.year();
    let (first, last) = blocks
        .iter()
        .map(|block| block.event.start.year())
        .fold((own, own), |(first, last), year| {
            (first.min(year), last.max(year))
        });
    first..=last
}

/// `body` with Apple's silent alarm in every VEVENT, on iCloud
/// ([`WriteCtx::apple_silent_alarm`]); unchanged on any other server.
///
/// Every write that sends an appointment's own content goes through here:
/// the create, a save of a series or a single appointment, of one occurrence,
/// a new exception, and an invitation's own alarms. A deleted occurrence and
/// an answer to an invitation change neither the alarms nor what the user
/// set, and keep the body they had.
fn with_apples_silent_alarm(body: String, ctx: &WriteCtx) -> String {
    if ctx.apple_silent_alarm {
        ical_mapping::apple_alarm::with_silent_alarm(&body)
    } else {
        body
    }
}

/// A version read here, as a guard against a change until the write lands. A weak
/// one (`W/"…"`) is none: no `If-Match` meets it (RFC 9110, 13.1.1), and the server
/// would turn away every write.
fn strong(etag: &str) -> Option<&str> {
    (!etag.starts_with("W/")).then_some(etag)
}

/// The version a write names: the one its caller saw, else the one `read` here.
fn seen_or_read<'a>(seen: &'a Option<String>, read: &'a Option<String>) -> Option<&'a str> {
    seen.as_deref().or_else(|| read.as_deref().and_then(strong))
}

/// PUT `body` over `resource`, guarded by `if_match` when given. Returns the
/// new ETag, when the server sent one.
async fn put_resource(
    client: &Client,
    resource: &Url,
    body: String,
    if_match: Option<&str>,
    credentials: &Credentials,
) -> CaldavResult<Option<String>> {
    let mut headers = auth_header(credentials)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    if let Some(tag) = if_match {
        let value = HeaderValue::from_str(tag).map_err(|e| CaldavError::Config(e.to_string()))?;
        headers.insert(IF_MATCH, value);
    }
    // Any refusal of a replay whose first attempt may have landed is unsure
    // (`WriteAnswer::settled`): the answer may be about that attempt.
    let response = client
        .put(resource.clone())
        .headers(headers)
        .body(body)
        .send_write()
        .await?
        .settled(resource.as_str())
        .await?;
    check_write(response).await
}

/// GET a resource: its body and ETag. A 404 comes back as
/// `CaldavError::Http { status: 404 }`: not in this calendar.
pub(crate) async fn get_resource(
    client: &Client,
    resource: &Url,
    credentials: &Credentials,
) -> CaldavResult<(String, Option<String>)> {
    let mut headers = auth_header(credentials)?;
    headers.insert(ACCEPT, HeaderValue::from_static("text/calendar"));
    let response = client
        .get(resource.clone())
        .headers(headers)
        .send_retrying()
        .await?;
    let status = response.status();
    if status == StatusCode::NOT_FOUND {
        return Err(CaldavError::Http {
            status: 404,
            message: format!("'{resource}' not found on server"),
        });
    }
    if !status.is_success() {
        return Err(crate::http::read_failure(response).await.of_a_read());
    }
    let etag = extract_etag(&response);
    Ok((response.text().await?, etag))
}

/// One VEVENT of a resource body: where its text sits in the body, and the
/// event it maps to.
struct VeventBlock {
    range: Range<usize>,
    event: Event,
}

/// Read `body` block by block: every top-level VEVENT beside the event it maps
/// to, in document order. `None` when the two don't line up one to one (a
/// VEVENT the mapper skips, an odd shape), so no caller can mistake one block
/// for another.
fn vevent_blocks(body: &str, calendar_id: &str, own: &OwnIdentity) -> Option<Vec<VeventBlock>> {
    let parsed = parse_calendar_data_as(body, calendar_id, None, own).ok()?;
    let ranges = component_ranges(body, "VEVENT");
    if parsed.len() != ranges.len() {
        return None;
    }
    Some(
        ranges
            .into_iter()
            .zip(parsed)
            .map(|(range, event)| VeventBlock { range, event })
            .collect(),
    )
}

/// The RECURRENCE-ID property of one VEVENT block, as the block spells it:
/// the property line, its folded continuation lines and their line endings.
fn recurrence_id_lines(block: &str) -> Option<String> {
    recurrence_id_range(block).map(|range| block[range].to_string())
}

/// Where [`recurrence_id_lines`] stands in `block`.
fn recurrence_id_range(block: &str) -> Option<Range<usize>> {
    let mut found: Option<Range<usize>> = None;
    let mut offset = 0;
    for line in block.split_inclusive('\n') {
        let at = offset;
        offset += line.len();
        // A continuation line starts with a space or a tab (RFC 5545 §3.1).
        let continued = line.starts_with(' ') || line.starts_with('\t');
        if let Some(range) = found.as_mut() {
            if !continued {
                break;
            }
            range.end = offset;
            continue;
        }
        let name = line
            .split([';', ':'])
            .next()
            .unwrap_or("")
            .trim_end_matches(['\r', '\n']);
        if !continued && name.eq_ignore_ascii_case("RECURRENCE-ID") {
            found = Some(at..offset);
        }
    }
    found
}

/// Where each changed occurrence of the series stands once `edit` is
/// written, as (old slot, new slot) pairs: empty unless the edit says its
/// occurrences moved ([`Event::occurrence_shift_minutes`], 95a). The slots
/// are those of every override in `blocks`, mapped by the core
/// ([`cal_core::moved_slots`]) from `server`, the series as the server
/// stores it now, onto the edit's zone: matched to their occurrence as an
/// exception is, never by position. A slot that names no occurrence, or does
/// not move, is left out and keeps its line. `None` when the core cannot map
/// at all (a shift no clock can hold); the caller then writes nothing.
fn override_slot_moves(
    server: &Event,
    edit: &Event,
    blocks: &[VeventBlock],
) -> Option<Vec<(DateTime<Utc>, DateTime<Utc>)>> {
    let Some(moved_minutes) = edit.occurrence_shift_minutes else {
        return Some(Vec::new());
    };
    let (Some(stored), Some(_)) = (&server.recurrence, &edit.recurrence) else {
        return Some(Vec::new());
    };
    let slots: Vec<String> = blocks
        .iter()
        .filter_map(|b| override_recurrence_id(&b.event.id))
        .map(|slot| slot.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .collect();
    if slots.is_empty() {
        return Some(Vec::new());
    }
    let question = cal_core::SlotMoveQuestion {
        rrule: stored.rrule.clone(),
        start: server
            .start
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        from_tzid: server.tzid.clone(),
        to_tzid: edit.tzid.clone(),
        // CalDAV ends a series at an instant (`UNTIL` with a time).
        ends_by_date: false,
        moved_minutes,
        slots,
    };
    let instant = |text: &str| {
        DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|at| at.with_timezone(&Utc))
    };
    cal_core::moved_slots(&question)?
        .into_iter()
        .map(|moved| Some((instant(&moved.from)?, instant(&moved.to)?)))
        .collect()
}

/// The `RECURRENCE-ID` line for an override written with its series: one a
/// move of the series carries to `slot` (95a), or one a new series brings. In
/// the form the master's `DTSTART` uses, folded with `ending`. Where that
/// form is a zone and `slot` falls in the hour the zone repeats (the autumn
/// overlap), its wall time would name two instants: the line then names the
/// slot in UTC, which RFC 5545 allows beside a zoned `DTSTART` and which
/// reads back exactly. Refused where the slot cannot be named at all (no
/// start, a zone neither this build nor `zones`, the master's own
/// definitions, define in full).
fn recurrence_id_at(
    master_block: &str,
    slot: DateTime<Utc>,
    ending: &str,
    zones: &ZoneDefinitions,
) -> Result<String, SlotRefusal> {
    match mint_recurrence_id(master_block, slot, ending, zones) {
        Err(SlotRefusal::AmbiguousLocalTime)
            if matches!(dtstart_form(master_block), Some(SlotForm::Zoned(_))) =>
        {
            Ok(fold(
                &format!("RECURRENCE-ID:{}", format_utc_compact(slot)),
                ending,
            ))
        }
        minted => minted,
    }
}

/// Why [`merge_with_overrides`] built no resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeRefusal {
    /// The parsed events and the raw blocks do not correspond one to one (an
    /// unmappable VEVENT, an odd shape).
    Unreadable,
    /// A moved override cannot be named at its new slot, or would stand in
    /// the same slot as another one.
    OverrideSlot,
}

/// Rebuild a resource around a rewritten master: `master_vcal` (a VCALENDAR
/// holding just the new master, from `event_to_ical`) with the RECURRENCE-ID
/// overrides of `body` that `keep` accepts spliced back in, each through
/// `transform`, and the others dropped. A "this and all following" truncation
/// keeps the overrides up to its cutoff; `transform` carries a change to the
/// meeting's guests into every occurrence (see `scheduling::apply_to_block`).
///
/// An override whose slot `rekey` maps to another (its series moved onto a
/// new clock, 95a) gets a new `RECURRENCE-ID` line naming that slot in the
/// new master's form (see [`recurrence_id_at`]); its own `DTSTART` and
/// `DTEND` keep their instants. `keep` sees the slot as the server has it.
///
/// Overrides are identified from the MAPPED events (so a `TZID`/all-day
/// RECURRENCE-ID is zone-resolved correctly) but their raw VEVENT text is kept
/// byte-for-byte apart from what `rekey` and `transform` change, so
/// per-instance edits / VALARMs / X-props survive intact. A kept override may
/// name a zone the new master does not, so every VTIMEZONE of `body` that
/// `master_vcal` lacks comes along with them, byte-for-byte too: a moved
/// override's `DTSTART` still names its old zone. Nothing is built when a
/// moved slot cannot be named, or when a moved override would then stand in
/// the same slot as another: one occurrence would be doubled, another lost.
fn merge_with_overrides(
    body: &str,
    master_vcal: &str,
    calendar_id: &str,
    keep: impl Fn(DateTime<Utc>) -> bool,
    rekey: impl Fn(DateTime<Utc>) -> Option<DateTime<Utc>>,
    transform: impl Fn(&str) -> String,
) -> Result<String, MergeRefusal> {
    // Only the RECURRENCE-IDs matter here, not who organizes.
    let blocks = vevent_blocks(body, calendar_id, &OwnIdentity::default())
        .ok_or(MergeRefusal::Unreadable)?;
    let new_master = component_ranges(master_vcal, "VEVENT")
        .into_iter()
        .next()
        .map(|range| &master_vcal[range]);
    // The new master's start names a zone `master_vcal` defines.
    let master_zones = ZoneDefinitions::from_body(master_vcal);
    let mut slots: Vec<DateTime<Utc>> = Vec::new();
    let mut moved_any = false;
    let mut kept: Vec<String> = Vec::new();
    for b in &blocks {
        // Master VEVENT → replaced by the new master in `master_vcal`.
        let Some(rid) = override_recurrence_id(&b.event.id) else {
            continue;
        };
        if !keep(rid) {
            continue;
        }
        let raw = &body[b.range.clone()];
        let block = match rekey(rid) {
            None => {
                slots.push(rid);
                raw.to_string()
            }
            Some(slot) => {
                let lines = recurrence_id_range(raw).ok_or(MergeRefusal::OverrideSlot)?;
                let master_block = new_master.ok_or(MergeRefusal::OverrideSlot)?;
                let line = recurrence_id_at(master_block, slot, line_ending(raw), &master_zones)
                    .map_err(|_| MergeRefusal::OverrideSlot)?;
                slots.push(slot);
                moved_any = true;
                format!("{}{}{}", &raw[..lines.start], line, &raw[lines.end..])
            }
        };
        kept.push(transform(&block));
    }
    if moved_any {
        let mut distinct = slots.clone();
        distinct.sort_unstable();
        distinct.dedup();
        if distinct.len() != slots.len() {
            return Err(MergeRefusal::OverrideSlot);
        }
    }
    if kept.is_empty() {
        return Ok(master_vcal.to_string());
    }
    let refs: Vec<&str> = kept.iter().map(String::as_str).collect();
    let merged = splice_overrides_before_end(master_vcal, &refs);
    Ok(with_missing_vtimezones(merged, body))
}

/// Split a raw VCALENDAR body into its top-level `VEVENT` blocks (each retaining
/// its own line endings), in document order. VALARM / VTIMEZONE sub-components
/// stay inside their VEVENT block (they don't start with `BEGIN:VEVENT`).
#[cfg(test)]
fn split_vevent_blocks(body: &str) -> Vec<String> {
    component_ranges(body, "VEVENT")
        .into_iter()
        .map(|r| body[r].to_string())
        .collect()
}

/// Insert the `overrides` VEVENT blocks just before the final `END:VCALENDAR` of
/// `vcal` (the master-only calendar from `event_to_ical`). Each block already
/// ends with a newline; a missing one is added so the result stays well-formed.
fn splice_overrides_before_end(vcal: &str, overrides: &[&str]) -> String {
    if overrides.is_empty() {
        return vcal.to_string();
    }
    let Some(pos) = vcal.rfind("END:VCALENDAR") else {
        return vcal.to_string();
    };
    let line_start = vcal[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let mut out =
        String::with_capacity(vcal.len() + overrides.iter().map(|o| o.len()).sum::<usize>());
    out.push_str(&vcal[..line_start]);
    for o in overrides {
        out.push_str(o);
        if !o.ends_with('\n') {
            out.push_str("\r\n");
        }
    }
    out.push_str(&vcal[line_start..]);
    out
}

/// Outcome of a DELETE attempt. Distinguishes "we just removed
/// the row" from "the row wasn't here in the first place": a
/// task's delete walks every list and keeps looking past a 404
/// in the wrong one (`DeleteWalk` holds the rule), and an event
/// that was not there is said to be not found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteOutcome {
    /// Server returned 2xx — we actually removed the resource.
    Deleted,
    /// Server returned 404 — the resource didn't exist at the
    /// URL we computed.
    NotFound,
    /// Server returned 404 to a REPLAYED delete whose first attempt may
    /// have reached it: the first one may have removed the resource, or it
    /// was never at this URL. For an event, whose calendar is known, that is
    /// gone. A walk over the task lists keeps looking — a bare id names a
    /// different URL in every list — and counts it as done only if none holds
    /// the task after all.
    GoneOnReplay,
}

/// What a walk over the task lists keeps of the failures it walked past: the
/// first that may have landed (a lost answer, a server error), which no later
/// answer hides (277), then one that never reached its list, which is still to
/// be asked, and the last of the others, for when nothing else works.
#[derive(Debug, Default)]
pub(crate) struct WalkFailures {
    unsure: Option<CaldavError>,
    unreached: Option<CaldavError>,
    last: Option<CaldavError>,
}

impl WalkFailures {
    /// Remember one list's failure.
    pub(crate) fn keep(&mut self, err: CaldavError) {
        if crate::may_have_landed(&err) {
            self.unsure.get_or_insert(err);
        } else if matches!(err, CaldavError::Unreached(_)) {
            self.unreached.get_or_insert(err);
        } else {
            self.last = Some(err);
        }
    }

    /// What a walk that asked everywhere says, if anything failed.
    pub(crate) fn finish(self) -> Option<CaldavError> {
        self.unsure.or(self.unreached).or(self.last)
    }
}

/// Where a walk over every task list stands, DELETE by DELETE.
#[derive(Debug, Default)]
pub(crate) struct DeleteWalk {
    deleted: bool,
    gone_on_replay: bool,
    busy: Option<CaldavError>,
    failures: WalkFailures,
}

impl DeleteWalk {
    /// Take one list's outcome. `true` when the walk is over: the task was
    /// removed there, or a busy server turned the delete away (decision 270) —
    /// asking the next list now would meet the same throttle.
    pub(crate) fn step(&mut self, outcome: CaldavResult<DeleteOutcome>) -> bool {
        match outcome {
            Ok(DeleteOutcome::Deleted) => {
                self.deleted = true;
                return true;
            }
            Ok(DeleteOutcome::NotFound) => {}
            Ok(DeleteOutcome::GoneOnReplay) => self.gone_on_replay = true,
            Err(err) if crate::busy_detail(&err).is_some() => {
                self.busy = Some(err);
                return true;
            }
            // Non-404 errors might be transient (auth hiccup, server
            // hiccup). Remember the last one in case nothing else works,
            // but keep walking — the resource might still live in another
            // list we haven't tried yet. One that may have deleted it is
            // kept apart, so a later refusal cannot say nothing changed.
            Err(err) => self.failures.keep(err),
        }
        false
    }

    /// Where the walk ended. Removed somewhere, it is done. An earlier
    /// failure that may have removed it stays what it was, whatever came
    /// after. Stopped by a busy server, lists were left unasked (critique
    /// P9): with a replayed 404 before it the event may be gone already or
    /// still in one of them — unsure, never done —, without one it is the
    /// busy answer. Otherwise a replayed 404 counts as gone when no list
    /// failed: the first DELETE may have removed it, and none of the others
    /// holds it. Where another list refused, it is unsure the same way —
    /// gone already, or kept where the refusal came from —, never "nothing
    /// changed". `missing` names it otherwise.
    pub(crate) fn finish(self, missing: String) -> Result<(), CaldavError> {
        if self.deleted {
            return Ok(());
        }
        if let Some(busy) = self.busy {
            return Err(match self.failures.finish() {
                Some(err) if crate::may_have_landed(&err) => err,
                _ if self.gone_on_replay => CaldavError::Network(format!(
                    "{missing}: a replayed delete may have removed it before the server was busy"
                )),
                _ => busy,
            });
        }
        match self.failures.finish() {
            Some(err) if crate::may_have_landed(&err) => Err(err),
            Some(failed) if self.gone_on_replay => Err(CaldavError::Network(format!(
                "{missing}: a replayed delete may have removed it; another list failed: \
                 {failed}"
            ))),
            Some(err) => Err(err),
            None if self.gone_on_replay => Ok(()),
            None => Err(CaldavError::Http {
                status: 404,
                message: missing,
            }),
        }
    }
}

/// Delete an event from the server. `event_id` is the UID; the URL
/// is reconstructed as `<calendar_url>/<uid>.ics`. When the caller
/// passes an `etag`, an `If-Match` header is added so the server
/// refuses to delete a row that has changed under it.
///
/// 404 is treated as a non-error outcome (`DeleteOutcome::NotFound`, or
/// `GoneOnReplay` when the first attempt may have removed it) —
/// the caller says what that means.
pub async fn delete_event(
    client: &Client,
    calendar_url: &Url,
    event_id: &str,
    etag: Option<&str>,
    credentials: &Credentials,
) -> CaldavResult<DeleteOutcome> {
    let resource = resource_url_for_event(calendar_url, event_id)?;
    let mut headers = auth_header(credentials)?;
    if let Some(etag) = etag {
        let value = HeaderValue::from_str(etag).map_err(|e| CaldavError::Config(e.to_string()))?;
        headers.insert(IF_MATCH, value);
    }
    let answer = client
        .delete(resource.clone())
        .headers(headers)
        .send_write()
        .await?;
    let first_may_have_landed = answer.replayed;
    if answer.response.status() == StatusCode::NOT_FOUND {
        // On a replay, the first DELETE may have removed it before the
        // connection broke. Read as "not here", undoing a split's new part
        // said it could not.
        return Ok(if first_may_have_landed {
            DeleteOutcome::GoneOnReplay
        } else {
            DeleteOutcome::NotFound
        });
    }
    check_write(answer.settled(resource.as_str()).await?).await?;
    Ok(DeleteOutcome::Deleted)
}

/// Move the resource of `event_id` from the collection `from` into `to`, a
/// collection of the same account, with WebDAV `MOVE` (RFC 4918 §9.9): one
/// step, so the resource keeps its UID and everything in it, a series its
/// changed occurrences. iCloud refuses a copy under the same UID while the
/// original stands (HTTP 412), and a fresh UID would part the event from the
/// copies its guests hold (DESIGN-invitation-file.md, measured 2026-11-29).
/// The resource keeps its name, joined as a relative path so a name with a
/// colon (`urn:uuid:…`) is never read as a scheme; `Overwrite: F` refuses
/// to replace one already there. Returns where it now lies, to read back with
/// [`read_moved`]: an error after this one is a move that landed.
pub async fn move_resource(
    client: &Client,
    from: &Url,
    event_id: &str,
    to: &Url,
    credentials: &Credentials,
) -> CaldavResult<Url> {
    if cal_core::split_override_id(event_id)
        .map_err(|e| CaldavError::Config(e.to_string()))?
        .is_some()
    {
        return Err(CaldavError::Config(format!(
            "'{event_id}' names one occurrence; a move takes its whole series"
        )));
    }
    let source = resource_url_for_event(from, event_id)?;
    let name = source
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| CaldavError::Config(format!("'{source}' names no resource")))?
        .to_string();
    let destination = to.join(&format!("./{name}"))?;
    let mut headers = auth_header(credentials)?;
    headers.insert(
        HeaderName::from_static("destination"),
        HeaderValue::from_str(destination.as_str())
            .map_err(|e| CaldavError::Config(e.to_string()))?,
    );
    headers.insert(
        HeaderName::from_static("overwrite"),
        HeaderValue::from_static("F"),
    );
    let method = Method::from_bytes(b"MOVE").map_err(|e| CaldavError::Config(e.to_string()))?;
    let response = client
        .request(method, source.clone())
        .headers(headers)
        .send_write()
        .await?
        .settled(source.as_str())
        .await?;
    check_write(response).await?;
    Ok(destination)
}

/// The id the series or single of `event_id` has at `destination`, as a
/// read of that resource names it (`{href}|{uid}`): known as soon as the
/// MOVE landed, whether or not the read back succeeds.
pub fn moved_event_id(event_id: &str, destination: &Url) -> String {
    let (_, uid) = ical_mapping::mapping::decode_event_id(cal_core::series_master_id(event_id));
    format!("{}|{uid}", destination.path())
}

/// The series or single a [`move_resource`] put at `destination`, read back
/// under `to_calendar_id`.
pub async fn read_moved(
    client: &Client,
    destination: &Url,
    to_calendar_id: &str,
    credentials: &Credentials,
    own: &OwnIdentity,
) -> CaldavResult<Event> {
    let (body, etag) = get_resource(client, destination, credentials).await?;
    let mut moved = parse_calendar_data_as(&body, to_calendar_id, Some(destination.path()), own)?
        .into_iter()
        .find(|ev| matches!(cal_core::split_override_id(&ev.id), Ok(None)))
        .ok_or_else(|| {
            CaldavError::Config(format!(
                "'{destination}' holds no series or single after the move"
            ))
        })?;
    moved.etag = etag;
    Ok(moved)
}

/// Every stored event of the series `master_id` in `calendar_url` as the
/// server holds it now: its one resource read whole, the head and its changed
/// and cancelled occurrences, under `calendar_id` and the ids a REPORT gave
/// them (`CalendarFeature::get_series_rows`), in the form of `master_id`.
pub async fn series_events(
    client: &Client,
    calendar_url: &Url,
    master_id: &str,
    calendar_id: &str,
    credentials: &Credentials,
    own: &OwnIdentity,
) -> CaldavResult<Vec<Event>> {
    let series_id = cal_core::series_master_id(master_id);
    let resource = resource_url_for_event(calendar_url, series_id)?;
    let (body, etag) = get_resource(client, &resource, credentials).await?;
    let href = decode_event_id(series_id).0.unwrap_or(resource.path());
    let mut events = parse_calendar_data_as(&body, calendar_id, Some(href), own)?;
    for event in &mut events {
        event.etag = etag.clone();
    }
    Ok(events)
}

/// Skip one occurrence of a recurring series: add `occurrence` to the
/// master's EXDATEs, and drop the override that stands in that slot if there
/// is one. An override moved far from its slot is found all the same: it is
/// recognised by its RECURRENCE-ID, the slot, not by where it now starts.
///
/// Nothing else of the resource changes. The EXDATE is inserted as one raw
/// line into the master's own text, so its alarms, its meeting lines and
/// everything Aperio does not model stay as the server wrote them. On the
/// organizer's copy of a meeting an RFC 6638 server then cancels that one
/// occurrence for its guests (§3.2.1.2); on an attendee's copy it declines
/// it. A resource that cannot be read block by block is not written.
///
/// A resource can hold overrides without their master: an invitation to one
/// occurrence of somebody else's series arrives that way. Skipping such an
/// occurrence drops its block, and the resource goes with its last block.
///
/// The final write uses If-Match against the freshly read ETag so a concurrent
/// edit from another client surfaces as a 412 rather than a silent overwrite.
pub async fn add_event_exdate(
    client: &Client,
    calendar_url: &Url,
    event_id: &str,
    occurrence: DateTime<Utc>,
    credentials: &Credentials,
) -> CaldavResult<()> {
    let resource = resource_url_for_event(calendar_url, event_id)?;
    let (body, etag) = get_resource(client, &resource, credentials).await?;

    // Match on the UID component — `event_id` may be the composite
    // `{href}|{uid}` while the freshly-parsed bodies carry bare UIDs.
    let (_, want_uid) = decode_event_id(event_id);
    let blocks =
        vevent_blocks(&body, calendar_url.as_str(), &OwnIdentity::default()).ok_or_else(|| {
            CaldavError::Protocol(format!(
            "event '{event_id}': its resource cannot be read block by block; nothing was changed"
        ))
        })?;
    let in_slot = blocks.iter().find(|b| {
        override_recurrence_id(&b.event.id) == Some(occurrence)
            && cal_core::series_master_id(&b.event.id) == want_uid
    });
    let master = blocks.iter().find(|b| {
        override_recurrence_id(&b.event.id).is_none() && decode_event_id(&b.event.id).1 == want_uid
    });
    let new_body = match master {
        Some(master) => {
            let Some(recurrence) = master.event.recurrence.as_ref() else {
                return Err(CaldavError::Discovery(format!(
                    "event '{event_id}' is not recurring"
                )));
            };
            let excluded = recurrence.exceptions.contains(&occurrence);
            if excluded && in_slot.is_none() {
                // Skipped already and nothing stands in the slot: nothing to
                // write, so nothing is sent (no scheduling message either).
                return Ok(());
            }
            let master_text = &body[master.range.clone()];
            let new_master = if excluded {
                master_text.to_string()
            } else {
                let ending = line_ending(master_text);
                insert_after_head(
                    master_text,
                    &format!("{}{ending}", exdate_line(master_text, occurrence)),
                )
            };
            let mut edits = vec![(master.range.clone(), new_master)];
            if let Some(block) = in_slot {
                edits.push((block.range.clone(), String::new()));
            }
            replace_ranges(&body, edits)
        }
        None => {
            let Some(block) = in_slot else {
                return Err(CaldavError::Discovery(format!(
                    "event '{event_id}' missing from its own resource"
                )));
            };
            if blocks.len() == 1 {
                return delete_resource(client, &resource, etag.as_deref(), credentials).await;
            }
            replace_ranges(&body, vec![(block.range.clone(), String::new())])
        }
    };
    put_resource(client, &resource, new_body, etag.as_deref(), credentials).await?;
    Ok(())
}

/// The `EXDATE` line that excludes `occurrence` from `master`.
///
/// An exception must be written the way the series names its occurrences
/// (RFC 5545 §3.8.5.1): a series whose `DTSTART` is a date is excluded by a
/// date, and a UTC date-time excludes nothing there — the occurrence comes
/// back on the next read, and on a meeting the promised cancellation is never
/// sent. An all-day start is local midnight as an instant, so its date is the
/// date it shows.
fn exdate_line(master: &str, occurrence: DateTime<Utc>) -> String {
    let all_day = component_lines(master).iter().any(|line| {
        line.name == "DTSTART"
            && line
                .param("VALUE")
                .is_some_and(|value| value.eq_ignore_ascii_case("DATE"))
    });
    if all_day {
        // An all-day instant is local midnight (`reference_allday_local_midnight`),
        // so its day is the local one: in Berlin the 16th is stored as the
        // 15th at 23:00 UTC, and `EXDATE;VALUE=DATE:20261115` would exclude
        // nothing at all — the bug this line exists to fix. The day a whole
        // write gives it too (`mapping::all_day_date`).
        format!(
            "EXDATE;VALUE=DATE:{}",
            crate::mapping::all_day_date(occurrence).format("%Y%m%d")
        )
    } else {
        format!("EXDATE:{}", format_utc_compact(occurrence))
    }
}

/// `body` with each range replaced by its text. The ranges must not overlap.
fn replace_ranges(body: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(body.len());
    let mut from = 0;
    for (range, text) in edits {
        out.push_str(&body[from..range.start]);
        out.push_str(&text);
        from = range.end;
    }
    out.push_str(&body[from..]);
    out
}

/// DELETE a resource whose last occurrence was just skipped. A 404 means it is
/// gone already, which is what was asked for.
async fn delete_resource(
    client: &Client,
    resource: &Url,
    etag: Option<&str>,
    credentials: &Credentials,
) -> CaldavResult<()> {
    let mut headers = auth_header(credentials)?;
    if let Some(tag) = etag.and_then(strong) {
        if let Ok(v) = HeaderValue::from_str(tag) {
            headers.insert(IF_MATCH, v);
        }
    }
    let answer = client
        .delete(resource.clone())
        .headers(headers)
        .send_write()
        .await?;
    if answer.response.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    check_write(answer.settled(resource.as_str()).await?).await?;
    Ok(())
}

/// RSVP to a meeting by surgically updating the connected user's
/// `ATTENDEE;PARTSTAT` in the stored `.ics` and PUTting it back. On an
/// RFC 6638 auto-scheduling server (iCloud) the PUT triggers the iTIP
/// `REPLY` to the organizer automatically; `Schedule-Reply: F`
/// suppresses that when `send_response` is false.
///
/// We edit the raw body rather than re-serialising via `event_to_ical`
/// so every server-side property (RRULE, the other attendees, X-props)
/// is preserved untouched — only the matching `PARTSTAT` parameter
/// changes. `base_url` only needs the right scheme+host; the event id's
/// encoded href (absolute path) supplies the resource path.
pub async fn respond_to_event(
    client: &Client,
    base_url: &Url,
    event_id: &str,
    self_email: &str,
    status: AttendeeStatus,
    send_response: bool,
    credentials: &Credentials,
) -> CaldavResult<()> {
    let partstat = self_partstat(status)?;
    let resource = resource_url_for_event(base_url, event_id)?;

    let (body, etag) = get_resource(client, &resource, credentials).await?;
    let new_body = set_self_partstat(&body, self_email, partstat).ok_or_else(|| {
        CaldavError::Protocol(format!(
            "'{self_email}' is not an attendee of event '{event_id}'"
        ))
    })?;
    put_answer(client, resource, new_body, etag, send_response, credentials).await
}

/// Our own `PARTSTAT` for an answer. `NeedsAction` is no answer.
fn self_partstat(status: AttendeeStatus) -> CaldavResult<&'static str> {
    match status {
        AttendeeStatus::Accepted => Ok("ACCEPTED"),
        AttendeeStatus::Declined => Ok("DECLINED"),
        AttendeeStatus::Tentative => Ok("TENTATIVE"),
        AttendeeStatus::NeedsAction => Err(CaldavError::Protocol(
            "cannot RSVP with status needs-action".into(),
        )),
    }
}

/// PUT an answered resource back under the ETag it was read with. On an
/// RFC 6638 server the PUT sends the REPLY; `Schedule-Reply: F` keeps it
/// silent when `send_response` is false.
async fn put_answer(
    client: &Client,
    resource: Url,
    new_body: String,
    etag: Option<String>,
    send_response: bool,
    credentials: &Credentials,
) -> CaldavResult<()> {
    let mut put_headers = auth_header(credentials)?;
    put_headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    if let Some(tag) = etag.as_deref().and_then(strong) {
        if let Ok(v) = HeaderValue::from_str(tag) {
            put_headers.insert(IF_MATCH, v);
        }
    }
    if !send_response {
        // RFC 6638 §8.1: suppress the auto-generated scheduling reply.
        put_headers.insert(
            HeaderName::from_static("schedule-reply"),
            HeaderValue::from_static("F"),
        );
    }
    let what = resource.to_string();
    let put = client
        .put(resource)
        .headers(put_headers)
        .body(new_body)
        .send_write()
        .await?
        .settled(&what)
        .await?;
    check_write(put).await?;
    Ok(())
}

/// RSVP to ONE occurrence of a series: our own `PARTSTAT` set only in the
/// block the occurrence has of its own (its RECURRENCE-ID), and PUT back as
/// [`respond_to_event`] does, so an RFC 6638 server (iCloud) sends the REPLY
/// for that occurrence alone. `Ok(false)` where the occurrence has no block of
/// its own, or names us in none: writing a block for it is an exception of
/// its own, and answering the series instead would answer every occurrence
/// (Toni, 2026-11-30).
#[allow(clippy::too_many_arguments)]
pub async fn respond_to_occurrence(
    client: &Client,
    base_url: &Url,
    series_id: &str,
    slot: DateTime<Utc>,
    self_email: &str,
    status: AttendeeStatus,
    send_response: bool,
    credentials: &Credentials,
    own: &OwnIdentity,
) -> CaldavResult<bool> {
    let partstat = self_partstat(status)?;
    let resource = resource_url_for_event(base_url, series_id)?;
    // The collection the resource sits in names its blocks' calendar.
    let calendar = resource
        .join("./")
        .map_err(|err| CaldavError::Config(format!("no collection for {resource}: {err}")))?;
    let (body, etag) = get_resource(client, &resource, credentials).await?;
    let blocks = vevent_blocks(&body, calendar.as_str(), own).ok_or_else(|| {
        CaldavError::Protocol(format!(
            "the resource of {series_id} cannot be read block by block"
        ))
    })?;
    let (_, uid) = decode_event_id(series_id);
    let Some(block) = blocks.iter().find(|b| {
        override_recurrence_id(&b.event.id) == Some(slot)
            && cal_core::series_master_id(&b.event.id) == uid
    }) else {
        return Ok(false);
    };
    let Some(answered) = set_attendee_partstat(&body, self_email, partstat, Some(&block.range))
    else {
        return Ok(false);
    };
    put_answer(client, resource, answered, etag, send_response, credentials).await?;
    Ok(true)
}

/// Surgically set `PARTSTAT` on the `ATTENDEE` line whose value matches
/// `email`, leaving every other line (and its folding) untouched.
/// Returns `None` when no matching attendee is present. Only the edited
/// ATTENDEE line is unfolded — typical attendee lines fit one physical
/// line, so we emit it unfolded and pass everything else through
/// verbatim.
fn set_self_partstat(body: &str, email: &str, partstat: &str) -> Option<String> {
    set_attendee_partstat(body, email, partstat, None)
}

/// [`set_self_partstat`] for any address, in every VEVENT of `body` or, with
/// `only`, in the one VEVENT that stands at that range.
fn set_attendee_partstat(
    body: &str,
    email: &str,
    partstat: &str,
    only: Option<&Range<usize>>,
) -> Option<String> {
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for component in component_ranges(body, "VEVENT") {
        if only.is_some_and(|range| *range != component) {
            continue;
        }
        let block = &body[component.clone()];
        let ending = line_ending(block);
        for line in component_lines(block) {
            // Only the event's own rows: an `ACTION:EMAIL` alarm carries
            // ATTENDEE lines of its own, and they have no PARTSTAT to set
            // (RFC 5545 §3.6.6). `component_lines` skips nested components.
            //
            // And only the row that NAMES this address: a substring match
            // would also flip `atoni@x` when answering as `toni@x`. A row
            // written as a principal path carries the address in its EMAIL
            // parameter, which is how iCloud writes it.
            fn address(value: &str) -> &str {
                strip_mailto_scheme(value).unwrap_or(value).trim()
            }
            let names_self = same_address(address(&line.value), address(email))
                || line
                    .param("EMAIL")
                    .is_some_and(|param| same_address(address(param), address(email)));
            if line.name != "ATTENDEE" || !names_self {
                continue;
            }
            let text = &block[line.range.clone()];
            let rewritten = fold(&replace_partstat(&unfold(text), partstat), ending);
            let at = component.start + line.range.start;
            edits.push((at..component.start + line.range.end, rewritten));
        }
    }
    (!edits.is_empty()).then(|| replace_ranges(body, edits))
}

/// Enter a guest's answer at a meeting invited by file
/// (DESIGN-invitation-file.md, stage 6): the `PARTSTAT` on the guest's
/// `ATTENDEE` row — in the series head and every changed occurrence for an
/// answer to the whole meeting, or only in the changed occurrence whose slot
/// `occurrence` names. The raw body is edited as for an RSVP, so nothing else
/// the server keeps changes, and PUT back under the ETag it was read with. A
/// meeting invited by file names no organizer, so the server schedules
/// nothing: iCloud keeps the answer and sends no mail (measured, round 6).
///
/// `Ok(false)` with nothing written when no row names the guest where the
/// answer belongs — also for an occurrence that has no changed copy of its
/// own. The host then keeps the answer itself.
#[allow(clippy::too_many_arguments)]
pub async fn record_guest_answer(
    client: &Client,
    calendar: &Url,
    event_id: &str,
    address: &str,
    status: AttendeeStatus,
    occurrence: Option<DateTime<Utc>>,
    credentials: &Credentials,
    own: &OwnIdentity,
) -> CaldavResult<bool> {
    let partstat = match status {
        AttendeeStatus::Accepted => "ACCEPTED",
        AttendeeStatus::Declined => "DECLINED",
        AttendeeStatus::Tentative => "TENTATIVE",
        AttendeeStatus::NeedsAction => {
            return Err(CaldavError::Protocol(
                "a guest's answer cannot be needs-action".into(),
            ));
        }
    };
    let series_id = cal_core::series_master_id(event_id);
    let resource = resource_url_for_event(calendar, series_id)?;
    let (body, etag) = get_resource(client, &resource, credentials).await?;
    let only = match occurrence {
        None => None,
        Some(slot) => {
            let blocks = vevent_blocks(&body, calendar.as_str(), own).ok_or_else(|| {
                CaldavError::Protocol(format!(
                    "the resource of {series_id} cannot be read block by block"
                ))
            })?;
            let (_, uid) = decode_event_id(series_id);
            let block = blocks.iter().find(|b| {
                override_recurrence_id(&b.event.id) == Some(slot)
                    && cal_core::series_master_id(&b.event.id) == uid
            });
            match block {
                Some(block) => Some(block.range.clone()),
                None => return Ok(false),
            }
        }
    };
    let Some(answered) = set_attendee_partstat(&body, address, partstat, only.as_ref()) else {
        return Ok(false);
    };
    put_resource(client, &resource, answered, etag.as_deref(), credentials).await?;
    Ok(true)
}

/// Replace (or insert) the `PARTSTAT` parameter on a single logical
/// content line. The property value (after the first unquoted `:`) is
/// left intact, including its `mailto:` colon.
fn replace_partstat(line: &str, partstat: &str) -> String {
    let Some(colon) = line.find(':') else {
        return line.to_string();
    };
    let (head, value) = line.split_at(colon); // value starts at ':'
    let mut found = false;
    let rebuilt: Vec<String> = head
        .split(';')
        .enumerate()
        .map(|(i, p)| {
            if i > 0 && p.to_ascii_uppercase().starts_with("PARTSTAT=") {
                found = true;
                format!("PARTSTAT={partstat}")
            } else {
                p.to_string()
            }
        })
        .collect();
    let mut head = rebuilt.join(";");
    if !found {
        head.push_str(&format!(";PARTSTAT={partstat}"));
    }
    format!("{head}{value}")
}

fn resource_url(calendar_url: &Url, uid: &str) -> CaldavResult<Url> {
    // CalDAV resource URLs are `<collection>/<slug>.ics`. The UID
    // makes a stable slug — collisions are vanishingly unlikely
    // because we mint UIDs as UUIDv4 + the Aperio domain suffix.
    // We percent-encode the slug to keep characters like `@` safe.
    let slug = format!("{}.ics", urlencoding(uid));
    calendar_url.join(&slug).map_err(Into::into)
}

/// Resolve the absolute URL of an event resource. Prefers the
/// server-provided href encoded into the id by `map_event`
/// (`{href}|{uid}`); falls back to the legacy `{collection}/{uid}.ics`
/// shape for freshly-created or older bare-UID ids. Mirrors
/// `tasks::resource_url_for_task`.
fn resource_url_for_event(calendar_url: &Url, event_id: &str) -> CaldavResult<Url> {
    let (href, uid) = decode_event_id(event_id);
    if let Some(href) = href {
        // `Url::join` resolves both absolute-path ("/calendars/…") and
        // absolute-URL hrefs against the collection base.
        return calendar_url.join(href).map_err(Into::into);
    }
    resource_url(calendar_url, uid)
}

/// Whether a UID makes a resource name of its own: the characters a minted
/// one uses, and short enough for any server's path.
fn is_plain_slug(uid: &str) -> bool {
    uid.len() <= 200
        && uid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'@'))
}

/// Tiny percent-encoder for a resource slug, shared by the event, task and
/// contact writers. We avoid pulling in `percent-encoding` for it — only `@`,
/// `:` and a few other ASCII punctuation marks are at risk in practical UIDs.
pub(crate) fn urlencoding(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn extract_etag(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// The outcome of a write (PUT or DELETE), reading the body only when it
/// failed. Returns the new ETag on success. A 403 is the server refusing this
/// change, not the credentials, which fail with a 401 (RFC 6638 names its
/// preconditions in a `DAV:error` body, e.g. §3.2.2.1
/// `allowed-attendee-scheduling-object-change`). Any other failure keeps the
/// start of the server's text.
async fn check_write(response: reqwest::Response) -> CaldavResult<Option<String>> {
    let status = response.status();
    if status.is_success() {
        return Ok(extract_etag(&response));
    }
    // A 429 did nothing: a busy server, with the wait it names.
    if let Some(busy) = crate::http::busy_answer(&response) {
        return Err(busy);
    }
    let body = response.text().await.unwrap_or_default();
    if status == StatusCode::FORBIDDEN {
        let body: String = body.chars().take(4096).collect();
        let (refusal, condition) = match crate::xml::dav_error_condition(&body) {
            Some(condition) if condition == "allowed-attendee-scheduling-object-change" => {
                (WriteRefusal::ReplyOnlyInvitation, condition)
            }
            // RFC 4791 §5.3.2.1: another resource in the calendar holds the
            // UID a create asked to keep (an import).
            Some(condition) if condition == "no-uid-conflict" => {
                (WriteRefusal::UidTaken, condition)
            }
            Some(condition) => (WriteRefusal::ServerRefused, condition),
            None => (WriteRefusal::ServerRefused, "HTTP 403".to_string()),
        };
        return Err(CaldavError::refused(refusal, condition));
    }
    // The same precondition answered as 409, which RFC 4791 allows too.
    if status == StatusCode::CONFLICT {
        let head: String = body.chars().take(4096).collect();
        if crate::xml::dav_error_condition(&head).as_deref() == Some("no-uid-conflict") {
            return Err(CaldavError::Refused {
                class: cal_core::ErrorClass::Conflict,
                refusal: WriteRefusal::UidTaken,
                detail: "no-uid-conflict".into(),
            });
        }
    }
    Err(CaldavError::Http {
        status: status.as_u16(),
        message: if body.is_empty() {
            status.canonical_reason().unwrap_or("").to_string()
        } else {
            body.chars().take(200).collect()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    // Only the tests still call the preservation-free renderer directly.
    use crate::config::{AuthKind, CaldavAccountConfig};
    use crate::mapping::event_to_ical;
    use cal_core::EventRecurrence;
    use chrono::{Local, TimeZone};
    use mockito::Server;

    /// A CalDAV error as the core reads it: its kind and its log text. A
    /// refusal reaches the core as its facts (stage 2-2c): the refusal they
    /// name is the one the text shows, and a text without one names none.
    fn said(err: CaldavError) -> (&'static str, String) {
        let core = crate::to_core_error(err);
        let shown = WriteRefusal::ALL
            .into_iter()
            .find(|refusal| core.message().starts_with(&format!("{}:", refusal.token())));
        assert_eq!(core.refusal(), shown, "{core:?}");
        (core.code(), core.message().to_string())
    }

    #[test]
    fn set_self_partstat_updates_only_the_matching_attendee() {
        let body = "BEGIN:VCALENDAR\r
BEGIN:VEVENT\r
UID:mtg-1\r
SUMMARY:Planning\r
ORGANIZER;CN=Boss:mailto:boss@example.com\r
ATTENDEE;CN=Boss;PARTSTAT=ACCEPTED:mailto:boss@example.com\r
ATTENDEE;CN=Me;PARTSTAT=NEEDS-ACTION:mailto:me@example.com\r
END:VEVENT\r
END:VCALENDAR\r
";
        let out = set_self_partstat(body, "me@example.com", "DECLINED").unwrap();
        // Our row flipped to DECLINED…
        assert!(out.contains("ATTENDEE;CN=Me;PARTSTAT=DECLINED:mailto:me@example.com"));
        // …the organizer's row is untouched…
        assert!(out.contains("ATTENDEE;CN=Boss;PARTSTAT=ACCEPTED:mailto:boss@example.com"));
        // …and the rest of the body is intact.
        assert!(out.contains("SUMMARY:Planning"));
        assert!(out.contains("ORGANIZER;CN=Boss:mailto:boss@example.com"));
    }

    #[test]
    fn set_self_partstat_inserts_when_absent_and_reports_no_match() {
        let body = "BEGIN:VEVENT\r\nATTENDEE;CN=Me:mailto:me@example.com\r\nEND:VEVENT\r\n";
        let out = set_self_partstat(body, "me@example.com", "TENTATIVE").unwrap();
        assert!(out.contains("ATTENDEE;CN=Me;PARTSTAT=TENTATIVE:mailto:me@example.com"));
        // A non-attendee yields None (so the caller can surface a clear error).
        assert!(set_self_partstat(body, "stranger@example.com", "ACCEPTED").is_none());
    }

    fn creds(server_url: &str) -> Credentials {
        Credentials::new(
            CaldavAccountConfig {
                server_url: server_url.into(),
                username: "alice".into(),
                auth_kind: AuthKind::Basic,
            },
            "hunter2".into(),
        )
    }

    fn client() -> Client {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
    }

    const REPORT_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/alice/work/event-1.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"abc-123"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VEVENT
UID:event-1@aperio
SUMMARY:Standup
DTSTART:20260520T080000Z
DTEND:20260520T083000Z
END:VEVENT
END:VCALENDAR</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
  <d:response>
    <d:href>/calendars/alice/work/event-2.ics</d:href>
    <d:propstat><d:prop>
      <d:getetag>"def-456"</d:getetag>
      <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VEVENT
UID:event-2@aperio
SUMMARY:Lunch
DTSTART:20260520T120000Z
DTEND:20260520T130000Z
END:VEVENT
END:VCALENDAR</c:calendar-data>
    </d:prop></d:propstat>
  </d:response>
</d:multistatus>"#;

    #[tokio::test]
    async fn get_events_returns_mapped_events_with_etags() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("REPORT", "/calendars/alice/work/")
            .match_header("depth", "1")
            .with_status(207)
            .with_body(REPORT_RESPONSE)
            .create_async()
            .await;

        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let range = DateRange::new(
            Utc.with_ymd_and_hms(2026, 5, 20, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 5, 21, 0, 0, 0).unwrap(),
        );
        let events = report_events(&client(), &cal_url, range, &creds(&server.url()))
            .await
            .and_then(|entries| {
                events_from_entries(entries, cal_url.as_str(), &OwnIdentity::default(), None)
            })
            .unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].title, "Standup");
        assert_eq!(events[0].etag.as_deref(), Some("\"abc-123\""));
        assert_eq!(events[1].title, "Lunch");
        assert_eq!(events[1].etag.as_deref(), Some("\"def-456\""));
        // Each event's calendar_id is stamped to the collection URL.
        assert!(events[0].calendar_id.ends_with("/calendars/alice/work/"));
    }

    fn sample_new_event() -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Standup".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 20, 8, 30, 0).unwrap(),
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
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    #[tokio::test]
    async fn create_event_puts_with_if_none_match_and_returns_etag() {
        let mut server = Server::new_async().await;
        let m = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .match_header("if-none-match", "*")
            .with_status(201)
            .with_header("etag", "\"server-etag-1\"")
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let created = create_event(
            &client(),
            &cal_url,
            sample_new_event(),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        m.assert_async().await;
        // Its address and the UID it wrote, which the next read gives as well.
        let uid = created.ical_uid.as_deref().unwrap();
        assert!(uid.ends_with("@aperio"));
        let slug = uid.replace('@', "%40");
        let id = format!("/calendars/alice/work/{slug}.ics|{uid}");
        assert_eq!(created.id, id);
        assert_eq!(created.etag.as_deref(), Some("\"server-etag-1\""));
        assert_eq!(created.calendar_id, cal_url.to_string());
    }

    const KEY: &str = "018F3C2A-5D6E-7F80-91A2-B3C4D5E6F708";
    const KEY_UID: &str = "018f3c2a-5d6e-7f80-91a2-b3c4d5e6f708@aperio";
    const KEY_PATH: &str =
        "/calendars/alice/work/018f3c2a-5d6e-7f80-91a2-b3c4d5e6f708%40aperio.ics";

    fn key_id() -> String {
        format!("{KEY_PATH}|{KEY_UID}")
    }

    fn keyed() -> NewEvent {
        NewEvent {
            key: Some(KEY.into()),
            resumes: None,
            ..sample_new_event()
        }
    }

    /// The key names the event, so a second try meets the first one's
    /// resource: made, and not made twice. A server that failed may have saved
    /// it all the same: its resource says so. Whatever the answer leaves open
    /// is asked for once, and a refusal is one.
    #[tokio::test]
    async fn a_create_without_a_clear_answer_looks_for_its_event() {
        // What the PUT answers, what the resource's GET does (0: not asked),
        // and the error it ends as (None: made).
        for (put, get, ends) in [
            (201, 0, None),
            (412, 200, None),
            (412, 404, Some(Some(412))),
            (412, 500, Some(None)),
            (500, 200, None),
            (504, 200, None),
            (503, 404, Some(Some(503))),
            (503, 410, Some(Some(503))),
            (500, 403, Some(Some(500))),
            (400, 0, Some(Some(400))),
        ] {
            let mut server = Server::new_async().await;
            let sent = server
                .mock("PUT", KEY_PATH)
                .match_header("if-none-match", "*")
                .match_body(mockito::Matcher::Regex(format!("UID:{KEY_UID}\r\n")))
                .with_status(put)
                .expect(1)
                .create_async()
                .await;
            let asked = server
                .mock("GET", KEY_PATH)
                .with_status(if get == 0 { 500 } else { get })
                .with_body("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n")
                .expect(usize::from(get != 0))
                .create_async()
                .await;
            let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let created = create_event(
                &client(),
                &cal_url,
                keyed(),
                &creds(&server.url()),
                &WriteCtx::default(),
            )
            .await;
            sent.assert_async().await;
            asked.assert_async().await;
            let what = format!("{put} {get}");
            match (created, ends) {
                (Ok(created), None) => assert_eq!(created.id, key_id(), "{what}"),
                (Err(CaldavError::Http { status, .. }), Some(Some(as_was))) => {
                    assert_eq!(status, as_was, "{what}")
                }
                (Err(CaldavError::Network(_)), Some(None)) => {}
                (other, _) => panic!("{what}: {other:?}"),
            }
        }
    }

    /// Neither the PUT nor its replay was answered: its resource stands, so it
    /// was made, and its invitations went out once.
    #[tokio::test]
    async fn a_create_no_answer_came_to_is_found_by_its_resource() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for (answer, made) in [
            (
                &b"HTTP/1.1 200 OK\r\ncontent-length: 17\r\n\r\nBEGIN:VCALENDAR\r\n"[..],
                true,
            ),
            // A proxy's own page is no calendar.
            (
                b"HTTP/1.1 200 OK\r\ncontent-length: 8\r\n\r\nSign in\n",
                false,
            ),
            (
                b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n",
                false,
            ),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move {
                loop {
                    let (mut sock, _) = listener.accept().await.unwrap();
                    let mut buf = [0u8; 4096];
                    let read = sock.read(&mut buf).await.unwrap_or(0);
                    if buf[..read].starts_with(b"GET ") {
                        let _ = sock.write_all(answer).await;
                        let _ = sock.shutdown().await;
                    }
                }
            });
            let cal_url = Url::parse(&format!("{base}/calendars/alice/work/")).unwrap();
            let created = create_event(
                &client(),
                &cal_url,
                sample_new_event(),
                &creds(&base),
                &WriteCtx::default(),
            )
            .await;
            match created {
                Ok(created) => assert!(made && created.etag.is_none()),
                Err(CaldavError::Network(_)) => assert!(!made),
                Err(other) => panic!("{other:?}"),
            }
        }
    }

    /// Without a key Aperio named the resource too: a 412 says that a copy of
    /// this request made it, and the resource tells.
    #[tokio::test]
    async fn a_412_without_a_key_is_decided_by_the_resource() {
        for (status, made) in [(200, true), (404, false)] {
            let mut server = Server::new_async().await;
            let put = server
                .mock("PUT", mockito::Matcher::Any)
                .with_status(412)
                .expect(1)
                .create_async()
                .await;
            server
                .mock("GET", mockito::Matcher::Any)
                .with_status(status)
                .with_body("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n")
                .create_async()
                .await;
            let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let created = create_event(
                &client(),
                &cal_url,
                sample_new_event(),
                &creds(&server.url()),
                &WriteCtx::default(),
            )
            .await;
            assert_eq!(created.is_ok(), made, "{status}: {created:?}");
            put.assert_async().await;
        }
    }

    /// Whether an earlier try made the event, by the resource its key names.
    #[tokio::test]
    async fn an_event_an_earlier_try_made_is_found_by_its_key() {
        for (status, found) in [
            (200, Some(Some(key_id()))),
            (404, Some(None)),
            (410, Some(None)),
            (403, None),
        ] {
            let mut server = Server::new_async().await;
            let asked = server
                .mock("GET", KEY_PATH)
                .with_status(status)
                .with_body("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n")
                .expect(1)
                .create_async()
                .await;
            let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let answer = created_event_id(&client(), &cal_url, KEY, &creds(&server.url())).await;
            asked.assert_async().await;
            match found {
                Some(found) => assert_eq!(answer.unwrap(), found, "{status}"),
                None => assert!(answer.is_err(), "{status}"),
            }
        }
    }

    fn imported(uid: &str) -> NewEvent {
        NewEvent {
            uid_to_keep: Some(uid.into()),
            ..sample_new_event()
        }
    }

    /// An imported appointment keeps its file's UID (I4): it names the
    /// resource, as a minted one does, and the event.
    #[tokio::test]
    async fn create_event_keeps_a_given_uid() {
        let mut server = Server::new_async().await;
        let m = server
            .mock("PUT", "/calendars/alice/work/imported-1%40example.test.ics")
            .match_header("if-none-match", "*")
            .match_body(mockito::Matcher::Regex(
                "UID:imported-1@example.test\r\n".into(),
            ))
            .with_status(201)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let created = create_event(
            &client(),
            &cal_url,
            imported(" imported-1@example.test "),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        m.assert_async().await;
        let resource = "/calendars/alice/work/imported-1%40example.test.ics";
        assert_eq!(created.id, format!("{resource}|imported-1@example.test"));
        assert_eq!(created.ical_uid.as_deref(), Some("imported-1@example.test"));
    }

    /// A UID that is no plain resource name — a `/`, which some servers refuse
    /// encoded in a path, a `|` the id splits at — goes into a resource of its
    /// own name, and the id says which.
    #[tokio::test]
    async fn create_event_puts_an_odd_uid_into_a_fresh_resource() {
        let mut server = Server::new_async().await;
        let m = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/[0-9a-f-]{36}\.ics$".into()),
            )
            .match_body(mockito::Matcher::Regex("UID:outlook/1|2\r\n".into()))
            .with_status(201)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let created = create_event(
            &client(),
            &cal_url,
            imported("outlook/1|2"),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        m.assert_async().await;
        let (href, uid) = decode_event_id(&created.id);
        assert!(
            href.is_some_and(|h| h.starts_with("/calendars/alice/work/") && h.ends_with(".ics")),
            "{}",
            created.id
        );
        assert_eq!(uid, "outlook/1|2");
        assert_eq!(created.ical_uid.as_deref(), Some("outlook/1|2"));
    }

    /// The calendar holds the appointment already: the resource its UID names
    /// is there (412), or the server finds the UID in another one (RFC 4791
    /// `no-uid-conflict`, as 403 or 409). Each says so, in the core's words.
    #[tokio::test]
    async fn create_event_says_when_the_kept_uid_is_taken() {
        let condition = r#"<?xml version="1.0"?><d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><c:no-uid-conflict><d:href>/calendars/alice/work/other.ics</d:href></c:no-uid-conflict></d:error>"#;
        for (status, body, uid) in [
            (412, "", "imported-1@example.test"),
            (403, condition, "outlook/1|2"),
            (409, condition, "outlook/1|2"),
        ] {
            let mut server = Server::new_async().await;
            server
                .mock("PUT", mockito::Matcher::Any)
                .with_status(status)
                .with_body(body)
                .create_async()
                .await;
            let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let err = create_event(
                &client(),
                &cal_url,
                imported(uid),
                &creds(&server.url()),
                &WriteCtx::default(),
            )
            .await
            .unwrap_err();
            let expected = match status {
                403 => ("forbidden", "uid-taken: no-uid-conflict".to_string()),
                412 => ("conflict", format!("uid-taken: {uid}")),
                _ => ("conflict", "uid-taken: no-uid-conflict".to_string()),
            };
            assert_eq!(said(err), expected, "{status}");
        }
    }

    /// A weekly series in Berlin from 1 June 2026, 8 June deleted, with
    /// `rows` as the occurrences changed on their own.
    fn series_with(rows: Vec<Event>) -> NewEvent {
        NewEvent {
            start: Utc.with_ymd_and_hms(2026, 6, 1, 7, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 6, 1, 7, 30, 0).unwrap(),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: vec![Utc.with_ymd_and_hms(2026, 6, 8, 7, 0, 0).unwrap()],
            }),
            changed_occurrences: rows,
            ..sample_new_event()
        }
    }

    /// The occurrence at `slot` of the series the rows come from, changed: a
    /// title of its own, half an hour from `start` in `zone`.
    fn changed(slot: DateTime<Utc>, title: &str, start: DateTime<Utc>, zone: &str) -> Event {
        Event {
            id: format!(
                "/other/work/old.ics|old@x{}{}",
                cal_core::OVERRIDE_ID_MARKER,
                slot.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
            ),
            title: title.into(),
            start,
            end: start + chrono::Duration::minutes(30),
            tzid: Some(zone.into()),
            end_tzid: Some(zone.into()),
            ..sample_existing_event(&Url::parse("https://other.example/other/work/").unwrap())
        }
    }

    fn june(day: u32, hour: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, day, hour, 0, 0).unwrap()
    }

    /// `body` as Aperio reads it back.
    fn read_back(body: &str) -> Vec<Event> {
        crate::mapping::parse_calendar_data_as(body, "cal", None, &OwnIdentity::default()).unwrap()
    }

    /// A series and its changed occurrences go out in one PUT, and read back
    /// as the rows they were, under the new series: each names its own slot,
    /// keeps its own zone, and the resource defines every zone once. The
    /// deleted occurrence stays deleted.
    #[tokio::test]
    async fn a_new_series_brings_its_changed_occurrences_in_one_put() {
        use std::sync::{Arc, Mutex};
        let mut server = Server::new_async().await;
        let seen = Arc::new(Mutex::new(String::new()));
        let sink = Arc::clone(&seen);
        let put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .match_header("if-none-match", "*")
            .expect(1)
            .with_status(201)
            .with_body_from_request(move |request| {
                *sink.lock().unwrap() = request.utf8_lossy_body().unwrap().into_owned();
                Vec::new()
            })
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let moved = Event {
            reminders: vec![cal_core::Reminder {
                kind: cal_core::ReminderKind::Relative { minutes_before: 15 },
                sound: None,
            }],
            ..changed(june(15, 7), "Moved", june(19, 12), "Europe/Berlin")
        };
        let created = create_event(
            &client(),
            &cal_url,
            series_with(vec![
                moved.clone(),
                changed(june(22, 7), "From Tokyo", june(22, 8), "Asia/Tokyo"),
            ]),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        put.assert_async().await;

        let sent = seen.lock().unwrap().clone();
        assert_eq!(sent.matches("BEGIN:VEVENT").count(), 3, "{sent}");
        for zone in ["Europe/Berlin", "Asia/Tokyo"] {
            assert_eq!(
                sent.matches(&format!("\r\nTZID:{zone}\r\n")).count(),
                1,
                "{sent}"
            );
        }
        assert!(
            sent.contains("RECURRENCE-ID;TZID=Europe/Berlin:20260615T090000\r\n"),
            "{sent}"
        );
        assert!(
            sent.contains("RECURRENCE-ID;TZID=Europe/Berlin:20260622T090000\r\n"),
            "{sent}"
        );
        let read = read_back(&sent);
        let [series, first, second] = read.as_slice() else {
            panic!("three events: {read:?}");
        };
        // Read without the address it is kept at.
        let uid = created.ical_uid.clone().unwrap();
        assert_eq!(series.id, uid);
        assert_eq!(series.recurrence.as_ref().unwrap().exceptions, [june(8, 7)]);
        let slot = |id: &str| {
            cal_core::split_override_id(id)
                .unwrap()
                .map(|(s, at)| (s.to_string(), at))
        };
        assert_eq!(slot(&first.id), Some((uid.clone(), june(15, 7))));
        assert_eq!(
            (
                first.title.as_str(),
                first.start,
                first.end,
                &first.reminders
            ),
            ("Moved", moved.start, moved.end, &moved.reminders)
        );
        assert_eq!(slot(&second.id), Some((uid, june(22, 7))));
        assert_eq!(
            (second.title.as_str(), second.start, second.tzid.as_deref()),
            ("From Tokyo", june(22, 8), Some("Asia/Tokyo"))
        );
    }

    /// Each occurrence is named in the form of the series' own start: as a
    /// day where the series is all-day, as an instant where it names no zone.
    #[test]
    fn a_brought_occurrence_is_named_as_the_series_starts() {
        let day = |d: u32| {
            Local
                .with_ymd_and_hms(2026, 6, d, 0, 0, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        let row = Event {
            all_day: true,
            tzid: None,
            end_tzid: None,
            end: day(18),
            ..changed(day(15), "Moved", day(17), "Europe/Berlin")
        };
        let all_day = NewEvent {
            start: day(1),
            end: day(2),
            all_day: true,
            tzid: None,
            end_tzid: None,
            ..series_with(vec![row])
        };
        let body = new_event_body("uid-1", &all_day, &WriteCtx::default())
            .unwrap()
            .body;
        assert!(
            body.contains("RECURRENCE-ID;VALUE=DATE:20260615\r\n"),
            "{body}"
        );
        assert_eq!(read_back(&body)[1].start, day(17), "{body}");

        let utc = NewEvent {
            tzid: None,
            end_tzid: None,
            ..series_with(vec![changed(
                june(15, 7),
                "Moved",
                june(19, 12),
                "Europe/Berlin",
            )])
        };
        let body = new_event_body("uid-1", &utc, &WriteCtx::default())
            .unwrap()
            .body;
        assert!(
            body.contains("RECURRENCE-ID:20260615T070000Z\r\n"),
            "{body}"
        );
        // The zone only the occurrence names is defined as well.
        assert_eq!(body.matches("\r\nTZID:Europe/Berlin\r\n").count(), 1);
    }

    /// The one definition of a zone serves every block of the new resource:
    /// Jerusalem's changes are listed one by one, and a list for the series'
    /// own years would end before the occurrence changed in July 2040.
    #[test]
    fn a_new_series_defines_its_zone_for_the_years_of_its_occurrences() {
        let slot = Utc.with_ymd_and_hms(2040, 7, 2, 7, 0, 0).unwrap();
        let moved = Utc.with_ymd_and_hms(2040, 7, 2, 9, 0, 0).unwrap();
        let start = Utc.with_ymd_and_hms(2026, 1, 5, 8, 0, 0).unwrap();
        let series = NewEvent {
            start,
            end: start + chrono::Duration::minutes(30),
            tzid: Some("Asia/Jerusalem".into()),
            end_tzid: Some("Asia/Jerusalem".into()),
            ..series_with(vec![changed(slot, "Later", moved, "Asia/Jerusalem")])
        };
        let body = new_event_body("uid-1", &series, &WriteCtx::default())
            .unwrap()
            .body;
        assert_eq!(body.matches("BEGIN:VTIMEZONE").count(), 1, "{body}");
        let wall =
            chrono::NaiveDateTime::parse_from_str("2040-07-02 12:00", "%Y-%m-%d %H:%M").unwrap();
        assert_eq!(
            ZoneDefinitions::from_body(&body).resolve("Asia/Jerusalem", wall),
            Some(moved),
            "{body}"
        );
    }

    /// Who a changed occurrence names: its own guests, under the organizer of
    /// the series, so the resource can be written again.
    #[test]
    fn a_brought_occurrence_names_its_own_guests_as_the_series_does() {
        const ANA: &str =
            "ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:ana@example.net";
        const BEN: &str =
            "ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:ben@example.net";
        const OWN: &str = "ORGANIZER:mailto:toni@example.org";
        let guests = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        // `Ben` comes to this one occurrence only.
        let row = Event {
            attendees: guests(&["ana@example.net", "ben@example.net"]),
            ..changed(june(15, 7), "Moved", june(19, 12), "Europe/Berlin")
        };
        let lines = |event: &NewEvent| {
            let made = new_event_body("uid-1", event, &kept_ctx()).unwrap();
            let blocks: Vec<Vec<String>> = component_ranges(&made.body, "VEVENT")
                .into_iter()
                .map(|range| people_lines(&made.body[range]))
                .collect();
            (blocks, made)
        };

        let invited = NewEvent {
            attendees: guests(&["ana@example.net"]),
            send_invitations: true,
            ..series_with(vec![row.clone()])
        };
        let (blocks, _) = lines(&invited);
        assert_eq!(blocks, [vec![OWN, ANA], vec![OWN, ANA, BEN]]);

        // The guests of one occurrence alone make the series a meeting too.
        let (blocks, made) = lines(&NewEvent {
            attendees: Vec::new(),
            ..invited.clone()
        });
        assert_eq!(blocks, [vec![OWN], vec![OWN, ANA, BEN]]);
        assert_eq!(made.organizer.as_deref(), Some("toni@example.org"));

        let (blocks, made) = lines(&NewEvent {
            invites_by_file: true,
            ..invited.clone()
        });
        assert_eq!(blocks, [vec![ANA], vec![ANA, BEN]]);
        assert!(made.by_file);

        // Nobody is told, so nobody is named.
        let (blocks, made) = lines(&NewEvent {
            send_invitations: false,
            ..invited
        });
        assert_eq!(blocks, [Vec::<String>::new(), Vec::new()]);
        assert_eq!(made.organizer, None);

        // Someone else's meeting stays theirs in every block.
        let (blocks, made) = lines(&NewEvent {
            recurrence: series_with(Vec::new()).recurrence,
            changed_occurrences: vec![row],
            ..kept_invitation(&["ana@example.net"], "boss@example.net")
        });
        assert!(made.someone_elses);
        for block in &blocks {
            assert_eq!(
                block[0],
                "ORGANIZER;SCHEDULE-AGENT=CLIENT:mailto:boss@example.net"
            );
        }
        assert_eq!((blocks[0].len(), blocks[1].len()), (3, 4), "{blocks:?}");
    }

    /// iCloud: Apple's silent alarm stands in every block, and no colour goes
    /// out with one, the series' or an occurrence's. A server that stores
    /// colours gets both.
    #[tokio::test]
    async fn a_brought_occurrence_follows_the_servers_ways() {
        use std::sync::{Arc, Mutex};
        let mut server = Server::new_async().await;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let _put = server
            .mock("PUT", mockito::Matcher::Any)
            .with_status(201)
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                sink.lock().unwrap().push(body);
                Vec::new()
            })
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let row = Event {
            color_hex: Some("#ff0000".into()),
            ..changed(june(15, 7), "Moved", june(19, 12), "Europe/Berlin")
        };
        let series = NewEvent {
            color_hex: Some("#00ff00".into()),
            ..series_with(vec![row])
        };
        let colours = WriteCtx {
            writes_color: true,
            ..WriteCtx::default()
        };
        for ctx in [&apple_ctx(), &colours] {
            create_event(
                &client(),
                &cal_url,
                series.clone(),
                &creds(&server.url()),
                ctx,
            )
            .await
            .unwrap();
        }
        let bodies = seen.lock().unwrap().clone();
        assert_eq!(bodies[0].matches(SILENT).count(), 2, "{}", bodies[0]);
        assert!(!bodies[0].contains("COLOR"), "{}", bodies[0]);
        assert_eq!(bodies[1].matches(SILENT).count(), 0, "{}", bodies[1]);
        for colour in ["COLOR:#00ff00\r\n", "COLOR:#ff0000\r\n"] {
            assert_eq!(bodies[1].matches(colour).count(), 1, "{}", bodies[1]);
        }
    }

    /// A UID that is no plain resource name stands in every block as the
    /// series has it, not as the id spells it.
    #[test]
    fn a_brought_occurrence_shares_an_odd_uid() {
        let series = series_with(vec![changed(
            june(15, 7),
            "Moved",
            june(19, 12),
            "Europe/Berlin",
        )]);
        let body = new_event_body(
            "/calendars/alice/work/6f1c.ics|outlook/1|2",
            &series,
            &WriteCtx::default(),
        )
        .unwrap()
        .body;
        assert_eq!(body.matches("\r\nUID:outlook/1|2\r\n").count(), 2, "{body}");
    }

    /// 02:30 on the day the clocks go back is there twice: an occurrence at
    /// either is named by its instant, and reads back as that one.
    #[test]
    fn a_brought_occurrence_in_the_repeated_hour_is_named_by_its_instant() {
        for hour in [0, 1] {
            let slot = Utc.with_ymd_and_hms(2026, 10, 25, hour, 30, 0).unwrap();
            let row = changed(slot, "Moved", june(19, 12), "Europe/Berlin");
            let body = new_event_body("uid-1", &series_with(vec![row]), &WriteCtx::default())
                .unwrap()
                .body;
            let named = format!("RECURRENCE-ID:20261025T0{hour}3000Z\r\n");
            assert!(body.contains(&named), "{body}");
            let read = read_back(&body);
            let (_, back) = cal_core::split_override_id(&read[1].id).unwrap().unwrap();
            assert_eq!(back, slot, "{body}");
        }
    }

    /// An occurrence that cannot be named refuses the create before anything
    /// is sent: written without it, it would be back at its usual time.
    #[tokio::test]
    async fn an_occurrence_that_cannot_be_named_refuses_the_create() {
        let mut server = Server::new_async().await;
        let put = server
            .mock("PUT", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let nameless = Event {
            id: "old@x".into(),
            ..changed(june(15, 7), "Moved", june(19, 12), "Europe/Berlin")
        };
        let err = create_event(
            &client(),
            &cal_url,
            series_with(vec![nameless]),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap_err();
        let token = WriteRefusal::OccurrenceNotWritable.token();
        assert_eq!(said(err), ("forbidden", format!("{token}: no-slot")));
        put.assert_async().await;
    }

    /// The write context of an iCloud account (M1, anonymised).
    fn kept_ctx() -> WriteCtx {
        WriteCtx {
            identity: Some(ical_mapping::fixtures::icloud_identity()),
            schedules: true,
            organizer_address: Some("mailto:toni@example.org".into()),
            writes_color: false,
            apple_silent_alarm: false,
        }
    }

    fn kept_invitation(attendees: &[&str], organizer: &str) -> NewEvent {
        NewEvent {
            organizer: Some(organizer.into()),
            organized_elsewhere: true,
            keeps_invitation: true,
            invites_by_file: false,
            attendees: attendees.iter().map(|a| a.to_string()).collect(),
            ..sample_new_event()
        }
    }

    /// The lines of a body, unfolded (RFC 5545 §3.1), ORGANIZER and ATTENDEE
    /// only.
    fn people_lines(body: &str) -> Vec<String> {
        body.replace("\r\n ", "")
            .lines()
            .filter(|l| l.starts_with("ORGANIZER") || l.starts_with("ATTENDEE"))
            .map(str::to_string)
            .collect()
    }

    /// The user sends the invitations as a file: the new appointment names
    /// its guests without an ORGANIZER, so no server schedules them, and
    /// says so (DESIGN-invitation-file.md, M1).
    #[test]
    fn a_new_meeting_invited_by_file_names_no_organizer() {
        let event = NewEvent {
            invites_by_file: true,
            send_invitations: true,
            attendees: vec![
                "Ana <ana@example.net>".into(),
                "Toni <toni@example.org>".into(),
            ],
            ..sample_new_event()
        };
        let made = new_event_body("uid-2", &event, &kept_ctx()).unwrap();
        assert_eq!(
            people_lines(&made.body),
            ["ATTENDEE;CN=Ana;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:ana@example.net"]
        );
        assert_eq!(made.written, ["Ana <ana@example.net>"]);
        assert!(made.organizer.is_none());
        assert!(made.by_file);
        assert!(!made.someone_elses);
    }

    /// Someone else's meeting from a file (I6) goes in as theirs: their
    /// ORGANIZER marked `SCHEDULE-AGENT=CLIENT`, the account's own row `NONE`,
    /// so the server tells nobody; never the organizer among the invitees.
    #[test]
    fn a_kept_invitation_is_written_as_someone_elses() {
        let made = new_event_body(
            "uid-1",
            &kept_invitation(
                &[
                    "Toni <toni@example.org>",
                    "gast@example.net",
                    "boss@example.net",
                ],
                "mailto:boss@example.net",
            ),
            &kept_ctx(),
        )
        .unwrap();
        assert_eq!(
            people_lines(&made.body),
            [
                "ORGANIZER;SCHEDULE-AGENT=CLIENT:mailto:boss@example.net",
                "ATTENDEE;CN=Toni;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;SCHEDULE-AGENT=NONE:mailto:toni@example.org",
                "ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:gast@example.net",
            ]
        );
        assert_eq!(
            made.written,
            ["Toni <toni@example.org>", "gast@example.net"]
        );
        assert_eq!(made.organizer.as_deref(), Some("boss@example.net"));
        assert!(made.someone_elses);
    }

    /// An invitation sent to another address of the account's goes in with
    /// the account added, so it can answer it (Toni, 2026-10-26).
    #[test]
    fn a_kept_invitation_names_the_account_where_the_file_does_not() {
        let made = new_event_body(
            "uid-1",
            &kept_invitation(&["toni@work.example"], "boss@example.net"),
            &kept_ctx(),
        )
        .unwrap();
        assert_eq!(
            people_lines(&made.body)[2],
            "ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;SCHEDULE-AGENT=NONE:mailto:toni@example.org"
        );
        assert_eq!(made.written, ["toni@work.example", "toni@example.org"]);
    }

    /// A meeting the account organizes itself is its own, whatever the mark:
    /// no foreign ORGANIZER, and nobody is told without asking.
    #[test]
    fn the_accounts_own_meeting_is_not_kept_as_an_invitation() {
        let made = new_event_body(
            "uid-1",
            &kept_invitation(&["gast@example.net"], "Toni@Example.org"),
            &kept_ctx(),
        )
        .unwrap();
        assert!(people_lines(&made.body).is_empty(), "{}", made.body);
        assert!(!made.someone_elses);
    }

    /// The create hands back what it wrote: someone else's meeting, silenced.
    #[tokio::test]
    async fn a_created_kept_invitation_reads_as_someone_elses() {
        let mut server = Server::new_async().await;
        server
            .mock("PUT", mockito::Matcher::Any)
            .with_status(201)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let created = create_event(
            &client(),
            &cal_url,
            kept_invitation(&["gast@example.net"], "boss@example.net"),
            &creds(&server.url()),
            &kept_ctx(),
        )
        .await
        .unwrap();
        assert_eq!(created.organizer.as_deref(), Some("boss@example.net"));
        assert!(created.organized_elsewhere && created.scheduling_silenced);
        assert_eq!(created.attendees, ["gast@example.net", "toni@example.org"]);
    }

    /// A minted UID cannot be taken: a 412 with nothing at the resource is a
    /// plain precondition failure.
    #[tokio::test]
    async fn a_minted_uid_is_never_said_to_be_taken() {
        let mut server = Server::new_async().await;
        for (method, status) in [("PUT", 412), ("GET", 404)] {
            server
                .mock(method, mockito::Matcher::Any)
                .with_status(status)
                .create_async()
                .await;
        }
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let err = create_event(
            &client(),
            &cal_url,
            sample_new_event(),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap_err();
        match err {
            CaldavError::Http {
                status: 412,
                message,
            } => {
                assert!(!message.starts_with("uid-taken"), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }

    /// The iCloud stale-keep-alive shape: the first PUT's connection dies
    /// before any response, the replay reuses the SAME UID, and the server
    /// answers 412 (`If-None-Match: *` on the resource the first PUT
    /// actually created). `create_event` must report success — not a
    /// network error, and never a duplicate.
    #[tokio::test]
    async fn create_event_treats_412_after_connection_retry_as_success() {
        use std::sync::{Arc, Mutex};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        fn request_path(buf: &[u8]) -> String {
            let head = String::from_utf8_lossy(buf);
            head.lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or_default()
                .to_string()
        }

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let paths_srv = Arc::clone(&paths);
        tokio::spawn(async move {
            // 1st connection: read the request, record its path, then die
            // WITHOUT a response.
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                paths_srv.lock().unwrap().push(request_path(&buf));
                drop(sock);
            }
            // 2nd connection: the replay. Record the path, answer 412.
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                paths_srv.lock().unwrap().push(request_path(&buf));
                let _ = sock
                    .write_all(b"HTTP/1.1 412 Precondition Failed\r\ncontent-length: 0\r\n\r\n")
                    .await;
                let _ = sock.shutdown().await;
            }
        });

        let cal_url = Url::parse(&format!("{base}/calendars/alice/work/")).unwrap();
        let created = create_event(
            &client(),
            &cal_url,
            sample_new_event(),
            &creds(&base),
            &WriteCtx::default(),
        )
        .await
        .expect("412 after a retried send means the first PUT landed");

        assert!(created.id.contains("@aperio"));
        assert!(created.etag.is_none(), "a 412 carries no ETag");
        let seen = paths.lock().unwrap().clone();
        assert_eq!(seen.len(), 2, "exactly one replay");
        assert_eq!(seen[0], seen[1], "the replay must reuse the SAME UID");
    }

    /// A new event whose first PUT may have landed and whose replay is
    /// answered 429 is unsure, never a busy provider that made nothing: a
    /// second save would make a second event (274, critique P24).
    #[tokio::test]
    async fn a_busy_replay_of_a_new_event_is_unsure() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 429 Too Many Requests\r\nretry-after: 30\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let cal_url = Url::parse(&format!("{base}/calendars/alice/work/")).unwrap();
        let err = create_event(
            &client(),
            &cal_url,
            sample_new_event(),
            &creds(&base),
            &WriteCtx::default(),
        )
        .await
        .expect_err("the replay was refused");
        assert!(matches!(err, CaldavError::Network(_)), "{err:?}");
        // The wait it names may be about the first attempt too: none goes.
        assert_eq!(crate::to_core_error(err).provider_wait(), None);
    }

    /// A kept UID that is no plain name goes into a fresh `{uuid}.ics`, which
    /// only the first attempt can have made: a 412 on the replay is that
    /// attempt landing, reported as created (review round 17 of #128;
    /// "taken", the import offered it again).
    #[tokio::test]
    async fn a_kept_uid_that_is_no_plain_name_answering_412_after_a_retry_landed() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 412 Precondition Failed\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let cal_url = Url::parse(&format!("{base}/calendars/alice/work/")).unwrap();
        let event = NewEvent {
            uid_to_keep: Some("urn:uuid:6f1c0a2e".into()),
            ..sample_new_event()
        };
        let created = create_event(
            &client(),
            &cal_url,
            event,
            &creds(&base),
            &WriteCtx::default(),
        )
        .await
        .expect("the first attempt made it");
        assert!(created.id.ends_with("|urn:uuid:6f1c0a2e"), "{}", created.id);
    }

    /// A kept UID that names the resource is no UID only this create can own:
    /// a 412 on the replay may be the calendar's own copy of the appointment,
    /// so it is refused as taken, as without the replay — never reported as
    /// created.
    #[tokio::test]
    async fn a_kept_uid_answering_412_after_a_retry_is_taken() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 412 Precondition Failed\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let cal_url = Url::parse(&format!("{base}/calendars/alice/work/")).unwrap();
        let event = NewEvent {
            uid_to_keep: Some("jf-1@example.net".into()),
            ..sample_new_event()
        };
        let err = create_event(
            &client(),
            &cal_url,
            event,
            &creds(&base),
            &WriteCtx::default(),
        )
        .await
        .expect_err("the calendar may hold this UID");
        assert_eq!(
            said(err),
            ("conflict", "uid-taken: jf-1@example.net".into())
        );
    }

    /// A guarded PUT whose first attempt may have landed: the replay's 412 is
    /// that attempt's new ETag, not someone else's change. Reported as a
    /// conflict, a split deleted its new part around a truncate that went
    /// through (decision 144).
    #[tokio::test]
    async fn a_412_on_the_replay_of_a_guarded_put_is_unsure() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 412 Precondition Failed\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let resource = Url::parse(&format!("{base}/calendars/alice/work/abc.ics")).unwrap();
        let err = put_resource(
            &client(),
            &resource,
            standup_body("Cut short"),
            Some("\"etag-1\""),
            &creds(&base),
        )
        .await
        .expect_err("the replay was refused");
        assert!(matches!(err, CaldavError::Network(_)), "{err:?}");
    }

    /// ...and so is any other refusal of that replay: a 429 may be the server
    /// throttling a second copy of what it already stored.
    #[tokio::test]
    async fn any_refusal_of_a_replayed_put_is_unsure() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 429 Too Many Requests\r\nretry-after: 30\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let resource = Url::parse(&format!("{base}/calendars/alice/work/abc.ics")).unwrap();
        let err = put_resource(
            &client(),
            &resource,
            standup_body("Cut short"),
            None,
            &creds(&base),
        )
        .await
        .expect_err("the replay was refused");
        match err {
            // The replay's answer is kept, for whoever reads the error; the
            // wait it names may be about the first attempt, so none goes.
            CaldavError::Network(msg) => {
                assert!(msg.contains("HTTP 429"), "{msg}");
                assert!(!msg.contains("wait="), "{msg}");
            }
            other => panic!("expected unsure, got {other:?}"),
        }
    }

    /// A first PUT answered 429 did nothing: busy, with the wait the server
    /// names, also as a date. Answered 503, the PUT may have been carried
    /// out (P23): its status, never busy, no wait, whatever `Retry-After`
    /// says.
    #[tokio::test]
    async fn a_first_put_answered_busy_names_its_wait_and_a_503_none() {
        let started = std::time::Instant::now();
        let until = (Utc::now() + chrono::Duration::minutes(10)).to_rfc2822();
        for (status, header) in [(429, "30"), (429, until.as_str()), (503, "30")] {
            let mut server = Server::new_async().await;
            server
                .mock("PUT", "/calendars/alice/work/abc.ics")
                .with_status(status)
                .with_header("retry-after", header)
                .create_async()
                .await;
            let resource =
                Url::parse(&format!("{}/calendars/alice/work/abc.ics", server.url())).unwrap();
            let err = put_resource(
                &client(),
                &resource,
                standup_body("Cut short"),
                None,
                &creds(&server.url()),
            )
            .await
            .expect_err("refused");
            let core = crate::to_core_error(err);
            if status == 503 {
                assert!(!core.is_provider_busy(), "{core:?}");
                assert_eq!(core.provider_wait(), None);
                continue;
            }
            assert!(core.is_provider_busy(), "{core:?}");
            let wait = core.provider_wait().expect("a wait").as_secs();
            if header == "30" {
                assert_eq!(wait, 30);
            } else {
                // Less by however long the machine took to get here.
                let least = 599 - started.elapsed().as_secs();
                assert!((least..=600).contains(&wait), "{wait}");
            }
        }
    }

    /// Without a replay, a 412 is what it says: the copy moved on.
    #[tokio::test]
    async fn a_412_without_a_replay_is_a_conflict() {
        let mut server = Server::new_async().await;
        let _put = server
            .mock("PUT", "/calendars/alice/work/abc.ics")
            .with_status(412)
            .create_async()
            .await;
        let resource =
            Url::parse(&format!("{}/calendars/alice/work/abc.ics", server.url())).unwrap();
        let err = put_resource(
            &client(),
            &resource,
            standup_body("Cut short"),
            Some("\"etag-1\""),
            &creds(&server.url()),
        )
        .await
        .expect_err("refused");
        assert!(
            matches!(err, CaldavError::Http { status: 412, .. }),
            "{err:?}"
        );
    }

    /// A DELETE whose first attempt may have removed the event: the replay's
    /// 404 says it is gone — or never was at this URL.
    #[tokio::test]
    async fn a_404_on_the_replay_of_a_delete_is_gone_on_replay() {
        let base = crate::http::first_attempt_lost_then(
            b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n",
        )
        .await;
        let cal_url = Url::parse(&format!("{base}/calendars/alice/work/")).unwrap();
        let outcome = delete_event(&client(), &cal_url, "abc", None, &creds(&base))
            .await
            .expect("a 404 is no error");
        assert_eq!(outcome, DeleteOutcome::GoneOnReplay);
    }

    fn gone(status: u16) -> CaldavError {
        CaldavError::Http {
            status,
            message: String::new(),
        }
    }

    /// A replayed 404 in a calendar that never held the event must not end
    /// the walk: the calendar that holds it still gets its DELETE. Stopping
    /// there reported a split's new series deleted while it stood.
    #[test]
    fn a_walk_goes_on_past_a_replayed_404() {
        let mut walk = DeleteWalk::default();
        assert!(
            !walk.step(Ok(DeleteOutcome::GoneOnReplay)),
            "not done in calendar A"
        );
        assert!(walk.step(Ok(DeleteOutcome::Deleted)), "done in calendar B");
    }

    /// ...and when no calendar holds it, the replayed 404 was the first DELETE
    /// removing it: gone, as asked. A failure elsewhere that may have landed
    /// still wins — the event may live where the DELETE failed. A refusal
    /// elsewhere leaves it unsure: gone already, or kept where it was refused,
    /// never "nothing changed".
    #[test]
    fn a_replayed_404_found_nowhere_else_is_gone() {
        let mut walk = DeleteWalk::default();
        walk.step(Ok(DeleteOutcome::GoneOnReplay));
        walk.step(Ok(DeleteOutcome::NotFound));
        assert!(walk.finish("nowhere".into()).is_ok());

        let mut walk = DeleteWalk::default();
        walk.step(Ok(DeleteOutcome::GoneOnReplay));
        walk.step(Err(gone(500)));
        assert!(matches!(
            walk.finish("nowhere".into()),
            Err(CaldavError::Http { status: 500, .. })
        ));

        let mut walk = DeleteWalk::default();
        walk.step(Ok(DeleteOutcome::GoneOnReplay));
        walk.step(Err(gone(403)));
        assert!(matches!(
            walk.finish("nowhere".into()),
            Err(CaldavError::Network(_))
        ));

        // Without a replayed 404, the refusal is what it was.
        let mut walk = DeleteWalk::default();
        walk.step(Ok(DeleteOutcome::NotFound));
        walk.step(Err(gone(403)));
        assert!(matches!(
            walk.finish("nowhere".into()),
            Err(CaldavError::Http { status: 403, .. })
        ));

        let mut walk = DeleteWalk::default();
        walk.step(Ok(DeleteOutcome::NotFound));
        assert!(matches!(
            walk.finish("nowhere".into()),
            Err(CaldavError::Http { status: 404, .. })
        ));
    }

    /// A refusal beside a replayed 404 is named in the unsure answer as the
    /// core renders it, the words it had before 2-2c.
    #[test]
    fn a_refusal_beside_a_replayed_404_is_named_in_its_words() {
        let mut walk = DeleteWalk::default();
        walk.step(Ok(DeleteOutcome::GoneOnReplay));
        walk.step(Err(CaldavError::refused(
            cal_core::WriteRefusal::ServerRefused,
            "need-privileges",
        )));
        let Err(CaldavError::Network(text)) = walk.finish("nowhere".into()) else {
            panic!("a refusal beside a replayed 404 is unsure");
        };
        assert_eq!(
            text,
            "nowhere: a replayed delete may have removed it; another list failed: \
             refused: server-refused: need-privileges"
        );
    }

    /// A plain event's copy on the server, with `summary` as its title.
    fn standup_body(summary: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:abc-123@aperio\r\nDTSTAMP:20260520T060000Z\r\nSUMMARY:{summary}\r\nDTSTART:20260520T080000Z\r\nDTEND:20260520T083000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    async fn serve_copy(server: &mut Server, body: String) -> mockito::Mock {
        server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .with_status(200)
            .with_header("content-type", "text/calendar")
            .with_header("etag", "\"server-etag\"")
            .with_body(body)
            .create_async()
            .await
    }

    #[tokio::test]
    async fn update_event_sends_if_match_with_existing_etag() {
        let mut server = Server::new_async().await;
        let get = serve_copy(&mut server, standup_body("Old standup")).await;
        let m = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .match_header("if-match", "\"old-etag\"")
            .with_status(204)
            .with_header("etag", "\"new-etag\"")
            .create_async()
            .await;

        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let updated = update_event(
            &client(),
            sample_existing_event(&cal_url),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        get.assert_async().await;
        m.assert_async().await;
        assert_eq!(updated.etag.as_deref(), Some("\"new-etag\""));
    }

    /// A weak ETag is no `If-Match` a server meets: read here as a guard, it is
    /// left out, or no save would ever go through.
    #[tokio::test]
    async fn a_weak_version_read_here_is_not_named() {
        let mut server = Server::new_async().await;
        let resource = mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into());
        server
            .mock("GET", resource.clone())
            .with_status(200)
            .with_header("etag", "W/\"server-etag\"")
            .with_body(standup_body("Old standup"))
            .create_async()
            .await;
        let put = server
            .mock("PUT", resource)
            .match_header("if-match", mockito::Matcher::Missing)
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let unseen = Event {
            etag: None,
            ..sample_existing_event(&cal_url)
        };
        let creds = creds(&server.url());
        let saved = update_event(&client(), unseen, &creds, &WriteCtx::default()).await;
        saved.unwrap();
        put.assert_async().await;
    }

    #[tokio::test]
    async fn update_reads_the_server_copy_and_puts_apples_mark_back() {
        // Every update reads the server's copy first and hands its alarms to
        // the renderer. Without that the PUT would spell Apple's own default
        // alert as a hand-made alarm and the Calendar app would stop
        // recognising it.
        let mut server = Server::new_async().await;
        let get = serve_copy(
            &mut server,
            "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:abc-123@aperio\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Standup\r
DTSTART:20260520T080000Z\r
DTEND:20260520T083000Z\r
X-APPLE-DEFAULT-ALARM:TRUE\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER:-PT1H\r
UID:alarm-1\r
X-APPLE-DEFAULT-ALARM:TRUE\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
"
            .to_string(),
        )
        .await;
        let put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            // The caller's ETag, NOT the one the read above just saw: a change
            // since the user last looked still has to surface as a conflict.
            .match_header("if-match", "\"old-etag\"")
            .match_body(mockito::Matcher::Regex("X-APPLE-DEFAULT-ALARM:TRUE".into()))
            .with_status(204)
            .with_header("etag", "\"new-etag\"")
            .create_async()
            .await;

        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let existing = Event {
            title: "Standup, moved".into(),
            reminders: vec![cal_core::Reminder {
                kind: cal_core::ReminderKind::Relative { minutes_before: 60 },
                sound: None,
            }],
            ..sample_existing_event(&cal_url)
        };
        update_event(
            &client(),
            existing,
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        get.assert_async().await;
        put.assert_async().await;
    }

    /// A save that changes nothing the server stores (a colour kept on this
    /// device, a sound, a private reminder) is not sent: on a scheduling
    /// server every PUT of a meeting mails its guests (decision 76a).
    #[tokio::test]
    async fn an_update_that_changes_nothing_sends_nothing() {
        let mut server = Server::new_async().await;
        let get = serve_copy(&mut server, standup_body("Standup")).await;
        let put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .expect(0)
            .with_status(204)
            .create_async()
            .await;

        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut unchanged = sample_existing_event(&cal_url);
        unchanged.color_label = Some(cal_core::ColorLabelId("label".into()));
        let updated = update_event(
            &client(),
            unchanged,
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        assert_eq!(updated.etag.as_deref(), Some("\"server-etag\""));
    }

    /// A reminder's sound and an app-start reminder live on this device only:
    /// changing just those leaves the server's copy as it is, so nothing is
    /// sent.
    #[tokio::test]
    async fn a_sound_only_edit_sends_nothing() {
        let mut server = Server::new_async().await;
        let get = serve_copy(
            &mut server,
            standup_body("Standup").replacen(
                "END:VEVENT\r\n",
                "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Standup\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nEND:VEVENT\r\n",
                1,
            ),
        )
        .await;
        let put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .expect(0)
            .with_status(204)
            .create_async()
            .await;

        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = sample_existing_event(&cal_url);
        edit.reminders = vec![
            cal_core::Reminder {
                kind: cal_core::ReminderKind::Relative { minutes_before: 10 },
                sound: Some(cal_core::SoundConfig {
                    source: cal_core::SoundSource::Silent,
                    volume: 40,
                }),
            },
            cal_core::Reminder {
                kind: cal_core::ReminderKind::AppStart,
                sound: None,
            },
        ];
        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
    }

    /// Without the server's copy a PUT would drop what it cannot see, a
    /// meeting's guests above all, so a failed read refuses the save.
    #[tokio::test]
    async fn a_failed_read_refuses_the_save() {
        let mut server = Server::new_async().await;
        let _get = server
            .mock(
                "GET",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .with_status(500)
            .create_async()
            .await;
        let put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .expect(0)
            .with_status(204)
            .create_async()
            .await;

        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let err = update_event(
            &client(),
            sample_existing_event(&cal_url),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, CaldavError::Http { status: 500, .. }),
            "{err:?}"
        );
        put.assert_async().await;
    }

    /// The event as the caller holds it before an update: on the server
    /// already (so it carries an ETag), with no reminders of its own.
    fn sample_existing_event(cal_url: &Url) -> Event {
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
            pending: None,
            was: None,
            zones_read_only: false,
            organized_elsewhere: false,
            id: "abc-123@aperio".into(),
            calendar_id: cal_url.to_string(),
            title: "Standup".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 20, 8, 30, 0).unwrap(),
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
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            etag: Some("\"old-etag\"".into()),
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    /// A resource whose blocks name different organizers is not written: a
    /// refusal of Aperio's own, said as one (decision 144), not a protocol
    /// error the caller has to treat as maybe written.
    #[tokio::test]
    async fn an_update_aperio_will_not_write_is_a_refusal() {
        let mut server = Server::new_async().await;
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:abc-123@aperio\r\nDTSTAMP:20260520T060000Z\r\nSUMMARY:Standup\r\n\
DTSTART:20260520T080000Z\r\nDTEND:20260520T083000Z\r\nRRULE:FREQ=DAILY\r\n\
ORGANIZER:mailto:alice@example.org\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:abc-123@aperio\r\nDTSTAMP:20260520T060000Z\r\nSUMMARY:Standup\r\n\
RECURRENCE-ID:20260521T080000Z\r\nDTSTART:20260521T090000Z\r\nDTEND:20260521T093000Z\r\n\
ORGANIZER:mailto:bob@example.org\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let _get = serve_copy(&mut server, body.to_string()).await;
        let put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .expect(0)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let err = update_event(
            &client(),
            sample_existing_event(&cal_url),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(
            said(err),
            ("forbidden", "unsafe-to-write: mixed-organizers".into())
        );
        put.assert_async().await;
    }

    #[tokio::test]
    async fn update_event_412_surfaces_as_conflict() {
        let mut server = Server::new_async().await;
        let _get = serve_copy(&mut server, standup_body("Old standup")).await;
        let _m = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .with_status(412)
            .with_body("Precondition Failed")
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let existing = Event {
            etag: Some("\"stale-etag\"".into()),
            ..sample_existing_event(&cal_url)
        };
        let err = update_event(
            &client(),
            existing,
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap_err();
        match err {
            CaldavError::Http { status, .. } => assert_eq!(status, 412),
            other => panic!("expected 412, got {other:?}"),
        }
    }

    /// The iCloud meeting of live round 5 (E1), as the account read it.
    fn icloud_meeting(cal_url: &Url) -> Event {
        crate::mapping::parse_calendar_data_as(
            ical_mapping::fixtures::ICLOUD_MEETING,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &ical_mapping::fixtures::icloud_identity(),
        )
        .unwrap()
        .remove(0)
    }

    fn icloud_ctx() -> WriteCtx {
        WriteCtx {
            identity: Some(ical_mapping::fixtures::icloud_identity()),
            schedules: true,
            organizer_address: Some("mailto:toni@example.org".into()),
            writes_color: false,
            apple_silent_alarm: false,
        }
    }

    /// E1: renaming an iCloud meeting the account organizes, without
    /// "Notify attendees", used to PUT it without ORGANIZER and ATTENDEE, and
    /// iCloud cancelled it for the guest. Now every meeting line goes back as
    /// the server wrote it, folding and parameter order included.
    #[tokio::test]
    async fn a_title_edit_of_an_organized_meeting_keeps_its_people_byte_for_byte() {
        let mut server = Server::new_async().await;
        let (seen, get, put) = serve_series(
            &mut server,
            ical_mapping::fixtures::ICLOUD_MEETING,
            "\"server-etag\"",
            1,
        )
        .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = icloud_meeting(&cal_url);
        edit.title = "Aperio R6 renamed".into();
        edit.send_invitations = false;
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let body = seen.lock().unwrap()[0].clone();
        for line in [
            "ORGANIZER;CN=Toni Barth;EMAIL=toni@example.org:/aB1/principal/\r\n",
            "ATTENDEE;CN=Toni Barth;CUTYPE=INDIVIDUAL;PARTSTAT=ACCEPTED;EMAIL=toni@example\r\n .org;ROLE=CHAIR:/aB1/principal/\r\n",
            "ATTENDEE;CN=Bob Guest;CUTYPE=INDIVIDUAL;EMAIL=bob@example.net;SCHEDULE-STATUS=\r\n 1.1:mailto:bob@example.net\r\n",
            "SEQUENCE:0\r\n",
            "SUMMARY:Aperio R6 renamed\r\n",
        ] {
            assert!(body.contains(line), "missing {line:?} in\n{body}");
        }
        assert_eq!(body.matches("ORGANIZER").count(), 1, "{body}");
        assert_eq!(body.matches("ATTENDEE").count(), 2, "{body}");
    }

    /// Live round 6 (18a): renaming an iCloud single in Berlin wrote its
    /// times in UTC, and iCloud showed it without its zone from then on. It
    /// keeps the zones of its start and end now, with the VTIMEZONE they need
    /// (DESIGN-event-time-zone.md, T3, T4). A save that changes nothing sends
    /// nothing: the zones read and the zones sent back are the same names.
    #[tokio::test]
    async fn a_title_edit_of_a_zoned_single_keeps_its_zone() {
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(
            &mut server,
            ical_mapping::fixtures::ICLOUD_MEETING,
            "\"server-etag\"",
            1,
        )
        .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = icloud_meeting(&cal_url);
        assert!(edit.recurrence.is_none());
        assert_eq!(edit.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(edit.end_tzid.as_deref(), Some("Europe/Berlin"));
        edit.title = "Aperio R6 renamed".into();
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let body = seen.lock().unwrap()[0].clone();
        assert!(
            body.contains("DTSTART;TZID=Europe/Berlin:20261109T160000\r\n"),
            "{body}"
        );
        assert!(
            body.contains("DTEND;TZID=Europe/Berlin:20261109T163000\r\n"),
            "{body}"
        );
        assert_eq!(body.matches("BEGIN:VTIMEZONE").count(), 1, "{body}");
        assert!(
            body.find("BEGIN:VTIMEZONE").unwrap() < body.find("BEGIN:VEVENT").unwrap(),
            "{body}"
        );

        let mut server = Server::new_async().await;
        let (_seen, get, put) = serve_series(
            &mut server,
            ical_mapping::fixtures::ICLOUD_MEETING,
            "\"server-etag\"",
            0,
        )
        .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let unchanged = icloud_meeting(&cal_url);
        update_event(&client(), unchanged, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
    }

    /// A weekly series in Outlook's "Customized Time Zone", which only its
    /// VTIMEZONE defines, with one moved occurrence.
    const CUSTOM_ZONE_SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VTIMEZONE\r\nTZID:Customized Time Zone\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:custom-series\r\nDTSTAMP:20260701T000000Z\r\nSUMMARY:Jour fixe\r\n\
DTSTART;TZID=Customized Time Zone:20260706T090000\r\n\
DTEND;TZID=Customized Time Zone:20260706T093000\r\n\
RRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:custom-series\r\nDTSTAMP:20260701T000000Z\r\nSUMMARY:Jour fixe\r\n\
RECURRENCE-ID;TZID=Customized Time Zone:20260713T090000\r\n\
DTSTART;TZID=Customized Time Zone:20260713T100000\r\n\
DTEND;TZID=Customized Time Zone:20260713T103000\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";

    /// The series of [`CUSTOM_ZONE_SERIES`] and its moved occurrence, as this
    /// device reads them.
    fn custom_zone_series(cal_url: &Url) -> Vec<Event> {
        crate::mapping::parse_calendar_data_as(
            CUSTOM_ZONE_SERIES,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &OwnIdentity::default(),
        )
        .unwrap()
    }

    /// A series in a zone only its body defines saves its master on the zone
    /// it was named after (F5) instead of UTC, while its moved occurrence keeps
    /// the server's custom TZID and the VTIMEZONE that defines it, and reads
    /// back at its slot. A save that changes nothing sends nothing: the
    /// server's copy is named the same way.
    #[tokio::test]
    async fn a_series_in_a_defined_zone_saves_on_its_named_zone_beside_its_occurrence() {
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, CUSTOM_ZONE_SERIES, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let read = custom_zone_series(&cal_url);
        let mut edit = read
            .iter()
            .find(|e| e.recurrence.is_some())
            .unwrap()
            .clone();
        let zone = edit.tzid.clone().expect("named by its clock");
        assert_ne!(zone, "Customized Time Zone");
        assert_eq!(edit.end_tzid.as_deref(), Some(zone.as_str()));
        edit.title = "Jour fixe neu".into();
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let body = seen.lock().unwrap()[0].clone();
        assert!(
            body.contains(&format!("DTSTART;TZID={zone}:20260706T090000\r\n")),
            "{body}"
        );
        assert!(
            body.contains("RECURRENCE-ID;TZID=Customized Time Zone:20260713T090000"),
            "{body}"
        );
        assert!(body.contains("TZID:Customized Time Zone\r\n"), "{body}");
        assert!(body.contains(&format!("TZID:{zone}\r\n")), "{body}");
        let again = crate::mapping::parse_calendar_data_as(
            &body,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &OwnIdentity::default(),
        )
        .unwrap();
        let moved = again.iter().find(|e| e.recurrence.is_none()).unwrap();
        assert!(
            moved.id.ends_with("::rid::2026-07-13T07:00:00Z"),
            "{}",
            moved.id
        );

        let mut server = Server::new_async().await;
        let (_seen, get, put) =
            serve_series(&mut server, CUSTOM_ZONE_SERIES, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let unchanged = custom_zone_series(&cal_url)
            .into_iter()
            .find(|e| e.recurrence.is_some())
            .unwrap();
        update_event(&client(), unchanged, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
    }

    /// A weekly series in Vancouver from 2018, its server's definition
    /// carrying the rule of those years for good.
    const VANCOUVER_SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VTIMEZONE\r\nTZID:America/Vancouver\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:20070311T020000\r\nTZOFFSETFROM:-0800\r\nTZOFFSETTO:-0700\r\n\
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\n\
BEGIN:STANDARD\r\nDTSTART:20071104T020000\r\nTZOFFSETFROM:-0700\r\nTZOFFSETTO:-0800\r\n\
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:vancouver-series\r\nDTSTAMP:20180101T000000Z\r\nSUMMARY:Standup\r\n\
DTSTART;TZID=America/Vancouver:20180108T090000\r\n\
DTEND;TZID=America/Vancouver:20180108T093000\r\n\
RRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    /// A saved series writes its zone's definition for the years after its
    /// start (L4), in place of the server's: Vancouver stayed on -07 from the
    /// end of 2026, so January 2027 reads -07 through the definition sent.
    /// Built for 2018 alone, it carried that year's rule on, -08.
    #[tokio::test]
    async fn a_saved_series_defines_its_zone_for_its_later_years() {
        let mut server = Server::new_async().await;
        let (seen, get, put) =
            serve_series(&mut server, VANCOUVER_SERIES, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = crate::mapping::parse_calendar_data_as(
            VANCOUVER_SERIES,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &OwnIdentity::default(),
        )
        .unwrap()
        .remove(0);
        edit.title = "Standup neu".into();

        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert_eq!(sent.matches("BEGIN:VTIMEZONE").count(), 1, "{sent}");
        let zones = ical_mapping::zone_definitions::ZoneDefinitions::from_body(&sent);
        let wall =
            |text: &str| chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
        assert_eq!(
            zones.resolve("America/Vancouver", wall("2027-01-11 09:00")),
            Some(Utc.with_ymd_and_hms(2027, 1, 11, 16, 0, 0).unwrap())
        );
        assert_eq!(
            zones.resolve("America/Vancouver", wall("2019-01-14 09:00")),
            Some(Utc.with_ymd_and_hms(2019, 1, 14, 17, 0, 0).unwrap())
        );
    }

    /// A weekly series in Jerusalem from 2026 with one occurrence changed in
    /// July 2040. Jerusalem's changes follow no yearly rule a VTIMEZONE can
    /// write, so its definition lists them one by one.
    const JERUSALEM_SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VEVENT\r\nUID:jerusalem-series\r\nDTSTAMP:20260101T000000Z\r\nSUMMARY:Shiur\r\n\
DTSTART;TZID=Asia/Jerusalem:20260105T100000\r\n\
DTEND;TZID=Asia/Jerusalem:20260105T110000\r\n\
RRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:jerusalem-series\r\nDTSTAMP:20260101T000000Z\r\nSUMMARY:Shiur spaeter\r\n\
RECURRENCE-ID;TZID=Asia/Jerusalem:20400702T100000\r\n\
DTSTART;TZID=Asia/Jerusalem:20400702T120000\r\n\
DTEND;TZID=Asia/Jerusalem:20400702T130000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    /// Saving a series builds its zone's definition across the years of
    /// every block of its resource too, not only its own (review of L4): the
    /// open series alone spans 2026 and 2027, and its list would end ten
    /// years on, so the occurrence changed in July 2040 would read the last
    /// listed offset, +02, instead of summer time, +03.
    #[tokio::test]
    async fn a_saved_series_defines_its_zone_for_the_years_of_its_blocks() {
        let mut server = Server::new_async().await;
        let (seen, get, put) =
            serve_series(&mut server, JERUSALEM_SERIES, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = crate::mapping::parse_calendar_data_as(
            JERUSALEM_SERIES,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &OwnIdentity::default(),
        )
        .unwrap()
        .into_iter()
        .find(|e| e.recurrence.is_some())
        .unwrap();
        edit.title = "Shiur neu".into();

        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert_eq!(sent.matches("BEGIN:VTIMEZONE").count(), 1, "{sent}");
        assert!(
            sent.contains("RECURRENCE-ID;TZID=Asia/Jerusalem:20400702T100000"),
            "{sent}"
        );
        let zones = ical_mapping::zone_definitions::ZoneDefinitions::from_body(&sent);
        let wall =
            |text: &str| chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
        assert_eq!(
            zones.resolve("Asia/Jerusalem", wall("2040-07-02 12:00")),
            Some(Utc.with_ymd_and_hms(2040, 7, 2, 9, 0, 0).unwrap())
        );
    }

    /// The first change to an occurrence of a series in a zone only its body
    /// defines (L3): the new block names the slot as the master does, through
    /// the resource's own definition. Before, it was refused as
    /// `unknown-zone` until the master had been saved once.
    #[tokio::test]
    async fn a_first_change_in_a_defined_zone_names_the_slot_as_the_master_does() {
        let mut server = Server::new_async().await;
        let (seen, get, put) =
            serve_series(&mut server, CUSTOM_ZONE_SERIES, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let master = custom_zone_series(&cal_url)
            .into_iter()
            .find(|e| e.recurrence.is_some())
            .unwrap();
        let zone = master.tzid.clone().expect("named by its clock");
        let edit = Event {
            id: format!("{}::rid::2026-07-20T07:00:00Z", master.id),
            title: "Jour fixe nur heute".into(),
            start: Utc.with_ymd_and_hms(2026, 7, 20, 7, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 7, 20, 7, 30, 0).unwrap(),
            recurrence: None,
            ..master
        };

        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let block = block_of(
            &sent,
            "RECURRENCE-ID;TZID=Customized Time Zone:20260720T090000",
        );
        assert!(
            block.contains(&format!("DTSTART;TZID={zone}:20260720T090000\r\n")),
            "{block}"
        );
        assert!(block.contains("SUMMARY:Jour fixe nur heute"), "{block}");
        assert!(sent.contains("TZID:Customized Time Zone\r\n"), "{sent}");
        // The moved occurrence the resource already had stays.
        assert!(
            sent.contains("RECURRENCE-ID;TZID=Customized Time Zone:20260713T090000"),
            "{sent}"
        );
    }

    /// A changed occurrence in a zone only its body defines (F5) is written
    /// back on the zone it was named after, its RECURRENCE-ID as the server
    /// wrote it. The named zone gets its definition before the first VEVENT,
    /// and the server's own stays byte for byte (4c).
    #[tokio::test]
    async fn an_occurrence_in_a_defined_zone_saves_on_its_named_zone() {
        let mut server = Server::new_async().await;
        let (seen, get, put) =
            serve_series(&mut server, CUSTOM_ZONE_SERIES, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = custom_zone_series(&cal_url)
            .into_iter()
            .find(|e| e.recurrence.is_none())
            .unwrap();
        let zone = edit.tzid.clone().expect("named by its clock");
        assert_ne!(zone, "Customized Time Zone");
        assert_eq!(edit.end_tzid.as_deref(), Some(zone.as_str()));
        edit.title = "Jour fixe, verschoben".into();

        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let block = block_of(
            &sent,
            "RECURRENCE-ID;TZID=Customized Time Zone:20260713T090000",
        );
        assert!(
            block.contains(&format!("DTSTART;TZID={zone}:20260713T100000\r\n")),
            "{block}"
        );
        assert!(
            block.contains(&format!("DTEND;TZID={zone}:20260713T103000\r\n")),
            "{block}"
        );
        assert_eq!(
            sent.matches(&format!("TZID:{zone}\r\n")).count(),
            1,
            "{sent}"
        );
        let server_custom =
            &CUSTOM_ZONE_SERIES[component_ranges(CUSTOM_ZONE_SERIES, "VTIMEZONE")[0].clone()];
        assert!(sent.contains(server_custom), "{sent}");
        assert!(
            sent.rfind("END:VTIMEZONE").unwrap() < sent.find("BEGIN:VEVENT").unwrap(),
            "{sent}"
        );
    }

    /// Adding a guest keeps the other rows verbatim and writes one new row.
    #[tokio::test]
    async fn a_new_guest_joins_the_rows_the_server_wrote() {
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(
            &mut server,
            ical_mapping::fixtures::ICLOUD_MEETING,
            "\"server-etag\"",
            1,
        )
        .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = icloud_meeting(&cal_url);
        edit.attendees.push("carol@example.net".into());
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let body = seen.lock().unwrap()[0].clone();
        assert_eq!(body.matches("ATTENDEE").count(), 3, "{body}");
        assert!(
            body.contains("RSVP=TRUE:mailto:carol@\r\n example.net\r\n"),
            "{body}"
        );
        assert!(
            body.contains("SCHEDULE-STATUS=\r\n 1.1:mailto:bob@example.net\r\n"),
            "{body}"
        );
    }

    /// A master update puts every override of its resource back, byte for
    /// byte: nothing is left to a server "re-attaching" what the PUT omitted.
    #[tokio::test]
    async fn a_master_update_puts_every_override_back() {
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, SERIES_BODY, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut events = crate::mapping::parse_calendar_data_as(
            SERIES_BODY,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &Default::default(),
        )
        .unwrap();
        let mut master = events.remove(0);
        master.etag = None;
        master.title = "Weekly, renamed".into();
        update_event(
            &client(),
            master,
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        put.assert_async().await;
        let body = seen.lock().unwrap()[0].clone();
        assert!(body.contains(block_of(SERIES_BODY, "Moved far")), "{body}");
        assert!(body.contains(block_of(SERIES_BODY, "Retitled")), "{body}");
        assert!(body.contains("SUMMARY:Weekly\\, renamed"), "{body}");
        assert_eq!(
            body.matches("TZID:Europe/Berlin\r\n").count(),
            1,
            "the rebuilt master names its zone, which is not added twice: {body}"
        );
    }

    /// The changed occurrences behind the end of a series that was cut go as well, of a
    /// series of whole days those of the days behind it.
    #[tokio::test]
    async fn a_cut_series_of_days_loses_its_overrides_behind_the_end() {
        const DAYS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART;VALUE=DATE:20260803\r\n\
DTEND;VALUE=DATE:20260804\r\nSUMMARY:Days\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID;VALUE=DATE:20260810\r\n\
DTSTART;VALUE=DATE:20260813\r\nDTEND;VALUE=DATE:20260814\r\nSUMMARY:Last day\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID;VALUE=DATE:20260811\r\n\
DTSTART;VALUE=DATE:20260809\r\nDTEND;VALUE=DATE:20260810\r\nSUMMARY:Behind\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, DAYS, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let href = Some("/calendars/alice/work/series.ics");
        let own = Default::default();
        let read = crate::mapping::parse_calendar_data_as(DAYS, cal_url.as_str(), href, &own);
        let mut cut = read.unwrap().remove(0);
        cut.etag = None;
        cut.truncate_tail_overrides = true;
        cut.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;UNTIL=20260810".into();
        let credentials = creds(&server.url());
        update_event(&client(), cut, &credentials, &WriteCtx::default())
            .await
            .unwrap();
        put.assert_async().await;
        let body = seen.lock().unwrap()[0].clone();
        assert!(body.contains("UNTIL=20260810"), "{body}");
        assert!(body.contains(block_of(DAYS, "Last day")), "{body}");
        assert!(!body.contains("SUMMARY:Behind"), "{body}");
    }

    /// Decision 280: a series made single drops its changed occurrences, but
    /// only on the host's word. A missing rule alone keeps every override, as
    /// a rule Aperio cannot read is missing too.
    #[tokio::test]
    async fn a_series_made_single_drops_its_overrides_only_on_the_hosts_word() {
        for signal in [true, false] {
            let mut server = Server::new_async().await;
            let (seen, _get, put) =
                serve_series(&mut server, SERIES_BODY, "\"server-etag\"", 1).await;
            let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let mut events = crate::mapping::parse_calendar_data_as(
                SERIES_BODY,
                cal_url.as_str(),
                Some("/calendars/alice/work/series.ics"),
                &Default::default(),
            )
            .unwrap();
            let mut master = events.remove(0);
            master.etag = None;
            master.recurrence = None;
            master.clear_recurrence = signal;
            update_event(
                &client(),
                master,
                &creds(&server.url()),
                &WriteCtx::default(),
            )
            .await
            .unwrap();
            put.assert_async().await;
            let body = seen.lock().unwrap()[0].clone();
            assert!(!body.contains("RRULE:FREQ=WEEKLY;BYDAY=MO"), "{body}");
            assert_eq!(
                body.contains("RECURRENCE-ID"),
                !signal,
                "signal {signal}: {body}"
            );
            assert_eq!(body.contains(block_of(SERIES_BODY, "Retitled")), !signal);
            // The single keeps the series' zones (F2), defined once.
            assert!(
                body.contains("DTSTART;TZID=Europe/Berlin:20260608T090000"),
                "{body}"
            );
            assert!(
                body.contains("DTEND;TZID=Europe/Berlin:20260608T093000"),
                "{body}"
            );
            assert_eq!(body.matches("TZID:Europe/Berlin\r\n").count(), 1, "{body}");
        }
    }

    /// Skipping an occurrence adds one EXDATE line to the master and drops
    /// the override in that slot; every other byte stays: the meeting lines,
    /// the alarm, Apple's own properties.
    #[tokio::test]
    async fn skipping_an_occurrence_splices_only_the_exdate() {
        let recurring = ical_mapping::fixtures::ICLOUD_MEETING.replacen(
            "SEQUENCE:0\r\n",
            "RRULE:FREQ=WEEKLY;COUNT=3\r\nSEQUENCE:0\r\n",
            1,
        );
        let recurring: &'static str = Box::leak(recurring.into_boxed_str());
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, recurring, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let slot = Utc.with_ymd_and_hms(2026, 11, 16, 15, 0, 0).unwrap();
        add_event_exdate(
            &client(),
            &cal_url,
            "/calendars/alice/work/series.ics|EBFB90D1-F3C9-4E8C-B18E-211595E15C22",
            slot,
            &creds(&server.url()),
        )
        .await
        .unwrap();
        put.assert_async().await;
        let body = seen.lock().unwrap()[0].clone();
        assert_eq!(
            body,
            recurring.replacen(
                "BEGIN:VEVENT\r\n",
                "BEGIN:VEVENT\r\nEXDATE:20261116T150000Z\r\n",
                1
            )
        );
    }

    /// An occurrence the series skips already, with nothing standing in its
    /// slot, needs no write: nothing is sent, so the server sends no
    /// scheduling message either.
    #[tokio::test]
    async fn skipping_a_skipped_occurrence_sends_nothing() {
        let recurring = ical_mapping::fixtures::ICLOUD_MEETING.replacen(
            "SEQUENCE:0\r\n",
            "RRULE:FREQ=WEEKLY;COUNT=3\r\nEXDATE:20261116T150000Z\r\nSEQUENCE:0\r\n",
            1,
        );
        let recurring: &'static str = Box::leak(recurring.into_boxed_str());
        let mut server = Server::new_async().await;
        let (_seen, get, put) = serve_series(&mut server, recurring, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        add_event_exdate(
            &client(),
            &cal_url,
            "/calendars/alice/work/series.ics|EBFB90D1-F3C9-4E8C-B18E-211595E15C22",
            Utc.with_ymd_and_hms(2026, 11, 16, 15, 0, 0).unwrap(),
            &creds(&server.url()),
        )
        .await
        .unwrap();
        get.assert_async().await;
        put.assert_async().await;
    }

    /// An invitation someone else organizes, read for this account, as the
    /// host holds it before an edit.
    fn invitation(cal_url: &Url, body: &'static str) -> Vec<Event> {
        crate::mapping::parse_calendar_data_as(
            body,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &ical_mapping::fixtures::icloud_identity(),
        )
        .unwrap()
    }

    fn invitation_master(cal_url: &Url, body: &'static str) -> Event {
        let mut event = invitation(cal_url, body).remove(0);
        event.etag = Some("\"server-etag\"".into());
        event
    }

    /// Decision 77a: a save of someone else's meeting writes the server's own
    /// block back with only its alarms changed. Everything the organizer
    /// wrote — the zone, SEQUENCE, STATUS, the people, Apple's own
    /// properties, even DTSTAMP — goes back byte for byte.
    #[tokio::test]
    async fn an_invitation_reminder_edit_changes_only_its_alarms() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (seen, get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        edit.reminders.push(cal_core::Reminder {
            kind: cal_core::ReminderKind::Relative { minutes_before: 60 },
            sound: Some(cal_core::SoundConfig {
                source: cal_core::SoundSource::Silent,
                volume: 20,
            }),
        });
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();

        // The one new alarm, before the block's own end.
        assert_eq!(sent.matches("BEGIN:VALARM").count(), 7, "{sent}");
        // The serialiser writes a relative trigger in seconds.
        assert!(sent.contains("TRIGGER:-PT3600S"), "{sent}");
        assert!(
            !sent.contains("BEGIN:VALARM\r\nDTSTAMP"),
            "a VALARM has no DTSTAMP: {sent}"
        );
        let master_end = sent.find("END:VEVENT").unwrap();
        assert!(
            sent[..master_end].contains("TRIGGER:-PT3600S"),
            "in the master's block: {sent}"
        );
        // The alarms the user kept are the server's own text, mark and all.
        for kept in [
            "UID:11111111-1111-4111-8111-111111111111",
            "X-APPLE-DEFAULT-ALARM:TRUE\r\nEND:VALARM",
            "ACTION:AUDIO",
            "ATTACH;VALUE=URI:Basso",
            "TRIGGER;RELATED=END:-PT5M",
            "ATTENDEE:mailto:toni@example.org",
            "TRIGGER:-P1M",
        ] {
            assert!(sent.contains(kept), "kept {kept}: {sent}");
        }
        // The event-level default mark goes: the alarms are no longer the
        // account's default set.
        assert!(
            !sent.contains("X-APPLE-DEFAULT-ALARM:TRUE\r\nX-APPLE-TRAVEL"),
            "the event-level mark is gone: {sent}"
        );
        // And everything else of the resource is untouched.
        for line in [
            "BEGIN:VTIMEZONE",
            "TZID:Europe/Berlin",
            "DTSTART;TZID=Europe/Berlin:20261109T160000",
            "DTSTAMP:20260919T184800Z",
            "CREATED:20260901T090000Z",
            "LAST-MODIFIED:20260918T101500Z",
            "ORGANIZER;CN=Boss;EMAIL=boss@example.net:mailto:boss@example.net",
            "SEQUENCE:2",
            "STATUS:CONFIRMED",
            "TRANSP:OPAQUE",
            "X-APPLE-TRAVEL-ADVISORY-BEHAVIOR:AUTOMATIC",
            "SUMMARY:Aperio R6 fremde, verschoben",
        ] {
            assert!(sent.contains(line), "kept {line}: {sent}");
        }
        assert_eq!(
            sent.matches("ATTENDEE;CN=Boss").count(),
            1,
            "the people are not rewritten: {sent}"
        );
    }

    /// A reminder edit of a zoned single someone else organizes is the
    /// account's own change: the zones it read are the zones it sends back,
    /// so `reply_only_verdict` sees no change of the organizer's
    /// (DESIGN-event-time-zone.md, T5), and the block goes back with its
    /// times as the organizer wrote them.
    #[tokio::test]
    async fn a_reminder_edit_of_a_zoned_single_invitation_is_the_accounts_own() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let end = "END:VEVENT\r\n";
        let master_end = ICLOUD_INVITATION.find(end).unwrap() + end.len();
        let single = format!("{}END:VCALENDAR\r\n", &ICLOUD_INVITATION[..master_end]).replacen(
            "RRULE:FREQ=WEEKLY;COUNT=4\r\n",
            "",
            1,
        );
        let single: &'static str = Box::leak(single.into_boxed_str());
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, single, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, single);
        assert!(edit.organized_elsewhere);
        assert!(edit.recurrence.is_none());
        assert_eq!(edit.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(edit.end_tzid.as_deref(), Some("Europe/Berlin"));
        edit.reminders.push(cal_core::Reminder {
            kind: cal_core::ReminderKind::Relative { minutes_before: 60 },
            sound: Some(cal_core::SoundConfig {
                source: cal_core::SoundSource::Silent,
                volume: 20,
            }),
        });
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert!(sent.contains("TRIGGER:-PT3600S"), "{sent}");
        assert!(
            sent.contains("DTSTART;TZID=Europe/Berlin:20261109T160000\r\n"),
            "{sent}"
        );
        assert!(
            sent.contains("DTEND;TZID=Europe/Berlin:20261109T163000\r\n"),
            "{sent}"
        );
    }

    /// Apple's silent alarm, exactly as the iPhone writes it.
    const SILENT: &str =
        "BEGIN:VALARM\r\nACTION:NONE\r\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z\r\nEND:VALARM\r\n";

    fn apple_ctx() -> WriteCtx {
        WriteCtx {
            apple_silent_alarm: true,
            ..icloud_ctx()
        }
    }

    /// Live test E1 (2026-11-08): without the silent alarm, the iPhone added
    /// its own default alert to every appointment Aperio made. With it, the
    /// iPhone shows the appointment's alerts and nothing else — "None" for one
    /// without reminders (E4). Never on another server.
    #[test]
    fn an_icloud_create_carries_apples_silent_alarm() {
        let reminded = NewEvent {
            reminders: vec![cal_core::Reminder {
                kind: cal_core::ReminderKind::Relative { minutes_before: 7 },
                sound: None,
            }],
            ..sample_new_event()
        };
        let made = new_event_body("uid-1", &reminded, &apple_ctx()).unwrap();
        assert_eq!(made.body.matches(SILENT).count(), 1, "{}", made.body);
        assert_eq!(
            made.body.matches("BEGIN:VALARM").count(),
            2,
            "{}",
            made.body
        );

        let bare = new_event_body("uid-1", &sample_new_event(), &apple_ctx()).unwrap();
        assert_eq!(
            bare.body.matches("BEGIN:VALARM").count(),
            1,
            "{}",
            bare.body
        );
        assert!(bare.body.contains(SILENT), "{}", bare.body);

        let elsewhere = new_event_body("uid-1", &reminded, &icloud_ctx()).unwrap();
        assert!(
            !elsewhere.body.contains("ACTION:NONE"),
            "{}",
            elsewhere.body
        );
    }

    /// An appointment made on the iPhone that an earlier Aperio save damaged:
    /// its silent alarm came back as a DISPLAY alarm at 1976, which the iPhone
    /// shows as an alert "at time of event" beside its own default (live test
    /// E6). The next save puts the silent alarm back, once.
    const IPHONE_DAMAGED: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
PRODID:-//Apple Inc.//iPhone OS 27.2//EN\r\nBEGIN:VEVENT\r\nUID:iphone-1\r\n\
DTSTAMP:20261108T143002Z\r\nDTSTART:20261214T140000Z\r\nDTEND:20261214T150000Z\r\n\
SUMMARY:Probe\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Erinnerung\r\n\
TRIGGER:PT0S\r\nUID:alarm-1\r\nX-WR-ALARMUID:alarm-1\r\nEND:VALARM\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Probe\r\n\
TRIGGER;VALUE=DATE-TIME:19760401T005545Z\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[tokio::test]
    async fn an_icloud_save_puts_apples_silent_alarm_back_once() {
        for ctx in [apple_ctx(), WriteCtx::default()] {
            let mut server = Server::new_async().await;
            let (seen, _get, put) =
                serve_series(&mut server, IPHONE_DAMAGED, "\"server-etag\"", 1).await;
            let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let mut edit = crate::mapping::parse_calendar_data_as(
                IPHONE_DAMAGED,
                cal_url.as_str(),
                Some("/calendars/alice/work/series.ics"),
                &Default::default(),
            )
            .unwrap()
            .remove(0);
            assert_eq!(edit.reminders.len(), 1, "the 1976 alarm is no reminder");
            edit.title = "Probe umbenannt".into();
            edit.etag = Some("\"server-etag\"".into());
            update_event(&client(), edit, &creds(&server.url()), &ctx)
                .await
                .unwrap();
            put.assert_async().await;
            let sent = seen.lock().unwrap()[0].clone();
            // Restored on any server: the damage was Aperio's own.
            assert_eq!(sent.matches(SILENT).count(), 1, "{sent}");
            assert_eq!(sent.matches("19760401T005545Z").count(), 1, "{sent}");
            assert!(sent.contains("UID:alarm-1"), "{sent}");
        }
    }

    #[tokio::test]
    async fn a_new_icloud_exception_carries_the_silent_alarm_too() {
        // The iPhone decides per VEVENT, so a series with an exception needs
        // the silent alarm in both.
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:Weekly sync\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, body, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        update_event(
            &client(),
            moved_override(&cal_url),
            &creds(&server.url()),
            &apple_ctx(),
        )
        .await
        .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert_eq!(sent.matches("BEGIN:VEVENT").count(), 2, "{sent}");
        assert_eq!(sent.matches(SILENT).count(), 2, "{sent}");
    }

    #[tokio::test]
    async fn an_invitation_gets_the_silent_alarm_only_once_apples_default_is_gone() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        // Kept: Apple's flagged default stays the default, and the silent
        // alarm would tell the iPhone it was removed.
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        edit.reminders.push(cal_core::Reminder {
            kind: cal_core::ReminderKind::Relative { minutes_before: 60 },
            sound: None,
        });
        update_event(&client(), edit, &creds(&server.url()), &apple_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert!(!sent.contains("ACTION:NONE"), "{sent}");

        // Removed: the iPhone must not bring its default back, and only the
        // block this write changes is touched.
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        edit.reminders.clear();
        update_event(&client(), edit, &creds(&server.url()), &apple_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let master_end = sent.find("END:VEVENT").unwrap();
        assert!(sent[..master_end].contains(SILENT), "{sent}");
        assert_eq!(sent.matches(SILENT).count(), 1, "{sent}");
        assert!(
            sent.contains("TRIGGER:-P1M"),
            "an unshown alarm stays: {sent}"
        );
    }

    /// The alarms are spliced into the copy just read, but the reminders
    /// written are the ones the CALLER saw. So the PUT is guarded by the
    /// caller's version, not by the one the splice came from: a reminders-only
    /// edit passes the verdict whatever the version, and with the fresh ETag a
    /// save from a second device would quietly drop the alarm the first set.
    #[tokio::test]
    async fn an_invitation_reminder_edit_is_guarded_by_the_callers_version() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        // The resource moved on since this copy was read: the GET answers
        // "server-etag", and only "caller-etag" is accepted on the PUT.
        let (_seen, get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"caller-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        edit.etag = Some("\"caller-etag\"".into());
        edit.reminders.push(cal_core::Reminder {
            kind: cal_core::ReminderKind::Relative { minutes_before: 60 },
            sound: None,
        });
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
    }

    /// An alarm the read shows as a reminder is claimed by that reminder,
    /// whatever its ACTION or the end it is triggered from. Classifying it
    /// more strictly would keep it AND render a second one beside it, and the
    /// reminder would multiply on every save.
    #[tokio::test]
    async fn an_audio_or_end_related_alarm_is_claimed_not_duplicated() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        // What the editor shows for this invitation, plus one new reminder.
        assert_eq!(
            edit.reminders
                .iter()
                .map(|r| r.kind.clone())
                .collect::<Vec<_>>(),
            [
                cal_core::ReminderKind::Relative { minutes_before: 15 },
                cal_core::ReminderKind::Relative { minutes_before: 30 },
                cal_core::ReminderKind::Email {
                    minutes_before: 1440
                },
                cal_core::ReminderKind::RelativeToEnd { minutes_before: 5 },
            ],
            "the read shows an audio alarm as a reminder, an end-related one as one before the end"
        );
        edit.reminders.push(cal_core::Reminder {
            kind: cal_core::ReminderKind::Relative { minutes_before: 60 },
            sound: None,
        });
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert_eq!(sent.matches("ACTION:AUDIO").count(), 1, "{sent}");
        assert_eq!(
            sent.matches("TRIGGER;RELATED=END:-PT5M").count(),
            1,
            "{sent}"
        );
        assert_eq!(sent.matches("TRIGGER:-PT30M").count(), 1, "{sent}");
        assert_eq!(sent.matches("ACTION:EMAIL").count(), 1, "{sent}");
    }

    /// A reminder the user removed goes; one Aperio never showed stays.
    #[tokio::test]
    async fn a_removed_reminder_goes_and_an_unshown_alarm_stays() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        edit.reminders.retain(|r| {
            !matches!(
                r.kind,
                cal_core::ReminderKind::Relative { minutes_before: 30 }
            )
        });
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert!(
            !sent.contains("ACTION:AUDIO"),
            "the removed one goes: {sent}"
        );
        assert!(
            sent.contains("TRIGGER:-P1M"),
            "an alarm Aperio never showed is not deleted by an Aperio edit: {sent}"
        );
    }

    /// Only the organizer changes a meeting's title, time or people. The
    /// refusal names the field and nothing is sent.
    #[tokio::test]
    async fn an_invitation_title_edit_is_refused_before_any_put() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (_seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        edit.title = "Mein eigener Titel".into();
        let err = update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap_err();
        put.assert_async().await;
        assert_eq!(
            said(err),
            ("forbidden", "reply-only-invitation: title".into())
        );
    }

    /// The same for a series the user tried to end early.
    #[tokio::test]
    async fn an_invitation_series_truncation_is_refused() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (_seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        if let Some(recurrence) = edit.recurrence.as_mut() {
            recurrence.rrule = "FREQ=WEEKLY;UNTIL=20261123T150000Z".into();
        }
        let err = update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap_err();
        put.assert_async().await;
        assert_eq!(
            said(err),
            ("forbidden", "reply-only-invitation: recurrence".into())
        );
    }

    /// A guest the organizer added while the editor was open is not the
    /// user's doing: that is a conflict, not a refusal, and the user is asked
    /// to look at the new copy rather than told they may not do what they did
    /// not do.
    #[tokio::test]
    async fn a_guest_the_organizer_added_is_a_conflict_not_a_refusal() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (_seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        // The copy the user edited is older than the server's.
        edit.etag = Some("\"older\"".into());
        edit.attendees.push("carol@example.net".into());
        let err = update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap_err();
        put.assert_async().await;
        assert!(
            matches!(err, CaldavError::Http { status: 412, .. }),
            "{err:?}"
        );
    }

    /// And without any version at all the same rule holds: "unknown" is not
    /// "unchanged".
    #[tokio::test]
    async fn an_invitation_edit_without_an_etag_is_a_conflict_not_a_refusal() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (_seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        edit.etag = None;
        edit.location = Some("Ein anderer Raum".into());
        let err = update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap_err();
        put.assert_async().await;
        assert!(
            matches!(err, CaldavError::Http { status: 412, .. }),
            "{err:?}"
        );
    }

    /// An invitation saved without a change sends nothing: every PUT of a
    /// scheduling object is traffic on the organizer's server. A colour the
    /// server sent back is no change either, because iCloud stores none.
    #[tokio::test]
    async fn an_invitation_save_that_changes_nothing_puts_nothing() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (_seen, get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = invitation_master(&cal_url, ICLOUD_INVITATION);
        edit.color_label = Some(cal_core::ColorLabelId("label".into()));
        edit.color_hex = None;
        edit.sound = None;
        let saved = update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        assert_eq!(saved.etag.as_deref(), Some("\"server-etag\""));
    }

    /// One changed occurrence of an invitation: its own block gets the
    /// alarms, and the master and the other blocks are untouched.
    #[tokio::test]
    async fn an_invitation_occurrence_reminder_edit_touches_only_its_block() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut occurrence = invitation(&cal_url, ICLOUD_INVITATION).remove(1);
        occurrence.etag = Some("\"server-etag\"".into());
        occurrence.reminders.push(cal_core::Reminder {
            kind: cal_core::ReminderKind::Relative { minutes_before: 90 },
            sound: None,
        });
        update_event(&client(), occurrence, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let master_end = sent.find("END:VEVENT").unwrap();
        assert!(
            !sent[..master_end].contains("TRIGGER:-PT5400S"),
            "not in the master: {sent}"
        );
        assert!(
            sent[master_end..].contains("TRIGGER:-PT5400S"),
            "in the occurrence: {sent}"
        );
        assert!(
            sent.contains("SUMMARY:Aperio R6 fremde, verschoben"),
            "{sent}"
        );
        assert_eq!(sent.matches("BEGIN:VALARM").count(), 7, "{sent}");
    }

    /// An all-day series is excluded by a DATE, the way it names its own
    /// occurrences. A UTC date-time excludes nothing there, so the occurrence
    /// would come back — and on an invitation the promised decline would
    /// never be sent.
    #[tokio::test]
    async fn an_all_day_occurrence_is_excluded_by_a_date_exdate() {
        use ical_mapping::fixtures::ICLOUD_ALL_DAY_INVITATION;
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ICLOUD_ALL_DAY_INVITATION, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        add_event_exdate(
            &client(),
            &cal_url,
            "/calendars/alice/work/series.ics|9C1F6A4E-0B77-4E1E-9F6E-51D2A0C9B7A1",
            // Built the way an all-day occurrence is: local midnight as an
            // instant. East of Greenwich that is the day BEFORE in UTC, which
            // is what made the old line exclude nothing.
            Local
                .with_ymd_and_hms(2026, 11, 16, 0, 0, 0)
                .unwrap()
                .with_timezone(&Utc),
            &creds(&server.url()),
        )
        .await
        .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert!(sent.contains("EXDATE;VALUE=DATE:20261116"), "{sent}");
        assert!(!sent.contains("EXDATE:20261116T000000Z"), "{sent}");
    }

    /// An answer whose read a busy server turned away (503 with Retry-After)
    /// sent nothing: busy, never "may have been saved" (decision 270).
    #[tokio::test]
    async fn an_answer_whose_read_is_busy_is_busy_and_sends_nothing() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/calendars/alice/work/series.ics")
            .with_status(503)
            .with_header("retry-after", "30")
            .create_async()
            .await;
        let put = server
            .mock("PUT", "/calendars/alice/work/series.ics")
            .expect(0)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let err = respond_to_event(
            &client(),
            &cal_url,
            "/calendars/alice/work/series.ics|9C1F6A4E-0B77-4E1E-9F6E-51D2A0C9B7A1",
            "toni@example.org",
            AttendeeStatus::Accepted,
            true,
            &creds(&server.url()),
        )
        .await
        .unwrap_err();
        assert!(crate::busy_detail(&err).is_some(), "{err:?}");
        put.assert_async().await;
    }

    /// Answering touches the event's own row and nothing else: an e-mail
    /// alarm carries an ATTENDEE line of its own, which has no PARTSTAT, and
    /// an address that merely contains the account's is somebody else.
    #[tokio::test]
    async fn an_answer_leaves_an_email_alarms_attendee_alone() {
        use ical_mapping::fixtures::ICLOUD_INVITATION;
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ICLOUD_INVITATION, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        respond_to_event(
            &client(),
            &cal_url,
            "/calendars/alice/work/series.ics|9C1F6A4E-0B77-4E1E-9F6E-51D2A0C9B7A1",
            "toni@example.org",
            AttendeeStatus::Accepted,
            true,
            &creds(&server.url()),
        )
        .await
        .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert!(
            sent.contains("ATTENDEE:mailto:toni@example.org\r\n"),
            "the e-mail alarm's own row keeps its text, PARTSTAT-free: {sent}"
        );
        // Read as the lines read: a rewritten row is folded again.
        let flat = sent.replace("\r\n ", "");
        assert_eq!(
            flat.matches("PARTSTAT=ACCEPTED").count(),
            3,
            "the account's rows in both blocks, and the organizer's own: {flat}"
        );
        assert!(
            flat.contains(
                "EMAIL=toni@example.org;PARTSTAT=ACCEPTED;ROLE=REQ-PARTICIPANT:/aB1/principal/"
            ),
            "the account's own row in the master: {flat}"
        );
        assert!(
            flat.contains("PARTSTAT=ACCEPTED;ROLE=CHAIR:mailto:boss@example.net"),
            "the organizer's row is untouched: {flat}"
        );
    }

    #[test]
    fn an_answer_does_not_match_a_longer_address() {
        let body = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n\
ATTENDEE;CN=Other;PARTSTAT=NEEDS-ACTION:mailto:atoni@example.org\r\n\
ATTENDEE;CN=Me;PARTSTAT=NEEDS-ACTION:mailto:toni@example.org\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        let out = set_self_partstat(body, "toni@example.org", "DECLINED").unwrap();
        assert!(
            out.contains("CN=Other;PARTSTAT=NEEDS-ACTION:mailto:atoni@example.org"),
            "{out}"
        );
        assert!(
            out.contains("CN=Me;PARTSTAT=DECLINED:mailto:toni@example.org"),
            "{out}"
        );
    }

    /// A 403 on a write is the server refusing that change, not the
    /// credentials: it names its precondition.
    #[tokio::test]
    async fn a_403_on_a_write_names_the_refused_precondition() {
        let mut server = Server::new_async().await;
        let _get = serve_copy(&mut server, standup_body("Old standup")).await;
        let _put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .with_status(403)
            .with_body(
                r#"<?xml version="1.0"?><D:error xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><C:allowed-attendee-scheduling-object-change/></D:error>"#,
            )
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let err = update_event(
            &client(),
            sample_existing_event(&cal_url),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(
            said(err),
            (
                "forbidden",
                "reply-only-invitation: allowed-attendee-scheduling-object-change".into()
            )
        );
    }

    /// A new event names its guests only as a meeting the server schedules:
    /// when the user notifies. It echoes what it wrote, and nobody else.
    #[tokio::test]
    async fn a_new_meeting_names_its_guests_only_when_notifying() {
        use std::sync::{Arc, Mutex};
        let mut server = Server::new_async().await;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let _put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .expect(2)
            .with_status(201)
            .with_body_from_request(move |request| {
                sink.lock()
                    .unwrap()
                    .push(request.utf8_lossy_body().unwrap().into_owned());
                Vec::new()
            })
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut meeting = sample_new_event();
        meeting.attendees = vec![
            "Doe, Jane <jane@example.net>".into(),
            "toni@example.org".into(),
        ];
        let silent = create_event(
            &client(),
            &cal_url,
            meeting.clone(),
            &creds(&server.url()),
            &icloud_ctx(),
        )
        .await
        .unwrap();
        assert!(silent.attendees.is_empty(), "{:?}", silent.attendees);
        meeting.send_invitations = true;
        let invited = create_event(
            &client(),
            &cal_url,
            meeting,
            &creds(&server.url()),
            &icloud_ctx(),
        )
        .await
        .unwrap();
        assert_eq!(invited.attendees, ["Doe, Jane <jane@example.net>"]);
        assert_eq!(invited.organizer.as_deref(), Some("toni@example.org"));
        let bodies = seen.lock().unwrap().clone();
        assert!(!bodies[0].contains("ATTENDEE"), "{}", bodies[0]);
        assert!(
            bodies[1].contains("ORGANIZER:mailto:toni@example.org\r\n"),
            "{}",
            bodies[1]
        );
        assert!(
            bodies[1].contains("ATTENDEE;CN=\"Doe, Jane\";"),
            "{}",
            bodies[1]
        );
        assert_eq!(
            bodies[1].matches("ATTENDEE").count(),
            1,
            "the account is no guest"
        );
    }

    #[tokio::test]
    async fn delete_event_reports_404_as_not_found_outcome() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock(
                "DELETE",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .with_status(404)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        // The server already lost the row. That is no error here, but the
        // outcome distinguishes "actually deleted" from "wasn't there": the
        // caller says which of the two it can take for done.
        let outcome = delete_event(
            &client(),
            &cal_url,
            "abc-123@aperio",
            None,
            &creds(&server.url()),
        )
        .await
        .unwrap();
        assert_eq!(outcome, DeleteOutcome::NotFound);
    }

    #[tokio::test]
    async fn delete_event_reports_2xx_as_deleted_outcome() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock(
                "DELETE",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .with_status(204)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let outcome = delete_event(
            &client(),
            &cal_url,
            "abc-123@aperio",
            None,
            &creds(&server.url()),
        )
        .await
        .unwrap();
        assert_eq!(outcome, DeleteOutcome::Deleted);
    }

    /// A deletion goes over the version the user saw alone: the server turns it down
    /// where the resource has another by now, and nothing is removed.
    #[tokio::test]
    async fn a_deletion_names_the_version_the_user_saw() {
        let mut server = Server::new_async().await;
        let delete = server
            .mock(
                "DELETE",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .match_header("if-match", "\"seen\"")
            .with_status(412)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let err = delete_event(
            &client(),
            &cal_url,
            "abc-123@aperio",
            Some("\"seen\""),
            &creds(&server.url()),
        )
        .await
        .unwrap_err();
        delete.assert_async().await;
        assert!(
            matches!(err, CaldavError::Http { status: 412, .. }),
            "{err:?}"
        );
    }

    /// A 403 on a delete or on an answer's PUT is the server refusing that
    /// write, like on any other PUT: it names its precondition.
    #[tokio::test]
    async fn a_403_on_a_delete_or_an_answer_names_the_refused_precondition() {
        const REFUSAL: &str =
            r#"<?xml version="1.0"?><D:error xmlns:D="DAV:"><D:need-privileges/></D:error>"#;
        let mut server = Server::new_async().await;
        let _delete = server
            .mock(
                "DELETE",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .with_status(403)
            .with_body(REFUSAL)
            .create_async()
            .await;
        let _get = serve_copy(
            &mut server,
            standup_body("Standup").replacen(
                "END:VEVENT\r\n",
                "ORGANIZER:mailto:boss@example.com\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:me@example.com\r\nEND:VEVENT\r\n",
                1,
            ),
        )
        .await;
        let _put = server
            .mock(
                "PUT",
                mockito::Matcher::Regex(r"^/calendars/alice/work/.+\.ics$".into()),
            )
            .with_status(403)
            .with_body(REFUSAL)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let refused = |err: CaldavError| {
            assert_eq!(
                said(err),
                ("forbidden", "server-refused: need-privileges".into())
            )
        };
        refused(
            delete_event(
                &client(),
                &cal_url,
                "abc-123@aperio",
                None,
                &creds(&server.url()),
            )
            .await
            .unwrap_err(),
        );
        refused(
            respond_to_event(
                &client(),
                &cal_url,
                "abc-123@aperio",
                "me@example.com",
                AttendeeStatus::Accepted,
                true,
                &creds(&server.url()),
            )
            .await
            .unwrap_err(),
        );
    }

    #[test]
    fn override_recurrence_id_reads_the_rid_suffix() {
        assert_eq!(
            override_recurrence_id("href|uid::rid::2026-08-17T09:00:00Z"),
            Some(Utc.with_ymd_and_hms(2026, 8, 17, 9, 0, 0).unwrap()),
        );
        // A master / plain id has no ::rid:: suffix.
        assert_eq!(override_recurrence_id("href|uid"), None);
    }

    #[test]
    fn merge_drops_tail_overrides_keeps_in_range_ones() {
        // Master + two RECURRENCE-ID overrides: one before the cutoff (kept), one
        // after (the deleted tail → dropped).
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n\
BEGIN:VEVENT\r\nUID:series-1@aperio\r\nDTSTART:20260803T090000Z\r\nDTEND:20260803T093000Z\r\n\
SUMMARY:Weekly sync\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1@aperio\r\nRECURRENCE-ID:20260803T090000Z\r\nDTSTART:20260803T100000Z\r\n\
DTEND:20260803T103000Z\r\nSUMMARY:Moved head\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1@aperio\r\nRECURRENCE-ID:20260817T090000Z\r\nDTSTART:20260817T100000Z\r\n\
DTEND:20260817T103000Z\r\nSUMMARY:Moved tail\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

        // The truncated master, serialised the same way update_event would.
        let master = Event {
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            pending: None,
            was: None,
            zones_read_only: false,
            organized_elsewhere: false,
            id: "series-1@aperio".into(),
            calendar_id: "https://example.com/cal/".into(),
            title: "Weekly sync".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 8, 3, 9, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 8, 3, 9, 30, 0).unwrap(),
            all_day: false,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260810T085959Z".into(),
                exceptions: Vec::new(),
            }),
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: true,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            etag: None,
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let master_vcal = event_to_ical(&master);
        let last = LastSlot::of(&master).unwrap();

        let merged = merge_with_overrides(
            body,
            &master_vcal,
            "https://example.com/cal/",
            |rid| !last.is_before(rid),
            |_| None,
            str::to_string,
        )
        .expect("body parses cleanly");

        // The in-range override is kept verbatim; the tail override is gone.
        assert!(
            merged.contains("SUMMARY:Moved head"),
            "in-range override kept: {merged}"
        );
        assert!(
            !merged.contains("Moved tail") && !merged.contains("20260817"),
            "tail override dropped: {merged}"
        );
        // The master carries the new UNTIL, and there is exactly one kept override.
        assert!(merged.contains("UNTIL=20260810T085959Z"));
        assert_eq!(
            merged.matches("RECURRENCE-ID").count(),
            1,
            "only the in-range override remains: {merged}"
        );
    }

    #[test]
    fn split_vevent_blocks_ignores_a_folded_begin_vevent_in_a_value() {
        // A DESCRIPTION whose folded continuation line reads "BEGIN:VEVENT" must
        // NOT be treated as a component boundary — folded lines carry a leading
        // space, so the master block keeps its whole value and stays one block.
        let body = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\nUID:a\r\nDESCRIPTION:hello\r\n BEGIN:VEVENT\r\n world\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID:20260803T090000Z\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";
        let blocks = split_vevent_blocks(body);
        assert_eq!(
            blocks.len(),
            2,
            "the folded BEGIN:VEVENT is not a boundary: {blocks:?}"
        );
        assert!(
            blocks[0].contains("DESCRIPTION:hello")
                && blocks[0].contains(" world")
                && blocks[0].contains(" BEGIN:VEVENT"),
            "master block keeps its whole folded value: {:?}",
            blocks[0]
        );
    }

    #[test]
    fn merge_bails_on_block_count_mismatch() {
        // A VEVENT without a UID won't map, so parsed.len() != blocks.len() → None
        // (caller falls back to the plain master-only PUT).
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nDTSTART:20260803T090000Z\r\nSUMMARY:No UID\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let until = Utc.with_ymd_and_hms(2026, 8, 10, 0, 0, 0).unwrap();
        assert_eq!(
            merge_with_overrides(
                body,
                "MASTER",
                "https://example.com/cal/",
                |rid| rid <= until,
                |_| None,
                str::to_string,
            ),
            Err(MergeRefusal::Unreadable),
        );
    }

    /// A zoned weekly series as an iPhone stores it: the zone, the master, and
    /// two overrides. The first stands in for the 15 June slot and was moved
    /// three days on; the second only got a new title.
    const SERIES_BODY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
PRODID:-//Apple Inc.//iPhone OS 18//EN\r\n\
BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\n\
BEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\n\
TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nTZNAME:CET\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:19700329T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\n\
TZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nTZNAME:CEST\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART;TZID=Europe/Berlin:20260608T090000\r\nDTEND;TZID=Europe/Berlin:20260608T093000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:Weekly sync\r\n\
X-APPLE-TRAVEL-ADVISORY-BEHAVIOR:AUTOMATIC\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\n\
RECURRENCE-ID;TZID=Europe/Berlin:20260615T090000\r\n\
DTSTART;TZID=Europe/Berlin:20260618T140000\r\nDTEND;TZID=Europe/Berlin:20260618T143000\r\n\
SUMMARY:Moved far\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Event reminder\r\nTRIGGER:-PT15M\r\n\
UID:alarm-a\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\n\
RECURRENCE-ID;TZID=Europe/Berlin:20260622T090000\r\n\
DTSTART;TZID=Europe/Berlin:20260622T090000\r\nDTEND;TZID=Europe/Berlin:20260622T093000\r\n\
SUMMARY:Retitled\r\nX-CUSTOM-PROP:kept byte for byte\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    /// The 15 June slot of [`SERIES_BODY`]: 09:00 in Berlin, summer time.
    fn moved_slot() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 15, 7, 0, 0).unwrap()
    }

    /// The block of [`SERIES_BODY`] that starts with `marker`'s VEVENT.
    fn block_of<'a>(body: &'a str, marker: &str) -> &'a str {
        let at = body.find(marker).expect("marker in body");
        let from = body[..at].rfind("BEGIN:VEVENT").unwrap();
        let to = at + body[at..].find("END:VEVENT\r\n").unwrap() + "END:VEVENT\r\n".len();
        &body[from..to]
    }

    /// Mocks `GET` of the series resource with `body`, and a `PUT` of it that
    /// records what it was sent and must come `puts` times. Returns the
    /// recorder.
    /// A meeting invited by file that goes iCloud's way now is written in
    /// two steps: without its guests, then with the ORGANIZER and them, so
    /// iCloud invites them (round 4 of `icloud-invite`, W1). A second write
    /// that fails takes the first back, so the guests are not lost.
    #[tokio::test]
    async fn a_meeting_invited_by_file_goes_the_providers_way_in_two_steps() {
        const BY_FILE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART:20261221T090000Z\r\nDTEND:20261221T100000Z\r\nSUMMARY:Planning\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:bob@example.net\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let edit_for = |server: &Server| {
            let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let mut edit = crate::mapping::parse_calendar_data_as(
                BY_FILE,
                cal_url.as_str(),
                Some("/calendars/alice/work/series.ics"),
                &ical_mapping::fixtures::icloud_identity(),
            )
            .unwrap()
            .remove(0);
            assert!(edit.invites_by_file, "read as invited by file");
            edit.invites_by_file = false;
            edit.send_invitations = true;
            edit.etag = Some("\"server-etag\"".into());
            edit
        };

        // Both writes land.
        let mut server = Server::new_async().await;
        let (seen, _get, cleared) = serve_series(&mut server, BY_FILE, "\"server-etag\"", 1).await;
        let invited_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = std::sync::Arc::clone(&invited_seen);
        let invited = server
            .mock("PUT", "/calendars/alice/work/series.ics")
            .match_header("if-match", "\"new-etag\"")
            .expect(1)
            .with_status(204)
            .with_header("etag", "\"final-etag\"")
            .with_body_from_request(move |request| {
                sink.lock()
                    .unwrap()
                    .push(request.utf8_lossy_body().unwrap().into_owned());
                Vec::new()
            })
            .create_async()
            .await;
        let saved = update_event(
            &client(),
            edit_for(&server),
            &creds(&server.url()),
            &icloud_ctx(),
        )
        .await
        .unwrap();
        cleared.assert_async().await;
        invited.assert_async().await;
        let first = seen.lock().unwrap()[0].clone();
        assert!(!first.contains("ATTENDEE"), "{first}");
        assert!(!first.contains("ORGANIZER"), "{first}");
        let second = invited_seen.lock().unwrap()[0].clone();
        assert!(second.contains("ORGANIZER"), "{second}");
        assert!(second.contains("mailto:bob@ex"), "{second}");
        assert_eq!(saved.etag.as_deref(), Some("\"final-etag\""));

        // The second write fails: the guests go back, matched against the
        // version the server holds after the first write, read fresh.
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        const CLEARED: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART:20261221T090000Z\r\nDTEND:20261221T100000Z\r\nSUMMARY:Planning\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let stripped = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&stripped);
        let _get = server
            .mock("GET", "/calendars/alice/work/series.ics")
            .with_status(200)
            .with_header("etag", "\"get-etag\"")
            .with_body_from_request(move |_| {
                if seen.load(Ordering::SeqCst) {
                    CLEARED.as_bytes().to_vec()
                } else {
                    BY_FILE.as_bytes().to_vec()
                }
            })
            .create_async()
            .await;
        let mark = Arc::clone(&stripped);
        let cleared = server
            .mock("PUT", "/calendars/alice/work/series.ics")
            .match_header("if-match", "\"server-etag\"")
            .expect(1)
            .with_status(204)
            .with_header("etag", "\"new-etag\"")
            .with_body_from_request(move |_| {
                mark.store(true, Ordering::SeqCst);
                Vec::new()
            })
            .create_async()
            .await;
        let refused = server
            .mock("PUT", "/calendars/alice/work/series.ics")
            .match_header("if-match", "\"new-etag\"")
            .expect(1)
            .with_status(500)
            .create_async()
            .await;
        let restored = server
            .mock("PUT", "/calendars/alice/work/series.ics")
            .match_header("if-match", "\"get-etag\"")
            .match_body(mockito::Matcher::Exact(BY_FILE.into()))
            .expect(1)
            .with_status(204)
            .create_async()
            .await;
        let failed = update_event(
            &client(),
            edit_for(&server),
            &creds(&server.url()),
            &icloud_ctx(),
        )
        .await;
        assert!(failed.is_err());
        cleared.assert_async().await;
        refused.assert_async().await;
        restored.assert_async().await;
    }

    /// One occurrence of a series invited by file gets its first guest by
    /// file too, as data, whatever the occurrence row said; it never invites
    /// alone (review round 2, finding 3).
    #[tokio::test]
    async fn an_occurrence_of_a_series_invited_by_file_gets_its_guest_as_data() {
        const SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:Weekly sync\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:ana@example.net\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20260615T070000Z\r\nDTSTART:20260616T070000Z\r\n\
DTEND:20260616T073000Z\r\nSUMMARY:Weekly sync, moved\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, SERIES, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let edit = Event {
            attendees: vec!["bob@example.net".into()],
            send_invitations: true,
            invites_by_file: false,
            ..moved_override(&cal_url)
        };
        update_event(&client(), edit, &creds(&server.url()), &icloud_ctx())
            .await
            .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].replace("\r\n ", "");
        assert!(!sent.contains("ORGANIZER"), "{sent}");
        assert!(sent.contains("mailto:bob@example.net"), "{sent}");
    }

    /// The series names an ORGANIZER and no guests, a changed occurrence has
    /// some: taking the ORGANIZER away for the file would cancel that date
    /// for them without a question, so nothing is written (review round 2,
    /// finding 1).
    #[tokio::test]
    async fn no_switch_to_the_file_cancels_an_occurrences_own_guests() {
        const SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:Weekly sync\r\n\
ORGANIZER;CN=Toni Barth;EMAIL=toni@example.org:/aB1/principal/\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20260615T070000Z\r\nDTSTART:20260616T070000Z\r\n\
DTEND:20260616T073000Z\r\nSUMMARY:Weekly sync, moved\r\n\
ORGANIZER;CN=Toni Barth;EMAIL=toni@example.org:/aB1/principal/\r\n\
ATTENDEE;PARTSTAT=ACCEPTED:mailto:carol@example.net\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let (_seen, _get, put) = serve_series(&mut server, SERIES, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = crate::mapping::parse_calendar_data_as(
            SERIES,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &ical_mapping::fixtures::icloud_identity(),
        )
        .unwrap()
        .into_iter()
        .find(|e| !e.id.contains(cal_core::OVERRIDE_ID_MARKER))
        .unwrap();
        edit.attendees = vec!["dave@example.net".into()];
        edit.invites_by_file = true;
        edit.etag = Some("\"server-etag\"".into());
        let refused = update_event(&client(), edit, &creds(&server.url()), &icloud_ctx()).await;
        assert!(refused.is_err());
        put.assert_async().await;
    }

    async fn serve_series(
        server: &mut Server,
        body: &'static str,
        if_match: &str,
        puts: usize,
    ) -> (
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        mockito::Mock,
        mockito::Mock,
    ) {
        use std::sync::{Arc, Mutex};
        let seen = Arc::new(Mutex::new(Vec::new()));
        let get = server
            .mock("GET", "/calendars/alice/work/series.ics")
            .with_status(200)
            .with_header("etag", "\"server-etag\"")
            .with_body(body)
            .create_async()
            .await;
        let sink = Arc::clone(&seen);
        let put = server
            .mock("PUT", "/calendars/alice/work/series.ics")
            .match_header("if-match", if_match)
            .expect(puts)
            .with_status(204)
            .with_header("etag", "\"new-etag\"")
            .with_body_from_request(move |request| {
                let body = request.utf8_lossy_body().unwrap().into_owned();
                sink.lock().unwrap().push(body);
                Vec::new()
            })
            .create_async()
            .await;
        (seen, get, put)
    }

    fn moved_override(cal_url: &Url) -> Event {
        Event {
            id: "/calendars/alice/work/series.ics|series-1::rid::2026-06-15T07:00:00Z".into(),
            title: "Moved again".into(),
            start: Utc.with_ymd_and_hms(2026, 6, 19, 12, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 6, 19, 12, 30, 0).unwrap(),
            reminders: vec![cal_core::Reminder {
                kind: cal_core::ReminderKind::Relative { minutes_before: 15 },
                sound: None,
            }],
            etag: Some("\"res-etag\"".into()),
            ..sample_existing_event(cal_url)
        }
    }

    /// The 22 June block of [`SERIES_BODY`] as the reader reads it, as the
    /// row a save of it starts from.
    fn retitled_override(cal_url: &Url) -> Event {
        let slot = Utc.with_ymd_and_hms(2026, 6, 22, 7, 0, 0).unwrap();
        let blocks = vevent_blocks(SERIES_BODY, cal_url.as_str(), &OwnIdentity::default()).unwrap();
        let read = blocks
            .iter()
            .find(|b| override_recurrence_id(&b.event.id) == Some(slot))
            .unwrap();
        Event {
            id: "/calendars/alice/work/series.ics|series-1::rid::2026-06-22T07:00:00Z".into(),
            calendar_id: cal_url.to_string(),
            etag: Some("\"res-etag\"".into()),
            ..read.event.clone()
        }
    }

    /// A changed occurrence's block names its zones, and its row carries
    /// them (T9, 4c): a save that changes nothing sends nothing (76a).
    #[tokio::test]
    async fn an_occurrence_save_that_changes_nothing_sends_nothing() {
        let mut server = Server::new_async().await;
        let (_seen, get, put) = serve_series(&mut server, SERIES_BODY, "\"res-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let edit = retitled_override(&cal_url);
        assert_eq!(
            (edit.tzid.as_deref(), edit.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );

        let saved = update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        assert_eq!(saved.end_tzid.as_deref(), Some("Europe/Berlin"));
    }

    /// An occurrence ending in a zone the resource does not define yet: its
    /// block names it, and the resource gets its definition once, before the
    /// first VEVENT. The zone the server defined keeps the server's
    /// definition, byte for byte.
    #[tokio::test]
    async fn an_occurrence_in_a_zone_the_resource_lacks_brings_its_definition() {
        let mut server = Server::new_async().await;
        let (seen, get, put) = serve_series(&mut server, SERIES_BODY, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut edit = retitled_override(&cal_url);
        edit.end_tzid = Some("America/New_York".into());

        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let block = block_of(&sent, "RECURRENCE-ID;TZID=Europe/Berlin:20260622");
        assert!(
            block.contains("DTSTART;TZID=Europe/Berlin:20260622T090000"),
            "{block}"
        );
        assert!(
            block.contains("DTEND;TZID=America/New_York:20260622T033000"),
            "{block}"
        );
        assert_eq!(sent.matches("BEGIN:VTIMEZONE").count(), 2, "{sent}");
        assert_eq!(
            sent.matches("TZID:America/New_York\r\n").count(),
            1,
            "{sent}"
        );
        let server_berlin = &SERIES_BODY[component_ranges(SERIES_BODY, "VTIMEZONE")[0].clone()];
        assert!(sent.contains(server_berlin), "{sent}");
        assert!(
            sent.rfind("END:VTIMEZONE").unwrap() < sent.find("BEGIN:VEVENT").unwrap(),
            "{sent}"
        );
    }

    /// The first change to an occurrence in its own zone (79b): the new block
    /// names it, and the resource gets its definition.
    #[tokio::test]
    async fn a_new_occurrence_block_in_its_own_zone_brings_its_definition() {
        let mut server = Server::new_async().await;
        let (seen, get, put) = serve_series(&mut server, SERIES_BODY, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let edit = Event {
            id: "/calendars/alice/work/series.ics|series-1::rid::2026-06-29T07:00:00Z".into(),
            title: "Weekly sync, from Tokyo".into(),
            start: Utc.with_ymd_and_hms(2026, 6, 29, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 6, 29, 8, 30, 0).unwrap(),
            tzid: Some("Asia/Tokyo".into()),
            end_tzid: Some("Asia/Tokyo".into()),
            etag: Some("\"res-etag\"".into()),
            ..sample_existing_event(&cal_url)
        };

        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let block = block_of(&sent, "RECURRENCE-ID;TZID=Europe/Berlin:20260629");
        assert!(
            block.contains("DTSTART;TZID=Asia/Tokyo:20260629T170000"),
            "{block}"
        );
        assert_eq!(sent.matches("TZID:Asia/Tokyo\r\n").count(), 1, "{sent}");
        assert_eq!(sent.matches("TZID:Europe/Berlin\r\n").count(), 1, "{sent}");
        assert!(
            sent.rfind("END:VTIMEZONE").unwrap() < sent.find("BEGIN:VEVENT").unwrap(),
            "{sent}"
        );
    }

    /// The first change to an occurrence that stays in its series' zone: the
    /// resource keeps the server's definition of it, byte for byte, and no
    /// second one joins it.
    #[tokio::test]
    async fn a_new_occurrence_block_in_the_series_zone_keeps_the_servers_definition() {
        let mut server = Server::new_async().await;
        let (seen, get, put) = serve_series(&mut server, SERIES_BODY, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let edit = Event {
            id: "/calendars/alice/work/series.ics|series-1::rid::2026-06-29T07:00:00Z".into(),
            title: "Weekly sync, retitled".into(),
            start: Utc.with_ymd_and_hms(2026, 6, 29, 7, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 6, 29, 7, 30, 0).unwrap(),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            etag: Some("\"res-etag\"".into()),
            ..sample_existing_event(&cal_url)
        };

        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let block = block_of(&sent, "RECURRENCE-ID;TZID=Europe/Berlin:20260629");
        assert!(
            block.contains("DTSTART;TZID=Europe/Berlin:20260629T090000"),
            "{block}"
        );
        assert_eq!(sent.matches("BEGIN:VTIMEZONE").count(), 1, "{sent}");
        let server_berlin = &SERIES_BODY[component_ranges(SERIES_BODY, "VTIMEZONE")[0].clone()];
        assert!(sent.contains(server_berlin), "{sent}");
    }

    /// A definition a changed occurrence brings serves its whole resource:
    /// moved a year on into a zone the resource lacks, updated or minted, its
    /// definition still begins before the series does. A resource defines a
    /// zone once, and a strict client resolves no time before the zone's
    /// first onset (review round 1 of 4c).
    #[tokio::test]
    async fn an_occurrence_moved_a_year_on_brings_a_definition_for_its_whole_series() {
        let from_the_series =
            ical_mapping::vtimezone::vtimezone_for("America/New_York", 2026).unwrap();
        let new_york = |start: DateTime<Utc>, event: Event| Event {
            start,
            end: start + chrono::Duration::minutes(30),
            tzid: Some("America/New_York".into()),
            end_tzid: Some("America/New_York".into()),
            ..event
        };

        let mut server = Server::new_async().await;
        let (seen, get, put) = serve_series(&mut server, SERIES_BODY, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let edit = new_york(
            Utc.with_ymd_and_hms(2027, 6, 21, 13, 0, 0).unwrap(),
            retitled_override(&cal_url),
        );
        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let block = block_of(&sent, "RECURRENCE-ID;TZID=Europe/Berlin:20260622");
        assert!(
            block.contains("DTSTART;TZID=America/New_York:20270621T090000"),
            "{block}"
        );
        assert!(sent.contains(&from_the_series), "{sent}");

        let mut server = Server::new_async().await;
        let (seen, get, put) = serve_series(&mut server, SERIES_BODY, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let edit = new_york(
            Utc.with_ymd_and_hms(2027, 6, 28, 13, 0, 0).unwrap(),
            Event {
                id: "/calendars/alice/work/series.ics|series-1::rid::2026-06-29T07:00:00Z".into(),
                etag: Some("\"res-etag\"".into()),
                ..sample_existing_event(&cal_url)
            },
        );
        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        get.assert_async().await;
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        let block = block_of(&sent, "RECURRENCE-ID;TZID=Europe/Berlin:20260629");
        assert!(
            block.contains("DTSTART;TZID=America/New_York:20270628T090000"),
            "{block}"
        );
        assert!(sent.contains(&from_the_series), "{sent}");
    }

    #[tokio::test]
    async fn an_override_update_rewrites_its_own_block_and_nothing_else() {
        let mut server = Server::new_async().await;
        // The caller's ETag, as for a master: a change since the user last
        // looked still surfaces as a conflict.
        let (seen, get, put) = serve_series(&mut server, SERIES_BODY, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();

        let updated = update_event(
            &client(),
            moved_override(&cal_url),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        get.assert_async().await;
        put.assert_async().await;

        let sent = seen.lock().unwrap()[0].clone();
        let old = block_of(SERIES_BODY, "RECURRENCE-ID;TZID=Europe/Berlin:20260615");
        let from = SERIES_BODY.find(old).unwrap();
        let (before, after) = (&SERIES_BODY[..from], &SERIES_BODY[from + old.len()..]);
        // Everything but the one block goes back byte for byte: the zone, the
        // master, the other override.
        assert!(sent.starts_with(before), "{sent}");
        assert!(sent.ends_with(after), "{sent}");
        let block = &sent[before.len()..sent.len() - after.len()];
        assert!(
            block.starts_with(
                "BEGIN:VEVENT\r\nRECURRENCE-ID;TZID=Europe/Berlin:20260615T090000\r\n"
            ),
            "the slot is copied as the server spelled it: {block}"
        );
        assert!(
            block.contains("UID:series-1\r\n"),
            "the bare series UID: {block}"
        );
        assert!(block.contains("SUMMARY:Moved again"), "{block}");
        assert!(block.contains("DTSTART:20260619T120000Z"), "{block}");
        assert!(
            block.contains("UID:alarm-a"),
            "the alarm keeps its identity: {block}"
        );
        assert!(
            !block.contains("RRULE"),
            "one occurrence has no rule: {block}"
        );
        assert!(
            !sent.contains("::rid::"),
            "no row id reaches the server: {sent}"
        );
        assert_eq!(sent.matches("BEGIN:VEVENT").count(), 3, "{sent}");

        assert_eq!(
            updated.id,
            moved_override(&cal_url).id,
            "keeps its override id"
        );
        assert_eq!(updated.etag.as_deref(), Some("\"new-etag\""));
    }

    #[tokio::test]
    async fn a_slot_without_an_exception_gets_one() {
        // Decision 79b: the first change to one occurrence WRITES the
        // exception the series does not have yet. Until now this refused, and
        // the surfaces carved the occurrence out into an event of its own.
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:Weekly sync\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, body, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();

        let saved = update_event(
            &client(),
            moved_override(&cal_url),
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();

        // The master's own DTSTART is a bare UTC value, so the exception says
        // the slot the same way (RFC 5545 §3.8.4.4).
        assert!(
            sent.contains("RECURRENCE-ID:20260615T070000Z"),
            "the minted exception names the slot: {sent}"
        );
        assert_eq!(sent.matches("BEGIN:VEVENT").count(), 2, "{sent}");
        // The master is untouched, rule and all.
        assert!(sent.contains("RRULE:FREQ=WEEKLY;BYDAY=MO"), "{sent}");
        assert!(sent.contains("SUMMARY:Weekly sync"), "{sent}");
        // The new block carries the edit, and no rule of its own.
        assert!(sent.contains("SUMMARY:Moved again"), "{sent}");
        assert_eq!(sent.matches("RRULE:").count(), 1, "{sent}");
        // The row that comes back is the row the next read would give.
        assert_eq!(
            saved.id,
            "/calendars/alice/work/series.ics|series-1::rid::2026-06-15T07:00:00Z"
        );
        assert!(saved.recurrence.is_none(), "an exception has no rule");
    }

    #[tokio::test]
    async fn a_minted_exception_says_the_slot_the_way_its_master_does() {
        // A zoned master: the exception copies the zone NAME from the master's
        // own DTSTART, because that is the one a VTIMEZONE in this resource
        // resolves. 29 June 09:00 Berlin is 07:00 UTC in summer time.
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, SERIES_BODY, "\"res-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let edit = Event {
            id: "/calendars/alice/work/series.ics|series-1::rid::2026-06-29T07:00:00Z".into(),
            title: "Just this Monday".into(),
            start: Utc.with_ymd_and_hms(2026, 6, 29, 12, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 6, 29, 12, 30, 0).unwrap(),
            etag: Some("\"res-etag\"".into()),
            ..sample_existing_event(&cal_url)
        };

        update_event(&client(), edit, &creds(&server.url()), &WriteCtx::default())
            .await
            .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        assert!(
            sent.contains("RECURRENCE-ID;TZID=Europe/Berlin:20260629T090000"),
            "the master's own zone, its own spelling: {sent}"
        );
        // The two exceptions the resource already had are still there.
        assert_eq!(sent.matches("BEGIN:VEVENT").count(), 4, "{sent}");
        assert!(sent.contains("X-CUSTOM-PROP:kept byte for byte"), "{sent}");
    }

    #[tokio::test]
    async fn an_exception_is_refused_where_it_would_name_nothing() {
        let cases: [(&str, &str); 2] = [
            (
                // Not a series at all: an exception would be a second event
                // under one UID.
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\n\
SUMMARY:Not a series\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
                "not-recurring",
            ),
            (
                // The occurrence was deleted; an exception would bring back a
                // day the user removed.
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nEXDATE:20260615T070000Z\r\nSUMMARY:Weekly sync\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n",
                "already-skipped",
            ),
        ];
        for (body, why) in cases {
            let mut server = Server::new_async().await;
            let (_seen, _get, put) = serve_series(&mut server, body, "\"res-etag\"", 0).await;
            let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let err = update_event(
                &client(),
                moved_override(&cal_url),
                &creds(&server.url()),
                &WriteCtx::default(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                said(err),
                ("forbidden", format!("occurrence-not-writable: {why}")),
            );
            // Refused means refused: nothing was written, and the surfaces are
            // told rather than quietly given a carve-out (decision 92).
            put.assert_async().await;
        }
    }

    #[tokio::test]
    async fn skipping_an_occurrence_drops_its_override_and_keeps_the_others() {
        let mut server = Server::new_async().await;
        // The fresh ETag: the body is merged on what was just read.
        let (seen, _get, put) = serve_series(&mut server, SERIES_BODY, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();

        add_event_exdate(
            &client(),
            &cal_url,
            "/calendars/alice/work/series.ics|series-1",
            moved_slot(),
            &creds(&server.url()),
        )
        .await
        .unwrap();
        put.assert_async().await;

        let sent = seen.lock().unwrap()[0].clone();
        assert!(sent.contains("EXDATE:20260615T070000Z"), "{sent}");
        assert!(
            !sent.contains("Moved far") && !sent.contains("Europe/Berlin:20260615"),
            "the slot's own override goes, however far it was moved: {sent}"
        );
        let kept = block_of(SERIES_BODY, "RECURRENCE-ID;TZID=Europe/Berlin:20260622");
        assert!(
            sent.contains(kept),
            "the other override byte for byte: {sent}"
        );
        assert_eq!(
            sent.matches("TZID:Europe/Berlin\r\n").count(),
            1,
            "the rest of the body as it was, the zone once: {sent}"
        );
    }

    /// A master update rebuilds the master and puts the overrides back as
    /// they were. The master here is in UTC and writes no zone of its own,
    /// but a kept override names one: the server's zone goes back with it.
    #[tokio::test]
    async fn a_kept_override_keeps_the_zone_it_names() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VTIMEZONE\r\nTZID:W. Europe Standard Time\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
END:STANDARD\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART:20260608T070000Z\r\nDTEND:20260608T073000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:Weekly sync\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20260622T070000Z\r\n\
DTSTART;TZID=W. Europe Standard Time:20260622T100000\r\n\
DTEND;TZID=W. Europe Standard Time:20260622T103000\r\n\
SUMMARY:Later\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, body, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut master = crate::mapping::parse_calendar_data_as(
            body,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &Default::default(),
        )
        .unwrap()
        .remove(0);
        master.etag = None;
        master.title = "Weekly sync, renamed".into();
        update_event(
            &client(),
            master,
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        put.assert_async().await;

        let sent = seen.lock().unwrap()[0].clone();
        assert!(sent.contains("SUMMARY:Weekly sync\\, renamed"), "{sent}");
        assert!(
            sent.contains(block_of(body, "SUMMARY:Later")),
            "the override byte for byte: {sent}"
        );
        let zone = &body[body.find("BEGIN:VTIMEZONE").unwrap()
            ..body.find("END:VTIMEZONE\r\n").unwrap() + "END:VTIMEZONE\r\n".len()];
        assert!(sent.contains(zone), "the zone byte for byte: {sent}");
        assert_eq!(sent.matches(zone).count(), 1, "the zone once: {sent}");
        assert!(
            sent.find(zone).unwrap() < sent.find("BEGIN:VEVENT").unwrap(),
            "before the components that name it: {sent}"
        );
    }

    /// A series that lost its Berlin zone, as a server holds it: Mondays
    /// 23:30 UTC from 2 November 2026 (00:30 Berlin, Tuesday), one deleted
    /// occurrence, and three overrides. The first names its slot in UTC and
    /// was moved later; the second names its slot in Berlin's form (an iPhone
    /// edited it), 14 June 2027 23:30 UTC; the third stands on a Wednesday,
    /// a slot the rule never names.
    const LOST_ZONE_BODY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
PRODID:-//Apple Inc.//iPhone OS 18//EN\r\n\
BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\n\
BEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\n\
TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nTZNAME:CET\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:19700329T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\n\
TZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nTZNAME:CEST\r\nEND:DAYLIGHT\r\n\
END:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART:20261102T233000Z\r\nDTEND:20261103T000000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nEXDATE:20261116T233000Z\r\nSUMMARY:Late call\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20261109T233000Z\r\n\
DTSTART:20261110T010000Z\r\nDTEND:20261110T013000Z\r\n\
SUMMARY:Moved later\r\nX-CUSTOM-PROP:kept byte for byte\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID;TZID=Europe/Berlin:20270615T013000\r\n\
DTSTART;TZID=Europe/Berlin:20270615T020000\r\nDTEND;TZID=Europe/Berlin:20270615T023000\r\n\
SUMMARY:Summer change\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20261111T233000Z\r\n\
DTSTART:20261111T233000Z\r\nDTEND:20261112T000000Z\r\n\
SUMMARY:On no occurrence\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    /// The master of `body`, as the caller holds it before a save.
    fn series_master(body: &str, cal_url: &Url) -> Event {
        let mut master = crate::mapping::parse_calendar_data_as(
            body,
            cal_url.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &Default::default(),
        )
        .unwrap()
        .remove(0);
        master.etag = None;
        master
    }

    /// `edit` applied to the master of `body`, written; the body the server
    /// was sent.
    async fn sent_after(body: &'static str, edit: impl FnOnce(&mut Event)) -> String {
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, body, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut master = series_master(body, &cal_url);
        edit(&mut master);
        update_event(
            &client(),
            master,
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap();
        put.assert_async().await;
        let sent = seen.lock().unwrap()[0].clone();
        sent
    }

    /// Berlin "as the rule says" (DESIGN, "Die Wochentag-Frage"): the lost
    /// zone comes back and every occurrence moves 1380 wall minutes back,
    /// Monday 23:30 UTC to Monday 00:30 Berlin. The start and the deletion
    /// move with it, as the editor's answer moved them.
    fn berlin_as_the_rule_says(master: &mut Event) {
        master.start = Utc.with_ymd_and_hms(2026, 11, 1, 23, 30, 0).unwrap();
        master.end = master.start + chrono::Duration::minutes(30);
        master.recurrence = Some(EventRecurrence {
            rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
            exceptions: vec![Utc.with_ymd_and_hms(2026, 11, 15, 23, 30, 0).unwrap()],
        });
        master.tzid = Some("Europe/Berlin".into());
        master.end_tzid = master.tzid.clone();
        master.occurrence_shift_minutes = Some(-1380);
    }

    /// The block of `body` holding `marker`, with its RECURRENCE-ID line
    /// `from` written as `to` and every other byte as it was.
    fn rekeyed(body: &str, marker: &str, from: &str, to: &str) -> String {
        let block = block_of(body, marker);
        assert_eq!(block.matches(from).count(), 1, "{block}");
        block.replacen(from, to, 1)
    }

    /// The RECURRENCE-IDs a read of `sent` gives, in document order.
    fn slots_read(sent: &str) -> Vec<String> {
        crate::mapping::parse_calendar_data_as(
            sent,
            "https://example.com/cal/",
            Some("/calendars/alice/work/series.ics"),
            &Default::default(),
        )
        .unwrap()
        .iter()
        .filter_map(|e| override_recurrence_id(&e.id))
        .map(|slot| slot.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .collect()
    }

    /// 95a: a zone change moves each changed occurrence to the slot its
    /// occurrence now has, in the new master's form, whatever form it named
    /// its slot in before. Its own start and end keep their instants, byte
    /// for byte, and no override is doubled or dropped.
    #[tokio::test]
    async fn a_zone_change_moves_each_changed_occurrence_to_its_new_slot() {
        let sent = sent_after(LOST_ZONE_BODY, berlin_as_the_rule_says).await;
        assert!(
            sent.contains("DTSTART;TZID=Europe/Berlin:20261102T003000\r\n"),
            "{sent}"
        );
        assert!(
            sent.contains(&rekeyed(
                LOST_ZONE_BODY,
                "SUMMARY:Moved later",
                "RECURRENCE-ID:20261109T233000Z\r\n",
                "RECURRENCE-ID;TZID=Europe/Berlin:20261109T003000\r\n",
            )),
            "the UTC-form slot, on Berlin's clock: {sent}"
        );
        assert!(
            sent.contains(&rekeyed(
                LOST_ZONE_BODY,
                "SUMMARY:Summer change",
                "RECURRENCE-ID;TZID=Europe/Berlin:20270615T013000\r\n",
                "RECURRENCE-ID;TZID=Europe/Berlin:20270614T003000\r\n",
            )),
            "the zoned slot, a day back on its own Monday: {sent}"
        );
        assert_eq!(sent.matches("BEGIN:VEVENT").count(), 4, "{sent}");
        assert_eq!(
            slots_read(&sent),
            [
                "2026-11-08T23:30:00Z",
                "2027-06-13T22:30:00Z",
                "2026-11-11T23:30:00Z"
            ],
            "{sent}"
        );
        assert_eq!(
            sent.matches("TZID:Europe/Berlin\r\n").count(),
            1,
            "the zone once: {sent}"
        );
    }

    /// An override on a slot the rule never names has no occurrence to move
    /// with: its line stays as it was.
    #[tokio::test]
    async fn an_override_on_no_occurrence_keeps_its_line() {
        let sent = sent_after(LOST_ZONE_BODY, berlin_as_the_rule_says).await;
        assert!(
            sent.contains(block_of(LOST_ZONE_BODY, "SUMMARY:On no occurrence")),
            "{sent}"
        );
    }

    /// Berlin "as they fall now": the start keeps its instant and every
    /// occurrence moves 60 wall minutes on, onto Tuesday 00:30 Berlin. In
    /// winter that is the instant it had, so that slot keeps its line; in
    /// summer it is an hour earlier, and that slot moves.
    #[tokio::test]
    async fn a_zone_change_as_they_fall_now_moves_only_the_slots_that_move() {
        let sent = sent_after(LOST_ZONE_BODY, |master| {
            master.recurrence = Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=TU".into(),
                exceptions: vec![Utc.with_ymd_and_hms(2026, 11, 16, 23, 30, 0).unwrap()],
            });
            master.tzid = Some("Europe/Berlin".into());
            master.end_tzid = master.tzid.clone();
            master.occurrence_shift_minutes = Some(60);
        })
        .await;
        assert!(
            sent.contains(block_of(LOST_ZONE_BODY, "SUMMARY:Moved later")),
            "{sent}"
        );
        assert!(
            sent.contains(&rekeyed(
                LOST_ZONE_BODY,
                "SUMMARY:Summer change",
                "RECURRENCE-ID;TZID=Europe/Berlin:20270615T013000\r\n",
                "RECURRENCE-ID;TZID=Europe/Berlin:20270615T003000\r\n",
            )),
            "{sent}"
        );
        assert_eq!(
            slots_read(&sent),
            [
                "2026-11-09T23:30:00Z",
                "2027-06-14T22:30:00Z",
                "2026-11-11T23:30:00Z"
            ],
            "{sent}"
        );
    }

    /// Without the editor's word that the occurrences moved, a save writes
    /// the overrides back as they were, as before 95a.
    #[tokio::test]
    async fn without_a_shift_every_override_keeps_its_slot() {
        let sent = sent_after(LOST_ZONE_BODY, |master| {
            berlin_as_the_rule_says(master);
            master.occurrence_shift_minutes = None;
        })
        .await;
        for marker in [
            "SUMMARY:Moved later",
            "SUMMARY:Summer change",
            "SUMMARY:On no occurrence",
        ] {
            assert!(sent.contains(block_of(LOST_ZONE_BODY, marker)), "{sent}");
        }
    }

    /// A zone change from Berlin to New York "as the rule says": 09:00 stays
    /// 09:00, so every slot moves six hours on. The changed occurrence names
    /// its new slot in New York's form, while its own start still names
    /// Berlin, whose definition stays in the resource beside New York's.
    #[tokio::test]
    async fn a_moved_override_keeps_the_zone_its_own_start_names() {
        let sent = sent_after(SERIES_BODY, |master| {
            master.start = Utc.with_ymd_and_hms(2026, 6, 8, 13, 0, 0).unwrap();
            master.end = master.start + chrono::Duration::minutes(30);
            master.recurrence = Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
                exceptions: Vec::new(),
            });
            master.tzid = Some("America/New_York".into());
            master.end_tzid = master.tzid.clone();
            master.occurrence_shift_minutes = Some(0);
        })
        .await;
        assert!(
            sent.contains(&rekeyed(
                SERIES_BODY,
                "SUMMARY:Moved far",
                "RECURRENCE-ID;TZID=Europe/Berlin:20260615T090000\r\n",
                "RECURRENCE-ID;TZID=America/New_York:20260615T090000\r\n",
            )),
            "{sent}"
        );
        assert!(
            sent.contains("DTSTART;TZID=Europe/Berlin:20260618T140000\r\n"),
            "{sent}"
        );
        assert_eq!(sent.matches("TZID:Europe/Berlin\r\n").count(), 1, "{sent}");
        assert_eq!(
            sent.matches("TZID:America/New_York\r\n").count(),
            1,
            "{sent}"
        );
        assert_eq!(
            slots_read(&sent),
            ["2026-06-15T13:00:00Z", "2026-06-22T13:00:00Z"],
            "{sent}"
        );
    }

    /// The autumn overlap: a slot moved into the hour Berlin repeats has a
    /// wall time that names two instants. The write goes ahead and names that
    /// slot in UTC, which reads back as exactly that occurrence.
    #[tokio::test]
    async fn a_slot_moved_into_the_repeated_hour_is_named_in_utc() {
        const BODY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART:20270103T013000Z\r\nDTEND:20270103T020000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=SU\r\nSUMMARY:Night shift\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20271031T013000Z\r\n\
DTSTART:20271031T050000Z\r\nDTEND:20271031T053000Z\r\n\
SUMMARY:Later that night\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        // Berlin as they fall now: Sundays 02:30 Berlin, 60 wall minutes on.
        // 31 October 2027 is the last Sunday of October: 02:30 happens twice
        // there, and the slot stands at the first, 00:30 UTC.
        let sent = sent_after(BODY, |master| {
            master.recurrence = Some(EventRecurrence {
                ..master.recurrence.clone().unwrap()
            });
            master.tzid = Some("Europe/Berlin".into());
            master.end_tzid = master.tzid.clone();
            master.occurrence_shift_minutes = Some(60);
        })
        .await;
        assert!(
            sent.contains("DTSTART;TZID=Europe/Berlin:20270103T023000\r\n"),
            "{sent}"
        );
        assert!(
            sent.contains(&rekeyed(
                BODY,
                "SUMMARY:Later that night",
                "RECURRENCE-ID:20271031T013000Z\r\n",
                "RECURRENCE-ID:20271031T003000Z\r\n",
            )),
            "{sent}"
        );
        assert_eq!(slots_read(&sent), ["2027-10-31T00:30:00Z"], "{sent}");
    }

    /// A moved override that would land on the slot another one already
    /// holds: one occurrence would be doubled and another lost, so nothing is
    /// sent, said as a refusal of Aperio's own.
    #[tokio::test]
    async fn an_override_moved_onto_another_refuses_with_nothing_sent() {
        const BODY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART:20261102T233000Z\r\nDTEND:20261103T000000Z\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:Late call\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20261109T233000Z\r\n\
DTSTART:20261110T010000Z\r\nDTEND:20261110T013000Z\r\nSUMMARY:Moved later\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20261108T233000Z\r\n\
DTSTART:20261108T233000Z\r\nDTEND:20261109T000000Z\r\nSUMMARY:Sunday stray\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let (_seen, _get, put) = serve_series(&mut server, BODY, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut master = series_master(BODY, &cal_url);
        master.start = Utc.with_ymd_and_hms(2026, 11, 1, 23, 30, 0).unwrap();
        master.end = master.start + chrono::Duration::minutes(30);
        master.recurrence = Some(EventRecurrence {
            rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
            exceptions: Vec::new(),
        });
        master.tzid = Some("Europe/Berlin".into());
        master.end_tzid = master.tzid.clone();
        master.occurrence_shift_minutes = Some(-1380);
        let err = update_event(
            &client(),
            master,
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap_err();
        put.assert_async().await;
        assert_eq!(
            said(err),
            ("forbidden", "unsafe-to-write: override-slot".into())
        );
    }

    /// A slot that cannot be named in the new master's form at all, here a
    /// series made all-day in the same save, whose moved slot is no day's
    /// start: nothing is sent.
    #[tokio::test]
    async fn an_unnameable_moved_slot_refuses_with_nothing_sent() {
        let mut server = Server::new_async().await;
        let (_seen, _get, put) =
            serve_series(&mut server, LOST_ZONE_BODY, "\"server-etag\"", 0).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let mut master = series_master(LOST_ZONE_BODY, &cal_url);
        berlin_as_the_rule_says(&mut master);
        master.all_day = true;
        let err = update_event(
            &client(),
            master,
            &creds(&server.url()),
            &WriteCtx::default(),
        )
        .await
        .unwrap_err();
        put.assert_async().await;
        assert_eq!(
            said(err),
            ("forbidden", "unsafe-to-write: override-slot".into())
        );
    }

    /// An invitation to one occurrence of somebody else's series: overrides,
    /// and no master.
    const ORPHAN_BODY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20260615T070000Z\r\n\
DTSTART:20260615T070000Z\r\nDTEND:20260615T073000Z\r\nSUMMARY:Invited once\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20260622T070000Z\r\n\
DTSTART:20260622T070000Z\r\nDTEND:20260622T073000Z\r\nSUMMARY:Invited twice\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[tokio::test]
    async fn skipping_one_of_several_orphan_occurrences_keeps_the_rest() {
        let mut server = Server::new_async().await;
        let (seen, _get, put) = serve_series(&mut server, ORPHAN_BODY, "\"server-etag\"", 1).await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();

        add_event_exdate(
            &client(),
            &cal_url,
            "/calendars/alice/work/series.ics|series-1",
            moved_slot(),
            &creds(&server.url()),
        )
        .await
        .unwrap();
        put.assert_async().await;

        let gone = block_of(ORPHAN_BODY, "SUMMARY:Invited once");
        assert_eq!(
            seen.lock().unwrap()[0],
            ORPHAN_BODY.replace(gone, ""),
            "the one block goes, the rest byte for byte"
        );
    }

    #[tokio::test]
    async fn skipping_the_last_orphan_occurrence_deletes_the_resource() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20260615T070000Z\r\n\
DTSTART:20260615T070000Z\r\nDTEND:20260615T073000Z\r\nSUMMARY:Invited once\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let (_seen, _get, put) = serve_series(&mut server, body, "\"server-etag\"", 0).await;
        let delete = server
            .mock("DELETE", "/calendars/alice/work/series.ics")
            .match_header("if-match", "\"server-etag\"")
            .with_status(204)
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();

        add_event_exdate(
            &client(),
            &cal_url,
            "/calendars/alice/work/series.ics|series-1",
            moved_slot(),
            &creds(&server.url()),
        )
        .await
        .unwrap();
        delete.assert_async().await;
        put.assert_async().await;
    }

    #[test]
    fn recurrence_id_lines_keep_their_folding() {
        let block = "BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=America/Argentina/\r\n \
Buenos_Aires:20260615T090000\r\nSUMMARY:x\r\nEND:VEVENT\r\n";
        assert_eq!(
            recurrence_id_lines(block).as_deref(),
            Some("RECURRENCE-ID;TZID=America/Argentina/\r\n Buenos_Aires:20260615T090000\r\n")
        );
        // A folded value that happens to read like the property is no property.
        let block = "BEGIN:VEVENT\r\nDESCRIPTION:see\r\n RECURRENCE-ID:x\r\nEND:VEVENT\r\n";
        assert_eq!(recurrence_id_lines(block), None);
    }

    #[tokio::test]
    async fn get_events_surfaces_http_errors() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("REPORT", "/calendars/alice/work/")
            .with_status(403)
            .with_body("Forbidden")
            .create_async()
            .await;
        let cal_url = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let range = DateRange::new(
            Utc.with_ymd_and_hms(2026, 5, 20, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 5, 21, 0, 0, 0).unwrap(),
        );
        let err = report_events(&client(), &cal_url, range, &creds(&server.url()))
            .await
            .and_then(|entries| {
                events_from_entries(entries, cal_url.as_str(), &OwnIdentity::default(), None)
            })
            .unwrap_err();
        match err {
            CaldavError::Http { status, .. } => assert_eq!(status, 403),
            other => panic!("expected 403, got {other:?}"),
        }
    }

    /// A busy server ends the walk (decision 270): asking the next calendar
    /// would meet the same throttle. With nothing removed and no replayed 404
    /// before it, the walk says busy; with one, unsure, never done (P9).
    #[test]
    fn a_busy_answer_ends_the_walk() {
        let busy = || {
            Err(CaldavError::Busy {
                detail: cal_core::BusyDetail::TooManyRequests,
                retry_after: Some(std::time::Duration::from_secs(60)),
            })
        };
        let mut walk = DeleteWalk::default();
        assert!(!walk.step(Ok(DeleteOutcome::NotFound)));
        assert!(walk.step(busy()), "the walk stops");
        let ended = walk.finish("gone".into()).expect_err("busy");
        assert_eq!(
            ended.busy(),
            Some((
                cal_core::BusyDetail::TooManyRequests,
                Some(std::time::Duration::from_secs(60))
            )),
            "the walk keeps the wait of the answer that ended it"
        );

        let mut walk = DeleteWalk::default();
        assert!(!walk.step(Ok(DeleteOutcome::GoneOnReplay)));
        assert!(walk.step(busy()));
        let unsure = walk.finish("gone".into()).expect_err("unsure");
        assert!(matches!(unsure, CaldavError::Network(_)));
        assert_eq!(crate::to_core_error(unsure).provider_wait(), None);

        let mut walk = DeleteWalk::default();
        assert!(walk.step(Ok(DeleteOutcome::Deleted)));
        assert!(walk.finish("gone".into()).is_ok());
    }

    /// A walk keeps an earlier failure that may have landed: it wins over a
    /// later refusal and over a busy server that ends the walk (277).
    #[test]
    fn walk_failures_keep_what_may_have_landed() {
        let refused = || CaldavError::Http {
            status: 403,
            message: "read-only".into(),
        };
        let busy = || CaldavError::Busy {
            detail: cal_core::BusyDetail::TooManyRequests,
            retry_after: Some(std::time::Duration::from_secs(60)),
        };
        let ended_busy = |met: CaldavError| {
            let mut walk = DeleteWalk::default();
            assert!(!walk.step(Err(met)));
            assert!(!walk.step(Err(refused())));
            assert!(walk.step(Err(busy())));
            walk.finish("gone".into()).expect_err("not deleted")
        };
        let lost = ended_busy(CaldavError::Network("timed out".into()));
        assert!(matches!(lost, CaldavError::Network(_)), "{lost:?}");
        assert!(ended_busy(refused()).busy().is_some());

        let mut failures = WalkFailures::default();
        failures.keep(CaldavError::Network("timed out".into()));
        failures.keep(refused());
        assert!(matches!(failures.finish(), Some(CaldavError::Network(_))));
        assert!(WalkFailures::default().finish().is_none());

        // A list that was never reached is still to be asked: that says
        // more than another's refusal, and less than a lost answer or a busy
        // server.
        let unreached = || CaldavError::Unreached("refused".into());
        let mut failures = WalkFailures::default();
        failures.keep(unreached());
        failures.keep(refused());
        assert!(matches!(failures.finish(), Some(CaldavError::Unreached(_))));
        let mut failures = WalkFailures::default();
        failures.keep(unreached());
        failures.keep(CaldavError::Network("timed out".into()));
        assert!(matches!(failures.finish(), Some(CaldavError::Network(_))));
        assert!(ended_busy(unreached()).busy().is_some());
    }

    /// The second write of a switch that finds the server gone: the first one
    /// landed and could not be taken back, so the save stands in part.
    #[tokio::test]
    async fn a_second_step_without_a_connection_stands_in_part() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let resource = Url::parse(&format!(
            "http://{}/cal/m.ics",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 8192];
            let _ = sock.read(&mut buf).await;
            drop(listener);
            let _ = sock
                .write_all(b"HTTP/1.1 204 No Content\r\netag: \"2\"\r\nconnection: close\r\n\r\n")
                .await;
            let _ = sock.shutdown().await;
        });
        let err = write_in_two_steps(
            &Client::new(),
            &resource,
            ANSWERED_SERIES,
            ANSWERED_SERIES.to_string(),
            None,
            None,
            sample_existing_event(&resource),
            &creds("http://127.0.0.1"),
        )
        .await
        .unwrap_err();
        let core = crate::to_write_error(err);
        assert_eq!(core.landed(), cal_core::Landed::Partly, "{core}");
    }

    /// A switch whose second write is turned away: with the guests back the
    /// refusal holds for the whole save; where the server turns them away too,
    /// the meeting stands without them, whatever the answer said.
    #[tokio::test]
    async fn a_refused_second_step_counts_what_the_first_left() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        for status in [403, 429, 507] {
            for restored in [204, status] {
                let mut server = Server::new_async().await;
                let resource = Url::parse(&format!("{}/cal/m.ics", server.url())).unwrap();
                let cleared = without_attendee_rows(ANSWERED_SERIES);
                assert_ne!(cleared, ANSWERED_SERIES, "the series has guests");
                let _get = server
                    .mock("GET", "/cal/m.ics")
                    .with_status(200)
                    .with_header("etag", "\"2\"")
                    .with_body(cleared)
                    .create_async()
                    .await;
                // The guests out, the switch, the guests back in.
                let puts = Arc::new(AtomicUsize::new(0));
                let _put = server
                    .mock("PUT", "/cal/m.ics")
                    .with_status_code_from_request(move |_| {
                        [204, status, restored][puts.fetch_add(1, Ordering::SeqCst)]
                    })
                    .create_async()
                    .await;
                let err = write_in_two_steps(
                    &Client::new(),
                    &resource,
                    ANSWERED_SERIES,
                    ANSWERED_SERIES.to_string(),
                    None,
                    None,
                    sample_existing_event(&resource),
                    &creds(&server.url()),
                )
                .await
                .unwrap_err();
                let landed = if restored == 204 {
                    cal_core::Landed::Never
                } else {
                    cal_core::Landed::Partly
                };
                let core = crate::to_write_error(err);
                assert_eq!(core.landed(), landed, "{status} {restored}: {core}");
            }
        }
    }

    /// A switch whose first write says nothing certain: with the guests
    /// certainly gone and turned away, the meeting stands without them; with
    /// the guests there, or the meeting unreadable, the write's own answer is
    /// all there is to say.
    #[tokio::test]
    async fn a_failed_first_step_counts_what_it_left() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let cleared = without_attendee_rows(ANSWERED_SERIES);
        for (first, read, held, landed) in [
            (500, 200, cleared.as_str(), cal_core::Landed::Partly),
            (500, 200, ANSWERED_SERIES, cal_core::Landed::Maybe),
            (500, 500, "", cal_core::Landed::Maybe),
            (412, 500, "", cal_core::Landed::Never),
        ] {
            let mut server = Server::new_async().await;
            let resource = Url::parse(&format!("{}/cal/m.ics", server.url())).unwrap();
            let _get = server
                .mock("GET", "/cal/m.ics")
                .with_status(read)
                .with_header("etag", "\"2\"")
                .with_body(held)
                .create_async()
                .await;
            // The guests out, the guests back in.
            let puts = Arc::new(AtomicUsize::new(0));
            let _put = server
                .mock("PUT", "/cal/m.ics")
                .with_status_code_from_request(move |_| {
                    [first, 403][puts.fetch_add(1, Ordering::SeqCst)]
                })
                .create_async()
                .await;
            let err = write_in_two_steps(
                &Client::new(),
                &resource,
                ANSWERED_SERIES,
                ANSWERED_SERIES.to_string(),
                None,
                None,
                sample_existing_event(&resource),
                &creds(&server.url()),
            )
            .await
            .unwrap_err();
            let core = crate::to_write_error(err);
            assert_eq!(core.landed(), landed, "{first} {read}: {core}");
        }
    }

    /// The meeting an edit or an answer starts from is read first. The server
    /// refusing the read turned no change down: a 403 is a sign-in failure, any
    /// other status an answer Aperio did not expect, and nothing is sent.
    #[tokio::test]
    async fn a_refused_read_before_an_update_is_no_refusal_of_the_change() {
        for (status, class) in [
            (403, cal_core::ErrorClass::Auth),
            (400, cal_core::ErrorClass::Protocol),
        ] {
            let mut server = Server::new_async().await;
            let resource = Url::parse(&format!("{}/cal/m.ics", server.url())).unwrap();
            let _get = server
                .mock("GET", mockito::Matcher::Any)
                .with_status(status)
                .create_async()
                .await;
            let put = server
                .mock("PUT", mockito::Matcher::Any)
                .expect(0)
                .create_async()
                .await;
            let client = Client::new();
            let creds = creds(&server.url());
            let event = sample_existing_event(&resource);
            let id = event.id.clone();
            let updated = update_event(&client, event, &creds, &WriteCtx::default()).await;
            let accepted = AttendeeStatus::Accepted;
            let answered =
                respond_to_event(&client, &resource, &id, "me@x.org", accepted, true, &creds);
            for err in [updated.unwrap_err(), answered.await.unwrap_err()] {
                let core = crate::to_write_error(err);
                assert_eq!(core.class(), class, "{core}");
                assert_eq!(core.refusal(), None, "{core}");
            }
            put.assert_async().await;
        }
    }

    /// A delete that may have landed on an earlier calendar — its answer
    /// lost, or a server error — stays unsure, whether a busy answer or a
    /// refusal came after: neither may say nothing changed (277). A refusal
    /// before a busy answer changed nothing, so the walk says busy.
    #[test]
    fn an_earlier_unsure_delete_outlasts_what_comes_after() {
        let busy = || {
            Err(CaldavError::Busy {
                detail: cal_core::BusyDetail::TooManyRequests,
                retry_after: Some(std::time::Duration::from_secs(60)),
            })
        };
        let refused = || {
            Err(CaldavError::Http {
                status: 403,
                message: "read-only".into(),
            })
        };
        let mut walk = DeleteWalk::default();
        assert!(!walk.step(Err(CaldavError::Network("timed out".into()))));
        assert!(walk.step(busy()));
        assert!(matches!(
            walk.finish("gone".into()),
            Err(CaldavError::Network(_))
        ));

        let mut walk = DeleteWalk::default();
        assert!(!walk.step(Err(CaldavError::Http {
            status: 503,
            message: "unavailable".into(),
        })));
        assert!(!walk.step(refused()));
        assert!(matches!(
            walk.finish("gone".into()),
            Err(CaldavError::Http { status: 503, .. })
        ));

        let mut walk = DeleteWalk::default();
        assert!(!walk.step(refused()));
        assert!(walk.step(busy()));
        assert!(matches!(
            walk.finish("gone".into()),
            Err(CaldavError::Busy {
                retry_after: Some(_),
                ..
            })
        ));

        // A calendar that was never reached: the walk says so, unless a
        // replayed delete may have removed the event before it.
        let unreached = || Err(CaldavError::Unreached("refused".into()));
        let mut walk = DeleteWalk::default();
        assert!(!walk.step(unreached()));
        assert!(!walk.step(refused()));
        assert!(matches!(
            walk.finish("gone".into()),
            Err(CaldavError::Unreached(_))
        ));
        let mut walk = DeleteWalk::default();
        assert!(!walk.step(Ok(DeleteOutcome::GoneOnReplay)));
        assert!(!walk.step(unreached()));
        assert!(matches!(
            walk.finish("gone".into()),
            Err(CaldavError::Network(_))
        ));
    }

    /// A meeting invited by file moves into another calendar of the account
    /// with MOVE: the resource keeps its name and its UID, nothing already
    /// there is replaced, and the event comes back as it stands at its new
    /// place (measured on iCloud, 2026-11-29). An occurrence is refused: a
    /// move takes the whole series.
    /// A series invited by file, with one changed occurrence: both name the
    /// guest Bob, and Carol only the series head.
    const ANSWERED_SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nDTSTART:20260601T070000Z\r\nDTEND:20260601T080000Z\r\n\
RRULE:FREQ=WEEKLY;COUNT=4\r\nSUMMARY:Planning\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:bob@example.net\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:carol@example.net\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-1\r\nRECURRENCE-ID:20260608T070000Z\r\n\
DTSTART:20260608T090000Z\r\nDTEND:20260608T100000Z\r\nSUMMARY:Planning (later)\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:bob@example.net\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";

    const ANSWERED_ID: &str = "/calendars/alice/work/series.ics|series-1";

    /// A guest's answer to the whole meeting lands on their row in the series
    /// head and in the changed occurrence, under the ETag it was read with;
    /// the other guest's row stays as it was.
    #[tokio::test]
    async fn a_guest_answer_to_the_meeting_lands_in_every_block_naming_them() {
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ANSWERED_SERIES, "\"server-etag\"", 1).await;
        let calendar = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let kept = record_guest_answer(
            &client(),
            &calendar,
            ANSWERED_ID,
            "Bob@Example.net",
            AttendeeStatus::Accepted,
            None,
            &creds(&server.url()),
            &OwnIdentity::default(),
        )
        .await
        .unwrap();
        assert!(kept);
        put.assert_async().await;
        // The rows are folded at 75 octets; join the continuation lines.
        let body = seen.lock().unwrap()[0].replace("\r\n ", "");
        assert_eq!(
            body.matches(
                "PARTSTAT=ACCEPTED;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:bob@example.net"
            )
            .count(),
            2,
            "{body}"
        );
        assert!(
            body.contains(
                "PARTSTAT=NEEDS-ACTION;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:carol@example.net"
            ),
            "{body}"
        );
    }

    /// An answer to one occurrence lands only in that occurrence's changed
    /// copy; the series head keeps the guest's earlier answer.
    #[tokio::test]
    async fn a_guest_answer_to_one_occurrence_lands_in_its_copy_only() {
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ANSWERED_SERIES, "\"server-etag\"", 1).await;
        let calendar = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let slot = Utc.with_ymd_and_hms(2026, 6, 8, 7, 0, 0).unwrap();
        let kept = record_guest_answer(
            &client(),
            &calendar,
            ANSWERED_ID,
            "bob@example.net",
            AttendeeStatus::Declined,
            Some(slot),
            &creds(&server.url()),
            &OwnIdentity::default(),
        )
        .await
        .unwrap();
        assert!(kept);
        put.assert_async().await;
        // The rows are folded at 75 octets; join the continuation lines.
        let body = seen.lock().unwrap()[0].replace("\r\n ", "");
        let head = &body[..body.find("RECURRENCE-ID").unwrap()];
        let copy = &body[body.find("RECURRENCE-ID").unwrap()..];
        assert!(
            head.contains("PARTSTAT=NEEDS-ACTION;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:bob@"),
            "{body}"
        );
        assert!(
            copy.contains("PARTSTAT=DECLINED;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:bob@"),
            "{body}"
        );
    }

    /// Our own answer to one occurrence lands in its copy alone; the series
    /// head keeps its answer, and an occurrence without a copy of its own is
    /// not answered at all (Toni, 2026-11-30: never the series instead).
    #[tokio::test]
    async fn our_answer_to_one_occurrence_lands_in_its_copy_only() {
        let mut server = Server::new_async().await;
        let (seen, _get, put) =
            serve_series(&mut server, ANSWERED_SERIES, "\"server-etag\"", 1).await;
        let base = Url::parse(&server.url()).unwrap();
        let slot = Utc.with_ymd_and_hms(2026, 6, 8, 7, 0, 0).unwrap();
        let answered = respond_to_occurrence(
            &client(),
            &base,
            ANSWERED_ID,
            slot,
            "bob@example.net",
            AttendeeStatus::Declined,
            true,
            &creds(&server.url()),
            &OwnIdentity::default(),
        )
        .await
        .unwrap();
        assert!(answered);
        put.assert_async().await;
        let body = seen.lock().unwrap()[0].replace("\r\n ", "");
        let head = &body[..body.find("RECURRENCE-ID").unwrap()];
        let copy = &body[body.find("RECURRENCE-ID").unwrap()..];
        assert!(
            head.contains("PARTSTAT=NEEDS-ACTION;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:bob@"),
            "{body}"
        );
        assert!(
            copy.contains("PARTSTAT=DECLINED;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:bob@"),
            "{body}"
        );

        // An occurrence without a copy: nothing written.
        let mut server = Server::new_async().await;
        let (_, _get, put) = serve_series(&mut server, ANSWERED_SERIES, "\"server-etag\"", 0).await;
        let base = Url::parse(&server.url()).unwrap();
        let bare = Utc.with_ymd_and_hms(2026, 6, 15, 7, 0, 0).unwrap();
        let answered = respond_to_occurrence(
            &client(),
            &base,
            ANSWERED_ID,
            bare,
            "bob@example.net",
            AttendeeStatus::Declined,
            true,
            &creds(&server.url()),
            &OwnIdentity::default(),
        )
        .await
        .unwrap();
        assert!(!answered);
        put.assert_async().await;
    }

    /// Where no row can keep the answer, nothing is written and the host is
    /// told so: an occurrence without a changed copy, a guest the meeting
    /// does not name, a guest only the series head names answering for the
    /// changed occurrence.
    #[tokio::test]
    async fn a_guest_answer_without_a_row_to_keep_it_writes_nothing() {
        let cases = [
            (
                "bob@example.net",
                Some(Utc.with_ymd_and_hms(2026, 6, 15, 7, 0, 0).unwrap()),
            ),
            ("dave@example.net", None),
            (
                "carol@example.net",
                Some(Utc.with_ymd_and_hms(2026, 6, 8, 7, 0, 0).unwrap()),
            ),
        ];
        for (address, occurrence) in cases {
            let mut server = Server::new_async().await;
            let (_seen, _get, put) =
                serve_series(&mut server, ANSWERED_SERIES, "\"server-etag\"", 0).await;
            let calendar = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
            let kept = record_guest_answer(
                &client(),
                &calendar,
                ANSWERED_ID,
                address,
                AttendeeStatus::Tentative,
                occurrence,
                &creds(&server.url()),
                &OwnIdentity::default(),
            )
            .await
            .unwrap();
            assert!(!kept, "{address} {occurrence:?}");
            put.assert_async().await;
        }
    }

    #[tokio::test]
    async fn a_move_keeps_the_resource_and_its_uid() {
        const BY_FILE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:series-1\r\n\
DTSTART:20261221T090000Z\r\nDTEND:20261221T100000Z\r\nSUMMARY:Planning\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:bob@example.net\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut server = Server::new_async().await;
        let from = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let to_id = format!("{}/calendars/alice/home/", server.url());
        let to = Url::parse(&to_id).unwrap();
        let destination = format!("{}/calendars/alice/home/series.ics", server.url());
        let moved = server
            .mock("MOVE", "/calendars/alice/work/series.ics")
            .match_header("destination", destination.as_str())
            .match_header("overwrite", "F")
            .expect(1)
            .with_status(201)
            .create_async()
            .await;
        let read = server
            .mock("GET", "/calendars/alice/home/series.ics")
            .with_status(200)
            .with_header("etag", "\"moved\"")
            .with_body(BY_FILE)
            .create_async()
            .await;
        let own = ical_mapping::fixtures::icloud_identity();
        let id = crate::mapping::parse_calendar_data_as(
            BY_FILE,
            from.as_str(),
            Some("/calendars/alice/work/series.ics"),
            &own,
        )
        .unwrap()
        .remove(0)
        .id;
        let destination = move_resource(&client(), &from, &id, &to, &creds(&server.url()))
            .await
            .unwrap();
        let event = read_moved(&client(), &destination, &to_id, &creds(&server.url()), &own)
            .await
            .unwrap();
        moved.assert_async().await;
        read.assert_async().await;
        assert_eq!(event.calendar_id, to_id);
        assert_eq!(event.ical_uid.as_deref(), Some("series-1"));
        assert_eq!(event.etag.as_deref(), Some("\"moved\""));
        assert!(event.invites_by_file, "{event:?}");
        assert!(
            event.id.contains("/calendars/alice/home/series.ics"),
            "{}",
            event.id
        );
        // The id known before the read is the one the read gives.
        assert_eq!(event.id, moved_event_id(&id, &destination));

        let occurrence = format!("{id}::rid::2026-12-21T09:00:00Z");
        assert!(
            move_resource(&client(), &from, &occurrence, &to, &creds(&server.url()))
                .await
                .is_err()
        );
    }

    /// Where a moved event lies is known from the MOVE alone, under the id a
    /// read of the new resource gives it: the host carries its grouping and
    /// private reminders there even when the read back fails (review round
    /// 4, finding 1).
    #[test]
    fn a_moved_event_has_its_new_id_before_any_read() {
        let to = Url::parse("https://dav.example.org/calendars/alice/home/series.ics").unwrap();
        for id in ["/calendars/alice/work/series.ics|series-1", "series-1"] {
            assert_eq!(
                moved_event_id(id, &to),
                "/calendars/alice/home/series.ics|series-1",
                "{id}"
            );
        }
    }

    /// A resource another client named `urn:uuid:…` keeps that name at its
    /// new place: joined as a relative path, the colon is never a scheme
    /// (review round 3, finding 9).
    #[tokio::test]
    async fn a_move_keeps_a_resource_name_with_a_colon() {
        let mut server = Server::new_async().await;
        let from = Url::parse(&format!("{}/calendars/alice/work/", server.url())).unwrap();
        let to = Url::parse(&format!("{}/calendars/alice/home/", server.url())).unwrap();
        let destination = format!("{}/calendars/alice/home/urn:uuid:1.ics", server.url());
        let moved = server
            .mock("MOVE", "/calendars/alice/work/urn:uuid:1.ics")
            .match_header("destination", destination.as_str())
            .expect(1)
            .with_status(201)
            .create_async()
            .await;
        let got = move_resource(
            &client(),
            &from,
            "/calendars/alice/work/urn:uuid:1.ics|uid-1",
            &to,
            &creds(&server.url()),
        )
        .await
        .unwrap();
        moved.assert_async().await;
        assert_eq!(got.as_str(), destination);
    }

    /// A series is read whole from its one resource: the head and its
    /// changed occurrence, under the calendar asked for, with the resource's
    /// version (review round 3, findings 6 and 7).
    #[tokio::test]
    async fn a_series_is_read_whole_from_its_resource() {
        const SERIES: &str = "BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:series-1
DTSTART:20261221T090000Z
DTEND:20261221T100000Z
RRULE:FREQ=WEEKLY
SUMMARY:Planning
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:bob@example.net
END:VEVENT
BEGIN:VEVENT
UID:series-1
RECURRENCE-ID:20261228T090000Z
DTSTART:20261228T140000Z
DTEND:20261228T150000Z
SUMMARY:Planning, later
ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:bob@example.net
END:VEVENT
END:VCALENDAR
";
        let mut server = Server::new_async().await;
        let read = server
            .mock("GET", "/calendars/alice/work/series.ics")
            .with_status(200)
            .with_header("etag", "\"now\"")
            .with_body(SERIES)
            .expect(2)
            .create_async()
            .await;
        let calendar = format!("{}/calendars/alice/work/", server.url());
        let url = Url::parse(&calendar).unwrap();
        let own = ical_mapping::fixtures::icloud_identity();
        // The ids come back in the form they are asked in, whichever a server's
        // REPORT gave: a caller finds its event again by it.
        let href = "/calendars/alice/work/series.ics";
        for asked in [href.to_string(), format!("{}{href}", server.url())] {
            let asked = format!("{asked}|series-1");
            let events = series_events(
                &client(),
                &url,
                &asked,
                &calendar,
                &creds(&server.url()),
                &own,
            )
            .await
            .unwrap();
            assert_eq!(events.len(), 2, "{events:?}");
            assert!(events.iter().all(|e| e.calendar_id == calendar));
            assert!(events.iter().all(|e| e.etag.as_deref() == Some("\"now\"")));
            assert!(events
                .iter()
                .any(|e| e.recurrence.is_some() && e.id == asked));
            assert!(
                events
                    .iter()
                    .any(|e| e.id == format!("{asked}::rid::2026-12-28T09:00:00Z")
                        && e.title == "Planning, later"),
                "{events:?}"
            );
        }
        read.assert_async().await;
    }
}
