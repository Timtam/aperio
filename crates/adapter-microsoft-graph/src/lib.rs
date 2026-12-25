//! Microsoft Graph adapter (DESIGN.md §6.2, Phase 6e).
//!
//! OAuth 2.0 PKCE against the Microsoft Identity Platform v2.0 endpoint
//! + the Graph Calendar API. Same architectural shape as the Google
//! adapter; the differences (no client_secret, structured recurrence,
//! `calendarView` for range expansion, `nextLink` pagination) live in
//! the `auth`, `api` and `mapping` modules.
//!
//! Setup requirement: the user registers an app of type "Public
//! client" in Azure Portal → Entra ID → App registrations, sets the
//! redirect URI to `http://localhost` (loopback IP pattern), and
//! pastes the client id into Aperio. No client_secret is needed —
//! Microsoft honours the PKCE-public-client model the spec
//! describes.

pub mod api;
pub mod auth;
pub mod contacts;
pub mod error;
pub mod mapping;
mod series_create;

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use cal_core::{
    AttendeeStatus, Calendar, CalendarFeature, ChangeSet, Contact, ContactList, ContactPhoto,
    ContactsFeature, DateRange, Error as CoreError, Event, FreeBusy, ItemRef, NewContact, NewEvent,
    Result as CoreResult,
};
use tokio::sync::Mutex;

pub use auth::{TokenSet, DEFAULT_AUTHORITY};
pub use error::{GraphError, GraphResult};

use crate::api::{urlencoding, ApiState};

#[derive(Debug)]
pub struct MicrosoftGraphAdapter {
    state: ApiState,
    calendars_cache: Mutex<Option<(Vec<Calendar>, chrono::DateTime<chrono::Utc>)>>,
    /// Listing cache for `/me/contactFolders` + the Suggested
    /// People sentinel. Single entry — `list_contact_lists`
    /// returns the full set in one call.
    contact_lists_cache: Mutex<Option<(Vec<ContactList>, chrono::DateTime<chrono::Utc>)>>,
    /// Per-`list_id` cache for `/me/contactFolders/{id}/contacts`
    /// + `/me/people`. Keyed by list_id so a write against one
    /// folder doesn't time out the others; a full clear on any
    /// mutation covers the Suggested People stream too (it's
    /// derived from cross-folder mailbox activity).
    contacts_cache: Mutex<HashMap<String, (Vec<Contact>, chrono::DateTime<chrono::Utc>)>>,
    listing_ttl: chrono::Duration,
}

impl MicrosoftGraphAdapter {
    pub fn new(client_id: String, authority: String, tokens: TokenSet) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("reqwest client");
        Self {
            state: ApiState::new(tokens, client_id, auth::token_url(&authority), http),
            calendars_cache: Mutex::new(None),
            contact_lists_cache: Mutex::new(None),
            contacts_cache: Mutex::new(HashMap::new()),
            listing_ttl: chrono::Duration::minutes(5),
        }
    }

    pub async fn authenticate_interactive(
        client_id: &str,
        authority: &str,
    ) -> GraphResult<TokenSet> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| GraphError::Io(e.to_string()))?;
        auth::run_default(client_id, authority, &http).await
    }

    /// Host-driven OAuth **authorize** phase (mobile): build the consent URL +
    /// PKCE verifier + CSRF state for a caller-supplied `redirect_uri` (e.g.
    /// `aperio://oauth-callback`). Pure — the host opens the URL in a native
    /// auth session, then calls [`Self::oauth_exchange`] with the returned code
    /// + this verifier/state. (Desktop instead uses the loopback
    /// [`Self::authenticate_interactive`].) `authority` selects the v2.0 tenant
    /// endpoint — pass the same value through to [`Self::oauth_exchange`].
    pub fn oauth_authorize(
        client_id: &str,
        authority: &str,
        redirect_uri: &str,
    ) -> GraphResult<auth::AuthorizeResponse> {
        auth::authorize(client_id, redirect_uri, &auth::authorize_url(authority))
    }

    /// Host-driven OAuth **exchange** phase (mobile): swap the authorization
    /// `code` for tokens. `redirect_uri` + `authority` must match the authorize
    /// call; the caller validates the CSRF state (returned vs. issued) before
    /// calling. No `client_secret` — Microsoft's v2.0 endpoint takes PKCE-only
    /// public-client exchanges.
    pub async fn oauth_exchange(
        client_id: &str,
        authority: &str,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> GraphResult<TokenSet> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| GraphError::Io(e.to_string()))?;
        auth::exchange_code(
            &http,
            &auth::token_url(authority),
            client_id,
            code,
            verifier,
            redirect_uri,
        )
        .await
    }

    async fn cached_calendars(&self) -> Option<Vec<Calendar>> {
        let guard = self.calendars_cache.lock().await;
        let (items, ts) = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(*ts);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(items.clone())
        } else {
            None
        }
    }

    async fn cached_contact_lists(&self) -> Option<Vec<ContactList>> {
        let guard = self.contact_lists_cache.lock().await;
        let (items, ts) = guard.as_ref()?;
        let age = chrono::Utc::now().signed_duration_since(*ts);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(items.clone())
        } else {
            None
        }
    }

    async fn cached_contacts(&self, list_id: &str) -> Option<Vec<Contact>> {
        let guard = self.contacts_cache.lock().await;
        let (items, ts) = guard.get(list_id)?;
        let age = chrono::Utc::now().signed_duration_since(*ts);
        if age >= chrono::Duration::zero() && age < self.listing_ttl {
            Some(items.clone())
        } else {
            None
        }
    }

    /// Bootstrap delta as a `full_resync` ChangeSet: every live event in
    /// `range` plus the initial `@odata.deltaLink`. Used on the no-token
    /// and 410-expired recovery paths.
    async fn full_events_changeset(
        &self,
        calendar_id: &str,
        range: DateRange,
    ) -> CoreResult<ChangeSet<Event>> {
        let delta = api::initial_events_delta(&self.state, calendar_id, range.start, range.end)
            .await
            .map_err(to_core_error)?;
        Ok(ChangeSet {
            changes: delta.changes,
            deletions: Vec::new(),
            new_token: delta.new_token,
            full_resync: true,
            complete: false,
            unfetched: Vec::new(),
        })
    }

    /// The front of every events token this adapter mints,
    /// `zt-{table}.{rule}.{reading}:`, before Graph's delta link. An event's
    /// zones are read through the CLDR table (`cal_core::windows_zone::TABLE_ID`)
    /// and Microsoft's rule Exchange shares (`microsoft_zones::READ_RULE`)
    /// (DESIGN-event-time-zone.md, G3), and the rest of the row by this
    /// adapter's own reading (`mapping::READING_RULE`, H4), which changes
    /// without reading Exchange again. A delta link sends only what changed,
    /// so an event read under another table, rule or reading would keep what
    /// it was read with. A token with another front, or a bare delta link
    /// from a build before it, reads the calendar again, and the host
    /// replaces its events once. Contacts keep bare delta links.
    fn events_token_front() -> String {
        format!(
            "zt-{}.{}.{}:",
            cal_core::windows_zone::TABLE_ID,
            microsoft_zones::READ_RULE,
            mapping::READING_RULE
        )
    }

    /// One incremental round from a stored delta link (the token behind its
    /// front); a link Graph expired (`410 Gone`) re-bootstraps a full read.
    async fn follow_events(
        &self,
        calendar_id: &str,
        range: DateRange,
        delta_link: &str,
    ) -> CoreResult<ChangeSet<Event>> {
        match api::follow_events_delta(&self.state, delta_link, calendar_id, range.start, range.end)
            .await
        {
            Ok(delta) => Ok(ChangeSet {
                changes: delta.changes,
                deletions: delta.deletions,
                new_token: delta.new_token,
                full_resync: false,
                complete: false,
                unfetched: Vec::new(),
            }),
            // Delta link expired / invalidated by Graph — re-bootstrap.
            Err(GraphError::Http { status: 410, .. }) => {
                tracing::warn!(
                    target: "adapter_microsoft_graph",
                    calendar = %calendar_id,
                    "Graph delta link expired (410); doing a full re-sync",
                );
                self.full_events_changeset(calendar_id, range).await
            }
            Err(err) => Err(to_core_error(err)),
        }
    }

    /// Bootstrap a contact-folder delta as a `full_resync` ChangeSet:
    /// every contact in the folder plus the initial `@odata.deltaLink`.
    /// Used on the no-token and 410-expired recovery paths.
    async fn full_contacts_changeset(&self, folder_id: &str) -> CoreResult<ChangeSet<Contact>> {
        let delta = contacts::initial_contacts_delta(&self.state, folder_id)
            .await
            .map_err(to_core_error)?;
        Ok(ChangeSet {
            changes: delta.changes,
            deletions: Vec::new(),
            new_token: delta.new_token,
            full_resync: true,
            complete: false,
            unfetched: Vec::new(),
        })
    }
}

