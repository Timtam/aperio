import {
  goesBy,
  errorWireText,
  eventWriteFailureReason,
  localDateKey,
  newEventZones,
  taskActions,
  writeNeverLanded,
} from '@aperio/shared';
import type { Task } from '@aperio/shared';

import i18n from '../../i18n';
import CalFfi from '../../modules/cal-ffi';
import { createEvent, listCalendars } from '../api/calendar';
import { createTask, getTasks, listTaskLists } from '../api/client';
import { logLine } from '../api/logs';
import { scheduleBackgroundPush } from '../api/syncTriggers';
import { readLastUsedCalendar } from './lastUsedCalendar';
import { readLastUsedTaskList } from './lastUsedTaskList';
import { noteRequest, tellOfRequest } from './requestNotice';
import { checkOff } from './taskToggle';

// The app's end of the action queue — requests other processes leave for it.
//
// Two write into it today: the home-screen widget's checkbox, and Siri via the
// app-target intents. Neither can do the work itself, and for the same reason.
//
// A widget button cannot complete a task itself. Completion in Aperio cascades
// to parents and children, self-assigns on shared lists, advances a recurring
// series, appends to the event log and queues a sync push — the app's rules over
// the Rust core, none of it reachable from an extension process with a few tens
// of megabytes and no bridge.
//
// So the widget records the REQUEST and this drains it, through
// `checkOff` — the one shared check-off path every other surface uses.
// That matters beyond tidiness: the check-off MODE is a synced setting, and
// under "cycle" one tap moves open → in progress → done rather than straight to
// done. Sending the widget's taps anywhere else would make it the one surface
// that ignores the user's own setting.

const actions = () => taskActions(i18n.t, i18n.language, scheduleBackgroundPush);

/** One queued request, as `WidgetActionStore` hands it over. */
interface QueuedAction {
  /** The queue file's name, for clearing exactly this one. A UUID: what a spoken
   *  request asks for is named by it, and created once however often it is asked. */
  id: string;
  version: number;
  /** `toggle` — advance a task one step, whatever the check-off mode says that
   *  is. Deliberately not "complete": the caller asks for the same thing a tap
   *  in the app asks for, and the app decides what it means.
   *
   *  `createEvent` — make an event from a spoken title and time.
   *
   *  `createTask` — make a task from a spoken title. */
  action: string;
  at: string;
  /** `toggle` only. */
  itemId?: string;
  containerId?: string;
  /** `createEvent` and `createTask`. */
  title?: string;
  /** `createEvent` only. RFC-3339, as Siri resolved the spoken time. */
  startsAt?: string;
  /** `createEvent` only: the device's zone when the speaker spoke
   *  (`TimeZone.current.identifier`), so a request drained after the phone
   *  changed zone keeps the clock it was spoken on. Absent from a request an
   *  older build queued; the zone the phone is on now stands in for it. */
  zone?: string;
  /** `createTask` only, and optional even there — Siri does not ask for a day,
   *  so a spoken task lands in the backlog unless a hand-built shortcut set
   *  one. */
  scheduledAt?: string;
  /** Where it goes. ABSENT means the speaker answered "Default", which is the
   *  intent's way of saying "decide for me" — the app then falls back to the
   *  last-used container, exactly as it did before there was a choice at all. */
  calendarId?: string;
  listId?: string;
}

/** The shape this build understands. An action from a newer widget is dropped
 *  rather than guessed at — app and extension update together, but the queue
 *  survives the update between them. */
const SUPPORTED_VERSION = 1;

/** The tasks a request can name. */
interface Catalogue {
  tasks: Task[];
  /** The lists that could not be read. */
  unread: Set<string>;
}

async function readCatalogue(): Promise<Catalogue> {
  const unread = new Set<string>();
  const lists = await listTaskLists();
  const tasks = await Promise.all(
    lists.map((l) =>
      getTasks(l.id).catch(() => {
        unread.add(l.id);
        return [] as Task[];
      }),
    ),
  );
  return { tasks: tasks.flat(), unread };
}

async function readPending(): Promise<QueuedAction[]> {
  try {
    const raw = JSON.parse(await CalFfi.pendingWidgetActionsJson()) as QueuedAction[];
    return Array.isArray(raw) ? raw : [];
  } catch {
    return [];
  }
}

// Set when a drain actually changed something, cleared when the app has been
// told. A module flag rather than a return value, because the pass that applies
// a tap is often the BACKGROUND one — no React alive to hear about it — and the
// views still have to learn of it when the app next comes forward. Without this,
// ticking on the lock screen overnight would leave the task showing as open in
// the app until something else happened to refetch.
let appliedUnseen = false;

