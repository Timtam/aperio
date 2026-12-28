---
title: "Exchange (EWS)"
---

**Crate:** `adapter-ews` · **Capabilities:** calendars, tasks, contacts

Exchange Web Services is the older SOAP/XML API for on-premises Exchange and
older Microsoft 365 tenants — used where Graph isn't available.

## Protocol

SOAP over HTTPS. Requests are XML envelopes (`soap.rs` builds them,
`mapping.rs` parses the responses):

- **Autodiscover:** the endpoint can be discovered from an email address.
- **Sync:** `SyncFolderItems` returns changes for a folder with a sync
  state token. The adapter first does an **id-only probe** to learn the
  change counts cheaply, then fetches item bodies with `GetItem`.

## Authentication

Basic auth (username/password) over TLS, or NTLM depending on the server.
The endpoint is discovered or user-supplied.

## Quirks

- **A busy server.** `ErrorServerBusy`, as a response code or as a fault sent
  with HTTP 500, and HTTP 429 are a busy provider (`busy_detail`, decision
  270): the request did nothing, and `cal_core::Error::provider_busy` says so
  on every path, reads included, where it was a refusal (`server-refused`) on
  a write and a protocol error on a read. The wait it names
  (`BackOffMilliseconds`, a 429's `Retry-After`, `busy_wait`) travels with
  it as its wait, and it reaches the whole account (`BusyReach::Account`):
  Exchange throttles per mailbox. A read of the copy a write needs
  that is busy says busy, never `copy-unreadable`. Where a later request of a
  save is turned away after an earlier one landed, the change stands in part
  (`EwsError::PartlySaved`, 277): a contact photo whose old picture was
  deleted before the upload failed, and an invitation from a file once its
  request stands (see below). An exception detached as a single whose delete
  fails is no error, or the host would send the change again and detach
  another one: the single comes back with `original_left_in`, and the host
  deletes the exception by itself, as soon as Exchange takes that. A new contact whose photo upload fails is still
  returned, with `has_photo` false, and the editor says so. The GAL walk ends
  at the first busy prefix with that error, so the GAL cached before stays.
- **Folder-complete events.** EWS keeps a per-folder in-memory view of
  *every* item it has seen, so its event read is **folder-complete**: it
  emits the full set with `ChangeSet.complete = true`, and the host stores
  an unbounded cache window. This is what fixed a class of "event in a new
  month doesn't appear" bugs — the sync cookie is folder-wide, so a
  range-filtered emit would miss unchanged items in newly-viewed ranges.
- **Recurring masters always pass** the folder filter; recurrence shapes
  are enriched via `GetItem`.
- **ChangeKey churn.** An edited item keeps its item id but rotates the
  `ChangeKey` embedded in the composite id, so the cache purges the whole
  native group before re-inserting (avoids stale duplicates).
- **A change and a deletion go over the version the user saw.** The ChangeKey
  is that version. `update_event` reads the item first and compares: another
  key is `Conflict`, with nothing sent. The `UpdateItem` names the key it read
  and asks for `NeverOverwrite`, so a change made in between is refused too
  (`ErrorIrresolvableConflict`, `ErrorStaleObject`). `DeleteItem` has no such
  setting; the key is read right before. A changed occurrence whose own item
  could not be read names no version (`inherited:`). A contact goes over the
  ChangeKey its edit was made from the same way, without a read before it: every
  field is written. Tasks are written with `AlwaysOverwrite`.
- **An exception carries its own content.** A changed occurrence is an item of
  its own on the server, with its own subject, body, location and reminder. The
  read used to build its row from the SERIES and fetch the exception's item
  only to keep one boolean from it (`cancelled`), so the occurrence appeared
  under the series' subject and a save wrote that subject back (decision 58a,
  measured in live round 5). The per-occurrence `GetItem` now keeps the item
  (`ModifiedOccurrence::own`) and `mapping::override_event` builds the row from
  it through the same `to_event` every other row goes through; only what the
  SERIES owns — the calendar, the colour, the slot in the pattern, and since
  step 4e the zones — still comes from the master. An item that cannot be read, or that answers for another
  slot, leaves the row inheriting the series' content and says so in the log:
  an inherited value is wrong, a guessed one would be worse.
- **An all-day exception names its slot by its day.** EWS reports an
  all-day item's instants, an occurrence's `OriginalStart` among them, as
  midnight in the item's own zone — mostly: after a write by Aperio before
  PR 8a (UTC midnights, no zone) Exchange kept the old zone's midnights and
  labelled them UTC (live round 3). The read samples the day 13:45 into it,
  in the zone Exchange names for that boundary (`all_day_zone` for the
  start and the slots, `all_day_end_zone` for the end, decisions 217 and
  233): an id the CLDR table maps, an id that is tzdata's own name
  (`Europe/Berlin`, 236), or a zone Exchange defines in full (a custom one
  such as `Customized Time Zone`, read by `zone_definition`, 232 and 239);
  UTC for an item made without a zone. That is exact for a midnight the zone
  names, and the intended day for a label off by any offset in
  (−10:15, +13:45], New Zealand's summer included. It re-anchors the start, the series'
  exceptions and the override id's slot to this device's local midnight of
  that day (`all_day_anchor`, `override_slot`, decision 215). Where
  Exchange names no zone the adapter can read, the sample is taken in UTC
  with the same window. An exception's own copy, which
  an update compares with, is read in its series' zone like its row. With
  the raw instant, a device
  more than twelve hours from the mailbox's zone read the neighbouring day: the
  views hid it, and the reminders, which honour single changes since decision
  214, silenced it. Writing finds the exception by either spelling
  (`names_override`), so an id minted before still resolves. These slots are
  this device's local midnights, so the events token names the device's zone
  as well as the zone translation: a device that moved reads the folder again,
  and its ids follow (decision 216). Deleting one day of an all-day series
  reads the server's slot in the series' zone before it compares, so a device
  far from the mailbox's zone finds the day it names, and a neighbour, a whole
  day away, never comes within the tolerance. Without a zone it compares the
  raw instants as before and aborts rather than trust a sampled day.