#[async_trait]
impl CalendarFeature for MicrosoftGraphAdapter {
    async fn list_calendars(&self) -> CoreResult<Vec<Calendar>> {
        if let Some(cached) = self.cached_calendars().await {
            return Ok(cached);
        }
        let fresh = api::list_calendars(&self.state)
            .await
            .map_err(to_core_error)?;
        *self.calendars_cache.lock().await = Some((fresh.clone(), chrono::Utc::now()));
        Ok(fresh)
    }

    async fn get_events(&self, calendar_id: &str, range: DateRange) -> CoreResult<Vec<Event>> {
        api::get_events(&self.state, calendar_id, range.start, range.end)
            .await
            .map_err(to_core_error)
    }

    /// Host-driven incremental read (CACHE-8) via Graph's
    /// `calendarView/delta`.
    ///
    /// No prior token → a full window delta that also yields the initial
    /// `@odata.deltaLink` (the host stores it and replaces wholesale).
    /// With a token (a stored delta link) → an incremental round: changed
    /// occurrences in `changes` (range-filtered), removed/cancelled ids
    /// in `deletions`, and the refreshed delta link. A `410 Gone` means
    /// Graph expired the link — we transparently re-bootstrap a full sync.
    /// Every token carries [`MicrosoftGraphAdapter::events_token_front`]; one
    /// without this build's front reads the calendar again.
    async fn get_events_delta(
        &self,
        calendar_id: &str,
        range: DateRange,
        since_token: Option<&str>,
    ) -> CoreResult<ChangeSet<Event>> {
        let front = Self::events_token_front();
        let mut changes = match since_token.and_then(|t| t.strip_prefix(front.as_str())) {
            Some(delta_link) => self.follow_events(calendar_id, range, delta_link).await?,
            None => self.full_events_changeset(calendar_id, range).await?,
        };
        changes.new_token = changes.new_token.map(|link| format!("{front}{link}"));
        Ok(changes)
    }

    async fn create_event(&self, calendar_id: &str, event: NewEvent) -> CoreResult<Event> {
        api::create_event(&self.state, calendar_id, event)
            .await
            .map_err(to_write_error)
    }

    async fn created_event_id(
        &self,
        calendar_id: &str,
        event: &NewEvent,
    ) -> CoreResult<Option<String>> {
        api::created_event_id(&self.state, calendar_id, event, event.key_to_look_by()?)
            .await
            .map_err(to_core_error)
    }

    async fn update_event(&self, event: Event) -> CoreResult<Event> {
        api::update_event(&self.state, &event)
            .await
            .map_err(to_write_error)
    }

    /// Only an event that does not repeat, as every row of a calendar's read is
    /// here: Graph hands out each occurrence as an event of its own. Beside the
    /// head of a series it may hold changed occurrences this does not read.
    async fn get_series_rows(&self, event: &Event) -> CoreResult<Vec<Event>> {
        let of_a_series =
            || CoreError::Unsupported("the changed occurrences of a series are not read".into());
        if event.recurrence.is_some() {
            return Err(of_a_series());
        }
        let now = api::event_now(&self.state, &event.calendar_id, &event.id)
            .await
            .map_err(to_core_error)?;
        match now {
            Some(row) if row.recurrence.is_some() => Err(of_a_series()),
            row => Ok(row.into_iter().collect()),
        }
    }

    async fn delete_event(&self, event: &ItemRef, send_cancellations: bool) -> CoreResult<()> {
        let event_id = event.id.as_str();
        // Graph's event-id is mailbox-wide unique — no calendar
        // walk required, unlike Google.
        let mut cancelled = false;
        if send_cancellations {
            // Organizer cancellation: notify attendees first (Graph marks the
            // event cancelled), then remove it. Graph's `/cancel` is
            // ORGANIZER-ONLY, so a non-organizer gets 403 and a non-meeting /
            // non-cancellable item gets 400. Match the tolerance of the EWS
            // `DeleteItem` disposition and Google's `sendUpdates` query param:
            // on ONLY those "you can't cancel this" rejections, fall back to a
            // plain delete — there's nothing to notify, and removing your own
            // copy must still work (regression guard for the list/chip-menu
            // delete surfaces that pass send_cancellations = attendees>0 without
            // an organizer check). Every other error — 401 auth, 404 gone, 409
            // conflict, 429 throttling, any 5xx, network — PROPAGATES, so a
            // transient failure doesn't silently drop the cancellation and
            // delete anyway.
            match api::cancel_event(&self.state, event_id).await {
                Ok(()) => cancelled = true,
                Err(GraphError::Http { status, .. }) if status == 400 || status == 403 => {
                    tracing::debug!(
                        status,
                        event_id,
                        "graph /cancel rejected (non-organizer / not cancellable); plain delete",
                    );
                }
                Err(err) => return Err(to_write_error(err)),
            }
        }
        match api::delete_event(&self.state, event_id).await {
            // `/cancel` moved the event to Deleted Items, and a move gives an
            // Outlook item a new id: the old one is gone, which is what was
            // asked. Reported as a failure, undoing a split's new series said
            // it could not, while it was cancelled and off the calendar.
            Err(GraphError::Http { status: 404, .. }) if cancelled => Ok(()),
            // The same for a busy Graph (critique P8): the cancelled event is
            // off the calendar already, so the delete that follows asks for
            // what is done.
            Err(err @ GraphError::Busy { .. }) if cancelled => {
                tracing::debug!(%err, event_id, "graph busy for the delete after /cancel; done");
                Ok(())
            }
            // Any other failure after the cancellation went out to every
            // attendee is a later step's: never "nothing was changed" (review
            // round 18 of #128).
            Err(err) if cancelled => Err(to_write_error(err).after_landed("delete")),
            other => other.map_err(to_write_error),
        }
    }

