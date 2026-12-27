---
title: "CalDAV / iCloud"
---

**Crate:** `adapter-caldav` · **Capabilities:** calendars, tasks, contacts

CalDAV/CardDAV is the open standard behind Apple iCloud and many
self-hosted servers (Nextcloud, Radicale, …). One adapter serves them all;
iCloud is just CalDAV with Apple's endpoints.

## Protocol

- **Discovery + listing:** `PROPFIND` to enumerate collections (calendars,
  task lists via `VTODO`, address books) and their properties
  (`displayname`, `calendar-color`, `getctag`, `sync-token`).
- **Incremental sync:** `REPORT` with `sync-collection` returns the
  resources changed since a `sync-token`, plus per-resource deletions. An
  invalid token triggers a full re-bootstrap. The events token the host keeps
  is `zt-{reading}~{device zone}:sync:<token>` (or `…:ctag:<ctag>`): a zone
  only a body defines is named after the device's zone where it runs that
  clock (see below), so a device that moved, a new reading rule
  (`zone_definitions::zone_reading`) or a token from an older build reads the
  calendar again once. Tasks and contacts keep bare tokens.
- **Bootstrap / bulk read:** a depth-1 `PROPFIND` lists every resource href,
  then `calendar-multiget` / `addressbook-multiget` fetches their bodies in
  **chunks** (so a large iCloud calendar doesn't time out on one giant
  request).
- **Folder-complete caching:** because the bootstrap already enumerated the
  whole collection, the event sync multigets **all** dates (not just the
  view window) and marks the change set `complete`, so the host caches an
  unbounded window. Later views are served from cache and only a background
  `sync-collection` delta touches the network. Servers without
  `sync-collection` fall back to a windowed, range-scoped read.
- **Bodies** are iCalendar (`VEVENT`/`VTODO`) and vCard. Events are read
  and written by `ical-mapping` (`crates/ical-mapping`), the mapping the
  iCal feeds and file import, and Exchange's invitations share; it stays
  reachable here as `adapter_caldav::mapping`. `RRULE`/`EXDATE` are carried
  through; occurrences are expanded on the frontend.

## Authentication

HTTP Basic over TLS with a username + password (for iCloud, an
**app-specific password**, not the Apple ID password). There is no OAuth.
The server base URL is user-supplied for self-hosted servers; iCloud uses
Apple's well-known endpoints.

## Quirks

- **A busy server, and a write sent twice.** A request is sent again once
  when its connection broke (`http.rs`). Then the first attempt may have
  reached the server, and the replay's answer may be about it. Every write is
  sent through `send_write`, and a replay answered with any failure is unsure
  (`WriteAnswer::settled`, a network error that says it may have been saved),
  never a refusal or a busy server. A write no attempt of which found a
  connection was never sent, and says so (`CaldavError::Unreached`); once one
  went out, a replay without a connection stays unsure. A caller's own reading goes first: a
  replayed 404 on a delete is gone, a 405 on a MKCALENDAR is the collection
  the first attempt made, a 412 on a create guarded by `If-None-Match` is the
  first attempt's resource when Aperio named the resource (a minted UID, or
  the fresh `{uuid}.ics` of a kept UID that is no plain name); the 412 of a
  resource a kept UID names is `uid-taken`, replay or not (see below). A first attempt answered 429 did
  nothing: a busy
  provider (`http::busy_answer`, decision 270), and an update says so before
  any refusal. Its `Retry-After`, in seconds or as an HTTP date
  (`cal_core::retry_after`, against the device clock), travels with it as
  its wait (whole seconds, rounded up); a replay's answer and a write's 503
  carry none (`http::write_failure`). A busy answer reaches only the kind of
  data of the call that met it (`BusyReach::Family`): calendars and contacts
  may sit on servers of their own. Calendars and task lists share one, so a
  busy answer for one of them is met again by the other's first call. An event or
  contact is looked for in the calendar or address book the call names
  (`cal_core::ItemRef`) and nowhere else. A task's delete names no list and
  walks them all: it stops at the first busy answer and keeps its wait;
  one server answers them all, so no later answer is waited for. A delete
  walk that met a replayed 404 before it is
  unsure, never done, and so is one where another list refused the
  delete: the task may be gone already, and no wait goes with it. A failure on an earlier list that may have landed
  (a lost answer, a server error) stays what it was, whatever a later
  list answers (`WalkFailures`); a list that was never reached says
  more than another's refusal, as it is still to be asked. A contact's PUT replaces the whole vCard, so a read of
  its photo that fails for any reason sends nothing rather than wiping the
  avatar.
