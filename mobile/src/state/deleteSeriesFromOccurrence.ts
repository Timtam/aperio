import {
  type FollowingDeleted,
  goneFields,
  type MeetingQuestion,
  planSeriesSplit,
  readGoneOccurrences,
  readSeriesRows,
  seriesIdOf,
} from '@aperio/shared';

import {
  CalendarEvent,
  getEventById,
  getSeriesRows,
  invitationSeriesRows,
  updateEvent,
} from '../api/calendar';
import { logLine } from '../api/logs';
import { deleteEventByUser, offerInvitationSend } from './invitationSendOffers';
import { meetingToo } from './meetingToo';

/**
 * The meeting that goes with the deletion of `occurrenceIso` and all after it: only
 * where that takes the whole series, as one it leaves standing keeps its meeting.
 * `null` where that cannot be read: the deletion says itself what is wrong. Mirrors the desktop.
 */
export async function meetingOfFollowing(
  ev: CalendarEvent,
  occurrenceIso: string,
): Promise<MeetingQuestion | null> {
  const meeting = await meetingToo(ev);
  if (meeting == null) return null;
  try {
    const master = await getEventById(seriesIdOf(ev), ev.calendar_id);
    if (master == null) return null;
    return (await wholeSeriesGoes(master, occurrenceIso)) ? meeting : null;
  } catch (err) {
    void logLine(
      'warn',
      `reading whether a cut takes the whole series failed: ${String(err)}`,
    );
    return null;
  }
}

/** Where the whole series is to be deleted already, a cut would keep its start. One
 *  whose deletion you are asked about is not decided here: the host refuses the cut. */
const goesAnyway = (master: CalendarEvent) =>
  !master.recurrence?.rrule || master.pending === 'deleting';

async function wholeSeriesGoes(master: CalendarEvent, occurrenceIso: string): Promise<boolean> {
  if (goesAnyway(master)) return true;
  const { rows } = await readSeriesRows(master, getSeriesRows);
  return planSeriesSplit(master, occurrenceIso, rows)?.kind === 'whole';
}

/**
 * "Delete this and all following occurrences": truncate the master series so it
 * ends just before `occurrenceIso`, keeping the earlier occurrences. Mirrors the
 * desktop `deleteThisAndFuture` — the expanded occurrence row carries the
 * master's recurrence but not its own start, so fetch the master (passing the
 * owning calendar so an EXTERNAL master resolves via the SWR cache), set its
 * recurrence `UNTIL` one second before the cutoff, and write it back through the
 * normal update path. `sendCancellations` asks the provider to notify attendees.
 * Where the provider cannot take that now, the cut waits: the series is shown
 * without what follows until it is sent, and what comes back is marked.
 *
 * When nothing the calendar shows comes before the cutoff — the first
 * occurrence, or every earlier one deleted, counting the occurrences the
 * provider keeps as rows of their own (125) — the series is DELETED instead
 * (decision 118): a truncation there wrote a rule that ends before it starts,
 * which the views hide and the reminders fall back from, ringing on at the
 * series start. With `withMeeting` its meeting goes too ({@link
 * meetingOfFollowing}). Which of the two happened is returned, so the caller can
 * say it.
 *
 * A master with genuinely no recurrence degrades to a plain delete, but a master
 * we could NOT load (null) is a HARD ERROR: conflating "couldn't fetch" with "no
 * recurrence" would delete the WHOLE series (wiping the earlier occurrences the
 * user meant to keep, plus emailing a full cancellation) — the opposite of intent.
 * So is a cutoff that cannot be read: it would be written as the series' end.
 *
 * A cross-client single-occurrence change synced in as a SEPARATE RECURRENCE-ID
 * override (CalDAV/iCloud + Google) is dropped by the adapter via the
 * `truncate_tail_overrides` flag on the update, so it doesn't survive as a ghost.
 * EWS keeps modified occurrences inline, so its truncation drops them for free;
 * it reads the flag to end the series on the day before the cut, on the series'
 * clock (decision 254).
 */
export async function deleteThisAndFuture(
  ev: CalendarEvent,
  occurrenceIso: string,
  sendCancellations: boolean,
  withMeeting = false,
): Promise<FollowingDeleted<CalendarEvent>> {
  const seriesId = seriesIdOf(ev);
  const master = await getEventById(seriesId, ev.calendar_id);
  if (master == null) {
    throw new Error(
      `Could not load the recurring series "${ev.title}" to truncate it; ` +
        'no changes were made.',
    );
  }
  const deleteWhole = async (): Promise<FollowingDeleted<CalendarEvent>> => ({
    outcome: 'deleted',
    shown: await deleteEventByUser(seriesId, ev.calendar_id, sendCancellations, {
      mayWait: true,
      withMeeting,
    }),
  });
  if (goesAnyway(master) || master.recurrence == null) return deleteWhole();
  // With the rows the provider keeps for single occurrences (decision 125).
  // Mirrors the desktop.
  const { rows } = await readSeriesRows(master, getSeriesRows);
  const plan = planSeriesSplit(master, occurrenceIso, rows);
  if (plan == null) {
    throw new Error(
      `Could not read where to cut the recurring series "${ev.title}"; ` +
        'no changes were made.',
    );
  }
  if (plan.kind === 'whole') return deleteWhole();
  // A series invited by file: the changed occurrences the cut takes, read
  // before it as a send reads them. Mirrors the desktop.
  const byFile = master.invites_by_file === true && master.attendees.length > 0;
  const gone = byFile
    ? await readGoneOccurrences(
        master,
        occurrenceIso,
        () => invitationSeriesRows(master),
        (err) => {
          void logLine('warn', `reading a series' occurrences before its cut failed: ${String(err)}`);
        },
      )
    : null;
  const cut: CalendarEvent = {
    ...master,
    recurrence: { ...master.recurrence, rrule: plan.headRule },
    send_invitations: sendCancellations,
    // Ask the adapter to drop any provider-side override in the dropped tail
    // (CalDAV/iCloud + Google) so it doesn't survive as a ghost occurrence.
    truncate_tail_overrides: true,
  };
  // The core lets none wait whose guests are told by file: they are told below.
  const saved = await updateEvent(cut, null, { mayWait: true });
  // A series invited by file: the guests hear of the shorter series by an
  // update, whose file ends it where it now ends (stage 7). Mirrors the
  // desktop.
  if (gone) {
    // The guests of a changed occurrence the cut took get its cancellation
    // in the same send. Mirrors the desktop.
    offerInvitationSend({ event: saved, offer: 'update', ...goneFields(gone) });
  }
  return { outcome: 'truncated', shown: saved };
}