    async fn get_free_busy(&self, emails: &[&str], range: DateRange) -> CoreResult<Vec<FreeBusy>> {
        if emails.is_empty() {
            return Ok(Vec::new());
        }
        api::query_free_busy(&self.state, emails, range)
            .await
            .map_err(to_core_error)
    }

    async fn current_user_email(&self) -> CoreResult<Option<String>> {
        // Best-effort: a failed /me (revoked token) degrades to None so
        // the RSVP UI hides rather than erroring.
        Ok(api::current_user_email(&self.state).await.unwrap_or(None))
    }

    async fn respond_to_event(
        &self,
        event: &ItemRef,
        status: AttendeeStatus,
        send_response: bool,
    ) -> CoreResult<()> {
        api::respond_to_event(&self.state, &event.id, status, send_response)
            .await
            .map_err(to_write_error)
    }

    async fn rename_calendar(&self, calendar_id: &str, new_name: &str) -> CoreResult<()> {
        api::rename_calendar(&self.state, calendar_id, new_name)
            .await
            .map_err(to_write_error)?;
        *self.calendars_cache.lock().await = None;
        Ok(())
    }

    async fn add_event_exdate(
        &self,
        _series: &ItemRef,
        _occurrence: chrono::DateTime<chrono::Utc>,
        _send_cancellations: bool,
    ) -> CoreResult<()> {
        // Graph exposes per-occurrence cancellation through its
        // "event series exception" endpoint, which works against
        // an instance id of an expanded series. Since we read via
        // `/calendarView` (server-side expansion) the instance ids
        // are stable per occurrence — but the API also accepts a
        // PATCH on the master event with a structured cancellation
        // shape that's distinct from RRULE EXDATE. Keep it
        // `Unsupported` until the per-occurrence cancellation
        // endpoint is wired up properly in a follow-up; the
        // frontend's "delete only this occurrence" still works for
        // CalDAV / iCal / Google / local.
        Err(CoreError::Unsupported(
            "Microsoft Graph per-occurrence delete lands in a follow-up commit".into(),
        ))
    }
}

#[async_trait]
impl ContactsFeature for MicrosoftGraphAdapter {
    async fn list_contact_lists(&self) -> CoreResult<Vec<ContactList>> {
        if let Some(cached) = self.cached_contact_lists().await {
            return Ok(cached);
        }
        let fresh = contacts::list_contact_lists(&self.state)
            .await
            .map_err(to_core_error)?;
        *self.contact_lists_cache.lock().await = Some((fresh.clone(), chrono::Utc::now()));
        Ok(fresh)
    }

    async fn get_contacts(&self, list_id: &str) -> CoreResult<Vec<Contact>> {
        if let Some(cached) = self.cached_contacts(list_id).await {
            return Ok(cached);
        }
        let fresh = contacts::get_contacts(&self.state, list_id)
            .await
            .map_err(to_core_error)?;
        self.contacts_cache
            .lock()
            .await
            .insert(list_id.to_string(), (fresh.clone(), chrono::Utc::now()));
        Ok(fresh)
    }

    /// Host-driven incremental contact read (CACHE-8) via Graph's
    /// `contactFolders/{id}/contacts/delta`. Same delta-link contract as
    /// the other surfaces. The synthetic "Suggested People" list is backed
    /// by `/me/people`, which has no delta endpoint — it returns
    /// `Unsupported` so the host falls back to a full read. Removed
    /// contacts come back as `@removed` tombstones; a contact's id is
    /// already its native resource id. A `410 Gone` re-bootstraps.
    async fn get_contacts_delta(
        &self,
        list_id: &str,
        since_token: Option<&str>,
    ) -> CoreResult<ChangeSet<Contact>> {
        if list_id == contacts::GRAPH_SUGGESTED_PEOPLE_LIST_ID {
            return Err(CoreError::Unsupported(
                "Suggested People (/me/people) has no delta sync".into(),
            ));
        }
        let Some(delta_link) = since_token else {
            return self.full_contacts_changeset(list_id).await;
        };
        match contacts::follow_contacts_delta(&self.state, delta_link, list_id).await {
            Ok(delta) => Ok(ChangeSet {
                changes: delta.changes,
                deletions: delta.deletions,
                new_token: delta.new_token,
                full_resync: false,
                complete: false,
                unfetched: Vec::new(),
            }),
            Err(GraphError::Http { status: 410, .. }) => {
                tracing::warn!(
                    target: "adapter_microsoft_graph",
                    list = %list_id,
                    "Graph contacts delta link expired (410); doing a full re-sync",
                );
                self.full_contacts_changeset(list_id).await
            }
            Err(err) => Err(to_core_error(err)),
        }
    }

    async fn search_contacts(&self, query: &str) -> CoreResult<Vec<Contact>> {
        contacts::search_contacts(&self.state, query)
            .await
            .map_err(to_core_error)
    }

    async fn create_contact(&self, list_id: &str, contact: NewContact) -> CoreResult<Contact> {
        if is_read_only_graph_list(list_id) {
            return Err(CoreError::Unsupported(format!(
                "the Graph list '{list_id}' is read-only and does not accept new contacts"
            )));
        }
        let result = contacts::create_contact(&self.state, list_id, contact)
            .await
            .map_err(to_write_error)?;
        // A new row across any folder might also surface in the
        // Suggested People stream the next time Graph runs its
        // relevance scoring — clear every cache slot.
        self.contacts_cache.lock().await.clear();
        Ok(result)
    }

    async fn update_contact(&self, contact: Contact) -> CoreResult<Contact> {
        if is_read_only_graph_list(&contact.list_id) {
            return Err(CoreError::Unsupported(format!(
                "contacts in '{}' cannot be edited from Aperio",
                contact.list_id,
            )));
        }
        let result = contacts::update_contact(&self.state, contact)
            .await
            .map_err(to_write_error)?;
        self.contacts_cache.lock().await.clear();
        Ok(result)
    }

    async fn delete_contact(&self, contact: &ItemRef) -> CoreResult<()> {
        contacts::delete_contact(&self.state, &contact.id)
            .await
            .map_err(to_write_error)?;
        self.contacts_cache.lock().await.clear();
        Ok(())
    }

    async fn rename_contact_list(&self, list_id: &str, new_name: &str) -> CoreResult<()> {
        if is_read_only_graph_list(list_id) {
            return Err(CoreError::Unsupported(
                "the Suggested People list is synthetic and cannot be renamed".into(),
            ));
        }
        let id_enc = urlencoding(list_id);
        let path = format!("/me/contactFolders/{id_enc}");
        let body = serde_json::json!({ "displayName": new_name });
        let _: serde_json::Value = self
            .state
            .patch_json(&path, &body)
            .await
            .map_err(to_write_error)?;
        // Drop the cached folder listing — the cached display name
        // is stale after the rename lands.
        *self.contact_lists_cache.lock().await = None;
        Ok(())
    }

    async fn get_contact_photo(&self, contact_id: &str) -> CoreResult<Option<ContactPhoto>> {
        contacts::get_contact_photo(&self.state, contact_id)
            .await
            .map_err(to_core_error)
    }

    async fn set_contact_photo(&self, contact: &ItemRef, photo: ContactPhoto) -> CoreResult<()> {
        contacts::set_contact_photo(&self.state, &contact.id, photo)
            .await
            .map_err(to_write_error)?;
        self.contacts_cache.lock().await.clear();
        Ok(())
    }

