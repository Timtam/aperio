---
title: "Microsoft Graph"
---

**Crate:** `adapter-microsoft-graph` · **Capabilities:** calendars, contacts

The modern Microsoft API for Outlook/Microsoft 365 — calendars + events and
Outlook contacts. Microsoft To Do tasks were dropped in November 2026, when
Microsoft announced To Do's retirement; a Microsoft account brings no tasks.

## Authentication

OAuth2 (Microsoft identity platform). As with Google, the host owns the
flow and token refresh; the adapter sends a `Bearer` token.

## Reading data

- **Events:** the adapter uses **`/calendarView`** (with
  `startDateTime`/`endDateTime`), which expands recurring events
  **server-side** into individual instances for the range. This is unlike
  the master+frontend-expansion model the other adapters use. Consequence: no read returns a recurring *master* (only the
  answer to a POST or PATCH that writes a series is one); each month's
  instances are fetched (and cached) per range. `iCalUId`
  differs per instance, so it is an event's `ical_uid` only for a
  `singleInstance`; `uid`, which a series shares, wins where Graph sends it
  (unmeasured whether the default property set carries it).
- **Delta:** `/calendarView/delta` and contacts delta, each with the same
  `410/invalid token → full resync` rule. An events token is
  `zt-{TABLE_ID}.{READ_RULE}.{READING_RULE}:{delta link}`, naming the CLDR
  table and the `microsoft-zones` rule its events' zones were read with
  (decision G3) and the adapter's own reading (`mapping::READING_RULE`,
  decision H4), which changes without reading Exchange again. A token with
  another front, the two-part one from before H4 included, or a bare delta
  link from an older build, reads the calendar again. Contacts keep bare
  delta links.

## Quirks

- **Colours** arrive as a named enum (`auto`, `lightBlue`, …) and are mapped
  to hex.
- **Recurrence model.** Because `/calendarView` expands server-side, the
  "recurring master missing from a future view" class of bug doesn't apply
  here — but each range needs its own fetch (no master reuse across
  months).
- **The organizer answers "organizer".** Graph lists the organizer among the
  attendees with `status.response` "organizer"; the adapter drops that row by
  its response. `isOrganizer` says whether the signed-in user organizes the
  event, and that answer counts even without an organizer address; when it
  says no, or when it is missing and an organizer is named, the event is
  `organized_elsewhere` and only the organizer notifies. An
  update whose invitees did not change (`keep_attendees`) sends no
  `attendees`, so Graph keeps its own list. One that removed every invitee
  (`clear_attendees`) sends an empty list, but only when notifying: Graph
  mails whenever `attendees` is in the body, so a silent removal cannot
  reach it.
- **No repeat is a `null`, and only on the host's word** (decision 280). A
  missing pattern leaves `recurrence` out of the PATCH, since a series whose
  pattern the adapter cannot read has none either. Only `clear_recurrence`,
  which `guard_update` sets when the cached copy repeats, the edit does not,
  and the edit was made from that very version (same ETag), sends
  `"recurrence": null`, as Graph's update reference shows it. Not where the
  event read just before the PATCH holds no pattern (an occurrence, or a
  series another client made single). Unmeasured against a live mailbox,
  and dormant today: the adapter reads only `/calendarView`, so no cached
  row repeats and `guard_update` never sets the flag for a Microsoft 365
  event. It takes effect once the adapter reads series masters.

- **A series' dates on its own clock** (DESIGN-series-time-zone.md, stage
  5). The adapter writes no `recurrenceTimeZone`, so Graph reads a repeat
  range on the clock of the event's start, and `startDate` must be the
  start's date. The range therefore starts on the day the start is written
  on: an all-day series on the device's day, a zoned one on its zone's,
  anything else on UTC's. A rule without BYDAY, BYMONTHDAY or BYMONTH takes
  its weekday, day and month from that day. Read off the UTC instant, as
  before, the range and its default weekday of a Berlin series at 00:30 were
  a day early, and those of a New York series at 20:00 a day late.
- **A series' end is a day on that clock** (DESIGN-series-time-zone.md,
  140a). Every write of an end, a create, an update, a copy, goes through
  `cal_core::written_end_day` on the clock the start is written on: the last
  day whose occurrence, at the master's wall time, starts at or before the
  `UNTIL`, as the Exchange adapter writes it. An unflagged `…T235959Z`
  counts as its own date, the day the repeat field wrote it for; a cut
  (`truncate_tail_overrides`) is counted as the instant it is, and one the
  clock cannot place is refused. An all-day series keeps the date it names.
  The read-back of a POST or PATCH response spells `endDate` D with
  `cal_core::until_through` on the clock the views read the zone on, with no
  exact-case gate: `DT235959Z` where that reads through D, else the last
  instant of D there (19:00 New York gives `…T045959Z` of the next UTC day),
  so an untouched save writes D again. The manifest declares
  `recurrence.ends_by_date`. Whether Graph counts `endDate` whole on the
  series' clock, as Exchange does, and which zone name it sends back with a
  master, are not measured (TODO.md). The cut is dormant today, like
  `clear_recurrence`, because the adapter reads no series masters.