- **A busy server on a read.** A read answered 429, or 503 with
  `Retry-After` (`http::read_failure`; a write answered so may have been
  carried out, so writes never read it that way), is a busy provider with the
  wait its `Retry-After` names. A value of 0, a time already past or one
  nobody can read is still busy, with no wait. It
  starts no fallback: a delta does not fall back to a full bootstrap, the
  bootstrap's PROPFIND not to a windowed read, a multiget batch is not asked
  again one resource at a time, a busy sync-token read does not fall back to
  the CTag (the collection would stay on it), and a bootstrap that cannot
  read its token fails rather than storing a snapshot without one. The scheduling probe met
  by a busy server is asked again, never cached as "does not schedule", and a
  write that needs it while the server is still busy stops as busy, with the
  wait the second probe was given, rather than
  dropping a meeting's invitees. A free/busy query says busy instead of
  "availability unknown", which read as every attendee free. An answer to
  an invitation whose read is busy sent nothing and says busy. Well-known
  discovery reads a 429, or a 503 with `Retry-After`, as busy, not as a
  missing well-known, and a busy
  home-set probe fails discovery rather than caching the account without
  calendars or contacts. How iCloud throttles is not measured.
- **Both homes are best-effort.** Discovery probes `calendar-home-set`
  AND `addressbook-home-set` independently and fails only when **neither**
  is found. A CalDAV-only server (no address books) and a CardDAV-only
  server (e.g. Synology Contacts — advertises an `addressbook-home-set`
  but no `calendar-home-set`) both work; the missing side's listings just
  come back empty. Only an answer says that a side is missing: no such
  property, a 4xx or a 501. A probe that got none (no connection, a server
  error, a 401 or 403) is asked again when its side is needed, and its error
  is the answer while it keeps failing. Read as "no calendars", it had a
  delete say for certain that the event was gone. Well-known resolution tries `/.well-known/caldav` then
  `/.well-known/carddav`. (Before this, a contacts-only server failed
  account creation with a "not found" error because the calendar home was
  mandatory.)
- **Contacts read via multiget, never inline PROPFIND.** `get_contacts`
  does a Depth-1 PROPFIND for hrefs then an `addressbook-multiget` for the
  bodies — it does **not** ask for inline `<CR:address-data/>` in a plain
  PROPFIND. That shortcut is non-standard; iCloud and Synology Contacts
  silently return resources with no body, so the old inline read yielded
  zero contacts while persisting a sync token, leaving address books
  permanently empty.
- **Stable ids.** A resource is keyed by `{href}|{uid}` so renames/moves
  and per-resource deletions resolve correctly. The bare `UID` is also the
  event's `ical_uid`, the override's included, whatever the resource is
  called.
- **An invitation from a file is written as someone else's.** Calendars say
  `invitation_import: kept`. A create marked `keeps_invitation` writes the
  file's ORGANIZER with `SCHEDULE-AGENT=CLIENT` and the account's own ATTENDEE
  row with `SCHEDULE-AGENT=NONE` (RFC 6638 §7.1), adding that row where the
  file named the account under another address or not at all; the event
  reads back organized elsewhere and silenced. iCloud sent nothing for such a
  create, nor for Aperio's reply and delete on it, even without the markers
  (live run 100518). One whose organizer is the account itself is the
  account's own meeting.
