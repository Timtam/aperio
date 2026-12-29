---
title: "04 – Tasks"
---

In this chapter you create tasks, assign them to lists, schedule them into
your day or week, and work through them.

## Creating a task

1. Open the **task view** or a task list in the sidebar.
2. Create a task: **Quick add task** (`Alt+N`) opens the quick dialog — it offers earlier
   entries too, and accepting one opens the already-filled editor, **New
   task** (`Alt+Shift+N`) the full form.
   Press either key, or the **New task** button in the toolbar (it opens the
   quick dialog), in the day, week or month view, and the day selected there
   is already filled in as the **planned day**; in the agenda, the day of the
   selected entry. In the task, contacts and year views and in the backlog
   list the day stays empty, and the task lands in the backlog.
3. Enter a **title**. As you type, Aperio offers **earlier entries with that
   name** (arrow keys, `Enter` accepts; on the phone as a list under the
   field). Accept one and the rest of the editor fills from it — the length or
   the priority and effort, the repetition, the description, the reminders, and
   the **task list** (for an event, the **calendar**) it was filed under.
   **The day stays as it was:** that is what makes this a new entry. And if you
   picked a list or calendar yourself in the quick-add before accepting the
   offer, **your pick stays** — an older entry does not overrule a choice you
   just made. What counts as a pick is what the picker shows when you accept
   the offer, if it differs from what the dialog suggested; just moving
   through the list does not count. If the same name exists in a list or
   calendar you can write to, that entry is offered first. An offer that only
   comes from a read-only calendar or list says "read-only", and on accepting
   it the editor says where the new entry goes instead.
   Optionally:
   - the **task list** it is stored in,
   - a **due date** (and optionally a time), each removable on its own:
     **Remove the time** strikes just the time and leaves the day standing,
     **Remove** clears the whole slot,
   - a **priority**,
   - a **description**,
   - a **color label**,
   - for collaborative lists (e.g. Todoist), an **assignee**.

## Completing and editing

- **Mark as done:** Select the task and check it off with `Space`
  (pressing again unchecks it). The **completion date** is recorded and
  shown — in the task list a finished task displays *“Completed: <date>”*
  in place of its due date, and the editor shows a *“Completed on”* line.
  It syncs both ways with every provider (Apple Reminders, Google, Vikunja,
  Exchange, Todoist).
- **Edit:** Open it with `Enter` or a **double-click**. A single mouse click
  only **selects/focuses** the task, so you can pick one without the editor
  popping open.
- **Delete:** Choose **Delete** (default: `Delete`). The key also works in
  the day, week and month views and in the backlog list; Aperio asks first.
  If the task is in a list Aperio cannot edit, Aperio says so and deletes
  nothing; it can then only be deleted at the provider. If it is only a
  future occurrence of a repeating task, Aperio deletes nothing either:
  delete the task itself in its editor, or use **Go to the current task** in
  the context menu to jump to the real task's day and press `Delete` on it
  there. After the jump it is already selected in every view; on the phone
  the focus is on it.

> **Quick status & priority:** Right-click a task — or press the Menu key
> (`Shift+F10`) — for a context menu with **Status** and **Priority**
> submenus. Change either in a single click without opening the editor; the
> current value carries a check-mark. On the phone **Status** and **Priority**
> are among the task's actions, and each opens a second menu.

> **Tasks you can only read:** If a task is in a list Aperio cannot edit, its
> menu offers only **Edit** and **Copy to …**. A subtask moves with its parent
> task, so its menu has no entry for moving.

> **Two levels instead of three:** Under *Settings → Tasks* you can switch
> the whole app to a **two-level** priority system: a task is either
> **important** — marked with a **star** — or normal, and normal carries no
> mark at all. The editor then shows a single **Important** checkbox, and the
> context menu a single **Important** row. Priorities coming from providers
> with more levels read as normal unless they are the top one. Nothing is
> rewritten: switch back and low / medium / high are all still there, on every
> device (the setting itself syncs).

> **Priority & providers:** Every provider keeps a task's priority except
> **Google Tasks**, which has no priority field of its own — a priority you set
> on a Google task isn't stored on Google's side and reads back as *Medium*
> after the next sync. Local lists, Apple Reminders / CalDAV, Exchange,
> Vikunja and Todoist all keep it.

