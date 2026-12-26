//! The Webex Meetings endpoints, and the two ways Aperio can give an event a
//! join link.
//!
//! **A meeting per event** is the default: `POST /meetings` mints its own link,
//! password and dial-in details for that one event, and deleting the event can
//! delete the meeting. It needs `meeting:schedules_write`, and Webex caps
//! regular users at 100 creations per 24 hours.
//!
//! **The Personal Meeting Room** is the alternative: one permanent link the
//! account already owns, read with `meeting:preferences_read`. No creation, no
//! cap, no lifecycle, and no write scope — which also makes it the mode most
//! likely to work on an account whose licence cannot schedule at all. Every
//! event then shares the same room, which is the trade.
//!
//! Both produce a [`Meeting`]; the personal room simply has no start or end,
//! the case `vc_core` already describes as "instant / always-on".

use cal_core::WriteRefusal;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use vc_core::{
    JoinDetail, JoinDetailKind, Meeting, MeetingChange, MeetingId, MeetingInvitee, NewMeeting,
    OccurrenceApart, Repeats, VcError, VcResult,
};

use crate::api::{wire_time, ApiState};
use crate::recurrence;

/// Webex refuses a meeting shorter than this.
const MIN_DURATION: Duration = Duration::minutes(10);
/// …or longer than this.
const MAX_DURATION: Duration = Duration::seconds(23 * 3600 + 59 * 60);
/// What a meeting gets when the caller names no window at all.
const DEFAULT_DURATION: Duration = Duration::hours(1);
/// Head room between "now" and the earliest start Webex will accept.
///
/// Webex refuses a meeting that starts in the past, and by the time it reads
/// the clock the request has already spent a token refresh and a round trip —
/// so "now" is not far enough, and an ordinarily-skewed client clock makes it
/// worse.
const START_FLOOR: Duration = Duration::minutes(1);
/// Webex caps a meeting title at 128 characters and answers 400 above it.
const MAX_TITLE: usize = 128;
/// …and an agenda at 1300.
const MAX_AGENDA: usize = 1300;
/// …and one integration tag at 64.
const MAX_TAG: usize = 64;

// ── wire types ───────────────────────────────────────────────────────────

/// One address in `CreateMeetingBody::invitees`.
#[derive(Debug, Serialize)]
struct InviteeBody<'a> {
    email: &'a str,
}

#[derive(Debug, Serialize)]
struct CreateMeetingBody<'a> {
    title: &'a str,
    start: String,
    end: String,
    /// Webex wants a zone name alongside the instants. Everything Aperio holds
    /// is UTC, so it says so rather than guessing the user's. A series names the zone
    /// it repeats on: on the clock of UTC it would move with every change to summer time.
    timezone: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    recurrence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agenda: Option<&'a str>,
    #[serde(rename = "siteUrl", skip_serializing_if = "Option::is_none")]
    site_url: Option<&'a str>,
    /// Aperio sends its own invitations through the calendar event. Letting
    /// Webex also email everyone would put TWO invitations in each attendee's
    /// mailbox, each with its own iCalendar attachment, and a duplicate entry
    /// in their calendar. Default is `true` on Webex's side, so this is not
    /// optional politeness — it is the difference between one invite and two.
    #[serde(rename = "sendEmail")]
    send_email: bool,
    /// Aperio's own id for the event this meeting belongs to. Webex hands it
    /// back on read and can filter by it, which makes it a durable back
    /// reference: a meeting whose stored id was lost can still be found.
    #[serde(rename = "integrationTags", skip_serializing_if = "Vec::is_empty")]
    integration_tags: Vec<String>,
    /// Who Webex should consider invited. Omitted entirely when the event has
    /// no attendees, so a solo meeting sends no address anywhere.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    invitees: Vec<InviteeBody<'a>>,
}

/// What a `PATCH` sends. Everything it leaves out stays at Webex as it is.
#[derive(Debug, Serialize)]
struct UpdateMeetingBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(flatten)]
    window: Option<WindowBody>,
    /// Always said, for the reason [`CreateMeetingBody::send_email`] is: Webex mails
    /// everybody when it is left out.
    #[serde(rename = "sendEmail")]
    send_email: bool,
}

/// Both ends and their zone, which go together or not at all.
#[derive(Debug, Serialize)]
struct WindowBody {
    start: String,
    end: String,
    timezone: String,
    /// `null` makes a series a single meeting.
    #[serde(skip_serializing_if = "Option::is_none")]
    recurrence: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
pub struct MeetingResponse {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(rename = "webLink", default)]
    pub web_link: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(rename = "meetingNumber", default)]
    pub meeting_number: Option<String>,
    #[serde(rename = "sipAddress", default)]
    pub sip_address: Option<String>,
    /// The password a PHONE or a video system can actually take.
    ///
    /// Webex issues two. `password` is alphanumeric (`Tmv36kRq3vJ`) and cannot
    /// be entered on a keypad at all; this one is the numeric twin Cisco's own
    /// invitation prints beside it as "(98476838 from phones and video
    /// systems)". Writing only the first is the difference between a dial-in
    /// that works and one that silently cannot.
    #[serde(rename = "phoneAndVideoSystemPassword", default)]
    pub phone_password: Option<String>,
    /// Dial-in numbers and the code that goes with them. Present on the create
    /// response as well as on a read, so a meeting carries its phone details
    /// from the moment it exists.
    #[serde(default)]
    pub telephony: Option<TelephonyResponse>,
    #[serde(default)]
    pub start: Option<DateTime<Utc>>,
    #[serde(default)]
    pub end: Option<DateTime<Utc>>,
}