- **A kept UID names the resource.** A create with `uid_to_keep` (an import)
  writes that UID and, as for a minted one, names the resource after it, so
  a 412 on `If-None-Match: *` means the calendar holds the appointment. A UID
  that is no plain name (anything but letters, digits, `-_.~@`, or longer
  than 200 bytes) goes into a fresh `{uuid}.ics` instead, and the id is the
  composite `{href}|{uid}`. The server's own `no-uid-conflict` (RFC 4791, 403
  or 409) says the same. Each is refused as `uid-taken`.
- **A new event's key is its UID.** `NewEvent::key` becomes the `UID` and the
  resource's name. A 412 on `If-None-Match: *` then says that the resource is
  there: made by an earlier try of the same creation, or by a copy of the
  request that something on the way sent twice. `created_event_id` asks for
  that resource by its name. A series goes up in one request, with its deleted
  occurrences, so there is never one to finish: a create that names an event of
  an earlier try (`NewEvent::resumes`) only reads that one. The key of a new task
  and of a new contact is their UID as well; `created_task_id` and
  `created_contact_id` ask for the resource it names (`created.rs`).
- **A create without a clear answer is looked for.** Where none came, the
  server failed (a 5xx) or a 412 says the resource is there, it is asked
  for once (`stands_after_all`): standing, the event was made. Not there, the
  create ends as what went wrong. Only for a resource Aperio named itself.
- **Subtasks ride `RELATED-TO`.** A VTODO's parameter-less `RELATED-TO`
  (RELTYPE defaults to PARENT; CHILD/SIBLING entries are ignored) carries
  the parent's **bare UID** on the wire; the read path resolves it to the
  composite `{href}|{uid}` task id against the fetched set. Because the
  `icalendar` crate keeps only one `RELATED-TO` per component when
  parsing, the link is scanned from the **raw iCal text** — several
  `RELATED-TO` lines (RFC-legal; e.g. jtx Board's reciprocal
  `RELTYPE=CHILD` entries) would otherwise drop the parent
  order-dependently. An incremental delta whose parent didn't itself
  change falls back to one tolerant `uid → id` listing; if that read
  fails the delta fails too (token not advanced) rather than caching a
  falsified flat parent. Writes strip the composite id back to the UID;
  removing the parent just regenerates the VTODO without the property.
- **A completed turn moves a repeating VTODO on.** The server only keeps the
  `RRULE`; whoever completes a turn has to move the task on, and other clients
  (Nextcloud Tasks among them) do. So `update_task` writes the check-off of a
  task that repeats natively as the task on its next turn
  (`cal_core::moved_on`): `NEEDS-ACTION`, `DTSTART` and `DUE` as far apart as
  before, `COUNT` lowered by the turns that are over. After the last turn it
  stays `COMPLETED`. Every save of such a task reads its resource first: an
  edit of a task that stands completed already must not open it again, and the
  rule has to be seen as it is written there.
- **A task's rule may say more than Aperio reads.** Another client can write
  "the second Monday" (`BYDAY=2MO`) or `BYSETPOS`; Aperio's own model has no
  place for them. The next turn is then taken from the text of the rule (the
  `rrule` crate), and the text goes back unchanged as long as nobody edits the
  repeat. Only an end that changed, such as a lowered `COUNT`, is replaced in it
  (`cal_core::rule_beyond`). The calendar's preview of later turns still shows
  the reduced rule.