> **"In progress" & providers:** Only providers with a real intermediate
> status store **In progress**: **local** lists, **Apple Reminders / CalDAV**
> (`IN-PROCESS`), **Exchange** and **Vikunja** (as its percentage done).
> **Google Tasks and Todoist** only know *open / done* — setting a task there to
> *In progress* falls back to *open* on the next sync. For those providers the
> automatic **schedule-to-today** that a started task would otherwise trigger
> is skipped too (it can't be remembered as "started" anyway). **Manual**
> scheduling — dragging a backlog task onto a day, or setting a date via the
> plan dialog (`Shift+D`) — still works exactly as before. In the **status
> cycle** (see *Check-off behaviour*) the check-off skips the *In progress*
> step for these providers: the cycle runs *open → completed → open*, so
> `Space` isn't trapped at *open*.

> **Check-off behaviour:** By default checking off flips between *open* and
> *completed*. Under **Settings → Tasks → Check-off behaviour** you can switch
> to a status cycle instead: each check-off steps *open → in progress →
> completed → open*, so the "in progress" state is reachable with `Space` or a
> click without opening the editor.

> **Hiding completed tasks:** Checked-off tasks move into a collapsed
> **Done (N)** group at the bottom of the list, so your open tasks stay
> uncluttered. The group shows the count. It's a regular row in the task
> tree: reachable with the arrow keys, and `Enter`/`Space` (or
> Right/Left arrow) expands or collapses it — just like a task with
> subtasks. The open/closed state is remembered.

> **Section colors:** Task sections can carry their own color (set it in
> the task dialog when you add or edit a section — or right on the section
> header in the task view, via right-click or the **⋮** button). Tasks
> **without** their own color take on their section's color; moving such a
> task into another section recolors it automatically. Order: task's own
> color → section → task list.

> **Creating, renaming, deleting sections:** On **local** lists and on
> **Todoist** and **Vikunja**, you can add, rename, and delete sections from
> three places — whichever is closest to hand: the section header's **⋮
> menu** (or right-click / `Shift+F10`) in the task view, a task list's
> **context menu in the sidebar** (*Add section*), or the **Section** field
> in the task dialog. The change is made at the provider. A section's
> **color** always stays local: you can set it for any section (including
> Todoist/Vikunja, which have no section-color of their own) and it's never
> sent to the provider. Before a section is deleted, Aperio asks and says what
> happens to its tasks: Todoist deletes them with it, elsewhere they stay in the
> list.

> **Moving tasks between sections:** Use the **Section** field in the task
> dialog to file a task under a different section, or pick **No section**
> to pull it out entirely. The Move/Copy dialog does the same when you leave the
> list as it is and pick another section there. Its subtasks in the same list go
> along, also when you drag the task onto a section header. This works for local
> lists, for Todoist, and for Vikunja (0.24+); picking **No section** on Vikunja files the task
> into the default bucket, since Vikunja keeps every kanban task in a
> bucket. When a Vikunja column has a task limit and is full, Vikunja takes
> no more tasks there; Aperio says so, and the task stays where it was.

> **Where sections show:** In the **task view**, the list and section appear
> as their **own, focusable rows** in the tree (Backlog → list → section) —
> including inside the **Backlog** group, so a list's buckets (e.g. a Vikunja
> project's *To-Do / Doing / Done*) are visible even when nothing is
> scheduled. Each group row is reachable with the arrow keys;
> `Enter`/`Space` (or Right/Left arrow) expands or collapses it — just like
> the **Done** group or a task with subtasks. A section is only a grouping; a
> task's **status** (open / done) is independent of which section it's in.

> **With the mouse (drag & drop):** You can also drag a task onto a
> **section header** (in the task view) or onto a **list in the sidebar**
> to move it there; drag an **event** onto a **calendar in the sidebar**.
> For keyboard and screen-reader use, the Move/Copy dialog (or the Section
> field) remains the way.

> **Moving to another list:** When you pick another list in the editor, the
> **Section** field offers the new list's sections; the one you pick arrives
> with the task and its subtasks. The same goes for the section in the
> Move/Copy dialog and for dropping onto a section header. Moving and copying
> take all subtasks along, also the ones below them and those in other lists of
> the same account; only what is being deleted stays behind. A duplicate
> (`Ctrl+D`) stands beside the task without its subtasks. If the provider
> creates the task but drops part of it — its people, its section, its parent
> task or its done status — the move still finishes: the original goes, and
> Aperio tells you what is missing and why. Set the people, section or status
> again in the editor, a little later if the provider was busy. A subtask
> without its parent task then stands on its own in the list. If a subtask
> fails after the task itself has moved, Aperio first says what happened to
> the task, then the error. If Aperio is closed while a task with subtasks is
> moving to a list of an account, it finishes the move after the next start.

## Grouping the list

The task-view header has a **Group by** selector:

- **State** (default): tasks are grouped by when they're due — **Overdue** (a
  planned day already past), **Today**, the **Backlog** (no planned day, still
  sub-grouped by list → section), **Upcoming** (tasks planned for a fixed future
  day, plus deferred tasks waiting to resurface — soonest first), **Done**, and
  **Cancelled** (tasks you've cancelled — kept out of the active groups, at the
  very end). Done, Upcoming and Cancelled start collapsed.
