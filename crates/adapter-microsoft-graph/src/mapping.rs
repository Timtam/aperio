//! Microsoft Graph JSON ⇄ cal_core conversion.
//!
//! Reference: <https://learn.microsoft.com/en-us/graph/api/resources/event>.
//!
//! Recurrence is the substantive piece. Graph models recurrence as
//! a structured object (`pattern: { type, interval, daysOfWeek, … }`
//! + `range: { type, endDate, … }`) rather than the RFC 5545 RRULE
//! string the rest of Aperio uses. We translate its six patterns
//! both ways, with COUNT and UNTIL as the range. Which pattern a rule
//! is, and that it is none, is read by `microsoft_patterns`, shared
//! with the Exchange adapter: a rule without a pattern is refused
//! (`rule-not-storable`) before anything is sent, as the nearest
//! pattern would repeat on other days than asked for.

use cal_core::{
    AttendeeStatus, Calendar, ColorSource, ContainerColor, Event, EventRecurrence, NewEvent,
    Reminder, ReminderKind,
};
use chrono::{DateTime, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use microsoft_patterns::{Index, Nth, Pattern};
use microsoft_zones::WindowsZoneRead;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::{GraphError, GraphResult};

// ── Calendar list ───────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CalendarListResponse {
    #[serde(default)]
    pub value: Vec<CalendarListEntry>,
    /// Graph uses `@odata.nextLink` instead of Google's
    /// `nextPageToken`; we follow it verbatim.
    #[serde(default, rename = "@odata.nextLink")]
    pub next_link: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CalendarListEntry {
    pub id: String,
    pub name: String,
    #[serde(default, rename = "hexColor")]
    pub hex_color: Option<String>,
    /// `false` ⇒ calendar is shared in read-only mode. Aperio maps
    /// that to `Calendar.read_only`.
    #[serde(default, rename = "canEdit")]
    pub can_edit: Option<bool>,
    /// The account's own one.
    #[serde(default, rename = "isDefaultCalendar")]
    pub is_default: bool,
}

pub fn map_calendar(entry: CalendarListEntry) -> Calendar {
    let color = entry.hex_color.and_then(parse_hex_color);
    Calendar {
        // Graph always sends invitations when attendees are present in the
        // body (no per-request suppress) — see EventWriteBody::attendees.
        supports_scheduling: true,
        // No RFC 7986 per-event COLOR round-trip on Graph; per-event colors
        // stay host-local overrides.
        supports_event_color: false,
        // Graph mails the attendees of a meeting the account organizes about
        // every change and about its deletion; no request can stay silent
        // (decision 82b; per Microsoft's documentation, not measured live).
        always_notifies_attendees: true,
        // Graph mails the guests by itself, but it takes an invitee's edits
        // and keeps them local, so an invitation is not read-only here (77a).
        invitations_reply_only: false,
        stores_occurrence_exceptions: false,
        notifier_name: Some("Microsoft 365".into()),
        invites_by_file: false,
        color_label: None,
        id: entry.id,
        name: entry.name,
        color,
        read_only: !entry.can_edit.unwrap_or(true),
        default_sound: None,
        invitation_import: Default::default(),
        // Graph mints its own `uid` on a create: a file's is not kept.
        keeps_uid: false,
        // Every zone, each edge its own (3c-2); an occurrence keeps none until
        // the adapter reads series masters (F1), and its row is marked
        // `zones_read_only` (H4).
        time_zones: cal_core::CalendarZones::Every,
        end_zone: true,
        occurrence_zone: false,
        clears_zone: true,
        // One that is shared with the account is organized by its owner.
        organized_by_account: entry.is_default,
    }
}

fn parse_hex_color(raw: String) -> Option<ContainerColor> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('#') || trimmed.len() != 7 {
        return None;
    }
    if !trimmed[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(ContainerColor {
        hex: trimmed.to_ascii_lowercase(),
        source: ColorSource::Native,
    })
}

// ── Events ──────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct EventListResponse {
    #[serde(default)]
    pub value: Vec<EventEntry>,
    #[serde(default, rename = "@odata.nextLink")]
    pub next_link: Option<String>,
}

/// One page of a `calendarView/delta` response. Each `value` element is
/// kept as raw JSON because the page mixes two shapes: a normal event
/// object, and a tombstone `{ "id": "…", "@removed": { "reason": "…" } }`
/// that lacks the `start`/`end` a full [`EventEntry`] requires. The
/// caller branches on the `@removed` marker before deserialising the
/// rest. Intermediate pages carry `@odata.nextLink`; the final page
/// carries `@odata.deltaLink` — the opaque cursor for the next round.
#[derive(Debug, Deserialize)]
pub struct EventDeltaResponse {
    #[serde(default)]
    pub value: Vec<serde_json::Value>,
    #[serde(default, rename = "@odata.nextLink")]
    pub next_link: Option<String>,
    #[serde(default, rename = "@odata.deltaLink")]
    pub delta_link: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct EventEntry {
    pub id: String,
    #[serde(default)]
    pub subject: Option<String>,
    /// The FULL body. Graph returns it on every event read (the adapter sets
    /// no `$select`, so the default property set applies) — reading only
    /// `bodyPreview` and then writing that back as `body` truncated every
    /// description to its ~255-character preview, server-side.
    #[serde(default)]
    pub body: Option<EventBodyRead>,
    /// Graph's truncated plain-text preview. Kept as a FALLBACK for a shape
    /// that carries no `body`, so the field is not silently dropped if a
    /// future `$select` narrows the read.
    #[serde(default, rename = "bodyPreview")]
    pub body_preview: Option<String>,
    #[serde(default)]
    pub location: Option<EventLocation>,
    #[serde(rename = "isAllDay", default)]
    pub is_all_day: bool,
    #[serde(rename = "isCancelled", default)]
    pub is_cancelled: bool,
    #[serde(rename = "isReminderOn", default)]
    pub is_reminder_on: bool,
    #[serde(rename = "reminderMinutesBeforeStart", default)]
    pub reminder_minutes_before_start: Option<i64>,
    pub start: GraphDateTime,
    pub end: GraphDateTime,
    #[serde(default)]
    pub recurrence: Option<RecurrenceObject>,
    #[serde(default, rename = "createdDateTime")]
    pub created_date_time: Option<DateTime<Utc>>,
    #[serde(default, rename = "lastModifiedDateTime")]
    pub last_modified_date_time: Option<DateTime<Utc>>,
    #[serde(default, rename = "@odata.etag")]
    pub etag: Option<String>,
    /// Invitees + their RSVP state (`event.attendees[]`). Empty on a
    /// non-meeting event.
    #[serde(default)]
    pub attendees: Vec<GraphAttendeeRead>,
    /// The meeting organizer.
    #[serde(default)]
    pub organizer: Option<GraphRecipient>,
    /// Whether the signed-in user organizes the event (decision 70a). Part of
    /// the default property set.
    #[serde(default, rename = "isOrganizer")]
    pub is_organizer: Option<bool>,
    /// `singleInstance`, `occurrence`, `exception` or `seriesMaster`. An
    /// occurrence or exception reads without zones and marked
    /// `zones_read_only` (F1, H4).
    #[serde(default, rename = "type")]
    pub event_type: Option<String>,
    /// The series an occurrence or exception belongs to; a row naming one
    /// reads like an occurrence (F1, H4).
    #[serde(default, rename = "seriesMasterId")]
    pub series_master_id: Option<String>,
    /// The zone the event's start was made in, as Microsoft names it: a
    /// Windows id (`W. Europe Standard Time`), a tzdata name, `UTC`, or
    /// `tzone://Microsoft/Custom` for a zone defined in full. Rows give
    /// `start` and `end` in UTC (the adapter sends no `Prefer:
    /// outlook.timezone`), so an event's zones are read here
    /// (DESIGN-event-time-zone.md, T3). Part of the default property set: a
    /// `$select` must name it, with `originalEndTimeZone`, `type`,
    /// `seriesMasterId` and `isAllDay`.
    #[serde(default, rename = "originalStartTimeZone")]
    pub original_start_time_zone: Option<String>,
    /// The zone the event's end was made in; `tzone://Microsoft/Utc` for an
    /// event made without a zone (43b).
    #[serde(default, rename = "originalEndTimeZone")]
    pub original_end_time_zone: Option<String>,
    /// The iCalendar UID of the event — but of each OCCURRENCE on its own, so
    /// `calendarView` rows of a series carry one each (Graph docs). Taken for
    /// a single appointment only.
    #[serde(default, rename = "iCalUId")]
    pub ical_uid: Option<String>,
    /// The UID a series' master and all its occurrences share (Graph docs).
    /// Unmeasured whether the default property set carries it; when it does,
    /// it is the UID for every row.
    #[serde(default)]
    pub uid: Option<String>,
    /// What the client that created the event named its create
    /// ([`EventWriteBody::transaction_id`]); there only where one did.
    #[serde(default, rename = "transactionId")]
    pub transaction_id: Option<String>,
}

/// An event body as Graph returns it: the content plus which of the two
/// content types it is in.
#[derive(Debug, Clone, Deserialize)]
pub struct EventBodyRead {
    #[serde(default, rename = "contentType")]
    pub content_type: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

impl EventBodyRead {
    /// True when Graph labelled this body as HTML.
    pub fn is_html(&self) -> bool {
        self.content_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("html"))
    }