- **A changed occurrence lives in its series' resource.** The server keeps it
  as a second VEVENT beside the master, with the same UID and a
  `RECURRENCE-ID` naming its slot. A PUT replaces the whole resource, so any
  write to one occurrence reads the resource first and puts the rest back:
  - Updating an override swaps its VEVENT for the rewritten one and puts
    everything else back byte for byte. The `RECURRENCE-ID` line is copied
    exactly as the server wrote it, because it has to match the master's
    `DTSTART` in kind and zone. If the resource cannot be read block by
    block, or the slot holds no override any more, nothing is written.
  - The rewritten block, and one minted for a first change, keeps the
    occurrence's own zones. Each zone the resource does not define yet gets
    its `VTIMEZONE` in front of the first VEVENT, built to serve the years of
    every block of the resource (`vtimezone_spanning`): each change from
    the year before the earliest block up to the year from which the zone's
    changes stay the same, however late, and that year's rules from there
    on (only the rules, or only the offset, where they already held then).
    Where they never settle, each change up to ten years after the latest
    block. A resource whose blocks all start in one year gets that year's
    definition. One the server defines keeps the server's definition when
    an occurrence is written; saving the series writes its zone's definition
    again, built the same way across the series' own years and those of
    every block (`series_years`, step L4): from its start year on, as far as
    its rule's `UNTIL` (no further than 2100: a zone whose changes never
    settle is listed change by change, and a far `UNTIL` would list
    thousands; such a zone's listing ends in 2110) and at least to the year
    after its start,
    so a zone whose changes later stop or move (Vancouver from the end of
    2026) reads right in the series' later years. Creating a series builds
    it across its own years.
  - Skipping an occurrence (`add_event_exdate`, and `delete_event` with an
    override id) adds the `EXDATE` to the master and drops the override in
    that slot. The master is rebuilt from core fields, as for any master
    write, so properties Aperio does not model are lost there. The other
    overrides go back byte for byte, and so does every `VTIMEZONE` they name.
    A resource that holds overrides without their master (an invitation to
    single occurrences) loses the one block, and the resource itself goes
    with its last block.
  - A series made single (`clear_recurrence`, decision 280) is written
    without any of its overrides; left, they would stand beside the single
    as ghosts. Only on that flag, which `guard_update` sets when the cached
    copy repeats, the edit does not, and both carry the same ETag: a missing
    rule alone keeps every override, as a rule Aperio cannot read is missing
    too.
- **Keep recurring masters.** The folder-complete sync keeps every event
  regardless of date; the legacy windowed fallback still keeps any event
  with a recurrence even when its first occurrence is outside the window
  (`event_in_window` returns true for `recurrence.is_some()`).
- **iCloud date sentinels / colours.** Colours arrive as `#RRGGBBAA`; the
  alpha is dropped to a plain hex.