    async fn delete_contact_photo(&self, contact: &ItemRef) -> CoreResult<()> {
        contacts::delete_contact_photo(&self.state, &contact.id)
            .await
            .map_err(to_write_error)?;
        self.contacts_cache.lock().await.clear();
        Ok(())
    }

    async fn invalidate_contacts_cache(&self) -> CoreResult<()> {
        // Drop both the folder-listing snapshot and the per-list
        // contact arrays. The next `list_contact_lists` /
        // `get_contacts` hits Graph and re-warms.
        *self.contact_lists_cache.lock().await = None;
        self.contacts_cache.lock().await.clear();
        Ok(())
    }
}

/// True for the synthetic Suggested People sentinel; the Outlook
/// contactFolders themselves are all writable. The frontend's
/// read-only-aware dialog short-circuits this too, but the
/// backend guard is the authoritative gate.
fn is_read_only_graph_list(list_id: &str) -> bool {
    list_id == contacts::GRAPH_SUGGESTED_PEOPLE_LIST_ID
}

/// [`to_core_error`] for a write. A status with which Graph turned the write
/// down whole is its refusal, with its reason ([`CoreError::turned_down`]),
/// not a protocol error: a caller deciding whether the write may have landed —
/// splitting a series undoes its new part only when the cut certainly did not
/// (decision 144) — must be told that nothing was written.
fn to_write_error(err: GraphError) -> CoreError {
    if let GraphError::Http { status, message } = &err {
        if let Some(refused) = CoreError::turned_down(*status, message) {
            tracing::warn!(status, %message, "Graph refused the write");
            return refused;
        }
    }
    to_core_error(err)
}

/// The core's error for a Graph error, for the plugin's sign-in phases, its
/// facts kept where it carries any (`plugin_sdk::auth_error`).
pub fn core_error(err: GraphError) -> CoreError {
    to_core_error(err)
}

/// The core's error for a read's failure, and for a write's that Graph did not
/// turn down whole ([`to_write_error`]).
fn to_core_error(err: GraphError) -> CoreError {
    use GraphError::*;
    match err {
        Network(m) | NotBuilt(m) => CoreError::Network(m),
        Unreached(m) => CoreError::unreached(m),
        NotKept {
            undone: true,
            why,
            invited,
            wait,
            answer,
        } => CoreError::deletions_not_kept(&why, invited, wait).with_wait_busy(answer),
        NotKept {
            undone: false,
            why,
            invited,
            wait,
            answer,
        } => CoreError::created_may_stand(&why, invited, wait).with_wait_busy(answer),
        Unfinished(err) => err,
        // Throttling: nothing was done, try later (decision 270), and not
        // before the wait Graph named (DESIGN-write-operations.md §9.4.5a).
        Busy {
            detail,
            retry_after,
        } => {
            tracing::debug!(detail = detail.word(), ?retry_after, "graph is busy");
            CoreError::provider_busy_waiting(detail, cal_core::BusyReach::Account, retry_after)
        }
        Http { status, message } => match status {
            401 | 403 => CoreError::Authentication(message),
            404 => CoreError::NotFound(message),
            409 | 412 => CoreError::Conflict(message),
            _ => CoreError::Protocol(format!("Graph HTTP {status}: {message}")),
        },
        Protocol(m) => CoreError::Protocol(m),
        // Turned down before anything was sent, a protocol error as the text
        // it was before stage 2-2c.
        Refused { refusal, detail } => {
            CoreError::refused(cal_core::ErrorClass::Protocol, refusal, detail)
        }
        AuthDenied(m) => CoreError::Authentication(format!("denied: {m}")),
        AuthTimeout => CoreError::Authentication("consent screen timed out".into()),
        Csrf => CoreError::Protocol("CSRF state mismatch on OAuth callback".into()),
        Io(m) => CoreError::Internal(m),
        Config(m) => CoreError::InvalidInput(m),
    }
}

#[cfg(test)]
mod delta_tests {
    //! `get_events_delta` against a mocked Graph `calendarView/delta`.
    use super::*;

    /// A series cut Aperio turned down before sending reaches the core as
    /// its facts (stage 2-2c), in the words it always had: a protocol error,
    /// never landed.
    #[test]
    fn a_refusal_before_sending_reaches_the_core_as_its_facts() {
        let core = to_core_error(GraphError::Refused {
            refusal: cal_core::WriteRefusal::DayZoneUnreadable,
            detail: "no-wall".into(),
        });
        assert_eq!(
            (core.code(), core.message()),
            ("protocol", "day-zone-unreadable: no-wall")
        );
        assert_eq!(
            core.refusal(),
            Some(cal_core::WriteRefusal::DayZoneUnreadable)
        );
        assert!(core.never_landed());
    }

    /// A new series that could not keep its deletions: taken back, a refusal;
    /// not taken back, something that may stand, never a refusal.
    #[test]
    fn a_series_not_kept_is_a_refusal_or_a_leftover() {
        let mailbox = cal_core::Busy {
            detail: cal_core::BusyDetail::TooManyRequests,
            reach: cal_core::BusyReach::Account,
        };
        let core = to_core_error(GraphError::NotKept {
            undone: true,
            why: "time".into(),
            invited: false,
            wait: Some(Duration::from_secs(5)),
            answer: Some(mailbox),
        });
        assert_eq!(core.code(), "forbidden");
        assert_eq!(
            core.refusal(),
            Some(cal_core::WriteRefusal::DeletionsNotKept)
        );
        assert_eq!(core.wait_busy(), Some(mailbox));
        assert_eq!(core.busy(), None, "never a busy refusal");
        assert!(core.never_landed());
        let core = to_core_error(GraphError::NotKept {
            undone: false,
            why: "create-answer-lost".into(),
            invited: true,
            wait: None,
            answer: None,
        });
        assert_eq!(
            (core.code(), core.message()),
            ("network", "created-may-stand: invited create-answer-lost")
        );
        assert_eq!(core.refusal(), None, "{core:?}");
        assert_eq!(
            core.facts().and_then(|facts| facts.leftover),
            Some(cal_core::WriteLeftover::CreatedMayStand)
        );
        assert!(!core.never_landed());
    }

    /// A connection that could not be made is a request never sent; one
    /// that could not be built never left either, but is no unreached one.
    #[tokio::test]
    async fn a_request_that_never_left_is_unreached_and_one_never_built_is_not() {
        let client = reqwest::Client::new();
        let refused = client.get("http://127.0.0.1:1/").send().await.unwrap_err();
        let err = GraphError::from(refused);
        assert!(matches!(err, GraphError::Unreached(_)), "{err:?}");
        assert_eq!(to_core_error(err).class(), cal_core::ErrorClass::Unreached);
        let unbuilt = client.get("not a url").send().await.unwrap_err();
        let err = GraphError::from(unbuilt);
        assert!(matches!(err, GraphError::NotBuilt(_)), "{err:?}");
        assert!(err.to_string().starts_with("network error: "), "{err}");
        assert_eq!(to_core_error(err).class(), cal_core::ErrorClass::Network);
    }