/** Whether a drain has applied something since this was last called. Reading
 *  clears it. */
export function consumeQueuedActionsApplied(): boolean {
  const seen = appliedUnseen;
  appliedUnseen = false;
  return seen;
}

// One drain at a time. Unlike the snapshot's guard there is no `rerun`: the
// queue is drained to empty every pass, so a trigger arriving mid-drain has
// nothing left to do that this pass will not already have done.
let draining = false;

/** There is nothing a spoken request could be created in. */
class NoHome extends Error {}

/** Where it could go was not readable: nothing was asked for yet. */
class HomeUnread extends Error {}
const unread = (err: unknown): never => {
  throw new HomeUnread(errorWireText(err));
};

/** Say what became of a spoken request that failed. Whether it stays queued. */
async function spokenFailed(action: QueuedAction, err: unknown): Promise<boolean> {
  void logLine('warn', `queued ${action.action} failed: ${errorWireText(err)}`);
  if (err instanceof HomeUnread) return true;
  const what = action.action === 'createTask' ? 'task' : 'event';
  const say = (how: string) =>
    i18n.t(`mobile.spoken.${what}.${how}`, {
      title: action.title?.trim(),
      reason: eventWriteFailureReason(err, i18n.t),
    });
  await tellOfRequest(
    action.id,
    say(err instanceof NoHome ? 'nowhere' : writeNeverLanded(err) ? 'failed' : 'unsure'),
  );
  return false;
}

/**
 * Perform every queued request, then clear it. Never throws.
 *
 * A tap is cleared after being ATTEMPTED, not only after succeeding. One that
 * cannot be carried out — the task deleted meanwhile, its list gone — would
 * otherwise sit in the queue forever, and because the widget hides anything
 * queued, that row would stay invisible for good. Where the provider cannot
 * take it now it waits with the pending changes, and what it turns away stays
 * there as failed. Only a task whose list could not be read is looked for once
 * more.
 *
 * What was asked of Siri goes the same way once the calendars and lists it can go
 * to are read. What fails all the same, with none it could go to for instance, is
 * said (`requestNotice.ts`).
 *
 * Returns true when something was applied, so the caller knows the snapshot is
 * now out of date.
 */
export async function drainQueuedActions(): Promise<boolean> {
  if (draining) return false;
  draining = true;
  try {
    const pending = await readPending();
    if (pending.length === 0) return false;

    // The task catalogue is only needed to find the tapped task, so it is
    // loaded only when a tap is actually queued — a spoken "new event" must not
    // pay for a full fan-out, nor be dropped because one failed.
    let catalogue: Catalogue | null = null;

    let applied = false;
    for (const action of pending) {
      if (action.action === 'toggle' && catalogue == null) {
        try {
          catalogue = await readCatalogue();
        } catch {
          // Could not read the catalogue at all — leave the taps for the next
          // pass rather than clearing what was not even attempted.
          continue;
        }
      }
      try {
        if (
          action.version === SUPPORTED_VERSION &&
          action.action === 'toggle' &&
          catalogue != null
        ) {
          const { tasks, unread: listsUnread } = catalogue;
          // `itemId` is optional on the union — a `toggle` without one is a
          // malformed entry, not a task that happens to be missing.
          const task = tasks.find((t) => goesBy(t, action.itemId ?? ''));
          const list = action.containerId;
          if (task == null && list != null && listsUnread.has(list)) continue;
          // Gone, or already terminal: both are a state the tap cannot improve
          // on, so neither is a failure.
          if (task != null && task.status !== 'completed' && task.status !== 'cancelled') {
            // Reads the synced check-off mode fresh and applies the cascade —
            // exactly what a tap on the row in the app would have done.
            // Counted before: one that failed may have changed some of the family.
            applied = true;
            appliedUnseen = true;
            // The next tap may be on the same family, which stands otherwise now.
            catalogue = null;
            await checkOff(task, actions(), 'widget');
          }
        } else if (action.version === SUPPORTED_VERSION && action.action === 'createEvent') {
          if (await createSpokenEvent(action)) {
            applied = true;
            appliedUnseen = true;
          }
        } else if (action.version === SUPPORTED_VERSION && action.action === 'createTask') {
          if (await createSpokenTask(action)) {
            applied = true;
            appliedUnseen = true;
          }
        }
      } catch (err) {
        if (action.action !== 'toggle' && (await spokenFailed(action, err).catch(() => false))) {
          continue;
        }
      }
      await CalFfi.clearWidgetAction(action.id).catch(() => undefined);
    }
    return applied;
  } catch {
    return false;
  } finally {
    draining = false;
  }
}