/// Webex's `telephony` object.
#[derive(Debug, Clone, Deserialize)]
pub struct TelephonyResponse {
    /// The code a caller enters after dialling in. Usually the meeting number
    /// without its spaces, but Webex is the authority on that, not us.
    #[serde(rename = "accessCode", default)]
    pub access_code: Option<String>,
    #[serde(rename = "callInNumbers", default)]
    pub call_in_numbers: Vec<CallInNumber>,
    /// HATEOAS links, of which exactly one matters: `globalCallinNumbers`.
    /// The sub-resource it points at is NOT a documented endpoint, and Cisco's
    /// own two examples disagree on the href prefix — so the href is treated
    /// as opaque and never reconstructed.
    #[serde(default)]
    pub links: Vec<TelephonyLink>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CallInNumber {
    /// Webex's own description of the number — "US Toll", "Call-in toll-free
    /// number (US/Canada)". It is DATA, not a label: Webex does not localise
    /// it, so it stays on the value side of the line while the adapter's own
    /// catalogue supplies the label.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "callInNumber", default)]
    pub number: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TelephonyLink {
    #[serde(default)]
    pub rel: Option<String>,
    #[serde(default)]
    pub href: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SitesResponse {
    #[serde(default)]
    sites: Vec<Site>,
}

#[derive(Debug, Deserialize)]
struct Site {
    #[serde(rename = "siteUrl")]
    site_url: String,
    #[serde(default)]
    default: bool,
}

/// One page of `GET /meetings`.
#[derive(Debug, Deserialize)]
struct MeetingListResponse {
    #[serde(default)]
    items: Vec<MeetingResponse>,
}

#[derive(Debug, Deserialize)]
struct PersonalRoomResponse {
    #[serde(rename = "personalMeetingRoomLink", default)]
    link: Option<String>,
    /// Webex calls this `topic` on the preferences object even though the
    /// Meetings object calls the same thing `title`. Reading it as `title`
    /// deserialises silently to `None` on every call, so the room's real name —
    /// usually the host's, which is what an attendee recognises — never
    /// arrives.
    #[serde(default)]
    topic: Option<String>,
    /// An attendee join code, if a site variant ever returns one.
    ///
    /// Deliberately NOT falling back to `hostPin`, which this endpoint does
    /// return: the host PIN claims HOST of the room and starts it from a phone.
    /// `Meeting.password` is attendee-facing — the host renders it beside the
    /// join link in an event that syncs to every attendee — so putting the PIN
    /// there would hand every invitee the ability to take over the room.
    #[serde(default)]
    password: Option<String>,
    #[serde(rename = "sipAddress", default)]
    sip_address: Option<String>,
}

// ── operations ───────────────────────────────────────────────────────────

/// The account's default Meetings site, refusing an account that has none.
///
/// `GET /meetingPreferences/sites`: a Webex account without a Meetings site is
/// a perfectly valid Webex account that cannot schedule anything, and the
/// refusal says so in words instead of letting the create fail on Webex's
/// terms. It needs only the read scope. `WebexAdapter::site_url` resolves it
/// once, at the first create on an account that is neither set to the
/// personal room nor configured with a site, even when that create's own
/// spec asks for the personal room (the site is resolved before the spec is
/// read); `create_meeting` then targets the site.
pub async fn default_site(state: &ApiState) -> VcResult<Option<String>> {
    let sites: SitesResponse = state.get_json("/meetingPreferences/sites").await?;
    if sites.sites.is_empty() {
        return Err(VcError::Unsupported(
            "This Webex account has no meeting site, so it cannot host meetings. That usually \
             means the account has no Webex Meetings subscription — ask whoever administers \
             your Webex organisation."
                .into(),
        ));
    }
    let default = sites
        .sites
        .iter()
        .find(|s| s.default)
        .or_else(|| sites.sites.first())
        .map(|s| s.site_url.clone());
    info!(
        sites = sites.sites.len(),
        default = default.as_deref().unwrap_or("(none)"),
        "Webex meeting site resolved"
    );
    Ok(default)
}

/// Create a meeting for `spec`, or hand back the personal room when that mode
/// is on.
pub async fn create_meeting(
    state: &ApiState,
    spec: &NewMeeting,
    site_url: Option<&str>,
    use_personal_room: bool,
    send_webex_emails: bool,
    event_tag: Option<&str>,
) -> VcResult<Meeting> {
    // The request decides; the account setting is only the fallback for a
    // caller that expresses no preference. A meeting is one or the other, and
    // that is not something a setup checkbox can know in advance.
    if use_personal_room || spec.use_personal_room {
        return personal_room(state).await;
    }
    if spec.title.trim().is_empty() {
        return Err(VcError::InvalidInput(
            "a Webex meeting needs a title".into(),
        ));
    }
    let title = clamp(spec.title.trim(), MAX_TITLE, "title");
    let agenda = spec
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(|d| clamp(d, MAX_AGENDA, "agenda"));
    let now = Utc::now();
    let (recurrence, (start, end)) = match &spec.repeat {
        // A first date that has begun is not moved: the others would move with it.
        Some(repeat) => (
            Some(recurrence::told(repeat, asked_window(spec, now).0, now)?),
            fit_length(asked_window(spec, now)),
        ),
        None => (None, window_for(spec, now)),
    };

    let body = CreateMeetingBody {
        title: &title,
        start: wire_time(start),
        end: wire_time(end),
        timezone: spec.repeat.as_ref().map_or("UTC", |it| &it.timezone),
        recurrence,
        agenda: agenda.as_deref(),
        site_url,
        // The account setting is a ceiling, not a command: it can switch the
        // provider's mail off entirely, but switching it ON per meeting is the
        // host's call, made from whether the calendar can invite by itself.
        send_email: send_webex_emails || spec.notify_attendees,
        integration_tags: event_tag
            .map(|t| vec![clamp(t, MAX_TAG, "integrationTag")])
            .unwrap_or_default(),
        invitees: spec
            .attendees
            .iter()
            .map(|email| email.trim())
            .filter(|email| !email.is_empty())
            .map(|email| InviteeBody { email })
            .collect(),
    };
    let created: MeetingResponse = state.post_json("/meetings", &body).await?;
    to_meeting(created)
}

/// Re-fetch a meeting. `None` means Webex no longer knows it — deleted on their
/// side, or never ours — which the trait defines as a soft delete.
pub async fn get_meeting(state: &ApiState, id: &MeetingId) -> VcResult<Option<Meeting>> {
    let path = format!("/meetings/{}", urlencode(id));
    match state.get_json_opt::<MeetingResponse>(&path).await? {
        Some(found) => {
            let mut meeting = to_meeting(found)?;
            meeting.invitees = invitees_for(state, &meeting.id).await;
            Ok(Some(meeting))
        }
        None => Ok(None),
    }
}

/// The meeting a join link belongs to.
///
/// `GET /meetings?webLink=…` is Webex's own reverse lookup, and it is the
/// reason the host can manage a meeting it did not create: the link is what
/// travels in a calendar event, the meeting id is not. Webex documents that
/// `webLink` makes `from`, `to`, `meetingType`, `state` and `siteUrl`
/// irrelevant, and that it cannot be combined with `meetingNumber` or `roomId`
/// — so this sends the link and nothing else.
///
/// `None` when Webex knows no meeting for the link, which is the normal answer
/// for a colleague's meeting on a site this account cannot see.
pub async fn resolve_meeting(state: &ApiState, join_url: &str) -> VcResult<Option<Meeting>> {
    let join_url = join_url.trim();
    if join_url.is_empty() {
        return Ok(None);
    }
    let path = format!("/meetings?webLink={}", urlencode(join_url));
    let page: MeetingListResponse = match state.get_json_opt(&path).await? {
        Some(page) => page,
        None => return Ok(None),
    };
    // An array is documented even for a single link. Take the first that
    // converts — a row without a web link is not a joinable meeting and
    // `to_meeting` rejects it.
    for raw in page.items {
        if let Ok(mut meeting) = to_meeting(raw) {
            meeting.invitees = invitees_for(state, &meeting.id).await;
            return Ok(Some(meeting));
        }
    }
    Ok(None)
}

/// The account's scheduled meetings between `start` and `end`.
///
/// What makes a meeting created in Webex's own web UI visible in a calendar at
/// all: it has no calendar entry anywhere, so nothing else would ever surface
/// it.
///
/// Both bounds are always sent. Webex's default when `from` is omitted is
/// "`to` minus seven days", which is a different window than the caller asked
/// for and would silently under-report.
///
/// One entry per occurrence (`meetingType=scheduledMeeting`), each with the
/// time Webex gives it in the series' own zone. Without the type Webex answers
/// with the series (`meetingSeries` is its default): ONE entry per series, the
/// next occurrence only — a weekly meeting showed once, the one of this
/// morning vanished — and at a time that did not follow the series' zone:
/// after the change to winter time a series begun in summer stood an hour
/// off (Toni, 2026-11-06). A single meeting is a series of one, with one
/// occurrence.
///
/// Paging follows the `Link` header (RFC 5988), which Webex uses across its
/// API. The page count is bounded — a runaway `next` chain would otherwise turn
/// one calendar scroll into an unbounded walk, and a plugin call has no
/// cancellation.
pub async fn list_meetings(
    state: &ApiState,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> VcResult<Vec<Meeting>> {
    if end < start {
        return Err(VcError::InvalidInput(
            "the end of the window is before its start".into(),
        ));
    }
    let mut path = format!(
        "/meetings?meetingType=scheduledMeeting&from={}&to={}&max={MAX_PER_PAGE}",
        urlencode(&wire_time(start)),
        urlencode(&wire_time(end)),
    );
    let mut out = Vec::new();
    for _ in 0..MAX_PAGES {
        let (page, next): (MeetingListResponse, Option<String>) =
            state.get_json_paged(&path).await?;
        // A row Webex returns that carries no join link is not something a user
        // can be sent to, so it is dropped rather than surfaced as an event
        // that does nothing when activated.
        out.extend(
            page.items
                .into_iter()
                .filter_map(|raw| to_meeting(raw).ok()),
        );
        match next {
            Some(next) => path = next,
            None => return Ok(out),
        }
    }
    // Stopping is better than walking forever, but saying nothing about it
    // would make a truncated calendar look like an empty one.
    tracing::warn!(
        pages = MAX_PAGES,
        "stopped paging Webex meetings at the page cap; the window may be incomplete"
    );
    Ok(out)
}

/// Webex's per-page ceiling for meeting listings.
const MAX_PER_PAGE: u32 = 100;
/// How many pages one listing may walk. 100 × 100 meetings is far past any
/// real calendar window; beyond it something is wrong with the cursor.
const MAX_PAGES: usize = 100;

/// Give a meeting the title and time its event has now. Only what differs goes out: when
/// the time of a series changes, Webex drops what was changed about its single meetings.
/// These follow one by one.
pub async fn update_meeting(
    state: &ApiState,
    change: &MeetingChange,
    send_webex_emails: bool,
    now: DateTime<Utc>,
) -> VcResult<()> {
    let title = match change.title.as_deref().map(str::trim) {
        Some("") => {
            return Err(VcError::InvalidInput(
                "a Webex meeting needs a title".into(),
            ))
        }
        title => title.map(|title| clamp(title, MAX_TITLE, "title")),
    };
    let window = match &change.window {
        None => None,
        Some(window) => {
            let asked = (window.start_time, window.end_time);
            let (zone, recurrence, (start, end)) = match &window.repeat {
                Repeats::Once => ("UTC", None, fit(asked.0, asked.1, now)),
                Repeats::NoLonger => ("UTC", Some(None), fit(asked.0, asked.1, now)),
                Repeats::By(repeat) => {
                    let rule = recurrence::told(repeat, window.start_time, now)?;
                    (
                        repeat.timezone.as_str(),
                        Some(Some(rule)),
                        fit_length(asked),
                    )
                }
            };
            Some(WindowBody {
                start: wire_time(start),
                end: wire_time(end),
                timezone: zone.to_owned(),
                recurrence,
            })
        }
    };
    if title.is_some() || window.is_some() {
        let body = UpdateMeetingBody {
            title,
            window,
            send_email: send_webex_emails,
        };
        state
            .patch_json(&format!("/meetings/{}", urlencode(&change.id)), &body)
            .await?;
    }

    let mut refused = None;
    for apart in &change.occurrences {
        match tell_occurrence(state, &change.id, apart, send_webex_emails).await {
            Ok(()) => {}
            // Webex does not know this date, or the user deleted it there.
            Err(VcError::NotFound(why)) => {
                info!(%why, "a single date of a Webex series is not there");
            }
            // One date Webex does not take keeps none of the others from it.
            Err(err) if is_refusal(&err) => {
                refused.get_or_insert(err);
            }
            Err(err) => return Err(err),
        }
    }
    refused.map_or(Ok(()), Err)
}

/// Whether Webex read the request and turned it down for what it says.
fn is_refusal(err: &VcError) -> bool {
    match err {
        VcError::InvalidInput(_) | VcError::Forbidden(_) => true,
        VcError::Provider(err) => err.refusal() == Some(WriteRefusal::ServerRefused),
        _ => false,
    }
}

/// Tell Webex of one date of a series that is different. A date has an id of its own: that
/// of the series, and when the rule has it begin.
async fn tell_occurrence(
    state: &ApiState,
    series: &str,
    apart: &OccurrenceApart,
    send_webex_emails: bool,
) -> VcResult<()> {
    let id = format!("{series}_{}", apart.slot.format("%Y%m%dT%H%M%SZ"));
    let Some(held) = &apart.held else {
        return delete_meeting(state, &id, send_webex_emails).await;
    };
    let (start, end) = fit_length((held.start, held.end));
    // A date without a title keeps the one of its series.
    let title = Some(held.title.trim()).filter(|title| !title.is_empty());
    let body = UpdateMeetingBody {
        title: title.map(|title| clamp(title, MAX_TITLE, "title")),
        window: Some(WindowBody {
            start: wire_time(start),
            end: wire_time(end),
            timezone: "UTC".to_owned(),
            recurrence: None,
        }),
        send_email: send_webex_emails,
    };
    state
        .patch_json(&format!("/meetings/{}", urlencode(&id)), &body)
        .await
}

/// Drop a meeting on Webex's side.
///
/// `sendEmail` is threaded through for the same reason as on create: Webex's
/// default is to email everyone, and a cancellation notice on top of the one
/// Aperio's own event already sent is a second, contradictory message.
pub async fn delete_meeting(
    state: &ApiState,
    id: &MeetingId,
    send_webex_emails: bool,
) -> VcResult<()> {
    let path = format!(
        "/meetings/{}?sendEmail={}",
        urlencode(id),
        if send_webex_emails { "true" } else { "false" }
    );
    state.delete(&path).await
}

/// The account's permanent Personal Meeting Room.
async fn personal_room(state: &ApiState) -> VcResult<Meeting> {
    let room: PersonalRoomResponse = state
        .get_json("/meetingPreferences/personalMeetingRoom")
        .await?;
    let Some(link) = room.link.filter(|l| !l.trim().is_empty()) else {
        return Err(VcError::Unsupported(
            "This Webex account has no Personal Meeting Room link. Switch the account to \
             creating a meeting per event, or ask your Webex administrator to enable the \
             personal room."
                .into(),
        ));
    };
    Ok(Meeting {
        // The personal room has no per-meeting id. Its link IS its identity,
        // and it must never be handed to `delete_meeting` — the id is prefixed
        // so that a stray delete is refused loudly instead of trying to DELETE
        // a path that is not a meeting.
        id: format!("{PERSONAL_ROOM_ID_PREFIX}{link}"),
        join_url: link,
        title: room
            .topic
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "Personal Room".to_string()),
        // No window: the room is always on. `vc_core` documents exactly this
        // case for `start_time` / `end_time` being None.
        start_time: None,
        end_time: None,
        // Only a genuine attendee join code — never the host PIN. See the
        // struct field above for why that distinction is not cosmetic.
        password: room.password.filter(|p| !p.trim().is_empty()),
        // A room has no invitee list — it is a door, not an appointment.
        invitees: Vec::new(),
        // A room is a link and, if the site issues one, a code. It carries no
        // dial-in numbers of its own: Webex's preferences object has no
        // telephony block, and inventing one would be worse than saying so.
        join_details: room
            .sip_address
            .as_deref()
            .map(str::trim)
            .filter(|sip| !sip.is_empty())
            .map(|sip| JoinDetail {
                label_key: Some("join.video".to_string()),
                label: "Join from a video system or application".to_string(),
                value: sip.to_string(),
                kind: JoinDetailKind::Sip,
            })
            .into_iter()
            .collect(),
    })
    .inspect(|_| {
        if let Some(sip) = room.sip_address.as_deref() {
            info!(sip, "personal room resolved");
        }
    })
}

/// Marks an id that is a personal-room link rather than a real meeting id.
pub const PERSONAL_ROOM_ID_PREFIX: &str = "webex-personal-room:";

/// True when this id names the permanent personal room, which has no lifecycle
/// on Webex's side and must not be deleted.
pub fn is_personal_room(id: &str) -> bool {
    id.starts_with(PERSONAL_ROOM_ID_PREFIX)
}

// ── helpers ──────────────────────────────────────────────────────────────

/// Decide the meeting's window from what the caller asked for.
///
/// Webex requires BOTH ends and refuses anything under 10 minutes or over
/// 23 h 59 m, while `NewMeeting` allows either end to be absent and an event
/// can legitimately be five minutes long or all day. Rejecting those would mean
/// "this event cannot have a meeting", which is a worse answer than a window
/// that differs slightly from the event's: the join link is what the user
/// wanted, and the times on the Webex side are advisory — the room does not
/// lock. So the window is clamped, and any adjustment is logged.
fn window_for(spec: &NewMeeting, now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    let (start, end) = asked_window(spec, now);
    fit(start, end, now)
}

/// The window the caller asks for, with what it left out.
fn asked_window(spec: &NewMeeting, now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = spec.start_time.unwrap_or(now);
    (start, spec.end_time.unwrap_or(start + DEFAULT_DURATION))
}

/// The nearest window to the one asked for that Webex takes; see [`window_for`].
fn fit(
    requested_start: DateTime<Utc>,
    requested_end: DateTime<Utc>,
    now: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    // Webex refuses a start that has already passed, which an event routinely
    // has by the time somebody asks it for a link. Move the WHOLE window
    // forward rather than only the start, so the duration the user asked for
    // survives — flooring the start alone would make the span negative and
    // collapse an hour-long event to the ten-minute minimum.
    let floor = now + START_FLOOR;
    let shift = if requested_start < floor {
        floor - requested_start
    } else {
        Duration::zero()
    };
    if shift > Duration::zero() {
        warn!(
            shift_seconds = shift.num_seconds(),
            "the event has already started and Webex refuses a meeting that starts in the              past; the meeting window is moved forward at both ends (the event itself is              unchanged)"
        );
    }
    fit_length((requested_start + shift, requested_end + shift))
}

/// The window with a length Webex takes; see [`window_for`].
fn fit_length((start, end): (DateTime<Utc>, DateTime<Utc>)) -> (DateTime<Utc>, DateTime<Utc>) {
    let requested = end - start;

    if requested < MIN_DURATION {
        warn!(
            requested_seconds = requested.num_seconds(),
            "the event is shorter than Webex's 10-minute minimum; the meeting window is              stretched to fit (the event itself is unchanged)"
        );
        return (start, start + MIN_DURATION);
    }
    if requested > MAX_DURATION {
        warn!(
            requested_seconds = requested.num_seconds(),
            "the event is longer than Webex's 23h59m maximum; the meeting window is              shortened to fit (the event itself is unchanged)"
        );
        return (start, start + MAX_DURATION);
    }
    (start, end)
}

/// Clamp a string Webex caps, rather than letting it 400.
///
/// Same trade as the window: a meeting whose agenda is cut short is a far
/// better answer than no join link at all, and the event itself is untouched
/// either way. One helper for all three caps so they cannot drift apart.
fn clamp(value: &str, max: usize, field: &'static str) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    warn!(
        field,
        max,
        length = value.chars().count(),
        "Webex caps this field; the value sent is shortened (the event itself is unchanged)"
    );
    value.chars().take(max).collect()
}

/// Percent-encode a path segment. Meeting ids are opaque and long, and Webex
/// has been seen to use base64-ish forms, so `/` and `+` must not slip through
/// and reshape the path.
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn to_meeting(raw: MeetingResponse) -> VcResult<Meeting> {
    let Some(join_url) = raw.web_link.clone().filter(|l| !l.trim().is_empty()) else {
        return Err(VcError::Protocol(format!(
            "Webex returned meeting {} without a join link, so there is nothing to join",
            raw.id
        )));
    };
    let join_details = join_details(&raw, &join_url);
    Ok(Meeting {
        id: raw.id,
        join_url,
        title: raw.title.unwrap_or_default(),
        start_time: raw.start,
        end_time: raw.end,
        password: raw.password.filter(|p| !p.trim().is_empty()),
        // Filled by the callers that read ONE meeting; a listing does not, since
        // it would turn one calendar scroll into a request per meeting.
        invitees: Vec::new(),
        join_details,
    })
}

/// Who Webex has invited to `meeting_id`.
///
/// Best effort on purpose. `GET /meetingInvitees` needs a scope the integration
/// may not hold, and reading the invitee list of a meeting one is merely
/// invited to may be refused outright — neither is a reason to fail the meeting
/// read that asked for it. A refusal degrades to an empty list and one log
/// line, because "we could not ask" and "nobody is invited" look the same to a
/// user and only one of them is worth interrupting them about.
async fn invitees_for(state: &ApiState, meeting_id: &MeetingId) -> Vec<MeetingInvitee> {
    let path = format!("/meetingInvitees?meetingId={}", urlencode(meeting_id));
    match state.get_json_opt::<InviteeListResponse>(&path).await {
        Ok(Some(page)) => page
            .items
            .into_iter()
            .filter(|raw| !raw.email.trim().is_empty())
            .map(|raw| MeetingInvitee {
                email: raw.email,
                display_name: raw.display_name.filter(|n| !n.trim().is_empty()),
                co_host: raw.co_host,
            })
            .collect(),
        Ok(None) => Vec::new(),
        Err(err) => {
            tracing::debug!(
                ?err,
                "Webex did not return the invitee list; showing the event's own attendees only"
            );
            Vec::new()
        }
    }
}

/// One page of `GET /meetingInvitees`.
#[derive(Debug, Deserialize)]
struct InviteeListResponse {
    #[serde(default)]
    items: Vec<InviteeResponse>,
}

#[derive(Debug, Deserialize)]
struct InviteeResponse {
    #[serde(default)]
    email: String,
    #[serde(rename = "displayName", default)]
    display_name: Option<String>,
    #[serde(rename = "coHost", default)]
    co_host: bool,
}

/// Everything somebody needs to get into this meeting, in the order Cisco's own
/// invitation presents it.
///
/// The labels are keys into this plugin's catalogue (`plugin.json` → `strings`)
/// with an English verbatim beside each, so the host can render the block in the
/// language the organizer picked and still say something sensible for a language
/// nobody translated. The values are Webex's, verbatim — digit grouping
/// included, because a screen reader chunks digits at whitespace and somebody
/// reading a number aloud needs it grouped the way it is printed.
///
/// Deliberately NOT included: the host key. Cisco removed it from their own
/// invitation templates for security, and a block that travels to every attendee
/// is the last place it belongs.
fn join_details(raw: &MeetingResponse, join_url: &str) -> Vec<JoinDetail> {
    fn detail(key: &str, verbatim: &str, value: &str, kind: JoinDetailKind) -> JoinDetail {
        JoinDetail {
            label_key: Some(key.to_string()),
            label: verbatim.to_string(),
            value: value.trim().to_string(),
            kind,
        }
    }
    fn non_empty(value: Option<&String>) -> Option<&str> {
        value.map(|v| v.trim()).filter(|v| !v.is_empty())
    }

    // The link first: it is the line every client and every reader looks for,
    // and one line that is nothing but a URL is understood in any language.
    let mut out = vec![detail(
        "join.link",
        "Join the meeting",
        join_url,
        JoinDetailKind::Url,
    )];

    if let Some(number) = non_empty(raw.meeting_number.as_ref()) {
        out.push(detail(
            "join.number",
            "Meeting number (access code)",
            number,
            JoinDetailKind::Code,
        ));
    }
    if let Some(password) = non_empty(raw.password.as_ref()) {
        out.push(detail(
            "join.password",
            "Meeting password",
            password,
            JoinDetailKind::Code,
        ));
    }
    // The one a keypad can take. Separate line rather than a parenthesis on the
    // line above, because every line has to survive being read on its own.
    if let Some(phone_password) = non_empty(raw.phone_password.as_ref()) {
        out.push(detail(
            "join.password.phone",
            "Password for phones and video systems",
            phone_password,
            JoinDetailKind::Code,
        ));
    }

    if let Some(telephony) = raw.telephony.as_ref() {
        // One line per number, each naming its own country. Not one line with
        // several numbers on it: the removal path works line by line, and a
        // wrapped value would strand half a block in the event.
        for entry in &telephony.call_in_numbers {
            let Some(number) = non_empty(entry.number.as_ref()) else {
                continue;
            };
            // Webex's own descriptor rides with the value, since Webex does not
            // translate it and pretending otherwise would put an English
            // fragment inside a German label.
            let value = match non_empty(entry.label.as_ref()) {
                Some(descriptor) => format!("{number} ({descriptor})"),
                None => number.to_string(),
            };
            out.push(detail(
                "join.phone",
                "Join by phone",
                &value,
                JoinDetailKind::Tel,
            ));
        }
        if let Some(more) = telephony
            .links
            .iter()
            .find(|l| l.rel.as_deref() == Some("globalCallinNumbers"))
            .and_then(|l| non_empty(l.href.as_ref()))
        {
            // Only when it is a URL somebody can actually open. Webex documents
            // this sub-resource nowhere, and the two examples in its own docs
            // disagree on the prefix, so a relative href is dropped rather than
            // guessed at.
            if more.starts_with("http://") || more.starts_with("https://") {
                out.push(detail(
                    "join.phone.more",
                    "Global call-in numbers",
                    more,
                    JoinDetailKind::Url,
                ));
            }
        }
    }

    if let Some(sip) = non_empty(raw.sip_address.as_ref()) {
        out.push(detail(
            "join.video",
            "Join from a video system or application",
            sip,
            JoinDetailKind::Sip,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn spec(start: Option<DateTime<Utc>>, end: Option<DateTime<Utc>>) -> NewMeeting {
        NewMeeting {
            title: "Weekly".into(),
            start_time: start,
            end_time: end,
            repeat: None,
            description: None,
            use_personal_room: false,
            attendees: Vec::new(),
            notify_attendees: false,
        }
    }

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 7, 28, h, m, 0).unwrap()
    }

    /// A fixed clock, so the window tests stay deterministic instead of
    /// depending on when they happen to run.
    fn early() -> DateTime<Utc> {
        at(8, 0)
    }

    #[test]
    fn a_normal_window_is_passed_through_untouched() {
        let (s, e) = window_for(&spec(Some(at(9, 0)), Some(at(10, 0))), early());
        assert_eq!((s, e), (at(9, 0), at(10, 0)));
    }

    #[test]
    fn a_five_minute_event_still_gets_a_meeting() {
        // Webex refuses under 10 minutes. Refusing to mint a link at all would
        // be a worse answer than a window that runs five minutes past the
        // event — the room does not lock, and the link is what was wanted.
        let (s, e) = window_for(&spec(Some(at(9, 0)), Some(at(9, 5))), early());
        assert_eq!(s, at(9, 0));
        assert_eq!(e - s, MIN_DURATION);
    }

    #[test]
    fn an_all_day_event_is_clamped_rather_than_rejected() {
        let (s, e) = window_for(
            &spec(Some(at(0, 0)), Some(at(0, 0) + Duration::days(3))),
            at(0, 0) - Duration::hours(1),
        );
        assert_eq!(s, at(0, 0));
        assert_eq!(e - s, MAX_DURATION);
    }

    #[test]
    fn a_missing_end_becomes_an_hour() {
        let (s, e) = window_for(&spec(Some(at(9, 0)), None), early());
        assert_eq!(e - s, DEFAULT_DURATION);
    }

    #[test]
    fn an_event_that_already_started_is_moved_forward_whole() {
        // Webex refuses a start in the past, which an event routinely has by
        // the time somebody asks it for a link. Moving only the start would
        // make the span negative and collapse the hour to the 10-minute floor,
        // so the whole window shifts and the duration survives.
        let now = at(9, 15);
        let (s, e) = window_for(&spec(Some(at(9, 0)), Some(at(10, 0))), now);
        assert!(s > now, "the start must be in the future, got {s}");
        assert_eq!(
            e - s,
            Duration::hours(1),
            "the duration must survive the shift"
        );
    }

    #[test]
    fn a_meeting_with_no_start_still_lands_in_the_future() {
        // `now` is stamped before a token refresh and a round trip, so a start
        // of exactly now would already be past by the time Webex reads it.
        let now = at(9, 0);
        let (s, _e) = window_for(&spec(None, None), now);
        assert!(s >= now + START_FLOOR, "needs head room, got {s}");
    }

    #[test]
    fn a_future_event_is_not_moved_at_all() {
        let (s, e) = window_for(&spec(Some(at(15, 0)), Some(at(16, 0))), at(9, 0));
        assert_eq!((s, e), (at(15, 0), at(16, 0)));
    }

    #[test]
    fn the_fields_webex_caps_are_shortened_rather_than_rejected() {
        // Same trade as the window: a shortened agenda beats no join link.
        assert_eq!(
            clamp(&"x".repeat(200), MAX_TITLE, "title").chars().count(),
            128
        );
        assert_eq!(
            clamp(&"y".repeat(2000), MAX_AGENDA, "agenda")
                .chars()
                .count(),
            1300
        );
        assert_eq!(clamp(&"z".repeat(100), MAX_TAG, "tag").chars().count(), 64);
        assert_eq!(clamp("short", MAX_TITLE, "title"), "short");
        // Character-counted, not byte-counted: a description full of umlauts
        // must not be cut mid-character.
        assert_eq!(
            clamp(&"ü".repeat(200), MAX_TITLE, "title").chars().count(),
            128
        );
    }

    #[test]
    fn the_personal_room_never_publishes_the_host_pin() {
        // hostPin claims HOST of the room. Meeting.password is attendee-facing
        // and syncs to every invitee, so putting the PIN there would hand each
        // of them the ability to take the room over.
        let raw: PersonalRoomResponse = serde_json::from_value(serde_json::json!({
            "personalMeetingRoomLink": "https://x.webex.com/meet/toni",
            "topic": "Tonis Raum",
            "hostPin": "1234",
            "sipAddress": "toni@x.webex.com",
        }))
        .expect("personal room");
        assert!(raw.password.is_none(), "no attendee code was returned");
        assert_eq!(raw.topic.as_deref(), Some("Tonis Raum"));
    }

    #[test]
    fn the_personal_room_id_is_recognisable_and_never_a_meeting_id() {
        // Handing a personal-room id to delete_meeting would DELETE a path that
        // is not a meeting; the prefix is what lets the adapter refuse.
        assert!(is_personal_room(&format!(
            "{PERSONAL_ROOM_ID_PREFIX}https://x.webex.com/meet/toni"
        )));
        assert!(!is_personal_room("1234567890abcdef"));
    }

    #[test]
    fn meeting_ids_are_percent_encoded_into_the_path() {
        assert_eq!(urlencode("abc-123_x.y~z"), "abc-123_x.y~z");
        assert_eq!(urlencode("a/b+c"), "a%2Fb%2Bc");
        assert_eq!(urlencode("a b"), "a%20b");
    }

    #[test]
    fn a_meeting_without_a_join_link_is_an_error_not_an_empty_link() {
        // A Meeting whose join_url is "" would render a Join button that goes
        // nowhere, which is worse than saying the create did not work.
        let raw = MeetingResponse {
            id: "m1".into(),
            title: Some("t".into()),
            web_link: None,
            password: None,
            meeting_number: None,
            sip_address: None,
            phone_password: None,
            telephony: None,
            start: None,
            end: None,
        };
        assert!(matches!(to_meeting(raw), Err(VcError::Protocol(_))));
    }

    #[test]
    fn join_details_are_labelled_items_not_one_blob() {
        // A screen reader reads these as separate facts; concatenating them
        // into one string is exactly what this avoids.
        let raw = MeetingResponse {
            id: "m1".into(),
            title: None,
            web_link: Some("https://x/j".into()),
            password: Some("pw".into()),
            meeting_number: Some("123 456".into()),
            sip_address: Some("123@x.webex.com".into()),
            phone_password: Some("98476838".into()),
            telephony: None,
            start: None,
            end: None,
        };
        let details = join_details(&raw, "https://x/j");
        // The link first, then the facts an invitation prints in that order.
        let keys: Vec<&str> = details
            .iter()
            .map(|d| d.label_key.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(
            keys,
            vec![
                "join.link",
                "join.number",
                "join.password",
                "join.password.phone",
                "join.video",
            ]
        );
        // Every line names itself in English even with no catalogue loaded, and
        // carries the kind the host needs to render it.
        assert_eq!(details[0].value, "https://x/j");
        assert_eq!(details[0].kind, JoinDetailKind::Url);
        assert_eq!(details[1].label, "Meeting number (access code)");
        assert_eq!(details[1].value, "123 456");
        assert_eq!(details.last().unwrap().kind, JoinDetailKind::Sip);
    }

    #[test]
    fn the_password_a_phone_can_actually_type_is_its_own_line() {
        // Webex issues two. `password` is alphanumeric and cannot be entered on
        // a keypad; writing only that one is the difference between a dial-in
        // that works and one that silently cannot.
        let raw = MeetingResponse {
            id: "m1".into(),
            title: None,
            web_link: Some("https://x/j".into()),
            password: Some("Tmv36kRq3vJ".into()),
            meeting_number: None,
            sip_address: None,
            phone_password: Some("98476838".into()),
            telephony: None,
            start: None,
            end: None,
        };
        let details = join_details(&raw, "https://x/j");
        let phone = details
            .iter()
            .find(|d| d.label_key.as_deref() == Some("join.password.phone"))
            .expect("the numeric password must reach the block");
        assert_eq!(phone.value, "98476838");
        assert_eq!(phone.kind, JoinDetailKind::Code);
    }

    #[test]
    fn every_dial_in_number_gets_its_own_line_with_its_country_on_it() {
        // One line per number, not one line with several: the removal path
        // works line by line, so a wrapped value would strand half a block in
        // the event. Webex does not localise its own descriptors, so they ride
        // with the value rather than pretending to be labels.
        let raw: MeetingResponse = serde_json::from_str(
            r#"{
                "id": "m1",
                "webLink": "https://x/j",
                "telephony": {
                    "accessCode": "25503113955",
                    "callInNumbers": [
                        {"label": "Germany Toll", "callInNumber": "+49-619-6781-9736",
                         "tollType": "toll"},
                        {"label": "US Toll", "callInNumber": "+1-408-418-9388",
                         "tollType": "toll"}
                    ],
                    "links": [{"rel": "globalCallinNumbers",
                               "href": "https://x.webex.com/globalcallin.php?MTID=m1",
                               "method": "GET"}]
                }
            }"#,
        )
        .unwrap();
        let details = join_details(&raw, "https://x/j");
        let phones: Vec<&str> = details
            .iter()
            .filter(|d| d.kind == JoinDetailKind::Tel)
            .map(|d| d.value.as_str())
            .collect();
        assert_eq!(
            phones,
            vec![
                "+49-619-6781-9736 (Germany Toll)",
                "+1-408-418-9388 (US Toll)"
            ]
        );
        assert!(details
            .iter()
            .any(|d| d.label_key.as_deref() == Some("join.phone.more")));
    }

    #[test]
    fn a_relative_more_numbers_href_is_dropped_rather_than_guessed_at() {
        // Webex documents this sub-resource nowhere and its own two examples
        // disagree on the prefix (`/api/v1/...` vs `/v1/...`). A link that
        // would not open is worse than no link.
        let raw: MeetingResponse = serde_json::from_str(
            r#"{"id":"m1","webLink":"https://x/j","telephony":{"accessCode":"1",
                "callInNumbers":[],
                "links":[{"rel":"globalCallinNumbers",
                          "href":"/api/v1/meetings/abc/globalCallinNumbers","method":"GET"}]}}"#,
        )
        .unwrap();
        let details = join_details(&raw, "https://x/j");
        assert!(!details
            .iter()
            .any(|d| d.label_key.as_deref() == Some("join.phone.more")));
    }

    #[tokio::test]
    async fn listing_asks_for_each_occurrence_and_keeps_its_own_time() {
        // A weekly series at 10:00 in Berlin, across the change to winter
        // time: 08:00 UTC in October, 09:00 UTC in November. Asked for the
        // series, Webex gave one entry, the next occurrence, an hour off.
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/meetings")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("meetingType".into(), "scheduledMeeting".into()),
                mockito::Matcher::UrlEncoded("from".into(), "2026-10-12T00:00:00Z".into()),
                mockito::Matcher::UrlEncoded("to".into(), "2026-11-09T00:00:00Z".into()),
            ]))
            .with_status(200)
            .with_body(
                r#"{"items":[
                    {"id":"s1_20261019T080000Z","meetingSeriesId":"s1","meetingType":"scheduledMeeting",
                     "title":"Jour fixe","webLink":"https://x.webex.com/j.php?MTID=s1",
                     "start":"2026-10-19T08:00:00Z","end":"2026-10-19T09:00:00Z","timezone":"Europe/Berlin"},
                    {"id":"s1_20261102T090000Z","meetingSeriesId":"s1","meetingType":"scheduledMeeting",
                     "title":"Jour fixe","webLink":"https://x.webex.com/j.php?MTID=s1",
                     "start":"2026-11-02T09:00:00Z","end":"2026-11-02T10:00:00Z","timezone":"Europe/Berlin"}
                ]}"#,
            )
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        let from = Utc.with_ymd_and_hms(2026, 10, 12, 0, 0, 0).unwrap();
        let to = Utc.with_ymd_and_hms(2026, 11, 9, 0, 0, 0).unwrap();
        let meetings = list_meetings(&state, from, to).await.unwrap();
        m.assert_async().await;
        let shown: Vec<_> = meetings
            .iter()
            .map(|m| (m.id.as_str(), m.start_time.unwrap().to_rfc3339()))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "s1_20261019T080000Z",
                    "2026-10-19T08:00:00+00:00".to_string()
                ),
                (
                    "s1_20261102T090000Z",
                    "2026-11-02T09:00:00+00:00".to_string()
                ),
            ]
        );
        // The join link is the series', so a calendar entry carrying it still
        // hides the occurrence as a duplicate.
        assert!(meetings
            .iter()
            .all(|m| m.join_url == "https://x.webex.com/j.php?MTID=s1"));
    }

    #[tokio::test]
    async fn creating_a_meeting_suppresses_webex_emails_and_tags_the_event() {
        // Webex's sendEmail defaults to TRUE and its mails carry an iCalendar
        // attachment, so leaving it alone puts a SECOND invitation and a
        // duplicate calendar entry in every attendee's mailbox.
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/meetings")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"sendEmail":false,"timezone":"UTC","integrationTags":["event-uid-1"],
                    "siteUrl":"site.webex.com"}"#
                    .to_string(),
            ))
            .with_status(200)
            .with_body(
                r#"{"id":"m1","title":"Weekly","webLink":"https://x.webex.com/j.php?MTID=a",
                    "password":"pw","meetingNumber":"123","start":"2026-07-28T09:00:00Z",
                    "end":"2026-07-28T10:00:00Z"}"#,
            )
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        let meeting = create_meeting(
            &state,
            &spec(Some(at(9, 0)), Some(at(10, 0))),
            Some("site.webex.com"),
            false,
            false,
            Some("event-uid-1"),
        )
        .await
        .expect("create");
        assert_eq!(meeting.join_url, "https://x.webex.com/j.php?MTID=a");
        assert_eq!(meeting.password.as_deref(), Some("pw"));
        m.assert_async().await;
    }

    #[tokio::test]
    async fn the_event_s_attendees_become_webex_invitees_and_can_be_mailed() {
        // The other half of the mail question: before this, `sendEmail` had
        // barely anything to act on, because the meeting carried no invitees at
        // all. Whitespace is not an address and must not become one.
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/meetings")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"sendEmail":true,
                    "invitees":[{"email":"a@example.test"},{"email":"b@example.test"}]}"#
                    .to_string(),
            ))
            .with_status(200)
            .with_body(
                r#"{"id":"m1","title":"Weekly","webLink":"https://x.webex.com/j.php?MTID=a",
                    "start":"2026-07-28T09:00:00Z","end":"2026-07-28T10:00:00Z"}"#,
            )
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        let mut spec = spec(Some(at(9, 0)), Some(at(10, 0)));
        spec.attendees = vec![
            "a@example.test".into(),
            "   ".into(),
            " b@example.test ".into(),
        ];
        spec.notify_attendees = true;
        create_meeting(&state, &spec, Some("site.webex.com"), false, false, None)
            .await
            .expect("create");
        m.assert_async().await;
    }

    #[tokio::test]
    async fn an_account_without_a_site_is_told_so_plainly() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/meetingPreferences/sites")
            .with_status(200)
            .with_body(r#"{"sites":[]}"#)
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        let err = default_site(&state).await.expect_err("must fail");
        // Unsupported, not Forbidden: retrying will never help, and the user
        // needs to hear "subscription", not "permission".
        assert!(matches!(err, VcError::Unsupported(_)), "got {err:?}");
    }

    #[tokio::test]
    async fn the_default_site_is_the_one_reported() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/meetingPreferences/sites")
            .with_status(200)
            .with_body(
                r#"{"sites":[{"siteUrl":"other.webex.com","default":false},
                            {"siteUrl":"mine.webex.com","default":true}]}"#,
            )
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        assert_eq!(
            default_site(&state).await.unwrap().as_deref(),
            Some("mine.webex.com")
        );
    }

    #[tokio::test]
    async fn the_personal_room_becomes_an_always_on_meeting() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/meetingPreferences/personalMeetingRoom")
            .with_status(200)
            .with_body(
                r#"{"personalMeetingRoomLink":"https://x.webex.com/meet/toni",
                    "topic":"Tonis Raum","hostPin":"1234"}"#,
            )
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        let meeting = create_meeting(&state, &spec(None, None), None, true, false, None)
            .await
            .expect("personal room");
        assert_eq!(meeting.join_url, "https://x.webex.com/meet/toni");
        assert!(meeting.start_time.is_none() && meeting.end_time.is_none());
        assert!(is_personal_room(&meeting.id));
    }

    #[tokio::test]
    async fn a_deleted_meeting_reads_as_absent_not_as_an_error() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/meetings/m1")
            .with_status(404)
            .with_body(r#"{"message":"gone"}"#)
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        assert!(get_meeting(&state, &"m1".to_string())
            .await
            .unwrap()
            .is_none());
    }

    /// What `change` sends to `/meetings/m1`, read back from the request itself.
    async fn sent(change: MeetingChange, mails: bool) -> serde_json::Value {
        let mut server = mockito::Server::new_async().await;
        let body = std::sync::Arc::new(std::sync::Mutex::new(None));
        let kept = std::sync::Arc::clone(&body);
        let m = server
            .mock("PATCH", "/meetings/m1")
            .with_status(200)
            .with_body_from_request(move |request| {
                *kept.lock().unwrap() = Some(request.body().unwrap().clone());
                br#"{"id":"m1"}"#.to_vec()
            })
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        update_meeting(&state, &change, mails, early())
            .await
            .expect("update");
        m.assert_async().await;
        let body = body.lock().unwrap().take().expect("a body");
        serde_json::from_slice(&body).unwrap()
    }

    fn change(
        title: Option<&str>,
        window: Option<(DateTime<Utc>, DateTime<Utc>)>,
    ) -> MeetingChange {
        MeetingChange {
            id: "m1".into(),
            title: title.map(str::to_owned),
            window: window.map(|(start_time, end_time)| vc_core::MeetingWindow {
                start_time,
                end_time,
                repeat: Repeats::Once,
            }),
            occurrences: Vec::new(),
            notify_attendees: false,
        }
    }

    fn every_tuesday() -> vc_core::MeetingRepeat {
        vc_core::MeetingRepeat {
            rrule: "FREQ=WEEKLY;INTERVAL=1;BYDAY=TU".into(),
            timezone: "Europe/Berlin".into(),
        }
    }

    /// On the clock of UTC the meeting would be an hour off in winter.
    #[tokio::test]
    async fn a_series_is_made_on_the_clock_it_repeats_on() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/meetings")
            .match_body(mockito::Matcher::PartialJson(serde_json::json!({
                "start": wire_time(at(9, 0)),
                "end": wire_time(at(9, 10)),
                "timezone": "Europe/Berlin",
                "recurrence": "FREQ=WEEKLY;INTERVAL=1;BYDAY=TU",
            })))
            .with_status(200)
            .with_body(r#"{"id":"m1","webLink":"https://x.webex.com/j/1"}"#)
            .expect(1)
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        let mut series = NewMeeting {
            repeat: Some(every_tuesday()),
            ..spec(Some(at(9, 0)), Some(at(9, 5)))
        };
        create_meeting(&state, &series, None, false, false, None)
            .await
            .expect("made");
        // What Webex cannot repeat is not made at all.
        series.repeat.as_mut().unwrap().rrule = "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=1,15".into();
        let err = create_meeting(&state, &series, None, false, false, None)
            .await
            .expect_err("refused");
        let word = err.into_core().refusal();
        assert_eq!(word, Some(WriteRefusal::MeetingRuleNotStorable));
        m.assert_async().await;
    }

    #[tokio::test]
    async fn a_new_time_says_how_the_meeting_repeats() {
        let window = |repeat| {
            let mut change = change(None, Some((at(7, 0), at(8, 0))));
            change.window.as_mut().unwrap().repeat = repeat;
            sent(change, false)
        };
        // It began an hour before `early`, and keeps that: the other dates go by it.
        let series = window(Repeats::By(every_tuesday())).await;
        assert_eq!(
            series,
            serde_json::json!({
                "start": wire_time(at(7, 0)),
                "end": wire_time(at(8, 0)),
                "timezone": "Europe/Berlin",
                "recurrence": "FREQ=WEEKLY;INTERVAL=1;BYDAY=TU",
                "sendEmail": false,
            })
        );
        let single = window(Repeats::NoLonger).await;
        assert_eq!(single["recurrence"], serde_json::Value::Null);
        assert_eq!(single["timezone"], "UTC");
        assert!(single.as_object().unwrap().contains_key("recurrence"));
        let still = window(Repeats::Once).await;
        assert!(!still.as_object().unwrap().contains_key("recurrence"));
    }

    fn apart(day: u32, held: Option<&str>) -> OccurrenceApart {
        let slot = Utc.with_ymd_and_hms(2026, 8, day, 9, 0, 0).unwrap();
        OccurrenceApart {
            slot,
            held: held.map(|title| vc_core::OccurrenceHeld {
                title: title.into(),
                start: slot + Duration::hours(2),
                end: slot + Duration::hours(3),
            }),
        }
    }

    /// The dates come after the series: a new time of that drops them.
    #[tokio::test]
    async fn the_different_dates_follow_the_series_one_by_one() {
        let mut server = mockito::Server::new_async().await;
        let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut mocks = Vec::new();
        for (method, path, status) in [
            ("PATCH", "/meetings/m1", 200),
            (
                "DELETE",
                "/meetings/m1_20260804T090000Z?sendEmail=false",
                404,
            ),
            ("PATCH", "/meetings/m1_20260811T090000Z", 400),
            ("PATCH", "/meetings/m1_20260818T090000Z", 200),
        ] {
            let asked = std::sync::Arc::clone(&order);
            let mock = server
                .mock(method, path)
                .with_status(status)
                .with_body_from_request(move |request| {
                    let body = request.body().unwrap().clone();
                    asked.lock().unwrap().push(body);
                    br#"{"message":"m"}"#.to_vec()
                })
                .expect(1)
                .create_async()
                .await;
            mocks.push(mock);
        }
        let state = crate::api::tests_support::state(&server.url());
        let mut change = change(Some("Weekly"), None);
        change.occurrences = vec![
            apart(4, None),
            apart(11, Some("Elsewhere")),
            apart(18, Some(" ")),
        ];
        let err = update_meeting(&state, &change, false, early())
            .await
            .expect_err("one date is refused");
        assert!(matches!(err, VcError::InvalidInput(_)), "got {err:?}");
        for mock in mocks {
            mock.assert_async().await;
        }
        let bodies = order.lock().unwrap();
        let last: serde_json::Value = serde_json::from_slice(&bodies[3]).unwrap();
        assert_eq!(
            last,
            serde_json::json!({
                "start": "2026-08-18T11:00:00Z",
                "end": "2026-08-18T12:00:00Z",
                "timezone": "UTC",
                "sendEmail": false,
            })
        );
    }

    /// Where Webex does not answer, nobody knows what it holds: all of it goes out again.
    #[tokio::test]
    async fn a_date_without_an_answer_ends_the_change() {
        let mut server = mockito::Server::new_async().await;
        let lost = server
            .mock("PATCH", "/meetings/m1_20260804T090000Z")
            .with_status(503)
            .expect_at_least(1)
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        let mut change = change(None, None);
        change.occurrences = vec![apart(4, Some("Elsewhere")), apart(11, None)];
        let err = update_meeting(&state, &change, false, early())
            .await
            .expect_err("no answer");
        assert!(matches!(err, VcError::Network(_)), "got {err:?}");
        lost.assert_async().await;
    }

    /// A new title says nothing about the time, and the other way round.
    #[tokio::test]
    async fn a_change_sends_only_what_differs_and_always_says_who_mails() {
        assert_eq!(
            sent(change(Some(" Weekly "), None), false).await,
            serde_json::json!({ "title": "Weekly", "sendEmail": false })
        );
        assert_eq!(
            sent(change(None, Some((at(9, 0), at(10, 0)))), true).await,
            serde_json::json!({
                "start": wire_time(at(9, 0)),
                "end": wire_time(at(10, 0)),
                "timezone": "UTC",
                "sendEmail": true,
            })
        );
    }

    /// The limits of a new meeting hold for a changed one too.
    #[tokio::test]
    async fn a_change_keeps_to_the_limits_of_webex() {
        let long = "x".repeat(200);
        let short = Some((at(9, 0), at(9, 5)));
        let body = sent(change(Some(&long), short), false).await;
        assert_eq!(body["title"].as_str().unwrap().len(), MAX_TITLE);
        assert_eq!(body["end"], wire_time(at(9, 10)));
    }

    #[tokio::test]
    async fn a_change_of_a_meeting_that_is_gone_says_so() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("PATCH", "/meetings/m1")
            .with_status(404)
            .with_body(r#"{"message":"gone"}"#)
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        let err = update_meeting(&state, &change(Some("Weekly"), None), false, early())
            .await
            .expect_err("gone");
        assert!(matches!(err, VcError::NotFound(_)), "got {err:?}");
        // Without a title or a time there is nothing to ask Webex for.
        update_meeting(&state, &change(None, None), false, early())
            .await
            .expect("nothing to do");
    }

    #[tokio::test]
    async fn deleting_asks_webex_not_to_email_anyone() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("DELETE", "/meetings/m1?sendEmail=false")
            .with_status(204)
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        delete_meeting(&state, &"m1".to_string(), false)
            .await
            .expect("delete");
        m.assert_async().await;
    }

    #[tokio::test]
    async fn a_cancellation_the_calendar_cannot_send_goes_out_from_webex() {
        // The other side of the same rule: on a calendar that cannot cancel
        // server-side, Webex's mail is the only word the attendees get that the
        // meeting is off. Silence there is not tidiness, it is nobody knowing.
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("DELETE", "/meetings/m1?sendEmail=true")
            .with_status(204)
            .create_async()
            .await;
        let state = crate::api::tests_support::state(&server.url());
        delete_meeting(&state, &"m1".to_string(), true)
            .await
            .expect("delete");
        m.assert_async().await;
    }
}