> **Overdue and the day-start review.** A task lands in **Overdue** on its
> **planned day** alone — the deadline does not put it there. The review at the
> start of the day asks about the two separately: missed **deadlines** first,
> then plans that **slipped**. A task shows up in one section, never both. When
> both of its dates lapsed on the same day, it is the **deadline** section that
> asks — and answering *Deadline today* there moves the planned day up as well,
> so the task really is settled and does not stay behind in Overdue.

> **What the day start does on its own.** First, every open task of yours or
> nobody's in the lists you show whose **deadline is today** gets today as its
> planned day, unless it
> still has open subtasks. Then the lists that carry lapsed tasks over on their
> own move them to today or to the backlog. A task the first step looks after
> never goes to the backlog this way, not even along with its parent: it goes
> to today. A task that still has open subtasks moves as usual. A repeating
> task whose provider cannot move a single occurrence (on the iPhone, one in
> Reminders, say) does not move on its own: you are asked about it, and
> **Today** takes it to its first occurrence from today on. Lists you can only
> read are left out. If you choose **Today**,
> **Tomorrow** or **Backlog** on a row yourself in the day-start review, all
> its open subtasks go along when its list has **Couple parent and subtask
> status** on (**Settings → Tasks**), someone else's and those planned for a
> later day too; **All to today** and **All to backlog** take along only
> subtasks that are yours or nobody's.

> **Remind me later.** If now is not a good time, this button closes the review
> and brings it back after four hours. On the phone a notification tells you
> then, even while Aperio is closed; on the desktop Aperio has to be running.

- **List**: every open / in-progress task is grouped under **its own list** (and
  sections), regardless of whether it's scheduled, in the backlog, or deferred —
  one place per list. **Done** still sits separately at the bottom, exactly as in
  the State grouping. There is no separate Upcoming group here; deferred tasks
  simply appear in their list.

The choice is remembered **per device**.

## Scheduling tasks

Aperio distinguishes between tasks with and without a fixed date:

- **Backlog:** Tasks without a **scheduled day** collect here — including
  ones that have a deadline but no fixed work day.
- **Schedule:** Give a task a due date (or, in the week planner, drag it
  onto a day) to schedule it firmly. The quickest way is **Plan** in any
  task's context menu (right-click, `Shift+F10`, long-press or rotor action on
  the phone) — or `Shift+D` on the focused task.
- **Auto-schedule to today:** Setting a backlog task to **"In progress"**
  schedules it for **today** automatically — you've started the work after
  all. (Can be turned off under *Settings → Tasks*.)
- **Backlog list:** The **week and month views** show a fixed **Backlog**
  list **to the left of the grid** with every unscheduled task. Drag a task
  from there onto a day to schedule it — or drag a scheduled task back onto
  the list to return it to the backlog. Without a mouse: focus a task in the
  list and press **Shift+D** (the plan dialog), or use the context menu. Drag
  the list's **right edge** to resize it (the width is saved) — the view
  beside it adjusts accordingly.
- **Deadline:** A task with a deadline shows up in the week and day planner
  as a **due marker** on its deadline day ("due by …") — a single point, not
  a bar spanning every day until then. As long as no work day is set, it
  **also stays in the backlog**, so you can drag it onto a concrete work day.

