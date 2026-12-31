---
title: "Adapters"
---

An **adapter** turns one provider's API into Aperio's `cal-core` vocabulary.
Each has a [repository of its own](/developers/#the-repositories),
`aperio-cal/<provider>`. In it,
`adapter-<provider>` is a normal Rust library that implements the `cal-core`
feature traits it can support, and `adapter-<provider>-plugin` exposes it over
the plugin ABI.

## The capability model

A provider implements only the traits it can. Capabilities are declared in
the plugin's `plugin.json` and surfaced to the UI so it can hide
affordances a backend can't fulfil.

| Trait | Provides |
|---|---|
| `CalendarFeature` | calendars + events |
| `TasksFeature` | task lists + tasks (+ optional sections, assignees, membership) |
| `ContactsFeature` | address books + contacts |

A "tasks-only" provider like Todoist or Vikunja declares only `["tasks"]`;
a full provider like Google or Exchange declares calendars, tasks and
contacts.

## How the host reads data: full vs. delta vs. range

Adapters differ in how they enumerate changes, which the host must respect
when caching:

- **Delta / sync-token** providers return *changes since a token*
  (Google `syncToken`, Graph `delta`, CalDAV `sync-collection`, EWS
  `SyncFolderItems`). A `410 Gone`/invalid token means "do a full resync".
- **Folder-complete** snapshots return the *entire* set (EWS events after
  the folder-sync rework, CalDAV/iCloud events via PROPFIND-enumeration +
  `sync-collection`, iCal feeds). These set `ChangeSet.complete = true` so
  the host stores an unbounded cache window and serves every later view
  range straight from the snapshot.
- **Range-scoped** reads return only what overlaps a time window
  (Google/Graph event reads, plus the legacy CalDAV ctag fallback for
  servers without `sync-collection`). The host keeps a bounded cache window
  for these and re-fetches when the view moves outside it.

> **The host's token is authoritative for a delta.** `get_*_delta(…,
> since_token)` must compute its changes relative to `since_token` — the
> cursor the host's cache is actually at — **not** any cursor the adapter
> persists for itself. Other host paths read the same provider on their own
> schedule (the reminder scanner calls `get_events` directly), so a stateful
> adapter that drains from its *own* advancing cursor would skip changes that
> path already consumed but the host never cached, stranding an edited event
> at its old time until a full resync. CalDAV is the model — `sync-collection`
> drains straight from the passed token; EWS learned this the hard way and
> now seeds its `SyncFolderItems` drain from `since_token` too.

> **Reads never block the first paint.** `get_events`/`get_tasks`/
> `get_contacts` serve whatever snapshot exists *right now* and run the
> refresh in the background (stale-while-revalidate). When it lands the host
> tells `cache_updated` and the view re-reads. A slow cold sync — e.g. a
> first iCloud full fetch — therefore fills in progressively instead of
> freezing startup for 20 s+.

> **Recurring events.** Most adapters return the recurring **master** with
> its `RRULE`; the core lays out the occurrences of the visible range
> (`cal_core::expansion`), and of the reminders the same way. Adapters must
> therefore pass a master through even when its *first* occurrence falls
> outside the requested window (it may still recur into it). Microsoft Graph is the exception — it uses
> `/calendarView`, which expands occurrences server-side.

> **A changed occurrence has an id of its own.** CalDAV, Google and EWS keep
> an occurrence somebody changed apart from its series, and their adapters
> return it as an override with the id `{series}::rid::{slot}`. The slot is
> the instant the rule gives the occurrence, and it stays put when the
> occurrence is moved (`cal_core::split_override_id` reads it).
> `update_event` with such an id writes that one occurrence, and
> `delete_event` with it removes that one occurrence, so the series skips
> the slot from then on. That is also how a changed occurrence moved to
> another calendar leaves its source. An adapter that cannot find the
> occurrence in its slot fails the call. It never writes to or deletes the
> series instead, because a provider keeps no copy of what that overwrites.
> `add_event_exdate` on a slot that holds an override removes the override
> too, however far it was moved.

> **A new series can bring its changed occurrences.** A series that is moved,
> copied or duplicated is created anew, and `NewEvent::changed_occurrences`
> holds the occurrences changed on their own as rows with the ids
> `{series}::rid::{slot}`; the slot counts, the series in front of it is the
> old one. Only an adapter whose manifest says
> `recurrence.takes_changed_occurrences` gets any, and it writes all of them
> with the series or fails the create: the user was told that none is lost. An
> adapter that writes a series in steps (`NewEvent::settles_in_steps`) writes
> them there too and takes the series back where one fails; what the steps may
> take grows with them (`NewEvent::settle_budget`). The host refuses rows an
> adapter does not take, rows without a series, and a row for a deleted
> occurrence (`host_core::event_write::guard_changed_occurrences`). Their
> people follow the series: invitations go out for them only where they do for
> the series, under its organizer.

> **Attendee scheduling is server-side, never client SMTP.** When the user
> opts to notify, the adapter asks the *provider* to email attendees:
> EWS flips `SendMeetingInvitations*` to `SendToAllAndSaveCopy`, Google
> appends `?sendUpdates=all`, and Graph sends automatically once attendees
> are in the body. On CalDAV the server schedules by itself (RFC 6638,
> detected at discovery via `schedule-outbox-URL`): a new event gets
> `ORGANIZER`+`ATTENDEE` only when the server schedules and the user
> notifies. Every update reads the resource and carries `ORGANIZER`,
> `ATTENDEE`, `SEQUENCE` and `STATUS` back verbatim, changing rows only for
> a changed invitee list (`scheduling::plan_block`), because on such a
> server a PUT without `ORGANIZER` cancels the meeting. Each calendar
> carries a `supports_scheduling` flag — static for EWS/Google/Graph,
> runtime-detected for CalDAV — that gates the UI toggle. The transient
> `send_invitations` (on `NewEvent`/`Event`) and `send_cancellations` (on
> `delete_event`) ride the call, never the stored data. Note: on Graph,
> attendees are in the body only when notifying; on a scheduling CalDAV
> server the organizer's copy *is* the invitation, so every saved change
> reaches the attendees (see `always_notifies_attendees` below).

> **The organizer is never an attendee.** Providers list the organizer among
> the attendees, and an appointment made in Outlook lists nobody else. The
> rule lives in `cal_core::attendee`:
> - **On read**, each adapter hands its rows to `people_from_read`, which
>   drops the organizer's row from `attendees` and `attendee_responses`. The
>   row is found by the provider's own flag (EWS `ResponseType` "Organizer",
>   Graph response "organizer", Google `attendees[].organizer`), or, where
>   there is none (CalDAV), by the normalised address equal to the organizer.
>   An unknown organizer drops nothing.
> - **Only the organizer notifies.** The adapter says whether the connected
>   account organizes the event (EWS `MyResponseType`, Graph `isOrganizer`,
>   Google `organizer.self`, CalDAV `ORGANIZER` equal to any of the account's
>   calendar-user addresses). The provider's answer counts first, even without
>   an organizer address. Without an answer, an event with an organizer is
>   `organized_elsewhere` and one without is the account's own
>   (`cal_core::attendee::organized_elsewhere`). For an event organized
>   elsewhere the editors offer no "notify attendees", and a meeting provider
>   attached to it invites nobody (`host_core::meetings::meeting_guests`).
> - **On write**, both hosts run `host_core::event_write` before any store
>   sees the event: `guard_update` drops the organizer, clears
>   `send_invitations` unless the account organizes the event and someone
>   else is invited (or was, until this edit removed them), and sets
>   `keep_attendees` when the edit left the invitees as the cache last read
>   them. EWS, Google and Graph then leave the provider's attendee list alone,
>   so a title or time change never rewrites it. An empty list alone never
>   clears the provider's; `clear_attendees`, set when the edit removed every
>   invitee the cache had read, does. `guard_create` does the same for a create; a create derived from an
>   existing event carries that event's `organizer` and
>   `organized_elsewhere` (never sent) so it applies there too.

> **The iCalendar UID.** `Event::ical_uid` carries the appointment's RFC 5545
> UID where the provider keeps one; an occurrence and a changed occurrence
> carry their series'. A file import finds by it what the target calendar
> already holds. It is never written on an update. A create asks for one
> through `NewEvent::uid_to_keep`, named apart on purpose: the surfaces build
> creates by spreading a read event, and a copy, a split's tail or a carved-out
> occurrence must never take the source's UID. Only an import sets it; a move
> to another calendar gets a new one. CalDAV, Exchange and the local store
> keep it; Google keeps it only for an imported invitation (`events.import`),
> and otherwise Google and Graph mint their own. Where the calendar already holds
> the UID, CalDAV refuses the create and Google is asked first
> (`events.list?iCalUID=`); both answer `cal_core::WriteRefusal::UidTaken`. The
> local store and Exchange do not check: there the import's own look at what
> the calendar has (`cal_core::import_into::look_into`) is the only guard. `Calendar::keeps_uid` says whether a
> create keeps the UID it asks for (CalDAV, Exchange, the local store); where
> not (Google's ordinary create, Graph, a device calendar), the import does
> not ask what the calendar holds, as nothing could be found, and says so. An
> adapter that starts reading a field the cache holds needs a
> `CACHE_GENERATION` bump (`host_core::cache`), or unchanged rows never get it
> (generation 8 did this for the UID). An adapter whose events token names
> its own reading (CalDAV's zone reading, Google's and Microsoft 365's
> `READING_RULE`) raises that instead, which reads only its own calendars
> again. Exchange's `READ_RULE` only re-emits the items the adapter has
> cached, without asking Exchange; a field its item parser did not keep needs
> `ITEM_PARSER` and `READ_RULE` together (see the Exchange page). A calendar
> listing is not such a field:
> every pass reads it anew and replaces what changed, so a new field on
> `Calendar` reaches every account on the next pass (generation 9 bumped for
> `invitation_import` and `keeps_uid` anyway).

> **What a calendar says about time zones.** Four fields on `Calendar`
> (DESIGN-event-time-zone.md, T8), which each adapter sets per calendar; the
> editors read only these, never an adapter's name. `time_zones`
> (`cal_core::CalendarZones`) names the zones an event with a time of day
> can carry there: `"all"`, `"none"` or a list of canonical tzdata names
> (Exchange lists the zones its CLDR table writes with a Windows id; see the
> EWS page; the device calendars list the zones their platform names, P2).
> `end_zone` says whether an event's end keeps a zone of its own
> (not on the iPhone: EventKit keeps one zone per event). `occurrence_zone`
> says whether a changed occurrence of a series can carry a zone of its own
> (decision E11; true for CalDAV, iCloud and Google; Exchange says false, and
> a changed occurrence's row there carries its series' zones). An iCal feed says
> false, since nothing writes to it; its rows still
> carry the zones its reader reads. `clears_zone` says whether a save can
> take an event's zone away, leaving it without a zone of its own (decision
> H3); the device calendars say false, since nothing proves a device row's
> zone removed (A1). The editors keep "no zone of its own" in the zone list
> there, marked with the reason, but do not let it be chosen (H3).
> A listing without the fields reads as every zone, an end zone, no
> occurrence zone and a zone a save can take away. The manifest no longer
> names zones:
> `recurrence.time_zones` in a `plugin.json` is refused.

> **A row whose zones are not its own.** `Event::zones_read_only` marks a
> row the reader holds as one occurrence of a series whose rule it does not
> read (decision H4): its zones are not its own to change, and the editors
> show them read-only. Only a reader sets it,
> and `NewEvent` has no such field, so a copy or move into another calendar
> never carries it. Microsoft 365 sets it on every occurrence and exception
> row; an adapter that reads its series leaves it false and lets
> `occurrence_zone` decide.

> **Invitations from a file.** `Calendar::invitation_import` says what
> creating a meeting someone else organizes does in a calendar: `kept`
> (organizer and invitees stay, nobody is told), `kept-tentative` (so, with
> the account's answer reading tentative afterwards) or `not-kept`, the
> default. The import marks such a create `NewEvent::keeps_invitation` with
> the `organizer`; both hosts run `cal_core::attendee::guard_invitation_import`
> before the adapter sees it, which drops the organizer and the invitees where
> the calendar keeps nothing. An adapter that says `kept` writes the
> invitation as someone else's without a word to anyone, and treats one whose
> organizer is the account itself as the account's own meeting. The local
> store says `kept`: it keeps the organizer in a column of its own (migration
> 48) and reads such an event as organized elsewhere. CalDAV says `kept`
> (scheduling markers, see the CalDAV page); Exchange says `kept-tentative`:
> the meeting goes in as its organizer's request, made an appointment by a
> tentative reply that is saved, not sent, and moved into the calendar asked
> for where Exchange filed it in the default one (see the EWS page). Google says
> `kept` for the primary calendar only and imports the meeting as a private
> copy (`events.import`, see the Google page). Exchange and Google share two
> rules in the core: whose meeting a marked create is
> (`cal_core::attendee::invitation_organizer`) and whom it names
> (`invitation_attendees`: the file's invitees without the organizer, the
> account added). CalDAV checks the organizer against every address of its
> identity in its own code, and the local store keeps the organizer as the
> file gives it.

> **And some take only an attendee's own changes.** On a scheduling CalDAV
> server (iCloud), a meeting somebody else organizes accepts the attendee's
> reply and the attendee's own alarms and refuses everything else (RFC 6638
> §3.2.2.1). Those calendars carry `invitations_reply_only`, and the editors
> show such a meeting read-only apart from those, with a delete that tells the
> organizer (decisions 77a, 83b; `invitation_locked` in
> `cal_core::attendee_notice`). Microsoft Graph leaves the flag false: it mails the
> guests by itself, but it takes an invitee's edits.

> **Some providers always notify.** On an RFC 6638 CalDAV server (iCloud)
> and on Microsoft Graph, a saved change to a meeting the account organizes
> and its deletion reach the attendees whatever the request says. Those
> calendars carry `always_notifies_attendees` (and a display-only
> `notifier_name`), and the core's rules (`attendee_notice` and
> `cancellation_notice` in `cal_core::attendee_notice`) give a sentence that says who
> informs the attendees instead of a notify checkbox or a "remove without
> notifying" choice the provider would not keep (decisions 76a, 80a, 82b).

> **Free/busy lookup** runs through `get_free_busy(emails, range)` and the
> host `check_availability` command (the dialog's "Check availability"
> button). Each provider answers in its own dialect: EWS `GetUserAvailability`
> SOAP (`RequestedView=Detailed`, one `MailboxData` per address, results in
> request order), CalDAV/iCloud an RFC 6638 iTIP `VFREEBUSY` POSTed to the
> principal's `schedule-outbox-URL` (busy periods parsed out of the
> `schedule-response`), Google `POST /freeBusy`, Graph `POST
> /me/calendar/getSchedule`. All degrade gracefully: a mailbox the server
> can't resolve yields an empty slot list rather than failing the call.
> Everything else that keeps the provider from answering must fail the call:
> empty slots read as everyone free. The host turns the slots into a verdict
> per attendee (`host_core::free_busy`); a failed call is said with its
> reason.

> **RSVP** rides three pieces: read-side population of `Event.organizer` +
> `attendee_responses` (per provider — CalDAV `ATTENDEE;PARTSTAT`, EWS
> `ResponseType`, Google/Graph `responseStatus`), `current_user_email()`
> for the "am I a non-organizer attendee?" gate (CalDAV
> calendar-user-address, Graph `/me`, Google primary-calendar id, EWS
> login), and `respond_to_event(event, status, send_response)`: EWS
> `AcceptItem`/`DeclineItem`/`TentativelyAcceptItem`, Graph
> `/accept|/decline|/tentativelyAccept`, Google self-`responseStatus`
> patch + `sendUpdates`, CalDAV `PARTSTAT` PUT (RFC 6638 servers auto-emit
> the iTIP `REPLY`; `Schedule-Reply: F` suppresses it). `NeedsAction`
> isn't respondable. The shim maps a null `current_user_email` slot to
> `Ok(None)` so read-only adapters hide RSVP rather than erroring.

> **A new event has a key.** `NewEvent::key` is a UUID the host draws once for
> one creation it may come back to; without one the adapter draws its own. The
> adapter gives it to the provider in whatever the provider keeps: CalDAV as the
> event's `UID` and its resource's name, Google as the event's id, Graph as its
> `transactionId`, Exchange as a named property. So a create whose answer got
> lost is looked for instead of reported as failed, and nobody is invited twice.
> `created_event_id(calendar, event)` says whether an earlier try made the
> event, and under which id. It looks by the event's key alone, never by title
> or time, and one that could not look is an error, never `None`: after a `None`
> the host may send the create again. An id says that the event was made, not
> that everything the adapter writes after it is there (a series' deletions and
> changed occurrences, the invitations). An event moved to another calendar
> since is not found. An adapter that cannot tell leaves the default
> `Unsupported`. A create that keeps a file's UID or invitation has no key to
> look by (`NewEvent::key_to_look_by`).
>
> New tasks and contacts have one as well (`NewTask::key`, `NewContact::key`),
> and `created_task_id(list, key)` and `created_contact_id(list, key)` look by
> it. CalDAV and Exchange answer them. Under the default `Unsupported` the host
> looks for a lost task or contact among the rows of its list, by what they
> hold, and asks the user where that does not settle it.

> **A creation with a key can be finished later.** An adapter that writes a new
> event in steps does not take it back for something that may pass (a busy
> provider, no time left, a server error, a lost answer, a refused sign-in) when
> the event has a key, unless the create itself told the invitees. It leaves the
> event as far as it got and answers `Error::created_may_stand`, with the wait the provider named. The next
> try names that event in `NewEvent::resumes`: the adapter then creates nothing,
> reads the event, makes the deleted and changed occurrences that are missing,
> and invites whoever is not invited yet. What an earlier try already did is no
> error. With a key, an event whose create brought no clear answer counts as an
> earlier try's too. It never deletes an event it resumes; a step the provider
> turns down for good answers `Error::left_unfinished`. Every adapter that
> answers `created_event_id` and creates in steps has to do both. Google and
> Microsoft 365 get it from `series_steps::Run`, Exchange has its own run
> (`adapter-ews/src/series_create.rs`).

> **A series as the provider holds it now** comes from
> `get_series_rows(master)`: every stored event of the series, its head and
> its changed and cancelled occurrences, under the ids `get_events` gives
> them. The host reads it before it sends the series to its guests as an
> invitation file whenever its cache cannot vouch for every row: a cache
> that holds only a window (Google), and any cache right after a write,
> which still shows the series as it was before. It also reads it before a
> move, a copy or a duplicate writes the series anew, for a move always from
> the provider (`host_core::series_read::whole_series`). CalDAV reads the
> series' one resource, EWS the series head and each changed occurrence's own
> item, Google the events with the series' `iCalUID` (`singleEvents=false`,
> `showDeleted=true`), an iCal feed its file. The default is `Unsupported`;
> the host then refuses to send, or to write the series anew, rather than do
> it from stale rows. So an adapter whose events carry a repeat rule needs it.

> **Moving within one account** goes through `move_event(event_id,
> from_calendar_id, to_calendar_id)`: the provider's own move, which keeps
> the UID and everything else it stores on the event, a series its changed
> occurrences. CalDAV sends WebDAV `MOVE` (`Overwrite: F`, the resource
> keeps its name), EWS `MoveItem`. Both answer with a `MovedEvent`: the id
> and calendar the event has at its new place, which hold as soon as the
> provider moved it, and the event read back there, or why that read
> failed, as an error object (`Error::to_write_error`, a `WriteError` of
> kind and text), so the host says the cause in words and a busy read as
> busy (`Error::read_back_failed`);
> the host carries its groupings and private reminders to the new id either
> way. The host uses it for a meeting whose invitations go out as
> a file, where the guests know it by its UID; iCloud refuses a second
> resource under the same UID, so creating at the target before deleting at
> the source cannot keep it. The default is `Unsupported`, and the host then
> creates at the target and deletes at the source, as for every other move.
> An adapter that implements it also answers `moves_events()` with `true`:
> the calendar rows carry that to the frontends, which ask before a move that
> writes the event anew and loses something, and ask nothing where the
> provider moves it. A plugin's shim answers it from the vtable: a filled
> `move_event` slot is the yes.

> **A guest's answer to an invitation sent as a file** goes through
> `record_guest_answer(meeting, address, status, occurrence)`: the answer a
> reply file brought (`METHOD:REPLY`), entered where the provider keeps it,
> silently. `occurrence` names one occurrence by its slot, `None` the whole
> meeting. CalDAV sets the guest's `PARTSTAT` in the stored text under the
> ETag it read — in the series head and every changed occurrence for the
> whole meeting, only in that occurrence's own block for one — and iCloud
> keeps it without sending mail, as the meeting names no organizer. `Ok(false)`
> means no row could keep it (the guest is not stored, or the occurrence has
> no block of its own). A provider that drops an answer the organizer sets
> (Exchange) leaves the default `Unsupported`; on either, the host keeps the
> answer itself, in a synced preference per meeting, guest and occurrence.

> **The user's own answer to one occurrence of a series** goes through
> `respond_to_occurrence(series, occurrence, status, send_response)`, by
> the occurrence's slot: only that occurrence takes the answer. The host
> calls it for an id of the form `{series}::rid::{slot}`, which the surfaces
> send when the editor was opened on "only this occurrence". The default is
> `Unsupported`, and it is never widened to the whole series:
> `respond_to_event` on the series id answers every occurrence (on Exchange,
> a decline takes the series out of the calendar). Exchange answers the
> occurrence's own item, found by its `OccurrenceItemId`; Google patches the
> instance; CalDAV sets `PARTSTAT` only in the occurrence's own block.

## Contact channels carry a label

`Contact.emails`, `Contact.phone_numbers` and `Contact.urls` are lists of
`ContactValue { value, label }` — the label being free text, because two of
the five contact providers store whatever word the user typed. Each provider
records the same idea in its own way, and the adapter translates at its edge:

| Provider | Where the label lives | Free labels? |
|---|---|---|
| CardDAV | `TYPE` parameter; Apple's grouped property + `X-ABLabel` for custom ones | yes |
| Google People | `type` on each `emailAddresses`/`phoneNumbers`/`urls` entry | yes |
| Exchange (EWS) | the entry `Key` (`MobilePhone`, `HomePhone`, …) | no — four voice slots + fax, three email slots |
| Microsoft Graph | the collection the value sits in (`mobilePhone`, `homePhones`, `businessPhones`) | no — and `mobilePhone` holds exactly one |
| Local store | stored verbatim as JSON | yes |

Three rules follow from that asymmetry:

- **The value always travels, the word may not.** On a fixed-slot provider,
  a label with no slot of its own (or one already taken) falls back to the
  next free slot rather than dropping the value. What can't be written at
  all is logged, never discarded silently. The fallback deliberately skips
  Exchange's fax keys: a voice number filed under `HomeFax` would be dialled
  as a fax by every other client.
- **A masked write replaces, so read before you write.** Google's
  `updatePersonFields` clears any listed field the body omits. Aperio models
  one dated entry (the anniversary) but Google lets a contact carry several,
  so `update_person` re-reads `events` and passes the others back through —
  without that, renaming a contact deleted every custom date on it.
- **A bare string is still a legal channel.** Everything stored before
  labels existed is a plain `"max@example.com"` on the wire and in the
  cache, so `ContactValue` deserialises both shapes, and the core's contact form
  (`cal_core::contact_form`) hands the frontends one.

Alongside the channels, a contact carries `anniversary`, `job_title` and
`department`. Every provider has all three except **Microsoft Graph, which
has no anniversary property on `contact` in v1.0** — only `birthday`. It
stays null on Outlook accounts rather than being faked onto another field.

It also carries the honorific `name_prefix` ("Prof. Dr.") and `name_suffix`
("jun."): vCard `N` components 4/5 on CardDAV, `honorificPrefix` /
`honorificSuffix` on Google People, `title` / `generation` on Graph. **EWS
surfaces both only inside the read-only `CompleteName` wrapper**, so the EWS
adapter neither reads nor writes them — they stay null there rather than
being written somewhere they could not round-trip.

## When a provider is busy, or a save lands in part

The surfaces translate a few error shapes into sentences; an adapter produces
them through `cal_core` and never writes the token text itself. Each shape is
a fact of the error (`cal_core::WriteError`: its refusal, a busy answer's word
and reach, the wait, a step run's reason and invitees, what a series rewrite
would lose, a zone a calendar cannot store for a series, a leftover), built by
the core's constructors and read by the core from there, never from the text.
A loss and a zone have their own constructors,
`Error::exceptions_would_be_lost` and `Error::series_zone_not_storable`;
`Error::refused` takes neither refusal.
The error crosses to the surfaces as that object (JSON in the error's
message), and the surfaces ask the core what it says; the core alone writes
the text a log shows. A guard test
(`crates/marker-text`) fails on any production
string literal outside `cal-core/src`, attribute arguments included, that
starts with a token or names a wait; text built from pieces it cannot see.
The core asks it of its own crates, each adapter of itself (`every_check!`
of `adapter-checks`), and each app of what it writes.

- **A busy provider** is `cal_core::Error::provider_busy(BusyDetail, BusyReach)`:
  a `forbidden` refused as `provider-busy`. The reach says what
  else the throttle turns away: `Account` for a provider that throttles the
  whole account or mailbox (and every adapter that serves one kind of data),
  `Family` where kinds of data sit on limits or servers of their own:
  Google's APIs (Calendar, Tasks and People are limited apart) and CalDAV,
  whose address books may sit on a server of their own (its calendars and
  task lists share one: a busy answer for one of them is met again by the
  other's first call). Use it only for a
  request that did nothing — HTTP 429, a provider's own throttling answer
  (Google's `rateLimitExceeded`, Exchange's `ErrorServerBusy`), or a 503 with
  `Retry-After` on a request that writes nothing. A write answered 503 may
  have been carried out, and a replayed write's answer may be about its first
  attempt: both stay unsure (a network error). A quota used up for hours is no
  throttle. Where the provider names how long to wait, pass it:
  `Error::provider_busy_waiting(detail, reach, Some(wait))` keeps it, in
  whole seconds rounded up, and the log text shows it as `wait=<seconds>`
  behind the word (`cal_core::retry_after` reads a `Retry-After` in seconds or as an
  HTTP date). Read a provider's own
  wait (a reset time, a field in its error body) on the busy answer only: some
  send it on every answer. Where it names a point in time on the server's
  clock, measure it against the answer's own `Date`. Where one answer names
  two waits, keep the one that ends later. The wait travels with
  the refusal; no sentence says it, and a part a created task stands without
  (`LeftOut::new`) drops it: nothing waits for that part. The host keeps it in a gate
  per account: until it has passed, Aperio's own reads of what the answer reached do
  not ask, while what the user starts still does (stage 1b-1b of the pending-changes
  arc; the reminders ring from what it read last, and a task list's own person is the
  one the host noted). Log one line at `info` per busy answer as well, with the
  `Retry-After` (or the provider's own back-off).
  A step run that gives up passes on what is left of the wait with its
  outcome (`Error::deletions_not_kept`, `Error::created_may_stand`), and the
  busy answer that named it (`Error::with_wait_busy`, kept by
  `cal_core::NamedWait`), so the gate holds as far as that answer reached;
  without it, only the kind of data of the call waits.
- **A status the server turned a write down with** goes through
  `Error::turned_down(status, answer)`: for 400, 403, 413, 415, 422 and 507 it
  is `ServerRefused`, with the status and the reason the answer gives; for any
  other status it is `None`, and the adapter's own error stands. 429 is among
  those (`WriteRefusal::turned_down_by_status` calls it `ProviderBusy`): the
  wait it names is the adapter's to read. A 403 on a write is a refusal
  because signing in again would change nothing; on a read, and for a scope
  the sign-in was never granted, it stays `Authentication`. Map every write
  through one function of the adapter (`to_write_error` in all of Aperio's),
  every read through another.
- **A read a write depends on** that got no answer (busy, no connection, a
  gateway's 502 to 504) fails the write, or leaves it in part where something
  landed. Read as "there is none", it reported a step as done that never
  happened. An answer, even a refusal, may be read as "this server has none".
- **A save of several requests** whose later request fails after an earlier
  one landed goes through `Error::after_landed(step)`: whatever the cause,
  it becomes the leftover `partly-saved`, with the step and the cause as
  facts (`WriteError::step`, `WriteError::cause`); its log text names the
  step, then the cause's code and text for anything but a busy answer (an error
  that is already a leftover, `created-may-stand` or `partly-saved`, passes
  through unchanged), and the surfaces
  close the editor with a sentence saying why. Never return a refusal there:
  the surfaces read it as "nothing was changed" and invite the user to save
  again, creating a second item. Send a follow-up request only where it
  changes something. Name the step after the request that was turned away,
  in one word; use the core's words where they fit (`ASSIGNEES_STEP`,
  `SECTION_STEP`, `PARENT_STEP`, `MEMBERS_STEP`), since the surfaces say
  the save stopped when saving that part (and whatever came after it is
  missing too). A task's status change sent as a request of its own is
  `cal_core::STATUS_STEP`, and so is any request before it that fails while
  that change is still due, since the status was not sent either. The hosts
  read any other step as a status that went out with the fields (a completed
  recurring task still gets its next turn).
- **Whoever stores the repeat rule moves the task on.** For a rule an adapter
  keeps in its provider's own field (`cal_core::recurrence_needs_extras` says no),
  Aperio creates no next turn. `update_task` with a completed turn has to leave
  the task open on its next one, and answers with it. Vikunja and Exchange do
  that on the server; where the provider only stores the rule, as CalDAV does,
  the adapter writes `cal_core::moved_on`. Aperio then creates a completed copy
  as a record of the turn, unless a completed task of that title stands on those
  days: the task itself after its last turn, or a copy the provider made.
- **A request that never left** (no connection could be made) is
  `Error::unreached(detail)`, of the kind `ErrorClass::Unreached`, not a network
  error: a lost answer may have been carried out, this one was not. It reads as
  "nothing was changed", so an editor stays open and the change waits and is
  sent again: say it only where the provider carried nothing out. Once an
  earlier attempt of the same request was sent, the failure is a network error;
  after an earlier request of the same save it goes through
  `Error::after_landed` like any other failure. A request that could not be built never left either, but
  would fail the same way again: a plain network error. Exchange, Google and
  Microsoft 365 tell the two apart (`Unreached`, `NotBuilt`); a step run reads
  both as nothing sent. A meeting provider says unreached for a new meeting
  whose request never left; any other lost answer makes the host say that the
  meeting may exist and where to look (`Error::meeting_may_stand`).
  Google and Microsoft 365 also say unreached for a write they answered 401,
  when the sign-in could not be renewed for any reason but a refusal or a
  throttled token endpoint (`not_renewed`), or when the retry could not
  connect: the write was sent, but not carried out. A sign-in phase that never
  reaches its token endpoint is a refused sign-in like any other, `<phase>:
  network error: …`.
- **A walk or a fallback** stops at a busy answer: asking the next task list,
  or falling back to a full read, meets the same throttle, and a read that
  gives up on part of the data must not be cached as the whole.
- **A sign-in phase in a plugin** reports its failure through
  `plugin_sdk::auth_error(phase, error)`, which keeps an error that says more
  than its kind (a busy token endpoint) as it is; a token endpoint never
  reached is a refused sign-in, `<phase>: network error: …` (above).

## The adapters

Each one is a repository of its own, [aperio-cal](https://github.com/aperio-cal)`/<name>`,
which builds and tests alone, against the core. Only the local store and the
phone's device calendar are part of the core. `crates/adapter-checks` holds what
Aperio asks of every adapter, as tests it runs itself.

| Adapter | Crate | Capabilities | Protocol |
|---|---|---|---|
| [Local store](/developers/adapters/local/) | `adapter-local` | calendars, tasks, contacts | host SQLite (source of truth) |
| [CalDAV / iCloud](/developers/adapters/caldav/) | `adapter-caldav` | calendars, tasks, contacts | CalDAV / CardDAV |
| [Google](/developers/adapters/google/) | `adapter-google` | calendars, tasks, contacts | Google REST APIs (OAuth2) |
| [Microsoft Graph](/developers/adapters/microsoft/) | `adapter-microsoft-graph` | calendars, contacts | Microsoft Graph (OAuth2) |
| [Exchange (EWS)](/developers/adapters/ews/) | `adapter-ews` | calendars, tasks, contacts | Exchange Web Services (SOAP) |
| [Vikunja](/developers/adapters/vikunja/) | `adapter-vikunja` | tasks | Vikunja REST API |
| [Todoist](/developers/adapters/todoist/) | `adapter-todoist` | tasks | Todoist REST v2 (+ Sync API) |

There is also an iCal/ICS subscription adapter (`adapter-ical`,
read-only calendar feeds).

And on the phones, the device calendar adapter (`adapter-device-calendar`)
reads and writes the calendars of the iPhone's EventKit and Android's
`CalendarProvider`. It writes no repeat rule, so its manifest names no
frequency and the editors offer no repeat there (decision P1 in
DESIGN-event-time-zone.md). A create or an update that brings a rule all the
same, by a move, a copy, an import or a cut series, is refused before the
bridge is asked (`series-not-storable`): every such road creates before it
deletes, so the original stays. Its calendars list the zones the platform
names (P2): each bridge puts the platform's zone names on every calendar
row as `zone_names` (Foundation's `TimeZone.knownTimeZoneIdentifiers`,
Java's `TimeZone.getAvailableIDs()`), Rust keeps each zone named under any
name, canonical, and a create sends the name the platform lists for the
zone (`Europe/Kiev` for `Europe/Kyiv` on older tzdata). Whether an end keeps a
zone of its own comes from the same listing as `end_zone` (false on the
iPhone, true on Android), and its calendars say `clears_zone` false (A1,
H3). The contract below holds both keys. It talks JSON with the native bridges through
`DeviceCalendarProvider`; UniFFI's `DeviceEventStoreBridge` only hands the
strings across. Device events carry no ETag and the adapter has no delta:
every pass reads the whole window, and no proof (`keep_fields`,
`clear_zone`) ever holds for a device row. An event's zones cross raw, as
`tzid` and, on Android, `end_tzid`, and the adapter reads them with
`cal_core::read_edge_zones`, the rule Google reads with; every occurrence
reads like a single. `shared/contracts/deviceEventZones.json` pins the keys,
and a Rust test in `aperio-host` and the phone's `scripts/check-ffi-bridges.mjs` hold
both bridges to it. A write always sends both zones, `null` where Aperio
knows none: the iPhone then keeps EventKit's zone and never sets `nil`,
which would float the event; Android keeps the zone it stores (decision A1
in DESIGN-event-time-zone.md), and only a new Android event gets `UTC` for
an edge without a zone Android lists. A create sends the platform's
spelling (tzdata's where the platform lists no name for the zone), and `UTC`
for an end without a zone beside a start with one. An update sends a zone
the edit names anew in the platform's spelling, as a create does: the host
compares each edge with the copy it last read and marks the changed ones
(`Event::zone_changed`, `Event::end_zone_changed`). Every other zone goes as
read, even one the platform lists under another name (3a). A zone or an
instant the device's answer does not carry, the adapter logs (F3).

Each page below covers the protocol, the authentication flow, provider
quirks worth knowing, and how to test the adapter.