    /// Graph read the create and turned it down whole: a refusal, so whoever
    /// moves an event or cuts a series knows that nothing stands.
    #[tokio::test]
    async fn a_create_graph_turned_down_is_a_refusal() {
        let mut server = Server::new_async().await;
        let _post = server
            .mock("POST", "/me/calendars/cal-1/events")
            .with_status(400)
            .with_body(r#"{"error":{"code":"ErrorInvalidRequest"}}"#)
            .create_async()
            .await;
        let new: NewEvent = serde_json::from_value(serde_json::json!({
            "title": "Teamrunde",
            "start": "2026-11-02T09:00:00Z",
            "end": "2026-11-02T10:00:00Z",
            "all_day": false,
            "reminders": [],
            "attendees": [],
        }))
        .unwrap();
        let err = adapter_for(&server)
            .create_event("cal-1", new)
            .await
            .unwrap_err();
        assert_eq!(err.refusal(), Some(cal_core::WriteRefusal::ServerRefused));
        assert!(err.never_landed());
    }

    use chrono::TimeZone;
    use mockito::{Matcher, Server};

    /// The event `ev-1` as Graph gives it.
    const SINGLE: &str = r#"{
        "id": "ev-1",
        "subject": "Moved",
        "isAllDay": false,
        "start": {"dateTime": "2026-05-25T10:00:00", "timeZone": "UTC"},
        "end":   {"dateTime": "2026-05-25T10:30:00", "timeZone": "UTC"}
    }"#;

