import { goneFields, type InvitationSendOffer, readGoneOccurrences } from './invitationSend';
import type { MeetingQuestion } from './meetingRemoval';
import { isProviderOverride, occurrenceOfSeries, seriesIdOf } from './recurrence';
import {
  type FollowingDeleted,
  planSeriesSplit,
  readSeriesRows,
  type SeriesRows,
  type SeriesRowsRequest,
} from './seriesSplit';
import type { CalendarEvent } from './types';

/** What a deletion says beside the event. */
interface DeletionOptions {
  /** The event's meeting goes with it. */
  withMeeting?: boolean;
}

type Shown = Promise<CalendarEvent | null>;

/** The app's way to its host, as a deletion needs it. */
export interface EventDeletionHost {
  /** The stored event `id` names, a series by its master; `null` where there is none. */
  event: (id: string, calendarId: string) => Shown;
  seriesRows: (request: SeriesRowsRequest) => Promise<SeriesRows<CalendarEvent>>;
  /** A series' changed occurrences, as a send of its invitation reads them. */
  invitationRows: (meeting: CalendarEvent) => Promise<CalendarEvent[]>;
  /** The meeting to ask about where `ev` is deleted. */
  meetingToo: (ev: CalendarEvent) => Promise<MeetingQuestion | null>;
  remove: (
    id: string,
    calendarId: string,
    sendCancellations: boolean,
    options: DeletionOptions,
  ) => Shown;
  skip: (
    seriesId: string,
    occurrence: string,
    calendarId: string,
    sendCancellations: boolean,
    options: DeletionOptions,
  ) => Shown;
  update: (event: CalendarEvent) => Promise<CalendarEvent>;
  /** Note a read that failed; the deletion goes on. */
  warn: (what: string, err: unknown) => void;
}

type Offer = InvitationSendOffer<CalendarEvent>;
type Listener = (offer: Offer) => void;

/** Where the whole series is to be deleted already, a cut would keep its start. One
 *  whose deletion you are asked about is not decided here: the host refuses the cut. */
const goesAnyway = (master: CalendarEvent) =>
  !master.recurrence?.rrule || master.pending === 'deleting';

/**
 * The deletions the user asks for, over the app's way to its host: an event, one
 * occurrence of a series, or an occurrence and all after it.
 *
 * Each offers what a meeting invited by file has to tell its guests once it landed
 * (DESIGN-invitation-file.md, stage 7): the cancellation of a deleted meeting, or of
 * the one occurrence taken out of a series. A delete starts in the editor, the views'
 * context menus and the chips; one listener takes the offers.
 */