/** How long a spoken event runs. Siri gives a moment, not a span — there is no
 *  duration in the phrase and asking for one would make every dictation two
 *  questions longer. An hour is the ordinary appointment; the editor is one tap
 *  away for the rest. */
const SPOKEN_EVENT_MINUTES = 60;

/**
 * Create the event a voice request asked for.
 *
 * The calendar is the one the speaker NAMED. Falling back only when they did
 * not: to the last-used calendar, then to the first writable one, because "no
 * calendar chosen yet" must not swallow the request.
 *
 * That fallback used to be the whole story, and it was the wrong story. The
 * last-used calendar is whatever was last touched in the EDITOR — a fine
 * default for a button standing next to a calendar picker, and a bad one for a
 * sentence spoken across the room, where the event kept landing somewhere the
 * speaker had not chosen and could not see.
 *
 * A named calendar that no longer exists is deliberately NOT an error. It
 * cannot be asked about again — the utterance is over — so the request lands on
 * the default rather than being dropped in silence.
 */
async function createSpokenEvent(action: QueuedAction): Promise<boolean> {
  const title = action.title?.trim();
  const start = action.startsAt ? new Date(action.startsAt) : null;
  if (!title || start == null || Number.isNaN(start.getTime())) return false;

  const calendars = await listCalendars().catch(unread);
  const writable = calendars.filter((c) => !c.read_only);
  if (writable.length === 0) throw new NoHome();
  const spoken = action.calendarId ? writable.find((c) => c.id === action.calendarId) : undefined;
  const preferred = spoken ? null : await readLastUsedCalendar().catch(() => null);
  const target = spoken ?? writable.find((c) => c.id === preferred) ?? writable[0]!;

  const made = await createEvent({
    calendar_id: target.id,
    title,
    description: null,
    location: null,
    start: start.toISOString(),
    end: new Date(start.getTime() + SPOKEN_EVENT_MINUTES * 60_000).toISOString(),
    all_day: false,
    recurrence: null,
    // The zone the phone was on when the speaker spoke, as the core gives it
    // for this calendar, at both edges, or none (E1, T10): the quick add's
    // rule.
    ...newEventZones(target, action.zone),
    color_label: null,
    reminders: [],
    sound: null,
    attendees: [],
    // A spoken request has no reminder field (title, time, calendar only), so
    // the calendar's default-reminder mode decides whether the appointment
    // carries the defaults — the same rule as the quick-add.
    use_calendar_defaults: true,
    may_wait: true,
    by: 'widget',
    request: action.id,
  });
  noteRequest('event', made);
  return true;
}

/**
 * Create the task a voice request asked for.
 *
 * The list is picked the same way the calendar is: the one named, else the last
 * one used, else the first that exists.
 *
 * Defaults match quick-add rather than the full editor — open, medium priority,
 * medium effort — because that is the surface this most resembles: a title and
 * a home, with everything else left for later.
 */
async function createSpokenTask(action: QueuedAction): Promise<boolean> {
  const title = action.title?.trim();
  if (!title) return false;

  const lists = (await listTaskLists().catch(unread)).filter((l) => !l.read_only);
  if (lists.length === 0) throw new NoHome();
  const spoken = action.listId ? lists.find((l) => l.id === action.listId) : undefined;
  const preferred = spoken ? null : await readLastUsedTaskList().catch(() => null);
  const target = spoken ?? lists.find((l) => l.id === preferred) ?? lists[0]!;

  const asked = action.scheduledAt ? new Date(action.scheduledAt) : null;
  const day = asked != null && !Number.isNaN(asked.getTime()) ? asked : null;

  const made = await createTask(
    {
      list_id: target.id,
      title,
      description: null,
      status: 'open',
      priority: 'medium',
      effort: 'medium',
      // The DAY only, never the time — and `localDateKey`, never the UTC date,
      // or a task asked for late in the evening lands on tomorrow.
      //
      // Dropping the time is deliberate. An iOS date parameter always carries
      // one, and a shortcut built by picking a day alone hands over midnight;
      // storing that would turn "sometime on Tuesday" into a task due at 00:00.
      // A day with no time is the shape quick-add produces too.
      scheduled_date: day ? localDateKey(day) : null,
      scheduled_time: null,
      deadline_date: null,
      deadline_time: null,
      deadline_reminder_days: null,
      recurrence: null,
      parent_id: null,
      section_id: null,
      color_label: null,
      reminders: [],
      assignees: [],
      sound: null,
    },
    { by: 'widget', asked: action.id },
  );
  noteRequest('task', made);
  return true;
}