## Projects: a parent task with its own subtasks

When a task has its own **subtasks**, Aperio treats the parent as a **project**
and shifts the day-to-day work onto the subtasks:

- **The parent stops nagging.** As long as the project still has open subtasks,
  the **day-start review never asks you about the parent's missed deadline** —
  you work the project through its subtasks. The parent simply keeps its
  **deadline**, shown as a due marker on its deadline day in the planner. It is
  never auto-pinned to today. Only a planned day you gave the parent itself
  moves on, like any other task's, once it has passed. Where its list carries
  lapsed tasks over on its own and has **Couple parent and subtask status** on,
  its open subtasks that are yours or nobody's go along, even those with a day
  of their own; where the list asks you, your choice on the parent's row works
  as described under *What the day start does on its own* above.
- **Plan the subtasks, not the parent.** Give each subtask its own day. A dated
  subtask now appears as its **own chip** in the week/month/day planner, marked
  with a leading **"↳"** and labelled with its parent ("subtask of …"); a subtask
  that carries its own deadline also shows in the backlog's **Deadline** column.
  So the day-start review only ever asks you about the **subtask due that day**, not
  the whole project.
- **Closing the project.** Once **every** subtask is done (or cancelled), Aperio
  completes the parent too. That also happens when you delete the last open one,
  and if you add another later, the project goes on. With **Couple parent
  and subtask status** turned off (**Settings → Tasks**), the parent returns to
  the day-start review instead, so you can close it out yourself.

A term paper (deadline in three weeks, a growing list of subtasks spread across
the days) therefore plans itself through its subtasks, while the parent quietly
holds the final deadline and stays out of your way until the work is finished.

## Recurring tasks

Like events, tasks can recur (daily, weekly, monthly, yearly). When you
check off a recurring task, Aperio automatically creates the next due date.

> **When the series ends:** a repeat can end **never**, stop **after a number**
> of turns, or run **until a date**. A number counts the turn the task stands on
> now, and every tick lowers it, so the editor shows how many are left. Turns
> you missed count too. After the last one the task stays done. As with the
> other fields, an end mode is only offered where the list can store it.

> **Plan and deadline:** if a task has both a scheduled day and a deadline,
> they stay as far apart on every turn. What you plan for Monday and have to
> finish by Friday is due on Friday next week too.

> **Moving one turn to another day:** the next turn counts from the day this one
> was meant for. If a task comes up every two weeks on Friday and you take it
> along to Monday, it still comes back on the Friday after next. That holds when
> the day start carries it over, when you drag it, and when you move it with
> "Plan". If you take it so far that it would have come up again by then, those
> turns are done along with it: the next one comes after the new day. If a task
> has only a deadline, the repeat counts from the deadline, and a day you plan it
> for is for this turn alone. If you change the scheduled day or the deadline in
> the editor, the repeat counts from the new day. **Vikunja** and **Exchange**
> count on themselves, from the day that is set there.

> **When you have missed days:** the next turn is the **last one that was
> due** — not the next of the days you missed, and not the first one still
> ahead. A daily task left for a week is therefore back in step after **one**
> tick: yesterday's dose checked off this morning leaves today's, and only
> today's. For a monthly task — rent on the 1st, July's paid on 2 August — the
> next turn is **1 August**: a day overdue, but there, instead of a whole month
> falling away in silence. Catching up never costs more than **one** extra tick.
>
> The task you ticked stays on **the day it was planned for**, so each day in
> the calendar keeps its own turn instead of everything piling onto the day of
> the tick.

> **In the calendar:** A recurring task with a **scheduled day** now shows on
> **every** planned day in the day / week / month views — like a recurring
> event — not just its next turn. Only the **current** instance is interactive;
> the future days are read-only previews (announced *"recurring, planned"*, with
> a ↻ in place of the checkbox). Check one off, reschedule or edit it from the
> current instance — completing that advances the whole series. To get there
> from a preview, use **Go to the current task** (right-click or Shift+F10 on
> the desktop; the rotor actions or a long-press on the phone) — the calendar
> jumps to the day the real task sits on and selects it (on the phone the
> focus is on it). If that day is in another week and you show calendar
> weeks, Aperio names the week too. This applies to
> **scheduled** recurrences that count **from the task's date**; *from
> completion* and *resurface-in-backlog* recurrences can't be projected ahead,
> so they still show only on their next day.

