---
title: "Mobile app"
---

Aperio is also a **mobile app for iOS and Android**. It is built on the **same
core** as the desktop app, so your calendars, task lists, accounts and
synchronization work exactly the same way – and, like the desktop app, it was
designed from the ground up to be **fully usable with a screen reader**
(VoiceOver on iOS, TalkBack on Android).

This page covers what is specific to the mobile app. Everything about the
**features themselves** – events, tasks, views, reminders, search,
synchronization, contacts and colour labels – is described in the
[Tutorial](/guides/tutorial/01-installation/) and applies equally here.

## Getting the app

The mobile app is currently in **beta**:

- **iOS** – distributed through **TestFlight**. You receive an invitation link
  and install it via Apple's TestFlight app.
- **Android** – installed directly from a provided build.

Both are built from the same Rust core as the desktop app, so a calendar or
task you create on your phone behaves identically to one created on the desktop.

## Finding your way around

The app has a **bottom tab bar** with four tabs:

- **Tasks** – your task lists, grouped and collapsible, with the rich task
  editor.
- **Calendar** – the day, week, month, year and agenda views, plus calendar
  management.
- **Contacts** – your address books and contacts.
- **Settings** – accounts, synchronization, reminders, colour labels, logs and
  the general settings.

Editors (for a task, an event or a contact) open as **full screens** on top of
the current tab. Each has a **Save** and a **Cancel** action; use the system
**Back** gesture or the Cancel button to leave without saving.

## Using a screen reader

The mobile app follows the **same accessibility-first principles** as the
desktop app (see [Accessibility](/guides/accessibility/) for the shared
concepts), adapted to the way VoiceOver and TalkBack work:

- **One stop per item.** Each task, event or contact is a single focus stop.
  Swipe left or right to move between items, headings and controls.
- **Actions instead of shortcuts.** Where the desktop uses keyboard shortcuts,
  the mobile app exposes **custom actions** on the focused item – complete or
  reopen a task, edit, delete, reschedule, change status or priority, move,
  duplicate, give an event a color, cancel it with or without telling the
  guests and so on:
  - With **VoiceOver**, swipe up or down with one finger to move through the
    available actions, then double-tap to run the selected one.
  - With **TalkBack**, open the **actions menu** (swipe up then right) and
    choose an action.
- **Live announcements.** Status changes are announced without moving the focus
  – "Task done", "Event saved", the synchronization result, due reminders –
  exactly as on the desktop. When you page to days whose events the app has
  not read yet, it says "Loading …" after half a second, and the days fill in
  as soon as their events are read – also while your accounts are being
  refreshed.
- **Calendar weeks.** The week view's heading names the week, shown as
  "Week 45 · November 2, 2026 – November 8, 2026" and spoken as "Week 45,
  November 2 to 8, 2026" — also when you page to another week. The day view
  names the week when you page into another one: "Monday, November 9, 2026,
  Week 46". In the month view the first day of each week names it: "Monday,
  November 2, 2026, Week 45, 3 items", shown as "Week 45" beside the date.
  The agenda does the same on the first day each week reaches. Switch off
  **Settings → General → Show and announce calendar weeks** and the week view
  names the dates alone and the day, month and agenda views leave the week
  out; the choice syncs with your other devices.
- **Group headings** (e.g. a task list or a section) are collapsible buttons
  that announce whether they are expanded or collapsed.
- **The catalogues** – calendars, task lists, address books – give each entry a
  single focus stop: a **switch** that shows or hides it, carrying the name, the
  account and the colour. Managing it (or, for an address book, editing and
  deleting it) is an action on that same stop, so reading through twelve
  calendars is twelve swipes rather than thirty-six. The buttons stay visible
  for everyone else.
- **Dates and times** use the **native pickers**, so they read and behave the
  way you already know from other apps on your phone.
- **Choices in the editors** – the calendar, task list, section, colour label,
  sound, weekday and similar pickers – are **collapsed**: one button announcing
  "field: current value", opening the options in a small dialog. An editor is a
  handful of swipes to walk through, not one per calendar you own.
- **Forms with the keyboard up** (iPhone, VoiceOver): the form scrolls along
  with the focus, so the next field is always above the keyboard. You swipe
  to the end without scrolling, to a new task's effort and priority, say.