- **Exceptions keep their rule field.** Editing one changed occurrence writes
  to the exception's own item, which the override id finds from the series
  head on every write. That update never sends `DeleteItemField
  calendar:Recurrence`: Exchange refuses it on an exception
  (`ErrorInvalidPropertyDelete`) and fails the whole update. The returned event
  keeps the override id.
- **An exception cannot pass its neighbours.** Exchange refuses to move an
  exception onto or past a neighbouring occurrence of its series
  (`ErrorOccurrenceCrossingBoundary`; Outlook has the same rule), and one whose
  time would overlap another (`ErrorOccurrenceTimeSpanTooBig`). The adapter
  then detaches it the way Aperio moves any unchanged occurrence on its own:
  it creates a single at the new time and deletes the exception's item
  without a cancellation. The event that comes back is the new single. If the
  delete fails, the move stands: the single comes back with
  `original_left_in`, and the host deletes the exception as soon as Exchange
  takes that. The single is created in the zones the exception's row carries, its
  series' (DESIGN-event-time-zone.md, E6; step 4e); one the server cannot
  store or does not list falls away (F3, 41a).
- **A range's dates carry a zone.** Exchange appends a zone to a series'
  `StartDate`. Measured is `Z`, both times `2026-10-19Z` on an all-day
  series: once on one Aperio created without a zone (live round 2), and once
  on an Outlook one whose start zone Aperio's update had set to Greenwich
  while its end zone stayed W. Europe (round 3). Both sit at offset 0, so `Z`
  cannot tell the request's UTC context from the series' own zone.
  A series in W. Europe, read without a `TimeZoneContext`, carries an offset
  on both dates instead: `2026-11-04+01:00` (the 8a live test, 2026-10-10).
  So `Z` does not come on every series. The reader keeps only the date
  (`range_date`), both when it parses `EndDate` and when it turns a cached
  range into `UNTIL`. Before READ_RULE 3 it cut only `T` and `+`, so
  `UNTIL=20261105ZT235959Z` came out and the expanders refused the rule: the
  series showed and reminded only at its master's start, its first slot,
  even where that occurrence had been changed or deleted. Changed
  occurrences are rows of their own and still appeared. The
  adapter's own InstanceIndex lookup (`nominal_occurrence_index`) read the
  same rule, so skipping one occurrence of such a series, as a group carry
  does, failed with "could not compute the InstanceIndex"; it reads a fresh
  GetItem, so the parse side alone mends it. EWS tasks
  share the reader, but their cached rows are not re-emitted (see TODO).
- **A task carries one reminder.** `ReminderIsSet` with `ReminderDueBy` is a
  fixed time. `ReminderIsSet` without `ReminderDueBy`, a reminder with no time
  of its own, is a shape Exchange takes and keeps (live, 2026-11-08); it reads
  as "at the due date" (relative 0) and is written back in that shape. Until
  then every save sent `ReminderIsSet=false` for it, so ticking such a task
  off switched its reminder off, and a new task with "at the due date"
  arrived without one. Any other relative reminder has no place in the single
  field and is not sent.
- **Exchange moves a repeating task on by itself.** Marking one completed makes
  a completed task of its own for that turn, whose id `UpdateItem` answers with,
  while the task goes on to its next one ([Updating
  Tasks](https://learn.microsoft.com/en-us/previous-versions/office/developer/exchange-server-2010/aa563020(v=exchg.140)),
  `Task.Update` of the managed API; not measured live). So Aperio finds the turn
  recorded already, and reads the list again for the new day.
- **A series' end date is a whole day on its own clock.** Exchange keeps
  every occurrence on `EndDate`, counted on the clock the series repeats on:
  a daily 00:30 Berlin series ending on 3.11. keeps the 3.11. and not the
  4.11. (still the 3.11. in UTC), and a daily 20:00 New York series ending on
  5.11. keeps the 5.11. there (live round 10a, M1, M2, 2026-10-17). The
  manifest says so with `recurrence.ends_by_date`, and the core reads that
  fact, never the adapter's name (DESIGN-series-time-zone.md, 140a).
  - **Reading.** An `EndDate` D reads back as the `UNTIL` that
    `cal_core::until_through` spells for "through D" on the series' clock
    (`READ_RULE` 7, 107b). That is `DT235959Z` wherever every reader counts
    that text through D, and the last instant of D on the series' clock
    where the 105a guard would read it as a cut: west of UTC at 24:00 less
    the zone's offset (New York 19:00, 20:00 in summer, gives
    `…T045959Z` of the next UTC day; Los Angeles 16:00, 17:00), and east of
    UTC at the hour UTC's midnight falls on (Berlin 01:00 in winter gives
    `…T225959Z` of D, 02:00 in summer `…T215959Z`). An all-day series, a
    series without a zone, and one whose zone Aperio cannot read keep
    `DT235959Z`. `READ_RULE` 7 emits every cached item again under it.
  - **Writing.** Every write of an end — a create, an update, a copy, a
    move, a split's remainder — goes through `cal_core::written_end_day` on
    the clock the rule is written on: on a create the written zone, else
    UTC (Aperio creates a series without a zone in UTC); on an update the
    rule's clock, the stored zone or the new one where the update moves it
    (decision 241). The date is the last day whose occurrence, at the
    master's wall time on that clock, starts at or before the `UNTIL`, so
    the end read back above compares equal to itself and is written as D. An
    unflagged `…T235959Z` counts as its own date: the repeat field has
    always written that text for a day typed. A cut (`truncate_tail_overrides`,
    decision 254) stays flagged and is counted as the instant it is: a
    weekly Monday series cut on a Monday ends on the Sunday before, and
    Exchange keeps such a date (M3); a 106a cut at 19:00 New York
    (`…T235958Z`) ends on the day before. A deleted occurrence on the end day
    stays deleted (M4). An all-day series keeps the date it names, and an
    all-day cut already sends the day before (M6). A cut on a clock Aperio
    cannot read is refused with the unreadable-zone sentence (256).
