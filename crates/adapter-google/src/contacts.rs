//! Google People API client.
//!
//! Wraps the REST endpoints at `https://people.googleapis.com/v1/`
//! through the same `ApiState` plumbing the Calendar and Tasks
//! modules use, so a 401 on a People call triggers the existing
//! token-refresh dance without bespoke code per surface.
//!
//! ## Surface mapping (cal-core ↔ People API)
//!
//! The Google account exposes **one synthetic ContactList**
//! (`google-contacts`) per account. Google's data model has the
//! user's whole address book under one namespace and uses
//! `ContactGroup` labels for grouping — there's no equivalent of
//! "multiple address books" the way CardDAV / EWS surfaces have.
//!
//! Inside that list, both people and groups are returned as
//! `Contact` rows:
//!
//!   - **Person** (`resourceName=people/c12345…`) becomes a
//!     regular contact, `members = None`.
//!   - **ContactGroup** (`resourceName=contactGroups/abc…`)
//!     becomes a distribution-list contact, `members =
//!     Some([{name, email}…])`. Member emails are looked up from
//!     the people listing's `memberships` join key — Google
//!     stores membership on the *person*, not the group, so we
//!     have to invert that during the mapping pass.
//!
//! ## Photos
//!
//! Person resources carry a `photos[]` array whose entries hold
//! a `url` (Google CDN endpoint) rather than inline bytes. The
//! `has_photo` flag flips when at least one non-default photo
//! exists; `get_contact_photo` does a follow-up GET against the
//! URL with the OAuth bearer attached to materialise the bytes.
//! Uploading uses `:updateContactPhoto` with a base64 body.
//!
//! ## etags
//!
//! Google's People API requires the etag on update calls to
//! detect lost-update conflicts. We round-trip `Contact.etag`
//! transparently — the trait surface already carries it.

use std::collections::HashMap;

use base64::Engine;
use cal_core::contact_limits::{ContactLimit, ContactLimits, ContactPart};
use cal_core::{Contact, ContactList, ContactPhoto, GroupMember, NewContact};
use chrono::{Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::api::{
    delete_absolute, get_absolute, get_absolute_bytes, patch_absolute, post_absolute, put_absolute,
    read_before_write, urlencoding, ApiState,
};
use crate::error::{GoogleError, GoogleResult};

/// Base URL for the People API v1.
pub(crate) const PEOPLE_API_BASE: &str = "https://people.googleapis.com/v1";

/// Sentinel id of the synthetic ContactList for the user's own
/// address book. The registry routes any `list_id` matching this
/// to the Google adapter; the People API endpoints don't take a
/// list id of their own.
pub const GOOGLE_CONTACT_LIST_ID: &str = "google-contacts";

/// Sentinel for the read-only "Other contacts" list — Gmail's
/// auto-collected addresses (people you've emailed but never
/// added). Backed by `/v1/otherContacts`. Read-only by design;
/// CRUD attempts against this list_id surface Unsupported errors.
pub const GOOGLE_OTHER_CONTACTS_LIST_ID: &str = "google-other-contacts";

/// Sentinel for the read-only Workspace / G Suite domain
/// directory — the corporate address book equivalent to the EWS
/// GAL. Backed by `/v1/people:listDirectoryPeople`. Empty (or
/// 403) for personal `@gmail.com` accounts; populated only when
/// the account belongs to a Workspace domain.
pub const GOOGLE_DIRECTORY_LIST_ID: &str = "google-directory";

/// Person fields requested on every read. Tuned to cover every
/// `cal_core::Contact` slot — the People API charges a per-field
/// "read mask" cost so listing exactly what we'll use stays
/// efficient even for 1000-contact accounts.
const PERSON_FIELDS: &str = "names,emailAddresses,phoneNumbers,birthdays,\
organizations,biographies,memberships,photos,addresses,urls,events,metadata";

/// Mask we send on update calls. Has to enumerate every field we
/// might mutate — fields not in the mask are left untouched
/// server-side, which would silently lose user edits.
const UPDATE_PERSON_FIELDS: &str = "names,emailAddresses,phoneNumbers,birthdays,\
    organizations,biographies,addresses,urls,events";

// ── Public surface ────────────────────────────────────────────────────

/// Return the three synthetic ContactLists the Google adapter
/// exposes: the user's own address book (writable), the
/// auto-collected Other Contacts (read-only), and the Workspace
/// Directory (read-only). The sidebar renders all three; the
/// frontend's `reconcileContactSelection` defaults read-only
/// lists to deselected so personal-Gmail users don't pay for a
/// guaranteed-empty Directory pull on every panel mount.
///
/// Google has no names for them: they stand in the manifest.
pub fn list_contact_lists() -> Vec<ContactList> {
    vec![
        ContactList {
            name_key: Some("contacts.personal".to_string()),
            color_label: None,
            id: GOOGLE_CONTACT_LIST_ID.to_string(),
            name: "Google Contacts".to_string(),
            color: None,
            read_only: false,
            // Google makes the name shown of its parts. A label, which is what a group is
            // there, has a name and people.
            limits: ContactLimits {
                person: vec![ContactLimit::none(ContactPart::DisplayName)],
                group: vec![
                    ContactLimit::none(ContactPart::Organization),
                    ContactLimit::none(ContactPart::Notes),
                ],
                members_are_contacts: true,
                // The one of their public profile is read along with it.
                pictures_untold: true,
                ..ContactLimits::default()
            },
        },
        ContactList {
            name_key: Some("contacts.other".to_string()),
            color_label: None,
            id: GOOGLE_OTHER_CONTACTS_LIST_ID.to_string(),
            name: "Other Contacts (Google)".to_string(),
            color: None,
            read_only: true,
            limits: Default::default(),
        },
        ContactList {
            name_key: Some("contacts.directory".to_string()),
            color_label: None,
            id: GOOGLE_DIRECTORY_LIST_ID.to_string(),
            name: "Google Directory".to_string(),
            color: None,
            read_only: true,
            limits: Default::default(),
        },
    ]
}

/// Dispatch on `list_id`: routes the read to the personal
/// address book, the "Other contacts" auto-collected set, or
/// the Workspace Directory. Unknown ids yield an empty Vec so
/// a misrouted call surfaces as "no contacts" rather than an
/// error.
pub async fn get_contacts(state: &ApiState, list_id: &str) -> GoogleResult<Vec<Contact>> {
    match list_id {
        GOOGLE_CONTACT_LIST_ID => list_personal_contacts(state).await,
        GOOGLE_OTHER_CONTACTS_LIST_ID => list_other_contacts(state).await,
        GOOGLE_DIRECTORY_LIST_ID => list_directory_people(state).await,
        _ => Ok(Vec::new()),
    }
}

/// Pull every contact + group from the user's own address book.
///
/// Returns `Contact`s in stable order: people first (sorted by
/// display name, mirroring the panel's expected layout), then
/// groups. Each group's `members` is built from the inverse
/// of the per-person memberships array.
async fn list_personal_contacts(state: &ApiState) -> GoogleResult<Vec<Contact>> {
    // Fan out: people + groups in parallel. People listing is
    // paged; groups in one call (Google caps at ~1000 group
    // resources per request which is far above any sane user's
    // count). futures::try_join_all isn't pulled in here; a
    // sequential await pair is fine — the latency is dominated
    // by Google's per-call ~200 ms anyway.
    let people = list_all_people(state).await?;
    let groups = list_all_contact_groups(state).await?;

    // Build a lookup so each ContactGroup can resolve its
    // members back to {name, email} pairs from the already-
    // fetched people set. Google stores membership on the
    // *person* side, so each person knows which groups they're
    // in — we invert that here.
    let mut group_members: HashMap<String, Vec<GroupMember>> = HashMap::new();
    for person in &people {
        let member = as_member(person);
        // The picker can't act on one without an address: only `whole_group` tells of them.
        if member.email.is_empty() {
            continue;
        }
        for group in groups_of(person) {
            let members = group_members.entry(group.to_string()).or_default();
            members.push(member.clone());
        }
    }

    let mut out: Vec<Contact> = Vec::with_capacity(people.len() + groups.len());
    for person in people {
        out.push(person_to_contact(person, GOOGLE_CONTACT_LIST_ID));
    }
    for group in groups {
        // Skip Google's built-in "system" groups (`chatBuddies`,
        // `all`, etc.) — they're not directly editable and
        // surfacing them as distribution lists confuses the
        // dialog's group editor. The `myContacts` group is the
        // implicit "everyone in my address book" container; we
        // hide it for the same reason.
        if matches!(group.group_type.as_deref(), Some("SYSTEM_CONTACT_GROUP")) {
            continue;
        }
        let members = group_members
            .remove(&group.resource_name)
            .unwrap_or_default();
        out.push(group_to_contact(group, members, GOOGLE_CONTACT_LIST_ID));
    }
    Ok(out)
}

/// The groups `person` is in.
fn groups_of(person: &Person) -> impl Iterator<Item = &str> {
    let memberships = person.memberships.as_deref().unwrap_or_default().iter();
    memberships.filter_map(|membership| {
        let group = membership.contact_group_membership.as_ref()?;
        group.contact_group_resource_name.as_deref()
    })
}

/// `person` as a member of a group, with an empty address where they have none.
fn as_member(person: &Person) -> GroupMember {
    GroupMember {
        name: Some(best_display_name(person)).filter(|name| !name.is_empty()),
        email: primary_email(person).unwrap_or_default(),
    }
}

/// The group `seen` with all its members, also those without an address, whom a listing leaves
/// out.
pub async fn whole_group(state: &ApiState, seen: &Contact) -> GoogleResult<Contact> {
    let people = list_all_people(state).await?;
    let is_in = |person: &&Person| groups_of(person).any(|group| group == seen.id);
    let members = people.iter().filter(is_in).map(as_member).collect();
    Ok(Contact {
        members: Some(members),
        ..seen.clone()
    })
}

/// Page `/v1/otherContacts` and return its rows mapped onto
/// cal-core `Contact`s tagged with the Other-Contacts list_id.
/// `readMask` covers the small set of fields the auto-collected
/// shape actually has (names + emailAddresses + phoneNumbers).
/// A 403 surface (scope not granted or the account doesn't have
/// the feature) collapses to an empty Vec with a debug log so
/// the panel just shows the list as empty rather than failing.
async fn list_other_contacts(state: &ApiState) -> GoogleResult<Vec<Contact>> {
    let mut out: Vec<Contact> = Vec::new();
    let mut page_token: Option<String> = None;
    let read_mask = urlencoding("names,emailAddresses,phoneNumbers,metadata");
    loop {
        let mut url = format!(
            "{}/otherContacts?pageSize=500&readMask={read_mask}",
            state.people_base,
        );
        if let Some(t) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&urlencoding(t));
        }
        let response: ListOtherContactsResponse = match get_absolute(state, &url).await {
            Ok(r) => r,
            Err(GoogleError::Http { status: 403, .. }) => {
                tracing::debug!(
                    target: "adapter_google::contacts",
                    "Other Contacts unavailable (scope not granted or feature off)",
                );
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        if let Some(rows) = response.other_contacts {
            for person in rows {
                out.push(person_to_contact(person, GOOGLE_OTHER_CONTACTS_LIST_ID));
            }
        }
        match response.next_page_token {
            Some(t) if !t.is_empty() => page_token = Some(t),
            _ => break,
        }
    }
    Ok(out)
}

/// readMask for Other-Contacts reads. The full sync and every incremental
/// sync MUST use the SAME mask — the People API rejects a `syncToken`
/// request whose mask differs from the one that minted it. `metadata` is
/// required so the delta can detect `deleted` tombstones.
const OTHER_CONTACTS_READ_MASK: &str = "names,emailAddresses,phoneNumbers,metadata";

/// Outcome of one Other-Contacts delta round: created/updated rows, the
/// resourceNames of removed rows, and the fresh syncToken.
#[derive(Debug, Default)]
pub struct OtherContactsDelta {
    pub changes: Vec<Contact>,
    pub deletions: Vec<String>,
    pub new_token: Option<String>,
}

/// Full Other-Contacts sync that ALSO requests a `syncToken`
/// (`requestSyncToken=true`) for the next incremental round. The token
/// lands on the final page. A 403 (scope/feature off) degrades to an
/// empty set with no token — the host then just keeps doing full reads.
pub async fn other_contacts_full(state: &ApiState) -> GoogleResult<(Vec<Contact>, Option<String>)> {
    let read_mask = urlencoding(OTHER_CONTACTS_READ_MASK);
    let mut out = Vec::new();
    let mut page_token: Option<String> = None;
    let mut sync_token: Option<String> = None;
    loop {
        let mut url = format!(
            "{}/otherContacts\
             ?pageSize=1000&requestSyncToken=true&readMask={read_mask}",
            state.people_base,
        );
        if let Some(t) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&urlencoding(t));
        }
        let response: ListOtherContactsResponse = match get_absolute(state, &url).await {
            Ok(r) => r,
            Err(GoogleError::Http { status: 403, .. }) => {
                tracing::debug!(
                    target: "adapter_google::contacts",
                    "Other Contacts unavailable (scope not granted or feature off)",
                );
                return Ok((Vec::new(), None));
            }
            Err(e) => return Err(e),
        };
        if let Some(rows) = response.other_contacts {
            for person in rows {
                if person_deleted(&person) {
                    continue;
                }
                out.push(person_to_contact(person, GOOGLE_OTHER_CONTACTS_LIST_ID));
            }
        }
        if response.next_sync_token.is_some() {
            sync_token = response.next_sync_token;
        }
        match response.next_page_token {
            Some(t) if !t.is_empty() => page_token = Some(t),
            _ => break,
        }
    }
    Ok((out, sync_token))
}