> **A planned block:** alongside a time you can give an **until**. The task
> then occupies its hours on the grid the way an event does, instead of sitting
> at a point — and is announced that way too ("09:00 to 10:30"). The field
> appears only in lists whose source can store an end: **local**, **CalDAV**,
> **Vikunja** and **Todoist**. The rest have nowhere to put one, so it is not
> offered there.
>
> **Times of day & providers:** not every service can store a **time** on a
> task. **Google Tasks** and **Exchange** keep whole days:
> a time used to be accepted, dropped by the server, and silently gone after the
> next refresh. In those lists the editor no longer offers a time at all, and
> says why. If a task already has a time and you save it into such a list,
> Aperio asks first whether to save it without the time; the same goes for
> the times of its subtasks, which move along. Aperio asks the same when you
> move or copy it there, with Move/Copy or by dragging it onto the list or
> one of its sections. Drag a task onto the
> hour grid there and the **day** is taken — and the announcement says so.
>
> **Recurrence & providers:** Whether — and how much of — a recurrence can be
> stored depends on the provider. The editor only appears where the list can
> store it, and **greys out individual fields the provider can't do** (rather
> than dropping them silently on save). **Local** lists and **Apple
> Reminders / CalDAV** (`RRULE` in the VTODO) support full
> recurrence; **Exchange** too — only without a **yearly interval** (yearly
> works as "every year" but not "every 2 years"). **Vikunja** stores simple
> repeats — *daily*/*weekly* (with an interval, e.g. "every 2 weeks") and
> *monthly* — but has no *yearly*, no **weekday picker**, no fixed **day of
> month** (it repeats on the due date's day) and no **end date**; those
> fields are greyed out there. For **Google Tasks** and **Todoist** the
> recurrence editor isn't shown at all — these providers don't store task
> recurrence.

Not every chore repeats on a fixed calendar day — some come back **when
they're needed** and should reappear in the **backlog** as a reminder rather
than landing on a date. The recurrence editor has two extra choices for this:

- **Next instance** — *Schedule on a day* (the classic behaviour) or
  *Resurface in the backlog*, where the next turn is undated and simply shows
  up in the backlog again.
- **Counts from** — *From the task's date* (advance from the due date, as
  before) or *From completion* (advance from the day you actually finished it).

With *Resurface in the backlog* you can set the interval to **0** — *straight
back into the backlog on completion*. You can also give one or more **Fixed
dates** (month + day); these drive the schedule instead of the
daily/weekly/monthly interval. Two examples:

- **Empty the dishwasher** — *Counts from: From completion*, *Next instance:
  Resurface in the backlog*, interval **0**. Check it off and it's instantly
  back in your backlog, ready for next time.
- **Swap summer / winter shoes** — add the **Fixed dates** *1 April* and
  *1 October* with *Resurface in the backlog*. It reappears around each date
  every year instead of on a fixed interval.

> **The "Upcoming (N)" group:** A backlog task set to resurface on a future
> date doesn't clutter your active backlog until then — it waits in a
> collapsed **Upcoming (N)** group at the bottom of the task view, next to
> **Done**, with each task showing its resurface date (*"Resurfaces: …"*).
> It's a regular tree row: reachable with the arrow keys, `Enter`/`Space` (or
> Right/Left arrow) expands or collapses it, and the open/closed state is
> remembered. Want a waiting task back sooner? Right-click it (or
> `Shift+F10`) and choose **Bring to backlog** to pull it into the active
> backlog now. A future resurface date is a gentle reminder, not a deadline,
> so it never triggers the "missed tasks" prompt.

> **On-demand recurrence & providers:** *Resurface in the backlog*, *from
> completion* and *fixed dates* aren't part of any provider's own recurrence,
> so Aperio carries them itself and **creates the next instance for you on
> every list** — a provider can't. On a **shared plain-text list** (Vikunja,
> Todoist, Google Tasks) the extra data rides a small **managed block**
> appended to the task's description, marked *"⚙ Aperio · please don't edit"*:
> leave it untouched — Aperio strips it back out so your description stays
> clean. On **CalDAV and Exchange** it rides an invisible
> custom property instead, so nothing shows in the description at all.

## Members and assignments

For shared lists (e.g. Todoist) you can:

- **manage members** from the list's context menu (invite, remove),
- **assign a person** to individual tasks.

How many people a task can carry is the provider's answer, and the editor
offers only what will still be there afterwards. **Vikunja** holds any number —
the chosen people appear as a list you add to. **Todoist** holds exactly one,
so there you get a single choice with "Nobody" as its first option: picking
someone replaces the previous person instead of putting a second one beside
them, which would be dropped on save. Change the list in the editor and Aperio
clears the people: the new list has its own members, and the editor offers
exactly those. Pick them there and save — they arrive with the task. Go back
to a list you just left and the people you had there are back. Drag a
task to another list or move it with Move/Copy and it arrives there
unassigned, as do its subtasks. If somebody other than you was assigned, Aperio
says so afterwards; Todoist does not tell Aperio who you are, so there it says
so for you as well. Only Vikunja and Todoist lists carry assignees; everywhere
else the field is not shown at all.

### Letting Aperio assign you automatically

When a list's backend knows who *you* are (e.g. **Vikunja**), Aperio can keep
ownership in sync. With **Settings → Tasks → "Assign shared-list tasks to me"**
on (the default):

- Setting an **unassigned** task to **in progress** or **done** assigns it to
  **you**; reopening it removes **only your** assignment (a colleague's stays).
- For a **recurring** task only the completed instance gets your name — the next
  instance comes back **unassigned**, ready for whoever picks it up.
- The **Done** group shows a split count, e.g. *"Done – 12 by me, 3 by others"*,
  so you can see what you finished versus what teammates did.
- The **day-start review** only ever offers tasks that are **yours or
  unassigned**; a task assigned to someone else is left for them to handle.
  When a list carries lapsed tasks to today or the backlog on its own, the
  subtasks that move along are likewise only yours or unassigned — a
  colleague's subtask keeps its day.
- The **calendar views** (day, week, month) likewise show only tasks that are
  **yours or unassigned** — a task assigned to someone else stays off your
  calendar.

Turn the toggle off to keep assignments fully manual.

> **Vikunja – finding people:** In the **Manage members** dialog you search
> for people. Vikunja matches a **username only exactly** (the full name,
> case-insensitive) – a partial username is not enough. Partial matches work
> only for the **display name**, and the **email** must again be exact. The
> person must also have marked themselves **discoverable** in their Vikunja
> settings (by name and/or by email). Vikunja deliberately offers no
> "list all users". You change permissions (read / write / admin) afterwards
> right in the member list.

> **Screen-reader note:** Tasks are announced with title, status (done /
> open), due date, priority and — if anyone is assigned — the **assignee**
> (in **every** view: the task, week, day and month views, plus the
> backlog). In the three-level system **high** priority also shows "!!!",
> **medium** "!!" and **low** "!"; in the two-level one **important** shows a
> star and everything else nothing at all. The **list and
> section** are no longer repeated in each task's label — they come from the
> surrounding **group rows** (Backlog → list → section) you pass through as
> you arrow down, expanding or collapsing them with `Enter`/`Space`. Checking
> off with `Space` is reported immediately as "done" or "open", without
> moving the focus.

## Quick dates

Every date field in the quick-add carries a **Quick dates** button beside it.
It opens four offers — today, tomorrow, the coming weekend, the start of next
week — and each one says the date it will set, so you never have to accept one
to find out what it was. "Next week" follows the week start you chose under
**Settings → General**.

There is deliberately nothing to configure here. Four learnable buttons are
worth more than a list nobody would maintain, and the date field beside them
still takes any day at all.

**Plan** offers the same four days.

A task you leave dateless still goes to the backlog — the offers sit next to
the field rather than filling it in for you.

## Changes that have not arrived yet

When a provider takes nothing right now, because it is busy, there is no
connection or it wants you to sign in again, nothing you change in a task or
create anew is lost: Aperio saves it on this device and sends it by itself as
soon as the provider answers again. It says so when you save. The task shows
your change at once, and its row says how things stand with it:

- **not sent yet** – the change is waiting. You can still edit the task.
- **not confirmed yet** – Aperio sent the change but got no clear answer. It
  checks what has arrived and sends what is still missing.
- **being deleted** – the provider does not know of your deletion yet. If you
  save the task, it stays.
- **waiting for your decision** – the same thing has changed at the provider
  meanwhile, or the account has other settings than before. Aperio sends
  nothing until you have decided. For a task you deleted it says **deletion
  waiting for your decision**.
- **saving failed** – the provider refused the change, all of it or a part.
  The task shows again what the provider has.

Creating, duplicating, copying, moving, editing, completing, rescheduling and
deleting a task can wait like this, in the day start and with several tasks at
once too. Creating, editing and deleting an event
([chapter 03](/guides/tutorial/03-events/)) or a contact
([chapter 05](/guides/tutorial/05-contacts/)) waits in the same way; each
chapter says what cannot wait there. Changes to the lists themselves never
wait: renaming calendars and address books at a provider, creating, renaming or
deleting task lists and sections there, and managing members. The provider has
to be reachable for these; otherwise nothing changes, and Aperio says so.

A **new task** that waits is in its list at once, with its subtasks. You can
edit it and complete it like any other, and unlike one the provider already has,
you can move it to another list even now. If you delete it before it was sent,
nothing goes out, not even a subtask that still waited below it. If the provider
gave no clear answer when it was created, Aperio checks there, so that you do
not get it twice. In CalDAV and Exchange accounts it recognizes the task for
certain. If all it finds in another account is one with the same title and other
content, it asks you. If the provider refuses it, it is only in the list of
pending changes from then on. It gets a notification sound of its own once it
has arrived.

A task whose **move to another list** waits stands in the new list at once, with
its subtasks. In the old list Aperio hides it on this device; other devices show
it there until the move has arrived. Each task has its own entry in the list of
pending changes. If you discard one, its task is back in the old list, and the
tasks above it stay there too, as do its subtasks that are still waiting to
move. If the provider refuses a task, that one also stays in the old list with
the tasks above it. If somebody else changes the task in the old list meanwhile,
that change comes along. If you both changed the same field, your version counts
in the new list, and Aperio asks you before it deletes the task in the old list.

While the check-off of a **repeating task** waits, the task shows as completed.
Its next due date appears once the check-off has arrived. If you reopen the task
before that, none is created. If somebody else has completed the same due date
meanwhile, the next one stays open. If you delete the task before its check-off
has arrived, a provider that moves it on to the next due date by itself deletes
the whole repeating task. If you move it to another list before that, the
check-off goes with it: the task is completed in the new list, and its next due
date appears there.

After the check-off Aperio creates something else at the provider: the next due
date or, where the provider moves the task on by itself, an entry under
**Done**. If only this second step does not arrive, it waits and has its own
entry in the list.

### The list of pending changes

**Settings → Pending changes** shows everything that has not arrived yet, by
account, and the last changes that had to wait and arrived. Each entry says
what it changes, why it is waiting and when Aperio tries next. There you can:

- **Try now**, without waiting for the pause to end. This also works for a
  change that was refused.
- **Discard** what you do not want after all. Aperio then shows the provider's
  version again.
- **Decide** where both sides changed the same thing: **Send my change** or
  **Keep the provider's version**. The entry names both.
- **Open task**, **Open event** or **Open contact**.
- **Pause** an account and **resume** it later. While it is paused, Aperio
  sends no waiting change there by itself; it is still shown and refreshed.

When a waiting change arrives, fails or needs your decision, Aperio says so
once. That includes what Aperio changes by itself, such as carrying tasks over
to today in the morning. If Aperio is not in front then, a notification says
what failed or needs you; on a Windows computer and on the phone it opens the
list.

The button for refreshing says how many changes are pending and when Aperio
tries again: on the computer **External data** in the toolbar (`F5` presses it
from anywhere), on the phone the button for refreshing and syncing at the top.
How many failed or are waiting for you is also a number, on that button on the
computer and on the **Settings** tab on the phone.

> **On this device only:** your other devices see a waiting change once it has
> reached the provider. On the computer, Aperio only sends it while it is
> running: if you quit it while something is still waiting, it asks first. The
> phone goes on afterwards, see [Mobile app](/guides/mobile/). When you remove
> an account, the question says how many changes have not arrived there yet;
> they are then not sent any more.

## Summary

You can create, check off, schedule and repeat tasks, and assign them in
shared lists. In the next chapter you'll set up your address book.