- **Occurrences are found by their slot.** Skipping one occurrence
  (`add_event_exdate`) probes the series' `InstanceIndex`es with `GetItem`.
  It matches an exception by its `OriginalStart`, the slot it fills, not by
  its `Start`, which moves when the exception is moved. A new series' deletions
  are found the same way (next item).
- **A new event carries its key.** `CreateItem` knows no request twice, so
  every create writes the event's key (`NewEvent::key`) into a named property
  of the item (`AperioKey`, `created_under_field_uri`). Where the answer was
  lost, cannot be read or is a failure of the server
  (`ErrorInternalServerError` and its kin), `FindItem` looks for the item with
  that key in the calendar, at once and once more after a wait. Found, it is
  the event; the create is never sent twice. `created_event_id` looks for the
  same key, once. A new task, contact and contact group carry their key in the
  same property, and `created_task_id` and `created_contact_id` look for it in
  their folder. Built from the documentation, unmeasured.
- **A new series takes its deletions and its changed occurrences one at a
  time.** `CreateItem` takes a series' rule but not its deleted or changed
  occurrences (`DeletedOccurrences` and `ModifiedOccurrences` are read-only),
  so a series created with either — a split's new part, a move, a copy, a
  duplicate, the editor's calendar change — goes through `series_create`
  (decisions 202-213, 225, 263-266):
  - Deletions before the device's day are not written again
    (`cal_core::deletions_from_today`); with none left and no changed
    occurrence it is the single `CreateItem` of any series, invitations
    included.
  - The series is created with `SendToNone`. A `CreateItem` turned down whole
    is that error; where the answer was lost and the series is not found by
    its key, it may stand (`created-may-stand: create-answer-lost`);
    a request that never left (`EwsError::Unreached`, a connect failure) is
    a request never sent (`Error::unreached`), and one that could not be
    built (`EwsError::NotBuilt`) a plain network error; nothing stands
    after either.
  - From the confirmed create there are 15 s
    (`cal_core::SERIES_WITH_DELETIONS`) and one more for each changed
    occurrence, at most 30 (`NewEvent::settle_budget`): the master is read,
    then each deletion is deleted again with `SendToNone` and no ChangeKey,
    found by its slot. The `InstanceIndex` the rule's UTC expansion guesses
    (`nominal_occurrence_index`) is only where the search starts: the
    occurrences Exchange answers bound it, the spacing of those read picks the
    next index, and a bound past the series' end is approached by halving, at
    most 64 reads a slot. When the nearest occurrence before the slot and the
    next one after it are neighbours, or the series ends before it, the stored
    rule makes none there, so it is skipped (207, 266). A UTC expansion is a
    whole day off for a Monday 00:30 in Berlin; judged by it, every deletion
    would have been skipped. An all-day slot is compared by the day it names. A
    changed occurrence without a place is never skipped: the series is deleted
    again.
  - Once the deletions are made, each changed occurrence is read at its index
    (`get_occurrence_content`), compared with its row and updated by its own
    ItemId, with `SendToNone` and only in what differs (`plan_update_in`),
    read and written in the series' zones, as Exchange keeps none of an
    occurrence's own; a description the series has and the row lacks is
    emptied. A lost answer is decided by reading it again.
    `ErrorOccurrenceCrossingBoundary` — it would stand on or past a neighbour
    — and `ErrorOccurrenceTimeSpanTooBig` — its time would overlap one — put
    it back until one that was in its way has left. Where none leaves any
    more, the one in the way of the most others (among equals the one with the
    longest way) is created as a single appointment, silently, and deleted
    from the series, as a changed occurrence moved there later is
    (`api::detach_exception`), and the others are tried again. A take-back
    deletes those singles too; where the answer to creating one was lost, that
    single may stand, and it is reported as `created-may-stand`. Not measured
    live yet (TODO).
  - The master is read again: its `DeletedOccurrences` must be exactly the
    ones deleted, and its `ModifiedOccurrences` must hold every one written.
    With invitees, one `UpdateItem` then re-sets only
    `calendar:RequiredAttendees` with `SendToAllAndSaveCopy` — the invitation
    —, and a second read proves it kept the deletions (a new start, end, zone
    or pattern would have dropped them). Measured live (round 11, 2026-10-18):
    the invitation's iCalendar carries the deletions as `EXDATE`, and the
    invitee gets exactly one invitation; 60 deletions took 10.7 s in 123
    requests.
  - `ErrorServerBusy`, as a response code or an HTTP 500 fault, and HTTP 429
    are waited out by the `BackOffMilliseconds` the answer names (or a 429's
    `Retry-After`; where it names none, the step backs off on its own clock)
    while it fits: for a write the slowest request so far has to fit after
    it, too (`cal_core::may_send`), for a read only the wait. A step that no
    longer fits right after such a
    wait, or once the waits took half the time to settle or more, fails as
    `busy`, not `time` (`cal_core::out_of_time_reason`, 276), and a series
    taken back for it says the provider was busy. Of the waits Exchange
    named, the one ending last is kept (`cal_core::NamedWait`): a shorter
    one never shortens it,
    and what is left of it travels with the outcome (`deletions-not-kept`,
    `created-may-stand`) as its wait, with the busy answer that named it
    (`wait_busy`, the whole mailbox): until it has passed, Aperio asks
    nothing of the mailbox of its own accord (the account's gate, stage
    1b-1b of the pending-changes arc; the reminders ring from what it read
    last). The take-back sits out what
    is left of it before its first delete where that, and the time the
    delete takes (the slowest request so far, at least the 5 s floor it is
    always given), fit what is left of the time kept for it
    (`cal_core::take_back_wait`); a longer one is not waited, and the first
    delete goes out at once (226).
    A lost delete answer, or a delete the server failed at, is decided by
    probing the occurrence; a ChangeKey refusal reads the master's key and sends once
    more.
  - The invitation is sent only inside the steps' time; the reads that prove
    the result may borrow a few seconds past it, no write does. Every read
    goes out while any time is left, and is sent again where its answer was
    lost, says nothing, or the server failed at it; one that hangs is cut off
    at half the time left (not before 5 s), so that another one fits.
  - Where the read after the invitation brings no answer, the series is kept:
    its deletions were proven before anyone was invited, and taking it back
    would mail everyone a cancellation for a look that was missed. The event
    carries the ChangeKey the invitation's answer names and why the series was
    not seen (`last_look_error`), and the surfaces ask the user to check it.
    `ErrorItemNotFound` or `ErrorFolderNotFound` there is the series gone.
  - A step stopped by something that may pass — a busy server, no time left, a
    failure of the server, a lost answer, a refused sign-in (HTTP 401 or its
    SOAP codes, not `ErrorAccessDenied`), an HTTP 404 of the address — leaves the
    series as far as it got where the event has a key
    (`cal_core::left_for_later`): `created-may-stand` with the wait Exchange
    named. The next try names it (`NewEvent::resumes`), and nothing is created:
    - The master is read first. Where it is gone or cannot be read, that is
      the answer.
    - What `DeletedOccurrences` holds already is done, a changed occurrence
      deleted there too: it stands as an appointment of its own, or somebody
      deleted it since. The search passes over the indexes Exchange answers as
      deleted (`Place::Blind`), and a slot among them is one deleted already.
    - Every other changed occurrence is compared again and written where it
      differs. The proof lets the series hold more deletions than this run made.
    - A single appointment carries the series' key and its slot
      (`{key}/{slot}`) in `AperioKey`. A try with a key looks for it before it
      creates one: also a series that was taken back may have left it. A lost
      answer to creating it is decided the same way.
    - The silent `CreateItem` stores the invitees, so they do not say whether
      they were invited. `calendar:MeetingRequestWasSent` does: only where it is
      true does the resume send no invitation. Not measured live yet.
    - The resumed series is never deleted. A step Exchange turns down for good
      answers `partly-saved` (`EwsError::Unfinished`).
    - A series found by its key after an unclear create counts as resumed: it
      may be an earlier try's.
  - Any other failure of a first try deletes the series again inside the 15 s
    kept for that, cancelling only where an invitation may have gone out (every
    failure of the invitation but one Exchange turned down whole, one refused
    for the sign-in or a gone item, and one that never left). A write counts as
    done only where its answer says `Success`; an empty or unreadable 200 is
    read as a lost answer and decided by reading the series:
    `deletions-not-kept` (a refusal) when it is gone, `created-may-stand` (a
    network error, never a refusal) when it may stand, saying where the
    invitees may have heard of it (`invited` in its text).
  - On `adapter_ews::write`, never with an id: one INFO line per skipped
    slot; on success one INFO line with the counts, the time and every slot;
    on failure a WARN where the proof found other deletions, and one WARN
    with the counts, the time, the step that failed and why. A lost create
    answer whose series is not found has that WARN too.
  - The manifest declares it (`recurrence.deletions_in_steps`), and the
    surfaces show a "please wait" dialog while such a series is created.