    /// A series head, cut short: what splitting a series writes.
    fn truncated_master() -> Event {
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
            id: "ev-1".into(),
            calendar_id: "cal-1".into(),
            title: "Teamrunde".into(),
            description: None,
            location: None,
            start: chrono::Utc.with_ymd_and_hms(2026, 6, 1, 7, 0, 0).unwrap(),
            end: chrono::Utc.with_ymd_and_hms(2026, 6, 1, 8, 0, 0).unwrap(),
            all_day: false,
            recurrence: Some(cal_core::EventRecurrence {
                rrule: "FREQ=WEEKLY;UNTIL=20260824T065959Z".into(),
                exceptions: vec![],
            }),
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec![],
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            etag: None,
            organizer: None,
            attendee_responses: vec![],
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    /// Graph read the truncate and turned it down whole: a refusal, so a split
    /// takes its new part back (decision 144).
    #[tokio::test]
    async fn an_update_graph_turned_down_is_a_refusal() {
        let mut server = Server::new_async().await;
        let _get = server
            .mock("GET", "/me/events/ev-1")
            .with_status(200)
            .with_body(SINGLE)
            .create_async()
            .await;
        let _patch = server
            .mock("PATCH", "/me/events/ev-1")
            .with_status(400)
            .with_body(r#"{"error":{"code":"ErrorInvalidRequest"}}"#)
            .create_async()
            .await;
        let err = adapter_for(&server)
            .update_event(truncated_master())
            .await
            .unwrap_err();
        // An answer without a message of its own gives the status alone.
        assert_eq!(
            (err.code(), err.message()),
            ("forbidden", "server-refused: HTTP 400")
        );
        assert_eq!(err.refusal(), Some(cal_core::WriteRefusal::ServerRefused));
    }

    /// A 429 is a busy Graph, never the server refusing the change: trying
    /// later helps (decision 270). A 400 stays the refusal.
    #[tokio::test]
    async fn a_throttled_update_is_a_busy_provider() {
        let mut server = Server::new_async().await;
        let _get = server
            .mock("GET", "/me/events/ev-1")
            .with_status(200)
            .with_body(SINGLE)
            .create_async()
            .await;
        let _patch = server
            .mock("PATCH", "/me/events/ev-1")
            .with_status(429)
            .with_header("retry-after", "7")
            .with_body(r#"{"error":{"code":"TooManyRequests","message":"slow down"}}"#)
            .create_async()
            .await;
        let err = adapter_for(&server)
            .update_event(truncated_master())
            .await
            .unwrap_err();
        // The wait Graph named goes with it (§9.4.5a).
        assert_eq!(err.message(), "provider-busy: http-429 wait=7");
        assert_eq!(err.provider_wait(), Some(std::time::Duration::from_secs(7)));
        // Graph throttles per mailbox.
        assert_eq!(
            err.busy().map(|busy| busy.reach),
            Some(cal_core::BusyReach::Account)
        );
    }

    /// Graph may name the wait as an HTTP date; a date already past, or `0`,
    /// names none, yet a 503 to a read with it is still a busy Graph.
    #[test]
    fn a_wait_named_as_a_date_is_read() {
        let mut headers = reqwest::header::HeaderMap::new();
        let later = (chrono::Utc::now() + chrono::Duration::minutes(2)).to_rfc2822();
        headers.insert(reqwest::header::RETRY_AFTER, later.parse().unwrap());
        let wait = api::retry_after(&headers).unwrap();
        assert!(wait > std::time::Duration::from_secs(110), "{wait:?}");
        assert!(wait <= std::time::Duration::from_secs(120), "{wait:?}");
        let busy = to_core_error(api::answer_error(503, Some(wait), "later", false));
        // Whole seconds, rounded up: the date drops the fraction of a second,
        // and the clock moves on between the two readings.
        let named = busy.provider_wait().map(|w| w.as_secs());
        assert!(matches!(named, Some(119..=120)), "{named:?}");
        let earlier = (chrono::Utc::now() - chrono::Duration::minutes(2)).to_rfc2822();
        for none_ahead in [earlier.as_str(), "0", "soon"] {
            headers.insert(reqwest::header::RETRY_AFTER, none_ahead.parse().unwrap());
            let wait = api::retry_after(&headers);
            assert_eq!(wait, Some(std::time::Duration::ZERO), "{none_ahead}");
            let busy = to_core_error(api::answer_error(503, wait, "later", false));
            assert!(busy.is_provider_busy(), "{none_ahead}: {busy:?}");
            assert_eq!(busy.provider_wait(), None, "{none_ahead}");
        }
        assert_eq!(api::retry_after(&reqwest::header::HeaderMap::new()), None);
    }

    /// A busy Graph for the read before the update: nothing is sent, and the
    /// save says busy, rather than flattening the description for it.
    #[tokio::test]
    async fn a_busy_read_before_an_update_sends_no_patch() {
        let mut server = Server::new_async().await;
        let _get = server
            .mock("GET", "/me/events/ev-1")
            .with_status(429)
            .create_async()
            .await;
        let patch = server
            .mock("PATCH", "/me/events/ev-1")
            .with_status(200)
            .expect(0)
            .create_async()
            .await;
        let err = adapter_for(&server)
            .update_event(truncated_master())
            .await
            .unwrap_err();
        assert!(err.is_provider_busy(), "{err:?}");
        patch.assert_async().await;
    }

    /// An event that does not repeat is read alone, as its calendar's read gives
    /// it. A series is not: its changed occurrences would be missing.
    #[tokio::test]
    async fn one_event_is_read_again_and_a_series_is_not() {
        let repeating = SINGLE.replace(
            "\"isAllDay\": false,",
            r#""isAllDay": false, "type": "seriesMaster",
            "recurrence": {
                "pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["monday"]},
                "range": {"type": "noEnd", "startDate": "2026-05-25"}
            },"#,
        );
        let asked = Event {
            recurrence: None,
            ..truncated_master()
        };
        for (body, read) in [(SINGLE, true), (repeating.as_str(), false)] {
            let mut server = Server::new_async().await;
            let _get = server
                .mock("GET", "/me/events/ev-1")
                .with_status(200)
                .with_body(body)
                .create_async()
                .await;
            let rows = adapter_for(&server).get_series_rows(&asked).await;
            match rows {
                Ok(rows) if read => {
                    let [row] = rows.as_slice() else {
                        panic!("one row: {rows:?}");
                    };
                    assert_eq!((row.title.as_str(), row.id.as_str()), ("Moved", "ev-1"));
                    assert_eq!(row.calendar_id, asked.calendar_id);
                }
                Err(CoreError::Unsupported(_)) if !read => {}
                other => panic!("{other:?}"),
            }
            let (adapter, series) = (adapter_for(&server), truncated_master());
            let series = adapter.get_series_rows(&series).await;
            assert!(matches!(series, Err(CoreError::Unsupported(_))));
        }
    }

    /// A 503 with `Retry-After` is busy where the request writes nothing,
    /// and unsure where it writes: a write answered so may have been carried
    /// out (critique P23).
    #[test]
    fn a_503_with_a_wait_is_busy_only_where_nothing_is_written() {
        let wait = Some(std::time::Duration::from_secs(5));
        assert!(matches!(
            api::answer_error(503, wait, "later", false),
            GraphError::Busy {
                detail: cal_core::BusyDetail::Unavailable,
                ..
            }
        ));
        assert!(matches!(
            api::answer_error(503, wait, "later", true),
            GraphError::Http { status: 503, .. }
        ));
        assert!(matches!(
            api::answer_error(503, None, "down", false),
            GraphError::Http { status: 503, .. }
        ));
        let write = to_core_error(api::answer_error(503, wait, "later", true));
        assert!(matches!(write, CoreError::Protocol(_)), "{write:?}");
        assert!(!write.never_landed());
    }

    /// `/cancel` landed and moved the meeting to Deleted Items; a busy Graph
    /// for the DELETE that follows asks for what is done (critique P8).
    #[tokio::test]
    async fn a_busy_delete_after_cancel_is_done() {
        let mut server = Server::new_async().await;
        let _cancel = server
            .mock("POST", "/me/events/ev-x/cancel")
            .with_status(202)
            .create_async()
            .await;
        let del = server
            .mock("DELETE", "/me/events/ev-x")
            .with_status(429)
            .create_async()
            .await;
        adapter_for(&server)
            .delete_event(&ItemRef::new("cal", "ev-x"), true)
            .await
            .unwrap();
        del.assert_async().await;
    }

    /// `/cancel` landed and mailed every attendee; a DELETE that fails after
    /// it otherwise is a later step's, never "nothing was changed" (review
    /// round 18 of #128).
    #[tokio::test]
    async fn a_refused_delete_after_cancel_did_change_something() {
        let mut server = Server::new_async().await;
        let _cancel = server
            .mock("POST", "/me/events/ev-x/cancel")
            .with_status(202)
            .create_async()
            .await;
        let _del = server
            .mock("DELETE", "/me/events/ev-x")
            .with_status(409)
            .create_async()
            .await;
        let err = adapter_for(&server)
            .delete_event(&ItemRef::new("cal", "ev-x"), true)
            .await
            .unwrap_err();
        assert!(!err.never_landed(), "{err:?}");
    }

    /// The token endpoint turning a refresh away for throttling is a busy
    /// provider, never a sign-in failure: no new sign-in helps.
    #[tokio::test]
    async fn a_throttled_token_refresh_is_a_busy_provider() {
        let mut server = Server::new_async().await;
        let _expired = server
            .mock("GET", "/me/calendars")
            .with_status(401)
            .create_async()
            .await;
        let _token = server
            .mock("POST", "/token")
            .with_status(429)
            .with_header("retry-after", "30")
            .create_async()
            .await;
        let err = adapter_for(&server).list_calendars().await.unwrap_err();
        assert!(err.is_provider_busy(), "{err:?}");
        // The token endpoint's wait goes with the busy refusal (§9.4.5a).
        assert_eq!(
            err.provider_wait(),
            Some(std::time::Duration::from_secs(30)),
            "{err:?}"
        );
    }

    const PATCH_PATH: &str = r"^/me/events/ev-1$";

    /// A token endpoint that answers anything but a refusal turned the
    /// renewal away, not the change: the delete was not carried out, and is
    /// neither done nor unsure.
    #[tokio::test]
    async fn a_failed_token_refresh_during_a_delete_is_no_answer_about_the_event() {
        for status in [404, 410, 500] {
            let mut server = Server::new_async().await;
            let _delete = server
                .mock("DELETE", "/me/events/EV")
                .with_status(401)
                .create_async()
                .await;
            let _token = server
                .mock("POST", "/token")
                .with_status(status)
                .create_async()
                .await;
            let err = adapter_for(&server)
                .delete_event(&ItemRef::new("cal", "EV"), false)
                .await
                .unwrap_err();
            assert_eq!(err.class(), cal_core::ErrorClass::Unreached, "{err:?}");
        }
    }

    /// The save met an expired access token, and the token endpoint refused
    /// the refresh (a revoked grant answers 400 `invalid_grant`): a sign-in
    /// failure, as the error the user can act on — not the calendar server
    /// refusing the change.
    #[tokio::test]
    async fn a_refused_token_refresh_during_an_update_is_a_sign_in_failure() {
        let mut server = Server::new_async().await;
        let _get = server
            .mock("GET", "/me/events/ev-1")
            .with_status(200)
            .with_body(SINGLE)
            .create_async()
            .await;
        let _write = server
            .mock("PATCH", Matcher::Regex(PATCH_PATH.into()))
            .with_status(401)
            .create_async()
            .await;
        let _token = server
            .mock("POST", "/token")
            .with_status(400)
            .with_body(r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#)
            .create_async()
            .await;
        let err = adapter_for(&server)
            .update_event(truncated_master())
            .await
            .unwrap_err();
        match err {
            CoreError::Authentication(msg) => assert!(msg.contains("invalid_grant"), "{msg}"),
            other => panic!("expected a sign-in failure, got {other:?}"),
        }
    }

    /// `/cancel` moves the event to Deleted Items, which gives it a new id: the
    /// DELETE that follows may find nothing, and that is the event gone.
    #[tokio::test]
    async fn a_delete_that_finds_nothing_after_the_cancel_is_done() {
        let mut server = Server::new_async().await;
        let _cancel = server
            .mock("POST", "/me/events/ev-1/cancel")
            .with_status(202)
            .create_async()
            .await;
        let _delete = server
            .mock("DELETE", "/me/events/ev-1")
            .with_status(404)
            .create_async()
            .await;
        adapter_for(&server)
            .delete_event(&ItemRef::new("cal", "ev-1"), true)
            .await
            .expect("cancelled, and gone");
    }

    /// ...but only after a cancel: without one, a 404 is an event not found,
    /// and after one, any other failure is still a failure — a later step's,
    /// which may have changed something (review round 18 of #128).
    #[tokio::test]
    async fn a_delete_that_finds_nothing_without_a_cancel_is_not_found() {
        let mut server = Server::new_async().await;
        let _delete = server
            .mock("DELETE", "/me/events/ev-1")
            .with_status(404)
            .create_async()
            .await;
        let err = adapter_for(&server)
            .delete_event(&ItemRef::new("cal", "ev-1"), false)
            .await
            .unwrap_err();
        assert!(matches!(err, CoreError::NotFound(_)), "{err:?}");

        let mut server = Server::new_async().await;
        let _cancel = server
            .mock("POST", "/me/events/ev-1/cancel")
            .with_status(202)
            .create_async()
            .await;
        let _delete = server
            .mock("DELETE", "/me/events/ev-1")
            .with_status(500)
            .create_async()
            .await;
        let err = adapter_for(&server)
            .delete_event(&ItemRef::new("cal", "ev-1"), true)
            .await
            .unwrap_err();
        assert_eq!(err.partly_saved_step(), Some("delete"), "{err:?}");
        assert_eq!(err.code(), "network", "{err:?}");
        assert!(!err.never_landed(), "{err:?}");
    }

    fn adapter_for(server: &Server) -> MicrosoftGraphAdapter {
        let mut adapter = MicrosoftGraphAdapter::new(
            "client".into(),
            "common".into(),
            TokenSet {
                access_token: "tok".into(),
                refresh_token: Some("refresh".into()),
                expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
                scope: None,
            },
        );
        adapter.state.api_base = server.url();
        adapter.state.token_url = format!("{}/token", server.url());
        adapter
    }

    fn range() -> DateRange {
        DateRange::new(
            chrono::Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
            chrono::Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap(),
        )
    }

    /// The front of an events token this build mints: the CLDR table and
    /// Microsoft's shared rule an event's zones were read with (G3), spelled
    /// here on its own so a change to the adapter's shows.
    fn marked(link: &str) -> String {
        format!(
            "zt-{}.{}.{}:{link}",
            cal_core::windows_zone::TABLE_ID,
            microsoft_zones::READ_RULE,
            crate::mapping::READING_RULE
        )
    }

    fn one_event_with_delta_link(link: &str) -> String {
        r##"{
          "value": [
            {"id":"e1","subject":"One","isAllDay":false,"isReminderOn":false,
             "start":{"dateTime":"2026-05-10T08:00:00","timeZone":"UTC"},
             "end":{"dateTime":"2026-05-10T09:00:00","timeZone":"UTC"}}
          ],
          "@odata.deltaLink": "DELTA_LINK"
        }"##
        .replace("DELTA_LINK", link)
    }

    #[tokio::test]
    async fn no_token_does_full_resync_and_returns_delta_link() {
        let mut server = Server::new_async().await;
        let link = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT1",
            server.url()
        );
        server
            .mock(
                "GET",
                Matcher::Regex(
                    r"^/me/calendars/cal-1/calendarView/delta\?startDateTime=".to_string(),
                ),
            )
            .with_status(200)
            .with_body(one_event_with_delta_link(&link))
            .create_async()
            .await;

        let cs = adapter_for(&server)
            .get_events_delta("cal-1", range(), None)
            .await
            .unwrap();
        assert!(cs.full_resync);
        assert_eq!(cs.changes.len(), 1);
        assert!(cs.deletions.is_empty());
        assert_eq!(cs.new_token, Some(marked(&link)));
    }

    /// G3, H4: a token minted under another table, shared rule or Graph
    /// reading, one from before Graph named its own reading (2b and earlier),
    /// or a bare delta link from a build before the marker, reads the
    /// calendar again, so every event is read by this build's rules; the
    /// delta link behind it is never followed.
    #[tokio::test]
    async fn a_token_from_another_reading_reads_the_calendar_again() {
        let mut server = Server::new_async().await;
        let prev = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT1",
            server.url()
        );
        let fresh = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT2",
            server.url()
        );
        let followed = server
            .mock("GET", Matcher::Regex(r"deltatoken=DT1".to_string()))
            .expect(0)
            .create_async()
            .await;
        let full = server
            .mock(
                "GET",
                Matcher::Regex(
                    r"^/me/calendars/cal-1/calendarView/delta\?startDateTime=".to_string(),
                ),
            )
            .with_status(200)
            .with_body(one_event_with_delta_link(&fresh))
            .expect(5)
            .create_async()
            .await;

        let reading = crate::mapping::READING_RULE;
        let other_table = format!(
            "zt-0000000000000000.{}.{reading}:{prev}",
            microsoft_zones::READ_RULE
        );
        let other_rule = format!(
            "zt-{}.{}.{reading}:{prev}",
            cal_core::windows_zone::TABLE_ID,
            microsoft_zones::READ_RULE + 1
        );
        let other_reading = format!(
            "zt-{}.{}.{}:{prev}",
            cal_core::windows_zone::TABLE_ID,
            microsoft_zones::READ_RULE,
            reading + 1
        );
        let before_its_own_reading = format!(
            "zt-{}.{}:{prev}",
            cal_core::windows_zone::TABLE_ID,
            microsoft_zones::READ_RULE
        );
        for token in [
            other_table,
            other_rule,
            other_reading,
            before_its_own_reading,
            prev.clone(),
        ] {
            let cs = adapter_for(&server)
                .get_events_delta("cal-1", range(), Some(&token))
                .await
                .unwrap();
            assert!(cs.full_resync, "{token}");
            assert_eq!(cs.new_token, Some(marked(&fresh)), "{token}");
        }
        followed.assert_async().await;
        full.assert_async().await;
    }