- **Apple's silent alarm.** An iPhone adds the account's default alert to
  every appointment that lacks a VALARM with `ACTION:NONE` and
  `TRIGGER;VALUE=DATE-TIME:19760401T005545Z`, however many alarms it has; it
  writes that alarm into every appointment it makes itself (measured on iOS
  27.2, 2026-11-08). The read shows no reminder for it, nor for any alarm with
  an ACTION other than DISPLAY, AUDIO or EMAIL or at that trigger (RFC 5545
  §3.8.6.1, RFC 9074 §8), and a rebuilt VEVENT carries every alarm the read
  did not show back as the server's text (`mapping::PriorAlarms`), turning a
  DISPLAY alarm at that trigger without a location back into the silent alarm
  (Aperio's saves wrote it that way before). On iCloud every write that sends
  an appointment's content adds the silent alarm to each VEVENT that has
  neither it nor an alarm flagged `X-APPLE-DEFAULT-ALARM:TRUE`
  (`apple_alarm::with_silent_alarm`, `WriteCtx::apple_silent_alarm`), so the
  iPhone shows exactly the appointment's alerts — none for one without
  reminders. Other servers get none: Nextcloud's web client shows it as a
  reminder in 1976 and DAVx5 rewrites it.
- **A `TZID` resolves three ways.** A tzdata name as it is; a Windows id
  (`W. Europe Standard Time`, what Outlook, Teams and Exchange write) through
  the core's CLDR table (`cal_core::windows_zone`), and then the event's
  zone is the tzdata name; any other name by the body's own `VTIMEZONE`
  (`zone_definitions.rs`: observances with a yearly nth-weekday rule or
  `RDATE`s). It reads them as RFC 5545 has them: a rule's `UNTIL` is UTC
  (§3.6.5; one without `Z`, or a date, is still read as a wall time), a rule
  that ended years ago still gives its last change, and a wall time a change
  skips reads with the offset before it (§3.3.5, as the core's
  `WallPolicy::Rfc5545`). The reading rule in the events token rose to 4 with
  that (step L2). Such a zone is named by the tzdata zone that runs its
  clock, the device's zone first, then the core's order
  (`cal_core::zone_with_clock`, decision F5 of `DESIGN-event-time-zone.md`),
  both edges from the event's start; a clock that reads +00:00 throughout is
  no zone. A clock no zone runs, and a definition with a part the reader
  could not read, keep their own name, which no expansion knows. A time none
  of the three resolves still reads as UTC. The same reader serves the iCal
  feeds and the `.ics` import.
- **Every event with times keeps the zones of its start and end**
  (`DESIGN-event-time-zone.md`, T3 and T4). The reader gives `Event::tzid`
  the zone of `DTSTART` and `Event::end_tzid` that of `DTEND`, through the
  core's `read_zone`: a `Z` value and a UTC name (a literal `TZID=UTC`) are no
  zone, a missing `DTEND` has the start's, an all-day event has none. An
  event that gives its length as `DURATION` instead of `DTEND` (RFC 5545
  §3.6.1) ends at its start plus that, days on the start's own clock and
  hours as fixed time (§3.3.6); an all-day one lasts whole days. It goes
  back with a `DTEND` for the same span. The reading rule in the events token
  rose to 3 with that (step L1). An all-day edge is the device's midnight of
  its day, or the first time of a day whose midnight the clock skips, and a
  date without an end lasts to the next one; the reading rule rose to 5 with
  that. The writer puts each edge on its
  own zone, with one `VTIMEZONE` for each zone
  it writes; an edge whose zone it cannot write (a name tzdata does not know,
  a year beyond the bundled data) goes out as a UTC value on its own, and so
  does an edge in the second pass of an hour the clock shows twice, which
  every reader takes as the first pass (RFC 5545 §3.3.5). A series' start
  keeps its zone there, because its rule repeats on it, and its end moves
  with it, so every occurrence keeps its length. A changed occurrence (a
  `RECURRENCE-ID` block) reads and writes its own zones the same way
  (decision T9, step 4c). The reading rule in the events token (`zt-…`)
  rose to 2 with it, so every calendar is read once more after the update.
- **`getctag` fast-path.** When the collection's ctag is unchanged, the
  adapter can skip a full enumeration.
- **The account is every href of its `calendar-user-address-set`.** A server
  names a calendar user by whichever href it likes. iCloud writes a principal
  path with the address in an `EMAIL` parameter, for ORGANIZER and for the
  account's own `ROLE=CHAIR` row (live measurement M1):
  `ORGANIZER;CN=…;EMAIL=toni@example.org:/aB1/principal/`. Discovery keeps
  every href (`identity::OwnIdentity`), and the account organizes an event
  whose ORGANIZER any of them names, each compared by its own rules (a
  `mailto:` by address in any case, a path resolved against the principal
  apart from one trailing slash, a `urn:` case-insensitively), or whose
  `EMAIL` equals one of its addresses. Any other ORGANIZER, or any ORGANIZER
  on a server that reports no address, makes the event `organized_elsewhere`;
  an event without ORGANIZER is the account's own. The read shows a
  non-mail calendar user by its `EMAIL`, and drops the row that names the
  same user as ORGANIZER from the invitees. When the probe for the addresses
  fails on a network or server error, it is repeated before the next read
  that needs it, and while it keeps failing that read fails: the host keeps
  its cache instead of storing a guess that a delta would never revisit. A
  write that needs the addresses is refused then, with nothing sent
  (`identity-unknown`, as a request that was never reached): one that names
  guests for the server to invite, as the meeting would lose them without a
  word, any change to a meeting that has an ORGANIZER, and an answer to an
  invitation. While the server is busy every write says so. Everything else
  goes ahead, guests invited by file included.
- **A write carries a meeting's lines; it never rebuilds them.** On an RFC
  6638 server the organizer's copy is the invitation: the server mails the
  attendees whenever it changes, and a PUT without ORGANIZER is a "remove"
  that cancels the meeting for everyone (§3.2.3.1). Every update therefore
  reads the resource first and fails if it cannot (`scheduling::plan_block`):
  ORGANIZER, ATTENDEE, SEQUENCE and STATUS go back as the server wrote them,
  folding and parameter order included. Only a change to the invitees
  changes rows: the ones that stay verbatim, the removed ones dropped (the
  server cancels for them), new ones generated
  (`ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE`), and all of them
  gone when the host confirmed every invitee removed (`clear_attendees`,
  decision 74a). A guest change reaches the series' overrides too. On
  someone else's meeting a change to the invitees is refused. A master
  update puts every override of the resource back byte for byte; skipping
  an occurrence inserts one raw `EXDATE` line and leaves the rest of the
  resource untouched. A save that changes nothing the server stores (only a
  colour kept on this device or a reminder's sound, say) is not sent, nor is
  skipping an occurrence the series skips already, because every PUT of a
  meeting mails its guests. A 403 on a write is reported as the server's
  refusal (`Forbidden`, with the `DAV:error` precondition where it names one),
  not as a login problem: an event's, a task's and a contact's alike, and a
  renamed collection's (`to_write_error`). In what a write reads first —
  discovery, the listings, the resource itself — a 403 means the credentials
  and no status is a refusal (`CaldavError::of_a_read`), and a "not found" of
  discovery or a listing is not the event's (`account_read`), which a delete
  takes for done.
- **And it takes only the attendee's own changes.** Those calendars also
  carry `invitations_reply_only`, so the editors show a meeting somebody else
  organizes read-only apart from the reply and the account's own reminders
  (decision 77a). The adapter writes such a copy by splicing: the server's own
  VEVENT goes back byte for byte with its VALARMs replaced
  (`write_attendee_copy`), so the zone, `SEQUENCE`, `STATUS`, the people,
  Apple's own properties and every line the adapter does not model survive. An
  alarm the read shows as a reminder is claimed by that reminder whatever its
  ACTION or `RELATED` (`mapping::raw_alarm_reminder` — classifying it more
  strictly would keep it *and* render a second one beside it); one Aperio
  never showed is kept untouched; adding or removing alarms drops the
  event-level `X-APPLE-DEFAULT-ALARM`. Any other changed field is refused
  before the PUT (`cal_core::invitation::reply_only_change`), and a protected
  difference against a copy the caller never saw is a **conflict**, not a
  refusal: that is the organizer's change, not the user's. The PUT uses
  If-Match against the CALLER's ETag, as every other write here does: the
  alarms are spliced into the copy just read, but the reminders written are
  the ones the caller saw, and a reminders-only edit passes the verdict
  whatever the version — so the ETag is what keeps it from overwriting an
  alarm another device set in the meantime. A 412 is `Conflict`: Aperio reads
  the resource again and lays the change over it where nobody changed the same
  thing. A deletion names the ETag the user saw as well, and a contact's change
  and deletion do the same.
- **Such a server always notifies.** Calendars on a scheduling server carry
  `always_notifies_attendees` (and `notifier_name` "iCloud" on iCloud): the
  editors show "iCloud informs the attendees of every change" instead of the
  checkbox, and the delete dialogs say who informs them instead of offering
  to remove silently (decisions 76a, 80a). A new event names its invitees,
  with the account as ORGANIZER, only when the user notifies; otherwise it is
  a plain appointment and the event returned names nobody.
- **Unless the event says otherwise.** `SCHEDULE-AGENT` (RFC 6638 §7.1) on the
  `ORGANIZER` line, or on the account's own `ATTENDEE` row, can tell the
  server to stay out of this event's scheduling: `CLIENT` means some client
  sends the messages, `NONE` that nobody does. The read carries that as
  `Event.scheduling_silenced`, and the surfaces then say nobody is told
  instead of naming a sender (decision 98). It is not a guess: an invitation
  imported from a `.ics` file carries both markers, and iCloud sent neither
  the reply to an answer nor the cancellation on a delete (live round 6).
  `SCHEDULE-AGENT` on ANOTHER attendee's row is not read — the server still
  mails the rest.

- **A new series brings its changed occurrences in its one PUT.** Moved,
  copied or duplicated, a series is created with one `RECURRENCE-ID` block for
  each (`with_changed_occurrences`), named in the form of the new `DTSTART` as
  for a first change (below). Each keeps its own zones, defined once for the
  years of every block; the people of every block stand under the same
  `ORGANIZER`, or none (`People`), and on iCloud every block has the silent
  alarm and no `COLOR`. One in the hour the clocks repeat is named in UTC
  (`recurrence_id_at`), and one that cannot be named at all refuses the
  create before anything is sent.

- **One occurrence can be kept inside its series.** A save or a drag of a
  single occurrence writes a `RECURRENCE-ID` exception into the series' own
  resource (decision 79b) instead of skipping the slot and creating a
  standalone event beside it. The calendar declares that it can hold one
  (`Calendar::stores_occurrence_exceptions`), and `update_event` mints the
  block when nothing stands in the slot yet (`mint_override`). The
  `RECURRENCE-ID` takes the form of the MASTER's own `DTSTART` — `VALUE=DATE`,
  `TZID=<its own spelling>`, a UTC value or a floating one (RFC 5545 §3.8.4.4)
  — because that is the form a client matches against its expansion, and the
  zone name must resolve against a `VTIMEZONE` already in this resource. A
  name neither tzdata nor the Windows table knows (Outlook's
  `Customized Time Zone`) is read through that `VTIMEZONE`
  (`ZoneDefinitions::wall_alone`, step L3), and quoted where it holds a
  colon, a semicolon or a comma (`(UTC+01:00) Amsterdam, Berlin`). Aperio
  expands such a series on the tzdata zone that runs the definition's clock
  (the device's zone first), or in UTC where none does; a slot is minted
  only where that expansion starts from the `DTSTART`'s own wall time and
  shows the slot the wall time the definition shows it
  (`ZoneDefinitions::expands_alike`). So a series on a definition no zone
  runs is minted only on UTC, where UTC's days are its days. In the day
  after that expansion's clock moved forward, a slot may be a skipped wall
  time read on by as much as the clock moved, so the definition must also
  show the instant that much earlier alike. The minted
  value is read back the way the reader reads it and must answer the same
  slot. Where it cannot (a local time that happens twice, a zone neither the
  build nor the resource defines in full, a slot the definition places
  elsewhere), and where the master is not recurring, has no `DTSTART`,
  already skips the slot, or is somebody else's invitation, the write is
  REFUSED rather than turned into something else.

## Testing

`mockito` serves canned `PROPFIND`/`REPORT`/multiget XML. Tests assert the
sync-collection token round-trip, per-resource deletions, the
`{href}|{uid}` id scheme, and the iCalendar → `cal-core` mapping (whose own
tests live in `ical-mapping`, with the provider samples both crates read under
its `test-fixtures` feature). For a
live smoke test, an iCloud account with an app-specific password works.