- **A write turned down whole is a refusal.** Every write maps through
  `to_write_error`: a busy server first (`ErrorServerBusy`, also in an HTTP
  500 fault, and HTTP 429) is `provider-busy` (decision 270); any other code of
  `REFUSED_WRITE_CODES` and the refused statuses 400, 403, 413, 415, 422 and
  507 are `server-refused`. `ErrorAccessDenied` is one of the codes: to a write
  it means no rights, which no new sign-in gives; to a read it stays a sign-in
  failure.
- **The iCalendar UID comes with the details.** The detail `GetItem` asks for
  `calendar:UID` (live rounds ICS to ICS-4 read it there); `SyncFolderItems`
  does not, as nobody measured whether it may. A row has its `ical_uid` once
  enriched, and a changed occurrence takes its series'. A create with
  `uid_to_keep` (an import) writes `<t:UID>` before `<t:Start>`, which
  Exchange keeps (live round ICS, its step ICS-6). Whether it refuses a UID the
  calendar already holds is unmeasured; the import marks those first.
- **An invitation from a file goes in as its organizer's request.** Calendars
  say `invitation_import: kept-tentative`. `CreateItem` refuses an
  `Organizer` field (live round ICS), and a meeting it makes with invitees is
  the mailbox's own. So a create marked `keeps_invitation` whose organizer is
  not the mailbox (`cal_core::attendee::invitation_organizer`,
  `kept_invitation.rs`) writes the request that organizer would have sent:
  `MimeContent` with `METHOD:REQUEST`
  (`ical_mapping::mapping::invitation_request`, naming
  `cal_core::attendee::invitation_attendees`: the file's invitees without
  the organizer, and the mailbox where the file did not name it), with
  `SendToNone`. Exchange stores that as a meeting request message, not an
  appointment (ICS-2). `TentativelyAcceptItem` with `SaveOnly` on it makes
  the appointment — their organizer, the invitees, the file's UID, the
  mailbox's answer tentative — sends nothing, leaves no draft, and moves the
  request to Deleted Items (ICS-3, ICS-4). The adapter soft-deletes it from
  there, recoverably (a failure only logs; the appointment stands). Exchange
  files the appointment in the default calendar, whichever folder the request
  went to (live round ICS-6, run 170846), so the adapter asks where it is
  (`item:ParentFolderId`) and, in any other folder, moves it there
  (`MoveItem`, the folder without its change key). A move that fails deletes
  the appointment again, telling nobody, and fails the create: the import
  lands where it was asked to or not at all. With that clean-up done the
  failure is a refusal (`EwsError::TakenBack`), whatever the move answered —
  only a busy Exchange stays busy —, so the import list offers the meeting
  again. Then the adapter reads the
  appointment back. Any other step that fails once the request stands — the
  tentative reply, asking for the folder, the read-back, or a move whose
  clean-up fails too — leaves something in the mailbox, and the create says
  it stands in part (`EwsError::PartlySaved`, 277), never that nothing was
  changed. Live round ICS-7 (run 172507) moved one into a folder of
  its own, keeping its organizer, invitees, tentative answer, UID and
  reminder, with nothing sent; one imported into the default calendar was
  not moved. The mailbox's address is the login where that is an
  email (`own_address`); a `DOMAIN\user` login names none, and then every
  marked create counts as someone else's. Live round ICS-5 (run 130307) made
  a single, one whose file did not name the mailbox, a series with a gap, an
  all-day one and the mailbox's own meeting that way: nothing in the Inbox,
  Drafts or Deleted Items, nothing sent, and the own meeting stayed the
  mailbox's own. Exchange stored the all-day one in UTC
  (`tzone://Microsoft/Utc`, midnight to midnight), which reads as its day,
  and the series' zone under the file's TZID (see Reading below).