    /// The body as plain text for Aperio's `Event.description`, which is a
    /// plain-text field rendered as such on both platforms.
    pub fn as_plain_text(&self) -> Option<String> {
        let content = self.content.as_deref()?;
        Some(if self.is_html() {
            html_to_text(content)
        } else {
            content.to_string()
        })
    }
}

/// Flatten an HTML body to readable plain text.
///
/// Deliberately small: Graph event bodies are Outlook-authored HTML and the
/// goal is a description a human can read in a plain-text field, not fidelity.
/// Anything richer would be a lie anyway, because the editor cannot round-trip
/// it — which is exactly why an UNCHANGED body is never written back (see
/// `api::update_event`).
pub fn html_to_text(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    // Where the current `<a>` started in `out`, and the URL it points at.
    let mut anchor: Option<(usize, String)> = None;
    while i < html.len() {
        if bytes[i] != b'<' {
            // Copy one whole char — indexing by byte would split a multi-byte
            // one, and Outlook bodies are full of umlauts and dashes.
            let ch = html[i..].chars().next().expect("i is a char boundary");
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let Some(close_rel) = html[i..].find('>') else {
            // Unterminated tag: the rest is not markup, so keep it as text
            // rather than swallowing the tail of the description.
            out.push_str(&html[i..]);
            break;
        };
        let tag = &html[i + 1..i + close_rel];
        i += close_rel + 1;

        let closing = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|ch: char| ch.is_whitespace() || ch == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        match name.as_str() {
            // Script and style contents are not text — skip past the close tag.
            "script" | "style" if !closing => {
                let needle = format!("</{name}");
                let rest = &html[i..];
                i += match rest.to_ascii_lowercase().find(&needle) {
                    Some(pos) => rest[pos..]
                        .find('>')
                        .map(|e| pos + e + 1)
                        .unwrap_or(rest.len()),
                    None => rest.len(),
                };
            }
            // Links are the one tag whose ATTRIBUTE is content. An Outlook
            // invitation writes its join link as `<a href="…">Join meeting</a>`
            // — dropping the tag would leave the words and lose the URL, so the
            // description would carry no link at all and neither the user nor
            // DescriptionLinks could reach the meeting.
            "a" if !closing => {
                anchor = attr_value(tag, "href").map(|href| (out.len(), href));
            }
            "a" => {
                if let Some((start, href)) = anchor.take() {
                    // Usually the anchor text IS the URL; only append when it
                    // would otherwise be lost, so the common case reads cleanly.
                    let text = &out[start.min(out.len())..];
                    if !text.contains(href.as_str()) {
                        let sep = if text.trim().is_empty() { "" } else { " " };
                        out.push_str(&format!("{sep}{href}"));
                    }
                }
            }
            // Block-level elements and breaks become newlines so the text keeps
            // a shape; every other tag simply disappears.
            "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            | "blockquote" | "table" => out.push('\n'),
            _ => {}
        }
    }

    let decoded = decode_entities(&out);
    // Drop the blank lines the block tags leave behind. Both the opening and
    // the closing tag emit a newline — the opening one so a block starts on its
    // own line, the closing one so text that follows the block does not run
    // into it — which leaves an empty line between every pair of blocks. Outlook
    // wraps nearly every line in its own `<div>`, so keeping them would
    // double-space the whole description. Dropping them gives one line per
    // block, which is what a plain-text field and a screen reader both want.
    decoded
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Read one attribute out of a start tag, handling `x="…"`, `x='…'` and a bare
/// unquoted value. Entities are decoded, because a URL in an HTML attribute
/// routinely arrives with `&amp;` where the real URL has `&` — and a join link
/// with a mangled query string is a dead link.
fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0usize;
    loop {
        let rel = lower[from..].find(name)?;
        let at = from + rel;
        // Must be preceded by whitespace, so `href` does not match `xhref`.
        let preceded_ok = at > 0
            && lower[..at]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        let after = lower[at + name.len()..].trim_start();
        if preceded_ok && after.starts_with('=') {
            let eq = tag[at + name.len()..].find('=')? + at + name.len() + 1;
            let rest = tag[eq..].trim_start();
            let value = match rest.chars().next() {
                Some(q @ ('"' | '\'')) => rest[1..].split(q).next().unwrap_or(""),
                _ => rest.split_whitespace().next().unwrap_or(""),
            };
            let value = decode_entities(value);
            return (!value.is_empty()).then_some(value);
        }
        from = at + name.len();
    }
}

/// Decode the entities that actually appear in Outlook bodies, plus numeric
/// references. An unknown named entity is left verbatim — showing `&hearts;`
/// beats swallowing text.
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(semi) = tail[..tail.len().min(12)].find(';') else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..semi];
        let replacement = match entity {
            "amp" => Some("&".to_string()),
            "lt" => Some("<".to_string()),
            "gt" => Some(">".to_string()),
            "quot" => Some("\"".to_string()),
            "apos" | "#39" => Some("'".to_string()),
            "nbsp" => Some("\u{a0}".to_string()),
            other => other
                .strip_prefix('#')
                .and_then(|n| {
                    n.strip_prefix(['x', 'X'])
                        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                        .or_else(|| n.parse::<u32>().ok())
                })
                .and_then(char::from_u32)
                .map(|c| c.to_string()),
        };
        match replacement {
            Some(r) => {
                out.push_str(&r);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[derive(Debug, Deserialize)]
pub struct EventLocation {
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
}

/// One attendee row on a read Graph event.
#[derive(Debug, Deserialize)]
pub struct GraphAttendeeRead {
    #[serde(default, rename = "emailAddress")]
    pub email_address: Option<GraphEmailAddressRead>,
    #[serde(default)]
    pub status: Option<GraphResponseStatus>,
}

#[derive(Debug, Deserialize)]
pub struct GraphRecipient {
    #[serde(default, rename = "emailAddress")]
    pub email_address: Option<GraphEmailAddressRead>,
}

/// Read-side counterpart of the write [`GraphEmailAddress`] — fields are
/// optional because Graph may omit `name` (or, rarely, `address`).
#[derive(Debug, Deserialize)]
pub struct GraphEmailAddressRead {
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GraphResponseStatus {
    /// `none` | `organizer` | `tentativelyAccepted` | `accepted` |
    /// `declined` | `notResponded`.
    #[serde(default)]
    pub response: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GraphDateTime {
    /// Graph's `dateTime` field is a naive ISO-8601-ish string
    /// (`2026-05-25T10:00:00.0000000`) without a `Z` suffix even
    /// when `timeZone` is `"UTC"`. We parse it together with the
    /// timezone field.
    #[serde(rename = "dateTime")]
    pub date_time: String,
    #[serde(rename = "timeZone")]
    pub time_zone: String,
}

impl GraphDateTime {
    /// Convert to UTC. For `timeZone == "UTC"` we just append `Z`
    /// before parsing; anything else is a name the core knows
    /// (`cal_core::zone_of`: any ASCII case, links followed; Graph speaks
    /// the IANA names natively) or a Windows id Microsoft's shared rule
    /// reads (`microsoft_zones::read_zone_id`), as an answer to a write may
    /// carry one: refused, a write that landed would read as failed, and a
    /// retried create would make the event twice. A wall time the zone
    /// skips or shows twice is read as RFC 5545 reads it
    /// (`WallPolicy::Rfc5545`: the first of a repeated hour, a skipped one
    /// with the offset from before).
    pub(crate) fn to_utc(&self) -> GraphResult<DateTime<Utc>> {
        // Strip the seven-digit fractional second Graph likes to
        // emit but chrono rejects past three digits.
        let trimmed = trim_fractional_seconds(&self.date_time);
        if self.time_zone.eq_ignore_ascii_case("UTC")
            || self.time_zone.eq_ignore_ascii_case("Etc/UTC")
        {
            let with_z = format!("{trimmed}Z");
            return with_z
                .parse::<DateTime<Utc>>()
                .map_err(|e| GraphError::Protocol(format!("graph datetime: {e}: {with_z}")));
        }
        let tz = cal_core::zone_of(&self.time_zone)
            .or_else(|| match microsoft_zones::read_zone_id(&self.time_zone) {
                WindowsZoneRead::Zone(zone) => cal_core::zone_of(zone),
                WindowsZoneRead::Utc => Some(cal_core::Zone::UTC),
                WindowsZoneRead::Unknown => None,
            })
            .ok_or_else(|| {
                GraphError::Protocol(format!("unknown timezone '{}'", self.time_zone))
            })?;
        let naive = chrono::NaiveDateTime::parse_from_str(&trimmed, "%Y-%m-%dT%H:%M:%S")
            .map_err(|e| GraphError::Protocol(format!("graph naive datetime: {e}")))?;
        // A wall time a change skips or shows twice is read as RFC 5545 reads
        // it (the first of a repeated hour, a skipped one with the offset from
        // before), not refused: refused, the whole appointment fell out of
        // the read.
        tz.to_utc(naive, cal_core::WallPolicy::Rfc5545)
            .ok_or_else(|| {
                GraphError::Protocol(format!(
                    "local time {naive} cannot be read in {}",
                    self.time_zone
                ))
            })
    }

    /// All-day boundary: the calendar DAY named in the wire string,
    /// anchored at LOCAL midnight (the app-internal all-day convention).
    /// For all-day events the date component IS the intended day — Graph
    /// pins the boundaries to midnight of that day in whatever zone the
    /// event carries — so we read the date verbatim instead of converting
    /// the instant (which could slip a day across timezones). DST edge:
    /// fall forward to the first valid local time when midnight is
    /// skipped.
    pub(crate) fn to_all_day_boundary(&self) -> GraphResult<DateTime<Utc>> {
        let trimmed = trim_fractional_seconds(&self.date_time);
        let naive = chrono::NaiveDateTime::parse_from_str(&trimmed, "%Y-%m-%dT%H:%M:%S")
            .map_err(|e| GraphError::Protocol(format!("graph naive datetime: {e}")))?;
        let midnight = naive
            .date()
            .and_time(NaiveTime::from_hms_opt(0, 0, 0).unwrap());
        Ok(Local
            .from_local_datetime(&midnight)
            .earliest()
            .map(|l| l.with_timezone(&Utc))
            .unwrap_or_else(|| Utc.from_utc_datetime(&midnight)))
    }
}

fn trim_fractional_seconds(raw: &str) -> String {
    // Graph: "2026-05-25T10:00:00.0000000" — too many fractional
    // digits for chrono. Truncate to three. If there's no fraction
    // at all, return the input unchanged.
    if let Some((head, tail)) = raw.split_once('.') {
        // Take at most three fractional digits, drop the rest.
        let mut frac = tail.chars().take(3).collect::<String>();
        // Strip trailing zeros for cleanliness.
        while frac.ends_with('0') {
            frac.pop();
        }
        if frac.is_empty() {
            head.to_string()
        } else {
            format!("{head}.{frac}")
        }
    } else {
        raw.to_string()
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RecurrenceObject {
    pub pattern: RecurrencePattern,
    pub range: RecurrenceRange,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RecurrencePattern {
    #[serde(rename = "type")]
    pub kind: String, // daily | weekly | absoluteMonthly | relativeMonthly | absoluteYearly | relativeYearly
    pub interval: u32,
    #[serde(default, rename = "daysOfWeek")]
    pub days_of_week: Vec<String>,
    #[serde(default, rename = "dayOfMonth")]
    pub day_of_month: Option<u32>,
    #[serde(default)]
    pub month: Option<u32>,
    #[serde(default)]
    pub index: Option<String>,
    #[serde(default, rename = "firstDayOfWeek")]
    pub first_day_of_week: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RecurrenceRange {
    #[serde(rename = "type")]
    pub kind: String, // endDate | noEnd | numbered
    #[serde(default, rename = "startDate")]
    pub start_date: Option<String>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<String>,
    #[serde(default, rename = "numberOfOccurrences")]
    pub number_of_occurrences: Option<u32>,
}

/// The reading of an event this adapter does on its own, beside the CLDR
/// table and Microsoft's rule Exchange shares. It stands in the front of
/// every events token (`zt-{table}.{rule}.{reading}:`, see
/// `MicrosoftGraphAdapter::events_token_front`): a delta link sends only what
/// changed, so a row read by an older reading would keep what it was read
/// with, and a token with another reading reads the calendar again
/// (DESIGN-event-time-zone.md, H4, like Google's with P4). Raise it, with a
/// line below, whenever only Graph's reading changes; the shared
/// `microsoft_zones::READ_RULE` would read Exchange again too.
///
/// - 1: an occurrence or exception row is marked `zones_read_only` (step 2c,
///   H4). Tokens before it named only the table and the shared rule.
/// - 2: a series' relative patterns are read ("the second Sunday"), which
///   showed no repeat before, and its weeks start on the day Graph names.
pub(crate) const READING_RULE: u32 = 2;

pub fn map_event(entry: EventEntry, calendar_id: &str) -> GraphResult<Option<Event>> {
    // A cancelled meeting stays VISIBLE (flagged `cancelled`, reminder-free,
    // hidden only by the user's show-cancelled setting) rather than being
    // dropped. `/calendarView` returns pre-expanded occurrences
    // (recurrence=None → no frontend re-expansion), so a lingering cancelled
    // instance never doubles up against a master. Genuine removals arrive as
    // `@removed` tombstones, handled by the caller before map_event.
    let cancelled = entry.is_cancelled;
    // All-day boundaries carry the intended calendar day in the wire
    // string — anchor those at LOCAL midnight (the app-internal all-day
    // convention) instead of converting the instant.
    let (start, end) = if entry.is_all_day {
        (
            entry.start.to_all_day_boundary()?,
            entry.end.to_all_day_boundary()?,
        )
    } else {
        (entry.start.to_utc()?, entry.end.to_utc()?)
    };
    // The zones of the event's two edges (DESIGN-event-time-zone.md, T3),
    // by Microsoft's rule Exchange shares (`microsoft_zones::read_edges`): a
    // Windows id or a tzdata name is its zone in tzdata's canonical spelling;
    // `UTC`, an id no table knows and a zone defined in full (Graph sends no
    // definition beside it) are none; the end marker `tzone://Microsoft/Utc`
    // is none at both edges (43b). Rows give start and end in UTC, so the
    // ids come from `originalStartTimeZone` and `originalEndTimeZone`, read
    // as a pair; only a row without an original start reads the zones of
    // its `start` and `end`, as an answer to a write may name them there. A
    // missing end has the start's zone. An all-day event has none (46a), and
    // an occurrence or exception of a series none until the adapter reads
    // series heads (decision F1); its row is marked `zones_read_only`, so the
    // editors show its zones read-only (H4). The boolean that strips an
    // occurrence's zones also marks it.
    // Never fails: an id no rule reads is no zone.
    let in_series = entry
        .series_master_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty());
    let occurrence = matches!(
        entry.event_type.as_deref(),
        Some("occurrence" | "exception")
    ) || in_series;
    let (tzid, end_tzid) = if entry.is_all_day || occurrence {
        (None, None)
    } else {
        let (start_id, end_id) = match entry.original_start_time_zone.as_deref() {
            Some(id) if !id.trim().is_empty() => {
                (Some(id), entry.original_end_time_zone.as_deref())
            }
            _ => (
                Some(entry.start.time_zone.as_str()),
                Some(entry.end.time_zone.as_str()),
            ),
        };
        microsoft_zones::read_edges(start_id, end_id, |_| WindowsZoneRead::Unknown)
    };
    // A master's end is read on the clock its start is written on.
    let recurrence = match entry.recurrence {
        Some(r) => read_back_rrule(&r, start, entry.is_all_day, tzid).map(|rrule| {
            EventRecurrence {
                rrule,
                exceptions: Vec::new(), // Graph models exceptions separately
            }
        }),
        None => None,
    };

    let reminders = if entry.is_reminder_on {
        match entry.reminder_minutes_before_start {
            Some(minutes) => vec![Reminder {
                kind: ReminderKind::Relative {
                    minutes_before: minutes,
                },
                sound: None,
            }],
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };

    let created = entry.created_date_time.unwrap_or_else(Utc::now);
    let updated = entry.last_modified_date_time.unwrap_or(created);

    // A series' rows share `uid`; `iCalUId` names one occurrence only, so it
    // stands for the appointment only when it is a single one.
    let single = matches!(entry.event_type.as_deref(), None | Some("singleInstance"));
    let ical_uid = entry.uid.filter(|uid| !uid.trim().is_empty()).or_else(|| {
        entry
            .ical_uid
            .filter(|uid| single && !uid.trim().is_empty())
    });

    // Attendees: the editable flat list ("Name <email>" / bare email) plus
    // per-attendee RSVP state, without the organizer (decision 67a), whose row
    // answers "organizer". `isOrganizer` says whether the signed-in user
    // organizes the event (decision 70a).
    let people = cal_core::attendee::people_from_read(
        entry
            .organizer
            .and_then(|o| o.email_address)
            .and_then(|e| e.address),
        entry.is_organizer,
        entry.attendees.into_iter().filter_map(|a| {
            let response = a.status.and_then(|s| s.response);
            let email_address = a.email_address?;
            Some(cal_core::attendee::ReadAttendee {
                email: email_address.address?,
                name: email_address.name,
                status: response.as_deref().map(graph_status).unwrap_or_default(),
                is_organizer: response.as_deref() == Some("organizer"),
            })
        }),
    );

    Ok(Some(Event {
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
        zones_read_only: occurrence,
        organized_elsewhere: people.organized_elsewhere,
        send_invitations: false,
        truncate_tail_overrides: false,
        accepts_exception_loss: false,
        occurrence_shift_minutes: None,
        deletions_not_restored: Vec::new(),
        deletions_left: Vec::new(),
        last_look_error: None,
        id: entry.id,
        calendar_id: calendar_id.to_string(),
        title: entry.subject.unwrap_or_default(),
        description: entry
            .body
            .as_ref()
            .and_then(EventBodyRead::as_plain_text)
            .filter(|s| !s.is_empty())
            .or(entry.body_preview),
        location: entry.location.and_then(|l| l.display_name),
        start,
        end,
        all_day: entry.is_all_day,
        recurrence,
        tzid: tzid.map(str::to_string),
        end_tzid: end_tzid.map(str::to_string),
        color_label: None,
        // Graph's per-event color isn't mapped; colors are host-local overrides.
        color_hex: None,
        reminders,
        sound: None,
        attendees: people.attendees,
        created_at: created,
        updated_at: updated,
        etag: entry.etag,
        organizer: people.organizer,
        attendee_responses: people.attendee_responses,
        cancelled,
        scheduling_silenced: false,
        invites_by_file: false,
        ical_uid,
    }))
}

/// Map Graph's attendee `status.response` to the normalised RSVP enum.
/// `organizer` (the response on the organizer's own row) reads as an
/// implicit acceptance.
fn graph_status(s: &str) -> AttendeeStatus {
    match s {
        "accepted" | "organizer" => AttendeeStatus::Accepted,
        "declined" => AttendeeStatus::Declined,
        "tentativelyAccepted" => AttendeeStatus::Tentative,
        _ => AttendeeStatus::NeedsAction,
    }
}

// ── Recurrence: Graph ⇄ RRULE ───────────────────────────────────────────

/// Convert Graph's structured recurrence into an RFC 5545 RRULE
/// body (no `RRULE:` prefix — rest of Aperio stores it bare).
/// Returns `None` for a pattern that names no days it repeats on, or
/// that is none of the six — the event still surfaces, just without an
/// editable recurrence in the UI.
pub fn recurrence_to_rrule(r: &RecurrenceObject) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    // The day weeks start on decides the weeks an interval above one skips.
    // Monday is what a rule without WKST says.
    let mut week_start = None;
    match r.pattern.kind.as_str() {
        "daily" => parts.push("FREQ=DAILY".into()),
        "weekly" => {
            parts.push("FREQ=WEEKLY".into());
            if !r.pattern.days_of_week.is_empty() {
                let by = r
                    .pattern
                    .days_of_week
                    .iter()
                    .filter_map(|d| day_name_to_rrule(d))
                    .collect::<Vec<_>>()
                    .join(",");
                if !by.is_empty() {
                    parts.push(format!("BYDAY={by}"));
                }
            }
            week_start = r
                .pattern
                .first_day_of_week
                .as_deref()
                .and_then(day_name_to_rrule)
                .filter(|day| *day != "MO");
        }
        "absoluteMonthly" => {
            parts.push("FREQ=MONTHLY".into());
            if let Some(dom) = r.pattern.day_of_month {
                parts.push(format!("BYMONTHDAY={dom}"));
            }
        }
        "absoluteYearly" => {
            parts.push("FREQ=YEARLY".into());
            if let Some(m) = r.pattern.month {
                parts.push(format!("BYMONTH={m}"));
            }
            if let Some(dom) = r.pattern.day_of_month {
                parts.push(format!("BYMONTHDAY={dom}"));
            }
        }
        "relativeMonthly" => {
            parts.push("FREQ=MONTHLY".into());
            push_nth(&mut parts, &r.pattern)?;
        }
        "relativeYearly" => {
            parts.push("FREQ=YEARLY".into());
            parts.push(format!("BYMONTH={}", r.pattern.month?));
            push_nth(&mut parts, &r.pattern)?;
        }
        _ => return None,
    }
    if r.pattern.interval > 1 {
        parts.push(format!("INTERVAL={}", r.pattern.interval));
    }
    if let Some(day) = week_start {
        parts.push(format!("WKST={day}"));
    }
    match r.range.kind.as_str() {
        "endDate" => {
            if let Some(end) = r.range.end_date.as_deref() {
                if let Ok(d) = NaiveDate::parse_from_str(end, "%Y-%m-%d") {
                    parts.push(format!("UNTIL={}", d.format("%Y%m%dT235959Z")));
                }
            }
        }
        "numbered" => {
            if let Some(n) = r.range.number_of_occurrences {
                parts.push(format!("COUNT={n}"));
            }
        }
        // "noEnd" → no UNTIL/COUNT — open-ended series.
        _ => {}
    }
    Some(parts.join(";"))
}

/// The nth of a relative pattern's weekdays as BYDAY: with its ordinal where
/// it is one weekday (`2SU`), else the days with the position beside them.
/// Graph counts the instances of the allowed days from the first in the
/// month, and reads a pattern without an index as the first.
fn push_nth(parts: &mut Vec<String>, pattern: &RecurrencePattern) -> Option<()> {
    let position = match pattern.index.as_deref().unwrap_or("first") {
        "first" => Index::First,
        "second" => Index::Second,
        "third" => Index::Third,
        "fourth" => Index::Fourth,
        "last" => Index::Last,
        _ => return None,
    }
    .position();
    let days = pattern
        .days_of_week
        .iter()
        .map(|day| day_name_to_rrule(day))
        .collect::<Option<Vec<_>>>()?;
    match days.as_slice() {
        [] => return None,
        [day] => parts.push(format!("BYDAY={position}{day}")),
        days => {
            parts.push(format!("BYDAY={}", days.join(",")));
            parts.push(format!("BYSETPOS={position}"));
        }
    }
    Some(())
}

/// A series' rule as Microsoft 365 sends it back, its `endDate` D spelled as
/// "through D" on the series' clock (`cal_core::until_through`, 107b), as
/// the Exchange adapter reads an `EndDate` (READ_RULE 7): no reader needs the
/// 105a guard for it, and [`series_recurrence`] writes it as D again. The
/// clock is the views' (`until_through` reads the zone as they do), with no
/// exact-case gate (D7): a Windows name, UTC, an all-day series and a series
/// without a zone keep `DT235959Z`.
pub(crate) fn read_back_rrule(
    r: &RecurrenceObject,
    start: DateTime<Utc>,
    all_day: bool,
    tzid: Option<&str>,
) -> Option<String> {
    let rule = recurrence_to_rrule(r)?;
    if all_day || r.range.kind != "endDate" {
        return Some(rule);
    }
    let Some(day) = r
        .range
        .end_date
        .as_deref()
        .and_then(|end| NaiveDate::parse_from_str(end, "%Y-%m-%d").ok())
    else {
        return Some(rule);
    };
    Some(cal_core::with_until(
        &rule,
        &cal_core::rule_until_text(cal_core::until_through(day, &rule, start, false, tzid)),
    ))
}

/// Inverse: parse an RRULE body into Graph's structured form. A rule that is
/// none of its patterns is refused (`rule-not-storable`).
///
/// `first` is the series' start on the clock Graph reads the range in
/// (`series_recurrence`), an all-day one's at midnight. Its day is the range's
/// `startDate`, and gives the weekday, day of the month and month a rule
/// without BYDAY, BYMONTHDAY or BYMONTH takes; a rule that names its time
/// again (`BYHOUR`) is the same rule without it. `end_day` is the day the end is counted through on the
/// series' clock, where the rule has an `UNTIL` (`series_recurrence`);
/// without one (an all-day series) the `endDate` is the `UNTIL`'s own date.
pub fn rrule_to_recurrence(
    rrule: &str,
    first: chrono::NaiveDateTime,
    end_day: Option<NaiveDate>,
) -> GraphResult<RecurrenceObject> {
    let first_day = first.date();
    let parts: std::collections::HashMap<String, String> = rrule
        .split(';')
        .filter_map(|p| {
            let (k, v) = p.split_once('=')?;
            Some((k.to_ascii_uppercase(), v.to_string()))
        })
        .collect();
    let read = Pattern::read(rrule, first).map_err(|refused| GraphError::Refused {
        refusal: cal_core::WriteRefusal::RuleNotStorable,
        detail: refused.0,
    })?;
    let mut pattern = RecurrencePattern {
        kind: String::new(),
        interval: 1,
        days_of_week: Vec::new(),
        day_of_month: None,
        month: None,
        index: None,
        first_day_of_week: Some("monday".into()),
    };
    let on_the_nth = |nth: Nth, pattern: &mut RecurrencePattern| {
        pattern.days_of_week = nth.days.into_iter().map(weekday_to_name).collect();
        pattern.index = Some(index_to_name(nth.index).into());
    };
    match read {
        Pattern::Daily { interval } => {
            pattern.kind = "daily".into();
            pattern.interval = interval;
        }
        Pattern::Weekly {
            interval,
            days,
            week_start,
        } => {
            pattern.kind = "weekly".into();
            pattern.interval = interval;
            pattern.days_of_week = days.into_iter().map(weekday_to_name).collect();
            pattern.first_day_of_week = Some(weekday_to_name(week_start));
        }
        Pattern::MonthDay { interval, day } => {
            pattern.kind = "absoluteMonthly".into();
            pattern.interval = interval;
            pattern.day_of_month = Some(day);
        }
        Pattern::MonthNth { interval, nth } => {
            pattern.kind = "relativeMonthly".into();
            pattern.interval = interval;
            on_the_nth(nth, &mut pattern);
        }
        Pattern::YearDay {
            interval,
            month,
            day,
        } => {
            pattern.kind = "absoluteYearly".into();
            pattern.interval = interval;
            pattern.month = Some(month);
            pattern.day_of_month = Some(day);
        }
        Pattern::YearNth {
            interval,
            month,
            nth,
        } => {
            pattern.kind = "relativeYearly".into();
            pattern.interval = interval;
            pattern.month = Some(month);
            on_the_nth(nth, &mut pattern);
        }
    }

    let mut range = RecurrenceRange {
        kind: "noEnd".into(),
        start_date: Some(first_day.format("%Y-%m-%d").to_string()),
        end_date: None,
        number_of_occurrences: None,
    };
    if let Some(until) = parts.get("UNTIL") {
        // RFC 5545: compact UTC date-time. Graph wants YYYY-MM-DD: a cut's
        // day where there is one, else the UNTIL's own digits, the day the
        // repeat field wrote (`…T235959Z`).
        let own_day = until
            .get(..8)
            .and_then(|digits| NaiveDate::parse_from_str(digits, "%Y%m%d").ok());
        if let Some(day) = end_day.or(own_day) {
            range.kind = "endDate".into();
            range.end_date = Some(day.format("%Y-%m-%d").to_string());
        }
    } else if let Some(count) = parts.get("COUNT").and_then(|s| s.parse().ok()) {
        range.kind = "numbered".into();
        range.number_of_occurrences = Some(count);
    }

    Ok(RecurrenceObject { pattern, range })
}

fn day_name_to_rrule(name: &str) -> Option<&'static str> {
    // Graph uses lowercase full names. RRULE uses two-letter caps.
    match name.to_ascii_lowercase().as_str() {
        "monday" => Some("MO"),
        "tuesday" => Some("TU"),
        "wednesday" => Some("WE"),
        "thursday" => Some("TH"),
        "friday" => Some("FR"),
        "saturday" => Some("SA"),
        "sunday" => Some("SU"),
        _ => None,
    }
}

fn index_to_name(index: Index) -> &'static str {
    match index {
        Index::First => "first",
        Index::Second => "second",
        Index::Third => "third",
        Index::Fourth => "fourth",
        Index::Last => "last",
    }
}

fn weekday_to_name(w: chrono::Weekday) -> String {
    use chrono::Weekday::*;
    match w {
        Mon => "monday",
        Tue => "tuesday",
        Wed => "wednesday",
        Thu => "thursday",
        Fri => "friday",
        Sat => "saturday",
        Sun => "sunday",
    }
    .to_string()
}

// ── Reverse mapping: cal_core → Graph JSON ──────────────────────────────

#[derive(Debug, Serialize)]
pub struct EventWriteBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<EventBodyWrite>,
    pub start: GraphDateTimeWrite,
    pub end: GraphDateTimeWrite,
    #[serde(rename = "isAllDay")]
    pub is_all_day: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<EventLocationWrite>,
    #[serde(rename = "isReminderOn")]
    pub is_reminder_on: bool,
    #[serde(
        skip_serializing_if = "Option::is_none",
        rename = "reminderMinutesBeforeStart"
    )]
    pub reminder_minutes_before_start: Option<i64>,
    /// `None` leaves the field out, so Graph keeps its pattern; `Some(Some)`
    /// writes this one; `Some(None)` is JSON `null`, which Graph documents
    /// for taking the pattern away. That one only on a series the host says
    /// the edit made single ([`Event::clear_recurrence`], decision 280).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<Option<RecurrenceObject>>,
    /// Microsoft Graph QUIRK: putting attendees in the body makes Graph
    /// EMAIL them on create/update — there is no per-request suppress. So we
    /// write this ONLY when the user opted to notify; declining means Graph
    /// stores no attendee list (documented limitation). `None` leaves Graph's
    /// list alone; `Some` of an empty list clears it, which only a notified,
    /// host-confirmed removal of every invitee asks for (decision 74a).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attendees: Option<Vec<GraphAttendeeWrite>>,
    /// What this create is called, so that a repeat of it makes no second
    /// event. Only on a create: Graph lets no change name another.
    #[serde(skip_serializing_if = "Option::is_none", rename = "transactionId")]
    pub transaction_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GraphAttendeeWrite {
    #[serde(rename = "emailAddress")]
    pub email_address: GraphEmailAddress,
    #[serde(rename = "type")]
    pub attendee_type: String,
}

#[derive(Debug, Serialize)]
pub struct GraphEmailAddress {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Map the flat attendee list to Graph attendee objects — but only when
/// `notify` is set (see the quirk on [`EventWriteBody::attendees`]).
fn attendees_to_write(attendees: &[String], notify: bool) -> Vec<GraphAttendeeWrite> {
    if !notify {
        return Vec::new();
    }
    attendees
        .iter()
        .filter_map(|entry| {
            let (name, address) = cal_core::attendee::parse(entry);
            (!address.is_empty()).then_some(GraphAttendeeWrite {
                email_address: GraphEmailAddress { address, name },
                attendee_type: "required".into(),
            })
        })
        .collect()
}

#[derive(Debug, Serialize)]
pub struct EventBodyWrite {
    #[serde(rename = "contentType")]
    pub content_type: String,
    pub content: String,
}

#[derive(Debug, Serialize)]
pub struct EventLocationWrite {
    #[serde(rename = "displayName")]
    pub display_name: String,
}

#[derive(Debug, Serialize)]
pub struct GraphDateTimeWrite {
    #[serde(rename = "dateTime")]
    pub date_time: String,
    #[serde(rename = "timeZone")]
    pub time_zone: String,
}

/// A new event as one request creates it, under `transaction`.
pub(crate) fn new_event_body<D: TimeZone>(
    new: &NewEvent,
    transaction: &str,
    device: &D,
) -> GraphResult<EventWriteBody> {
    Ok(EventWriteBody {
        transaction_id: Some(transaction.to_owned()),
        ..new_event_to_body_in(new, device)?
    })
}

/// The fields of a new event, read on `device`'s clock.
fn new_event_to_body_in<D: TimeZone>(new: &NewEvent, device: &D) -> GraphResult<EventWriteBody> {
    let repeats = new.recurrence.is_some();
    let start_zone = edge_zone(
        new.start,
        new.all_day,
        new.tzid.as_deref(),
        repeats,
        "start",
    );
    let end_zone = edge_zone(
        new.end,
        new.all_day,
        new.end_tzid.as_deref(),
        repeats,
        "end",
    );
    let reminder_minutes = first_reminder_minutes(&new.reminders);
    let body = EventWriteBody {
        subject: Some(new.title.clone()),
        body: new.description.clone().map(|c| EventBodyWrite {
            content_type: "text".into(),
            content: c,
        }),
        start: write_datetime_in(new.start, new.all_day, start_zone, device),
        end: write_datetime_in(new.end, new.all_day, end_zone, device),
        is_all_day: new.all_day,
        location: new
            .location
            .clone()
            .map(|l| EventLocationWrite { display_name: l }),
        is_reminder_on: reminder_minutes.is_some(),
        reminder_minutes_before_start: reminder_minutes,
        recurrence: match new.recurrence.as_ref() {
            Some(r) => Some(Some(series_recurrence(
                &r.rrule,
                new.start,
                new.all_day,
                start_zone,
                false,
                device,
            )?)),
            None => None,
        },
        attendees: Some(attendees_to_write(&new.attendees, new.send_invitations))
            .filter(|list| !list.is_empty()),
        transaction_id: None,
    };
    Ok(body)
}

/// A new series as its steps create it ([`crate::series_create`]): under
/// `transaction`, and without its invitees, whom Graph would mail at once.
/// [`invitation_body`] invites them at the end.
pub(crate) fn bare_series_body<D: TimeZone>(
    new: &NewEvent,
    transaction: &str,
    device: &D,
) -> GraphResult<EventWriteBody> {
    Ok(EventWriteBody {
        attendees: None,
        ..new_event_body(new, transaction, device)?
    })
}

/// The change that invites the invitees of `new`, `None` where nobody is to be
/// invited. The invitees alone: Graph mails those a change adds, and a start,
/// an end or a pattern beside them could bring deleted occurrences back.
pub(crate) fn invitation_body(new: &NewEvent) -> Option<serde_json::Value> {
    let attendees = attendees_to_write(&new.attendees, new.send_invitations);
    (!attendees.is_empty()).then(|| serde_json::json!({ "attendees": attendees }))
}

pub fn event_to_body(ev: &Event) -> GraphResult<EventWriteBody> {
    event_to_body_in(ev, &Local)
}

/// [`event_to_body`] on a given device clock, so tests can pin one.
fn event_to_body_in<D: TimeZone>(ev: &Event, device: &D) -> GraphResult<EventWriteBody> {
    let repeats = ev.recurrence.is_some();
    let start_zone = edge_zone(ev.start, ev.all_day, ev.tzid.as_deref(), repeats, "start");
    let end_zone = edge_zone(ev.end, ev.all_day, ev.end_tzid.as_deref(), repeats, "end");
    let reminder_minutes = first_reminder_minutes(&ev.reminders);
    Ok(EventWriteBody {
        subject: Some(ev.title.clone()),
        body: ev.description.clone().map(|c| EventBodyWrite {
            content_type: "text".into(),
            content: c,
        }),
        start: write_datetime_in(ev.start, ev.all_day, start_zone, device),
        end: write_datetime_in(ev.end, ev.all_day, end_zone, device),
        is_all_day: ev.all_day,
        location: ev
            .location
            .clone()
            .map(|l| EventLocationWrite { display_name: l }),
        is_reminder_on: reminder_minutes.is_some(),
        reminder_minutes_before_start: reminder_minutes,
        recurrence: match ev.recurrence.as_ref() {
            Some(r) => Some(Some(series_recurrence(
                &r.rrule,
                ev.start,
                ev.all_day,
                start_zone,
                ev.truncate_tail_overrides,
                device,
            )?)),
            // The repeat removed (decision 280): Graph's delete value. A
            // missing pattern alone says nothing — a series whose pattern
            // Aperio could not read has none either.
            None if ev.clear_recurrence => Some(None),
            None => None,
        },
        // Not when the edit left the invitees alone (decision 71a): the list
        // on the server keeps the organizer's row, which Aperio does not show.
        attendees: if !ev.send_invitations || ev.keep_attendees {
            None
        } else if ev.clear_attendees {
            Some(Vec::new())
        } else {
            Some(attendees_to_write(&ev.attendees, true)).filter(|list| !list.is_empty())
        },
        transaction_id: None,
    })
}

/// The zone one edge of an event goes out in (DESIGN-event-time-zone.md,
/// T4): its stored zone, but none for an all-day event (46a). A zone Graph
/// cannot be given goes out in UTC, the instant kept, with a log line
/// (decision F3).
///
/// So does an edge of an event without a repeat whose time falls in an hour
/// its zone shows twice: Graph gets a wall time, which names two instants
/// there, and which one Exchange reads is not measured, so the edge could
/// move by an hour. A series keeps its zone there, as before: its start is
/// the clock it repeats on.
fn edge_zone<'a>(
    when: DateTime<Utc>,
    all_day: bool,
    stored: Option<&'a str>,
    repeats: bool,
    edge: &str,
) -> Option<&'a str> {
    let name = cal_core::written_zone(stored, all_day)?;
    let Some((_, zone)) = graph_zone(false, Some(name)) else {
        warn!(
            edge,
            zone = name,
            "a zone Microsoft 365 cannot be given; the edge goes out in UTC"
        );
        return None;
    };
    if !repeats && zone.to_utc(zone.wall(when), cal_core::WallPolicy::Strict) != Some(when) {
        warn!(
            edge,
            zone = name,
            "an edge in an hour its zone shows twice goes out in UTC"
        );
        return None;
    }
    Some(name)
}

/// The zone a timed edge, and a series' repeat range, are written in: the
/// stored zone where the core knows it (`cal_core::zone_of`, any case), sent
/// as tzdata spells the name (`cal_core::tzdata_spelling`; a link stays a
/// link): Graph takes IANA names, and whether it matches them in any case is
/// unmeasured, so "europe/berlin" goes out as "Europe/Berlin" (review round
/// 1). `None` for an all-day event (decision 46a) and where there is no such
/// zone: that edge is written in UTC.
fn graph_zone(all_day: bool, tzid: Option<&str>) -> Option<(&'static str, cal_core::Zone)> {
    if all_day {
        return None;
    }
    let name = tzid?;
    Some((cal_core::tzdata_spelling(name)?, cal_core::zone_of(name)?))
}

/// The calendar day an all-day boundary names: Aperio keeps it as the
/// device's midnight of that day.
fn device_day<D: TimeZone>(when: DateTime<Utc>, device: &D) -> NaiveDate {
    when.with_timezone(device).date_naive()
}

/// A boundary as Graph gets it, on a given device clock.
fn write_datetime_in<D: TimeZone>(
    when: DateTime<Utc>,
    all_day: bool,
    tzid: Option<&str>,
    device: &D,
) -> GraphDateTimeWrite {
    if all_day {
        // For all-day events Graph still expects a `dateTime` (not a
        // `date`) at 00:00:00 in the given zone. The DAY must be the
        // user's LOCAL calendar day — formatting the UTC instant would
        // emit the UTC day, one early for users east of UTC (the
        // boundary instants are local midnights expressed in UTC). The
        // internal end is already exclusive, as Graph requires.
        GraphDateTimeWrite {
            date_time: device_day(when, device)
                .format("%Y-%m-%dT00:00:00")
                .to_string(),
            time_zone: "UTC".into(),
        }
    } else if let Some((name, tz)) = graph_zone(all_day, tzid) {
        // A zoned edge: its wall time and the zone's IANA name, so Graph
        // shows the event on that clock and expands a series DST-correctly on
        // its side (Graph accepts IANA names).
        GraphDateTimeWrite {
            date_time: tz.wall(when).format("%Y-%m-%dT%H:%M:%S").to_string(),
            time_zone: name.to_string(),
        }
    } else {
        GraphDateTimeWrite {
            date_time: when.format("%Y-%m-%dT%H:%M:%S").to_string(),
            time_zone: "UTC".into(),
        }
    }
}

/// The repeat Graph gets for a series, its dates read on the clock its start
/// is written on.
///
/// Aperio writes no `recurrenceTimeZone`, so Graph reads the range's dates on
/// the clock of the event's start, and its `startDate` must be the start's
/// own date. The range therefore starts on the day [`write_datetime_in`]
/// writes the start on: an all-day series on the device's day (48a), a zoned
/// one on its zone's, anything else on UTC's; a rule without BYDAY,
/// BYMONTHDAY or BYMONTH takes its weekday, day and month from that day. Read
/// off the UTC instant, as before, it was the day before for a series east of
/// UTC that starts up to the zone's distance from UTC after midnight (00:30 in
/// Berlin) and for every all-day series there, and the day after for an
/// evening series west of UTC (20:00 in New York). The same date error
/// Exchange had before PR 8a (DESIGN-series-time-zone.md, stage 5).
///
/// The end, too, is a day on that clock (decisions 235, 140a): every end of
/// a timed series is written as the day `cal_core::written_end_day` gives on
/// the clock the start is written on, the last day whose occurrence, at the
/// master's wall time, starts at or before the `UNTIL`. Graph keeps a
/// series' end as a date (the manifest's `recurrence.ends_by_date`), and
/// Exchange, the store behind it, counts that date whole (live round 10a), so
/// the `UNTIL`'s UTC date mostly kept a cut's day in both series. An
/// unflagged `…T235959Z` counts as its own date, the day the repeat field has
/// always written it for; a cut ("this and all following", which sets
/// `truncate_tail_overrides`, `cut`) is counted as the instant it is. Whether
/// Graph counts the end date the same way, and which zone it reads it on, is
/// not measured (TODO.md). An all-day series keeps the date it names (an
/// all-day cut already names the day before). A cut the clock cannot place
/// is refused.
fn series_recurrence<D: TimeZone>(
    rrule: &str,
    start: DateTime<Utc>,
    all_day: bool,
    tzid: Option<&str>,
    cut: bool,
    device: &D,
) -> GraphResult<RecurrenceObject> {
    let zone = graph_zone(all_day, tzid).map(|(_, zone)| zone);
    let first = match zone {
        _ if all_day => device_day(start, device).and_time(chrono::NaiveTime::MIN),
        Some(zone) => zone.wall(start),
        None => start.naive_utc(),
    };
    let clock = zone.unwrap_or(cal_core::Zone::UTC);
    let end_day = if all_day {
        None
    } else {
        match cal_core::written_end_day(
            rrule,
            clock.wall(start).time(),
            cut,
            |when| Some(clock.wall(when)),
            |wall| clock.to_utc(wall, cal_core::WallPolicy::EarlierElseHourLater),
        ) {
            Some(day) => Some(day),
            None if cut && cal_core::utc_until(rrule).is_some() => {
                return Err(GraphError::Refused {
                    refusal: cal_core::WriteRefusal::DayZoneUnreadable,
                    detail: "no-wall".into(),
                });
            }
            None => None,
        }
    };
    rrule_to_recurrence(rrule, first, end_day)
}

fn first_reminder_minutes(reminders: &[Reminder]) -> Option<i64> {
    // Graph models per-event reminders as a single (minutes,
    // boolean) pair — there's no overrides array like Google's.
    // We take the first Relative reminder; everything else
    // (Absolute, AppStart, Email) stays local-only because Graph
    // has nowhere to put it.
    //
    // `reminderMinutesBeforeStart` counts minutes BEFORE the start, on the
    // same Exchange store whose schema allows nothing below 0. A reminder
    // after the start (negative) is left out and named in the log, as decided
    // 2026-11-07 (TODO B7 222); the next relative reminder takes the slot.
    reminders.iter().find_map(|r| match r.kind {
        ReminderKind::Relative { minutes_before } if minutes_before < 0 => {
            tracing::warn!(
                minutes_after_start = -minutes_before,
                "reminder after the start left out: Outlook keeps only reminders before it"
            );
            None
        }
        ReminderKind::Relative { minutes_before } => Some(minutes_before),
        ReminderKind::RelativeToEnd { minutes_before } => {
            tracing::warn!(
                minutes_before_end = minutes_before,
                "reminder relative to the end left out: Outlook counts only from the start"
            );
            None
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_event_to_body(new: &NewEvent) -> GraphResult<EventWriteBody> {
        new_event_to_body_in(new, &Local)
    }

    // ── reminders after the start (TODO B7 222) ───────────────────────────
    fn after_start_rel(minutes_before: i64) -> Reminder {
        Reminder {
            kind: ReminderKind::Relative { minutes_before },
            sound: None,
        }
    }

    #[test]
    fn the_one_outlook_reminder_is_never_after_the_start() {
        assert_eq!(
            first_reminder_minutes(&[after_start_rel(-10), after_start_rel(15)]),
            Some(15)
        );
        assert_eq!(first_reminder_minutes(&[after_start_rel(0)]), Some(0));
        assert_eq!(first_reminder_minutes(&[after_start_rel(-10)]), None);
    }

    // ── description round-trip ────────────────────────────────────────────
    //
    // Regression cover for a live data-loss bug: the adapter read
    // `bodyPreview` — Graph's ~255-character plain-text preview — into
    // `Event.description`, and the write path sent that back as the full
    // `body`. Saving an unrelated field on an Outlook event therefore replaced
    // its description with a truncated, unformatted stump, server-side.

    #[test]
    fn description_comes_from_the_full_body_not_the_preview() {
        let entry: EventEntry = serde_json::from_value(serde_json::json!({
            "id": "evt-1",
            "subject": "Weekly",
            "bodyPreview": "Truncated preview…",
            "body": { "contentType": "text", "content": "The whole description." },
            "start": { "dateTime": "2026-07-28T09:00:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-07-28T10:00:00.0000000", "timeZone": "UTC" },
        }))
        .expect("event entry");
        let ev = map_event(entry, "cal-1").unwrap().expect("event");
        assert_eq!(ev.description.as_deref(), Some("The whole description."));
    }

    #[test]
    fn description_falls_back_to_the_preview_when_there_is_no_body() {
        let entry: EventEntry = serde_json::from_value(serde_json::json!({
            "id": "evt-2",
            "subject": "Weekly",
            "bodyPreview": "Only a preview",
            "start": { "dateTime": "2026-07-28T09:00:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-07-28T10:00:00.0000000", "timeZone": "UTC" },
        }))
        .expect("event entry");
        let ev = map_event(entry, "cal-1").unwrap().expect("event");
        assert_eq!(ev.description.as_deref(), Some("Only a preview"));
    }

    #[test]
    fn an_html_body_is_flattened_for_the_plain_text_description() {
        let entry: EventEntry = serde_json::from_value(serde_json::json!({
            "id": "evt-3",
            "subject": "Weekly",
            "bodyPreview": "Join here",
            "body": {
                "contentType": "html",
                "content": "<html><body><p>Join here:</p><p><a href=\"https://x/j\">https://x/j</a></p><div>Code&nbsp;1234</div></body></html>"
            },
            "start": { "dateTime": "2026-07-28T09:00:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-07-28T10:00:00.0000000", "timeZone": "UTC" },
        }))
        .expect("event entry");
        let ev = map_event(entry, "cal-1").unwrap().expect("event");
        let text = ev.description.expect("description");
        assert!(text.contains("Join here:"), "text was {text:?}");
        assert!(
            text.contains("https://x/j"),
            "the join URL must survive: {text:?}"
        );
        assert!(
            text.contains('\u{a0}') || text.contains("Code"),
            "entities decode: {text:?}"
        );
        assert!(!text.contains('<'), "no markup may remain: {text:?}");
    }

    #[test]
    fn html_to_text_keeps_the_url_behind_a_link() {
        // An Outlook / Webex Scheduler invitation writes its join link as an
        // anchor whose TEXT is a label. Dropping the tag would leave the words
        // and lose the meeting entirely.
        assert_eq!(
            html_to_text(r#"<a href="https://x.webex.com/j.php?MTID=abc">Join meeting</a>"#),
            "Join meeting https://x.webex.com/j.php?MTID=abc"
        );
    }

    #[test]
    fn html_to_text_does_not_repeat_a_url_that_is_already_the_link_text() {
        assert_eq!(
            html_to_text(r#"<a href="https://x/j">https://x/j</a>"#),
            "https://x/j"
        );
    }

    #[test]
    fn html_to_text_unescapes_ampersands_inside_an_href() {
        // `&amp;` in the attribute is `&` in the real URL — a join link whose
        // query string is mangled is a dead link.
        assert_eq!(
            html_to_text(r#"<a href="https://x/j?a=1&amp;b=2">Join</a>"#),
            "Join https://x/j?a=1&b=2"
        );
    }

    #[test]
    fn html_to_text_handles_single_quoted_and_extra_attributes() {
        assert_eq!(
            html_to_text("<a class='btn' href='https://x/j' target='_blank'>Go</a>"),
            "Go https://x/j"
        );
        // A tag whose name merely CONTAINS the attribute name must not match.
        assert_eq!(html_to_text(r#"<a data-href="nope">Go</a>"#), "Go");
    }

    #[test]
    fn html_to_text_keeps_line_structure_and_drops_scripts() {
        let html = "<p>One</p><script>var x = '<p>not text</p>';</script><p>Two</p>";
        assert_eq!(html_to_text(html), "One\nTwo");
    }

    #[test]
    fn html_to_text_survives_multibyte_and_unterminated_tags() {
        // A byte-indexed scanner would split "ü"; an unterminated tag must not
        // swallow the rest of a description.
        assert_eq!(html_to_text("Grüße <b>Welt</b>"), "Grüße Welt");
        assert_eq!(html_to_text("tail <notclosed"), "tail <notclosed");
    }

    #[test]
    fn html_to_text_decodes_numeric_and_named_entities() {
        assert_eq!(
            html_to_text("a &amp; b &lt;c&gt; &#65; &#x42;"),
            "a & b <c> A B"
        );
        // An unknown entity is left verbatim rather than swallowed.
        assert_eq!(html_to_text("&hearts;"), "&hearts;");
    }

    /// All-day instants the way the frontend produces them: LOCAL
    /// midnights (end exclusive), expressed in UTC. Keeps the asserted
    /// wire dates timezone-agnostic.
    fn local_midnight(y: i32, m: u32, d: u32) -> DateTime<Utc> {
        Local
            .from_local_datetime(
                &NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap(),
            )
            .earliest()
            .unwrap()
            .with_timezone(&Utc)
    }

    /// The off-by-one guard: all-day boundaries serialise as midnight of
    /// the LOCAL calendar day — formatting the raw UTC instant would emit
    /// the previous day for users east of UTC.
    #[test]
    fn write_datetime_all_day_uses_local_day_at_midnight() {
        let w = write_datetime_in(local_midnight(2026, 6, 10), true, None, &Local);
        assert_eq!(w.date_time, "2026-06-10T00:00:00");
        assert_eq!(w.time_zone, "UTC");
    }

    /// Read → write round-trip for all-day boundaries: the day named in
    /// Graph's wire string survives unchanged in any timezone.
    #[test]
    fn all_day_boundary_round_trips_through_write() {
        let wire = GraphDateTime {
            date_time: "2026-06-10T00:00:00.0000000".into(),
            time_zone: "UTC".into(),
        };
        let instant = wire.to_all_day_boundary().unwrap();
        // The instant lands on the named LOCAL calendar day…
        assert_eq!(
            instant.with_timezone(&Local).date_naive(),
            NaiveDate::from_ymd_opt(2026, 6, 10).unwrap(),
        );
        // …and writing it back emits the same wire day.
        let back = write_datetime_in(instant, true, None, &Local);
        assert_eq!(back.date_time, "2026-06-10T00:00:00");
    }

    #[test]
    fn calendar_can_edit_false_maps_to_read_only() {
        let entry: CalendarListEntry = serde_json::from_str(
            r##"{"id":"abc","name":"Shared","hexColor":"#0078d4","canEdit":false}"##,
        )
        .unwrap();
        let cal = map_calendar(entry);
        assert!(cal.read_only);
        assert_eq!(cal.color.unwrap().hex, "#0078d4");
        // Every zone, at both edges; no occurrence of its own until the
        // adapter reads series heads (T8, F1).
        assert_eq!(cal.time_zones, cal_core::CalendarZones::Every);
        assert!(cal.end_zone);
        assert!(!cal.occurrence_zone);
        assert!(!cal.organized_by_account);
    }

    #[test]
    fn only_the_accounts_own_calendar_is_organized_by_it() {
        let entry = r#"{"id":"abc","name":"Calendar","isDefaultCalendar":true}"#;
        let own = map_calendar(serde_json::from_str(entry).unwrap());
        assert!(own.organized_by_account);
    }

    #[test]
    fn trim_fractional_seconds_drops_excess() {
        assert_eq!(
            trim_fractional_seconds("2026-05-25T10:00:00.0000000"),
            "2026-05-25T10:00:00"
        );
        assert_eq!(
            trim_fractional_seconds("2026-05-25T10:00:00.500"),
            "2026-05-25T10:00:00.5"
        );
        assert_eq!(
            trim_fractional_seconds("2026-05-25T10:00:00"),
            "2026-05-25T10:00:00"
        );
    }

    #[test]
    fn map_event_timed_utc() {
        let raw = r#"{
            "id": "ev1",
            "subject": "Standup",
            "start": { "dateTime": "2026-05-25T10:00:00.0000000", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T10:30:00.0000000", "timeZone": "UTC" },
            "isAllDay": false,
            "isReminderOn": true,
            "reminderMinutesBeforeStart": 15
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.title, "Standup");
        assert_eq!(
            ev.start,
            Utc.with_ymd_and_hms(2026, 5, 25, 10, 0, 0).unwrap()
        );
        assert_eq!((ev.tzid, ev.end_tzid), (None, None));
        assert_eq!(ev.reminders.len(), 1);
        match ev.reminders[0].kind {
            ReminderKind::Relative { minutes_before } => assert_eq!(minutes_before, 15),
            ref other => panic!("expected Relative, got {other:?}"),
        }
    }

    /// The UID by which an import finds what is already here (I4). `uid` is
    /// the series' and wins; `iCalUId` names one occurrence, so it stands for
    /// a single appointment only.
    #[test]
    fn map_event_reads_the_uid_a_series_shares() {
        let row = |extra: &str| {
            let raw = format!(
                r#"{{
                "id": "ev1",
                "subject": "Standup",
                "start": {{ "dateTime": "2026-05-25T10:00:00.0000000", "timeZone": "UTC" }},
                "end":   {{ "dateTime": "2026-05-25T10:30:00.0000000", "timeZone": "UTC" }}
                {extra}
            }}"#
            );
            let entry: EventEntry = serde_json::from_str(&raw).unwrap();
            map_event(entry, "primary").unwrap().unwrap().ical_uid
        };
        assert_eq!(
            row(r#", "type": "singleInstance", "iCalUId": "single-1""#).as_deref(),
            Some("single-1")
        );
        assert_eq!(
            row(r#", "type": "occurrence", "iCalUId": "occurrence-only""#),
            None
        );
        assert_eq!(
            row(r#", "type": "occurrence", "iCalUId": "occurrence-only", "uid": "series-1""#)
                .as_deref(),
            Some("series-1")
        );
        assert_eq!(row(""), None);
    }

    #[test]
    fn map_event_reads_attendees_and_organizer() {
        let raw = r#"{
            "id": "ev-mtg",
            "subject": "Planning",
            "start": { "dateTime": "2026-05-25T10:00:00.0000000", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T11:00:00.0000000", "timeZone": "UTC" },
            "isAllDay": false,
            "organizer": { "emailAddress": { "name": "The Boss", "address": "boss@example.com" } },
            "attendees": [
              { "type": "required", "status": { "response": "organizer" },
                "emailAddress": { "name": "The Boss", "address": "boss@example.com" } },
              { "type": "required", "status": { "response": "tentativelyAccepted" },
                "emailAddress": { "name": "Me", "address": "me@example.com" } },
              { "type": "required", "status": { "response": "none" },
                "emailAddress": { "address": "nobody@example.com" } }
            ]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.organizer.as_deref(), Some("boss@example.com"));
        // Never the organizer among the invitees (decision 67a).
        assert_eq!(ev.attendees, ["Me <me@example.com>", "nobody@example.com"]);
        assert_eq!(ev.attendee_responses.len(), 2);
        // tentativelyAccepted → Tentative; none → NeedsAction.
        assert_eq!(ev.attendee_responses[0].status, AttendeeStatus::Tentative);
        assert_eq!(ev.attendee_responses[1].status, AttendeeStatus::NeedsAction);
        // No isOrganizer: it cannot be confirmed the user organizes it.
        assert!(ev.organized_elsewhere);
    }

    /// Graph marks the organizer's row with the response "organizer", and the
    /// row goes by that mark even when its address is spelled otherwise than
    /// the organizer's. `isOrganizer` says the user organizes the event.
    #[test]
    fn the_organizer_row_goes_by_its_response() {
        let raw = r#"{
            "id": "ev-own",
            "start": { "dateTime": "2026-05-25T10:00:00.0000000", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T11:00:00.0000000", "timeZone": "UTC" },
            "isAllDay": false,
            "isOrganizer": true,
            "organizer": { "emailAddress": { "name": "Toni", "address": "Toni@Example.com" } },
            "attendees": [
              { "type": "required", "status": { "response": "organizer" },
                "emailAddress": { "name": "Toni", "address": "toni.alias@example.com" } },
              { "type": "required", "status": { "response": "accepted" },
                "emailAddress": { "address": "bob@example.com" } }
            ]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.attendees, ["bob@example.com"]);
        assert!(!ev.organized_elsewhere);
    }

    /// An update that left the invitees as they were read writes no attendee
    /// list, even when it notifies: the list on the server keeps the
    /// organizer's row, which a written list would drop (decision 71a).
    #[test]
    fn an_unchanged_attendee_list_is_not_written() {
        let raw = r#"{
            "id": "ev-own",
            "start": { "dateTime": "2026-05-25T10:00:00.0000000", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T11:00:00.0000000", "timeZone": "UTC" },
            "isAllDay": false,
            "isOrganizer": true,
            "organizer": { "emailAddress": { "address": "toni@example.com" } },
            "attendees": [
              { "type": "required", "status": { "response": "accepted" },
                "emailAddress": { "address": "bob@example.com" } }
            ]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let mut ev = map_event(entry, "primary").unwrap().unwrap();
        ev.send_invitations = true;

        ev.keep_attendees = true;
        let json = serde_json::to_value(event_to_body(&ev).unwrap()).unwrap();
        assert!(json.get("attendees").is_none());

        ev.keep_attendees = false;
        let json = serde_json::to_value(event_to_body(&ev).unwrap()).unwrap();
        assert_eq!(
            json["attendees"][0]["emailAddress"]["address"],
            "bob@example.com"
        );

        // Every invitee removed, and the removed told (decision 74a): an
        // empty list clears Graph's. Not without notifying, which Graph
        // cannot do silently.
        ev.attendees.clear();
        let json = serde_json::to_value(event_to_body(&ev).unwrap()).unwrap();
        assert!(json.get("attendees").is_none(), "{json}");
        ev.clear_attendees = true;
        let json = serde_json::to_value(event_to_body(&ev).unwrap()).unwrap();
        assert_eq!(json["attendees"], serde_json::json!([]));
        ev.send_invitations = false;
        let json = serde_json::to_value(event_to_body(&ev).unwrap()).unwrap();
        assert!(json.get("attendees").is_none(), "{json}");
    }

    /// A series made single sends `null`, the value Graph documents for
    /// taking the pattern away, but only with the host's signal (decision
    /// 280): a missing pattern alone leaves the field out.
    #[test]
    fn a_pattern_is_removed_only_with_the_hosts_signal() {
        let raw = r#"{
            "id": "series-1",
            "start": { "dateTime": "2026-05-25T10:00:00.0000000", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T11:00:00.0000000", "timeZone": "UTC" },
            "isAllDay": false
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let mut ev = map_event(entry, "primary").unwrap().unwrap();
        let json = serde_json::to_value(event_to_body(&ev).unwrap()).unwrap();
        assert!(json.get("recurrence").is_none(), "{json}");

        ev.clear_recurrence = true;
        let json = serde_json::to_value(event_to_body(&ev).unwrap()).unwrap();
        assert_eq!(
            json.get("recurrence"),
            Some(&serde_json::Value::Null),
            "{json}"
        );

        // A pattern still there is written, the signal or not.
        ev.recurrence = Some(EventRecurrence {
            rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
            exceptions: vec![],
        });
        let json = serde_json::to_value(event_to_body(&ev).unwrap()).unwrap();
        assert_eq!(json["recurrence"]["pattern"]["type"], "weekly", "{json}");
    }

    #[test]
    fn map_event_with_berlin_timezone_converts_to_utc() {
        let raw = r#"{
            "id": "ev1",
            "subject": "Termin",
            "start": { "dateTime": "2026-05-25T12:00:00.0000000", "timeZone": "Europe/Berlin" },
            "end":   { "dateTime": "2026-05-25T13:00:00.0000000", "timeZone": "Europe/Berlin" },
            "isAllDay": false
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        // Berlin is CEST (UTC+2) on 25 May.
        assert_eq!(
            ev.start,
            Utc.with_ymd_and_hms(2026, 5, 25, 10, 0, 0).unwrap()
        );
        // With no original zones beside them, the zones of start and end
        // are the event's.
        assert_eq!(
            (ev.tzid.as_deref(), ev.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
    }

    #[test]
    fn cancelled_event_stays_visible_and_flagged() {
        // A cancelled meeting stays VISIBLE, flagged `cancelled` — the host
        // suppresses its reminders and the user setting can hide it, but it is
        // not silently deleted (genuine removals arrive as `@removed`).
        // calendarView returns pre-expanded occurrences, so this is safe for
        // both a cancelled single and a cancelled series' instances.
        let raw = r#"{
            "id": "ev-x",
            "subject": "Canceled: Sync",
            "isCancelled": true,
            "isAllDay": false,
            "start": { "dateTime": "2026-05-25T10:00:00", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T11:00:00", "timeZone": "UTC" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert!(ev.cancelled);
    }

    #[test]
    fn recurrence_daily_round_trip() {
        let raw = r#"{
            "id": "ev",
            "subject": "Daily",
            "start": { "dateTime": "2026-05-25T10:00:00", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T11:00:00", "timeZone": "UTC" },
            "isAllDay": false,
            "recurrence": {
                "pattern": {"type": "daily", "interval": 2, "daysOfWeek": []},
                "range": {"type": "noEnd", "startDate": "2026-05-25"}
            }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        let rule = ev.recurrence.unwrap().rrule;
        assert!(rule.contains("FREQ=DAILY"));
        assert!(rule.contains("INTERVAL=2"));
        // Round-trip: parse back.
        let recur = rrule_to_recurrence(&rule, ev.start.naive_utc(), None).unwrap();
        assert_eq!(recur.pattern.kind, "daily");
        assert_eq!(recur.pattern.interval, 2);
        assert_eq!(recur.range.kind, "noEnd");
    }

    #[test]
    fn recurrence_weekly_byday_round_trip() {
        let raw = r#"{
            "id": "ev",
            "subject": "Weekly",
            "start": { "dateTime": "2026-05-25T18:00:00", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T19:00:00", "timeZone": "UTC" },
            "isAllDay": false,
            "recurrence": {
                "pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["monday", "wednesday"]},
                "range": {"type": "numbered", "startDate": "2026-05-25", "numberOfOccurrences": 10}
            }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        let rule = ev.recurrence.unwrap().rrule;
        assert!(rule.contains("FREQ=WEEKLY"));
        assert!(rule.contains("BYDAY=MO,WE"));
        assert!(rule.contains("COUNT=10"));
        let recur = rrule_to_recurrence(&rule, ev.start.naive_utc(), None).unwrap();
        assert_eq!(recur.pattern.kind, "weekly");
        assert_eq!(recur.pattern.days_of_week, vec!["monday", "wednesday"]);
        assert_eq!(recur.range.number_of_occurrences, Some(10));
    }

    #[test]
    fn map_event_carries_recurrence_timezone() {
        // Graph attaches the IANA zone to start/end; a timed recurring master
        // must carry it so the core expands it DST-correctly.
        let raw = r#"{
            "id": "ev-z",
            "subject": "OAGDU",
            "start": { "dateTime": "2025-12-14T19:00:00", "timeZone": "America/New_York" },
            "end":   { "dateTime": "2025-12-14T20:00:00", "timeZone": "America/New_York" },
            "isAllDay": false,
            "recurrence": {
                "pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["sunday"]},
                "range": {"type": "numbered", "startDate": "2025-12-14", "numberOfOccurrences": 12}
            }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.tzid.as_deref(), Some("America/New_York"));
        assert_eq!(ev.end_tzid.as_deref(), Some("America/New_York"));
    }

    #[test]
    fn new_event_to_body_sends_recurrence_timezone() {
        // A zoned recurring master writes its LOCAL wall-clock + IANA zone so
        // Graph expands it DST-correctly on its side.
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "OAGDU".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2025, 12, 15, 0, 0, 0).unwrap(), // 19:00 EST
            end: Utc.with_ymd_and_hms(2025, 12, 15, 1, 0, 0).unwrap(),
            all_day: false,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=MONTHLY;BYDAY=2SU".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("America/New_York".into()),
            end_tzid: Some("America/New_York".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let json = serde_json::to_value(new_event_to_body(&new).unwrap()).unwrap();
        assert_eq!(json["start"]["timeZone"], "America/New_York");
        assert_eq!(json["start"]["dateTime"], "2025-12-14T19:00:00");
    }

    /// Decision 46a: an all-day series hands Graph no zone, whatever it stores;
    /// its days go out as midnights in UTC.
    #[test]
    fn new_event_to_body_sends_no_zone_for_an_all_day_series() {
        let midnight = Local.with_ymd_and_hms(2026, 10, 19, 0, 0, 0).unwrap();
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "All-day".into(),
            description: None,
            location: None,
            start: midnight.with_timezone(&Utc),
            end: (midnight + chrono::Duration::days(1)).with_timezone(&Utc),
            all_day: true,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
                exceptions: Vec::new(),
            }),
            tzid: Some("America/New_York".into()),
            end_tzid: Some("America/New_York".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let json = serde_json::to_value(new_event_to_body(&new).unwrap()).unwrap();
        for side in ["start", "end"] {
            assert_eq!(json[side]["timeZone"], "UTC", "{side}: {json}");
        }
        assert_eq!(json["start"]["dateTime"], "2026-10-19T00:00:00");
    }

    #[test]
    fn recurrence_absolute_monthly_with_until_round_trip() {
        let raw = r#"{
            "id": "ev",
            "subject": "Bill",
            "start": { "dateTime": "2026-05-15T10:00:00", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-15T11:00:00", "timeZone": "UTC" },
            "isAllDay": false,
            "recurrence": {
                "pattern": {"type": "absoluteMonthly", "interval": 1, "dayOfMonth": 15},
                "range": {"type": "endDate", "startDate": "2026-05-15", "endDate": "2027-05-15"}
            }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        let rule = ev.recurrence.unwrap().rrule;
        assert!(rule.contains("FREQ=MONTHLY"));
        assert!(rule.contains("BYMONTHDAY=15"));
        assert!(rule.contains("UNTIL=20270515T235959Z"));
    }

    /// The rules both ways: written as the pattern they are, and read back as
    /// a rule that is the same series, most of them word for word.
    #[test]
    fn a_rule_goes_out_as_its_pattern_and_comes_back() {
        // Thursday, 5 November 2026.
        let first = NaiveDate::from_ymd_opt(2026, 11, 5)
            .unwrap()
            .and_time(chrono::NaiveTime::MIN);
        for (rule, kind, rest) in [
            (
                "FREQ=MONTHLY;BYDAY=2SU",
                "relativeMonthly",
                r#"{"interval":1,"daysOfWeek":["sunday"],"index":"second"}"#,
            ),
            (
                "FREQ=MONTHLY;BYDAY=-1FR;INTERVAL=3",
                "relativeMonthly",
                r#"{"interval":3,"daysOfWeek":["friday"],"index":"last"}"#,
            ),
            // The last workday, as Outlook writes it.
            (
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
                "relativeMonthly",
                r#"{"interval":1,"daysOfWeek":["monday","tuesday","wednesday","thursday","friday"],"index":"last"}"#,
            ),
            (
                "FREQ=YEARLY;BYMONTH=3;BYDAY=4TU;INTERVAL=2",
                "relativeYearly",
                r#"{"interval":2,"daysOfWeek":["tuesday"],"index":"fourth","month":3}"#,
            ),
            (
                "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=28",
                "absoluteYearly",
                r#"{"interval":1,"month":2,"dayOfMonth":28}"#,
            ),
            // Weeks from Sunday: the other weeks of every second one.
            (
                "FREQ=WEEKLY;BYDAY=TU,SU;INTERVAL=2;WKST=SU",
                "weekly",
                r#"{"interval":2,"daysOfWeek":["tuesday","sunday"],"firstDayOfWeek":"sunday"}"#,
            ),
        ] {
            let sent = rrule_to_recurrence(rule, first, None).unwrap();
            assert_eq!(sent.pattern.kind, kind, "{rule}");
            let json = serde_json::to_value(&sent.pattern).unwrap();
            let expected: serde_json::Value = serde_json::from_str(rest).unwrap();
            for (key, value) in expected.as_object().unwrap() {
                assert_eq!(json.get(key), Some(value), "{rule} {key}");
            }
            assert_eq!(recurrence_to_rrule(&sent).as_deref(), Some(rule));
        }
        // The last day of the month is the last of all days: the same series,
        // spelled as Graph keeps it.
        let last_day = rrule_to_recurrence("FREQ=MONTHLY;BYMONTHDAY=-1", first, None).unwrap();
        assert_eq!(
            recurrence_to_rrule(&last_day).as_deref(),
            Some("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR,SA,SU;BYSETPOS=-1")
        );
    }

    /// An event read from Graph names its relative repeat; before, it read as
    /// a single one.
    #[test]
    fn a_relative_pattern_is_read() {
        let read = |pattern: &str| {
            let raw = format!(
                r#"{{
                "id": "ev",
                "subject": "Last Wed",
                "start": {{ "dateTime": "2026-05-27T10:00:00", "timeZone": "UTC" }},
                "end":   {{ "dateTime": "2026-05-27T11:00:00", "timeZone": "UTC" }},
                "isAllDay": false,
                "recurrence": {{
                    "pattern": {pattern},
                    "range": {{"type": "numbered", "startDate": "2026-05-27", "numberOfOccurrences": 4}}
                }}
            }}"#
            );
            let entry: EventEntry = serde_json::from_str(&raw).unwrap();
            let event = map_event(entry, "primary").unwrap().unwrap();
            assert_eq!(event.title, "Last Wed");
            event.recurrence.map(|r| r.rrule)
        };
        // As Graph answers: the fields a pattern has no use for are there too.
        assert_eq!(
            read(
                r#"{"type": "relativeMonthly", "interval": 1, "month": 0, "dayOfMonth": 0,
                    "daysOfWeek": ["wednesday"], "firstDayOfWeek": "sunday", "index": "last"}"#
            )
            .as_deref(),
            Some("FREQ=MONTHLY;BYDAY=-1WE;COUNT=4")
        );
        // Without an index Graph counts the first.
        assert_eq!(
            read(
                r#"{"type": "relativeMonthly", "interval": 1, "daysOfWeek": ["monday", "friday"]}"#
            )
            .as_deref(),
            Some("FREQ=MONTHLY;BYDAY=MO,FR;BYSETPOS=1;COUNT=4")
        );
        // One that names no day, or no month, says nothing to repeat on.
        for unread in [
            r#"{"type": "relativeMonthly", "interval": 1, "index": "last"}"#,
            r#"{"type": "relativeMonthly", "interval": 1, "daysOfWeek": ["someday"]}"#,
            r#"{"type": "relativeYearly", "interval": 1, "daysOfWeek": ["monday"]}"#,
            r#"{"type": "lunar", "interval": 1}"#,
        ] {
            assert_eq!(read(unread), None, "{unread}");
        }
    }

    #[test]
    fn new_event_to_body_carries_reminder_and_recurrence() {
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Yoga".into(),
            description: None,
            location: Some("Studio".into()),
            start: Utc.with_ymd_and_hms(2026, 5, 25, 18, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 25, 19, 0, 0).unwrap(),
            all_day: false,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
                exceptions: Vec::new(),
            }),
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: vec![Reminder {
                kind: ReminderKind::Relative { minutes_before: 10 },
                sound: None,
            }],
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let body = new_event_to_body(&new).unwrap();
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(json["subject"], "Yoga");
        assert_eq!(json["isReminderOn"], true);
        assert_eq!(json["reminderMinutesBeforeStart"], 10);
        assert_eq!(json["recurrence"]["pattern"]["type"], "weekly");
        assert_eq!(json["recurrence"]["pattern"]["daysOfWeek"][0], "monday");
        assert_eq!(json["location"]["displayName"], "Studio");
        // No attendees written when not notifying.
        assert!(json.get("attendees").is_none());
    }

    #[test]
    fn attendees_written_only_when_notifying() {
        let mut new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Review".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 25, 10, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 25, 11, 0, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: vec!["Alice <alice@example.com>".into()],
            send_invitations: true,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let json = serde_json::to_value(new_event_to_body(&new).unwrap()).unwrap();
        assert_eq!(
            json["attendees"][0]["emailAddress"]["address"],
            "alice@example.com"
        );
        assert_eq!(json["attendees"][0]["emailAddress"]["name"], "Alice");
        assert_eq!(json["attendees"][0]["type"], "required");

        // Same attendees, notify OFF → Graph would email them, so we omit.
        new.send_invitations = false;
        let json = serde_json::to_value(new_event_to_body(&new).unwrap()).unwrap();
        assert!(json.get("attendees").is_none());
    }
}

/// Stage 5 of DESIGN-series-time-zone.md: a series' repeat range and its
/// default days are read on the clock its start is written on, and a cut ends
/// on the series' clock.
#[cfg(test)]
mod series_clock_tests {
    use super::*;
    use chrono::{Duration, FixedOffset};

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().expect("an instant")
    }

    fn device(hours: i32) -> FixedOffset {
        FixedOffset::east_opt(hours * 3600).expect("an offset")
    }

    fn series(start: &str, all_day: bool, rrule: &str, tzid: Option<&str>) -> NewEvent {
        let start = at(start);
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Series".into(),
            description: None,
            location: None,
            start,
            end: start
                + if all_day {
                    Duration::days(1)
                } else {
                    Duration::hours(1)
                },
            all_day,
            recurrence: Some(EventRecurrence {
                rrule: rrule.into(),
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
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    /// The body Graph gets for a new series, on a device `hours` from UTC.
    /// Graph requires the range to start on the date of the start; every case
    /// holds that.
    fn written(new: &NewEvent, hours: i32) -> serde_json::Value {
        let json =
            serde_json::to_value(new_event_to_body_in(new, &device(hours)).unwrap()).unwrap();
        let start = json["start"]["dateTime"].as_str().expect("a start");
        assert_eq!(
            json["recurrence"]["range"]["startDate"].as_str(),
            start.get(..10),
            "the range starts on the date of the start"
        );
        json
    }

    /// An existing series cut at an occurrence: what "this and all
    /// following" writes for the old one.
    fn cut(start: &str, rrule: &str, tzid: Option<&str>) -> Event {
        let raw = r#"{
            "id": "ev",
            "start": { "dateTime": "2026-01-01T00:00:00", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-01-01T01:00:00", "timeZone": "UTC" },
            "isAllDay": false
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let mut ev = map_event(entry, "primary").unwrap().unwrap();
        ev.start = at(start);
        ev.end = ev.start + Duration::hours(1);
        ev.recurrence = Some(EventRecurrence {
            rrule: rrule.into(),
            exceptions: Vec::new(),
        });
        ev.tzid = tzid.map(str::to_string);
        ev.end_tzid = ev.tzid.clone();
        ev.truncate_tail_overrides = true;
        ev
    }

    fn end_date(ev: &Event) -> serde_json::Value {
        let json = serde_json::to_value(event_to_body_in(ev, &device(0)).unwrap()).unwrap();
        json["recurrence"]["range"]["endDate"].clone()
    }

    /// Monday 2 November 2026, 00:30 in Berlin, is Sunday 23:30 UTC: the UTC
    /// date started the range on the Sunday and repeated on Sundays.
    #[test]
    fn a_series_after_midnight_east_of_utc_starts_on_its_own_day() {
        let json = written(
            &series(
                "2026-11-01T23:30:00Z",
                false,
                "FREQ=WEEKLY",
                Some("Europe/Berlin"),
            ),
            0,
        );
        assert_eq!(json["start"]["dateTime"], "2026-11-02T00:30:00");
        assert_eq!(json["recurrence"]["range"]["startDate"], "2026-11-02");
        assert_eq!(json["recurrence"]["pattern"]["daysOfWeek"][0], "monday");
    }

    /// Monday 2 November 2026, 20:00 in New York, is Tuesday 01:00 UTC.
    #[test]
    fn an_evening_series_west_of_utc_starts_on_its_own_day() {
        let json = written(
            &series(
                "2026-11-03T01:00:00Z",
                false,
                "FREQ=WEEKLY",
                Some("America/New_York"),
            ),
            0,
        );
        assert_eq!(json["start"]["dateTime"], "2026-11-02T20:00:00");
        assert_eq!(json["recurrence"]["range"]["startDate"], "2026-11-02");
        assert_eq!(json["recurrence"]["pattern"]["daysOfWeek"][0], "monday");
    }

    /// A rule that names its own time again, as other programs write one, is
    /// read on the clock the series is written on.
    #[test]
    fn a_rule_naming_its_own_time_is_the_rule_without_it() {
        // 09:30 in Berlin.
        let new = |rule| series("2026-11-03T08:30:00Z", false, rule, Some("Europe/Berlin"));
        assert_eq!(
            written(&new("FREQ=WEEKLY;BYDAY=TU;BYHOUR=9;BYMINUTE=30"), 0),
            written(&new("FREQ=WEEKLY;BYDAY=TU"), 0)
        );
    }

    /// A rule Graph has no pattern for is refused, naming the part, before
    /// anything is sent: written as the nearest pattern it repeated on other
    /// days ("on the fifth Sunday" as every 29th).
    #[test]
    fn a_rule_without_a_pattern_is_refused() {
        for (rule, part) in [
            ("FREQ=MONTHLY;BYDAY=5SU", "BYDAY=5SU"),
            ("FREQ=MONTHLY;BYMONTHDAY=1,15", "BYMONTHDAY=1,15"),
            ("FREQ=YEARLY;BYDAY=20MO", "YEARLY BYDAY=20MO"),
            ("FREQ=DAILY;BYHOUR=9", "BYHOUR=9"),
        ] {
            let mut event = series("2026-11-29T09:00:00Z", false, rule, Some("Europe/Berlin"));
            let refused = new_event_to_body_in(&event, &Local).unwrap_err();
            assert!(
                matches!(
                    &refused,
                    GraphError::Refused {
                        refusal: cal_core::WriteRefusal::RuleNotStorable,
                        detail,
                    } if detail == part
                ),
                "{rule}: {refused:?}"
            );
            event.recurrence = None;
            assert!(new_event_to_body_in(&event, &Local).is_ok());
        }
    }

    /// 31 December 2026, 20:00 in New York, is 1 January 2027 in UTC: the day
    /// of the month and the month come from the series' own day.
    #[test]
    fn monthly_and_yearly_take_their_day_on_the_series_clock() {
        let start = "2027-01-01T01:00:00Z";
        let json = written(
            &series(start, false, "FREQ=MONTHLY", Some("America/New_York")),
            0,
        );
        assert_eq!(json["recurrence"]["range"]["startDate"], "2026-12-31");
        assert_eq!(json["recurrence"]["pattern"]["dayOfMonth"], 31);

        let json = written(
            &series(start, false, "FREQ=YEARLY", Some("America/New_York")),
            0,
        );
        assert_eq!(json["recurrence"]["pattern"]["month"], 12);
        assert_eq!(json["recurrence"]["pattern"]["dayOfMonth"], 31);
    }

    /// An all-day series writes its days as the device names them (48a) and
    /// no zone (46a), whatever zone it stores: its range starts on that day.
    /// The device's midnight of Monday 2 November two hours east of UTC is
    /// Sunday 22:00 UTC.
    #[test]
    fn an_all_day_series_starts_on_the_device_day() {
        for tzid in [None, Some("Europe/Berlin")] {
            let json = written(
                &series("2026-11-01T22:00:00Z", true, "FREQ=WEEKLY", tzid),
                2,
            );
            assert_eq!(json["start"]["dateTime"], "2026-11-02T00:00:00");
            assert_eq!(json["start"]["timeZone"], "UTC");
            assert_eq!(json["recurrence"]["range"]["startDate"], "2026-11-02");
            assert_eq!(json["recurrence"]["pattern"]["daysOfWeek"][0], "monday");
        }
    }

    /// A timed series without a zone the core knows is written in UTC, and
    /// its range reads the UTC day, as before.
    #[test]
    fn a_series_without_a_zone_stays_on_utc() {
        for tzid in [None, Some("UTC"), Some("Not/AZone")] {
            let json = written(
                &series("2026-11-01T23:30:00Z", false, "FREQ=WEEKLY", tzid),
                2,
            );
            assert_eq!(json["start"]["timeZone"], "UTC");
            assert_eq!(json["recurrence"]["range"]["startDate"], "2026-11-01");
            assert_eq!(json["recurrence"]["pattern"]["daysOfWeek"][0], "sunday");
        }
    }

    /// A zone stored in another case is the zone it names, sent as tzdata
    /// spells it (`cal_core::tzdata_spelling`, review round 1): 23:30 UTC on
    /// Sunday is Monday 00:30 in Berlin (TODO: „Zonennamen in CalDAV und
    /// Microsoft 365 über den Kern auflösen“).
    #[test]
    fn a_zone_in_another_case_writes_its_own_clock() {
        let json = written(
            &series(
                "2026-11-01T23:30:00Z",
                false,
                "FREQ=WEEKLY",
                Some("europe/berlin"),
            ),
            2,
        );
        assert_eq!(json["start"]["timeZone"], "Europe/Berlin");
        assert_eq!(json["start"]["dateTime"], "2026-11-02T00:30:00");
        assert_eq!(json["recurrence"]["range"]["startDate"], "2026-11-02");
        assert_eq!(json["recurrence"]["pattern"]["daysOfWeek"][0], "monday");
    }

    /// A cut at Monday 16 November, 10:00 in Berlin (09:00 UTC), ends the old
    /// series on the Sunday before. The date of the UNTIL, the Monday, kept
    /// the day of the cut in both series.
    #[test]
    fn a_cut_ends_on_the_day_before_on_the_series_clock() {
        let ev = cut(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;UNTIL=20261116T085959Z",
            Some("Europe/Berlin"),
        );
        assert_eq!(end_date(&ev), "2026-11-15");
    }

    /// West of UTC the UNTIL of an evening cut is already the next UTC day:
    /// Monday 16 November, 20:00 in New York, is Tuesday 01:00 UTC. Its date
    /// kept two days twice.
    #[test]
    fn an_evening_cut_west_of_utc_ends_on_the_day_before() {
        let ev = cut(
            "2026-11-03T01:00:00Z",
            "FREQ=DAILY;UNTIL=20261117T005959Z",
            Some("America/New_York"),
        );
        assert_eq!(end_date(&ev), "2026-11-15");
    }

    /// A daily 02:30 series in Berlin cut on 28 March 2027, when the clock
    /// skips from 02:00 to 03:00: that day's occurrence stands at 03:30, past
    /// the gap (01:30 UTC), so the UNTIL a second before it ends on the 27th.
    #[test]
    fn a_cut_on_a_day_the_clock_skips_the_time_ends_the_day_before() {
        let ev = cut(
            "2027-03-20T01:30:00Z",
            "FREQ=DAILY;UNTIL=20270328T012959Z",
            Some("Europe/Berlin"),
        );
        assert_eq!(end_date(&ev), "2027-03-27");
    }

    /// A series without a zone is cut on the days of UTC.
    #[test]
    fn a_cut_without_a_zone_ends_on_the_utc_day_before() {
        let ev = cut(
            "2026-11-02T09:00:00Z",
            "FREQ=WEEKLY;UNTIL=20261116T085959Z",
            None,
        );
        assert_eq!(end_date(&ev), "2026-11-15");
    }

    /// A typed end at the hour the 105a guard reads as a cut (19:00 New York
    /// in winter, 20:00 in summer) keeps its date, in either spelling: the
    /// repeat field's `…T235959Z` (its own date, 140a) and the read-back end
    /// of the day (107b).
    #[test]
    fn a_typed_end_keeps_its_date_at_the_blind_spot() {
        for (start, until, day) in [
            ("2026-11-03T00:00:00Z", "20261110T235959Z", "2026-11-10"),
            ("2026-11-03T00:00:00Z", "20261111T045959Z", "2026-11-10"),
            ("2026-10-20T00:00:00Z", "20261027T235959Z", "2026-10-27"),
            ("2026-10-20T00:00:00Z", "20261028T035959Z", "2026-10-27"),
        ] {
            let mut ev = cut(
                start,
                &format!("FREQ=DAILY;UNTIL={until}"),
                Some("America/New_York"),
            );
            ev.truncate_tail_overrides = false;
            assert_eq!(end_date(&ev), day, "{start} {until}");
        }
    }

    /// The 106a cut before 8 November's 19:00 in New York is two seconds
    /// before it, and ends the series on the 6th.
    #[test]
    fn a_cut_two_seconds_before_the_blind_spot_ends_the_day_before() {
        let ev = cut(
            "2026-11-03T00:00:00Z",
            "FREQ=DAILY;UNTIL=20261107T235958Z",
            Some("America/New_York"),
        );
        assert_eq!(end_date(&ev), "2026-11-06");
    }

    /// A copy of a cut series is a create without the flag: its end is still
    /// the day it reaches on the series' clock, never the UNTIL's UTC date.
    #[test]
    fn a_copy_of_a_cut_series_writes_the_day_before_the_cut() {
        for (start, until, tzid) in [
            ("2026-11-02T09:00:00Z", "20261116T085959Z", "Europe/Berlin"),
            (
                "2026-11-03T01:00:00Z",
                "20261117T005959Z",
                "America/New_York",
            ),
        ] {
            let json = written(
                &series(
                    start,
                    false,
                    &format!("FREQ=DAILY;UNTIL={until}"),
                    Some(tzid),
                ),
                0,
            );
            assert_eq!(
                json["recurrence"]["range"]["endDate"], "2026-11-15",
                "{tzid}"
            );
        }
    }

    /// A master as a POST or PATCH response carries it: daily 19:00 in New
    /// York in winter, ending on 10 November.
    fn created_master() -> EventEntry {
        serde_json::from_str(
            r#"{
                "id": "ev",
                "start": { "dateTime": "2026-11-02T19:00:00", "timeZone": "America/New_York" },
                "end":   { "dateTime": "2026-11-02T20:00:00", "timeZone": "America/New_York" },
                "isAllDay": false,
                "recurrence": {
                    "pattern": { "type": "daily", "interval": 1 },
                    "range": { "type": "endDate", "startDate": "2026-11-02", "endDate": "2026-11-10" }
                }
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn a_create_response_reads_its_end_back_as_sent() {
        let ev = map_event(created_master(), "primary").unwrap().unwrap();
        let rec = ev.recurrence.expect("a master keeps its rule");
        assert_eq!(rec.rrule, "FREQ=DAILY;UNTIL=20261111T045959Z");
        assert_eq!(ev.tzid.as_deref(), Some("America/New_York"));
        assert_eq!(ev.end_tzid.as_deref(), Some("America/New_York"));
    }

    #[test]
    fn an_untouched_update_after_a_read_back_keeps_end_date() {
        let ev = map_event(created_master(), "primary").unwrap().unwrap();
        assert!(!ev.truncate_tail_overrides);
        assert_eq!(end_date(&ev), "2026-11-10");
    }

    fn ending(day: &str) -> RecurrenceObject {
        serde_json::from_value(serde_json::json!({
            "pattern": { "type": "daily", "interval": 1 },
            "range": { "type": "endDate", "startDate": "2026-11-02", "endDate": day }
        }))
        .unwrap()
    }

    /// A zone tzdata does not name (a Windows name) reads on UTC, as the
    /// views read it: the digits stay.
    #[test]
    fn a_windows_zone_name_keeps_the_digits() {
        assert_eq!(
            read_back_rrule(
                &ending("2026-11-10"),
                at("2026-11-03T00:00:00Z"),
                false,
                Some("Eastern Standard Time"),
            )
            .as_deref(),
            Some("FREQ=DAILY;UNTIL=20261110T235959Z")
        );
    }

    /// D7: no exact-case gate. The views read `america/new_york` as New
    /// York, and so does the read-back.
    #[test]
    fn a_lowercase_zone_name_reads_its_end_on_the_zone() {
        assert_eq!(
            read_back_rrule(
                &ending("2026-11-10"),
                at("2026-11-03T00:00:00Z"),
                false,
                Some("america/new_york"),
            )
            .as_deref(),
            Some("FREQ=DAILY;UNTIL=20261111T045959Z")
        );
    }

    #[test]
    fn an_all_day_read_back_keeps_the_digits() {
        assert_eq!(
            read_back_rrule(
                &ending("2026-11-10"),
                at("2026-11-03T00:00:00Z"),
                true,
                None,
            )
            .as_deref(),
            Some("FREQ=DAILY;UNTIL=20261110T235959Z")
        );
    }

    /// An end the user typed keeps its day, and so does an all-day cut, which
    /// already names the day before as a date.
    #[test]
    fn an_end_that_is_no_cut_keeps_its_own_date() {
        let mut ev = cut(
            "2026-11-03T01:00:00Z",
            "FREQ=WEEKLY;UNTIL=20261130T235959Z",
            Some("America/New_York"),
        );
        ev.truncate_tail_overrides = false;
        assert_eq!(end_date(&ev), "2026-11-30");

        let mut ev = cut("2026-11-02T00:00:00Z", "FREQ=DAILY;UNTIL=20261115", None);
        ev.all_day = true;
        assert_eq!(end_date(&ev), "2026-11-15");
    }

    /// A wall time a change skips is read, not refused: refused, the whole
    /// appointment fell out of the read (TODO: „Microsoft 365: eine Zeit in
    /// einer Umstellungslücke lässt den ganzen Termin scheitern“). A zone in
    /// another case is still its zone.
    #[test]
    fn a_time_in_a_change_and_a_zone_in_another_case_are_read() {
        let raw = r#"{
            "id": "ev-gap",
            "subject": "Umstellung",
            "start": { "dateTime": "2026-03-29T02:30:00.0000000", "timeZone": "europe/berlin" },
            "end":   { "dateTime": "2026-03-29T03:30:00.0000000", "timeZone": "europe/berlin" },
            "isAllDay": false
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        // 02:30 is skipped; RFC 5545 reads it with the offset from before
        // the change (+01:00).
        assert_eq!(
            ev.start,
            Utc.with_ymd_and_hms(2026, 3, 29, 1, 30, 0).unwrap()
        );
        assert_eq!(ev.end, Utc.with_ymd_and_hms(2026, 3, 29, 1, 30, 0).unwrap());
        // The zone reads in tzdata's spelling, so it goes back out as such.
        assert_eq!(ev.tzid.as_deref(), Some("Europe/Berlin"));
        assert!(graph_zone(false, Some("europe/berlin")).is_some());
    }

    // ---- Each event's zones (DESIGN-event-time-zone.md, step 3c-2) ----

    /// A row as a list gives it: start and end in UTC (no `Prefer` header is
    /// sent), the ids of the zones the event was made in beside them, and
    /// `extra`'s fields over that.
    fn listed(start_id: Option<&str>, end_id: Option<&str>, extra: serde_json::Value) -> Event {
        let mut row = serde_json::json!({
            "id": "ev-zone",
            "subject": "Zone",
            "start": { "dateTime": "2026-05-25T08:00:00.0000000", "timeZone": "UTC" },
            "end":   { "dateTime": "2026-05-25T09:00:00.0000000", "timeZone": "UTC" },
            "isAllDay": false
        });
        if let Some(id) = start_id {
            row["originalStartTimeZone"] = id.into();
        }
        if let Some(id) = end_id {
            row["originalEndTimeZone"] = id.into();
        }
        for (key, value) in extra.as_object().expect("fields") {
            row[key] = value.clone();
        }
        let entry: EventEntry = serde_json::from_value(row).unwrap();
        map_event(entry, "primary").unwrap().unwrap()
    }

    fn zones(ev: &Event) -> (Option<&str>, Option<&str>) {
        (ev.tzid.as_deref(), ev.end_tzid.as_deref())
    }

    fn listed_zones(
        start_id: Option<&str>,
        end_id: Option<&str>,
    ) -> (Option<String>, Option<String>) {
        let ev = listed(start_id, end_id, serde_json::json!({}));
        (ev.tzid, ev.end_tzid)
    }

    fn named(start: &str, end: &str) -> (Option<String>, Option<String>) {
        (Some(start.into()), Some(end.into()))
    }

    const NONE: (Option<String>, Option<String>) = (None, None);

    #[test]
    fn a_windows_original_zone_reads_as_its_zone() {
        let ev = listed(
            Some("W. Europe Standard Time"),
            Some("W. Europe Standard Time"),
            serde_json::json!({}),
        );
        assert_eq!(zones(&ev), (Some("Europe/Berlin"), Some("Europe/Berlin")));
        // The times still come from start and end.
        assert_eq!(ev.start, at("2026-05-25T08:00:00Z"));
        assert_eq!(ev.end, at("2026-05-25T09:00:00Z"));
    }

    #[test]
    fn a_flight_reads_two_zones() {
        assert_eq!(
            listed_zones(
                Some("W. Europe Standard Time"),
                Some("Eastern Standard Time")
            ),
            named("Europe/Berlin", "America/New_York")
        );
    }

    /// 43b: the end marker says the event was made without a zone, whatever
    /// its start names; in any case and padded.
    #[test]
    fn a_zone_made_without_one_reads_none() {
        assert_eq!(
            listed_zones(
                Some("Greenwich Standard Time"),
                Some("tzone://Microsoft/Utc")
            ),
            NONE
        );
        assert_eq!(
            listed_zones(
                Some("W. Europe Standard Time"),
                Some(" TZONE://microsoft/utc ")
            ),
            NONE
        );
    }

    /// UTC is no zone, and a zone defined in full is none either: Graph
    /// sends no definition beside it.
    #[test]
    fn custom_and_utc_ids_read_none() {
        for (start, end) in [
            ("UTC", "UTC"),
            ("Etc/UTC", "Etc/UTC"),
            ("", ""),
            ("tzone://Microsoft/Custom", "tzone://Microsoft/Custom"),
            ("Customized Time Zone", "Customized Time Zone"),
        ] {
            assert_eq!(listed_zones(Some(start), Some(end)), NONE, "{start:?}");
        }
        assert_eq!(
            listed_zones(
                Some("tzone://Microsoft/Custom"),
                Some("W. Europe Standard Time")
            ),
            (None, Some("Europe/Berlin".into()))
        );
    }

    /// The original ids are read as a pair: a missing or blank original end
    /// has the start's zone, never the UTC of the row's `end`.
    #[test]
    fn the_original_pair_is_never_mixed() {
        let berlin = named("Europe/Berlin", "Europe/Berlin");
        assert_eq!(listed_zones(Some("W. Europe Standard Time"), None), berlin);
        assert_eq!(
            listed_zones(Some("W. Europe Standard Time"), Some("")),
            berlin
        );
        assert_eq!(
            listed_zones(Some("W. Europe Standard Time"), Some("  ")),
            berlin
        );
        // Without an original start, the row's own pair is read: here UTC.
        assert_eq!(listed_zones(None, Some("W. Europe Standard Time")), NONE);
    }

    /// Names come in tzdata's canonical spelling, a Windows id's and a
    /// tzdata name's alike.
    #[test]
    fn an_iana_original_reads_canonical() {
        assert_eq!(
            listed_zones(Some("Asia/Calcutta"), Some("asia/calcutta")),
            named("Asia/Kolkata", "Asia/Kolkata")
        );
        assert_eq!(
            listed_zones(Some("UTC-11"), Some("UTC-11")),
            named("Etc/GMT+11", "Etc/GMT+11")
        );
    }

    /// F1: an occurrence or exception of a series carries no zone until the
    /// adapter reads series heads, whatever it names; a single does.
    #[test]
    fn occurrences_and_exceptions_read_no_zone() {
        let berlin = |extra: serde_json::Value| {
            let ev = listed(
                Some("W. Europe Standard Time"),
                Some("W. Europe Standard Time"),
                extra,
            );
            (ev.tzid, ev.end_tzid)
        };
        assert_eq!(berlin(serde_json::json!({ "type": "occurrence" })), NONE);
        assert_eq!(berlin(serde_json::json!({ "type": "exception" })), NONE);
        assert_eq!(berlin(serde_json::json!({ "seriesMasterId": "m1" })), NONE);
        assert_eq!(
            berlin(serde_json::json!({ "type": "singleInstance" })),
            named("Europe/Berlin", "Europe/Berlin")
        );
        assert_eq!(
            berlin(serde_json::json!({ "seriesMasterId": " " })),
            named("Europe/Berlin", "Europe/Berlin")
        );
    }

    /// H4: the rows whose zones the reader drops for a series it does not
    /// read are marked, so the editors show their zones read-only; a single,
    /// a row naming no series and a blank series id are not.
    #[test]
    fn occurrences_and_exceptions_are_marked_zones_read_only() {
        let marked = |extra: serde_json::Value| {
            listed(
                Some("W. Europe Standard Time"),
                Some("W. Europe Standard Time"),
                extra,
            )
            .zones_read_only
        };
        assert!(marked(serde_json::json!({ "type": "occurrence" })));
        assert!(marked(serde_json::json!({ "type": "exception" })));
        assert!(marked(serde_json::json!({ "seriesMasterId": "m1" })));
        assert!(!marked(serde_json::json!({ "type": "singleInstance" })));
        assert!(!marked(serde_json::json!({})));
        assert!(!marked(serde_json::json!({ "seriesMasterId": " " })));
    }

    #[test]
    fn an_all_day_row_reads_no_zone() {
        let ev = listed(
            Some("W. Europe Standard Time"),
            Some("W. Europe Standard Time"),
            serde_json::json!({
                "isAllDay": true,
                "start": { "dateTime": "2026-05-25T00:00:00.0000000", "timeZone": "W. Europe Standard Time" },
                "end":   { "dateTime": "2026-05-26T00:00:00.0000000", "timeZone": "W. Europe Standard Time" }
            }),
        );
        assert!(ev.all_day);
        assert_eq!(zones(&ev), (None, None));
        assert!(!ev.zones_read_only, "a single all-day row is its own");
    }

    /// An all-day occurrence is marked too: saved with times later, it is
    /// still an occurrence of a series the reader does not hold (H4).
    #[test]
    fn an_all_day_occurrence_is_marked_zones_read_only() {
        let ev = listed(
            Some("W. Europe Standard Time"),
            Some("W. Europe Standard Time"),
            serde_json::json!({
                "isAllDay": true,
                "type": "occurrence",
                "seriesMasterId": "m1",
                "start": { "dateTime": "2026-05-25T00:00:00.0000000", "timeZone": "W. Europe Standard Time" },
                "end":   { "dateTime": "2026-05-26T00:00:00.0000000", "timeZone": "W. Europe Standard Time" }
            }),
        );
        assert!(ev.all_day);
        assert_eq!(zones(&ev), (None, None));
        assert!(ev.zones_read_only);
    }

    /// A master as a POST or PATCH answer may carry it, in a Windows id: its
    /// end is read on that zone's clock, as for a tzdata name.
    #[test]
    fn a_master_on_a_windows_zone_reads_its_end_on_that_clock() {
        let raw = r#"{
            "id": "ev",
            "type": "seriesMaster",
            "start": { "dateTime": "2026-11-02T19:00:00.0000000", "timeZone": "Eastern Standard Time" },
            "end":   { "dateTime": "2026-11-02T20:00:00.0000000", "timeZone": "Eastern Standard Time" },
            "originalStartTimeZone": "Eastern Standard Time",
            "originalEndTimeZone": "Eastern Standard Time",
            "isAllDay": false,
            "recurrence": {
                "pattern": { "type": "daily", "interval": 1 },
                "range": { "type": "endDate", "startDate": "2026-11-02", "endDate": "2026-11-10" }
            }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.start, at("2026-11-03T00:00:00Z"));
        assert_eq!(
            zones(&ev),
            (Some("America/New_York"), Some("America/New_York"))
        );
        assert!(!ev.zones_read_only, "a series' zones are its own");
        assert_eq!(
            ev.recurrence.expect("a master keeps its rule").rrule,
            "FREQ=DAILY;UNTIL=20261111T045959Z"
        );
    }

    /// An id no rule reads is no zone; the row is read all the same, since
    /// one row that fails stops the whole read.
    #[test]
    fn an_unreadable_original_zone_never_fails_the_read() {
        for (start, end) in [
            ("Not/AZone", "Not/AZone"),
            ("Mars Standard Time", ""),
            ("\u{0}", "tzone://Microsoft/Other"),
        ] {
            let row = serde_json::json!({
                "id": "ev",
                "start": { "dateTime": "2026-05-25T08:00:00", "timeZone": "UTC" },
                "end":   { "dateTime": "2026-05-25T09:00:00", "timeZone": "UTC" },
                "originalStartTimeZone": start,
                "originalEndTimeZone": end,
                "isAllDay": false
            });
            let entry: EventEntry = serde_json::from_value(row).unwrap();
            let ev = map_event(entry, "primary")
                .expect("read")
                .expect("an event");
            assert_eq!(zones(&ev), (None, None), "{start:?}");
        }
    }

    /// An answer that names a Windows id in `start` or `end` is read: the
    /// write landed, and a failure here would make a retry write it twice.
    #[test]
    fn an_echo_in_a_windows_zone_is_read() {
        let time = |date_time: &str, zone: &str| GraphDateTime {
            date_time: date_time.into(),
            time_zone: zone.into(),
        };
        assert_eq!(
            time("2026-05-25T12:00:00.0000000", "W. Europe Standard Time")
                .to_utc()
                .unwrap(),
            at("2026-05-25T10:00:00Z")
        );
        assert_eq!(
            time("2026-05-25T12:00:00", "UTC-08").to_utc().unwrap(),
            at("2026-05-25T20:00:00Z")
        );
        assert_eq!(
            time("2026-05-25T12:00:00", "Greenwich Standard Time")
                .to_utc()
                .unwrap(),
            at("2026-05-25T12:00:00Z")
        );
        // A padded UTC id is read by the shared rule, as UTC.
        assert_eq!(
            time("2026-05-25T12:00:00", " UTC ").to_utc().unwrap(),
            at("2026-05-25T12:00:00Z")
        );
        assert!(time("2026-05-25T12:00:00", "Not/AZone").to_utc().is_err());
    }

    /// A single with times, `start` to `end` in the given zones.
    fn single(
        start: &str,
        end: &str,
        start_zone: Option<&str>,
        end_zone: Option<&str>,
    ) -> NewEvent {
        let mut new = series(start, false, "FREQ=DAILY", None);
        new.recurrence = None;
        new.end = at(end);
        new.tzid = start_zone.map(str::to_string);
        new.end_tzid = end_zone.map(str::to_string);
        new
    }

    /// The same single as an event already stored.
    fn stored(new: &NewEvent) -> Event {
        let mut ev = listed(None, None, serde_json::json!({}));
        ev.start = new.start;
        ev.end = new.end;
        ev.all_day = new.all_day;
        ev.recurrence = new.recurrence.clone();
        ev.tzid = new.tzid.clone();
        ev.end_tzid = new.end_tzid.clone();
        ev
    }

    /// Both bodies Graph may get for `new`, on a device at UTC: a create's
    /// and an update's.
    fn bodies(new: &NewEvent) -> [serde_json::Value; 2] {
        [
            serde_json::to_value(new_event_to_body_in(new, &device(0)).unwrap()).unwrap(),
            serde_json::to_value(event_to_body_in(&stored(new), &device(0)).unwrap()).unwrap(),
        ]
    }

    fn edge(json: &serde_json::Value, side: &str) -> (String, String) {
        (
            json[side]["dateTime"].as_str().expect("a time").to_string(),
            json[side]["timeZone"].as_str().expect("a zone").to_string(),
        )
    }

    fn wall(date_time: &str, zone: &str) -> (String, String) {
        (date_time.to_string(), zone.to_string())
    }

    #[test]
    fn a_single_writes_each_wall_clock_in_its_own_zone() {
        let flight = single(
            "2026-06-05T08:00:00Z",
            "2026-06-05T16:00:00Z",
            Some("Europe/Berlin"),
            Some("America/New_York"),
        );
        for json in bodies(&flight) {
            assert_eq!(
                edge(&json, "start"),
                wall("2026-06-05T10:00:00", "Europe/Berlin")
            );
            assert_eq!(
                edge(&json, "end"),
                wall("2026-06-05T12:00:00", "America/New_York")
            );
        }
    }

    #[test]
    fn a_single_without_zones_writes_utc() {
        for json in bodies(&single(
            "2026-06-05T08:00:00Z",
            "2026-06-05T09:00:00Z",
            None,
            None,
        )) {
            assert_eq!(edge(&json, "start"), wall("2026-06-05T08:00:00", "UTC"));
            assert_eq!(edge(&json, "end"), wall("2026-06-05T09:00:00", "UTC"));
        }
    }

    #[test]
    fn one_edge_zoned_writes_the_other_in_utc() {
        let start_only = single(
            "2026-06-05T08:00:00Z",
            "2026-06-05T16:00:00Z",
            Some("Europe/Berlin"),
            None,
        );
        for json in bodies(&start_only) {
            assert_eq!(
                edge(&json, "start"),
                wall("2026-06-05T10:00:00", "Europe/Berlin")
            );
            assert_eq!(edge(&json, "end"), wall("2026-06-05T16:00:00", "UTC"));
        }
        let end_only = single(
            "2026-06-05T08:00:00Z",
            "2026-06-05T16:00:00Z",
            None,
            Some("America/New_York"),
        );
        for json in bodies(&end_only) {
            assert_eq!(edge(&json, "start"), wall("2026-06-05T08:00:00", "UTC"));
            assert_eq!(
                edge(&json, "end"),
                wall("2026-06-05T12:00:00", "America/New_York")
            );
        }
    }

    /// F3: a zone Graph cannot be given goes out in UTC, the instant kept.
    #[test]
    fn a_zone_graph_cannot_be_given_goes_out_in_utc() {
        let unknown = single(
            "2026-06-05T08:00:00Z",
            "2026-06-05T09:00:00Z",
            Some("Customized Time Zone"),
            Some("Not/AZone"),
        );
        for json in bodies(&unknown) {
            assert_eq!(edge(&json, "start"), wall("2026-06-05T08:00:00", "UTC"));
            assert_eq!(edge(&json, "end"), wall("2026-06-05T09:00:00", "UTC"));
        }
    }

    /// Berlin shows 02:00 to 03:00 twice on 25 October 2026 (00:00 to 02:00
    /// UTC). A wall time there names two instants, and which one Exchange
    /// reads is not measured, so that edge goes out in UTC; the other keeps
    /// its zone.
    #[test]
    fn an_edge_in_the_repeated_hour_goes_out_in_utc() {
        let berlin = Some("Europe/Berlin");
        let first_pass = single(
            "2026-10-25T00:30:00Z",
            "2026-10-25T03:00:00Z",
            berlin,
            berlin,
        );
        for json in bodies(&first_pass) {
            assert_eq!(edge(&json, "start"), wall("2026-10-25T00:30:00", "UTC"));
            assert_eq!(
                edge(&json, "end"),
                wall("2026-10-25T04:00:00", "Europe/Berlin")
            );
        }
        let second_pass = single(
            "2026-10-24T22:00:00Z",
            "2026-10-25T01:30:00Z",
            berlin,
            berlin,
        );
        for json in bodies(&second_pass) {
            assert_eq!(
                edge(&json, "start"),
                wall("2026-10-25T00:00:00", "Europe/Berlin")
            );
            assert_eq!(edge(&json, "end"), wall("2026-10-25T01:30:00", "UTC"));
        }
    }

    /// A series keeps its zone there: its start is the clock it repeats on.
    #[test]
    fn a_series_start_in_the_repeated_hour_keeps_its_zone() {
        let json = written(
            &series(
                "2026-10-25T00:30:00Z",
                false,
                "FREQ=DAILY",
                Some("Europe/Berlin"),
            ),
            0,
        );
        assert_eq!(
            edge(&json, "start"),
            wall("2026-10-25T02:30:00", "Europe/Berlin")
        );
    }

    /// The range starts on the day the start is written on, in the start's
    /// zone, whatever zone the end has.
    #[test]
    fn a_series_range_starts_on_the_starts_day() {
        let mut new = series(
            "2026-11-01T23:30:00Z",
            false,
            "FREQ=WEEKLY",
            Some("Europe/Berlin"),
        );
        new.end_tzid = Some("Europe/London".into());
        let json = written(&new, 0);
        assert_eq!(
            edge(&json, "start"),
            wall("2026-11-02T00:30:00", "Europe/Berlin")
        );
        assert_eq!(
            edge(&json, "end"),
            wall("2026-11-02T00:30:00", "Europe/London")
        );
        assert_eq!(json["recurrence"]["range"]["startDate"], "2026-11-02");
    }

    /// F2: a series made single keeps its zones.
    #[test]
    fn a_series_made_single_keeps_its_zones() {
        let mut ev = stored(&single(
            "2026-06-05T08:00:00Z",
            "2026-06-05T09:00:00Z",
            Some("Europe/Berlin"),
            Some("Europe/Berlin"),
        ));
        ev.clear_recurrence = true;
        let json = serde_json::to_value(event_to_body_in(&ev, &device(0)).unwrap()).unwrap();
        // `null` itself, Graph's delete value: a missing key keeps the pattern.
        assert_eq!(
            json.get("recurrence"),
            Some(&serde_json::Value::Null),
            "{json}"
        );
        assert_eq!(
            edge(&json, "start"),
            wall("2026-06-05T10:00:00", "Europe/Berlin")
        );
        assert_eq!(
            edge(&json, "end"),
            wall("2026-06-05T11:00:00", "Europe/Berlin")
        );
    }

    /// 46a: an all-day single hands Graph no zone, whatever it stores.
    #[test]
    fn an_all_day_single_with_a_zone_writes_utc_midnights() {
        let mut day = single(
            "2026-06-05T00:00:00Z",
            "2026-06-06T00:00:00Z",
            Some("Europe/Berlin"),
            Some("Europe/Berlin"),
        );
        day.all_day = true;
        for json in bodies(&day) {
            assert_eq!(edge(&json, "start"), wall("2026-06-05T00:00:00", "UTC"));
            assert_eq!(edge(&json, "end"), wall("2026-06-06T00:00:00", "UTC"));
        }
    }

    /// What was read in a Windows id goes back out in tzdata's name, at the
    /// same wall time.
    #[test]
    fn a_read_zone_is_written_back_as_tzdata_spells_it() {
        let ev = listed(
            Some("W. Europe Standard Time"),
            Some("W. Europe Standard Time"),
            serde_json::json!({}),
        );
        let json = serde_json::to_value(event_to_body_in(&ev, &device(0)).unwrap()).unwrap();
        assert_eq!(
            edge(&json, "start"),
            wall("2026-05-25T10:00:00", "Europe/Berlin")
        );
        assert_eq!(
            edge(&json, "end"),
            wall("2026-05-25T11:00:00", "Europe/Berlin")
        );
    }
}