- **Decisions** – deleting, which part of a series, carrying a change to the
  other copies, a new server fingerprint – come as the **system's own
  pop-ups**, with the sound and gestures you know from other apps. So do the
  waits when something takes a while (a series written in steps, sending
  feedback) and notices such as the one after a save that only partly
  arrived. On Android
  the question which part of a series stays a dialog of the app, since the
  system shows at most three buttons there.

## Mobile-specific settings

A few settings exist only on mobile, under **Settings → General**. All of them
are stored **on this device only** (they are not synchronized):

- **Background sync.** Lets the system wake the app to synchronize while it is in
  the background or closed, so a change made on another device – and any new
  reminders – arrive without you reopening the app. Aperio asks for the
  **Refresh interval** (also under General), at least 15 minutes; the operating
  system decides the exact timing (it is not immediate; on iOS in system-chosen
  windows), so it is a best-effort catch-up. The app always
  does a full synchronization when you open it, so nothing is ever lost. You can
  see background rounds in the sync log, labelled **Background**. Default: on.
- **App icon badge.** Shows a number on the app icon for today's open tasks plus
  the events still ahead today. Needs notification permission. Default: on.
- **Haptic feedback.** A short vibration when an external-data refresh starts and
  finishes. Default: on.
- **App lock.** Requires Face ID or Touch ID (on Android: fingerprint or face
  unlock), falling back to the device code, when the app starts and after a
  minute in the background — the device's own screen lock. Both turning it on
  and off ask for one authentication, and it cannot be enabled on a device
  without a screen lock. The authentication prompt appears once per lock; if
  you cancel it, the lock screen's **Unlock** button tries again. This protects
  access to the app — the data on the device is not additionally encrypted.
  Synchronization, reminders and the widget keep working behind the lock, and
  if the device's screen lock is ever removed, the app lock turns itself off
  rather than locking you out. Default: off.

## Reminders and notifications

Reminders are delivered as **local notifications**. On first use the app asks for
**notification permission** – grant it so reminders (and the app icon badge) can
appear. Reminder sounds and lead times work as described under
[Notifications](/guides/tutorial/07-notifications/).

**Tapping a reminder** opens what it is about: an appointment in the event
editor, a task in the task editor. For a recurring appointment it opens the
occurrence the reminder was for, without asking first; the editor's **Apply to**
field still lets you change the whole series instead. Someone else's meeting
opens read-only, as from the calendar, at the times of that occurrence, and so does an
appointment on a calendar Aperio cannot write to. Tapping the **Day-start reminders**
notification opens the **Day-start review**, even if it already ran today. While today's check
still waits for a task you have open, Aperio says so, and the review opens once you close the
task. When the app lock is on, all of this waits until you have unlocked.

Under **Settings, General, Notification sounds** a line says whether the
phone allows Aperio's notifications: allowed; not allowed yet; not allowed,
and only the system settings can allow it; or Aperio could not check. Below
it is one button:

- **Allow notifications**, while the phone can still ask. It asks, and if you
  allow it, Aperio schedules your reminders right away. Aperio then says
  "Notifications allowed." or "Notifications are still not allowed."
- **Open system settings** in every other case. It opens Aperio's page in the
  phone's settings.

The line is read again when you open the screen and when you come back to
the app, so a change made in the system settings shows on the way back.
When you return from the system settings through this button, Aperio reads
the line out.

## Pending changes while Aperio is not open

A change to a task, event or contact that cannot reach its provider right now
waits on the phone (see [Tasks](/guides/tutorial/04-tasks/)). When you leave
Aperio, this happens:

- **iPhone:** Aperio keeps sending what it can for about 20 seconds. If
  something is left, a notification tells you. After that, iOS lets Aperio run
  only briefly now and then (**Background sync**); the surest way for the rest
  to arrive is to open Aperio again.
- **Android:** The system sends the rest without you as soon as there is a
  network and the waiting time is over, also after the phone was restarted.