- **A repeat rule is one of six patterns, or refused.**
  `microsoft_patterns::Pattern::read` (`crates/microsoft-patterns`, shared
  with Exchange) says which pattern an RRULE is, and `rrule_to_recurrence`
  writes it: `BYDAY=2SU` as `relativeMonthly` with `index: "second"`, the last
  workday of March as `relativeYearly` with the five days, a weekly rule with
  its `WKST` as `firstDayOfWeek`. A rule without a pattern (the fifth Sunday,
  the 1st and the 15th) is refused with `rule-not-storable` before anything is
  sent; the detail names the part. Reading gives the same series back, not
  always in the same words: the last day of the month (`BYMONTHDAY=-1`) comes
  back as the last of all seven weekdays. The manifest declares `recurrence.fifth_weekday: false`, so the
  editors offer "the last Sunday" only, for a start on the 29th or later.
  Built from Graph's documentation; not measured against a live account
  (TODO.md).

- **Every event's zones** (DESIGN-event-time-zone.md, step 3c-2). Rows give
  `start` and `end` in UTC: the adapter never sends `Prefer:
  outlook.timezone`, and `to_utc` and the all-day reading rely on that. The
  zones of an event with times come from `originalStartTimeZone` and
  `originalEndTimeZone`, read as a pair through
  `microsoft_zones::read_edges`, the rule the Exchange adapter shares: a
  Windows id or a tzdata name is its zone in tzdata's canonical spelling,
  `UTC`, an unknown id and a zone defined in full (`tzone://Microsoft/Custom`,
  sent without its definition) are none, the end marker
  `tzone://Microsoft/Utc` is none at both edges, and a missing or blank end
  has the start's zone. Only a row without an original start reads the zones
  of its `start` and `end`, as a POST or PATCH answer may. An all-day event
  has none, and so do occurrences and exceptions (`type`, or a
  `seriesMasterId`) until the adapter reads series heads (decision F1).
  Those rows carry `zones_read_only` (decision H4, step 2c), so the editors
  show their zones read-only; a copy or move into another calendar does not
  carry it. A
  series' end is read on its
  start's zone, and an answer that names a Windows id in `start.timeZone` is
  read too: refused, a write that landed would read as failed.

  Each edge is written as its wall time in its own zone, under the tzdata
  name; the repeat range on the start's zone. A zone Graph cannot be given
  goes out in UTC, logged (F3). So does an edge of an event without a repeat
  whose time falls in an hour its zone shows twice: which pass Exchange
  reads is not measured, and UTC keeps the instant. A series keeps its zone
  there. Unmeasured (DESIGN-event-time-zone.md, F7): whether list and delta
  rows carry `original*`, `type` and `seriesMasterId`, what POST and PATCH
  answers carry, whether Graph takes `Europe/Kyiv`, `America/Coyhaique` and
  links such as `US/Eastern`, and how a custom zone is spelled.

- **Graph always notifies.** Attendees in the body of a create or an update
  are mailed, and deleting a meeting on the organizer's calendar sends its
  cancellation (Microsoft's documentation; not measured live). Its calendars
  therefore carry `always_notifies_attendees` with `notifier_name`
  "Microsoft 365", and the editors say so instead of offering a silent save
  or delete (decision 82b).

- **A busy Graph.** The request helpers build `GraphError::Busy` (decision
  270): for 429, which did nothing, and for 503 with `Retry-After` on a
  request that writes nothing (the reads, `getSchedule` through
  `post_query_json`, and the token endpoint). A write answered 503 may have
  been carried out, so it stays unsure. The wait Graph names travels with
  the refusal (`Error::provider_busy_waiting`, reaching the whole account)
  and goes into the log; no sentence says it. Where both sources of the contact typeahead are
  busy, it names the longer wait.
  An update whose read of the current event is busy sends no PATCH. A busy
  DELETE after a landed `/cancel` counts as done, as a 404 does: the meeting
  is cancelled and off the calendar. Any other failure of that DELETE goes
  through `after_landed`: the cancellation reached every attendee, so it never
  reads as "nothing was changed". A contact search says busy only where
  neither source answered. A new contact whose photo upload fails is still
  returned, with `has_photo` false, and the editor says so.

## Testing

`mockito` with canned Graph JSON, including delta envelopes
(`@odata.deltaLink` / `@odata.nextLink`). Tests cover the
initial-vs-follow delta paths, the `410 → resync` fallback, and the
calendarView instance mapping. Live testing needs an Azure app
registration with the relevant Graph scopes.