- **The organizer is listed as an attendee.** Exchange puts the organizer
  into `RequiredAttendees` with `ResponseType` "Organizer"; for an appointment
  made in Outlook it is the only row. The adapter drops that row by its flag
  (`cal_core::attendee::people_from_read`), so it also goes when
  `<t:Organizer>` names the organizer by an Exchange-internal (EX) address.
  `MyResponseType` "Organizer" says the mailbox organizes the item; any other
  answer makes the event `organized_elsewhere`, even without an organizer
  address, and only the organizer notifies. "Unknown", or no
  `MyResponseType`, is no answer: then an item with an organizer is
  `organized_elsewhere` and one without is the mailbox's own. An update whose invitees did not change
  (`keep_attendees`) sends no `calendar:RequiredAttendees`, so Exchange keeps
  its own list, the organizer's row included. One that removed every invitee
  (`clear_attendees`) deletes `RequiredAttendees` and `OptionalAttendees`,
  and with notifying on, Exchange is asked to send the removed a
  cancellation (not yet measured live). Without this an appointment
  from Outlook failed to save with `ErrorInvalidRecipients`: Aperio asked to
  notify, and the only recipient was the sender.

## Time zones

EWS names an event's zones, one at each edge, by a **Windows id** (`W.
Europe Standard Time`); the rest of Aperio uses tzdata names. The translation lives in the
`microsoft-zones` crate, which the Microsoft 365 adapter shares, and in
`windows_tz.rs` for what is Exchange's alone (a zone it defines in full, the
translation id), over a table generated from the Unicode CLDR
`windowsZones.xml` that the core keeps (`cal_core::windows_zone`, shared with
the iCalendar reader):

- **The data is pinned.** `crates/cal-core/cldr/` holds the XML, its
  Unicode License V3 and `SOURCE` (release tag, publication date, URLs,
  sha256). `cargo xtask windows-zones` generates
  `crates/cal-core/src/windows_zone/table.rs` from it; CI runs it with
  `--check`.
- **Reading.** Every timed event reads both its zones, each edge on its own
  (`microsoft_zones::read_edges`); an all-day event, an occurrence and a
  changed occurrence read none of their own (DESIGN-event-time-zone.md, T2,
  E11). A changed occurrence's row carries its series' zones, read only
  (`override_event`, READ_RULE 10, step 4e, P3); an all-day one none. A series created without a zone comes back with the start zone
  `Greenwich Standard Time` and the end zone `tzone://Microsoft/Utc`; that end
  zone means no zone at either edge (measured for series and an all-day
  single). Otherwise each edge's id reads as the zone of its
  default ("001") row, in tzdata's canonical spelling (`India Standard Time` →
  `Asia/Kolkata`). Exchange keeps one id for a group of cities on one clock, so
  a Vienna series reads back as Berlin. An id the table does not know that is
  tzdata's own name reads as that zone (decision 236). Exchange stores an
  imported invitation's series that way, under the file's TZID: the start
  zone as `Name="Europe/Berlin"` beside an empty `Id`, the end zone the other
  way round (live round ICS-5), so a zone with an empty `Id` is named by its
  `Name` (`zone_definition::element_zone_id`). An id nothing names whose
  definition Exchange sends beside it (`Customized Time Zone`, decision 232,
  or a registry-only id) reads as the tzdata zone that runs that clock
  (`windows_tz::read_series_definition` over `cal_core::zone_with_clock`,
  decision 279): +00:00 throughout is no zone; otherwise the device's own zone
  where it runs that clock, else the first Windows id's default zone in the
  table's order, else the first listed zone. Clocks are compared as the
  table's clock guard compares them, over five years from the first day the
  guard compared (`CLOCKS_COMPARED_FROM`) or from the series' first day if
  that is later, so the clock is matched where the series runs now and the
  reading does not change with today's date. The zone must also read the
  definition's offset at the series' first start, because every later
  occurrence repeats that wall time: a fixed UTC−06:00 definition first used
  in December 2025 is `America/Regina`, not `America/Edmonton`, which ran
  −07:00 then. The answer is remembered per definition, first start and
  device zone. Each edge reads its own definition; an end with the start's
  id but no definition of its own reads the start's (D5). Both edges are
  named from the event's start, and the device is asked only for a
  definition. `UTC`, a UTC name, an unknown id
  without its definition, a definition that cannot be read, and one no zone
  runs mean no zone at that edge; a series without a start zone repeats in
  UTC.
- **Ids the server knows.** A server refuses a save naming an id it does not
  know (`ErrorTimeZone`, and the whole save fails); Exchange 2019 does not know
  `Sao Tome Standard Time`, nor, in November 2026, CLDR release-49's
  `British Columbia`, `Alberta` and `Manitoba Standard Time` (live test). The adapter asks each server once
  (`GetServerTimeZones`: on the first create with a zone at either timed
  edge, the first update of a timed item that is not an occurrence, or the
  first save of a changed occurrence with a zone, which may be created as a
  single, see above) and
  writes only ids it knows. A zone with an id the
  server does not know, like one CLDR names no id for or an id on another
  clock, refuses a series' save by name, at its start and at its end
  (`series-zone-not-storable`, the zone its `zone`, the reason its detail,
  decision 98a, 3d D4): written
  without a zone, the series would stand on UTC, and an update without a
  zone keeps the series' old zone in Exchange. An update refuses only where
  that zone would go out and the server does not already hold it. A single
  drops such a zone on create and keeps the server's zone at that edge on an
  update (`UTC` where the server stores that edge so; the whole pair as it is
  where the server stores it in a form Aperio cannot name), with a log line
  (F3). An update that writes no zone (a title, a reminder) still
  saves.
  If the server cannot be asked, or its answer cannot be read, the CLDR ids are
  written and the next save asks again.
