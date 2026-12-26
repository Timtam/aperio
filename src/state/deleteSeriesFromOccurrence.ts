import type { CalendarEvent } from '../api/types';
import { getEventById, getSeriesRows, invitationSeriesRows, updateEvent } from '../api/client';
import {
  type FollowingDeleted,
  goneFields,
  type MeetingQuestion,
  planSeriesSplit,
  readGoneOccurrences,
  readSeriesRows,
  seriesIdOf,
} from '@aperio/shared';
import { deleteEventByUser, offerInvitationSend } from './invitationSendOffers';
import { meetingToo } from './meetingToo';

/**
 * The meeting that goes with the deletion of `occurrenceIso` and all after it: only
 * where that takes the whole series, as one it leaves standing keeps its meeting.
 * `null` where that cannot be read: the deletion says itself what is wrong.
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
    console.warn('reading whether a cut takes the whole series failed', err);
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
 * ends just before `occurrenceIso`, keeping the earlier occurrences.
 *
 * The expanded occurrence row carries the master's recurrence but NOT the
 * master's own start/fields (its `start` is the occurrence's), so we fetch the
 * master (passing the owning calendar so an EXTERNAL master resolves via the SWR
 * cache), set its recurrence `UNTIL` one second before the cutoff, and write it
 * back through the normal update path — no new backend surface. Where the
 * provider cannot take that now, the cut waits: the series is shown without
 * what follows until it is sent, and what comes back is marked.
 * `sendCancellations` asks the provider to notify attendees of the change.
 *
 * When nothing the calendar shows comes before the cutoff — the first
 * occurrence, or every earlier one deleted, counting the occurrences the
 * provider keeps as rows of their own (decision 125) — there is nothing to
 * keep, and the series is DELETED (decision 118). Truncating it wrote a rule that ends before
 * it starts: the views showed nothing, but the reminders fell back to the
 * series start and went on ringing, on every device. The delete also retires
 * whatever Aperio keeps under the series' id — private reminders, the group
 * membership — as any delete does, and with `withMeeting` its meeting
 * ({@link meetingOfFollowing}). Which of the two happened is returned, so the
 * caller can say it.
 *
 * If the master genuinely carries no recurrence, this degrades to a plain delete
 * of that single event. But a master we could NOT load (null) is a HARD ERROR,
 * never a fall-through to a whole-series delete: conflating "couldn't fetch" with
 * "no recurrence" would silently wipe the earlier occurrences the user meant to
 * keep (and email a full cancellation), which is the exact opposite of the
 * intent. The caller surfaces the thrown message. So is a cutoff that cannot be
 * read: it would be written as the series' end.
 *
 * A cross-client single-occurrence modification synced in as a SEPARATE
 * RECURRENCE-ID override (CalDAV/iCloud + Google) would otherwise survive the
 * truncation as a ghost; the `truncate_tail_overrides` flag on the update asks
 * the adapter to drop the overrides in the dropped tail (CalDAV re-writes the
 * resource without them; Google cancels the tail instance events). EWS keeps
 * modified occurrences inline, so its truncation drops them for free; it reads
 * the flag to end the series on the day before the cut, on the series' clock
 * (decision 254).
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
  // With the rows the provider keeps for single occurrences: an occurrence
  // changed in Outlook is listed among the master's exceptions, and only its
  // own row says it is still there (decision 125).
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
  // before it as a send reads them (review round 1), for their own guests.
  const byFile = master.invites_by_file === true && master.attendees.length > 0;
  const gone = byFile
    ? await readGoneOccurrences(
        master,
        occurrenceIso,
        () => invitationSeriesRows(master),
        (err) => {
          console.warn("reading a series' occurrences before its cut failed", err);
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
  const saved = await updateEvent(cut, undefined, { mayWait: true });
  // A series invited by file: the guests hear of the shorter series by an
  // update, whose file ends it where it now ends (stage 7); the guests of a
  // changed occurrence the cut took, who never had the series' file, get
  // its cancellation in the same send.
  if (gone) {
    offerInvitationSend({ event: saved, offer: 'update', ...goneFields(gone) });
  }
  return { outcome: 'truncated', shown: saved };
}