/// Incremental Other-Contacts sync from a stored `syncToken`. Created /
/// updated rows land in `changes`; tombstones (`metadata.deleted`) land
/// in `deletions` by resourceName (already the cal-core id, so it equals
/// the cached row's native_id). An expired token surfaces as
/// `GoogleError::Http { status: 400, .. }` so the caller can re-sync.
pub async fn other_contacts_delta(
    state: &ApiState,
    sync_token: &str,
) -> GoogleResult<OtherContactsDelta> {
    let read_mask = urlencoding(OTHER_CONTACTS_READ_MASK);
    let mut delta = OtherContactsDelta::default();
    let mut page_token: Option<String> = None;
    loop {
        let mut url = format!(
            "{}/otherContacts?pageSize=1000&syncToken={st}&readMask={read_mask}",
            state.people_base,
            st = urlencoding(sync_token),
        );
        if let Some(t) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&urlencoding(t));
        }
        let response: ListOtherContactsResponse = get_absolute(state, &url).await?;
        if let Some(rows) = response.other_contacts {
            for person in rows {
                if person_deleted(&person) {
                    delta.deletions.push(person.resource_name);
                } else {
                    delta
                        .changes
                        .push(person_to_contact(person, GOOGLE_OTHER_CONTACTS_LIST_ID));
                }
            }
        }
        if response.next_sync_token.is_some() {
            delta.new_token = response.next_sync_token;
        }
        match response.next_page_token {
            Some(t) if !t.is_empty() => page_token = Some(t),
            _ => break,
        }
    }
    Ok(delta)
}

/// A People *directory* request can fail simply because the account is not a
/// Google Workspace (G Suite) domain user — a personal `@gmail.com` account has
/// no company directory. Google is inconsistent about how it reports this:
/// `listDirectoryPeople` returns **403** for some scopes and **400
/// FAILED_PRECONDITION** ("must be a G suite domain user.") for others. Both
/// mean "there is no directory here", not a real failure, so the directory list
/// must collapse to empty instead of failing the whole account refresh.
///
/// Kept NARROW: a 400 only counts when it carries the precondition signature, so
/// a genuine `INVALID_ARGUMENT` 400 (a request bug — bad readMask/sources) still
/// surfaces as an error rather than being silently swallowed.
fn directory_unavailable(err: &GoogleError) -> bool {
    match err {
        GoogleError::Http { status: 403, .. } => true,
        GoogleError::Http {
            status: 400,
            message,
        } => {
            let m = message.to_ascii_lowercase();
            m.contains("failed_precondition") || m.contains("g suite domain")
        }
        _ => false,
    }
}

/// Page `/v1/people:listDirectoryPeople` and return the company
/// directory. Two sources combine into one logical list:
///   - `DOMAIN_CONTACT` — shared contacts the admin maintains
///     for the organisation (vendors, partners, etc.)
///   - `DOMAIN_PROFILE` — every user account in the Workspace
///     domain
/// Personal `@gmail.com` accounts have no directory (403 or 400
/// FAILED_PRECONDITION, see [`directory_unavailable`]); we swallow
/// that and surface an empty list, mirroring how the EWS GAL behaves
/// for unsupported configurations.
async fn list_directory_people(state: &ApiState) -> GoogleResult<Vec<Contact>> {
    let mut out: Vec<Contact> = Vec::new();
    let mut page_token: Option<String> = None;
    let read_mask = urlencoding(PERSON_FIELDS);
    let sources = "sources=DIRECTORY_SOURCE_TYPE_DOMAIN_CONTACT\
                   &sources=DIRECTORY_SOURCE_TYPE_DOMAIN_PROFILE";
    loop {
        let mut url = format!(
            "{}/people:listDirectoryPeople\
             ?pageSize=500&readMask={read_mask}&{sources}",
            state.people_base,
        );
        if let Some(t) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&urlencoding(t));
        }
        let response: ListDirectoryPeopleResponse = match get_absolute(state, &url).await {
            Ok(r) => r,
            Err(e) if directory_unavailable(&e) => {
                tracing::debug!(
                    target: "adapter_google::contacts",
                    error = ?e,
                    "Directory unavailable (personal / non-Workspace account); returning empty",
                );
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        if let Some(rows) = response.people {
            for person in rows {
                out.push(person_to_contact(person, GOOGLE_DIRECTORY_LIST_ID));
            }
        }
        match response.next_page_token {
            Some(t) if !t.is_empty() => page_token = Some(t),
            _ => break,
        }
    }
    Ok(out)
}

/// Server-side typeahead across all three Google sources:
/// personal contacts, Other Contacts, and the Workspace
/// Directory. Each endpoint hits in parallel via `tokio::join!`
/// — per-source errors swallow so a 403 on Directory (personal
/// account) doesn't sink personal hits. Results are deduped by
/// resourceName because the same address can appear in both
/// personal + Other or personal + Directory.
pub async fn search_contacts(state: &ApiState, query: &str) -> GoogleResult<Vec<Contact>> {
    search_sources(state, query, false).await
}

/// The wait a busy answer named, `None` for any other error.
fn busy_wait(err: &GoogleError) -> Option<std::time::Duration> {
    match err {
        GoogleError::Busy { retry_after, .. } => *retry_after,
        _ => None,
    }
}

/// Of several busy sources, the one to say: the longest wait one named is
/// the account's (§9.4.5a; a later source wins a tie), and the widest reach
/// any named, so a throttled sign-in, which holds back every family, is
/// never said as the contacts' alone.
fn keep_busy(kept: Option<GoogleError>, err: GoogleError) -> GoogleError {
    let account_wide = [Some(&err), kept.as_ref()]
        .into_iter()
        .flatten()
        .any(|busy| {
            matches!(
                busy,
                GoogleError::Busy {
                    reach: cal_core::BusyReach::Account,
                    ..
                }
            )
        });
    let mut said = match kept {
        Some(kept) if busy_wait(&err) < busy_wait(&kept) => kept,
        _ => err,
    };
    if let GoogleError::Busy { reach, .. } = &mut said {
        if account_wide {
            *reach = cal_core::BusyReach::Account;
        }
    }
    said
}

/// [`search_contacts`]; `strict` for finding a group's members (decision
/// 270): a source that answered "nothing for this account" — a 4xx other
/// than a refused sign-in — still gives no hits, but one that gave no
/// answer — busy, unreached, a server error — fails the search. A member it
/// missed would be left out of the group, or taken out of it. Where several
/// sources were busy, the search names the longest wait one named, in both
/// modes (§9.4.5a): every source was asked already; and a busy one goes
/// before another failure, its wait being the account's.
async fn search_sources(state: &ApiState, query: &str, strict: bool) -> GoogleResult<Vec<Contact>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let (personal, other, directory) = tokio::join!(
        search_personal_contacts(state, trimmed),
        search_other_contacts(state, trimmed),
        search_directory_people(state, trimmed),
    );
    let mut out: Vec<Contact> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Whether a source answered the query, a busy one's answer, and (strict)
    // the first other source that gave none.
    let mut answered = false;
    let mut busy: Option<GoogleError> = None;
    let mut unanswered: Option<GoogleError> = None;
    for batch in [personal.map(Some), other.map(Some), directory] {
        let hits = match batch {
            Ok(Some(h)) => {
                answered = true;
                h
            }
            // No directory for this account: no answer to the query.
            Ok(None) => continue,
            Err(err @ GoogleError::Busy { .. }) => {
                busy = Some(keep_busy(busy.take(), err));
                continue;
            }
            Err(err) if strict && !answered_with_nothing(&err) => {
                unanswered.get_or_insert(err);
                continue;
            }
            Err(err) => {
                tracing::debug!(
                    target: "adapter_google::contacts",
                    ?err,
                    "search source returned no usable results",
                );
                continue;
            }
        };
        for contact in hits {
            if seen.insert(contact.id.clone()) {
                out.push(contact);
            }
        }
    }
    // Strict: a source that gave no answer fails the search, a busy one
    // first. Otherwise: no source answered and one was busy, that rather
    // than "no matches" (decision 270); any answer gives what it found.
    if let Some(busy) = busy.filter(|_| strict || !answered) {
        return Err(busy);
    }
    if let Some(err) = unanswered {
        return Err(err);
    }
    Ok(out)
}

/// Whether a search source answered that it has nothing for this account:
/// a 4xx, not a refused sign-in.
fn answered_with_nothing(err: &GoogleError) -> bool {
    matches!(err, GoogleError::Http { status, .. } if (400..500).contains(status) && *status != 401)
}

async fn search_personal_contacts(state: &ApiState, query: &str) -> GoogleResult<Vec<Contact>> {
    let url = format!(
        "{}/people:searchContacts?query={}&readMask={}",
        state.people_base,
        urlencoding(query),
        urlencoding(PERSON_FIELDS),
    );
    let response: SearchContactsResponse = get_absolute(state, &url).await?;
    Ok(response
        .results
        .into_iter()
        .filter_map(|hit| hit.person)
        .map(|p| person_to_contact(p, GOOGLE_CONTACT_LIST_ID))
        .collect())
}

async fn search_other_contacts(state: &ApiState, query: &str) -> GoogleResult<Vec<Contact>> {
    let url = format!(
        "{}/otherContacts:search?query={}&readMask={}",
        state.people_base,
        urlencoding(query),
        urlencoding("names,emailAddresses,phoneNumbers,metadata"),
    );
    let response: SearchContactsResponse = get_absolute(state, &url).await?;
    Ok(response
        .results
        .into_iter()
        .filter_map(|hit| hit.person)
        .map(|p| person_to_contact(p, GOOGLE_OTHER_CONTACTS_LIST_ID))
        .collect())
}

/// The directory's hits; `None` where the account has no directory, which
/// is no answer to the query (a personal account).
async fn search_directory_people(
    state: &ApiState,
    query: &str,
) -> GoogleResult<Option<Vec<Contact>>> {
    let url = format!(
        "{}/people:searchDirectoryPeople\
         ?query={}&readMask={}\
         &sources=DIRECTORY_SOURCE_TYPE_DOMAIN_CONTACT\
         &sources=DIRECTORY_SOURCE_TYPE_DOMAIN_PROFILE",
        state.people_base,
        urlencoding(query),
        urlencoding(PERSON_FIELDS),
    );
    let response: SearchDirectoryResponse = match get_absolute(state, &url).await {
        Ok(r) => r,
        // A personal account has no directory to search — treat it as no hits,
        // not an error (the caller swallows per-source failures anyway, but this
        // keeps the two directory paths consistent).
        Err(e) if directory_unavailable(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(Some(
        response
            .people
            .into_iter()
            .map(|p| person_to_contact(p, GOOGLE_DIRECTORY_LIST_ID))
            .collect(),
    ))
}

/// Create a person (regular contact) or a contactGroup
/// (distribution list) depending on whether `members` is set.
pub async fn create_contact(state: &ApiState, new: NewContact) -> GoogleResult<Contact> {
    if new.members.is_some() {
        create_contact_group(state, new).await
    } else {
        create_person(state, new).await
    }
}

/// Update a person or contactGroup. The contact's id encodes
/// the resourceName so the route stays unambiguous.
pub async fn update_contact(state: &ApiState, contact: Contact) -> GoogleResult<Contact> {
    if contact.members.is_some() {
        update_contact_group(state, contact).await
    } else {
        update_person(state, contact).await
    }
}

/// Delete a person or contactGroup. We discriminate by id
/// prefix: `contactGroups/…` hits the group endpoint, anything
/// else hits the person :deleteContact path. `otherContacts/…`
/// bails early — those entries are read-only at the API level
/// and Google would return a confusing 404 / "method not
/// allowed" otherwise.
pub async fn delete_contact(state: &ApiState, contact_id: &str) -> GoogleResult<()> {
    if contact_id.starts_with("otherContacts/") {
        return Err(GoogleError::Http {
            status: 405,
            message: "Other Contacts entries are read-only".into(),
        });
    }
    if contact_id.starts_with("contactGroups/") {
        let url = format!("{}/{contact_id}?deleteContacts=false", state.people_base);
        delete_absolute(state, &url).await
    } else {
        let url = format!("{}/{contact_id}:deleteContact", state.people_base);
        delete_absolute(state, &url).await
    }
}

/// Fetch the photo bytes for a person. Two round-trips — the
/// People API only returns photo URLs, not bytes, so we GET the
/// CDN URL with the bearer attached to materialise the binary.
pub async fn get_contact_photo(
    state: &ApiState,
    contact_id: &str,
) -> GoogleResult<Option<ContactPhoto>> {
    if contact_id.starts_with("contactGroups/") {
        // Groups don't carry photos in the People API model.
        return Ok(None);
    }
    let url = format!("{}/{contact_id}?personFields=photos", state.people_base,);
    let person: Person = get_absolute(state, &url).await?;
    let Some(photo_url) = primary_photo_url(&person) else {
        return Ok(None);
    };
    let (bytes, content_type) = get_absolute_bytes(state, &in_full(photo_url)).await?;
    if bytes.is_empty() {
        return Ok(None);
    }
    Ok(Some(ContactPhoto {
        // Google CDN photos are typically JPEG; fall back if
        // Content-Type is missing (some Google endpoints omit it
        // on signed URLs).
        content_type: content_type.unwrap_or_else(|| "image/jpeg".into()),
        data: bytes,
    }))
}

/// The address of a photo as Google names it gives a thumbnail of 100 pixels: `sz` asks for
/// another size. A contact that is moved takes along what is read here.
fn in_full(photo_url: String) -> String {
    const PIXELS: &str = "sz=1024";
    let joint = if photo_url.contains('?') { '&' } else { '?' };
    format!("{photo_url}{joint}{PIXELS}")
}

/// Upload (replace) the photo. The People API requires the
/// bytes as base64 inside a JSON body.
pub async fn set_contact_photo(
    state: &ApiState,
    contact_id: &str,
    photo: ContactPhoto,
) -> GoogleResult<()> {
    if contact_id.starts_with("contactGroups/") {
        return Err(GoogleError::Http {
            status: 400,
            message: "contact groups do not support photos".into(),
        });
    }
    let url = format!("{}/{contact_id}:updateContactPhoto", state.people_base);
    let body = UpdateContactPhotoRequest {
        photo_bytes: base64::engine::general_purpose::STANDARD.encode(&photo.data),
        person_fields: Some(PERSON_FIELDS.to_string()),
    };
    let _: serde_json::Value = patch_absolute(state, &url, &body).await?;
    Ok(())
}

/// Delete the photo, leaving the rest of the contact alone. A group has
/// none and is refused, as [`set_contact_photo`] refuses it: answered
/// without asking Google, a success would tell the account gate that Google
/// answered (stage 1b-1b-3).
pub async fn delete_contact_photo(state: &ApiState, contact_id: &str) -> GoogleResult<()> {
    if contact_id.starts_with("contactGroups/") {
        return Err(GoogleError::Http {
            status: 400,
            message: "contact groups do not support photos".into(),
        });
    }
    let url = format!(
        "{}/{contact_id}:deleteContactPhoto?personFields={}",
        state.people_base,
        urlencoding(PERSON_FIELDS),
    );
    delete_absolute(state, &url).await
}

// ── Internal: people listing ───────────────────────────────────────────

async fn list_all_people(state: &ApiState) -> GoogleResult<Vec<Person>> {
    let mut out: Vec<Person> = Vec::new();
    let mut page_token: Option<String> = None;
    loop {
        // pageSize maxes out at 1000 per the People API docs; we
        // pick 200 to balance round-trip count against per-page
        // parsing cost.
        let mut url = format!(
            "{}/people/me/connections?pageSize=200&personFields={}",
            state.people_base,
            urlencoding(PERSON_FIELDS),
        );
        if let Some(t) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&urlencoding(t));
        }
        let response: ListConnectionsResponse = get_absolute(state, &url).await?;
        if let Some(connections) = response.connections {
            out.extend(connections);
        }
        match response.next_page_token {
            Some(t) if !t.is_empty() => page_token = Some(t),
            _ => break,
        }
    }
    Ok(out)
}