- **Zones the calendar names.** Each Exchange calendar lists the zones an
  event with a time of day can carry there (`Calendar::time_zones`,
  decision 97a, T8 in DESIGN-event-time-zone.md): every canonical tzdata
  zone the table writes with a Windows id, 334 with CLDR release-49 and
  tzdata 2026f. The adapter computes the list once per process from the
  same table it writes with (`windows_tz::stored_zones`), and a test holds
  it to the zones the writer names, with Troll, Scoresbysund, Casey and
  Vostok left out. `cargo xtask windows-zones` writes only the table. The
  editors read the list as the calendar's own statement and name no
  provider. UTC is no zone and is not listed; Exchange stores a UTC series
  without one. What one server does not know is not in it either; a series'
  save refuses it and a single drops it, as the bullet above says. Each
  calendar says `occurrence_zone: false`: a changed occurrence keeps no zone
  of its own there (E11, P3).
- **Switching to UTC.** An update without a zone leaves a series its zone
  (live round 1). So a series master whose server copy repeats on a named
  zone and that an edit puts on UTC, or on no zone, gets Exchange's own
  `UTC` zone written first, then its slot on the new clock and its rule
  (decision 99a). A new series in UTC still writes no zone (26a), and an
  edit without the server's copy writes as before. A server whose zone list
  lacks `UTC` refuses the switch by name at a series' start; elsewhere the
  edge keeps the server's zone, else takes the other edge's id. Since 3d the
  same holds for every timed event and each edge, but a single's zone is
  taken away only on the host's proof that the user removed it
  (`Event::clear_zone`, `clear_end_zone`, set by `guard_update` like
  `clear_recurrence`: the same known ETag as the copy the edit came from): a
  row read before READ_RULE 9 carries no single's zone, and its ChangeKey is
  still the item's. Without the proof the edge keeps the server's zone;
  without the server's copy a zone is taken away only on the proof, and an
  edge emptied without it is unknown, so no zone goes out. A series that stays
  one needs no proof (99a).
- **Writing.** An all-day event writes no zone (`cal_core::written_zone`).
  A zone makes Exchange move an all-day series to that zone's midnights and
  stretch it over more days (live test). Any other event writes each edge's
  zone through the core's rule for zones (`series_clock_zone`, then
  `canonical_zone`): no zone at either edge, a UTC name or an unknown name
  writes no zone; any spelling of a zone writes that zone's id; an edge
  without a zone beside one with a zone writes Exchange's own `UTC` (on a
  server without it, on an update the server's zone at that edge, else the
  other edge's id; a series' start refuses). The zones go out as a pair or
  not at all: where an edge's zone is one Exchange cannot store and the
  server holds that edge in its own form (an id it does not list, a
  definition, a name only tzdata knows), the pair stays as the server holds
  it; a zone Exchange can store replaces a definition or a tzdata name with
  its id (except where `keeps_its_definition` holds, below). A create returns the
  zones it wrote. A changed occurrence writes no zone, though its row carries
  its series' (P3).
- **An update writes the zone first** (decisions 240, 241). A new zone keeps
  the item's stored wall clock and relabels it: Start and End written before
  it moved by the offset (round 1, B2), and so did an update that sent the
  zone without them — a single created in Aperio, Monday 00:30 in Berlin,
  made weekly landed on Sundays at 23:30 (the 8a live test). So the zones
  go first, when an edge's zone, the all-day flag or the slot changes; a
  moved single sends its zones again, as insurance (3d, D3), only where each
  edge has a zone or is stored as UTC.
  Where an edge's zone names another clock than that edge's stored one
  (compared as the read
  side maps an id, each boundary on its own, so `W. Europe Standard Time` and a stored
  `Europe/Berlin` are one clock, and `Romance Standard Time`, Paris, is
  another, though it shows the same time today), Start, End and
  IsAllDayEvent follow it even where they did not change; a slot written
  only for that is the server's,
  so a boundary another device moved is not put back (106). The rule comes
  last, on the new zone's day, and only where its built form changes (241):
  a zone change writes no rule while the series' first day and weekday stay
  the same on the new clock, and rewrites it where the switch moves them, as
  near midnight. That covers a single made a series (the zone-first live
  test, L1, L1b) and a zone switch on a stored series, which keeps the
  instant (L3a, L3b;
  no editor offers one yet, DESIGN stages 11 and 12). L4a to L4e are the
  counter-checks.
- **An all-day series given a time** (decision 244) writes IsAllDayEvent,
  Start and End before the zone, Start and End again after it, and the rule
  last, always. On a daily series the zone first is refused whole
  (`ErrorOccurrenceTimeSpanTooBig`: on the new zone's midnights each day
  is two days long, L2); a weekly one took it (round 2, B4), and gets the
  same order all the same. Without the rule, the series lands a day late:
  Exchange reads the range's StartDate again from the all-day day it stored
  in UTC (M1, M2). With it, it lands right (M7, M8), and so does Aperio's
  own request, at 10:00 and at 00:30 (N1, N1b), also on an all-day series
  Outlook stored in W. Europe, where the zone stays (O1 daily, O2 weekly).