    /// Every write answered 403 is Graph refusing it, with its reason: no
    /// sign-in would help. A read answered 403 stays a sign-in failure.
    #[tokio::test]
    async fn a_403_is_a_refusal_to_a_write_and_a_sign_in_to_a_read() {
        let mut server = Server::new_async().await;
        for method in ["DELETE", "GET"] {
            server
                .mock(method, Matcher::Any)
                .with_status(403)
                .with_body(
                    r#"{"error":{"code":"ErrorAccessDenied","message":"Access is denied."}}"#,
                )
                .create_async()
                .await;
        }
        let adapter = adapter_for(&server);
        for refused in [
            adapter
                .delete_event(&ItemRef::new("cal", "ev-x"), false)
                .await
                .unwrap_err(),
            adapter
                .delete_contact(&ItemRef::new("book", "c-1"))
                .await
                .unwrap_err(),
        ] {
            assert_eq!(
                (refused.code(), refused.message()),
                ("forbidden", "server-refused: HTTP 403: Access is denied.")
            );
            assert_eq!(
                refused.refusal(),
                Some(cal_core::WriteRefusal::ServerRefused)
            );
        }
        let read = adapter.list_calendars().await.unwrap_err();
        assert!(matches!(read, CoreError::Authentication(_)), "{read:?}");
    }

    #[tokio::test]
    async fn cancel_non_organizer_falls_back_to_plain_delete() {
        // send_cancellations=true from a NON-organizer surface: Graph's
        // organizer-only /cancel returns 4xx, and delete_event must still remove
        // the event via a plain DELETE rather than aborting (regression guard).
        let mut server = Server::new_async().await;
        let cancel = server
            .mock("POST", "/me/events/ev-x/cancel")
            .with_status(403)
            .with_body(
                r#"{"error":{"code":"ErrorCannotCancelMeetingForNonOrganizer","message":"no"}}"#,
            )
            .create_async()
            .await;
        let del = server
            .mock("DELETE", "/me/events/ev-x")
            .with_status(204)
            .create_async()
            .await;
        adapter_for(&server)
            .delete_event(&ItemRef::new("cal", "ev-x"), true)
            .await
            .unwrap();
        cancel.assert_async().await;
        del.assert_async().await;
    }