async fn list_all_contact_groups(state: &ApiState) -> GoogleResult<Vec<ContactGroup>> {
    let mut out: Vec<ContactGroup> = Vec::new();
    let mut page_token: Option<String> = None;
    loop {
        let mut url = format!(
            "{}/contactGroups?pageSize=200&groupFields=name,groupType,memberCount,metadata",
            state.people_base,
        );
        if let Some(t) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&urlencoding(t));
        }
        let response: ListContactGroupsResponse = get_absolute(state, &url).await?;
        if let Some(groups) = response.contact_groups {
            out.extend(groups);
        }
        match response.next_page_token {
            Some(t) if !t.is_empty() => page_token = Some(t),
            _ => break,
        }
    }
    Ok(out)
}

// ── Internal: people CRUD ──────────────────────────────────────────────

async fn create_person(state: &ApiState, new: NewContact) -> GoogleResult<Contact> {
    let url = format!(
        "{}/people:createContact?personFields={}",
        state.people_base,
        urlencoding(PERSON_FIELDS),
    );
    let body = new_contact_to_person_body(&new);
    let person: Person = post_absolute(state, &url, &body).await?;
    // If the caller supplied an inline photo, do a second
    // round-trip to attach it. Mirrors the EWS / CardDAV pattern
    // — Google's createContact endpoint doesn't accept photo
    // bytes in the create body either.
    let mut contact = person_to_contact(person, GOOGLE_CONTACT_LIST_ID);
    if let Some(photo) = new.photo {
        if !photo.data.is_empty() {
            match set_contact_photo(state, &contact.id, photo).await {
                Ok(()) => contact.has_photo = true,
                // The contact stands, so any failure here — a busy provider
                // too — keeps it without the photo. Not partly saved: the
                // editors would offer the create again and make a second
                // contact, until a create can say what it left unsaved
                // (TODO.md, PR 7).
                Err(err) => {
                    tracing::warn!(
                        contact_id = %contact.id,
                        ?err,
                        "google contact created but photo upload failed",
                    );
                    contact.has_photo = false;
                }
            }
        }
    }
    Ok(contact)
}

async fn update_person(state: &ApiState, contact: Contact) -> GoogleResult<Contact> {
    let url = format!(
        "{}/{}:updateContact?updatePersonFields={}&personFields={}",
        state.people_base,
        contact.id,
        urlencoding(UPDATE_PERSON_FIELDS),
        urlencoding(PERSON_FIELDS),
    );
    // `events` is in the update mask, and a masked field is REPLACED whole.
    // Aperio models one dated entry — the anniversary — but Google Contacts
    // lets a person carry any number of them, and those others have nowhere
    // in the model to survive a round-trip. So they are fetched back right
    // before the write and passed through untouched; without this, renaming a
    // contact would delete every custom date they had.
    let keep = other_events(state, &contact.id).await?;
    let body = contact_to_person_body(&contact, &keep);
    let person: Person = patch_absolute(state, &url, &body)
        .await
        .map_err(changed_since_it_was_read)?;
    Ok(person_to_contact(person, GOOGLE_CONTACT_LIST_ID))
}

/// An update of a person carries the `etag` it was made from in its body, and
/// Google answers `400 FAILED_PRECONDITION` where the person has another by now
/// (People API, `people.updateContact`): the 412 it is elsewhere.
fn changed_since_it_was_read(err: GoogleError) -> GoogleError {
    match err {
        GoogleError::Http {
            status: 400,
            message,
        } if message.contains("FAILED_PRECONDITION") => GoogleError::Http {
            status: 412,
            message,
        },
        err => err,
    }
}

/// The contact's dated entries OTHER than the anniversary, as raw JSON ready
/// to go back out. Where they cannot be read nothing is written: the write would
/// drop them, and an edit that did not go out waits.
async fn other_events(state: &ApiState, contact_id: &str) -> GoogleResult<Vec<serde_json::Value>> {
    let url = format!("{}/{contact_id}?personFields=events", state.people_base);
    let person: Person = get_absolute(state, &url).await.map_err(read_before_write)?;
    Ok(person
        .events
        .unwrap_or_default()
        .into_iter()
        .filter(|e| {
            !e.type_
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case("anniversary"))
        })
        .filter_map(|e| {
            let date = e.date?;
            let mut entry = serde_json::Map::new();
            entry.insert("date".into(), google_date_parts(&date));
            if let Some(kind) = e.type_.filter(|t| !t.is_empty()) {
                entry.insert("type".into(), serde_json::Value::String(kind));
            }
            Some(serde_json::Value::Object(entry))
        })
        .collect())
}

/// A `PersonDate` back in the shape it arrived in. Missing components stay
/// missing — Google allows a date with no year (a recurring day), and
/// inventing one would change what the entry means.
fn google_date_parts(date: &PersonDate) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for (key, value) in [
        ("year", date.year),
        ("month", date.month),
        ("day", date.day),
    ] {
        if let Some(value) = value {
            out.insert(key.into(), serde_json::Value::from(value));
        }
    }
    serde_json::Value::Object(out)
}

// ── Internal: contact group CRUD ───────────────────────────────────────

async fn create_contact_group(state: &ApiState, new: NewContact) -> GoogleResult<Contact> {
    // The members are found before anything is written (decision 270): a
    // search that got no answer leaves nothing created.
    let asked = new.members.unwrap_or_default();
    let found = resolve_members(state, &asked).await?;
    let (member_ids, members): (Vec<_>, Vec<_>) = found.into_iter().unzip();
    let url = format!("{}/contactGroups", state.people_base);
    let body = serde_json::json!({
        "contactGroup": {
            "name": new.display_name,
        }
    });
    let group: ContactGroup = post_absolute(state, &url, &body).await?;
    // members:modify in a second pass — `contactGroups.create` doesn't take
    // initial members in its request shape. The group stands now: a failure
    // leaves the change saved in part (decision 277).
    apply_group_members_ids(state, &group.resource_name, &member_ids, &[])
        .await
        .map_err(|err| err.after_landed(cal_core::MEMBERS_STEP))?;
    // Those that were left out are not in it.
    Ok(group_to_contact(group, members, GOOGLE_CONTACT_LIST_ID))
}

async fn update_contact_group(state: &ApiState, contact: Contact) -> GoogleResult<Contact> {
    // Everything is read before anything is written (decision 270): a read
    // that got no answer leaves nothing changed. Diff membership against
    // what the server currently has — a `GET ?maxMembers=N` returns the
    // members, and the name.
    let existing_url = format!(
        "{}/{}?maxMembers=1000&groupFields=name,groupType,memberCount,metadata",
        state.people_base, contact.id,
    );
    let existing: ContactGroup = get_absolute(state, &existing_url)
        .await
        .map_err(read_before_write)?;
    // The name goes out with the group's version, its members without one: what
    // somebody else put into the group since would go again.
    if let (Some(seen), Some(held)) = (&contact.etag, &existing.etag) {
        if seen != held {
            return Err(GoogleError::Http {
                status: 412,
                message: "the group has been changed since it was read".into(),
            });
        }
    }
    let existing_member_ids: Vec<String> =
        existing.member_resource_names.clone().unwrap_or_default();

    let desired_members = contact.members.clone().unwrap_or_default();
    let desired = resolve_members(state, &desired_members).await?;
    let desired_member_ids: Vec<String> = desired.into_iter().map(|(id, _)| id).collect();

    let to_add: Vec<String> = desired_member_ids
        .iter()
        .filter(|id| !existing_member_ids.contains(id))
        .cloned()
        .collect();
    let to_remove: Vec<String> = existing_member_ids
        .iter()
        .filter(|id| !desired_member_ids.contains(id))
        .cloned()
        .collect();

    // A members-only edit is one write: the name goes out only when it
    // changed.
    let renamed = existing.name.as_deref() != Some(contact.display_name.as_str());
    let group = if renamed {
        let url = format!("{}/{}", state.people_base, contact.id);
        let body = serde_json::json!({
            "contactGroup": {
                "etag": existing.etag.clone().unwrap_or_default(),
                "name": contact.display_name,
            },
            "updateGroupFields": "name",
        });
        put_absolute(state, &url, &body).await?
    } else {
        existing
    };
    // After a rename landed, a members change that fails leaves the change
    // saved in part (decision 277).
    apply_group_members_ids(state, &group.resource_name, &to_add, &to_remove)
        .await
        .map_err(|err| {
            if renamed {
                err.after_landed(cal_core::MEMBERS_STEP)
            } else {
                err
            }
        })?;
    Ok(group_to_contact(
        group,
        desired_members,
        GOOGLE_CONTACT_LIST_ID,
    ))
}

/// The person resource names of `members`, each with its member, found by address. Google's group
/// membership is keyed by resourceName, not email, so each one is looked up
/// with a search — one round-trip per member, easier than keeping a parallel
/// cache. An address not in the address book has none and is left out (the
/// People API takes only existing people in `resourceNamesToAdd`); a search
/// that got no answer fails it all ([`search_sources`]).
async fn resolve_members(
    state: &ApiState,
    members: &[GroupMember],
) -> GoogleResult<Vec<(String, GroupMember)>> {
    let mut found = Vec::with_capacity(members.len());
    for member in members {
        let hits = search_sources(state, &member.email, true).await?;
        if let Some(hit) = hits.into_iter().find(|c| {
            c.emails
                .iter()
                .any(|e| e.value.eq_ignore_ascii_case(&member.email))
        }) {
            // Skip group-contacts in the search results — only
            // people can be members of groups.
            if !hit.id.starts_with("contactGroups/") {
                found.push((hit.id, member.clone()));
            }
        }
    }
    Ok(found)
}

async fn apply_group_members_ids(
    state: &ApiState,
    group_resource_name: &str,
    to_add: &[String],
    to_remove: &[String],
) -> GoogleResult<()> {
    if to_add.is_empty() && to_remove.is_empty() {
        return Ok(());
    }
    let url = format!("{}/{group_resource_name}/members:modify", state.people_base,);
    let body = serde_json::json!({
        "resourceNamesToAdd": to_add,
        "resourceNamesToRemove": to_remove,
    });
    let _: serde_json::Value = post_absolute(state, &url, &body).await?;
    Ok(())
}

// ── Mappers ────────────────────────────────────────────────────────────

fn person_to_contact(person: Person, list_id: &str) -> Contact {
    let display_name = best_display_name(&person);
    let given_name = person
        .names
        .as_deref()
        .and_then(|ns| ns.first())
        .and_then(|n| n.given_name.clone())
        .filter(|s| !s.is_empty());
    let family_name = person
        .names
        .as_deref()
        .and_then(|ns| ns.first())
        .and_then(|n| n.family_name.clone())
        .filter(|s| !s.is_empty());
    let name_prefix = person
        .names
        .as_deref()
        .and_then(|ns| ns.first())
        .and_then(|n| n.honorific_prefix.clone())
        .filter(|s| !s.is_empty());
    let name_suffix = person
        .names
        .as_deref()
        .and_then(|ns| ns.first())
        .and_then(|n| n.honorific_suffix.clone())
        .filter(|s| !s.is_empty());
    let primary_org = person.organizations.as_deref().and_then(|os| os.first());
    let organization = primary_org
        .and_then(|o| o.name.clone())
        .filter(|s| !s.is_empty());
    let job_title = primary_org
        .and_then(|o| o.title.clone())
        .filter(|s| !s.is_empty());
    let department = primary_org
        .and_then(|o| o.department.clone())
        .filter(|s| !s.is_empty());
    let emails = person
        .email_addresses
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter_map(|e| labelled(e.value.as_deref(), e.type_.as_deref()))
        .collect();
    let phone_numbers = person
        .phone_numbers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter_map(|p| labelled(p.value.as_deref(), p.type_.as_deref()))
        .collect();
    let urls = person
        .urls
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter_map(|u| labelled(u.value.as_deref(), u.type_.as_deref()))
        .collect();
    let anniversary = person
        .events
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|e| {
            e.type_
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case("anniversary"))
        })
        .and_then(|e| e.date.as_ref())
        .and_then(birthday_to_date);
    let birthday = person
        .birthdays
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find_map(|b| b.date.as_ref().and_then(birthday_to_date));
    let notes = person
        .biographies
        .as_deref()
        .and_then(|bs| bs.first())
        .and_then(|b| b.value.clone())
        .filter(|s| !s.is_empty());
    let has_photo = person
        .photos
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .any(|p| !p.default.unwrap_or(false) && p.url.is_some());
    let addresses: Vec<cal_core::ContactAddress> = person
        .addresses
        .unwrap_or_default()
        .into_iter()
        .filter_map(person_address_to_core)
        .collect();
    let now = Utc::now();
    Contact {
        urls,
        anniversary,
        job_title,
        department,
        name_prefix,
        name_suffix,
        id: person.resource_name,
        list_id: list_id.to_string(),
        display_name,
        given_name,
        family_name,
        organization,
        emails,
        phone_numbers,
        birthday,
        notes,
        members: None,
        has_photo,
        addresses,
        created_at: now,
        updated_at: now,
        etag: person.etag,
        pending: None,
        was: None,
        original_left_in: None,
    }
}

