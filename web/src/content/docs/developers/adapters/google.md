---
title: "Google"
---

**Crate:** `adapter-google` · **Capabilities:** calendars, tasks, contacts

Talks to the Google Calendar, Tasks, and People (Contacts) REST APIs.

## Authentication

OAuth2. The host runs the OAuth flow and threads the resulting access/
refresh token to the adapter; token refresh is handled host-side. The
adapter just sends a `Bearer` token.

The consent asks for four narrow Calendar scopes instead of the full
`calendar` scope (`auth::scopes`):

- `calendar.events`: read and write events on every calendar the user can
  reach, which covers sync, `events.get`, `instances`, `insert`, `import`,
  `patch` and `delete`.
- `calendar.calendarlist.readonly`: the calendar list. Aperio never changes
  a list entry.
- `calendar.calendars`: `calendars.get` on `primary`, which gives the
  account's address for RSVPs and invitation imports, and `calendars.patch`
  to rename a calendar.
- `calendar.events.freebusy`: `freebusy.query` for attendee availability.
  `calendar.events` does not cover it.

After those come `tasks`, `contacts`, `contacts.other.readonly` and
`drive.file`. `directory.readonly` (the Workspace directory) is asked for
only when the user signs in with their own Google Cloud client. With the
app's built-in registration it is left out, and the directory list reads as
empty, as it does for a personal account. Google's 403 for that missing scope
on the two directory methods is logged at debug, not as a warning. The host
only says which
registration a sign-in uses (`client_source: "builtin"` in the auth
arguments, nothing for the user's own client). Which scopes follow is the
adapter's decision. Tokens granted the full `calendar` scope earlier keep
working, because it covers every call the narrow set makes. Only a reconnect
switches an account to the narrow set.

## Reading data

- **Events:** `events.list` with `singleEvents=false`, so recurring
  **masters** come through with their `recurrence` (RRULE/EXDATE) intact —
  the frontend expands occurrences. Incremental updates use a `syncToken`
  (no time bound); a `410 Gone` means the token expired → full resync. An
  events token is `zt-{READING_RULE}:{syncToken}`, naming the rule its
  events' zones were read by (DESIGN-event-time-zone.md, decision P4); a
  token with another front, or a bare sync token from an older build, reads
  the calendar again. Contacts keep bare sync tokens.
  `iCalUID`, which a series' instances share, is the event's `ical_uid`.
- **Tasks:** the Tasks API per task list.
- **Contacts:** the People API, including *Other Contacts* via its own
  `syncToken`.

Colours: Google calendars expose a `backgroundColor` hex, taken directly.

## Quirks

- **`singleEvents=false` + `timeMin`/`timeMax`.** The full read is range
  bounded. Whether Google returns a recurring master whose `DTSTART`
  predates `timeMin` (but which recurs into the window) is Google-specific
  behaviour worth verifying against a real account; if a long-running
  series ever fails to show, this is the first suspect (drop/relax
  `timeMin` on the full read).
- **410 → resync.** Treat an invalid `syncToken` as "start over with a full
  list", then resume delta from the new token.
- **One occurrence is found by its slot.** Google keeps a changed or
  cancelled occurrence as an instance with an id of its own, and it rejects
  an instance id a client builds itself (HTTP 400). Updating an override,
  deleting one, and skipping an occurrence all look the instance up with
  `events/{master}/instances?originalStart=…&showDeleted=true`, which
  returns the instance in that slot however far it was moved. The adapter
  then writes to the id Google returned. The slot is an RFC 3339 instant,
  or a date for an all-day series, and the answer is compared as a parsed
  instant, because Google replies in the event's own zone. An empty slot is
  an error: nothing is cancelled or written, and a neighbouring occurrence
  is never touched. A new series' deletions are matched otherwise, by a
  listing of its occurrences (see below).
- **The organizer is flagged among the attendees.** Google marks the
  organizer's row with `organizer: true`; the adapter drops it by that flag,
  which also holds when the address is spelled otherwise (gmail.com and
  googlemail.com). `organizer.self` says whether the calendar's own account
  organizes the event, and that answer counts even without an organizer
  address; when it says no, the event is `organized_elsewhere` and only the
  organizer notifies. An event without an organizer is the account's own. A PATCH replaces the whole `attendees` array, so an update whose
  invitees did not change (`keep_attendees`) leaves the array out, and
  Google's list, the organizer's row included, stays as it is. One that
  removed every invitee (`clear_attendees`) sends an empty array; an empty
  list alone leaves the array out.
- **An invitation from a file goes in through `events.import`.** Built from
  Google's documentation, not measured (no Google account to test with).
  `events.import` adds "a private copy of an existing event": it is the one
  call that takes an `organizer`, it requires the `iCalUID`, and it has no
  `sendUpdates`, so nobody is told. Google takes it only where the
  calendar's owner is the organizer or an attendee, so only the primary
  calendar (`primary: true` in the calendar list, whose id is the account's
  address) says `invitation_import: kept`; any other calendar says
  `not-kept`, and the import becomes the account's own appointment there.
  A create marked `keeps_invitation` whose organizer is not the account
  (`cal_core::attendee::invitation_organizer`, the account from
  `GET /calendars/primary`) is imported with the file's invitees without the
  organizer, the account added where the file did not name it
  (`invitation_attendees`). Google does not say what an import does with a
  UID the calendar already holds, so `events.list?iCalUID=` asks first, and
  a held one is refused as `uid-taken`. A copy imported without the file's
  UID gets `{uuid}@aperio`. Should Google answer with the account as the
  organizer after all (one report says it may), the appointment stays as
  Google made it, logged: nothing was sent, and it reads as the account's own
  meeting. An unmarked create never asks who the account is. An import is
  one call: a series' deleted occurrences go with it as deletion lines,
  which Google was never measured to heed there, as for a create (see the
  next point; a follow-up in TODO B14).
- **Deletions come in several spellings.** Google itself deletes an
  occurrence as a cancelled instance, never as an `EXDATE` line, but other
  apps write `EXDATE` lines into the master's `recurrence`, and Google
  returns them as written. The adapter reads every spelling seen:
  - a wall clock in a zone, `EXDATE;TZID=Europe/Berlin:20260601T090000`
    (Google's own export form), and without `TZID`, a wall clock in the
    series' `start.timeZone`;
  - a UTC instant, `EXDATE:…Z` or `EXDATE;VALUE=DATE-TIME:…Z`. On a series
    of days, UTC midnight is its date: the form Aperio wrote a date in
    before, and no local midnight of another date falls on it;
  - a date, `EXDATE;VALUE=DATE:20260601`, which on a series of days names
    that day (its local midnight). Google ignores a date on a timed series,
    and so does the adapter.

  Several values on one line, any line order, names in any case and a rule
  with parameters (`RRULE;X-…:FREQ=…`) are read too. A wall clock a clock
  change repeats is its first reading; one it skips takes the offset from
  before the change, where the views place the occurrence. A zone tzdata
  does not know, named by `TZID` or by the series' `start.timeZone`, costs
  only a wall clock on a timed series. A line the
  adapter does not keep (`RDATE`, `EXRULE`, an earlier of two rules, an
  unknown zone's wall clock) is logged as a warning once per run.
- **Deletions are written as Google spells them, on an update.** The wall
  clock in the series' zone with `TZID`, a date (`VALUE=DATE`) on a series
  of days (the only form Google's documentation allows there), and the UTC
  instant on a series without a zone or for the second pass of an hour the
  clock shows twice. One value per line. A create writes none: a new
  series' deletions are cancelled once it stands (see below).
- **A kept start, end and repeat stay out of the PATCH, together.** A PATCH
  replaces the whole `recurrence` array, so an update that kept the start,
  the end, the all-day flag, the repeat and both zones (`keep_fields`) leaves
  start, end and repeat out, and lines the adapter does not read stay on
  Google. They go
  together: Google expands the lines from the start, and a kept field may
  be another device's newer change, which this device's start must not be
  paired with. Before, every save, a rename included, wrote the array anew
  and erased deletions other apps had written.
- **No repeat is a `null`, and only on the host's word** (decision 280). A
  missing rule leaves `recurrence` out of the PATCH, since a series whose
  lines the adapter cannot read has no rule either. Only `clear_recurrence`,
  which `guard_update` sets when the cached copy repeats, the edit does not,
  and the edit was made from that very version (same ETag), sends
  `"recurrence": null`, Google's documented way to delete a field. Never on
  an occurrence. Google keeps changed occurrences as events of their own;
  whether it drops them with the repeat is unmeasured, so afterwards the
  adapter lists the series' stored events by its `iCalUID`
  (`singleEvents=false`) and deletes each changed occurrence with
  `sendUpdates=none`, best-effort, as after a cut. Only when the PATCH
  answer carries no `recurrence` lines any more: deleting an instance of a
  series Google kept would cancel that occurrence.
- **Every event's zones** (DESIGN-event-time-zone.md, step 3c-2). An event
  with times reads `start.timeZone` and `end.timeZone` as the zones of its
  two edges, through `cal_core::read_edge_zones` (the device calendars read
  with it too, 3e): a UTC name is none, any other
  name stays as Google wrote it, and a missing or blank end has the start's.
  An all-day event has none. A changed occurrence (an instance with
  `recurringEventId` and `originalStartTime`) reads its own like any event
  (step 4d, T9); a cancelled one Google sends without a `start` has none.
  Each edge is written as its exact instant with its own zone's name,
  `Etc/UTC` where it has none; the repeat lines are written on the start's
  zone. An override id is written in its row's zones too: one changed for
  the first time carries its series' zones, which the views hand an
  expanded occurrence (T9's default). A create sends the
  names as tzdata spells them, and a zone tzdata does not know falls away
  from a single, logged, where Google would refuse the whole create (F3); a
  series keeps it at its start, and its end goes out on the start's zone,
  as before each edge had its own. An update writes the names as read.
- **Zone data.** Wall clocks are read and written with the tzdata Aperio
  bundles (jiff-tzdb, tzdata 2026f, `cal_core::Zone`). For a zone whose
  rules Google's data reads differently (a release newer or older than
  2026f), a wall clock can sit an hour from Google's occurrence. That holds for a timed deletion
  written there that was not read as a wall clock in the series' own zone
  — a UTC one another app wrote, say, or a wall clock in another zone: both
  are written as a wall clock in the series' zone. A wall clock read in the
  series' own zone and written again keeps its digits, since both
  directions use the same data — except one that data skips: it goes back
  as the reading after the change (02:30 as 03:30), the same instant in
  Aperio's data. Where Google's data has no gap there, or another one,
  Google reads it an hour later, and the deletion meets no occurrence.

## A new event goes out under an id Aperio knows

Google lets the client choose an event's id. Every create names one, the
event's key (`NewEvent::key`) as 32 lowercase hex digits, within Google's
base32hex. Where the answer was lost — none came, a 5xx, one no reader takes —
or Google answers 409, the event is read back by that id and never sent again;
not found, the create ends as what went wrong. `created_event_id` reads the
event by the id; one deleted since still answers as cancelled and counts as
made, and so does a series Aperio took back itself. An event keeps its id for
good, so a creation that was taken back needs a new key.

## A new series keeps its deleted and changed occurrences

Google takes `EXDATE` lines with a new series, but whether it heeds them was
never measured (decision 137), and Google itself deletes an occurrence as a
cancelled instance. A changed occurrence it takes only once the series stands.
So a series created with either — a split's new part, a move, a copy, a
duplicate, the editor's calendar change — goes through `series_create`
(decisions 202-213, 263-269). It makes the create, spells Google's requests
and reads its answers; the order of the steps, the waits, the proof and the
take-back are `series_steps::Run` (`crates/series-steps`), which an adapter
reaches through `series_steps::Provider`:

- Deletions before the device's day are not written again
  (`cal_core::deletions_from_today`); with none left and no changed
  occurrence it is one create of the series, without a deletion line.
- The series is created without a deletion line, under an id Aperio gives
  it (32 lowercase hex digits, within Google's base32hex), and the create
  follows the notify switch (`sendUpdates`): the invitees get their
  invitation with the series (204, 267). A create Google turns down whole
  is that error. One asked to slow down (429, or 403 `rateLimitExceeded` or
  `userRateLimitExceeded`) made nothing and is sent again, a few times, and
  then says the provider is busy; asked to wait longer than 4 s, it says so
  at once. A create whose
  answer was lost — none came, a 5xx, one no reader takes — is read back by
  its id and never sent again, as Google does not promise to catch the
  duplicate; not found, it may stand (`created-may-stand:
  create-answer-lost`).
- The series Google stored must carry its one rule and no deletion line of
  its own.
- From the confirmed create there are 15 s
  (`cal_core::SERIES_WITH_DELETIONS`), however long the create took, and one
  more for each changed occurrence, at most 30 (`NewEvent::settle_budget`).
  The occurrences in the window of these slots are listed
  (`events/{id}/instances?showDeleted=true`, every page), and each deletion is
  matched to the occurrence starting there, else to one at most an hour off
  and never past half the way to its neighbours — the hour an outdated zone
  table can put between Aperio's slot and Google's (see Zone data). An all-day
  deletion is matched by the day it names on the device. A deletion without a
  match is listed for once more; still without one, Google's rule makes no
  occurrence there, and it is skipped and logged (207, 266, 269). A changed
  occurrence without a match is never skipped: the series is deleted again
  before anything else is written.
- Each match is cancelled with `PATCH {"status":"cancelled"}` on the id
  Google listed, `sendUpdates` as the switch says (204). Its answer is the
  proof (208): this occurrence, cancelled, of this series, at this slot,
  where the answer names them. A lost answer is decided by reading the
  occurrence, and one not cancelled is cancelled once more.
- Each changed occurrence is a PATCH on the id Google listed with everything
  its row says (`mapping::changed_occurrence_body`), its zones named as a
  create names them. What the series has and the row lacks goes out as JSON
  `null` (an empty list for the invitees), as the occurrence would keep the
  series' own; so does the unused `date` or `dateTime` where one is all-day
  and the other timed. The answer is the proof, as for a cancel, and one that
  was lost is sent once more: it says the same each time. Not measured live
  yet (TODO).
- The occurrences are listed again: each one that stood before and was not
  cancelled here still stands — one changed here may have left the window, and
  only must not be cancelled —, and each one cancelled here is cancelled or
  gone. Someone else's cancel takes everything back.
- A read changes nothing, so it goes out while any time is left, and is sent
  again after a 5xx, a lost answer or one that is no JSON; one that hangs is
  cut off at half the time left (not before 5 s), so that another one fits. A
  sign-in that was refused is not asked for again. The listing that checks the
  result may borrow a few seconds past the steps' time.
- A rate limit is waited out by `Retry-After`, or 1 s, 2 s, 4 s, while it
  fits: for a write the slowest request so far has to fit after it, too
  (`cal_core::may_send`), for a read only the wait. A quota used up for the
  day is not waited out. A write is cut at the deadline. A step
  that no longer fits right after Google asked to wait, or once the waits
  took half the time to settle or more, fails as `busy`, not `time`
  (`cal_core::out_of_time_reason`, 276), and a series taken back for it
  says the provider was busy. Of the waits Google named, the one ending
  last is kept (`cal_core::NamedWait`; a shorter one never shortens it):
  the read after a lost answer waits out a short one and does not read
  through a longer one, and what is left of it travels with the outcome as
  its wait, the take-back's and the lost create's alike, with the busy
  answer that named it (`wait_busy`: the calendars, or the whole account
  where the token endpoint answered): until it has passed, Aperio asks
  nothing of what that answer reached of its own accord (the account's
  gate, stage 1b-1b of the pending-changes arc; the reminders ring from what
  it read last). The take-back sits out what is left of it before its first
  delete where that, and the time the delete takes (the slowest request so
  far, at least the 5 s floor it is always given), fit what is left of the time kept for it
  (`cal_core::take_back_wait`); a longer one is not waited, and the first
  delete goes out at once (226).
- Where the invitees heard of the series with the create and the listing that
  checks the result brings no answer, the series is kept: each cancel is
  proven by its own answer (`Provider::PROVES_EACH_DELETION`), and taking it
  back would mail everyone a cancellation for a look that was missed. The
  event says why (`last_look_error`), and the surfaces ask the user to check
  it. Without invitees it is taken back.
- Any other failure deletes the series again inside the 15 s kept for that,
  telling the invitees exactly when the create told them (212, 264):
  `deletions-not-kept` when it is gone, `created-may-stand` when it may
  stand, saying where the invitees may have heard of it (`invited` in its
  text). With notify on they may also have got a cancellation for
  each occurrence cancelled before.
- A series whose creation has a key (`NewEvent::key`) and invited nobody is
  not deleted again for something that may pass: Google busy, no time left, a
  5xx, a lost answer. It stays as far as it got, as `created-may-stand` with
  the wait Google named. The next try names it (`NewEvent::resumes`): the
  series is read instead of created, its deleted occurrences count as done, a
  changed occurrence is written once more, and the check at the end is the
  same. It is never deleted, and a step Google turns down for good is told as
  partly saved (`occurrences`). Google leaves out the deleted occurrences of
  some listings, so where the rule makes several occurrences a day, only the
  one starting exactly at the slot counts on a resume: the one an hour off
  could be the neighbour of an occurrence already deleted. Where the create
  mailed the invitees, the series is taken back, as they would see the deleted
  occurrences until the next try. Not where the create brought no clear answer:
  the series found then may be an earlier try's, and stays.
- On `series_steps::write`, with `provider="google"` and never with an id:
  one INFO line per skipped slot; on success one INFO line with the counts,
  the time and every slot; on failure one WARN with the counts, the time,
  the step that failed and why (`http-<status>`, `google-<reason>`,
  `network`, `unreadable`, `control`, `after-control`, `foreign-deletion`,
  `busy`, `time`). A lost create answer has that WARN too. What only
  Google's create does is on `adapter_google::write`: a refused id of
  Aperio's, a series made under an id of Google's own, and one whose
  deletions all lie in the past.
- The manifest declares it (`recurrence.deletions_in_steps`), and the
  surfaces show a "please wait" dialog while such a series is created.
- Aperio reads Google's cancelled occurrences only as far as its cache
  window reaches, about a year ahead (150): a deletion further ahead is
  cancelled at Google too, but once Aperio reads the calendar afresh it no
  longer sees it, and splitting the series later ("this and all following")
  shows that occurrence again in the new part. A move, a copy and a duplicate
  read the whole series from Google first and keep it deleted.

## A busy Google, and saves of several requests

- **A throttle says the provider is busy.** Google turns a request away for
  throttling with 429, or with 403 and the reason `rateLimitExceeded` or
  `userRateLimitExceeded`. The adapter reads that from the status and the
  whole answer — the error it keeps is cut at 300 characters — wherever an
  answer is read, the token endpoint included, and says the provider is busy
  (`cal_core::Error::provider_busy_waiting`, decision 270): a write was
  turned away and nothing changed, a read failed. Where Google named a wait
  (`Retry-After`, in seconds or as an HTTP date, `cal_core::retry_after`),
  it travels with the refusal as its wait, and until it has passed Aperio
  asks nothing of that kind of data of its own accord (the account's gate,
  stage 1b-1b of the pending-changes arc; the reminders ring from what it
  read last); no sentence says it (278). A busy API answer reaches only its kind of data
  (`BusyReach::Family`: Calendar, Tasks and People are limited apart); a busy
  token endpoint reaches the whole account. The contact typeahead says so only when none of
  its three sources answered and one was busy; any answer gives what it
  found. A group's member lookup fails where a source gave no answer, a busy
  one first. Both name the longest wait any source named.
- **A refused write says why.** A 403 on a write is Google's refusal, with
  its reason (`to_write_error`): signing in again gives no rights. Only a 403
  for a scope the sign-in was not granted stays a sign-in failure
  (`api::lacks_scope`), because there it does help. A task's delete asks every
  list; a list's refusal is what it says when no other list holds the task,
  never "not found".
- **An event is looked for in its calendar only.** A delete, a cancelled
  occurrence and an answer to an invitation ask the calendar the call names
  (`cal_core::ItemRef`). A guest's copy of a meeting has the same id, so a
  search over all calendars could delete or answer somebody else's.
- **A change and a deletion name the version the user saw** (`If-Match` with
  the event's `etag`): a PATCH carries title, notes, place and reminders whether
  the user changed them or not. Google answers 412 where the event has another
  version by now, which is `Conflict`, and Aperio reads it again and lays the
  change over it. Answering an invitation and skipping an occurrence name none:
  they write only what they are for.
- **What a write reads first turned no write down.** Its 403 is a sign-in
  failure, as for every read, and any other status a write would read as a
  refusal is a protocol error (`api::read_before_write`). Where its answer was
  lost, the write is unreached: it was never sent. "Not found" for the
  calendars, the task lists or the account's own address is not the event's,
  which a delete takes for done (`api::account_read`). A token endpoint that
  refuses the renewal (400, 401, 403) is a sign-in failure too, a throttled one
  a busy Google with the wait it named, and one that fails in any other way
  leaves the request unreached: Google had answered it 401, so it was not
  carried out (`not_renewed`).
- **A used-up limit is no sign-in failure.** A 403 naming `quotaExceeded`,
  `dailyLimitExceeded` or `calendarUsageLimitsExceeded` means a limit is used
  up for a while (275): a write says the server refused it, with that
  reason, and a read is an ordinary failure. Neither asks to sign in again.
  If the answer names a wait (`Retry-After`), it is a busy answer with the
  word `quota-used-up`, and the account waits until then, for hours if need
  be (E5).
- **A walk stops for the whole account.** A task's delete walks the task
  lists, as the trait gives it none. A busy answer or a used-up
  limit holds for the whole account, so the walk stops there instead of
  asking the others, whose "not found" would hide why. Where an earlier
  list's delete lost its answer, the task may be gone: the outcome
  stays that unsure one, never "nothing changed".
- **A save of several requests reads before it writes.**
  - A task edit sends a PATCH for its fields, and a `/move` only when the
    PATCH answer shows the task under another parent than the one asked
    for: an edit that keeps the parent is one request. The task returned is
    the move's answer.
  - A contact group is created and then given its members
    (`members:modify`). A group edit reads the group first, and renames it
    only when the name changed, so a members-only edit is one request. Both
    find every member by address before anything is written, with the three
    searches of the typeahead: a source that answered it has nothing for
    this account (an HTTP 4xx other than a refused sign-in; an account
    without a directory) gives no hits, but one that gave no such answer —
    busy, a used-up limit, never sent, a server error — fails the save with
    nothing written. Before, such a member was left out of a new group, or
    taken out of an edited one.
  - A person's update carries the `etag` its edit was made from in the body.
    Google answers `400 FAILED_PRECONDITION` where the person has another by
    now, which is `Conflict`: Aperio reads the contacts again and lays the edit
    over them. A group's version is compared with the group just read, as
    `members:modify` takes none. Deleting a contact takes none either.
  - A contact edit reads the contact's other dates first, as the PATCH
    replaces the whole list. Where that fails nothing is written, and the edit
    waits or is refused as the read was.
  - Google makes `displayName` from the parts of the name and takes it from no
    request. A contact of which only the whole name is known is sent with
    `unstructuredName`, which Google splits into parts itself. What Aperio
    shows in place of a missing name (the company, the first address,
    "(unnamed)") is never sent as one.
  - A new contact with a photo is created first, then gets its photo. A
    photo turned away, by a busy provider too, leaves the contact without
    one, and the create succeeds: the editors cannot yet stay on a created
    contact, and an error would offer the create again.
  - Reading a contact shows the photo of its public Google profile as well, so
    a photo there does not prove that the one Aperio sent came through
    (`ContactLimits::pictures_untold`).

  When a later request fails after an earlier one landed, the change stands
  in part, and the error never says nothing was changed (277,
  `cal_core::Error::after_landed`): the save is "partly saved"
  (`partly-saved: parent` or `members`), with the cause behind the step for
  anything but a busy provider. After any contact create, edit, delete or
  photo write, whether it worked, stood in part or failed, the adapter drops
  its own contacts listing, so the hosts' re-read asks Google again.
- **Other Contacts.** A listing Google throttles, or turns away for a
  used-up limit, is an error. Only a 403 that names neither (the scope not
  granted) still reads as an empty list, so neither ever empties the Other
  Contacts Aperio keeps.

## Testing

`mockito` with canned Calendar/Tasks/People JSON; `ApiState` carries the
three API bases, so a test points all of them at its mock server. Tests
cover the full-list vs. incremental (`syncToken`) paths, the `410 → full
resync` fallback, the recurrence/colour mapping, every throttle and limit
answer, each walk stopped for the account, and each save of several
requests failing at each step. A new series written in steps
runs against a scripted Google series instead: its occurrences, the
requests in order, and faults injected by request kind and turn (a rate
limit, a lost or unreadable answer, a cancel that did nothing, someone
else's cancel, a listing that lags or comes back empty). One test runs every
fault at each request of a plain run, a second every fault at the requests
only another fault sends (the read-back after a lost create, the read of a
cancel whose answer was lost, the take-back and its read), at their first
turn and at the second one a failed first turn sends, and both check that
each outcome says what stands.

None of that was run against Google: there is no live test of it. The model
pins Aperio's reading of Google's documentation where Google promises
little — a cancel's answer may name only its id and status, a listing right
after a write may lag once, Google may spell the rule otherwise, a 400 may
refuse Aperio's id — so a different answer from Google fails a named test.
A live check needs a Google account and an OAuth client configured for the
Calendar/Tasks/People scopes listed under Authentication.