If a change needs your decision, waits for you to sign in again or fails while
Aperio is not open, a notification says so on both. If the phone has ended
Aperio in the meantime, it comes with the next **Background sync**; with that
switched off, Aperio tells you the next time you open it. Tapping the
notification opens the list that you also find under **Settings → Pending
changes**. There is never more than one, and it goes away when you open Aperio.

## Live Activities (iPhone)

From an appointment's **last reminder** until it ends, the iPhone keeps it on
the lock screen and in the Dynamic Island: its title, **10:00 – 11:10**, from
iOS 18 also how far off the start and the end are ("Start in 10 minutes · End in
1 hour"), the place, and what comes next that day ("Next: Review at 11:00").
When the next appointment's reminder is due while one is still on, the activity
moves on to it.

- **iOS 26 and later:** Aperio plans the next two activities each time you open
  it, and the iPhone starts them by itself at the reminder. The activity then
  is the reminder: it alerts instead of the notification. A silent reminder
  stays a notification.
- **iOS 17 to 25:** the activity starts when you open Aperio during an
  appointment's window, for example by tapping its reminder. The reminder stays
  a notification.
- No activity for all-day appointments, for appointments without a reminder,
  for appointments from the iPhone's own calendar, or when the last reminder is
  more than two hours before the start.
- Swiping an activity away keeps that appointment away; the next appointment
  with its own reminder comes again.
- Tapping it opens the appointment.
- If the iPhone shows notification previews only when unlocked (or never), the
  title, place and follow-up are marked private on the lock screen. Whether iOS
  blanks them there is not yet tried on a device.
- iPhone only: an iPad has no Live Activities, and the switch is not shown
  there.

VoiceOver reads each activity as one sentence, the self-updating times
included. Without Aperio running, the iPhone changes an activity only once by
itself: to the next appointment, or to **Over** when nothing follows. Only a
running Aperio can end it, so Aperio asks iOS to let it run briefly in the
background when the appointment ends, and then ends what is over before
anything else. When that happens is up to iOS: a few minutes after the end at
best, often later, sometimes only hours later. The activity always ends once you open
Aperio. With **Background sync** off, it always waits for that. iOS ends it by
itself at the latest eight hours after it started; it can then stay on the
lock screen for up to four more hours.

Switch it under **Settings, General, Live Activities for appointments**
(default on, this device only). If the iPhone settings turn Live Activities off
for Aperio, a line below the switch says so, with a button to those settings.

## Live Activities (Android)

On Android the same thing is an **ongoing notification**: from an
appointment's last reminder until it ends it stays in the notification shade
with the title and one sentence, "Starts at 10:00 · Room 2.14 · Next: Review at
11:00", from the start "Runs until 11:00 · …", and a countdown beside it. It is
that reminder: it rings once, with the reminder's sound, and TalkBack reads it
once; the changes after that are silent. When the next appointment's reminder
is due, a new notification takes over, and rings as that reminder would.

- **Newer Android versions (16 QPR1 and later)** also show it in the status bar
  as a Live Update, but only from 15 minutes before the start: Google allows that for an appointment
  about to begin, not for one still ahead. If Android does not let Aperio
  promote it, a line under the switch says so, with a button to that setting;
  the notification itself still appears.
- The same exceptions as on the iPhone: no all-day appointments, none without a
  reminder, none from the phone's own calendar, none whose last reminder is more
  than two hours before the start.
- Swiping it away keeps it away until a reminder of its own comes: the next
  appointment's, or a new one for the same appointment. Tapping it opens the
  appointment.
- It needs no open app: it is planned ahead, and comes back after a restart or
  an app update. A reminder whose moment the phone missed (switched off, or
  asleep) rings as soon as it can, as long as its appointment runs.

Switch it under **Settings, General, Live Activities for appointments**
(default on, this device only). Off, every reminder is an ordinary notification
again.

## Home-screen widget (iOS)

**Up Next** shows your next events and due tasks on the home screen. Add it the
usual way: touch and hold the home screen, choose **Add widget**, find **Aperio**
and pick a size. VoiceOver reads each row as one sentence – title, day, time –
rather than as separate fragments you have to swipe between.

Widgets follow **Aperio's language**, not the phone's — so if you have set
Aperio to German on an English phone, the widgets are German too. Clock format
and date order stay the phone's regional settings, the way every other clock on
the home screen behaves.

The widget draws from a small snapshot the app keeps up to date, covering the
next seven days. That snapshot is refreshed whenever the app runs and on each
background sync round, so the widget stays current without draining the battery.
Two states are deliberately worded differently:

- **"Nothing planned."** – there genuinely is nothing in the next seven days.
- **"No current data. Open Aperio."** – the widget has run past what it knows.
  Opening the app refreshes it.

Tasks can be **ticked off straight from the widget**: a task row *is* a
checkbox – the whole row, not a separate button beside it. VoiceOver reads it as
one item, ending with the checkbox and its state, so what the row is and what can
be done with it arrive together in a single swipe. The row disappears as soon as
you tick it.

A tap does exactly what a tap in the app does, including under the **cycling**
check-off mode: there one tap moves a task from open to in progress, and the next
one completes it. The widget does not decide that — it asks for a check-off and
the app applies your setting. Which state a task is in is on the row itself: an
empty circle for open, a half-filled one for in progress, and the word is spoken
too, so neither cue stands alone.

The tick is recorded immediately and carried out by the app the next time it
runs – on opening it, or on a background sync round. That is not a delay you have
to manage: completing a task in Aperio cascades to parents and subtasks,
advances a recurring series and queues a sync push, and a widget has neither the
memory nor the access to do that work itself. Events have no button, and neither
do future occurrences of a recurring task: completion belongs on the current
one, which is what moves the series forward.

If the provider cannot take the tick right now, it waits with the
[pending changes](/guides/tutorial/04-tasks/). If the provider turns it down, it
is listed there as failed, and Aperio tells you.

Calendars you have hidden on this device stay hidden in the widget too, and a
cancelled event is not listed. Tasks
come from **all** your lists, not only the ones currently selected in the task
view – but never one assigned to somebody else. A task on a shared list that
carries another person's name and not yours is their work, and the widget leaves
it out exactly as the calendar views do. Unassigned tasks, and ones shared with
you among others, stay.

## Lock-screen widgets (iOS)

Both widgets can go on the lock screen, under the clock: touch and hold it,
choose **Customise**, then the area below the time.

**Up Next** – the same list as on the home screen, shortened to fit: three rows,
each on a single line, and each a checkbox in the same way. So a task can be
completed straight from the lock screen, without unlocking the phone or opening
anything.

**Next Up** is the other one: a single line saying what is next and how
long until it – "in 25 minutes", and once it has started, "Running until 11:00".
It shows **only items that have a clock time**. All-day entries are left out on
purpose: there is no moment to count down to, and a long one – a fortnight's
holiday, say – would otherwise answer "what is next" with "holiday" for the whole
fortnight, straight through every appointment you still have to keep. When
nothing timed is coming up it says **"Nothing with a time."**, which is not the
same claim as "nothing planned".

It reads the same snapshot as the home-screen widget, so it needs no extra
setup. VoiceOver reads it as one sentence, ending with whether the item is an
event or a task – something neither the icon nor a colour can say on its own.

The countdown itself is not spoken as it ticks. A number that changes every
second would interrupt continuously; the spoken form is the coarse one you hear
when you focus the widget.

## Creating events and tasks with Siri (iPhone)

Say **"New event in Aperio"** or **"New task in Aperio"**, for example. Siri asks
for the title, for an event also for the time, and then for the calendar or the
list. Aperio then opens and creates what you said.

If the provider cannot be reached or is busy, the event or task waits like any
other change and goes out by itself. If the provider turns it down and Aperio has been
open since you asked, a pop-up tells you the reason. Both are in the settings
under **Pending changes**, where you can try again or discard it.

## Home-screen widget (Android)

**Up Next** exists on Android too, on the home screen: touch and hold an empty
spot, choose **Widgets**, find **Aperio**. It reads the same snapshot and shows
the same rows, and a task row is likewise a checkbox — TalkBack announces it as
one, with its state.

Android has no lock-screen widgets (they were dropped after Android 11), so the
countdown widget has no Android counterpart. Everything else — hidden calendars,
tasks from all lists, what a tap does under each check-off mode — behaves exactly
as it does on iOS.