- **A save that would drop a series' exceptions asks first** (decisions
  243-253). Exchange drops every changed and deleted occurrence of a series
  when an update writes its Start and End (the zone-first live test: L3a, L3b,
  M3, M6) or its pattern — its frequency, the days or the interval it repeats
  on (the days and the interval: round 6, P1, P2); the days compare as the set
  Exchange keeps, written in week order. Its range — the COUNT (M5), an end
  date instead or no end (round 8, U1-U3), an earlier end or a smaller COUNT
  that cuts occurrences off (round 9, V1, V2) —, a title (M4) and the same
  zone written again (N3) keep them. The update builder plans what it rewrites
  (`UpdatePlan::rewrite`: slot, zone, pattern) and where a deleted occurrence
  stands afterwards (`Placement`): moved as the first occurrence moved, so it
  keeps its place in the pattern, which is how Exchange numbers occurrences (a
  move, a zone switch, a rule shifted with its start by
  `cal_core::shift_series`, with or without a week start that changes no day,
  as the editor leaves it out; R1-R3); at its own instant under a new pattern;
  or nowhere it can tell, where the pattern and the slot change together,
  where `cal_core::shift_series` would not shift the rule, or where a clock it
  needs cannot be read. The write path counts from the copy just read what
  would be lost: the changed occurrences, and the deleted ones it cannot
  place. Without the user's consent (`Event::accepts_exception_loss`) it sends
  nothing and refuses with `exceptions-would-be-lost`, what it rewrites and
  how many changed and deleted occurrences it would lose as the refusal's
  `loss` (`cal_core::SeriesLoss`); both editors ask and send the same save
  again with the consent (`shared/exceptionsLoss.ts`) — only on the series'
  own save: a split's cut refused this way says the sentence, as a yes would
  write the new series twice. Afterwards it deletes each placeable deleted
  occurrence again: the index the new rule gives, that index and its
  neighbours read back, and only the one whose start is exactly where it
  should stand is deleted (its schedule moved on the clocks, pushed past a gap
  of the clock as Exchange pushes it) — with a cancellation where the update
  told the attendees, whose series has it again. Nothing came back where the
  series, read index by index, steps over the place — from an occurrence
  before it, or the series' start, to one after it, or its end: it now begins
  or ends beyond it, or a new pattern no longer has it — or where the index
  the rule gives is a deletion Exchange kept; an index the restore has just
  deleted again stands for the occurrence it held. An occurrence within half a
  day of the place that is not the one expected came back unconfirmed. One it
  cannot confirm, read or delete is named on the event that comes back
  (`Event::deletions_not_restored`), where it now stands — where the series
  cannot be read again, as the update moved it, a day if it left the series
  all-day —, and the editors, the drag and the carry dialogs say its day —
  also after the cut of a split or of a delete from one occurrence on.
  Where Exchange is busy or cannot be reached meanwhile, or the deletions take
  longer than 15 s (`cal_core::SERIES_WITH_DELETIONS`; no limit where the
  update told the attendees), nothing more is sent, and the rest is named in
  `Event::deletions_left` instead: the host keeps a deletion for each that the
  series still takes place at and sends it once Exchange answers.
  Dragging a series asks too, in a confirm dialog of its own after the scope
  choice, and on a yes moves it again with the consent on the series' write
  only; the carry dialogs write every other copy first, ask once about the
  refused ones by calendar, and send only those again with the consent. Paris for a Berlin series counts as another clock
  (another Windows id). No editor picks a series' zone yet, so today the zone
  rewrite meets only a rule change where Aperio itself would write another
  zone — the repeat edited, which asks, or the old rule cut when a series is
  changed or deleted from a later occurrence on, which is refused with the
  sentence; both only where something would be lost, otherwise the update goes
  out and the deleted ones are deleted again —: a copy whose zone is stale.
  A clock that moves at the end alone counts as a rewrite too, until it is
  measured (L6). A copy that differs
  from the server's only in its exceptions changes no rule: an update never
  writes them, so it opens neither the zone nor the slot.
- **A series is never written blind** (decision 248). Without its copy, what
  a series holds, and so what a rewrite would drop, is unknown: an update of
  a series head whose copy cannot be read sends nothing and is refused as
  `copy-unreadable`, as an all-day day is (below). A single is still written
  without a comparison: it writes its zones only where the host did not mark
  them left alone or where its slot moved (D3), and takes one away only on
  the host's proof.
- **A series starts on its first day** (PR 8a). `rrule_to_ews_recurrence`
  takes the day the series starts on, on the clock Exchange repeats it on
  (`rule_start`): the device's day for an all-day series, the written
  zone's day on a create; on an update the stored start zone's day where the
  clock stays (234, inferred from live round 1, where Exchange applied an
  update's fields in order) and the written zone's where it moves (241,
  including a missing copy or a stored zone Aperio cannot read), UTC where
  none is known. The rule is read from the slot the server keeps after the
  update. The range's StartDate and the weekday, day of the month and
  month of a rule without BYDAY, BYMONTHDAY or BYMONTH come from that day.
  Read off the UTC date, as before, they named the day before east of UTC: a
  daily all-day series created in Berlin for Monday 19 October started on
  Sunday 18 (R3-6). A series already stored that way stays so (231); moving
  it and choosing its weekday or day again in the repeat picker mends it.
- **A repeat rule is one of Exchange's patterns, or refused.** Which one an
  RRULE is says `microsoft_patterns::Pattern::read`
  (`crates/microsoft-patterns`, shared with Microsoft 365). A rule without a
  pattern is refused with `rule-not-storable` before anything is sent, the
  detail naming the part: the fifth Sunday, which went out as the last one;
  the 1st and the 15th, which went out as the day the series starts on. Two
  refusals are Exchange's own: a yearly rule with an interval, which its
  yearly patterns have no element for, and counted days that are neither one
  weekday nor all days, the workdays or the weekend. The manifest declares
  `recurrence.fifth_weekday: false` and no yearly interval, so the editors
  offer neither; an interval brought along from another calendar stays in the
  field, which then takes a 1. A rule that only names its start's own time
  again (`BYHOUR=9` at nine) is read without it. A day of the month from 29 to
  31 goes out as it is, though Exchange takes the last day of a shorter month
  where an RRULE leaves the month out (TODO.md).
- **An all-day day is written on the stored zone's midnights** (47a). An
  update writes an all-day boundary as midnight, in the zone Exchange stores
  that boundary in, of the day the device names (`all_day_boundary`; each
  boundary in its own zone, 233). Exchange rounds an item with one stored
  zone in that zone (R3-5b-u), so the UTC midnights Aperio wrote before
  stretched an Outlook item over two days; that it rounds each boundary in
  its own zone when the two differ is the decision (233), which R3-2
  suggests and nobody has measured. `read_before` returns the zones with the copy
  (`StoredZones`; an end with the start's id but no definition of its own is
  stored on the start's, D5, and so is a blank end id without one, as the
  reader reads it); an exception takes its series' ids and definitions. A
  create still writes UTC midnights: Aperio creates without a zone, so
  Exchange stores the item in UTC. Where a boundary's zone cannot be read,
  the day is not written: the update is refused as `day-zone-unreadable`
  (237). Where the copy could not be read at all, it is refused as
  `copy-unreadable`, with the read's error as its detail. Both are carried
  as `Forbidden`, so the phone keeps the sentence and a split knows nothing
  landed. A read that failed on the sign-in or found the item gone keeps its
  own error (`Authentication`, `NotFound`; `names_sign_in_or_gone`), as the
  same edit of a timed appointment reports it: a retry mends neither. An
  item whose start zone Exchange defines in full keeps its stored zones
  while each zone written would run the same clock as that edge's stored
  zone, defined or named; an end nobody can read counts as the same clock
  only while the update leaves it as the server's copy reads it
  (`keeps_its_definition`, decision 279, each edge on its own since 3d): no
  zone goes out, nothing moves,
  and Exchange is not asked to swap a definition for an id, which is
  unmeasured for its exceptions. A
  single's save that leaves the day alone still goes out; a series head
  whose copy cannot be read is refused whatever the save changes (248).
- **Zone definitions.** `StartTimeZone` and `EndTimeZone` carry the zone's
  full definition (periods with their bias, yearly changes, eras from
  absolute transitions). Both item parsers read it onto its own boundary
  (`ParsedItem::start_zone_definition`, `end_zone_definition`, ITEM_PARSER
  5), and `zone_definition::ZoneRules` turns it into a clock: the wall time
  at an instant, and a day's midnight (the first hour after it where a
  change skips it). A fifth weekday reads as the month's last (238).
  Exchange 2019 fills these elements in `SyncFolderItems` and `GetItem`, and
  a custom zone's day moved on its definition's midnight lands as one day
  (the 8a live test, on an item created through EWS with a definition). An
  item with a custom zone from an iPhone or an invitation is unmeasured.