    #[tokio::test]
    async fn cancel_throttled_propagates_and_does_not_delete() {
        // A TRANSIENT /cancel failure (429/5xx) must NOT fall through to a plain
        // delete — that would drop the cancellation and remove the meeting
        // anyway. It propagates so the caller can retry.
        let mut server = Server::new_async().await;
        server
            .mock("POST", "/me/events/ev-x/cancel")
            .with_status(429)
            .with_body(r#"{"error":{"code":"TooManyRequests","message":"slow down"}}"#)
            .create_async()
            .await;
        // No DELETE mock: if delete_event wrongly falls back, the request 501s
        // (mockito default) and the test still fails on the unwrap_err shape —
        // but the intent is that DELETE is never issued.
        let err = adapter_for(&server)
            .delete_event(&ItemRef::new("cal", "ev-x"), true)
            .await
            .unwrap_err();
        // 429 → a busy provider (decision 270), NOT swallowed.
        assert!(err.is_provider_busy(), "{err:?}");
    }

    #[tokio::test]
    async fn token_does_incremental_with_changes_and_removals() {
        let mut server = Server::new_async().await;
        let prev = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT1",
            server.url()
        );
        let next = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT2",
            server.url()
        );
        let body = r##"{
          "value": [
            {"id":"e1","subject":"Updated","isAllDay":false,"isReminderOn":false,
             "start":{"dateTime":"2026-05-10T08:00:00","timeZone":"UTC"},
             "end":{"dateTime":"2026-05-10T09:00:00","timeZone":"UTC"}},
            {"id":"e2","@removed":{"reason":"deleted"}}
          ],
          "@odata.deltaLink": "NEXT_LINK"
        }"##
        .replace("NEXT_LINK", &next);
        server
            .mock("GET", Matcher::Regex(r"deltatoken=DT1".to_string()))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;

        let cs = adapter_for(&server)
            .get_events_delta("cal-1", range(), Some(&marked(&prev)))
            .await
            .unwrap();
        assert!(!cs.full_resync);
        assert_eq!(
            cs.changes.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["e1"]
        );
        assert_eq!(cs.deletions, vec!["e2".to_string()]);
        assert_eq!(cs.new_token, Some(marked(&next)));
    }

    #[tokio::test]
    async fn expired_link_410_falls_back_to_full_resync() {
        let mut server = Server::new_async().await;
        let stale = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=STALE",
            server.url()
        );
        let fresh = format!(
            "{}/me/calendars/cal-1/calendarView/delta?$deltatoken=DT3",
            server.url()
        );
        // Incremental call with the stale link → 410.
        server
            .mock("GET", Matcher::Regex(r"deltatoken=STALE".to_string()))
            .with_status(410)
            .with_body(r#"{"error":{"code":"syncStateNotFound"}}"#)
            .create_async()
            .await;
        // Recovery: a fresh full window delta with a new link.
        server
            .mock(
                "GET",
                Matcher::Regex(
                    r"^/me/calendars/cal-1/calendarView/delta\?startDateTime=".to_string(),
                ),
            )
            .with_status(200)
            .with_body(one_event_with_delta_link(&fresh))
            .create_async()
            .await;

        let cs = adapter_for(&server)
            .get_events_delta("cal-1", range(), Some(&marked(&stale)))
            .await
            .unwrap();
        assert!(cs.full_resync);
        assert_eq!(cs.changes.len(), 1);
        assert_eq!(cs.new_token, Some(marked(&fresh)));
    }

    fn one_contact_with_delta_link(link: &str) -> String {
        r##"{
          "value": [ {"id":"c1","displayName":"Alice"} ],
          "@odata.deltaLink": "DELTA_LINK"
        }"##
        .replace("DELTA_LINK", link)
    }

    #[tokio::test]
    async fn no_token_does_full_contacts_resync() {
        let mut server = Server::new_async().await;
        let link = format!(
            "{}/me/contactFolders/folder-1/contacts/delta?$deltatoken=DC1",
            server.url()
        );
        server
            .mock(
                "GET",
                Matcher::Regex(r"^/me/contactFolders/folder-1/contacts/delta".to_string()),
            )
            .with_status(200)
            .with_body(one_contact_with_delta_link(&link))
            .create_async()
            .await;

        let cs = adapter_for(&server)
            .get_contacts_delta("folder-1", None)
            .await
            .unwrap();
        assert!(cs.full_resync);
        assert_eq!(
            cs.changes.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["c1"]
        );
        assert!(cs.deletions.is_empty());
        assert_eq!(cs.new_token.as_deref(), Some(link.as_str()));
    }

    #[tokio::test]
    async fn token_does_incremental_contacts_with_changes_and_removals() {
        let mut server = Server::new_async().await;
        let prev = format!(
            "{}/me/contactFolders/folder-1/contacts/delta?$deltatoken=DC1",
            server.url()
        );
        let next = format!(
            "{}/me/contactFolders/folder-1/contacts/delta?$deltatoken=DC2",
            server.url()
        );
        let body = r##"{
          "value": [
            {"id":"c1","displayName":"Alice Cooper"},
            {"id":"c2","@removed":{"reason":"deleted"}}
          ],
          "@odata.deltaLink": "NEXT_LINK"
        }"##
        .replace("NEXT_LINK", &next);
        server
            .mock("GET", Matcher::Regex(r"deltatoken=DC1".to_string()))
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;

        let cs = adapter_for(&server)
            .get_contacts_delta("folder-1", Some(&prev))
            .await
            .unwrap();
        assert!(!cs.full_resync);
        assert_eq!(
            cs.changes.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["c1"]
        );
        // A contact's id is already its native id — emit it bare.
        assert_eq!(cs.deletions, vec!["c2".to_string()]);
        assert_eq!(cs.new_token.as_deref(), Some(next.as_str()));
    }

    #[tokio::test]
    async fn expired_contacts_link_410_falls_back_to_full_resync() {
        let mut server = Server::new_async().await;
        let stale = format!(
            "{}/me/contactFolders/folder-1/contacts/delta?$deltatoken=STALE",
            server.url()
        );
        let fresh = format!(
            "{}/me/contactFolders/folder-1/contacts/delta?$deltatoken=DC3",
            server.url()
        );
        // Incremental call with the stale link → 410.
        server
            .mock("GET", Matcher::Regex(r"deltatoken=STALE".to_string()))
            .with_status(410)
            .with_body(r#"{"error":{"code":"syncStateNotFound"}}"#)
            .create_async()
            .await;
        // Recovery: a fresh full folder delta (carries $select, no token).
        server
            .mock(
                "GET",
                Matcher::Regex(r"contacts/delta.*select=".to_string()),
            )
            .with_status(200)
            .with_body(one_contact_with_delta_link(&fresh))
            .create_async()
            .await;

        let cs = adapter_for(&server)
            .get_contacts_delta("folder-1", Some(&stale))
            .await
            .unwrap();
        assert!(cs.full_resync);
        assert_eq!(cs.changes.len(), 1);
        assert_eq!(cs.new_token.as_deref(), Some(fresh.as_str()));
    }

    #[tokio::test]
    async fn suggested_people_list_has_no_delta() {
        let server = Server::new_async().await;
        // The synthetic /me/people-backed list can't delta — it must
        // surface Unsupported so the host falls back to a full read.
        let err = adapter_for(&server)
            .get_contacts_delta(crate::contacts::GRAPH_SUGGESTED_PEOPLE_LIST_ID, None)
            .await
            .unwrap_err();
        assert!(matches!(err, CoreError::Unsupported(_)));
    }
}
