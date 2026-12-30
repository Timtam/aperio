---
title: "03 – Events"
---

In this chapter you create, edit and move events and set up recurrences.

## Creating an event

1. Switch to a calendar view (e.g. **Week**, see
   [Chapter 06](/guides/tutorial/06-views/)).
2. Use the arrow keys to navigate to the day or time you want.
3. Create an event: **Quick add event** (`Ctrl+N`) opens the quick dialog,
   **New event** (`Ctrl+Shift+N`) the full form — or via the context menu.
   The currently selected time is suggested as the start.
4. In the dialog, enter at least a **title**.

In the event dialog you can also set:

- **Start and end** (or **All day**) with their time zones (see
  [An appointment's time zone](#an-appointments-time-zone)),
- the **calendar** the event is stored in,
- **location** and **description**,
- a **color label** (with a color dot in the picker),
- a **reminder** (see [Chapter 07](/guides/tutorial/07-notifications/)),
- **attendees** (an email address, with a name before it if you like, or a
  contact that has one),
- a **repeat** (see below).

> **Start and end are linked:** moving the **start** slides the **end** by the
> same amount, so the duration is preserved — across midnight and across
> several days too. Changing the **end** only resizes the event; an end before
> the start is pulled back to the start. New events begin at the next half hour
> (09:00 on another day) and run for one hour. This is identical on the desktop
> and in the mobile app.

> **Closing without saving:** If you changed something, Aperio asks "Discard
> changes?" as you close the form. **Keep editing** takes you back to it,
> **Discard** closes it. Without a change it closes at once. Tasks and contacts
> work the same way. Saving takes
> along what you typed but did not add yet: a guest or a subtask.

> **Custom color:** Next to the color-label picker there's a **"Custom
> color…"** button. Use it to compose an arbitrary color on the fly (hex
> value or swatch) and apply it directly — no detour through the settings.
> You can optionally save it as a named label in your palette at the same
> time. The sidebar offers the same thing via the **Color → Other…** context
> menu on calendars and lists.

> **Recoloring a single event:** Besides the dialog, you can recolor an event
> directly from its **right-click menu** (the **Color** submenu), on the phone
> with **Color** among its actions — handy for a quick tweak without opening
> the full form. On a recurring appointment the
> color goes to the whole series; a single changed occurrence gets it as
> well, so the appointment you clicked shows it too. Where the calendar's provider can
> store a per-event color (local calendars and color-capable CalDAV servers),
> the color travels with the event and shows up in other clients too. For
> iCloud, Google, Exchange/Outlook and subscribed feeds, the color is kept
> locally on this device instead (so it never triggers a sync error), and it
> stays applied just the same.

> **Subscribed calendars:** If a calendar you subscribe to (an iCal feed)
> sets its own per-event colors, those now show through as well — read-only,
> since a subscribed feed can't be edited.

**Save** creates the event; a live region confirms "Event saved".

> **Notify attendees:** When you organize an event, someone else is invited,
> and the calendar supports server-side scheduling (iCloud, Google,
> Exchange/Outlook, Microsoft 365), the provider can tell the attendees –
> Aperio itself never sends email. On Google and Exchange/Outlook a **Notify
> attendees** checkbox appears (on by default); when ticked, the provider
> sends invitations or updates on save. iCloud and Microsoft 365 inform the
> attendees of every change on their own and cannot save one silently, so
> instead of the checkbox the dialog says so, for example "iCloud informs the
> attendees of every change". That sentence is a stop Tab reaches, and it is
> announced when it appears while you edit, say when you add the first
> attendee.
>
> The organizer never counts as an attendee: an appointment you made in
> Outlook, which Outlook lists with you as its only attendee, has no
> attendees in Aperio. If you enter the organizer yourself, Aperio says that
> they are part of the event anyway. For a meeting someone else organizes, only they can
> send updates, so neither the checkbox nor the sentence appears there. If
> you remove the last attendee, the checkbox or the sentence stays, so the
> person you removed can get a cancellation. When you only change the title
> or the time, Aperio leaves the attendee list at the provider exactly as it
> is, their answers included.
>
> **Deleting always asks first**, whether you start it in the editor, in the
> calendar or in the context menu, and Cancel leaves everything as it is. For an
> occurrence of a **series** the question is how much goes: **This occurrence
> only**, **This and all following** (the earlier occurrences stay) or the
> **Whole series**. Started in an occurrence's editor, it takes the scope the
> editor already names.
>
> For a **meeting you organize** (with attendees, on an account with
> server-side scheduling) a second question follows: whether the attendees are
> notified or it is removed without notifying them. So you can cancel a single
> occurrence (attendees get a cancellation for exactly that date), end the
> series from a chosen date onward, or cancel all of it, and you decide in each
> case whether an email goes out. The context menu, and on the phone the
> actions, have two entries for it: **Cancel & notify attendees** and **Remove without notifying**.
> Choose one of them, and that question is already answered. On iCloud and Microsoft 365
> deleting always sends the cancellation, so there is nothing to choose: the
> question says who informs the attendees. If the event has an online meeting
> that can go too, Aperio asks about that last.
>
> When you send the invitation yourself (see "Sending invitations
> yourself"), the calendar server notifies nobody, iCloud neither, and not
> when you delete either. Neither the checkbox nor the sentence appears;
> Aperio offers the update or the cancellation instead.

> **An invitation somebody else organizes:** On iCloud — and on any calendar
> server that schedules for you — the server takes only your own answer and
> your own reminders for a meeting you were invited to. Everything else it
> refuses, so Aperio shows such a meeting read-only: the title, the calendar,
> the times, the place, the description and the guest list are all there to
> read, each one a stop your screen reader reaches, but none of them can be
> changed. The dialog says so in a line above the fields. The description
> is a read-only text field: on the desktop NVDA stays in focus mode, the
> arrow keys read it line by line, `Ctrl+arrow` word by word, and `Tab`
> leaves it for the next field.
>
> What you can still do: answer (Accept, Tentative, Decline), set your own
> reminders — attached ones the calendar keeps, or private ones only Aperio
> rings — choose a sound, give it a colour, join a conference, check the
> attendees' availability, and delete it. Answering no longer closes the
> editor, so you can answer and set a reminder in one visit.
>
> Deleting it tells the organizer: the dialog says "The organizer gets a
> decline" before it happens, and the button is called **Delete and decline**.
> Skipping a single occurrence says the same sentence, above the usual scope
> buttons. Ending somebody else's series early is not offered,
> because the server would refuse it. Dragging such a meeting to another day
> or time is refused too, and Aperio says so. Moving it to another calendar
> still works, in the **Move or copy** dialog as by dragging it onto a
> calendar in the sidebar; Aperio asks first, as your copy is deleted and the
> moved copy has no attendees. The organizer gets a decline – except for an
> invitation your calendar tells them nothing about (one imported from a
> file, say); then they hear nothing, and the question says so.
>
> The repeat rule is read out as a sentence — "every Monday, 5 times" — since
> there are no controls to read. Aperio says plainly when a rule is one it
> cannot put into words.

> **A calendar Aperio cannot write to:** A subscribed feed (iCal) or a
> calendar someone shares with you read-only opens its appointments to be
> read, like an invitation somebody else organizes: every detail is there,
> each its own stop, none can be changed, and a line above the fields says
> why. Reminders the calendar brings along stand as lines of their own to
> read, such as "Reminder 1 from the calendar: 15 minutes before the start".
> Below them you can set reminders of your own, which only Aperio rings, and
> pick a color; **Save** writes only those, never anything to the calendar,
> even for an appointment without a title. An occurrence of a series opens
> the series with that occurrence's times, without asking about the scope,
> also from a reminder. Deleting, answering and notifying attendees are not
> offered there. In the views, the Delete key, Ctrl+D and dragging say that
> the calendar cannot be edited. **Copy to …** in the context menu makes a
> copy in one of your calendars; **Move or copy** offers copying only here.
>
> The same holds on the phone: the row offers viewing, **Copy to …**, grouping
> and **Color**, but no deleting or moving. Aperio does not remind you of appointments in
> a read-only calendar of the phone itself (holidays, birthdays, a calendar
> subscribed in the system), so it offers no reminders there; set them in the
> phone's Calendar app. The color can be changed.

> **Check availability:** When an event has attendees on a calendar with
> server-side scheduling, a **Check availability** button appears, below
> **Notify attendees** when that is shown, and also for a meeting someone
> else organizes. It looks up, for the currently entered time window, which
> attendees are **free** or **busy**, and shows the result per attendee
> with a summary (announced via the live region). If a provider can't
> answer (missing permission), that attendee reads as "free/unknown".

> **Responding to invitations (RSVP):** When you open a meeting you were
> invited to (iCloud, Google, Exchange/Outlook), **Your response** appears
> at the top of the dialog with **Accept**, **Tentative** and **Decline**
> buttons — your current reply is highlighted. Your answer is sent to the
> organizer automatically. In a series it holds for what you opened: **This
> occurrence only** answers that one appointment, **Whole series** the whole
> series. **This and all following** offers no answer, as calendars take an
> answer only for one appointment or the whole series. Where a calendar cannot
> answer a single appointment, Aperio says so and does not answer the series
> instead. If the provider cannot be reached at the moment, your response waits
> (see “Changes that have not arrived yet” below). If you are the organizer, you
> instead see each
> attendee's response status; the organizer is not among them.

## Editing, moving and deleting events

- **Edit:** Select the event and open it with `Enter`, **double-click** it,
  or choose **Edit** from the context menu.
- **Move:** Change the times in the dialog – this works reliably and is
  screen-reader friendly. With a mouse you can also drag an event onto a
  **different day** in the week or month view, which keeps its duration and
  its time of day in its time zone. If a clock change lies between the old
  and the new day, it can then start an hour earlier or later on your
  device, and Aperio announces the new time. Where that moves it past
  midnight, Aperio counts the days so it lands on the day you drop it on;
  where your device never shows it on that day, the announcement names the
  day it is on. Dragged into the hour grid of the day
  or week view, it gets the time you drop it on. Dragged onto a **calendar in the sidebar**, it moves
  to that calendar, of a series always the whole series, which the announcement
  says. Where the target calendar does not keep some of its
  reminders (one after the start in Google, a second one in Exchange), Aperio
  asks first, when dragging as in the **Move or copy** dialog ("Move
  anyway?" or "Copy anyway?"). For recurring events Aperio asks whether to move just this
  occurrence or the whole series. The whole series moves every occurrence by
  as many days as you drag, so "every Monday" becomes "every Tuesday" and the
  end date moves along. Where the series lies near midnight on your device,
  the dragged occurrence can end up a day off in the weeks between two clock
  changes; the announcement then names its day and time. Some rules cannot move that way, such as "the second
  Sunday of every month" or a day after the 28th; Aperio then says why and
  offers to move just this occurrence. See also **Single changed or deleted
  occurrences** below.
- **Delete:** Select the event and choose **Delete** (default: `Delete`).
  You are asked to confirm before deletion. If the event has a
  [Webex meeting](/guides/webex/), Aperio also asks whether that should go.

If somebody else has changed the event meanwhile, or you have on another
device, both changes stay: your new title and the new location from there. Only
where both changed the same thing does Aperio save nothing, and it tells you
so. Time, time zone and repeat count as one thing here. Nor does Aperio delete
an event that has become a different one meanwhile. Microsoft 365 does not work
this way yet; there, whatever was saved last stays. If you move the event to
another calendar, it arrives there as you see it.

## Recurring events

Under **Repeat** in the event dialog you choose a pattern:

- daily, weekly (with weekdays), monthly, yearly,
- an **end** (never, after X times, until a date).

Monthly and yearly also work on a weekday, such as every second Sunday of the
month. Exchange and Microsoft 365 know no fifth Sunday; for an appointment
that starts on the 29th or later, Aperio offers only the last Sunday there. If
a series comes from another calendar or a file with a repeat the calendar
cannot store, such as on the 1st and the 15th, Aperio says so on saving and
changes nothing.

The calendars under **This device** on the phone offer no repeat: Aperio does
not write repeat rules there yet. Create a series in another calendar. If a
series is about to go there all the same, because you move, copy or import it
or because you had chosen the repeat before the calendar, Aperio says that
this calendar cannot store repeating appointments and changes nothing: a
series you wanted to move stays where it is.

When editing or deleting a recurring event, Aperio asks up front whether the
change should apply to **this occurrence only**, **this and all following**, or
the **whole series** — the same three scopes other calendars (Google, Outlook)
offer. **This and all following** splits the series at the chosen occurrence:
the earlier occurrences stay untouched, and this one plus every later one are
changed (on edit, a new series takes over from here) or removed (on delete).
The new series repeats the way the repeat field says: change the rule there and
the new series follows it, leave it alone and the pattern simply continues.
Move the occurrence to another day and the repeat field moves with it right
away: every Monday becomes every Tuesday, every 10th of the month becomes every
11th, and an end date moves along so that the new series ends on the occurrence
in the place of the old last one. Change only something else, and the repeat
stays as it is. Some rules cannot move by days without meaning something else,
such as the second Tuesday of the month or every 30th, or a rule that names its
own times when the time changes: the field keeps the rule and says why, and
saving says so too. Choose the repeat yourself then, or edit just this
occurrence.
When nothing comes before the chosen occurrence — you picked the first one, or
every earlier one was deleted — there is nothing to keep: an edit changes the
whole series, which stays the same entry, and a delete removes the series.
Aperio says so when it happens. On an edit, Aperio first creates the new series
and then ends the old one before it. If ending the old one fails, Aperio deletes
the new one again, and nothing has changed. When it cannot tell whether the old
one was already ended, for example after a lost connection, both stay: your
change counts as saved, and the editor stays open with a note naming the day
from which the series may show twice, until you close it. If deleting the new
one fails as well, Aperio says so too; that note only closes, so that you check
the calendar instead of saving again. Occurrences after the chosen one that were
changed on their own in another calendar app come along as they are when the new
series is in iCloud, another CalDAV calendar, Exchange or Google (on Exchange
and Google those that are not over before today) and you change neither day,
time, time zone nor repeat. Otherwise they are back at their usual time with
the new series' details, or they are dropped where the new repeat has no
occurrence any more. The chosen occurrence itself loses what was changed on it
alone there, too: the new series begins with what the editor shows. Aperio says
how many occurrences there are, and asks before it writes anything. Aperio
leaves the occurrences you deleted out of the new series. They follow your
change: move the
occurrence to another day and each deleted one moves with it by its place in
the series, so a deleted third Monday becomes a deleted third Tuesday; switch
between all-day and a time of day and it stays on the day you saw it on. Give
the new series another repeat rule, and a deleted occurrence stays deleted only
on a day the new rule still has; a new end alone is no new rule, and neither is
setting by hand the rule the new date gives anyway. A monthly or yearly series that the new date makes skip
other months or years, such as one moved from the 31st to the 30th, moves its
deletions by their place only as far as the two versions still line up; if a
deletion lies beyond that, they all stay on their day, where a deleted
occurrence can show again. CalDAV calendars keep those deletions, and so do
Exchange, Google and Microsoft 365 from today on: Aperio creates the new series
there without them and then removes them one by one (see the box below); the
ones before today show again, also in a series you split at an earlier
occurrence. Aperio
knows a Google calendar's deleted occurrences only about a year ahead, so one
deleted further out comes back in the new series. And in an
all-day series on Google or CalDAV, an occurrence changed in another app also
stays in the old series for now, so that day shows twice.
**The whole series** opens the series itself, with its own start and end, even
when you opened it from a later occurrence. A new time applies to every
occurrence. A new date moves the series the way **this and all following** from
its first occurrence would: every Monday becomes every Tuesday, deleted
occurrences move with it by their place, and an end date moves so the series
stays as long as it was. The repeat field shows the moved rule right away, and
a rule that cannot move says so there and when you save. Switching the whole
series between all-day and a time of day keeps a deleted occurrence on the day
you saw it on, and an all-day series that gets a time of day gets your
device's time zone with it (or UTC, where the calendar does not store it). When you carry such a change to the other copies
of the appointment, each copy that repeats moves the same way. A copy that
gets a time of day this way gets the series' time zones too; in a calendar
that stores no time zones it gets the times without one. A copy that is a
single appointment there gets its times on the time zone a new appointment
gets in its calendar, and Aperio names that time zone where it is not the
series'. A series whose calendar cannot store the time zones stays all-day
and gets only the title, location and description, and Aperio says why; so
does a copy whose time zone Aperio can only read there.
**This occurrence only** changes a single occurrence, which has no repeat of
its own. Instead of the field, a line to read stands there, such as “Repeat:
every Wednesday. You can change it under “Whole series” or “This and all
following”.” It names the series' stored rule with its last occurrence, on the
series' clock. For an occurrence another calendar app changed on its own, no
line stands there. The editor's title
names your choice, such as **Edit this occurrence only**, and is read out when
the editor opens. On the desktop the form repeats it as the read-only field
**Apply to**, which `Tab` reaches like every other field.

> **Single changed or deleted occurrences:** When a whole series moves to
> another day or time, by dragging it or in the dialog, some single occurrences
> stay tied to their old date: occurrences changed on their own in an external
> calendar (iCloud, Google), and occurrences deleted in a Google calendar, also
> when you deleted them in Aperio. After the move a deleted occurrence can come
> back, a changed one can show up twice, and another occurrence can be missing
> where the old one was. Aperio cannot repair this. Check the series afterwards
> in the calendar's own app, where such single changes can be undone. On
> Exchange, Aperio asks first, in the editor and when you drag the series with
> the mouse: Exchange drops every occurrence changed on its own when the series
> moves, so it takes the series' details again, and deleted occurrences Aperio
> deletes again itself afterwards.

> **A series in another calendar, copied or duplicated:** When you move a
> whole series to another calendar, copy it, duplicate it (`Ctrl+D`, on the
> phone **Duplicate** among the appointment's actions) or give it another
> calendar in the editor, Aperio writes it there as a new series. It takes
> along the occurrences deleted from the old one. Occurrences
> changed on their own, for example in Outlook, come along as they are when
> the new series is written into iCloud, another CalDAV calendar, Exchange or
> Google; on Exchange and Google those that are not over before today. In
> every other calendar such an occurrence is back at its usual time with the
> series' details, and so it is everywhere when you change the times or the
> time zone of the series in the editor in the same step. Where the series has
> no occurrence at that time any more, because it ends earlier by now, it is
> missing in the new one. Aperio says how many do not come along and asks
> before it writes anything. Exchange lets no occurrence stand on or past
> another one of its series, or reach into the next; one the old calendar had
> like that becomes an appointment of its own. An occurrence that became an
> appointment of its own when you changed it in Aperio is not part of the
> series any more: it stays in the old calendar, and you move it on its own.
> Duplicating any appointment of a series duplicates the whole series from its
> first appointment, in the same calendar. A copy or a duplicate keeps the
> series' time zone. Where the other calendar cannot store it, Aperio says so
> and writes nothing: choose another calendar or change the time zone in the
> series; a duplicate stays in its calendar, so there only the time zone
> helps. A calendar that stores no time zones takes the series without one.
> Moved or copied into Exchange, Google or Microsoft 365, or duplicated in
> Exchange or Google, the new series keeps the deletions from today on (see
> the next box, and [Troubleshooting &
> Logs](/guides/troubleshooting/#an-occurrence-is-back-after-a-series-was-moved-copied-or-duplicated)).

> **What Aperio asks before a move, a copy or a duplicate:** A new
> appointment does not carry everything the old one had. Aperio asks first
> when occurrences of the series were changed on their own and the other
> calendar cannot take them along (see the box above), when the
> appointment or the series is cancelled (the new one stands there as if it
> took place), and when you move your own meeting out of a calendar that
> then cancels it for the guests, as iCloud does: nobody is invited anew in
> the other calendar. In the editor the question comes when you save. Aperio
> reads a series from its calendar before a move. If that calendar cannot be
> reached, a move to a provider's calendar waits; to one on this device Aperio
> does not move the series then, and says that it could not be loaded. Copying
> into a calendar on this device also works without a connection where Aperio
> holds the whole series, as from iCloud or Exchange, but not from Google or
> a subscribed calendar.

> **A new series on Exchange, Google or Microsoft 365, and the wait:**
> Exchange and Microsoft 365 take a new series without its deleted
> occurrences, and Google deletes an occurrence by cancelling it, so Aperio
> creates the series first and then removes them there one by one, from today
> on, and checks the result. When you move, copy or duplicate a series, it
> also writes the occurrences changed on their own one by one on Exchange and
> Google. On Exchange and Microsoft 365 it invites only after that check; on
> Google the invitees get their invitation with the series and, when you
> notify them, a cancellation for each deleted occurrence from today on. That
> can take up to half a minute, and up to a minute with many changed
> occurrences. Meanwhile Aperio shows the dialog **Working, please wait …**,
> on the desktop and in the mobile app, with no button; `Escape` and the back
> button do not close it, and it closes by itself when the work is done. If
> one of these occurrences cannot be written, Aperio removes the new series
> again and says nothing was changed. If even that fails, it says the new
> series may now stand in the calendar as well; that message only closes, so
> that you check the calendar instead of saving once more (see
> [Troubleshooting &
> Logs](/guides/troubleshooting/#a-new-series-may-stand-in-the-calendar-as-well)).

> **Changing an occurrence that was already changed:** An occurrence changed
> on its own in the calendar's own app (iCloud, Google, Exchange) stays part of
> its series when you change or move only this occurrence again: in the event
> dialog on the desktop and in the mobile app, and by dragging it on the
> desktop. An occurrence you changed on its own in Aperio already is an
> appointment of its own. Exchange is the exception: there such an occurrence
> may not move onto or past another occurrence of the same series, or reach
> into the next one. Aperio then makes it an appointment of its own at the new
> time, as it does with any other occurrence you move on its own.

> **Tip:** Recurring events from external calendars (e.g. iCloud) expand
> correctly in every view – even when the first occurrence lies in the past.

> **Screen-reader note:** When you create an event, focus moves to the
> dialog's title field. Use `Tab`/`Shift+Tab` to move through the fields;
> `Esc` cancels without saving. In a view, events are announced with title,
> time and calendar when selected.

## An appointment's time zone

Every appointment with a time of day has a time zone at its start and one at
its end. All-day appointments have none. For a series, the start's time zone
decides when its appointments take place: a series at 9:00 in New York stays
at 9:00 New York time, even when the clocks change there. For a single
appointment it does not change when it takes place. It is the clock you enter
it on, the one the calendar stores and invitees see, and it goes along when
the appointment becomes a series. So the editor shows each date and time in
the time zone of its edge:

- After the start time comes the button **Start time zone** with the time zone
  in effect, such as "Start time zone: Berlin, Europe, UTC+01:00"; after the
  end time the button **End time zone**.
- Where a time zone differs from your device's, the fields name it, such as
  **Start time (New York)** or **End time (London)**. After the end time, the
  read-only field **On this device (Berlin)** then gives the same times on
  your clock.
- A new appointment gets your device's time zone, at its start and its end.
  Where the calendar cannot store it, a single appointment gets no time zone,
  and a series is on UTC. For the series, Aperio asks on save whether to save it like that ("Save
  anyway?"); **Cancel** takes you to **Start time zone**, to choose a time zone
  the calendar stores. Where a saved all-day series gets times, its time zone
  can be chosen only after saving. The question says so and names the way to
  another calendar: turn **All day** back on, choose the calendar and turn
  **All day** off again. Another calendar alone keeps the series on UTC.
  **Cancel** leaves the focus where it was when you saved.
- A single appointment without a time zone stands on your device's clock. A
  series without a time zone repeats on UTC; its fields then read, for
  example, **Start time (UTC)**.
- The button opens a list with the search field **Search time zones**. Without
  a search it shows the current time zone, your device's and UTC at the top,
  then groups of time zones with the same rules, such as "UTC+01:00, daylight
  saving time UTC+02:00: Berlin, Paris, Rome and 13 more". A city name finds
  the city, an offset like "+2" the groups. For a single appointment the UTC
  row reads **No time zone of its own (this device's clock)**: every device
  shows such an appointment on its own clock. Where a calendar cannot store a
  time zone, the list says so. The calendars of your iPhone or Android device
  cannot take a stored appointment's time zone away: where it has one at its
  start or its end, **No time zone of its own** cannot be chosen there.
- Start and end move together: when you choose a time zone at the start, the
  end gets it too, and the other way round, until you choose the other one
  yourself. From then on each applies on its own. A stored appointment with
  the same time zone at start and end opens joined like this; one with two
  time zones, such as a flight, opens apart.
- For a new appointment the typed times stay and now apply on the new clock.
  For a stored one the moment stays, and the fields show it on the new clock.
  Aperio then says once what applies, for the edge that moved along too.
- Where for a series the start falls on another day on the new clock, and the
  rule names other days than the start's or the series cannot keep its days
  on the new clock (monthly on the 31st, for example), Aperio asks **Which
  weekday should apply?**. The buttons: **Don't change the time zone**, the
  days as the rule says (where the appointments move to another day, "events
  move one day earlier" or "later" follows), and the days where the
  appointments fall now. On the desktop **Don't change the time zone** has the
  focus, and Escape does the same; on the phone the screen reader reads the
  title first, and Back, a tap outside and VoiceOver's escape gesture change
  nothing. Where an answer cannot be carried out, its button is missing, and
  the question says why.
- If you changed the start of a stored series, or a stored all-day series got
  times here, save first; then the time zone can be chosen. The other way
  round works in one go: the time zone first, then the date. Where your
  device cannot use the series' time zone, the changed start cannot be
  saved; the button then says to put it back first, as the last point of
  this section describes. Where the start or the end has no valid time, the
  button says so instead of opening the list.
- **Repeat**, **Calendar** and **All day** always switch at once, even where
  that puts a stored series' start on another clock than the one its rule
  stands on: such as when you switch the repeat off, choose another time zone
  at the start and switch the repeat on again. Aperio settles this on save. Where the appointments move to other days, as
  described above, it asks **Which weekday should apply?**, with a **Cancel**
  button besides: **Don't change the time zone** puts the start back on the
  series' time zone and saves, **Cancel** saves nothing. On the desktop
  **Cancel** has the focus, and Escape does the same. On Android, Aperio asks
  this in a dialog of its own, as Android's pop-up shows only three buttons.
  Where instead the previous point applies (the start was changed, or the
  all-day series got times here), the new time zone can only apply once the
  start is saved; Aperio then asks **Save without the new time zone?** and
  names the time zone the series stays on. Yes saves like that, No takes you
  back to **Start time zone**. Where the series cannot be saved on its old
  time zone either, for example because another calendar does not store it,
  Aperio asks nothing but says why and what helps: put the start back, or,
  for a series that was all-day, turn **All day** back on or choose another
  calendar.
- The end of a repeat is always a day in the series' time zone, and its field
  names it, such as **Repeat until (New York)**. That holds also where the
  other fields are on your device's clock or in UTC. A series until 10
  November has its last appointment on 10 November in New York, even where
  that is already 11 November on your device. Exchange and Microsoft 365 store
  exactly that date as the series' end.
- When you switch the repeat on or off, the fields stay on their clock, and
  the time zones stay. An appointment without a time zone that becomes a
  series gets your device's time zone, or UTC where the calendar does not
  store it; where you chose **No time zone of its own** here yourself, the
  series is on UTC. A series on UTC that becomes a single appointment then
  stands on your device's clock, at the same moment. Where the fields change clock this
  way, Aperio says so once: on the desktop when you leave the repeat field, on
  the phone when its choice closes.
- In iCloud and other CalDAV calendars, occurrences changed on their own move
  along when you change a series' time zone: each keeps its time and goes on
  replacing the occurrence of the series it was changed for. If you also move
  the series to another date, the box "Single changed or deleted occurrences"
  above applies.
- If the series is in an event group, Aperio asks after saving, as for any
  change, whether the other copies should take it; the time zone is then
  listed first among the changes. Every copy that is a series moves to the
  new time zone and afterwards lies like the series: at the same time of day
  and moved by the same days, even if it starts in the other half of the
  year. If it was at a different time before, it keeps that distance. A copy
  that already lies that way keeps its times and gets only the other
  changes. If a copy cannot take the time zone, its times stay; title,
  location and description still go along, and Aperio says why. A copy that
  is not a series there gets the title, location and description; the
  series' time zone, start and end do not apply to it.
- When you change a grouped series' time zone this way, the end of each
  copy that takes the time zone follows these rules: if the series' end
  moves to a new time zone as well, the copy's end gets it. If it differs
  from the start's, the list names "start time zone" and "end time zone"
  one by one. If the series' end keeps its time zone, the copy's end keeps
  its own. Only an end that was on the copy's start's time zone changes with
  that start. In a calendar that stores no time zones, an end that would
  change gets none, and Aperio says nothing about it.
- If a single appointment in an event group gets another time zone, or a
  series saved with **Whole series** only another end time zone, the other
  copies get it when you carry the change, as their own editor would take
  that choice; a copy already on it keeps its own. If the single appointment gets **No time zone of its
  own**, the list of changes says "time zone: none of its own". A copy that
  is a series where this appointment is a single, or the other way round,
  gets the other changes but not the time zone, and Aperio says so once. If
  a copy's calendar cannot store the time zone, the copy still gets the
  other changes, and Aperio says why. A copy in a calendar that stores no
  time zones gets the other changes without one; Aperio names it only for
  another reason, such as being of the other kind or all-day there. If an
  all-day single appointment gets a time of day, the copies get its time
  zones with it. A single copy that cannot take them gets its times on the
  time zone a new appointment gets in its calendar, and Aperio names that
  time zone; a copy that is a series, or whose time zone Aperio can only
  read there, stays all-day and gets only the title, location and
  description, and Aperio says why.
- Where a time you typed does not exist on that day in its time zone, because
  the clocks go forward, Aperio says so at the field. It saves only with
  another time. Quick add, on both devices, does not create such an
  appointment either and says the same.
- **This occurrence only** stands on the occurrence's clocks.
  Where the calendar can store a time zone of its own for a single occurrence
  (CalDAV, iCloud, Google), the editor has both time zone buttons. Otherwise
  (Exchange, local calendars) the read-only fields **Start time zone** and
  **End time zone** name the series' time zone and say that it can be
  changed under **Whole series** or **This and all following**.
  In an event group, the copies get a time zone chosen here when you carry the
  change, each at its occurrence that stands for this one (see [The same
  appointment in several
  calendars](#the-same-appointment-in-several-calendars)).
  Where you send a meeting's invitations
  yourself, Aperio offers the update also when only the time zone changed.
- **This and all following** stands in the series' time zones at first.
  With **Start time zone** and **End time zone** you choose others, as for the
  whole series; the question **Which weekday should apply?** then names the
  first occurrence from here on. Saved, these occurrences start as a series
  of their own on the time zone chosen, and the earlier ones keep their time
  zone and their days. Where it is the series' first occurrence, the whole
  series changes. Where the series is in an appointment group, Aperio asks
  whether the other copies should take the changes, the time zone included:
  each copy that repeats changes to it from the same point, as with the whole
  series, and a copy that is a single appointment gets the move you made
  yourself and your other changes, but not the time zone. Where the
  occurrences get times
  of day and the series was all-day, they take your device's time zone, also
  when you turn the repeat off at the same time. Where the
  calendar does not store that time zone, the occurrences are on UTC, and a
  single appointment has no time zone of its own. Where
  Aperio cannot load the series for it, the editor says so in the place of
  **Start time zone** and does not save. Try again, or edit this occurrence
  only. Where the series no longer repeats because it was changed elsewhere,
  Aperio says so when you save, on the phone also at **Start time zone** and
  **End time zone**, and saves nothing; open the appointment again then.
- An appointment you can only read (an invitation somebody else organizes,
  or an appointment in a calendar Aperio cannot write to) stands on the
  appointment's clocks, a single occurrence of a series too.
  The read-only fields **Start time zone** and **End time zone** name the time
  zones. Where a clock differs from your device's, the field name names it,
  such as **Start time (New York)**, and after the end time it says when the
  appointment falls on your device. A series without a time zone stands in
  UTC. An invitation from a file that the calendar keeps as it came stands
  on its clocks as well; where the calendar cannot store its time zone,
  Aperio says so when you create it, and you create it in another calendar.
- When you choose the scope in the editor itself, in the **Apply to** field
  (after a reminder, for example), each scope stands as described above; for
  **Whole series** the fields show this occurrence on the series' clocks. When you switch the scope, the fields move onto its clocks,
  at the same moment. Where a time zone you chose for the whole series or
  for this and all following moved the occurrences, with or without a
  question, switching to another scope takes that back: the times and the
  repeat stand as they did before; **All day** stays as it is. The editor
  remembers the time zone you chose; at **Whole series** and at **This and
  all following** it applies, and Aperio applies it again when you save,
  asking where it needs to. Where a clock
  changes, a time zone you chose does not apply, or answers are taken back,
  Aperio says so once. If you changed the repeat and switch to **This
  occurrence only**, the change stays in the form for the way back, and
  Aperio says in the same sentence: “The changed repeat does not apply
  here.” On the desktop, Aperio loads the series for this:
  where it cannot, it says so at each switch to **This and all following**
  or **Whole series**; another switch tries again. Where saving still waits
  for the series, a switch cancels it; save again then.
- Aperio reads the single occurrences of a series on Microsoft 365 without a
  time zone for now. Read-only fields show their time zones as **No time zone
  of its own (this device's clock)**, and saving leaves them so.
- When you give an appointment a calendar that cannot store one of its time
  zones, a read-only field after the end time says so, and it saves only with
  another time zone or another calendar. The calendars of your iPhone keep no
  time zone of their own for the end; there an appointment saves only once
  start and end have the same time zone.
- Where your device cannot use a series' time zone (older Android versions do
  not know some names), its times are in UTC, and changed times or a changed
  repeat can be saved only once another time zone is chosen. If you already
  changed the start, put it back first, choose the time zone and change the
  start afterwards. A single appointment stays on its time zone; Aperio
  converts it itself.

## The same appointment in several calendars

One commitment often exists several times over: in the work calendar so
colleagues see it, copied into a private calendar because that is the one a
voice assistant reads out, and again in a colleague's calendar Aperio also
reads. To every provider those are unrelated events — Aperio can be told
otherwise.

Open an event's context menu (right-click, `Shift+F10`, or long-press on the
phone) and choose **Belongs together with…**. The dialog lists the other events
of that day; pick the twin and confirm with **Group**. The list reaches into
**switched-off calendars** as well — a colleague's calendar is often off
precisely because it is noisy, and that is where the third copy sits. Those
entries carry a "(calendar switched off)" note, so no event turns up out of
nowhere. The same dialog takes an
event back out (**Take this event out**) or drops the whole grouping
(**Dissolve group**). Its members are a **list**, and each one opens: you get
from the group straight into the editor of whichever copy you mean, and back
again. On an event that is already grouped the menu entry reads **Manage
grouping…**, so its name says there is something to manage.

Nothing reaches the provider. Grouping two events changes neither of them, and
ungrouping leaves both exactly as they were — the calendars keep their own
copies, Aperio just knows they are one appointment. The grouping travels
between your devices with everything else.

If the second copy is the obvious one — same name, same time, another calendar
— it is already picked when the dialog opens, with a line saying why. Confirming
is one keystroke; disagreeing is choosing something else. Aperio never groups
anything on its own: in an office full of "Team meeting" at 10:00 that would
declare two different meetings one appointment, and a wrong group hides a real
commitment behind a copy of something else.

If both events already belong to *different* groups, Aperio refuses rather than
guessing: merging two claims about what an appointment is would be a decision
you never asked for. Take one of them out first.

### What changes once events are grouped

**One row instead of four.** Every view shows the appointment once, and the row
says what it stands for: "one appointment with 2 others, in Work, Private". The
count is of the group, so a copy in a calendar you have switched off is counted
too — it matches what you know you keep.

You can see it too: a folded row carries a small mark — "3×" for the
appointment and its two other copies.

There is one exception, and it is deliberate: if the copies have drifted apart
— one was moved and the others were not — they are NOT folded. Each stays
visible and says so, with a highlighted mark ("3× ≠"). The group has stopped
being true, and that is the one thing you need to see.

**One edit instead of four.** After saving a change to a grouped event, Aperio
asks whether the other copies should follow, names each one it will write, and
names each one it may not. A colleague's calendar is read-only, and skipping it
quietly is how a group ends up meaning two different times. The copies are
named by their **calendar**: the title is the same on all of them — that is
what makes them a group. A copy that is somebody else's invitation, which its
provider only lets you reply to, stays as it is too, and Aperio names it.

On the phone the question is a system pop-up saying the same.

If a provider cannot be reached right now, the copies wait like any other
change, and Aperio says so. Each has its own entry under **Pending changes**.
What never waits does not wait here either, another time for a series with
changed or deleted occurrences, for example.

If everything goes as announced, Aperio only says briefly how many copies it
changed. If something goes wrong, you get a report: which copy was not changed,
and why; **Try the rest again** retries exactly those.
Half-carried is the one state you have to see. A copy whose series may now show
twice from the cut, or whose single copy may show twice on its day, is
different: its new part or its copy was created, or may have been when its
answer was lost, so it is not offered again, and a note names its calendar and
the day instead; check it there. When there are only such notes,
they are in the report, without **Try the rest again**.

On Exchange, carrying a change to a copy's whole series can make Exchange drop
that series' occurrences changed or deleted on their own, as in the editor.
Aperio then carries the change to every other copy first and asks once
afterwards, naming each such copy by its calendar and what it would lose:
**Carry over anyway** carries the change to them too, **Cancel** leaves them
as they are, and Aperio says so of each.

Only what the appointment IS travels: title, when, where, and the description.
Reminders stay with each copy — the private copy usually exists precisely
because it carries a reminder the work one does not. Colour, calendar and
attendees stay per copy for the same reason.

The question comes after the save, never before, so your own change is never at
stake and cancelling costs nothing.

**Series too, at every scope.** Change **this occurrence only** and each copy
gets the change at its own occurrence that stands for yours: the one at that
time, or the one near it where the copy meets at another hour. Where its
calendar keeps changed occurrences, that occurrence is changed inside its
series; elsewhere it is cut out of its series and a standalone event put in its
place. A copy that is a single appointment near that time is changed as that
single. A copy with no occurrence there (its series has none, or it is a single
on another day) is named once and left as it is.
A time zone you chose for this occurrence goes with it: the copy's occurrence
gets it where its calendar keeps an occurrence's own time zone inside the
series, and a single copy where its calendar can store it. A copy whose
occurrence is cut out of its series stays on its series' time zones, as does
one whose calendar keeps an occurrence on the series' time zone, and a single
copy whose calendar cannot store the time zone keeps its own; each gets the
other changes, and Aperio names it with the reason before you decide. If only
the time zone changed, such a copy stays as it is. If the occurrence got a time
of day and a copy cut out of its series, or a single copy, cannot take its time
zones, the copy gets its times on the time zone a new appointment gets in its
calendar, and Aperio names that time zone.
Choose **this and all following** and each copy's series
is split at the same point — the earlier occurrences stay untouched, the later
ones carry the change. A copy running to a different pattern (fortnightly
against weekly) is split at its OWN next occurrence, and a copy with nothing
before that point is changed as a whole instead of split. A copy with no
occurrence left from there on, or whose repeat cannot move with the new date or
time, is named once before you decide and left as it is. Every other copy is
changed this way even where nothing else of the change applies to it, so that
it stays with the appointment. Occurrences of a copy that were changed on their
own come along under the same conditions as in your own series; where they are
lost, Aperio names the copy and the number before you decide. An end time zone you changed on its own goes to
each copy's later occurrences, and so does a start time zone you chose: they
change to it from the point where the copy is split, as with the whole series,
and Aperio says by how many days they move where they do. If you give all-day
occurrences a time of day, the copies get their time zones along with the
times, as with the whole series (see above). A copy that cannot take the time
zones is named with the reason before you decide. A series copy then keeps its
times where you chose a start time zone or gave the occurrences a time of day,
and gets only the title, location and description; otherwise it gets the other
changes without the time zones. A copy that is a single appointment gets the
times you gave the occurrences; of a start time zone you chose, it gets only
the move you made yourself, with the other changes.

The dialog says which occurrences it is about. And where a scope creates NEW
entries, those are tied together afterwards — otherwise the appointment you had
just made one row would be four again from that point on.

**The meeting belongs to the appointment.** A meeting link hangs on exactly one
event, and which one is a coincidence of the moment it was attached. Inside a
group, **Join** appears on whichever copy you happen to be looking at.

**Copies are found again.** Event ids belong to the provider and change
underneath Aperio — a re-sync remints them, moving an event between calendars
remints it. A group remembers each member's name and start, so when an id stops
resolving the copy is looked for and the group repairs itself silently. If
nothing matching is there, nothing is changed: it may be a copy you deleted, and
dropping it on suspicion is not Aperio's call.

## Sending invitations yourself

When the calendar server invites people to an appointment, it writes the
invitation in your account's language, and no single appointment can change
that. When you send the invitation yourself, you write the mail in your
guests' language. The invitation travels as a file attached to the mail, and
each guest's mail program shows the buttons to accept and decline in their
own language.

**The choice.** In the editor of an appointment with attendees, the
**Invitation** field asks who invites: the calendar server ("Invitation by
iCloud", by Google, Exchange …) or you ("Send the invitation myself"). It
starts with what you last chose in that calendar. The choice is offered in
iCloud and other CalDAV calendars whose server sends invitations, in
Exchange and Google. In local calendars, and on CalDAV servers that send no
invitations, there is nothing to choose: you invite to every appointment with
attendees yourself, and Aperio offers to send it after you save. Microsoft
365 always sends invitations itself, so it does not offer the choice. An
appointment the calendar server has already invited people to can be
switched. In iCloud and other CalDAV calendars Aperio asks first, because the
server sends the guests a cancellation when you switch, and your invitation
then invites them again; Exchange and Google switch silently, without the
guests getting anything.

**Sending.** After you create the appointment, Aperio asks: "Send the
invitation to “…” to 3 attendees now?" The **Reply to** field names the
address the guests reply to. It starts with what you set for the calendar
under **Reply to (invitations sent as a file)** (on the desktop in Settings,
Calendars, on the phone in the calendar editor), otherwise the account's
address. A local calendar has none, and often neither does a CalDAV account
whose server sends no invitations, or an Exchange account that signs in with
a user name instead of an address (DOMAIN\user); there the field stays empty
until you set one. Clear the field or type the start of an address, and Aperio offers
matching known addresses: on the desktop with the arrow keys from the field,
on the phone below the field. **Send** opens a new mail in your mail program to the guests, with the
title as the subject and the invitation attached; you write the text
yourself. With **Later**, you send it afterwards with the **Send
invitation…** button in the editor. If you have changed something there,
Aperio tells you to save first. On Windows the default mail program takes the
mail (Outlook, eM Client and others). If no mail program takes it, and for
now always on macOS and Linux, Aperio saves the file and says where it is;
attach it to a mail yourself. On the phone, Aperio opens the system's mail
composer, or the share menu when no mail account is set up.

**Changing and deleting.** When you change the time, place, title,
description, repeat rule or attendees, Aperio offers to send an **update**
after you save; your guests' calendars replace the old version with it.
Anyone no longer invited gets a cancellation of their own. When you delete the
appointment, Aperio asks: "“…” is deleted. Send the 3 attendees a
cancellation?" When you skip a single occurrence of a series, Aperio offers
the cancellation of that occurrence alone, to its guests; their calendars
then take out just that appointment. Aperio does not offer anything yet
in two cases: when "this and all following" splits the series, and when you
move an appointment by dragging it. Send it with **Send invitation…** in the
editor then.

When you invite a guest to a single occurrence only, they get a mail of their
own with just that occurrence, as the series' invitation would put every
appointment of the series into their calendar. Aperio asks before it sends,
for example "Also an invitation of their own to Bo, for the appointment on
December 8, 2026 at 10:00 AM only." After the mail to the series' guests it
opens the one to them. Each occurrence gets one mail, shared by its guests; someone invited
to two occurrences gets two. Afterwards Aperio says what became of each
mail. On the phone, an alert before each of these mails says whom it goes to
and, for a single occurrence, which appointment; you open it or skip it.

When you take a guest of the series off a single occurrence, they first get
the cancellation of that appointment, and with the update their own version
of the series, in which that appointment is missing. So no later update
brings it back either. Aperio names it beforehand, for example "Ana
gets their own version of the series, without the appointment on
December 21, 2026 at 10:00 AM". When you delete the series or "this and all
following", guests of single occurrences only get their cancellation in the
same send; if those occurrences cannot be read beforehand, Aperio says so.

**Replies.** Guests reply by mail to the address under **Reply to**, with a
reply file attached. Open it in Aperio like any calendar file (see
"Importing appointments from a file" below). Aperio enters each answer at the
appointment and says so: "Acceptance from Lea entered: Jour fixe." In iCloud
and other CalDAV calendars the answer is then kept by the calendar server. For
Exchange, Google and local calendars Aperio keeps it itself and syncs it with
your other devices. The appointment's editor lists them under **Guests'
answers**, each guest with their answer.

What counts is the answer a guest gave last, not the one you opened last: an
answer to a newer version of the invitation counts over one to an older
version, and for the same version the one written later. An answer for the
whole series counts for each occurrence too; a later one for a single
occurrence stands beside it. If you open an older
answer after a newer one, Aperio says: "… has already sent a newer reply to
…. This older one was not entered." If someone who is not invited answers, or
answers from another address, or Aperio cannot find the appointment in the
calendars it has loaded, it says so too and changes nothing. If the calendar
server does not take an answer, Aperio says why in words, for example that the
provider is busy right now and to try again later. If only the connection broke
off, the answer may have arrived all the same; the appointment then shows what
the server entered. Either way you can simply open the file again later. For an appointment the calendar
server invited people to, the server enters the answers itself.

## Importing appointments from a file

An appointment someone sent you as a `.ics` file — an invitation from Outlook,
Teams or Google, an export from another calendar — comes into Aperio from the
toolbar's **Import …** (or `Ctrl+O`), or by dropping the file onto the window.
On the desktop, Aperio registers for no file type; it imports only while it runs. On
the phone, **Import appointments …** in the calendar list (next to **New
calendar**) opens the file picker; a `.ics` file can also be shared to Aperio
or opened in it from another app (Mail, Files), where Aperio is offered
without becoming the default. In the list of several, each row is a
checkbox; **Edit …** is one of its actions (on iOS in the rotor).

- **One appointment** opens the editor, filled in from the file: its day and
  time, its place and description, its reminders, a series with the
  occurrences it skips. The **Calendar** field is where it goes; nothing is
  written until you press **Create**.
- **Several** open a list. Each one can be opened in the editor, or every
  checked one written to one calendar at once. Reminders from the file that
  the chosen calendar does not keep are named before the import, in the same
  question as the other reasons.
- **A time zone the calendar cannot store** — one missing from its list, or
  an end on another time zone where the calendar keeps one per appointment —
  leaves its row unchecked, and the row says why, as does a note under the
  calendar. The rest is imported; the list then stays open and names those
  it left out, except any you had unchecked yourself or that the calendar
  already holds. Pick another calendar, which judges the list again, or open
  that appointment with **Edit …** and change its time zone there.
- **An appointment the calendar already holds** — the same one, imported
  before or sent twice — is found by the identity the file gives it, in a
  local, iCloud or other CalDAV, or Exchange calendar. The list names it and
  leaves it unchecked; checked again, it is imported as a copy. The list and
  the editor ask first whether to create it anyway; yes makes a copy. Aperio
  asks the calendar you picked, and asks again when you pick another. Google
  (except an invitation it keeps in your primary calendar), Microsoft 365 and
  the phone's own calendars keep no such identity: nothing is recognised
  there, and what is there already would come in again, so the list and the
  editor ask before creating in such a calendar. A changed occurrence of a
  series, imported as its own appointment, has no identity; it is recognised
  nowhere and comes in again on a second import, without a question.
- **What the file holds besides appointments** — tasks, notes, a
  cancellation, a counter-proposal to an invitation, a reply that gives no
  answer — is named and left out. An acceptance, a decline or a tentative
  answer is entered at the appointment when you sent the invitation yourself
  (see "Sending invitations yourself"); otherwise Aperio says why not and
  changes nothing.
- **A changed occurrence of a series** becomes an appointment of its own, and
  the series skips the slot it took.
- **An invitation someone else organizes** stays theirs in a calendar that
  can keep it without telling anyone: its organizer and attendees stay, nobody
  is notified, and the editor shows it as you received it — title, time,
  place, description and attendees as sent; the calendar, the reminders and
  the colour are yours to choose. Local, iCloud and other CalDAV calendars
  keep invitations so, and Exchange too: there your answer then reads
  “tentative”, without anyone being told, and you can accept or decline as
  with any invitation. In an Exchange calendar other than your main one,
  Exchange first puts it in the main calendar, and Aperio then moves it to
  the one you picked. Google keeps them in your primary calendar, not in
  your other Google calendars. In a calendar that cannot, it becomes your own
  appointment, without attendees; the editor and the list then ask first
  whether to create it like that.
- **A meeting you organize yourself** comes in as a new appointment, with
  its attendees, as if you had just made it. iCloud and other CalDAV
  calendars write attendees only along with their invitations, so the list,
  which tells nobody, brings such a meeting there without them. In the editor
  they stay, and are invited.
- **When not every one arrives**, the list says how many did, and names each
  one that did not with its reason; a busy provider's ends with “try again
  later”, and those stay checked. One that may not have arrived whole — a
  series Aperio could neither finish nor remove again, an invitation Exchange
  kept but did not finish, or one whose answer was lost — is marked “maybe not
  imported whole” and not offered again, from the list or from its editor:
  importing it once more could make it twice. Check it in the calendar. A
  series whose skipped occurrences could not all be removed, and that Aperio
  therefore removed again, reads “not imported” with its reason, and can be
  imported again.
  A series a calendar writes in steps shows the “please wait” dialog meanwhile.

Times keep their zone, including the Windows zone names Outlook writes. A
zone only the file itself defines (Outlook's "Customized Time Zone") comes in
under the name of a zone that runs the same clock, your own zone first where
it does, so a series in it repeats correctly after a clock change too. Where
no named time zone runs that clock, the series still repeats in UTC.

## Changes that have not arrived yet

If the provider takes nothing at the moment, because it is busy, there is no
connection or it wants you to sign in again, your change to an event stays on
this device, and Aperio sends it by itself as soon as it can. This goes for a
new event, for a single event, for a whole series and for one occurrence of it,
and for deleting them too. The event shows your change at once. Until it
arrives, every view and the search say what is pending, such as “not sent yet”
or “being deleted”, and the editor says it in a sentence. If you save an event
that is being deleted, it stays. If you change one occurrence of a series that
is being deleted, the whole series stays.

Under **Settings → Pending changes** you see what it is waiting for, and you can
try it now or discard it. It is the same list as for tasks, described in
[chapter 04](/guides/tutorial/04-tasks/). One occurrence of a series has its day
beside its name there. If somebody else changed the same thing meanwhile, Aperio
asks there which one should count. It also asks if the event has attendees by
then: your change might send them mail.

**If attendees get mail about it**, a pending change does not go out by itself.
As soon as the provider can be reached again, Aperio asks you in this list, and
only **Send now** or **Delete now** sends it. The same goes for deleting an
invitation where the organizer hears that you decline. A change you saved with
**Notify attendees** switched off goes out without a question.

A **new event** that waits is in its calendar at once, with its private
reminders, its colour and its group. You can change it, choose another calendar
for it in the editor and delete it; if you delete it before it was sent, nothing
goes out. A single occurrence of a new series can be changed or deleted only
once the series has arrived, the whole series at any time. If the provider gave
no clear answer when the event was created, Aperio looks there, so that it does
not come into being twice. If the provider turns the event down, it is only in
the list of pending changes. If the event has attendees, the invitation goes out
only with **Send now**. It gets a notification sound of its own only once it has
arrived.

**If an occurrence of a series becomes an event of its own**, because you move it
to another calendar or its calendar cannot keep a single change within the
series, the new event is there at once, and the old one is hidden. At the
provider, Aperio deletes the old one only once the new one has arrived. In the
list this is one entry: if you discard it, the old event is back. If you delete
the new event, the old one goes with it. If the provider turns the new one down,
you see the old one again. If somebody else changed the old event or its series
meanwhile, Aperio asks you before it deletes it.

**If you move a whole event or a whole series to another calendar**, it is there
at once, with its group, its reminders, its color and its meeting. Aperio hides
it in the old calendar on this device; other devices show it there until the
move has arrived. In the list this is one entry, which names both calendars. If
you discard it, everything is back in the old calendar. If the provider turns it
down, you see the event in the old calendar again; its group and its meeting
stay with the new one until you discard the entry. If somebody else changed the event in the old calendar meanwhile, that
goes along. If you both changed the same thing, your version counts in the new
calendar, and Aperio asks you before it deletes the event in the old one.

Aperio reads a series once more before it goes out, and takes along what changed
in single occurrences meanwhile. Where that is not possible, it asks you first
and says how many there are: if the new calendar cannot keep changed occurrences
in a series, or if you gave the series another time while moving it. It also
asks if somebody changed the time or the repeat of the whole series, or if it
has disappeared from the old calendar.

**If you delete this and all following events of a series**, they disappear from
the calendar, the search and the reminders at once, those you had changed one by
one included. If you discard the pending change, they are back. If somebody else
changed the series meanwhile, Aperio asks you first: what lies behind the new
end is deleted at the provider, after all. If somebody changed how the series
repeats, and single events of it are changed or deleted, Aperio deletes nothing.
The series is then shown whole again, and Aperio tells you that your change no
longer fits.

While this deletion is pending, you can change everything else about the
series. Only a new time or repeat does not wait beside it: Aperio then sends
the deletion first and saves after that. If that is not possible right now,
nothing changes, and Aperio tells you. It is the same if a new time or repeat
is pending and you then delete this and all following events.

**A new series in which you have already changed or deleted single events** is
created in several steps by some providers. If the connection breaks in between,
only a part of it is there, and Aperio goes on with it later. If you discard the
entry in that state, Aperio asks you whether it should delete that part at the
provider again or whether it stays as it is. If it is deleted, guests get a
cancellation.

**If you change this and all following events of a series**, both parts are in the
calendar at once: the old series up to this event, and the new one from it on.
In the list this is one entry. Aperio creates the new series first and then ends
the old one, so nothing is ever missing, even if the connection breaks in
between. If you discard the entry before it has gone out, or the provider turns
the new series away, the old one is whole again.

If the old series cannot be ended, Aperio deletes the new one again and tells you
the reason. If attendees know of it already, Aperio asks you first whether both
series are to stay. It asks that as well if you discard the entry after the new
series has arrived, and always if the new series is in a calendar on this
device. If the old series has disappeared at the provider meanwhile, the new one
simply stays. As long as it is not clear whether the end of the old series has
arrived, you cannot discard the entry: Aperio looks at the provider first.

If somebody else has changed or deleted single events of the series meanwhile,
the new series takes that along. If its calendar cannot keep changed events in a
series, Aperio asks you first and says how many there are. It also asks if the
new series has been created already and only the end of the old one is missing,
if somebody has changed the time or repeat of the whole series, or if the series
has disappeared.

Until it is split, the old series takes no other time or repeat. You can move or
split either series again only after that. Everything else about both can be
changed. If you delete the old series before the new one has arrived, that waits
too; if the provider turns the new one away, the old one stays whole. If you
delete the new one instead, the old one still ends where you split it. A series
cannot be split while a new time or repeat of it is still pending, or an event
you took out of it.

If you have paused the account of the old or of the new series, both wait until
you resume it.

**A new series with deleted or changed occurrences**, one you duplicated for
example, waits together with them. Exchange, Google and Microsoft 365 create it
as a whole first, and Aperio then deletes the single occurrences, or changes
them at Exchange and Google; Microsoft 365 does not take changed ones over. If
that is interrupted, because the connection breaks or Aperio is closed, the
series stays pending. Aperio shows it the way it will be, does not create it a
second time, and finishes it later. If it still cannot be finished after about
an hour of trying, Aperio tells you, and you decide in the list.

**Your response to an invitation** waits too, as an entry of its own beside your
other changes to the event. As it goes to the organizer, Aperio asks you here as
well before it sends it. If you answer differently before that, only your last
response counts. If the event was moved or cancelled meanwhile, Aperio says so
with the question.

These do not wait. Aperio says at once that they did not work:

- an invitation or an event from a file;
- an event whose invitations you send yourself;
- another time or repeat for a series that has changed or deleted occurrences;
- moving an event out of one of your phone's own calendars;
- moving a series whose provider cannot be reached, if you move it to a calendar
  on this device or Aperio does not know it yet;
- moving a series on to a calendar on this device while its last move is still
  pending;
- moving one occurrence of a series that is only on this device to a calendar at
  a provider;
- "This and all following" for a series that is only on this device or in one of
  your phone's own calendars, if the new part is to go to a provider's calendar;
- copying a series that Aperio does not have completely, usually one from Google,
  while its provider cannot be reached.

If something is already pending for the same event or its series, Aperio sends
that first. If it does not arrive, the new change is not sent either, and Aperio
says so.

## Time steps

Under **Settings → General**, **Time steps** decides how far one press of the
arrow keys moves a time field: 1, 5, 10, 15 or 30 minutes (15 by default). A
time that does not sit on that grid keeps stepping minute by minute, so nothing
you already saved becomes unsavable, and typing an exact time always works.

On the phone the same setting works differently, because the platform gives no
choice: the native picker's wheel always moves a minute at a time. There, the
setting decides which minutes the **Minutes** button beside a time field
offers — one tap instead of thirty swipes to reach half past.

## Signatures

A signature is a named block of text that goes at the **end** of a description
— a room's join details, a standing note, a department's dial-in. Under
**Settings → Signatures** — on the phone via **Signatures** in Settings — you
write them. WHICH one a calendar carries is set on the calendar itself, beside
its default reminders, and a calendar that has one puts it on **new
appointments by itself**: no press at all in the ordinary case. An
appointment imported from a file gets none by itself: it keeps the
description it came with. On your own appointment from a file, the
**Signature** button still adds one.

The binding is a default, not a restriction. Every signature stays pickable in
the editor whichever calendar the appointment is on, and the **Signature**
button beside the description is there for those exceptions — including taking
one back out. Change the calendar and the block is swapped for the new
calendar's; text you wrote yourself, or a block you deleted, is left alone.

Inserting is repeatable: a second press replaces the block rather than adding
another, and switching to a different signature swaps it. The text you wrote
above it is never touched — a signature is an addition at the end, not a
rewrite. It is separated by a line containing `-- `, the same marker mail
clients use, which is also how Aperio finds its own block again.

**Plain text only, and that is not a limitation we chose.** A sent invitation
travels as iCalendar, whose description field is defined as plain text — HTML
put there arrives as visible tags in every client that renders it literally.
Put a link on a line of its own and virtually every client will make it
clickable, which is all the formatting an invitation needs.

## Summary

You can create, edit, move, delete and repeat events. Next we'll handle
tasks.