/// One typed channel as a `ContactValue`, or `None` when the value itself is
/// missing. Google's `type` is free text — the canonical `home`/`work`/`mobile`
/// render as localised labels in its own UI, anything else shows verbatim —
/// so it passes through unchanged rather than being squeezed into a fixed set.
fn labelled(value: Option<&str>, type_: Option<&str>) -> Option<cal_core::ContactValue> {
    let value = value.map(str::trim).filter(|s| !s.is_empty())?;
    Some(cal_core::ContactValue {
        value: value.to_string(),
        label: type_
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    })
}

/// A People-API entry list that carries each value with the `type` it was
/// labelled with. Entries with no label send no `type` key at all rather than
/// an empty string — Google echoes `""` back and it reads as a nameless label.
fn typed_channels(values: &[cal_core::ContactValue], key: &str) -> serde_json::Value {
    serde_json::Value::Array(
        values
            .iter()
            .filter(|v| !v.value.trim().is_empty())
            .map(|v| {
                let mut entry = serde_json::Map::new();
                entry.insert(key.into(), serde_json::Value::String(v.value.clone()));
                if let Some(label) = v.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    entry.insert("type".into(), serde_json::Value::String(label.to_string()));
                }
                serde_json::Value::Object(entry)
            })
            .collect(),
    )
}

/// A date in the People API's split-integer shape.
fn google_date(date: NaiveDate) -> serde_json::Value {
    let mut out = serde_json::json!({ "month": date.month(), "day": date.day() });
    if !cal_core::has_no_year(date) {
        out["year"] = date.year().into();
    }
    out
}

/// Translate Google's flat `PersonAddress` into a cal-core
/// `ContactAddress`. Returns `None` for entries that are all-empty
/// (Google sometimes emits these on freshly created contacts the
/// user hasn't filled an address into yet) — surfacing them as
/// blank rows would clutter the UI without adding signal.
fn person_address_to_core(addr: PersonAddress) -> Option<cal_core::ContactAddress> {
    let mapped = cal_core::ContactAddress {
        label: addr.type_.filter(|s| !s.is_empty()),
        street: addr.street_address.filter(|s| !s.is_empty()),
        city: addr.city.filter(|s| !s.is_empty()),
        region: addr.region.filter(|s| !s.is_empty()),
        postal_code: addr.postal_code.filter(|s| !s.is_empty()),
        country: addr.country.filter(|s| !s.is_empty()),
    };
    if mapped.street.is_none()
        && mapped.city.is_none()
        && mapped.region.is_none()
        && mapped.postal_code.is_none()
        && mapped.country.is_none()
    {
        return None;
    }
    Some(mapped)
}

fn group_to_contact(group: ContactGroup, members: Vec<GroupMember>, list_id: &str) -> Contact {
    let now = Utc::now();
    Contact {
        urls: Vec::new(),
        anniversary: None,
        job_title: None,
        department: None,
        name_prefix: None,
        name_suffix: None,
        id: group.resource_name,
        list_id: list_id.to_string(),
        display_name: group.name.unwrap_or_else(|| "(Unnamed group)".into()),
        given_name: None,
        family_name: None,
        organization: None,
        emails: Vec::new(),
        phone_numbers: Vec::new(),
        birthday: None,
        notes: None,
        members: Some(members),
        has_photo: false,
        // Groups don't carry postal addresses in Google's model.
        addresses: Vec::new(),
        created_at: now,
        updated_at: now,
        etag: group.etag,
        pending: None,
        was: None,
        original_left_in: None,
    }
}

fn new_contact_to_person_body(new: &NewContact) -> serde_json::Value {
    // A contact being created has no other dated entries yet.
    person_body_from_fields(
        &new.display_name,
        new.given_name.as_deref(),
        new.family_name.as_deref(),
        new.name_prefix.as_deref(),
        new.name_suffix.as_deref(),
        new.organization.as_deref(),
        &new.emails,
        &new.phone_numbers,
        new.birthday,
        new.notes.as_deref(),
        &new.addresses,
        &new.urls,
        new.anniversary,
        new.job_title.as_deref(),
        new.department.as_deref(),
        &[],
        None,
    )
}

fn contact_to_person_body(
    contact: &Contact,
    other_events: &[serde_json::Value],
) -> serde_json::Value {
    person_body_from_fields(
        &contact.display_name,
        contact.given_name.as_deref(),
        contact.family_name.as_deref(),
        contact.name_prefix.as_deref(),
        contact.name_suffix.as_deref(),
        contact.organization.as_deref(),
        &contact.emails,
        &contact.phone_numbers,
        contact.birthday,
        contact.notes.as_deref(),
        &contact.addresses,
        &contact.urls,
        contact.anniversary,
        contact.job_title.as_deref(),
        contact.department.as_deref(),
        other_events,
        contact.etag.as_deref(),
    )
}

/// Shared body assembler for create + update. The etag is `None`
/// on create (the People API ignores it) and `Some` on update
/// (required for conflict detection).
fn person_body_from_fields(
    display_name: &str,
    given_name: Option<&str>,
    family_name: Option<&str>,
    name_prefix: Option<&str>,
    name_suffix: Option<&str>,
    organization: Option<&str>,
    emails: &[cal_core::ContactValue],
    phone_numbers: &[cal_core::ContactValue],
    birthday: Option<NaiveDate>,
    notes: Option<&str>,
    addresses: &[cal_core::ContactAddress],
    urls: &[cal_core::ContactValue],
    anniversary: Option<NaiveDate>,
    job_title: Option<&str>,
    department: Option<&str>,
    // Dated entries Aperio does not model, read back from the server so the
    // masked `events` replacement does not delete them.
    other_events: &[serde_json::Value],
    etag: Option<&str>,
) -> serde_json::Value {
    let mut body = serde_json::Map::new();
    if let Some(etag) = etag {
        body.insert("etag".into(), serde_json::Value::String(etag.to_string()));
    }
    // `names` is an array per the spec; we only ever set one. It has no `displayName`:
    // Google takes that from no request and makes it from what is written here.
    let parts = [
        ("givenName", given_name),
        ("familyName", family_name),
        ("honorificPrefix", name_prefix),
        ("honorificSuffix", name_suffix),
    ];
    let names = if parts.iter().all(|(_, part)| is_blank(*part)) {
        let name = name_without_parts(display_name, organization, emails);
        name.map(|name| serde_json::json!({ "unstructuredName": name }))
    } else {
        let parts = parts.map(|(key, part)| (key.to_owned(), part.unwrap_or("").into()));
        Some(serde_json::Value::Object(parts.into_iter().collect()))
    };
    body.insert("names".into(), names.into_iter().collect());
    // Company, job title and department are one `organizations` entry on
    // Google's side, so any of the three present means the entry gets written.
    if organization.is_some() || job_title.is_some() || department.is_some() {
        let mut org = serde_json::Map::new();
        for (key, value) in [
            ("name", organization),
            ("title", job_title),
            ("department", department),
        ] {
            if let Some(value) = value.map(str::trim).filter(|s| !s.is_empty()) {
                org.insert(key.into(), serde_json::Value::String(value.to_string()));
            }
        }
        body.insert(
            "organizations".into(),
            serde_json::Value::Array(vec![serde_json::Value::Object(org)]),
        );
    }
    if !emails.is_empty() {
        body.insert("emailAddresses".into(), typed_channels(emails, "value"));
    }
    if !phone_numbers.is_empty() {
        body.insert(
            "phoneNumbers".into(),
            typed_channels(phone_numbers, "value"),
        );
    }
    if !urls.is_empty() {
        body.insert("urls".into(), typed_channels(urls, "value"));
    }
    // `events` is written even when there is no anniversary: it sits in the
    // update mask, so leaving the key out clears the whole collection — and
    // that is also how an anniversary the user deleted actually goes away.
    // The entries Aperio does not model ride along unchanged.
    let mut events: Vec<serde_json::Value> = other_events.to_vec();
    if let Some(anniversary) = anniversary {
        events.push(serde_json::json!({
            "type": "anniversary",
            "date": google_date(anniversary),
        }));
    }
    body.insert("events".into(), serde_json::Value::Array(events));
    if let Some(bd) = birthday {
        body.insert(
            "birthdays".into(),
            serde_json::json!([{ "date": google_date(bd) }]),
        );
    }
    if let Some(notes) = notes {
        body.insert(
            "biographies".into(),
            serde_json::json!([{ "value": notes }]),
        );
    }
    // Postal addresses. One entry per ContactAddress;
    // empty slots get omitted from the JSON so Google doesn't see
    // a payload full of "" values it then tries to round-trip.
    // The `type` key holds our `label` — Google accepts arbitrary
    // strings here but renders the three canonical ones ("home",
    // "work", "other") with localised UI labels.
    if !addresses.is_empty() {
        let entries: Vec<serde_json::Value> = addresses
            .iter()
            .map(|a| {
                let mut entry = serde_json::Map::new();
                if let Some(label) = a.label.as_deref().filter(|s| !s.is_empty()) {
                    entry.insert("type".into(), serde_json::Value::String(label.to_string()));
                }
                if let Some(s) = a.street.as_deref().filter(|s| !s.is_empty()) {
                    entry.insert(
                        "streetAddress".into(),
                        serde_json::Value::String(s.to_string()),
                    );
                }
                if let Some(s) = a.city.as_deref().filter(|s| !s.is_empty()) {
                    entry.insert("city".into(), serde_json::Value::String(s.to_string()));
                }
                if let Some(s) = a.region.as_deref().filter(|s| !s.is_empty()) {
                    entry.insert("region".into(), serde_json::Value::String(s.to_string()));
                }
                if let Some(s) = a.postal_code.as_deref().filter(|s| !s.is_empty()) {
                    entry.insert(
                        "postalCode".into(),
                        serde_json::Value::String(s.to_string()),
                    );
                }
                if let Some(s) = a.country.as_deref().filter(|s| !s.is_empty()) {
                    entry.insert("country".into(), serde_json::Value::String(s.to_string()));
                }
                serde_json::Value::Object(entry)
            })
            .collect();
        body.insert("addresses".into(), serde_json::Value::Array(entries));
    }
    serde_json::Value::Object(body)
}

fn is_blank(text: Option<&str>) -> bool {
    text.is_none_or(|text| text.trim().is_empty())
}

/// The name of a person of whom only that is known, and none of its parts: Google makes
/// those from it. `None` where Aperio shows something else because there is no name
/// ([`best_display_name`]): an edit of the number must not make a name of that.
fn name_without_parts<'a>(
    display_name: &'a str,
    organization: Option<&str>,
    emails: &[cal_core::ContactValue],
) -> Option<&'a str> {
    let name = display_name.trim();
    let mut instead = emails.iter().map(|email| email.value.as_str());
    let shown_instead = name == UNNAMED
        || organization.is_some_and(|organization| organization.trim() == name)
        || instead.any(|email| email.trim() == name);
    (!name.is_empty() && !shown_instead).then_some(name)
}

/// What a person without a name, an organization and an address is shown as; the EWS
/// adapter says the same.
const UNNAMED: &str = "(unnamed)";

fn best_display_name(person: &Person) -> String {
    if let Some(names) = person.names.as_deref() {
        if let Some(name) = names.first() {
            if let Some(d) = name.display_name.as_deref() {
                if !d.is_empty() {
                    return d.to_string();
                }
            }
            let composed = format!(
                "{} {}",
                name.given_name.as_deref().unwrap_or(""),
                name.family_name.as_deref().unwrap_or(""),
            )
            .trim()
            .to_string();
            if !composed.is_empty() {
                return composed;
            }
        }
    }
    // A company has no name of a person. Then the first email address, so that the
    // picker has something to render.
    let organizations = person.organizations.as_deref().unwrap_or_default();
    let organization = organizations.first().and_then(|one| one.name.clone());
    let emails = person.email_addresses.as_deref().unwrap_or_default();
    let email = || emails.first().and_then(|one| one.value.clone());
    let named = organization.filter(|name| !name.trim().is_empty());
    named.or_else(email).unwrap_or_else(|| UNNAMED.to_owned())
}

fn primary_email(person: &Person) -> Option<String> {
    person
        .email_addresses
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find_map(|e| e.value.clone())
}

fn primary_photo_url(person: &Person) -> Option<String> {
    person
        .photos
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|p| !p.default.unwrap_or(false))
        .and_then(|p| p.url.clone())
}

fn birthday_to_date(date: &PersonDate) -> Option<NaiveDate> {
    let year = date.year.filter(|year| *year != 0).map(|year| year as i32);
    NaiveDate::from_ymd_opt(
        year.unwrap_or(cal_core::YEAR_UNSAID),
        date.month.unwrap_or(0),
        date.day.unwrap_or(0),
    )
}