- **Zones Exchange cannot store** refuse a series' write by name (decision
  98a, at its end too since 3d D4; until 98a they were written without a
  zone); a single drops them on create and keeps the server's zone on an
  update (F3). CLDR has no id
  for them (`Antarctica/Troll`, and the POSIX-style `EST5EDT`, `CST6CDT`,
  `MST7MDT` and `PST8PDT`, zones of their own since tzdata 2026d, which
  Aperio follows: DESIGN-series-time-zone.md, 32a), or the id runs another clock in the five
  years after the pinned release (`America/Scoresbysund`, `Antarctica/Casey`,
  `Antarctica/Vostok`). The generator's clock guard finds these; the table
  lists them.
- **Updating CLDR.** Take `windowsZones.xml` and `LICENSE` from one CLDR
  release tag, write that tag, its publication date, both URLs and the XML's
  sha256 into `SOURCE`, run `cargo xtask windows-zones`, commit.
- **Cached events follow the translation.** The events token the host keeps
  is `zt-{translation}:{cookie}`, where the translation is the generated
  `TABLE_ID` (hashed from the table's rows) plus `READ_RULE` in
  `windows_tz.rs`. Bump `READ_RULE` whenever an id becomes an event's zone
  (at either edge) differently without the table changing (also when the shared rule in
  `microsoft-zones` changes: its own `READ_RULE` is pinned by a test in
  `windows_tz.rs`, which fails until both move), or a cached item otherwise turns
  into a different event (3: the range's date; 5: a series' zone named by
  tzdata; 6: a series' zone defined in full; 9: every timed event's zones,
  each edge on its own; 10: a changed occurrence's series' zones). The token
  also names the
  device's zone, which a defined zone's reading depends on too. A delta whose
  token names another
  translation emits every cached item again, without re-reading Exchange, so
  no view keeps a zone the old translation read. Microsoft 365 reads its
  events' zones through the same table and the shared rule, and its events
  token names both beside its own reading
  (`zt-{TABLE_ID}.{READ_RULE}.{READING_RULE}:`, with `microsoft-zones`'
  `READ_RULE`), so a new CLDR table makes every Microsoft 365 calendar read
  again once too. A change in Graph's own `READING_RULE` does not read
  Exchange again (decision H4).
- **Cached items follow the parser.** A zone that needs a field older builds
  did not read (the end zone) cannot be re-read from the cache. The folder
  state records `ITEM_PARSER` (`api.rs`); a state from an older parser is
  dropped and the folder drained again from scratch, once. Bump it whenever
  the item parser starts reading a field the read rule uses, or a field the
  detail enrichment fills (6: the UID): an item already enriched is never
  asked again. 7: a zone with an empty `Id` is named by its `Name`. Raise
  `READ_RULE` with it, or the host's rows may never get the field:
  `ITEM_PARSER` is not in the events token, and the reminder scan's read
  (`get_events`) shares the folder state, so it can drain the folder first;
  the host's next delta then resumes from its cookie and emits only what
  changed. A new `READ_RULE` makes that delta emit every item again.

## Testing

`mockito` (or fixture XML) for the SOAP envelopes. `series_create` posts
through a `Mailbox`, and its tests post to a scripted one: a model of the
series that answers each request as Exchange would, with faults injected by
the kind of request and its turn (busy, a lost answer, a slow one, a delete
that did nothing or hit another date). Tests cover the
id-only folder-sync probe/drain, the count parsing, and the
folder-complete emit. The zone translation is pinned by
`crates/microsoft-zones/fixtures/windowsZones.json`, whose rows are named in
that crate's tests; the adapter
tests ask the mocked server for its zones once and drain an older parser's
state again. Live testing
needs an Exchange/365 mailbox that still exposes EWS. The live zone
measurements run with a separate program outside this repository, which
links this crate; their results are in the design notes.