export function eventDeletions(host: EventDeletionHost) {
  const listeners = new Set<Listener>();

  /** Listen for offers; the returned function stops it. */
  function onInvitationSendOffer(listener: Listener): () => void {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }

  /** Offer a send once whatever the action closes has closed: the editor or screen a
   *  delete started from closes right after it, and with it the top frame — which would
   *  otherwise be this offer. */
  function offerInvitationSend(offer: Offer): void {
    setTimeout(() => {
      for (const listener of listeners) listener(offer);
    }, 0);
  }

  /** The stored meeting `id` names, where a send could be offered for it:
   *  invited by file, with guests, the account's own. A failed read offers
   *  nothing; the delete goes on. */
  async function byFileMeeting(id: string, calendarId: string): Shown {
    try {
      const event = await host.event(id, calendarId);
      return event &&
        event.invites_by_file === true &&
        event.attendees.length > 0 &&
        event.organized_elsewhere !== true
        ? event
        : null;
    } catch (err) {
      host.warn('reading a meeting before its delete failed', err);
      return null;
    }
  }

  /** The changed occurrences with guests of their own that a deletion takes, from
   *  `fromIso` on, read before it does as a send reads them; where they cannot be read,
   *  the cancellation of the series still goes out and says so. */
  const changedOccurrences = (meeting: CalendarEvent, fromIso: string | null) => {
    const step = fromIso == null ? 'delete' : 'cut';
    return readGoneOccurrences(
      meeting,
      fromIso,
      () => host.invitationRows(meeting),
      (err) => host.warn(`reading a series' occurrences before its ${step} failed`, err),
    );
  };

  /**
   * A delete the user asked for. A meeting invited by file is read first — the
   * cancellation needs its UID and guests, which the delete takes away — and
   * once it is deleted, its cancellation is offered. A series' changed
   * occurrences are read too: their own guests, who never had the series'
   * file, get their cancellation in the same send.
   *
   * The event comes back where its deletion waits for the provider, for the caller
   * to say (`deletedOrWaiting`); nothing is offered then, as it still stands.
   */
  async function deleteEventByUser(
    id: string,
    calendarId: string,
    sendCancellations = false,
    options: DeletionOptions = {},
  ): Shown {
    const meeting = await byFileMeeting(id, calendarId);
    const gone = meeting ? await changedOccurrences(meeting, null) : null;
    const shown = await host.remove(id, calendarId, sendCancellations, options);
    if (meeting && shown == null) {
      offerInvitationSend({
        event: meeting,
        offer: 'cancel',
        ...(gone ? goneFields(gone) : {}),
      });
    }
    return shown;
  }

  /**
   * One occurrence the user took out of a series. A series invited by file is
   * offered the cancellation of that occurrence alone once the gap is written
   * (Toni, 2026-11-29: "Absage nur dieses Vorkommens"), to its guests: `row` is
   * the occurrence as the user saw it — a changed occurrence's own row, with
   * its own guests — else the series at that slot. What comes back is as for
   * {@link deleteEventByUser}.
   */
  async function skipOccurrenceByUser(
    seriesId: string,
    occurrence: string,
    calendarId: string,
    sendCancellations: boolean,
    row: CalendarEvent | undefined,
    options: DeletionOptions = {},
  ): Shown {
    const meeting = await byFileMeeting(seriesId, calendarId);
    const shown = await host.skip(seriesId, occurrence, calendarId, sendCancellations, options);
    if (!meeting || shown != null) return shown;
    // A changed occurrence's own row, with its own guests and times; any other
    // row the user acted on may be the series itself (the phone's editor
    // holds it), whose start is not this occurrence's (review round 1).
    const cancelled =
      row != null && isProviderOverride(row) ? row : occurrenceOfSeries(meeting, occurrence);
    // Nobody with an address to tell: nothing to offer (review round 1).
    if (!cancelled.attendees.some((entry) => entry.includes('@'))) return null;
    offerInvitationSend({
      event: meeting,
      offer: 'cancel',
      occurrence: { slot: occurrence, row: cancelled },
    });
    return null;
  }

  async function wholeSeriesGoes(master: CalendarEvent, occurrenceIso: string): Promise<boolean> {
    if (goesAnyway(master)) return true;
    const { rows } = await readSeriesRows(master, host.seriesRows);
    return planSeriesSplit(master, occurrenceIso, rows)?.kind === 'whole';
  }

  /**
   * The meeting that goes with the deletion of `occurrenceIso` and all after it: only
   * where that takes the whole series, as one it leaves standing keeps its meeting.
   * `null` where that cannot be read: the deletion says itself what is wrong.
   */
  async function meetingOfFollowing(
    ev: CalendarEvent,
    occurrenceIso: string,
  ): Promise<MeetingQuestion | null> {
    const meeting = await host.meetingToo(ev);
    if (meeting == null) return null;
    try {
      const master = await host.event(seriesIdOf(ev), ev.calendar_id);
      if (master == null) return null;
      return (await wholeSeriesGoes(master, occurrenceIso)) ? meeting : null;
    } catch (err) {
      host.warn('reading whether a cut takes the whole series failed', err);
      return null;
    }
  }

  /**
   * "Delete this and all following occurrences": truncate the master series so it
   * ends just before `occurrenceIso`, keeping the earlier occurrences.
   *
   * The expanded occurrence row carries the master's recurrence but NOT the
   * master's own start/fields (its `start` is the occurrence's), so we fetch the
   * master (passing the owning calendar so an EXTERNAL master resolves via the SWR
   * cache), set its recurrence `UNTIL` one second before the cutoff, and write it
   * back through the normal update path. Where the provider cannot take that now,
   * the cut waits: the series is shown without what follows until it is sent, and
   * what comes back is marked. `sendCancellations` asks the provider to notify
   * attendees of the change.
   *
   * When nothing the calendar shows comes before the cutoff — the first
   * occurrence, or every earlier one deleted, counting the occurrences the
   * provider keeps as rows of their own (decision 125) — there is nothing to
   * keep, and the series is DELETED (decision 118). Truncating it wrote a rule that
   * ends before it starts: the views showed nothing, but the reminders fell back to
   * the series start and went on ringing, on every device. The delete also retires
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
  async function deleteThisAndFuture(
    ev: CalendarEvent,
    occurrenceIso: string,
    sendCancellations: boolean,
    withMeeting = false,
  ): Promise<FollowingDeleted<CalendarEvent>> {
    const seriesId = seriesIdOf(ev);
    const master = await host.event(seriesId, ev.calendar_id);
    if (master == null) {
      throw new Error(
        `Could not load the recurring series "${ev.title}" to truncate it; ` +
          'no changes were made.',
      );
    }
    const deleteWhole = async (): Promise<FollowingDeleted<CalendarEvent>> => ({
      outcome: 'deleted',
      shown: await deleteEventByUser(seriesId, ev.calendar_id, sendCancellations, {
        withMeeting,
      }),
    });
    if (goesAnyway(master) || master.recurrence == null) return deleteWhole();
    // With the rows the provider keeps for single occurrences: an occurrence
    // changed in Outlook is listed among the master's exceptions, and only its
    // own row says it is still there (decision 125).
    const { rows } = await readSeriesRows(master, host.seriesRows);
    const plan = planSeriesSplit(master, occurrenceIso, rows);
    if (plan == null) {
      throw new Error(
        `Could not read where to cut the recurring series "${ev.title}"; ` +
          'no changes were made.',
      );
    }
    if (plan.kind === 'whole') return deleteWhole();
    const byFile = master.invites_by_file === true && master.attendees.length > 0;
    const gone = byFile ? await changedOccurrences(master, occurrenceIso) : null;
    // The core lets none wait whose guests are told by file: they are told below.
    const saved = await host.update({
      ...master,
      recurrence: { ...master.recurrence, rrule: plan.headRule },
      send_invitations: sendCancellations,
      // Ask the adapter to drop any provider-side override in the dropped tail
      // (CalDAV/iCloud + Google) so it doesn't survive as a ghost occurrence.
      truncate_tail_overrides: true,
    });
    // A series invited by file: the guests hear of the shorter series by an
    // update, whose file ends it where it now ends (stage 7); the guests of a
    // changed occurrence the cut took, who never had the series' file, get
    // its cancellation in the same send.
    if (gone) {
      offerInvitationSend({ event: saved, offer: 'update', ...goneFields(gone) });
    }
    return { outcome: 'truncated', shown: saved };
  }

  return {
    onInvitationSendOffer,
    deleteEventByUser,
    skipOccurrenceByUser,
    meetingOfFollowing,
    deleteThisAndFuture,
  };
}
