---
title: "Troubleshooting & Logs"
---

When something misbehaves, Aperio's logs are the fastest way to find out why.
Aperio keeps a rolling log file on your device — even in normal (release)
builds — so you can export it and send it along with a bug report.

## The Logs settings

Open **Settings → Logs** (German: *Protokolle*). There you can:

- **Set the detail level.** *Normal* is the default and right for everyday
  use. Switch to *Debug* or *Trace* only while you reproduce a problem — they
  record much more, which makes the log noisier. The choice is remembered on
  this device and is **not** synced to your other devices.
- **View the recent log** — the latest lines of the current log file, with a
  **Refresh** button.
- **Export the log to a file** — pick where to save it, then attach it to your
  report.
- **Copy the log to the clipboard** — handy for pasting into an issue or chat.
- **Clear logs** — removes the stored log files (the current session keeps
  logging).
- **Send logs** — opens the feedback form with the logs attached (see
  [Sending feedback](#sending-feedback)).

## Privacy

The export is meant to be shared, so **Remove personal data** is on by
default: it replaces e-mail addresses and access tokens with placeholders
before the log leaves your device. Aperio never logs your passwords, sync
passphrase, or account tokens in the first place — those live only in your
operating system's keychain. Leave the redaction option on unless support
explicitly asks for an unredacted log.

## Where the logs live

The log files are stored under your data directory, in a `logs/` folder
(`aperio.log.<date>`). Settings → Logs shows the exact path with a **Copy
path** button. Files older than 14 days are removed automatically.

## An account stops updating

If a connected account can no longer be refreshed — most commonly because its
password or app password was changed or revoked — Aperio keeps showing the
last data it has and warns you instead of failing silently:

- **Desktop:** the account in the sidebar carries a warning, and a polite
  screen-reader announcement points you at **Settings → Accounts**. There the
  affected account lists each failing calendar or list, the provider's error,
  and when the last successful update happened. If the errors look like a
  login problem, a **Re-enter password** button opens the reconnect flow
  directly.
- **Mobile:** the sync button in the header turns into a warning (its label
  says some accounts are not updating), the details are on the **Sync**
  screen, and the affected account on the accounts screen gets a
  **Reconnect** button to re-enter the password or redo the provider sign-in.

The sentence that ends a refresh names what it could not update: "External
data updated, except: Work and Home." (on the phone after every refresh, on
the desktop after one you started). If the refresh could not read anything at
all, it says that nothing could be updated, and the warning with its cause
follows; a first network hiccup that is not confirmed yet only says that the
refresh ended. The accounts it names are not announced a second time, unless their
cause grows more severe, and their warnings appear together with the
sentence.

When the operating system withholds an account's data — the phone's own
calendars without access — the account shows one line instead of one row per
calendar ("Aperio may not read the calendars"), and on the phone a button that
opens the accounts, where **Allow access…** is. A withheld grant comes before
a login problem, a login problem before a busy provider, and a busy provider
before anything else, wherever Aperio names only one of them. An account that
is already failing is announced again only when its cause grows more severe.

When the provider is busy — it turns requests away because many arrived in a
short time — the warning says so, and that you need do nothing: Aperio
tries again by itself, on the phone the next time it updates, for instance
when you open the app again. Its rows say "The provider is
busy." While it is busy, the views stop asking the provider for what they
already show; a week or month that was never loaded, or a list that never
loaded, is still asked for, once.

When the provider says how long to wait, Aperio asks nothing of the account by
itself until then, for an hour at most: not when it updates automatically and
not in the views, not even for a week or list that was never loaded. Only
where a quota is used up and the provider says when it is filled again does
Aperio wait until then, even if that is hours away. Reminders
then ring from what Aperio read last, and they do so too when an account
cannot be reached at all (no network, a server error). Who you are in a task
list (for the tasks assigned to you) and your address at an account Aperio
keeps on the device. While an account waits, Aperio takes what it kept; where
it kept nothing yet, the views wait, and only what you open or press asks who
you are: the task editor, and checking off a task or setting its status
yourself, wherever you do it, while **Assign shared-list tasks to me** is on;
**Mark all done** in the day start and moving a task back to the backlog do
not assign you, so they do not ask; adding or deleting a subtask that changes
its parent's status asks too. Without a network it takes what it knew last; editing an account forgets both. An update you start, **Sync
contacts now** and a change to an account still ask, on the phone also
granting access to the device's calendars, for the device's own accounts. So
does anything you open or look up yourself, such as availability, a list's
members or a meeting; when you send an invitation as a file or set a
calendar's reply address, Aperio asks that calendar for its address; for the
suggested reply addresses it takes the kept one of a waiting account and asks
only where it kept none. If a sync or a save succeeds meanwhile, the wait is
over for that kind of data, and one for the whole account too; a lookup such
as availability does not end it. An automatic update that waits like this
counts like one that met the busy provider.

A brief, one-off connection hiccup does not raise the warning: a network
failure or a busy provider is only shown once it recurs in a second automatic
update at least a minute after the first, so a cold start on a not-yet-ready
network never flashes a false alarm, and the two or three updates that
opening the phone starts count once. A busy provider the views meet when they
ask on their own does not count; any other failure of theirs counts each time
it happens. A login problem — which never fixes itself — shows straight away,
and a refresh you start, or the change of an account, reports its result at
once for the accounts concerned, also in the first seconds after the app
starts. The warning clears by itself as soon as an update succeeds again.

## This device stops updating after a move to a new phone

Moving to a new iPhone brings Aperio's data along, the **This device**
account included, but not the permission to read the phone's own calendars
and reminders: iOS asks for that on each phone anew. Until it is given,
Aperio keeps showing what it last read, and the account does not update.

When the account exists and iOS has never asked on this phone, Aperio asks at
start, once the app is unlocked and the first screen has loaded. Allow full
access to the calendars and to the reminders; Aperio then updates the account
straight away and says so.

While access is missing, **This device** under Settings → Accounts carries a
badge that names what is missing (**No access**, **Calendars without access**
or **Reminders without access**) and the action **Allow access…**. If iOS has
not asked yet, it asks now. If you declined, iOS does not ask again: the
action then says what is missing and opens Aperio's page in the Settings app.
Set **Calendars** and **Reminders** to **Full Access** there (up to iOS 16:
turn them on). "Add events only" is not enough: Aperio has to read your
calendars. When you come back to Aperio, it updates the account and says so,
or says what access is still missing. If a restriction such as Screen Time
forbids access, Aperio says that too; only that restriction can change it.

On Android the same holds for the calendars. When the account exists and
Aperio has never asked on this phone — a new phone included — it asks once at
start. After that the action asks while Android still asks, and otherwise
leads to Aperio's permissions in the Android settings.

There is one **This device** account per phone. Choosing **This device**
again under Add account does not add a second one: while access is missing it
leads to the same **Allow access…**, and otherwise it says the account is
already added and moves to it. If **This device** shows twice (added twice by
an older version), every device calendar appears twice; delete one of the
two.

## Reminders don't appear on Windows

Windows shows notifications only from programs that have an entry in the
Start menu. Aperio runs without an installer and creates that entry only when
you ask. Until then Windows stores every reminder and shows none: no banner,
and nothing in the notification center.

What you can do: open **Settings, General, Windows notifications** and choose
**Set up notifications**. The next reminder appears; Aperio does not need a
restart. The same button is in the hint **Reminders are not showing**, which
Aperio opens once per start when a reminder came due while Windows would hide
it.

The section says where the entry stands:

- **Not set up.** There is no entry. Set it up.
- **Set up.** Windows can show the reminders. If they still do not appear,
  check Windows itself (below).
- **Not set up, although an entry named Aperio exists.** That entry was not
  made for notifications, for example one you made yourself. **Set up
  notifications** asks whether Aperio should replace it, and replaces it only
  after your yes. **Remove Start menu entry** never touches it.
- **Set up for another copy of Aperio**, with the path of that copy. This
  happens after you moved Aperio's folder or started another copy. At the
  next start Aperio points the entry at itself; **Set up notifications** does
  it now.
- **A development build.** Started from a build folder, it shows its
  notifications as Windows PowerShell. There is nothing to set up.
- **Aperio could not check the Start menu entry**, with the error. Open the
  section again later. If the message stays, send the log with your report
  (see below).

If the entry is set up and reminders still do not appear, check Windows:

- In **Windows Settings, System, Notifications**, notifications must be on,
  and **Aperio** must not be switched off in the list of apps.
- **Do not disturb** holds back banners. The notifications then wait in the
  notification center.

The **Reminders overview** (`Ctrl+Shift+R`) cannot tell you whether a
notification was shown. It lists the reminders coming up, computed from your
events and tasks. It is not a record of the notifications Windows delivered.

If only the reminders of one calendar are missing, check whether you have
hidden it on this device: then it does not remind you here.

## Reminders don't appear on the phone

The phone shows Aperio's reminders only if you allow it. The app asks on
first use; if you declined, the phone drops every reminder without a word.

Under **Settings, General, Notification sounds** a line says where the
permission stands:

- **Allowed.** The phone shows the reminders; how they appear is up to its
  system settings.
- **Not allowed yet.** The button **Allow notifications** asks the phone. If
  you allow it, Aperio schedules your reminders right away.
- **Not allowed, and only the system settings can allow it.** The button
  **Open system settings** opens Aperio's page there.
- **Aperio could not check** whether it may show notifications. The button
  then also opens the system settings.

The line is read again when you open the screen and when you come back to
the app, so a change made in the system settings shows on the way back.

## A task's time shifted, once

Tasks with a **time of day** on a **CalDAV** account (iCloud Reminders,
Nextcloud, Radicale, Tasks.org) used to be stored by Aperio as a UTC time, even
though the time is a local wall clock. Aperio never noticed, because it made the
same mistake in reverse when reading — but in every other program the task sat
at the wrong hour, off by your time-zone offset.

From this version the time is written as what it is. Tasks that **Aperio itself**
created with a time therefore shift **once**, by exactly that offset — a 09:00
task reads as 11:00 in central Europe. Correct it once and it stays put. Tasks
created in another program were wrong before and are right now.

One more thing is fixed with it: a task whose time carries a **time zone** (how
Thunderbird, Tasks.org and Nextcloud write it) did not merely lose its time here,
it lost its **whole day** and sat undated in the backlog.

## A recurring appointment is an hour off after the clocks change

Saving a recurring appointment in Aperio's editor used to drop its time zone.
That affected every series with a time zone that was edited as a whole in
Aperio since June 2026, including series created elsewhere, for example on an
iPhone, in Outlook or in Google Calendar, and on local calendars as much as on
iCloud, Google, Microsoft 365 or Exchange. An appointment turned into a series
in the editor got no time zone at all.

Without its zone, a series keeps its time in UTC. After the clocks change it
shows an hour early or late, here and in every other program that reads the
calendar. In the calendar views you can see it already when you look past the
next change.

From this version the editor keeps the zone, and an appointment that becomes a
series gets your device's time zone. If your device reports UTC, or a time zone
Aperio does not know, the series gets no time zone.

A series whose time zone is UTC under another name, such as "Etc/UTC" or "GMT",
counts as a series without a time zone; its times do not change. So does a time
zone Aperio does not know, such as the name of a Windows time zone or a bare
offset such as "+05:30". A series stored with such an offset now repeats in
UTC, and near midnight its appointments can fall on other days than before. All
of these series repeat in UTC, in the views and in the reminders alike, and are
an hour off after the clocks change, as described above.

A series that has already lost its zone is not changed on its own: to Aperio it
looks the same as a series that is meant to run in UTC. To fix an affected
series, open the whole series and choose the time zone it had under **Start
time zone**. If Aperio then asks **Which weekday should apply?**, take the days
as the rule says, where the rule names the days the series was meant for. An
appointment you had deleted before the time zone was lost is deleted again
afterwards.

## An Exchange appointment moved after it became a series

If you turned an appointment on an Exchange account into a series in Aperio,
or gave an all-day Exchange series a time of day, the appointment usually
moved by an hour or two afterwards, and near midnight to another day. An appointment created in Aperio
for Monday at 00:30, for example, then stood on Sundays at 23:30.

When its time zone changes, Exchange keeps the stored time of day and reads it
in the new zone. From this version Aperio sends the time zone first and the
start and end after it, so the appointment stays where it was. When an all-day
series gets a time of day, Aperio sends the start and end before and after the
time zone and the repeat last: Exchange refuses the time zone first for a
daily series, and without the repeat the series would start a day later.

What you can do: move a series that has already moved back to its place once,
by hand.

## Aperio asks whether occurrences of a series may be lost

When you save an Exchange series, Aperio sometimes asks "Occurrences will be
lost", with a sentence such as: ""Team meeting": This change writes the series'
start and end again. Exchange then drops one occurrence that was changed on its
own: it takes the series' details again. Save anyway?"

Exchange drops every occurrence of a series that was changed or deleted on its
own as soon as the time of its start, how long it lasts or its repeat pattern
changes: when you move the series to another time or another day, change how
long it lasts, make it all-day, give it another time zone, or choose other
weekdays, another interval or another frequency (daily instead of weekly). The
title, the place and the reminder change nothing about that, and neither, as a
rule, do the number of appointments and when the series ends; then Aperio does
not ask. Only on a series whose time zone Aperio writes again with its repeat
(see below) do they bring the question too.

Another time zone for the end of the appointments alone, as for a flight,
changes nothing about that either: the appointments stay at the same times,
and Exchange keeps the occurrences, so Aperio does not ask. Only where
Exchange has so far stored the start or the end without a time zone, or in one
Aperio cannot write back the same way (such as a custom time zone from another
program), does it still ask.

Deleted occurrences Aperio deletes again itself after saving, where they now
stand. Only when you change the pattern and the time or the day together, or
when Aperio cannot read the series' time zone, can it not tell where they stand;
then the question counts them too. Occurrences changed on their own are lost:
they take the series' details again.

What you can do: "Cancel" leaves the series as it is, and your change stays in
the editor. "Save anyway" saves it. If a deleted occurrence could not be deleted
again afterwards, Aperio names its day; then delete it on its own. If Exchange
was only busy, too slow or out of reach, Aperio says so, hides the occurrence and
deletes it again later. Until then the deletion stands under
[Pending changes](/guides/tutorial/03-events/#changes-that-have-not-arrived-yet).
There is nothing for you to do then, unless the guests were told of the save:
Aperio asks you there before it deletes, because they hear of that too.

When you choose another time zone under **Start time zone**, the question
comes on saving as well, where something would be lost. Without your choice,
Aperio asks about another time zone only when the series' time zone was
changed elsewhere since Aperio last read it, or when Exchange stores the
series' end in a time zone Aperio cannot write back the same way (such as a
custom time zone from another program). In the first case, open the series
again once Aperio has refreshed the calendar. On such a series, if something would be
lost — occurrences changed on their own, or deleted ones Aperio cannot place —,
the question comes whenever you change its repeat, even only the number of
appointments or the end; changing or deleting it from a later appointment on is
then refused with the sentence instead (below). Otherwise Aperio saves and
deletes the deleted ones again.

If you drag a series with the mouse and choose "Whole series", Aperio asks the
same question afterwards, in a dialog of its own; "Save anyway" moves the
series, "Cancel" leaves it where it was. If you carry a change to copies in
other calendars, Aperio first carries it to all the other copies, then asks
once about the copies whose series would lose occurrences, each named by its
calendar: "Carry over anyway" carries the change to them too, "Cancel" leaves
them among the copies not changed.

Changing or deleting a series from one of its appointments on only shortens the
old series, and that keeps its changed and deleted occurrences. Where Aperio
would write the time zone again with it (see above) and something would be
lost, the series is not shortened: Aperio does not ask there, it says the
sentence and changes nothing. Do that in Outlook then. Nor is a series with a
time of day shortened when Exchange stores it in a time zone Aperio cannot read
(see the next section). Changed from its first appointment on, the whole series
is written again, and Aperio asks as in the editor.

If Aperio cannot read a series' current state from the server, it does not
change it, because it would not know what would be lost. Aperio then says:
"Aperio could not read this appointment's current state from the server, so it
did not change it. Try again in a moment."

## Exchange stores an appointment in a time zone Aperio cannot read

Aperio then says: "Exchange stores this appointment in a time zone Aperio
cannot read, so its day cannot be changed here; its title and the rest can.
Nothing was changed."

Exchange places an all-day appointment on the midnights of the time zone it
stores it in. So that the appointment stays one day long, Aperio writes a new
day as midnight in exactly that time zone. Usually Aperio knows it: a Windows
time zone such as "W. Europe Standard Time" or a name such as "Europe/Berlin".
A custom time zone, such as "Customized Time Zone" on appointments from other
programs, Aperio can read when Exchange sends its rules along. When Exchange
sends only a name Aperio does not know, without its rules, Aperio does not
guess: the appointment would otherwise stretch over two days in Outlook.

A series with a time of day in such a custom time zone repeats in Aperio on
the time zone that runs exactly the same clock. If your device's own time
zone runs that clock, it is that one: a series on Central European time shows
the time zone Berlin on a device in Berlin and the time zone Paris on one in
Paris, at the same times. When you save the series, it keeps its own time
zone in Exchange as long as the clock stays the same. The series repeats in
UTC, an hour off after a clock change, only when Exchange sends the custom
time zone without its rules, or when no named time zone runs its clock.

What you can do: change the day in Outlook. Everything else, such as the
title, the place or the reminder, you can still change in Aperio, as long as
you do not move the day with it.

The same sentence comes when you change or delete a series with a time of day
from one of its appointments on, and Exchange stores it in such a time zone.
Exchange counts the day a shortened series ends on in that time zone, so
Aperio could not tell which day to end it on, and changes nothing. Change or
delete that series from the appointment on in Outlook. Its title, place and
reminder you can still change in Aperio.

A similar message is: "Aperio could not read this appointment's current state
from the server, so it did not change it." To know the time zone,
Aperio reads the appointment from the server before saving. When that fails,
for instance because the server is not answering right now, Aperio sends
nothing. Try again in a moment.

## An appointment shows the time zone UTC after saving in Aperio

Until this version, when you saved an appointment with a time of day that was
not a series, Aperio wrote it without its time zone to iCloud and other CalDAV
calendars, to Google and to Microsoft 365. Its time stayed right, but Outlook,
Google Calendar, Apple's Calendar and your guests' calendars showed UTC as its
time zone from then on. Copying an appointment, moving it to another calendar
or importing it lost the time zone as well.

Now Aperio keeps an appointment's time zone when you save, move, copy or
import it, at its start and at its end, so a flight keeps both. A new
appointment gets your device's time zone where its calendar can store it, in
the editor, with **Quick add event** and with Siri alike. All-day
appointments have none. Some calendars keep less:

- **iCloud, other CalDAV calendars and Google** also keep the time zone of an
  occurrence of a series that you changed on its own. An occurrence you change
  for the first time takes the series' time zone.
- **Exchange**: an occurrence of a series changed on its own always has the
  series' time zone there; Exchange cannot keep one of its own for it. An
  occurrence that Aperio turns into an appointment of its own takes the
  series' time zone as well: when you change an occurrence for the first time,
  move a changed one onto or past another occurrence of its series, or make it
  reach into the next one.
- **Microsoft 365**: Aperio reads series there only as single occurrences.
  Every occurrence of a series still goes out in UTC, at the right time, until
  Aperio reads Microsoft 365 series. An appointment that is not a series and
  starts or ends in the hour the clock shows twice when it is set back goes
  out in UTC as well, at the right time, and the log notes it.
- **iPhone**: a calendar on the iPhone keeps one time zone per appointment.
  Aperio saves, copies, moves or imports an appointment there only once
  start and end have the same time zone.
- **Android**: see the next section.
- The editor saves an appointment only with time zones its calendar can
  store, and Aperio does not copy or move an appointment into a calendar that
  cannot store its time zone. The dialog **Move or copy** names the time zone
  and stays open: choose another calendar, or change the time zone in the
  appointment. Dropped on such a calendar in the sidebar, the appointment
  stays where it is, and your screen reader hears the same sentence. A
  duplicate stays in its own calendar, so there the only way out is another
  time zone in the appointment. The import list unchecks an appointment whose
  time zone the calendar cannot store and says why; choose another calendar,
  or open it with **Edit …** and change its time zone there. An invitation the
  calendar keeps as someone else's keeps its time zone in the editor, so for
  it only another calendar helps. A calendar that stores no time zones at all
  takes an appointment with a time of day without one. A time zone the
  calendar cannot store after all is still left out of an appointment that is
  not a series, and the log names it: when you create, import, copy or move it
  onto an Exchange server that does not know a time zone Exchange can
  otherwise store. If you set an appointment that is already there to such a
  time zone, it keeps its old one.

The calendar views, reminders and the widget still show every appointment on
your device's clock. Right after the update, an appointment you opened before
Aperio had read its calendar once can still be saved in UTC.

What you can do: set the time zone again in the other app, for example in
Outlook or Google Calendar. Aperio keeps it from then on, except on an
occurrence of an Exchange or Microsoft 365 series (see above).

## An Android appointment shows the time zone UTC in another app

Until this version, Aperio saved every appointment you changed in a calendar
on an Android phone with the time zone UTC. Its time stayed right, but other
apps, such as Google Calendar, show UTC as its time zone from then on.

Now Aperio keeps the time zone an appointment has on the phone when you
change it. To fix an appointment that already shows UTC, set its time zone
again in the other app; Aperio leaves it as it is from then on. On the
iPhone, Aperio never changed an appointment's time zone this way.

A new appointment you create in Aperio, in the editor or with **Quick add
event**, gets your device's time zone. An appointment without a time zone of
its own that you copy, move or import into a calendar on an Android phone
still has none, and Android shows it as UTC. Its time is right here too, and
once you set its time zone in the other app, Aperio keeps it.

## An occurrence is back after a series was moved, copied or duplicated

When you move a whole series to another calendar, copy it, duplicate it or
choose another calendar for it in the editor, Aperio writes it there as a new
series. It takes along the occurrences deleted from the old
series:

- An occurrence changed on its own, for example in Outlook, comes along as it
  is into iCloud, other CalDAV calendars, Exchange and Google, unless you
  change the times or the time zone of the series in the same step. Exchange
  keeps no time zone of its own for it: it stands at the same moment there, in
  the series' time zone. On Exchange and Google one that is over before today
  does not come along, and neither does one the series no longer reaches. One
  that does not come along is back at its usual time, with the series' title,
  place and time; where the series has no occurrence any more, it is missing.
  Aperio says how many these are and asks before it writes anything. After a
  move their own changes are gone with the old series; after a copy or a
  duplicate they stay in the old one.
- An occurrence that became an appointment of its own when you changed it in
  Aperio stays in the old calendar: it is not part of the series any more.
  Move it on its own.
- Exchange lets no occurrence stand on or past another one of its series, or
  reach into the next one. An occurrence the old calendar had like that becomes
  an appointment of its own in Exchange, at the same time and with the same
  details.
- Moved or copied into Exchange, Google or Microsoft 365, or duplicated in
  Exchange or Google, the new series keeps the deletions from today on:
  Exchange and Microsoft 365 take none when a series is created, and Google
  deletes an occurrence by cancelling it, so Aperio removes them one by one
  afterwards. The ones before today show again.

What you can do: delete or change the occurrence that came back, in the new
calendar.

If Aperio says that the series could not be loaded, nothing was changed.
Before a move it always reads the series from its calendar, as the old one is
deleted afterwards. If that is not possible just now, a move to a provider's
calendar waits (see
[Changes that have not arrived yet](/guides/tutorial/03-events/#changes-that-have-not-arrived-yet)),
but not one to a calendar on this device. For a copy or a duplicate Aperio reads
the series where it does not hold all of it, as from Google or a subscribed
calendar. Try again once there is a connection.

## Aperio removed a new series again

On Exchange, Google and Microsoft 365, Aperio creates a new series first and
then removes its deleted occurrences there one by one, while the dialog
**Working, please wait …** is shown: Exchange and Microsoft 365 take a new
series without them, and Google deletes an occurrence by cancelling it. On
Exchange and Google it writes the occurrences changed on their own there the
same way. When that cannot be done completely — the calendar does not find an
occurrence, answers too slowly, or the series afterwards does not hold exactly
the deletions and changes Aperio made —, Aperio removes the new series again
and says so: nothing was changed, the old series is as it was. On Exchange and
Microsoft 365 the removed series is in the Deleted Items. If the series
invited people, they got its cancellation too, and the message says so; on
Google, when you notified them, they may also have got a cancellation for each
occurrence Aperio had cancelled before. When it says it took too long, the
calendar answered slowly, or the series has very many deleted or changed
occurrences from today on. When it says the provider was busy, the calendar
kept asking Aperio to wait: it does that when many requests arrive in a short
time. When it says inviting failed, the series was already there as it should
be, and only the invitation did not go through, for example because the
calendar does not accept an address.

A new series with deleted but no changed occurrences Aperio removes only where
the calendar turns something down for good, or where Google has already told the
invitees. If only the connection is missing, or the provider is busy, the series
is left as it is and finished later. Until then it is under
[Pending changes](/guides/tutorial/03-events/#changes-that-have-not-arrived-yet).

What you can do: try again later; if inviting failed, check the invitees
first. If it keeps failing, send the log with the report (see below): it names
the step that failed and why, without any appointment or calendar id.

When the series is there as it should be and the invitations are out, Aperio
looks at it once more at the end. If the calendar no longer answers then, the
series stays, so that nobody gets a cancellation, and Aperio says that it
could not look at it once more. The series is saved then: do not create it
again, only check briefly that the deleted occurrences really are missing
there and the changed ones are as they were.

## A new series may stand in the calendar as well

If Aperio could neither complete a new series on Exchange, Google or Microsoft
365 nor remove it again, it says the series may now stand in the calendar as
well — next to the old one, from the day you split it, or in the other
calendar after a move or a copy. This message only closes: saving again would
create yet another series. If invitations may have gone out, the message says
that too.

What you can do: open the calendar, in Aperio or in the calendar's own app
(Outlook, Google Calendar), and delete the series that is there twice. On
Exchange single appointments of the series can be left beside it or instead,
those the calendar cannot keep in the series; delete them too. Delete a series
in Microsoft 365 in Outlook: Aperio shows it only as single appointments.

## The provider is busy right now

When many requests come in a short time, some providers turn further ones
away for a while. Aperio then says "The provider is busy right now": with
"Nothing was changed" when saving, without it when loading, checking
availability and for meetings. In an editor, what you entered stays; the
views show what was loaded last. On the desktop, where a list's sections
could not be loaded yet, the section picker of the task editor and of
Move/Copy says so; a section you create there still shows in it. Aperio
does not say how long the provider asks to wait; the log does. Until then,
Aperio asks nothing of the account by itself.

When you change or delete something that exists already, Aperio mostly keeps
that and sends it later by itself, as soon as the provider answers. What can
wait and what cannot is said for each of them:
[tasks](/guides/tutorial/04-tasks/#changes-that-have-not-arrived-yet),
[events](/guides/tutorial/03-events/#changes-that-have-not-arrived-yet),
[contacts](/guides/tutorial/05-contacts/#changes-that-have-not-arrived-yet).

What you can do otherwise: wait a moment and try again.

## A change was only partly saved

Some providers save a task, an appointment or a contact in several steps:
first the item, then, for example, its assignees, its photo or a group's
members. When a later step fails after the first — because the provider is
busy, the connection drops or the provider turns it away — the item stands,
but not everything about it. Aperio then says the change was only partly
saved, at which step it stopped, such as when saving the people or while
updating the task's section, and why. What came after that step is missing too. The
message only closes: saving again would create the item a second time. The
view reloads and shows what the provider holds.

For an existing task, Aperio makes up for the missing step itself when the
provider was only busy or could not be reached. It then says that only part of
the change is saved so far and that it sends the rest; you need not do
anything. More under
[Changes that have not arrived yet](/guides/tutorial/04-tasks/#changes-that-have-not-arrived-yet).

When the provider does not take a new contact's photo, the contact stands
without it, and Aperio says so.

When you create a task with subtasks and one of the subtasks fails, the
editor now edits the created task: the subtasks not yet created stay listed
under their own heading, and saving keeps your changes to the task and
creates the subtasks still missing. A subtask whose answer was lost may have
been created: Aperio says so and does not offer it again; check it.

When a task was saved only in part but its new status got through (a later
step, such as its assignees, was turned away), the tasks above and below it
still take the new status, as when you check it off; if one does not, the
message says so after its own sentence. If the status itself did not get
through, the editor leaves them as they were; a check-off still writes each of
them, so some may have taken the new status while the task kept its old one.
If the provider turns the check-off itself away, say because you lack a right
there, and the answer for a task above or below it was lost, the message says
both: why it was turned away, and that it is unclear whether that task took the
new status. The same goes for the day-start review's buttons that change all
tasks at once, and, on the desktop, for undoing the automatic carry-over. On
the iPhone this does not always work yet: the kind of error is lost on the way
there, and the message then names only one of the two.

In Vikunja a column can have a task limit. When the section is full, an edit
keeps the rest, and Aperio says the save stopped while updating the task's
section because it is full; the task stays in its old section. Vikunja files a
new task that is not done into the project's default column first. If that one is full,
nothing is created, and Aperio says so. If only the section you picked is full,
the new task lands in the default column, and Aperio does not say so yet; file
it again in the editor once there is room.

What you can do: open the item again, check what got through and add what is
missing; if the provider was busy, wait a moment first. If the provider turned
the step away, say because you lack a right there, saving again will not help;
sort that out with the provider first. If a section is full, first move
another task out of it or raise the column's limit in Vikunja, then file the
task again.

## After a move, the original is still there

When you move a task or an appointment into another list or calendar — any
move except one between two of Aperio's own local ones, also within one
account — Aperio creates a copy there and then deletes the original. When the
delete cannot go through right now, the moved item stands at the target, and
the original stays where it was for the time being. Do not move it again,
because that would create a second copy at the target.

Aperio deletes the original itself as soon as the provider answers again. Until
then it carries a mark, and **Settings → Pending changes** lists “delete the
original of a moved event” or “delete the original of a moved task”. If somebody
changed the original in the meantime, or deleting it could notify guests, Aperio
asks you there first. If the provider refuses the delete, the list says why, and
you can try again there. If Aperio says that the original could not be deleted
or removed, delete it yourself.

Aperio does not delete the original of a task by itself while a subtask is still
under it in the old list: because you kept it, because the provider refused to
delete it, or because it was added later. **Pending changes** then says that
there is still a subtask under it. If you choose **Try now** there, Aperio
deletes the original all the same. Depending on the provider, the subtasks under
it go as well.

**When one occurrence of a series becomes an appointment of its own**, because
you move it to another calendar or its calendar cannot hold a single change to
the series, the same goes for its place in the series. The old occurrence then
still stands next to the new appointment, and the list says “delete the
occurrence of a series that is now an event of its own”. Do not save or move
it again. While the new appointment itself has not arrived yet, the old one is
hidden.

**When a task moves with its subtasks**, Aperio first creates all of them at the
target and only then deletes the originals. If one of the subtasks cannot be
created there, the move stops. Aperio then says which subtasks did not come
along and why, or that it is unclear whether one of them arrived. It leaves the
original of the task where it was on purpose, because the missing subtasks are
still under it.

Do not move the task again. Open the moved task in the target list and add what
is missing there under **Subtasks**; what was under another subtask goes under
that one. Only then delete the original with everything under it. If you also
completed or cancelled the task and its subtasks were to follow, Aperio says
that they did not take the new status. Moving a subtask on its own does not put
it under the moved task.

## Reporting a bug

1. In Settings → Logs, set the level to **Debug**.
2. Reproduce the problem.
3. Choose **Send logs** and write what you did and what you expected. Or
   **export** the log (or copy it) and attach it to a report on GitHub.

## Sending feedback

Under **Settings → Feedback** you write to the developer straight from Aperio:
what you notice, what is missing or what does not work. The message goes
through the Static Forms service; Aperio sends no email itself.

- **Email address** is optional. If you give it, the developer can reply.
- **Attach logs** adds the logs as a ZIP file, redacted as for an export: as
  many of the newest lines as fit in the message packed (about 4 MB as ZIP,
  usually all of the last 14 days, at most 32 MB of text). Before you send, you
  can read exactly the text that goes along: on the computer in the field
  below, on the phone through **Read the logs**.
- **Always goes along** names the Aperio version, the operating system and its
  version and the processor architecture, on the phone also the app version
  and the build number and on Android the device model.

Nothing is sent until you press **Send**. While it is on its way, a dialog
"Sending feedback, please wait …" is shown and takes the focus; with the logs
this can take up to a minute. It closes by itself, and then the form shows and
says the result. The form is protected against spam
without a visible puzzle: Aperio solves a small computation itself. Builds of
Aperio you compiled yourself carry no key for the form and say so in its place.