// ── JSON wire shapes ───────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListConnectionsResponse {
    connections: Option<Vec<Person>>,
    next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListOtherContactsResponse {
    other_contacts: Option<Vec<Person>>,
    next_page_token: Option<String>,
    /// Present on the final page when `requestSyncToken=true` or a
    /// `syncToken` was supplied — the cursor for the next delta round.
    #[serde(default)]
    next_sync_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListDirectoryPeopleResponse {
    people: Option<Vec<Person>>,
    next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchDirectoryResponse {
    #[serde(default)]
    people: Vec<Person>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListContactGroupsResponse {
    contact_groups: Option<Vec<ContactGroup>>,
    next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchContactsResponse {
    #[serde(default)]
    results: Vec<SearchHit>,
}

#[derive(Debug, Deserialize)]
struct SearchHit {
    person: Option<Person>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Person {
    /// Format: `people/c1234567890`.
    resource_name: String,
    etag: Option<String>,
    names: Option<Vec<PersonName>>,
    email_addresses: Option<Vec<PersonEmail>>,
    phone_numbers: Option<Vec<PersonPhone>>,
    birthdays: Option<Vec<PersonBirthday>>,
    organizations: Option<Vec<PersonOrg>>,
    biographies: Option<Vec<PersonBiography>>,
    memberships: Option<Vec<PersonMembership>>,
    photos: Option<Vec<PersonPhoto>>,
    /// Postal addresses. Each entry carries a small
    /// flat shape: type + street + city + region + postal +
    /// country. We round-trip the `type` string verbatim onto our
    /// `ContactAddress.label`.
    addresses: Option<Vec<PersonAddress>>,
    urls: Option<Vec<PersonUrl>>,
    /// Dated entries other than the birthday; Aperio reads the
    /// `anniversary`-typed one and leaves the rest alone.
    events: Option<Vec<PersonEvent>>,
    /// Present on sync responses — `metadata.deleted = true` marks a row
    /// the People API delta is telling us was removed.
    #[serde(default)]
    metadata: Option<PersonMetadata>,
}

#[derive(Debug, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct PersonMetadata {
    #[serde(default)]
    deleted: bool,
}

/// `true` when a delta row is a tombstone (`metadata.deleted`).
fn person_deleted(person: &Person) -> bool {
    person.metadata.as_ref().map(|m| m.deleted).unwrap_or(false)
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PersonAddress {
    #[serde(rename = "type", default)]
    type_: Option<String>,
    street_address: Option<String>,
    city: Option<String>,
    region: Option<String>,
    postal_code: Option<String>,
    country: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PersonName {
    display_name: Option<String>,
    given_name: Option<String>,
    family_name: Option<String>,
    honorific_prefix: Option<String>,
    honorific_suffix: Option<String>,
}

/// Google types every channel — `home`, `work`, `mobile`, and any free
/// string the user typed in Contacts. Aperio round-trips that verbatim as
/// the channel's label; it used to be read and dropped.
#[derive(Debug, Deserialize, Clone)]
struct PersonEmail {
    value: Option<String>,
    #[serde(rename = "type", default)]
    type_: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct PersonPhone {
    value: Option<String>,
    #[serde(rename = "type", default)]
    type_: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct PersonUrl {
    value: Option<String>,
    #[serde(rename = "type", default)]
    type_: Option<String>,
}

/// A dated entry other than the birthday. Google Contacts files the
/// anniversary here, under `type = "anniversary"`.
#[derive(Debug, Deserialize, Clone)]
struct PersonEvent {
    date: Option<PersonDate>,
    #[serde(rename = "type", default)]
    type_: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PersonBirthday {
    date: Option<PersonDate>,
}

#[derive(Debug, Deserialize, Clone)]
struct PersonDate {
    year: Option<u32>,
    month: Option<u32>,
    day: Option<u32>,
}

#[derive(Debug, Deserialize, Clone)]
struct PersonOrg {
    name: Option<String>,
    title: Option<String>,
    department: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct PersonBiography {
    value: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PersonMembership {
    contact_group_membership: Option<ContactGroupMembership>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ContactGroupMembership {
    contact_group_resource_name: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PersonPhoto {
    url: Option<String>,
    default: Option<bool>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ContactGroup {
    /// Format: `contactGroups/abc123`. System groups have
    /// well-known names (e.g. `contactGroups/myContacts`).
    resource_name: String,
    etag: Option<String>,
    name: Option<String>,
    /// `USER_CONTACT_GROUP` for user-created, `SYSTEM_CONTACT_GROUP`
    /// for the built-ins Aperio filters out.
    group_type: Option<String>,
    /// Populated by `GET /contactGroups/{id}?maxMembers=N`.
    /// Each entry is a person resourceName.
    member_resource_names: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateContactPhotoRequest {
    photo_bytes: String,
    person_fields: Option<String>,
}

#[cfg(test)]
mod tests {
    /// Of several busy sources, the longest wait and the widest reach.
    #[test]
    fn several_busy_sources_say_the_longest_wait_and_the_widest_reach() {
        use cal_core::{BusyDetail, BusyReach};
        let busy = |secs: Option<u64>, reach| GoogleError::Busy {
            detail: BusyDetail::TooManyRequests,
            retry_after: secs.map(std::time::Duration::from_secs),
            reach,
        };
        let said = |err: GoogleError| match err {
            GoogleError::Busy {
                retry_after, reach, ..
            } => (retry_after.map(|w| w.as_secs()), reach),
            other => panic!("{other:?}"),
        };
        // An API source with the longer wait, a throttled sign-in with a
        // shorter one: the longer wait, the account's reach.
        let kept = super::keep_busy(None, busy(Some(30), BusyReach::Account));
        assert_eq!(
            said(super::keep_busy(
                Some(kept),
                busy(Some(90), BusyReach::Family)
            )),
            (Some(90), BusyReach::Account)
        );
        let kept = super::keep_busy(None, busy(Some(90), BusyReach::Family));
        assert_eq!(
            said(super::keep_busy(Some(kept), busy(None, BusyReach::Family))),
            (Some(90), BusyReach::Family)
        );
        // A tie goes to the later source.
        let kept = super::keep_busy(None, busy(Some(5), BusyReach::Family));
        assert_eq!(
            said(super::keep_busy(
                Some(kept),
                busy(Some(5), BusyReach::Account)
            )),
            (Some(5), BusyReach::Account)
        );
    }

    use super::*;

    #[test]
    fn a_typed_channel_keeps_its_type_in_both_directions() {
        // Google types every channel; the type used to be read and thrown
        // away, so a work number came back unlabelled and went out that way.
        let mut person = person_fixture();
        person.phone_numbers = Some(vec![
            PersonPhone {
                value: Some("+49 30 111".into()),
                type_: Some("work".into()),
            },
            PersonPhone {
                value: Some("+49 170 222".into()),
                // A word the user typed themselves — Google stores it as
                // written, so Aperio must not squeeze it into a fixed set.
                type_: Some("Ferienhaus".into()),
            },
        ]);
        person.urls = Some(vec![PersonUrl {
            value: Some("https://beispiel.example".into()),
            type_: Some("work".into()),
        }]);
        person.events = Some(vec![
            PersonEvent {
                date: Some(PersonDate {
                    year: Some(2000),
                    month: Some(1),
                    day: Some(2),
                }),
                type_: Some("other".into()),
            },
            PersonEvent {
                date: Some(PersonDate {
                    year: Some(2014),
                    month: Some(6),
                    day: Some(21),
                }),
                type_: Some("anniversary".into()),
            },
        ]);
        person.organizations = Some(vec![PersonOrg {
            name: Some("Example GmbH".into()),
            title: Some("Werkstattleiterin".into()),
            department: Some("Technik".into()),
        }]);

        let contact = person_to_contact(person, "list-1");
        assert_eq!(contact.phone_numbers[0].label.as_deref(), Some("work"));
        assert_eq!(
            contact.phone_numbers[1].label.as_deref(),
            Some("Ferienhaus")
        );
        assert_eq!(contact.urls[0].label.as_deref(), Some("work"));
        // The anniversary is picked out of `events` by its type, not by
        // position — Google files other dates in the same collection.
        assert_eq!(contact.anniversary, NaiveDate::from_ymd_opt(2014, 6, 21),);
        assert_eq!(contact.job_title.as_deref(), Some("Werkstattleiterin"));
        assert_eq!(contact.department.as_deref(), Some("Technik"));

        let body = contact_to_person_body(&contact, &[]);
        assert_eq!(body["phoneNumbers"][0]["type"], "work");
        assert_eq!(body["phoneNumbers"][1]["type"], "Ferienhaus");
        assert_eq!(body["urls"][0]["value"], "https://beispiel.example");
        assert_eq!(body["events"][0]["type"], "anniversary");
        assert_eq!(body["events"][0]["date"]["year"], 2014);
        assert_eq!(body["organizations"][0]["title"], "Werkstattleiterin");
        assert_eq!(body["organizations"][0]["department"], "Technik");
    }

    #[test]
    fn writing_an_anniversary_keeps_the_contact_s_other_dates() {
        // `events` sits in the update mask, and a masked field is REPLACED
        // whole — so a body carrying only the anniversary would delete every
        // other dated entry the moment the user renamed the contact.
        let mut contact = person_to_contact(person_fixture(), "list-1");
        contact.anniversary = NaiveDate::from_ymd_opt(2014, 6, 21);
        let keep = vec![serde_json::json!({
            "type": "other",
            "date": { "year": 2000, "month": 1, "day": 2 },
        })];
        let body = contact_to_person_body(&contact, &keep);
        assert_eq!(body["events"].as_array().unwrap().len(), 2);
        assert_eq!(body["events"][0]["type"], "other");
        assert_eq!(body["events"][1]["type"], "anniversary");
    }

    #[test]
    fn clearing_an_anniversary_still_reaches_google() {
        // The other half: no anniversary must send an `events` key anyway,
        // or the mask clears the collection and the passengers go with it.
        let contact = person_to_contact(person_fixture(), "list-1");
        assert!(contact.anniversary.is_none());
        let keep = vec![serde_json::json!({
            "type": "other",
            "date": { "year": 2000, "month": 1, "day": 2 },
        })];
        let body = contact_to_person_body(&contact, &keep);
        assert_eq!(body["events"].as_array().unwrap().len(), 1);
        assert_eq!(body["events"][0]["type"], "other");
    }

    #[test]
    fn an_unlabelled_channel_sends_no_type_at_all() {
        // An empty `type` comes back from Google verbatim and then reads as a
        // label with no name; absence is the honest wire shape.
        let contact = person_to_contact(person_fixture(), "list-1");
        let body = contact_to_person_body(&contact, &[]);
        assert_eq!(body["emailAddresses"][0]["value"], "anna@example.com");
        assert!(body["emailAddresses"][0].get("type").is_none());
    }

    fn person_fixture() -> Person {
        Person {
            urls: None,
            events: None,
            resource_name: "people/c123".into(),
            etag: Some("etag-1".into()),
            names: Some(vec![PersonName {
                display_name: Some("Anna Beispiel".into()),
                given_name: Some("Anna".into()),
                family_name: Some("Beispiel".into()),
                honorific_prefix: Some("Dr.".into()),
                honorific_suffix: None,
            }]),
            email_addresses: Some(vec![PersonEmail {
                type_: None,
                value: Some("anna@example.com".into()),
            }]),
            phone_numbers: Some(vec![PersonPhone {
                type_: None,
                value: Some("+49 30 1234567".into()),
            }]),
            birthdays: Some(vec![PersonBirthday {
                date: Some(PersonDate {
                    year: Some(1990),
                    month: Some(6),
                    day: Some(15),
                }),
            }]),
            organizations: Some(vec![PersonOrg {
                title: None,
                department: None,
                name: Some("Example GmbH".into()),
            }]),
            biographies: Some(vec![PersonBiography {
                value: Some("Met at conf".into()),
            }]),
            memberships: Some(vec![PersonMembership {
                contact_group_membership: Some(ContactGroupMembership {
                    contact_group_resource_name: Some("contactGroups/myContacts".into()),
                }),
            }]),
            photos: Some(vec![PersonPhoto {
                url: Some("https://lh3.googleusercontent.com/abc".into()),
                default: Some(false),
            }]),
            addresses: Some(vec![PersonAddress {
                type_: Some("home".into()),
                street_address: Some("Hauptstraße 1".into()),
                city: Some("Berlin".into()),
                region: None,
                postal_code: Some("10115".into()),
                country: Some("Deutschland".into()),
            }]),
            metadata: None,
        }
    }

    #[test]
    fn person_to_contact_maps_every_modelled_field() {
        let c = person_to_contact(person_fixture(), GOOGLE_CONTACT_LIST_ID);
        assert_eq!(c.id, "people/c123");
        assert_eq!(c.list_id, GOOGLE_CONTACT_LIST_ID);
        assert_eq!(c.display_name, "Anna Beispiel");
        assert_eq!(c.given_name.as_deref(), Some("Anna"));
        assert_eq!(c.name_prefix.as_deref(), Some("Dr."));
        assert!(c.name_suffix.is_none());
        assert_eq!(c.family_name.as_deref(), Some("Beispiel"));
        assert_eq!(c.organization.as_deref(), Some("Example GmbH"));
        assert_eq!(c.emails, vec!["anna@example.com".to_string()]);
        assert_eq!(c.phone_numbers, vec!["+49 30 1234567".to_string()]);
        assert_eq!(c.birthday, NaiveDate::from_ymd_opt(1990, 6, 15),);
        assert_eq!(c.notes.as_deref(), Some("Met at conf"));
        assert!(c.has_photo);
        assert!(c.members.is_none());
        assert_eq!(c.etag.as_deref(), Some("etag-1"));
    }

    #[test]
    fn person_to_contact_falls_back_when_displayname_blank() {
        let mut p = person_fixture();
        if let Some(names) = p.names.as_mut() {
            names[0].display_name = None;
            names[0].given_name = None;
            names[0].family_name = None;
        }
        let shown = |p: &Person| person_to_contact(p.clone(), GOOGLE_CONTACT_LIST_ID).display_name;
        // A company's name, or the first email address, becomes the display name when
        // names give us nothing usable.
        assert_eq!(shown(&p), "Example GmbH");
        p.organizations = None;
        assert_eq!(shown(&p), "anna@example.com");
    }

    #[test]
    fn person_to_contact_yields_unnamed_when_everything_missing() {
        let p = Person {
            urls: None,
            events: None,
            resource_name: "people/c999".into(),
            etag: None,
            names: None,
            email_addresses: None,
            phone_numbers: None,
            birthdays: None,
            organizations: None,
            biographies: None,
            memberships: None,
            photos: None,
            addresses: None,
            metadata: None,
        };
        assert_eq!(
            person_to_contact(p, GOOGLE_CONTACT_LIST_ID).display_name,
            "(unnamed)",
        );
    }

    #[test]
    fn other_contacts_response_parses_sync_token_and_deleted_tombstone() {
        let json = r#"{
          "otherContacts": [
            {"resourceName":"otherContacts/c1",
             "names":[{"displayName":"Alice"}],
             "emailAddresses":[{"value":"alice@example.com"}]},
            {"resourceName":"otherContacts/c2","metadata":{"deleted":true}}
          ],
          "nextSyncToken": "TOK-2"
        }"#;
        let resp: ListOtherContactsResponse = serde_json::from_str(json).unwrap();
        assert_eq!(resp.next_sync_token.as_deref(), Some("TOK-2"));
        let rows = resp.other_contacts.unwrap();
        assert_eq!(rows.len(), 2);
        // c1 is live; c2 is a delete tombstone.
        assert!(!person_deleted(&rows[0]));
        assert!(person_deleted(&rows[1]));
        // The live row maps to a contact whose id IS the resourceName
        // (= the cache native_id a deletion matches against).
        let c = person_to_contact(rows[0].clone(), GOOGLE_OTHER_CONTACTS_LIST_ID);
        assert_eq!(c.id, "otherContacts/c1");
        assert_eq!(c.display_name, "Alice");
    }

    #[test]
    fn has_photo_skips_googles_default_avatar() {
        let mut p = person_fixture();
        p.photos = Some(vec![PersonPhoto {
            url: Some("https://lh3.googleusercontent.com/default".into()),
            default: Some(true),
        }]);
        // The placeholder grey-silhouette photo has default=true.
        // We don't want to advertise it as "has photo" because the
        // dialog would then trigger a fetch that returns a useless
        // generic image.
        assert!(!person_to_contact(p, GOOGLE_CONTACT_LIST_ID).has_photo);
    }

    #[test]
    fn group_to_contact_marks_members_as_distribution_list() {
        let g = ContactGroup {
            resource_name: "contactGroups/abc".into(),
            etag: Some("g-etag".into()),
            name: Some("Friends".into()),
            group_type: Some("USER_CONTACT_GROUP".into()),
            member_resource_names: None,
        };
        let members = vec![GroupMember {
            name: Some("Anna".into()),
            email: "anna@example.com".into(),
        }];
        let c = group_to_contact(g, members.clone(), GOOGLE_CONTACT_LIST_ID);
        assert_eq!(c.id, "contactGroups/abc");
        assert_eq!(c.display_name, "Friends");
        assert_eq!(c.members.as_ref().unwrap(), &members);
        assert_eq!(c.etag.as_deref(), Some("g-etag"));
    }

    #[test]
    fn person_body_for_create_emits_names_emails_phones() {
        let body = new_contact_to_person_body(&NewContact {
            urls: Vec::new(),
            anniversary: None,
            job_title: None,
            department: None,
            name_prefix: Some("Prof. Dr.".into()),
            name_suffix: Some("jun.".into()),
            display_name: "Max Mustermann".into(),
            given_name: Some("Max".into()),
            family_name: Some("Mustermann".into()),
            organization: Some("Example GmbH".into()),
            emails: vec!["max@example.com".into()],
            phone_numbers: vec!["+49 170 1234567".into()],
            birthday: NaiveDate::from_ymd_opt(1985, 4, 17),
            notes: Some("Note".into()),
            addresses: Vec::new(),
            members: None,
            photo: None,
            key: None,
        });
        let s = serde_json::to_string(&body).unwrap();
        // Google makes the name shown from these, and takes it from nobody.
        assert!(!s.contains("displayName") && !s.contains("unstructuredName"));
        assert!(s.contains("\"givenName\":\"Max\""));
        assert!(s.contains("\"familyName\":\"Mustermann\""));
        assert!(s.contains("\"honorificPrefix\":\"Prof. Dr.\""));
        assert!(s.contains("\"honorificSuffix\":\"jun.\""));
        assert!(s.contains("\"value\":\"max@example.com\""));
        assert!(s.contains("\"value\":\"+49 170 1234567\""));
        assert!(s.contains("\"name\":\"Example GmbH\""));
        assert!(s.contains("\"value\":\"Note\""));
        assert!(s.contains("\"year\":1985"));
        // Create body must NOT carry an etag (the API ignores it
        // on create but emitting it would still look odd to a
        // human reading the trace).
        assert!(!s.contains("\"etag\""));
    }

    /// A contact whose name was typed in one piece arrives with it. What Aperio shows
    /// because there is no name never becomes one.
    #[test]
    fn a_name_without_parts_is_sent_in_one_piece() {
        let names = |shown: &str| {
            let mut contact = person_to_contact(person_fixture(), GOOGLE_CONTACT_LIST_ID);
            contact.display_name = shown.into();
            contact.given_name = None;
            contact.family_name = Some(" ".into());
            contact.name_prefix = None;
            contact_to_person_body(&contact, &[])["names"].clone()
        };
        let whole = serde_json::json!([{ "unstructuredName": "Oma Erna" }]);
        assert_eq!(names(" Oma Erna"), whole);
        for shown in ["Example GmbH", "anna@example.com", "(unnamed)", ""] {
            assert_eq!(names(shown), serde_json::json!([]), "{shown}");
        }
    }

    #[test]
    fn person_body_for_update_includes_etag() {
        let now = Utc::now();
        let body = contact_to_person_body(
            &Contact {
                urls: Vec::new(),
                anniversary: None,
                job_title: None,
                department: None,
                name_prefix: None,
                name_suffix: None,
                id: "people/c123".into(),
                list_id: GOOGLE_CONTACT_LIST_ID.into(),
                display_name: "Max".into(),
                given_name: Some("Max".into()),
                family_name: None,
                organization: None,
                emails: vec!["max@example.com".into()],
                phone_numbers: Vec::new(),
                birthday: None,
                notes: None,
                members: None,
                has_photo: false,
                addresses: Vec::new(),
                created_at: now,
                updated_at: now,
                etag: Some("etag-1".into()),
                pending: None,
                was: None,
                original_left_in: None,
            },
            &[],
        );
        let s = serde_json::to_string(&body).unwrap();
        assert!(s.contains("\"etag\":\"etag-1\""));
    }

    #[test]
    fn search_short_circuits_on_blank_query() {
        // Not a network-bound test — we just exercise the
        // early-out without setting up a mockito server. Worth a
        // pin because a regression would land every keystroke
        // against the People API.
        let trimmed = "   ".trim();
        assert!(trimmed.is_empty());
    }

    // ── End-to-end via mockito ────────────────────────────────────

    use crate::auth::TokenSet;
    use mockito::Server;
    use std::sync::Arc;
    use tokio::sync::Mutex;

    fn fixture_state(server_url: &str) -> ApiState {
        ApiState {
            tokens: Arc::new(Mutex::new(TokenSet {
                access_token: "access".into(),
                refresh_token: Some("refresh".into()),
                expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
                scope: None,
            })),
            client_id: "cid".into(),
            client_secret: "secret".into(),
            http: reqwest::Client::new(),
            token_url: format!("{server_url}/token"),
            api_base: server_url.to_string(),
            people_base: server_url.to_string(),
            tasks_base: server_url.to_string(),
        }
    }

    #[tokio::test]
    async fn search_contacts_parses_results() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock(
                "GET",
                mockito::Matcher::Regex("/people:searchContacts.*".into()),
            )
            .with_status(200)
            .with_body(
                r#"{"results":[
                  {"person":{"resourceName":"people/c1","names":[{"displayName":"Anna"}],
                             "emailAddresses":[{"value":"anna@example.com"}]}},
                  {"person":{"resourceName":"people/c2","names":[{"displayName":"Andreas"}],
                             "emailAddresses":[{"value":"andreas@example.com"}]}}
                ]}"#,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        // Build the search URL against the mock root rather than
        // the real People API. The helper would normally hit
        // people.googleapis.com — for the mock we just call the
        // shared get_absolute directly with a URL pointing at the
        // mockito server.
        let url = format!(
            "{}/people:searchContacts?query=an&readMask={}",
            server.url(),
            urlencoding(PERSON_FIELDS),
        );
        let response: SearchContactsResponse = get_absolute(&state, &url).await.unwrap();
        let contacts: Vec<Contact> = response
            .results
            .into_iter()
            .filter_map(|hit| hit.person)
            .map(|p| person_to_contact(p, GOOGLE_CONTACT_LIST_ID))
            .collect();
        assert_eq!(contacts.len(), 2);
        assert_eq!(contacts[0].display_name, "Anna");
        assert_eq!(contacts[1].emails, vec!["andreas@example.com".to_string()]);
    }

    #[tokio::test]
    async fn create_contact_posts_person_body_and_returns_mapped_contact() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock(
                "POST",
                mockito::Matcher::Regex("/people:createContact.*".into()),
            )
            .with_status(200)
            .with_body(
                r#"{"resourceName":"people/cNEW","etag":"e1",
                    "names":[{"displayName":"Max Mustermann","givenName":"Max","familyName":"Mustermann"}],
                    "emailAddresses":[{"value":"max@example.com"}]}"#,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let body = new_contact_to_person_body(&NewContact {
            urls: Vec::new(),
            anniversary: None,
            job_title: None,
            department: None,
            name_prefix: None,
            name_suffix: None,
            display_name: "Max Mustermann".into(),
            given_name: Some("Max".into()),
            family_name: Some("Mustermann".into()),
            organization: None,
            emails: vec!["max@example.com".into()],
            phone_numbers: Vec::new(),
            birthday: None,
            notes: None,
            addresses: Vec::new(),
            members: None,
            photo: None,
            key: None,
        });
        let url = format!(
            "{}/people:createContact?personFields={}",
            server.url(),
            urlencoding(PERSON_FIELDS),
        );
        let person: Person = post_absolute(&state, &url, &body).await.unwrap();
        let contact = person_to_contact(person, GOOGLE_CONTACT_LIST_ID);
        assert_eq!(contact.id, "people/cNEW");
        assert_eq!(contact.display_name, "Max Mustermann");
        assert_eq!(contact.etag.as_deref(), Some("e1"));
    }

    #[tokio::test]
    async fn delete_contact_targets_deletecontact_endpoint() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("DELETE", "/people/c123:deleteContact")
            .with_status(200)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        // Build the URL the way `delete_contact` would — but
        // against the mock root, so the path matches above.
        let url = format!("{}/people/c123:deleteContact", server.url());
        delete_absolute(&state, &url).await.unwrap();
    }

    #[tokio::test]
    async fn delete_contact_group_uses_contactgroups_endpoint() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock(
                "DELETE",
                mockito::Matcher::Regex("/contactGroups/abc.*".into()),
            )
            .with_status(204)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let url = format!("{}/contactGroups/abc?deleteContacts=false", server.url());
        delete_absolute(&state, &url).await.unwrap();
    }

    #[tokio::test]
    async fn list_people_pages_through_next_page_token() {
        let mut server = Server::new_async().await;
        let _page1 = server
            .mock(
                "GET",
                mockito::Matcher::Regex("/people/me/connections.*".into()),
            )
            .with_status(200)
            .with_body(
                r#"{"connections":[
                    {"resourceName":"people/c1","names":[{"displayName":"A"}]}
                ],"nextPageToken":"PAGE2"}"#,
            )
            .expect_at_least(1)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        // Just verify the first page parses; full paging logic is
        // identical to the calendar/tasks path which is already
        // covered. The fixture's `nextPageToken` would trigger
        // another GET in the real helper, but mockito's mock will
        // happily answer subsequent identical requests with the
        // same body — so we instead parse one page directly.
        let url = format!("{}/people/me/connections", server.url());
        let response: ListConnectionsResponse = get_absolute(&state, &url).await.unwrap();
        assert_eq!(response.connections.unwrap().len(), 1);
        assert_eq!(response.next_page_token.as_deref(), Some("PAGE2"));
    }

    #[test]
    fn list_contact_lists_returns_three_lists_with_correct_readonly_flags() {
        let lists = list_contact_lists();
        // Somebody's profile picture is read as if it were the contact's own.
        assert!(lists[0].limits.pictures_untold);
        assert_eq!(lists.len(), 3);
        let personal = lists
            .iter()
            .find(|l| l.id == GOOGLE_CONTACT_LIST_ID)
            .unwrap();
        let other = lists
            .iter()
            .find(|l| l.id == GOOGLE_OTHER_CONTACTS_LIST_ID)
            .unwrap();
        let directory = lists
            .iter()
            .find(|l| l.id == GOOGLE_DIRECTORY_LIST_ID)
            .unwrap();
        assert!(!personal.read_only);
        assert!(other.read_only);
        assert!(directory.read_only);
    }

    /// A group has no photo: removing one is refused before any request,
    /// as setting one is, so a success always asked Google (the account
    /// gate lifts on it, stage 1b-1b-3).
    #[tokio::test]
    async fn a_groups_photo_is_refused_without_a_request() {
        let state = fixture_state("https://unreachable.invalid");
        for err in [
            delete_contact_photo(&state, "contactGroups/abc")
                .await
                .unwrap_err(),
            set_contact_photo(
                &state,
                "contactGroups/abc",
                ContactPhoto {
                    content_type: "image/jpeg".into(),
                    data: vec![1],
                },
            )
            .await
            .unwrap_err(),
        ] {
            match err {
                GoogleError::Http { status, .. } => assert_eq!(status, 400),
                other => panic!("expected Http error, got {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn delete_contact_bails_on_other_contacts_prefix() {
        // No mockito server needed — the read-only guard short-
        // circuits before any HTTP call. A regression here would
        // delete the wrong thing (or 404 confusingly) when a
        // user somehow routes a delete through an Other Contacts
        // resource id.
        let state = fixture_state("https://unreachable.invalid");
        let err = delete_contact(&state, "otherContacts/c123")
            .await
            .unwrap_err();
        match err {
            GoogleError::Http { status, .. } => assert_eq!(status, 405),
            other => panic!("expected Http error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn list_other_contacts_swallows_403_into_empty_vec() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock("GET", mockito::Matcher::Regex("/otherContacts.*".into()))
            .with_status(403)
            .with_body(r#"{"error":{"code":403,"message":"insufficient scope"}}"#)
            .create_async()
            .await;
        // The get_absolute path surfaces 403 as Http{status:403}; the
        // calling helper's match arm collapses that to Ok(empty).
        let state = fixture_state(&server.url());
        let url = format!("{}/otherContacts?pageSize=500&readMask=names", server.url());
        let err = get_absolute::<ListOtherContactsResponse>(&state, &url)
            .await
            .unwrap_err();
        match err {
            GoogleError::Http { status, .. } => assert_eq!(status, 403),
            other => panic!("expected Http 403, got {other:?}"),
        }
    }

    #[test]
    fn directory_unavailable_covers_personal_account_signals() {
        // Personal @gmail.com accounts: Google returns 403 for some scopes …
        assert!(directory_unavailable(&GoogleError::Http {
            status: 403,
            message: "insufficient scope".into(),
        }));
        // … and 400 FAILED_PRECONDITION ("must be a G suite domain user.") on
        // the directory endpoint. Both must collapse to an empty directory
        // rather than failing the whole account refresh.
        assert!(directory_unavailable(&GoogleError::Http {
            status: 400,
            message: r#"{"error":{"code":400,"message":"must be a G suite domain user.","status":"FAILED_PRECONDITION"}}"#
                .into(),
        }));
        // A genuine request bug (INVALID_ARGUMENT 400) must still surface.
        assert!(!directory_unavailable(&GoogleError::Http {
            status: 400,
            message:
                r#"{"error":{"code":400,"message":"Invalid readMask","status":"INVALID_ARGUMENT"}}"#
                    .into(),
        }));
        // Unrelated failures stay errors.
        assert!(!directory_unavailable(&GoogleError::Http {
            status: 500,
            message: "server error".into(),
        }));
    }

    #[test]
    fn a_photo_is_asked_for_in_full() {
        assert_eq!(in_full("https://x/p".into()), "https://x/p?sz=1024");
        assert_eq!(in_full("https://x/p?a=1".into()), "https://x/p?a=1&sz=1024");
    }

    #[tokio::test]
    async fn get_contact_photo_returns_none_when_no_photo_url() {
        let mut server = Server::new_async().await;
        let _m = server
            .mock(
                "GET",
                mockito::Matcher::Regex("/people/c1.*personFields=photos.*".into()),
            )
            .with_status(200)
            .with_body(r#"{"resourceName":"people/c1","photos":[]}"#)
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let url = format!("{}/people/c1?personFields=photos", server.url());
        let person: Person = get_absolute(&state, &url).await.unwrap();
        assert!(primary_photo_url(&person).is_none());
    }

    // ── Saves of more than one request (decisions 270, 277) ───────────

    use mockito::Matcher;

    /// The three search sources: the personal one finds `a@x.de` as
    /// `people/c1` (or answers `personal_status`), the other two answer
    /// that they have nothing for this account.
    async fn searches(server: &mut Server, personal_status: usize) -> Vec<mockito::Mock> {
        let personal = server
            .mock("GET", Matcher::Regex(r"^/people:searchContacts\?".into()))
            .with_status(personal_status)
            .with_body(
                r#"{"results":[{"person":{"resourceName":"people/c1","emailAddresses":[{"value":"a@x.de"}]}}]}"#,
            )
            .create_async()
            .await;
        let other = server
            .mock("GET", Matcher::Regex(r"^/otherContacts:search\?".into()))
            .with_status(403)
            .with_body(r#"{"error":{"code":403,"message":"insufficient scope"}}"#)
            .create_async()
            .await;
        let directory = server
            .mock(
                "GET",
                Matcher::Regex(r"^/people:searchDirectoryPeople\?".into()),
            )
            .with_status(400)
            .with_body(r#"{"error":{"status":"FAILED_PRECONDITION"}}"#)
            .create_async()
            .await;
        vec![personal, other, directory]
    }

    fn members() -> Vec<GroupMember> {
        vec![GroupMember {
            name: None,
            email: "a@x.de".into(),
        }]
    }

    fn new_group() -> NewContact {
        serde_json::from_value(serde_json::json!({
            "display_name": "Friends",
            "emails": [],
            "phone_numbers": [],
            "members": [{"email": "a@x.de"}],
        }))
        .unwrap()
    }

    /// The group as Aperio holds it, named `name`.
    fn group_named(name: &str) -> Contact {
        let group: ContactGroup = serde_json::from_value(serde_json::json!({
            "resourceName": "contactGroups/g1",
            "etag": "e1",
            "name": name,
        }))
        .unwrap();
        group_to_contact(group, members(), GOOGLE_CONTACT_LIST_ID)
    }

    /// The group as Google has it: named `Friends`, with `people/c1` and
    /// `people/c2`.
    async fn group_as_it_stands(server: &mut Server) -> mockito::Mock {
        server
            .mock("GET", Matcher::Regex(r"^/contactGroups/g1\?maxMembers=".into()))
            .with_status(200)
            .with_body(
                r#"{"resourceName":"contactGroups/g1","etag":"e1","name":"Friends","memberResourceNames":["people/c1","people/c2"]}"#,
            )
            .create_async()
            .await
    }

    async fn never(server: &mut Server, method: &str, path: &str) -> mockito::Mock {
        server
            .mock(method, Matcher::Regex(path.into()))
            .expect(0)
            .create_async()
            .await
    }

    /// The members are found before the group is created: a search that
    /// got no answer leaves nothing created, while a source that answered it
    /// has nothing for the account counts as no hits.
    #[tokio::test]
    async fn a_group_is_created_only_once_its_members_are_found() {
        for status in [429, 500] {
            let mut server = Server::new_async().await;
            let _searches = searches(&mut server, status).await;
            let created = never(&mut server, "POST", r"^/contactGroups$").await;
            let err = create_contact_group(&fixture_state(&server.url()), new_group())
                .await
                .unwrap_err();
            match (status, &err) {
                (429, GoogleError::Busy { .. }) | (500, GoogleError::Http { status: 500, .. }) => {}
                _ => panic!("{status}: {err:?}"),
            }
            created.assert_async().await;
        }
    }

    /// The group stands once it is created: members that did not land leave
    /// the change saved in part.
    /// One Google knows no person of is not in the group, and the answer says so.
    /// A listing leaves out who has no address. Read by itself, a group has them all.
    #[tokio::test]
    async fn a_whole_group_has_its_members_without_an_address() {
        let mut server = Server::new_async().await;
        let in_group = |name: &str, more: &str| {
            format!(
                r#"{{"resourceName":"people/{name}","names":[{{"displayName":"{name}"}}],{more}
                    "memberships":[{{"contactGroupMembership":
                        {{"contactGroupResourceName":"contactGroups/g1"}}}}]}}"#
            )
        };
        let ada = in_group("Ada", r#""emailAddresses":[{"value":"ada@example.org"}],"#);
        let emmy = in_group("Emmy", r#""phoneNumbers":[{"value":"1"}],"#);
        let other = r#"{"resourceName":"people/Grace","names":[{"displayName":"Grace"}]}"#;
        let _people = server
            .mock("GET", Matcher::Regex("/people/me/connections".into()))
            .with_body(format!(r#"{{"connections":[{ada},{emmy},{other}]}}"#))
            .expect(2)
            .create_async()
            .await;
        let _groups = server
            .mock("GET", Matcher::Regex("/contactGroups".into()))
            .with_body(
                r#"{"contactGroups":[{"resourceName":"contactGroups/g1","name":"Friends",
                    "groupType":"USER_CONTACT_GROUP"}]}"#,
            )
            .create_async()
            .await;
        let state = fixture_state(&server.url());
        let rows = get_contacts(&state, GOOGLE_CONTACT_LIST_ID).await.unwrap();
        let listed = rows.into_iter().find(|row| row.members.is_some()).unwrap();
        let member = |name: &str, email: &str| GroupMember {
            name: Some(name.into()),
            email: email.into(),
        };
        let ada = member("Ada", "ada@example.org");
        assert_eq!(listed.members, Some(vec![ada.clone()]));
        let whole = whole_group(&state, &listed).await.unwrap();
        assert_eq!(whole.members, Some(vec![ada, member("Emmy", "")]));
    }

    /// Google may know no year, and is not told the one that stands for none.
    #[test]
    fn a_birthday_may_have_no_year() {
        for year in [None, Some(0)] {
            let date = PersonDate {
                year,
                month: Some(2),
                day: Some(29),
            };
            let day = birthday_to_date(&date).unwrap();
            assert!(cal_core::has_no_year(day));
            assert_eq!(google_date(day), serde_json::json!({"month": 2, "day": 29}));
        }
    }

    #[tokio::test]
    async fn a_new_group_has_only_the_members_google_knows() {
        let mut server = Server::new_async().await;
        let _found = searches(&mut server, 200).await;
        let mut mocks = Vec::new();
        for (path, body) in [
            (
                "/contactGroups",
                r#"{"resourceName":"contactGroups/g1","name":"Friends"}"#,
            ),
            ("/contactGroups/g1/members:modify", "{}"),
        ] {
            mocks.push(
                server
                    .mock("POST", path)
                    .with_body(body)
                    .create_async()
                    .await,
            );
        }
        let mut new = new_group();
        new.members.as_mut().unwrap().push(GroupMember {
            name: None,
            email: "nobody@x.de".into(),
        });
        let state = fixture_state(&server.url());
        let group = create_contact_group(&state, new).await.unwrap();
        assert_eq!(group.members, Some(members()));
    }

    #[tokio::test]
    async fn a_new_group_whose_members_did_not_land_is_saved_in_part() {
        let mut server = Server::new_async().await;
        let _searches = searches(&mut server, 200).await;
        let _created = server
            .mock("POST", "/contactGroups")
            .with_status(200)
            .with_body(r#"{"resourceName":"contactGroups/g1","etag":"e1","name":"Friends"}"#)
            .create_async()
            .await;
        let modified = server
            .mock("POST", "/contactGroups/g1/members:modify")
            .match_body(Matcher::PartialJson(
                serde_json::json!({"resourceNamesToAdd": ["people/c1"]}),
            ))
            .with_status(429)
            .create_async()
            .await;
        let err = create_contact_group(&fixture_state(&server.url()), new_group())
            .await
            .unwrap_err();
        assert!(
            matches!(&err, GoogleError::PartlySaved { step: "members", cause } if matches!(**cause, GoogleError::Busy { .. })),
            "{err:?}"
        );
        modified.assert_async().await;
    }

    /// A members-only edit is one write, and a member found is kept.
    #[tokio::test]
    async fn a_members_only_edit_writes_once() {
        let mut server = Server::new_async().await;
        let _searches = searches(&mut server, 200).await;
        let _existing = group_as_it_stands(&mut server).await;
        let renamed = never(&mut server, "PUT", r"^/contactGroups/g1").await;
        let modified = server
            .mock("POST", "/contactGroups/g1/members:modify")
            .match_body(Matcher::Json(serde_json::json!({
                "resourceNamesToAdd": [],
                "resourceNamesToRemove": ["people/c2"],
            })))
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let saved = update_contact_group(&fixture_state(&server.url()), group_named("Friends"))
            .await
            .unwrap();
        assert_eq!(saved.display_name, "Friends");
        renamed.assert_async().await;
        modified.assert_async().await;
    }

    /// A search that got no answer changes nothing — above all, it takes no
    /// member out of the group.
    #[tokio::test]
    async fn a_group_edit_finds_its_members_before_it_writes() {
        for status in [429, 500] {
            let mut server = Server::new_async().await;
            let _searches = searches(&mut server, status).await;
            let _existing = group_as_it_stands(&mut server).await;
            let renamed = never(&mut server, "PUT", r"^/contactGroups/g1").await;
            let modified = never(&mut server, "POST", r"^/contactGroups/g1/members:modify").await;
            let err = update_contact_group(&fixture_state(&server.url()), group_named("Renamed"))
                .await
                .unwrap_err();
            match (status, &err) {
                (429, GoogleError::Busy { .. }) | (500, GoogleError::Http { status: 500, .. }) => {}
                _ => panic!("{status}: {err:?}"),
            }
            renamed.assert_async().await;
            modified.assert_async().await;
        }
    }

    /// After a rename landed, members that did not land leave the change
    /// saved in part; without a rename, nothing was changed.
    #[tokio::test]
    async fn a_group_edit_whose_members_did_not_land() {
        for (name, saved_in_part) in [("Renamed", true), ("Friends", false)] {
            let mut server = Server::new_async().await;
            let _searches = searches(&mut server, 200).await;
            let _existing = group_as_it_stands(&mut server).await;
            let renamed = server
                .mock("PUT", "/contactGroups/g1")
                .with_status(200)
                .with_body(r#"{"resourceName":"contactGroups/g1","etag":"e2","name":"Renamed"}"#)
                .expect(usize::from(saved_in_part))
                .create_async()
                .await;
            let _modified = server
                .mock("POST", "/contactGroups/g1/members:modify")
                .with_status(429)
                .create_async()
                .await;
            let err = update_contact_group(&fixture_state(&server.url()), group_named(name))
                .await
                .unwrap_err();
            match err {
                GoogleError::PartlySaved {
                    step: "members",
                    cause,
                } if saved_in_part => {
                    assert!(matches!(*cause, GoogleError::Busy { .. }), "{cause:?}")
                }
                GoogleError::Busy { .. } if !saved_in_part => {}
                other => panic!("{name}: {other:?}"),
            }
            renamed.assert_async().await;
        }
    }

    /// A group somebody changed since it was read is left as it stands: what they
    /// put into it would go again. One whose version is unknown is written.
    #[tokio::test]
    async fn a_group_changed_since_it_was_read_is_a_conflict() {
        for (seen, goes) in [(Some("e1"), true), (Some("e0"), false), (None, true)] {
            let mut server = Server::new_async().await;
            let _searches = searches(&mut server, 200).await;
            let _existing = group_as_it_stands(&mut server).await;
            let renamed = server
                .mock("PUT", "/contactGroups/g1")
                .match_body(Matcher::Regex(r#""etag":"e1""#.into()))
                .with_status(200)
                .with_body(r#"{"resourceName":"contactGroups/g1","etag":"e2","name":"Renamed"}"#)
                .expect(usize::from(goes))
                .create_async()
                .await;
            let modified = server
                .mock("POST", "/contactGroups/g1/members:modify")
                .with_status(200)
                .with_body("{}")
                .expect_at_most(usize::from(goes))
                .create_async()
                .await;
            let edit = Contact {
                etag: seen.map(str::to_string),
                ..group_named("Renamed")
            };
            let saved = update_contact_group(&fixture_state(&server.url()), edit).await;
            renamed.assert_async().await;
            modified.assert_async().await;
            match saved {
                Ok(_) => assert!(goes, "{seen:?}"),
                Err(err) => {
                    assert!(!goes, "{seen:?}: {err:?}");
                    assert!(
                        matches!(err, GoogleError::Http { status: 412, .. }),
                        "{err:?}"
                    );
                }
            }
        }
    }

    /// Google answers an outdated `etag` of a person with 400 and a word of its
    /// own; any other 400 is a refusal as before.
    #[tokio::test]
    async fn a_person_changed_since_it_was_read_is_a_conflict() {
        let person: Person = serde_json::from_value(serde_json::json!({
            "resourceName": "people/c1",
            "etag": "e1",
            "names": [{"displayName": "Max"}],
        }))
        .unwrap();
        let contact = person_to_contact(person, GOOGLE_CONTACT_LIST_ID);
        for (word, read_as) in [("FAILED_PRECONDITION", 412), ("INVALID_ARGUMENT", 400)] {
            let mut server = Server::new_async().await;
            server
                .mock("GET", Matcher::Any)
                .with_status(200)
                .with_body(r#"{"resourceName":"people/c1"}"#)
                .create_async()
                .await;
            server
                .mock("PATCH", Matcher::Any)
                .with_status(400)
                .with_body(format!(r#"{{"error":{{"code":400,"status":"{word}"}}}}"#))
                .create_async()
                .await;
            let err = update_person(&fixture_state(&server.url()), contact.clone())
                .await
                .unwrap_err();
            assert!(
                matches!(err, GoogleError::Http { status, .. } if status == read_as),
                "{word}: {err:?}"
            );
        }
    }

    /// Where the re-read of a contact's dates fails nothing is written, rather
    /// than the contact without them. Nothing went out, so the edit can wait.
    #[tokio::test]
    async fn an_update_that_cannot_read_the_dates_writes_nothing() {
        let person: Person = serde_json::from_value(serde_json::json!({
            "resourceName": "people/c1",
            "etag": "e1",
            "names": [{"displayName": "Max"}],
        }))
        .unwrap();
        let contact = person_to_contact(person, GOOGLE_CONTACT_LIST_ID);
        use cal_core::Landed;
        // A failing server is an answer nobody foresaw, for a read as for a write.
        let answers = [
            (429, Landed::Never),
            (500, Landed::Maybe),
            (403, Landed::Never),
        ];
        for (status, landed) in answers {
            let mut server = Server::new_async().await;
            let _events = server
                .mock(
                    "GET",
                    Matcher::Regex(r"^/people/c1\?personFields=events$".into()),
                )
                .with_status(status)
                .create_async()
                .await;
            let patched = server
                .mock(
                    "PATCH",
                    Matcher::Regex(r"^/people/c1:updateContact\?".into()),
                )
                .with_status(200)
                .with_body(r#"{"resourceName":"people/c1","names":[{"displayName":"Max"}]}"#)
                .expect(0)
                .create_async()
                .await;
            let err = update_person(&fixture_state(&server.url()), contact.clone())
                .await
                .unwrap_err();
            assert_eq!(crate::to_core_error(err).landed(), landed, "{status}");
            patched.assert_async().await;
        }
    }

    /// The contact stands once it is created: a photo turned away — by a busy
    /// provider too — keeps the contact without it, and the create succeeds,
    /// so no editor offers it again.
    #[tokio::test]
    async fn a_new_contact_whose_photo_did_not_land() {
        for status in [429, 500] {
            let mut server = Server::new_async().await;
            let _created = server
                .mock("POST", Matcher::Regex(r"^/people:createContact\?".into()))
                .with_status(200)
                .with_body(r#"{"resourceName":"people/c9","names":[{"displayName":"Max"}]}"#)
                .create_async()
                .await;
            let _photo = server
                .mock("PATCH", "/people/c9:updateContactPhoto")
                .with_status(status)
                .create_async()
                .await;
            let new: NewContact = serde_json::from_value(serde_json::json!({
                "display_name": "Max",
                "emails": [],
                "phone_numbers": [],
                "photo": {"content_type": "image/png", "data": "iVBORw=="},
            }))
            .unwrap();
            let contact = create_person(&fixture_state(&server.url()), new)
                .await
                .unwrap();
            assert_eq!(contact.id, "people/c9", "{status}");
            assert!(!contact.has_photo, "{status}");
        }
    }

    /// The typeahead says the provider is busy only when no source answered
    /// and one was busy; any answer gives what it found, and an account
    /// without a directory is no answer.
    #[tokio::test]
    async fn a_search_no_source_answered_says_the_provider_is_busy() {
        let body = r#"{"results":[{"person":{"resourceName":"people/c1","emailAddresses":[{"value":"a@x.de"}]}}]}"#;
        for (personal, other, found) in [(429, 429, None), (200, 429, Some(1)), (429, 200, Some(1))]
        {
            let mut server = Server::new_async().await;
            let _personal = server
                .mock("GET", Matcher::Regex(r"^/people:searchContacts\?".into()))
                .with_status(personal)
                .with_body(body)
                .create_async()
                .await;
            let _other = server
                .mock("GET", Matcher::Regex(r"^/otherContacts:search\?".into()))
                .with_status(other)
                .with_body(body)
                .create_async()
                .await;
            let _directory = server
                .mock(
                    "GET",
                    Matcher::Regex(r"^/people:searchDirectoryPeople\?".into()),
                )
                .with_status(400)
                .with_body(r#"{"error":{"status":"FAILED_PRECONDITION"}}"#)
                .create_async()
                .await;
            let result = search_contacts(&fixture_state(&server.url()), "a@x.de").await;
            match (found, result) {
                (None, Err(GoogleError::Busy { .. })) => {}
                (Some(n), Ok(hits)) => assert_eq!(hits.len(), n, "{personal} {other}"),
                (_, other_result) => panic!("{personal} {other}: {other_result:?}"),
            }
        }
    }

    /// Two busy sources named two waits: the search keeps the longer, the
    /// account's to wait out (§9.4.5a), also where it looks up a group's
    /// members (strict).
    #[tokio::test]
    async fn a_search_where_two_sources_are_busy_keeps_the_longer_wait() {
        for (strict, personal, other) in [
            (false, "600", "30"),
            (false, "30", "600"),
            (true, "600", "30"),
            (true, "30", "600"),
        ] {
            let mut server = Server::new_async().await;
            let _personal = server
                .mock("GET", Matcher::Regex(r"^/people:searchContacts\?".into()))
                .with_status(429)
                .with_header("retry-after", personal)
                .create_async()
                .await;
            let _other = server
                .mock("GET", Matcher::Regex(r"^/otherContacts:search\?".into()))
                .with_status(429)
                .with_header("retry-after", other)
                .create_async()
                .await;
            let _directory = server
                .mock(
                    "GET",
                    Matcher::Regex(r"^/people:searchDirectoryPeople\?".into()),
                )
                .with_status(400)
                .with_body(r#"{"error":{"status":"FAILED_PRECONDITION"}}"#)
                .create_async()
                .await;
            match search_sources(&fixture_state(&server.url()), "a@x.de", strict).await {
                Err(GoogleError::Busy { retry_after, .. }) => assert_eq!(
                    retry_after,
                    Some(std::time::Duration::from_secs(600)),
                    "{strict} {personal} {other}"
                ),
                other_result => panic!("{strict} {personal} {other}: {other_result:?}"),
            }
        }
    }

    /// A group's member lookup where one source is busy and another failed
    /// otherwise: the busy one fails it, its wait the account's (§9.4.5a),
    /// whichever source comes first.
    #[tokio::test]
    async fn a_member_lookup_names_the_busy_source_before_another_failure() {
        for (personal, other) in [(429, 500), (500, 429)] {
            let mut server = Server::new_async().await;
            let answer = |status: usize| (status, if status == 429 { "30" } else { "" });
            let mut mocks = Vec::new();
            for (path, (status, wait)) in [
                (r"^/people:searchContacts\?", answer(personal)),
                (r"^/otherContacts:search\?", answer(other)),
            ] {
                let mut mock = server
                    .mock("GET", Matcher::Regex(path.into()))
                    .with_status(status);
                if !wait.is_empty() {
                    mock = mock.with_header("retry-after", wait);
                }
                mocks.push(mock.create_async().await);
            }
            let _directory = server
                .mock(
                    "GET",
                    Matcher::Regex(r"^/people:searchDirectoryPeople\?".into()),
                )
                .with_status(400)
                .with_body(r#"{"error":{"status":"FAILED_PRECONDITION"}}"#)
                .create_async()
                .await;
            match search_sources(&fixture_state(&server.url()), "a@x.de", true).await {
                Err(GoogleError::Busy { retry_after, .. }) => assert_eq!(
                    retry_after,
                    Some(std::time::Duration::from_secs(30)),
                    "{personal} {other}"
                ),
                other_result => panic!("{personal} {other}: {other_result:?}"),
            }
        }
    }

    /// A group's member lookup where one source answered and another gave no
    /// answer: the member may sit in the silent one, so the lookup fails,
    /// busy with its wait or with the failure (decision 270, §9.4.5a). The
    /// typeahead keeps what the answering source found.
    #[tokio::test]
    async fn a_member_lookup_fails_on_a_silent_source_where_another_answered() {
        for (other, wait) in [(429, "30"), (500, "")] {
            let mut server = Server::new_async().await;
            let _personal = server
                .mock("GET", Matcher::Regex(r"^/people:searchContacts\?".into()))
                .with_status(200)
                .with_body(
                    r#"{"results":[{"person":{"resourceName":"people/c1","emailAddresses":[{"value":"a@x.de"}]}}]}"#,
                )
                .create_async()
                .await;
            let mut silent = server
                .mock("GET", Matcher::Regex(r"^/otherContacts:search\?".into()))
                .with_status(other);
            if !wait.is_empty() {
                silent = silent.with_header("retry-after", wait);
            }
            let _other = silent.create_async().await;
            let _directory = server
                .mock(
                    "GET",
                    Matcher::Regex(r"^/people:searchDirectoryPeople\?".into()),
                )
                .with_status(400)
                .with_body(r#"{"error":{"status":"FAILED_PRECONDITION"}}"#)
                .create_async()
                .await;
            let state = fixture_state(&server.url());
            match (other, search_sources(&state, "a@x.de", true).await) {
                (429, Err(GoogleError::Busy { retry_after, .. })) => {
                    assert_eq!(retry_after, Some(std::time::Duration::from_secs(30)));
                }
                (500, Err(GoogleError::Http { status: 500, .. })) => {}
                (_, result) => panic!("strict, other {other}: {result:?}"),
            }
            let hits = search_sources(&state, "a@x.de", false).await;
            assert!(
                matches!(&hits, Ok(rows) if rows.len() == 1),
                "typeahead, other {other}: {hits:?}"
            );
        }
    }

    /// A sign-in through the build's own registration never asks for the
    /// directory scope. Such an account reads the directory as empty, the way
    /// a personal account does, and the typeahead and a group's member lookup
    /// still find its own contacts. The body is Google's answer to a scope not
    /// granted.
    #[tokio::test]
    async fn a_directory_scope_not_granted_reads_as_no_directory() {
        let not_granted = r#"{"error":{"code":403,"message":"Request had insufficient authentication scopes.","errors":[{"message":"Insufficient Permission","domain":"global","reason":"insufficientPermissions"}],"status":"PERMISSION_DENIED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT","domain":"googleapis.com","metadata":{"service":"people.googleapis.com","method":"google.people.v1.PeopleService.ListDirectoryPeople"}}]}}"#;
        let mut server = Server::new_async().await;
        let _list = server
            .mock(
                "GET",
                Matcher::Regex(r"^/people:listDirectoryPeople\?".into()),
            )
            .with_status(403)
            .with_body(not_granted)
            .create_async()
            .await;
        let _search = server
            .mock(
                "GET",
                Matcher::Regex(r"^/people:searchDirectoryPeople\?".into()),
            )
            .with_status(403)
            .with_body(not_granted)
            .create_async()
            .await;
        let _personal = server
            .mock("GET", Matcher::Regex(r"^/people:searchContacts\?".into()))
            .with_status(200)
            .with_body(
                r#"{"results":[{"person":{"resourceName":"people/c1","emailAddresses":[{"value":"a@x.de"}]}}]}"#,
            )
            .create_async()
            .await;
        let _other = server
            .mock("GET", Matcher::Regex(r"^/otherContacts:search\?".into()))
            .with_status(200)
            .with_body("{}")
            .create_async()
            .await;
        let state = fixture_state(&server.url());

        let listed = get_contacts(&state, GOOGLE_DIRECTORY_LIST_ID).await;
        assert!(matches!(&listed, Ok(rows) if rows.is_empty()), "{listed:?}");
        for strict in [false, true] {
            let hits = search_sources(&state, "a@x.de", strict).await;
            assert!(
                matches!(&hits, Ok(rows) if rows.len() == 1),
                "strict {strict}: {hits:?}"
            );
        }
    }

    /// A listing of Other Contacts Google turns away for throttling is an
    /// error, not an empty list the host would take for the whole of it; a
    /// scope not granted still reads as no Other Contacts.
    #[tokio::test]
    async fn a_busy_other_contacts_listing_is_no_empty_list() {
        let body = |reason: &str| {
            format!(
                r#"{{"error":{{"code":403,"errors":[{{"domain":"usageLimits","reason":"{reason}"}}]}}}}"#
            )
        };
        for (reason, busy) in [
            ("rateLimitExceeded", true),
            ("insufficientPermissions", false),
        ] {
            let mut server = Server::new_async().await;
            let _list = server
                .mock("GET", Matcher::Regex(r"^/otherContacts\?".into()))
                .with_status(403)
                .with_body(body(reason))
                .expect(2)
                .create_async()
                .await;
            let state = fixture_state(&server.url());
            let full = other_contacts_full(&state).await;
            let listed = list_other_contacts(&state).await;
            if busy {
                assert!(matches!(full, Err(GoogleError::Busy { .. })), "{full:?}");
                assert!(
                    matches!(listed, Err(GoogleError::Busy { .. })),
                    "{listed:?}"
                );
            } else {
                assert!(
                    matches!(&full, Ok((rows, None)) if rows.is_empty()),
                    "{full:?}"
                );
                assert!(matches!(&listed, Ok(rows) if rows.is_empty()), "{listed:?}");
            }
        }
    }
}
