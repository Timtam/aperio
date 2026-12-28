import { Alert } from 'react-native';

import {
  cancellationNotice,
  declineSentence,
  eventWriteErrorMessage,
  invitationLocked,
  meetingTooMessage,
  notifierSentence,
  silentSentence,
  occurrenceIsoOf,
  seriesIdOf,
  type MeetingQuestion,
  type NoticeCalendar,
} from '@aperio/shared';

import { showEventScopeDialog } from './eventScopeDialog';
import { CalendarEvent } from '../api/calendar';
import { deleteEventByUser, skipOccurrenceByUser } from './invitationSendOffers';
import { deleteThisAndFuture, meetingOfFollowing } from './deleteSeriesFromOccurrence';
import { meetingToo } from './meetingToo';
import { deletedOrWaiting, followingDeletedOrWaiting } from './waitingWords';

// Shared event-delete confirmation with recurrence scope — the mobile analogue
// of the desktop EventDialog's delete-scope choice. A concrete occurrence of a
// recurring series offers "This occurrence only" (append its instant to the
// master's EXDATE via add_event_exdate) vs "Whole series" (delete the master); a
// single event gets a plain delete. Used by every calendar surface (the shared
// CalendarDayList for Week+Month, plus EventsScreen + AgendaScreen) so the scope
// logic lives in one place.

type Tr = (key: string, vars?: Record<string, unknown>) => string;

/** Which part of a series a delete reaches: the editor knows it already (the
 *  scope it was opened with), the calendar surfaces ask. */
export type DeleteScope = 'occurrence' | 'thisAndFuture' | 'series';

const SCOPE_LABEL: Record<DeleteScope, string> = {
  occurrence: 'dialogs.event.scope.occurrence',
  thisAndFuture: 'dialogs.event.scope.thisAndFuture',
  series: 'dialogs.event.scope.series',
};

/** Pop the delete-confirm for `ev`; on a successful mutation calls
 *  `onSuccess(announceMessage)`, on failure `onError(message)`.
 *
 *  `opts.calendar` is the event's calendar row. The shared rule
 *  (`cancellationNotice`, the desktop's too) decides what the delete asks:
 *  for a meeting the account ORGANIZES, with attendees, on a
 *  scheduling-capable provider, a whole-event/series delete becomes a
 *  three-way choice — cancel + notify attendees / remove without notifying /
 *  keep — where the provider can delete silently, and a confirmation that
 *  says who informs the attendees where it always does (decision 80a). An
 *  attendee's copy, a non-meeting event, or a non-scheduling provider gets a
 *  plain delete (no cancellation). Every calendar surface routes here so the
 *  logic lives in one place.
 *
 *  `opts.language` names the days of deleted occurrences a delete from one
 *  occurrence on brought back and could not delete again (decision 253).
 *
 *  `opts.scope` is the part of a series the delete reaches where it is known
 *  already: the editor's, chosen when it opened (Toni, 2026-11-30: "Umfang
 *  übernehmen", as the desktop editor does). Then the scope is not asked
 *  again; the delete is confirmed for that scope, and an organizer is asked
 *  whether to notify.
 *
 *  An event with a meeting Aperio can delete asks last whether that goes too
 *  (the desktop has a checkbox for it in the delete question). */
export function confirmDeleteEvent(
  ev: CalendarEvent,
  t: Tr,
  onSuccess: (message: string) => void,
  onError: (message: string) => void,
  opts: {
    calendar?: NoticeCalendar | null;
    language?: string;
    scope?: DeleteScope;
    /** Every question is answered, and the deletion goes out. */
    onStart?: () => void;
  } = {},
): void {
  const series = seriesIdOf(ev);
  // Non-null only for an expanded occurrence of a recurring series.
  const occurrence = occurrenceIsoOf(ev);

  // The message may depend on what the write did: "delete this and all
  // following" at the first occurrence deletes the whole series (118).
  const run = <R>(
    fn: () => Promise<R>,
    message: string | ((result: R) => string | Promise<string>),
  ) => {
    void (async () => {
      opts.onStart?.();
      try {
        const result = await fn();
        onSuccess(typeof message === 'function' ? await message(result) : message);
      } catch (err) {
        // The one place every mobile delete path reports from: a refusal is
        // said in words, not as "forbidden: reply-only-invitation: …".
        onError(eventWriteErrorMessage(err, t));
      }
    })();
  };

  // The last question of a deletion that can take a meeting along: once that is
  // answered, `go` deletes. A cancel deletes nothing.
  const withItsMeeting = async (
    found: Promise<MeetingQuestion | null>,
    go: (withMeeting: boolean) => void,
  ) => {
    const meeting = await found;
    if (meeting == null) {
      go(false);
      return;
    }
    Alert.alert(
      t('dialogs.meetingToo.title'),
      meetingTooMessage(meeting, ev.title, t),
      [
        { text: t('mobile.cancel'), style: 'cancel' },
        { text: t('dialogs.meetingToo.keep'), onPress: () => go(false) },
        {
          text: t('dialogs.meetingToo.delete'),
          style: 'destructive',
          onPress: () => go(true),
        },
      ],
      { cancelable: true },
    );
  };

  // Delete the whole event/series, optionally emailing a cancellation to the
  // attendees. Deleting a single occurrence (EXDATE) never notifies.
  const deleteWith = (sendCancellations: boolean) =>
    void withItsMeeting(meetingToo(ev), (withMeeting) =>
      run(
        () =>
          deleteEventByUser(series, ev.calendar_id, sendCancellations, {
            mayWait: true,
            withMeeting,
          }),
        (kept) =>
          deletedOrWaiting(
            sendCancellations
              ? t('dialogs.event.meetingCancelled', { title: ev.title })
              : t('dialogs.event.deleted', { title: ev.title }),
            kept,
            t,
          ),
      ),
    );

  // Remove just this occurrence: silent local skip, or (organizer) a per-
  // occurrence cancellation that emails the attendees.
  const removeOccurrence = (sendCancellations: boolean) =>
    void withItsMeeting(meetingToo(ev, 'occurrence'), (withMeeting) =>
      run(
        () =>
          skipOccurrenceByUser(series, occurrence!, ev.calendar_id, sendCancellations, ev, {
            mayWait: true,
            withMeeting,
          }),
        (kept) =>
          deletedOrWaiting(
            sendCancellations
              ? t('dialogs.event.occurrenceCancelled', { title: ev.title })
              : t('dialogs.event.occurrenceDeleted', { title: ev.title }),
            kept,
            t,
          ),
      ),
    );

  // Remove this occurrence AND all following ones: truncate the series, or
  // delete it when nothing comes before (decision 118).
  const removeThisAndFuture = (sendCancellations: boolean) =>
    void withItsMeeting(meetingOfFollowing(ev, occurrence!), (withMeeting) =>
      run(
        () => deleteThisAndFuture(ev, occurrence!, sendCancellations, withMeeting),
        (done) =>
          followingDeletedOrWaiting(done, ev.title, sendCancellations, t, opts.language ?? 'en'),
      ),
    );

  // One scope's delete, with or without the attendees told.
  const removeBy = (scope: DeleteScope, send: boolean) =>
    scope === 'occurrence'
      ? removeOccurrence(send)
      : scope === 'thisAndFuture'
        ? removeThisAndFuture(send)
        : deleteWith(send);

  // An organizer's second question, once the scope is known (Toni,
  // 2026-11-30: "zwei Fragen", as the desktop editor asks): keep, remove
  // without telling anyone, or cancel for the attendees — three buttons, a
  // native alert on both platforms.
  const notifyQuestion = (scope: DeleteScope) =>
    Alert.alert(
      t('dialogs.event.cancelChoice.title'),
      t(
        scope === 'occurrence'
          ? 'dialogs.event.cancelChoice.occurrenceMessage'
          : scope === 'thisAndFuture'
            ? 'dialogs.event.cancelChoice.thisAndFutureMessage'
            : 'dialogs.event.cancelChoice.message',
        { title: ev.title },
      ),
      [
        { text: t('mobile.cancel'), style: 'cancel' },
        {
          text: t('dialogs.event.cancelChoice.removeSilently'),
          style: 'destructive',
          onPress: () => removeBy(scope, false),
        },
        {
          text: t(
            scope === 'occurrence'
              ? 'dialogs.event.cancelChoice.cancelOccurrence'
              : scope === 'thisAndFuture'
                ? 'dialogs.event.cancelChoice.cancelThisAndFuture'
                : 'dialogs.event.cancelChoice.cancelMeeting',
          ),
          style: 'destructive',
          onPress: () => removeBy(scope, true),
        },
      ],
      { cancelable: true },
    );

  // A delete whose scope is known (the editor's): confirmed for that scope
  // alone, with the sentence about who is told where there is one.
  const scopedConfirm = (scope: DeleteScope, extra: string, run: () => void) =>
    Alert.alert(
      t('dialogs.confirm.deleteEventTitle'),
      `${t('dialogs.confirm.deleteEventMessage', { title: ev.title })} ${t(
        'dialogs.event.scope.label',
      )}: ${t(SCOPE_LABEL[scope])}.${extra ? ` ${extra}` : ''}`,
      [
        { text: t('mobile.cancel'), style: 'cancel' },
        { text: t('dialogs.event.delete'), style: 'destructive', onPress: run },
      ],
      { cancelable: true },
    );

  // Recurring-occurrence delete: the scope first (the shared chooser — a
  // native alert on iOS, the app's own dialog on Android, which shows only
  // three buttons in a native one; Toni, 2026-11-30), then for an organizer
  // whether to notify (`notifyQuestion`). Where the editor knows the scope,
  // it is not asked again.
  const occurrenceAlert = (organizer: boolean) =>
    organizer
      ? opts.scope
        ? notifyQuestion(opts.scope)
        : showEventScopeDialog({
            title: t('dialogs.deleteScope.title'),
            message: t('dialogs.deleteScope.message', { title: ev.title }),
            cancelLabel: t('dialogs.deleteScope.cancel'),
            options: (['occurrence', 'thisAndFuture', 'series'] as const).map((scope) => ({
              key: scope,
              label: t(`dialogs.deleteScope.${scope}`),
              run: () => notifyQuestion(scope),
            })),
          })
      : opts.scope
        ? scopedConfirm(
            opts.scope,
            invitationLocked(opts.calendar, ev) || saysNobodyIsTold() ? deleteSentence() : '',
            opts.scope === 'series'
              ? () => deleteWith(notice !== 'byFile' && ev.attendees.length > 0)
              : () => removeBy(opts.scope!, false),
          )
        : showEventScopeDialog({
          title: t('dialogs.confirm.deleteEventTitle'),
          message: `${t('dialogs.confirm.deleteEventMessage', { title: ev.title })}${
            invitationLocked(opts.calendar, ev) || saysNobodyIsTold()
              ? ` ${deleteSentence()}`
              : ''
          }`,
          cancelLabel: t('mobile.cancel'),
          options: [
            {
              key: 'occurrence',
              label: t('dialogs.event.scope.occurrence'),
              run: () => removeOccurrence(false),
            },
            ...(invitationLocked(opts.calendar, ev)
              ? []
              : [
                  {
                    key: 'thisAndFuture',
                    label: t('dialogs.event.scope.thisAndFuture'),
                    run: () => removeThisAndFuture(false),
                  },
                ]),
            {
              // A whole-series delete can still email a cancellation; the
              // adapters tolerate send-cancellations from a non-organizer (fall
              // back to a plain delete), so `attendees > 0` is safe here. A
              // meeting invited by file never asks its provider: Aperio offers
              // its own cancellation after the delete (review round 6).
              key: 'series',
              label: t('dialogs.event.scope.series'),
              destructive: true,
              run: () => deleteWith(notice !== 'byFile' && ev.attendees.length > 0),
            },
          ],
        });

  const choiceAlert = () => notifyQuestion('series');

  // The PROVIDER decides, so no notify/silent choice it would not keep: the
  // sentence says what it will do, and every scope carries the same `send`.
  // `send` is true where it cancels for the attendees whatever it is asked
  // (iCloud, Microsoft 365, decision 80a) and false where the event keeps it
  // out of its scheduling altogether (98) — asking it to send would ask for
  // what nobody does.
  const providerDecidesOccurrenceDialog = (sentence: string, send: boolean) =>
    opts.scope
      ? send
        ? scopedAlways(opts.scope, sentence)
        : scopedConfirm(opts.scope, sentence, () => removeBy(opts.scope!, false))
      : showEventScopeDialog({
      title: t('dialogs.deleteScope.title'),
      message: `${t('dialogs.deleteScope.message', { title: ev.title })} ${sentence}`,
      cancelLabel: t('dialogs.deleteScope.cancel'),
      options: [
        {
          key: 'occurrence',
          label: t('dialogs.deleteScope.occurrence'),
          destructive: true,
          run: () => removeOccurrence(send),
        },
        {
          key: 'thisAndFuture',
          label: t('dialogs.deleteScope.thisAndFuture'),
          destructive: true,
          run: () => removeThisAndFuture(send),
        },
        {
          key: 'series',
          label: t('dialogs.deleteScope.series'),
          destructive: true,
          run: () => deleteWith(send),
        },
      ],
    });

  // The provider cancels for the attendees whatever it is asked (80a), for
  // the scope the editor knows: one button that says so.
  const scopedAlways = (scope: DeleteScope, sentence: string) =>
    Alert.alert(
      t('dialogs.event.cancelChoice.title'),
      t(
        scope === 'occurrence'
          ? 'dialogs.event.cancelChoice.alwaysOccurrenceMessage'
          : scope === 'thisAndFuture'
            ? 'dialogs.event.cancelChoice.alwaysThisAndFutureMessage'
            : 'dialogs.event.cancelChoice.alwaysMessage',
        { title: ev.title, sentence },
      ),
      [
        { text: t('mobile.cancel'), style: 'cancel' },
        {
          text: t(
            scope === 'occurrence'
              ? 'dialogs.event.cancelChoice.cancelOccurrence'
              : scope === 'thisAndFuture'
                ? 'dialogs.event.cancelChoice.cancelThisAndFuture'
                : 'dialogs.event.cancelChoice.cancelMeeting',
          ),
          style: 'destructive',
          onPress: () => removeBy(scope, true),
        },
      ],
      { cancelable: true },
    );

  const alwaysAlert = (sentence: string) =>
    Alert.alert(
      t('dialogs.event.cancelChoice.title'),
      t('dialogs.event.cancelChoice.alwaysMessage', { title: ev.title, sentence }),
      [
        { text: t('mobile.cancel'), style: 'cancel' },
        {
          text: t('dialogs.event.cancelChoice.cancelMeeting'),
          style: 'destructive',
          onPress: () => deleteWith(true),
        },
      ],
    );

  /**
   * What the delete says about who is told: the organizer gets a decline
   * (83b), nobody hears of it at all (`scheduling_silenced`, 98), or the
   * server informs the attendees (76a/80a). One chooser, so the four delete
   * paths on this surface cannot drift apart.
   */
  /** The shared rule's answer, not the raw flag: one reading of "nobody is
   *  told", the same one the desktop's `useCancellationChoice` gates on. */
  const saysNobodyIsTold = (): boolean =>
    cancellationNotice(opts.calendar, ev) === 'silent';

  const deleteSentence = (): string => {
    if (invitationLocked(opts.calendar, ev)) return t(declineSentence(ev).key);
    const spec = saysNobodyIsTold()
      ? silentSentence(opts.calendar, 'cancellation')
      : notifierSentence(opts.calendar, 'cancellation');
    return t(spec.key, spec.values);
  };

  const plainAlert = () => {
    // Removing the account's copy of someone else's meeting tells the
    // organizer it is declined (83b), so the dialog says so and the button
    // names it.
    const declines = invitationLocked(opts.calendar, ev);
    Alert.alert(
      t('dialogs.confirm.deleteEventTitle'),
      `${t('dialogs.confirm.deleteEventMessage', { title: ev.title })}${
        declines || saysNobodyIsTold() ? ` ${deleteSentence()}` : ''
      }`,
      [
        { text: t('mobile.cancel'), style: 'cancel' },
        {
          text: declines ? t('dialogs.event.deleteAndDecline') : t('dialogs.event.delete'),
          style: 'destructive',
          onPress: () => deleteWith(false),
        },
      ],
    );
  };

  // Only a meeting we ORGANIZE on a scheduling provider asks about its
  // attendees; the adapter's reading (`organized_elsewhere`) says whether we
  // do (decision 70a).
  const notice = cancellationNotice(opts.calendar, ev);
  if (notice === 'always') {
    const sentence = deleteSentence();
    if (occurrence != null) {
      providerDecidesOccurrenceDialog(sentence, true);
      return;
    }
    alwaysAlert(sentence);
    return;
  }
  // Nobody is told (98). Nothing is CANCELLED for anyone, so it is a delete:
  // the plain wording, the plain button, `send = false` — and the sentence, so
  // the silence is said rather than left to be noticed.
  if (notice === 'silent') {
    if (occurrence != null) {
      providerDecidesOccurrenceDialog(deleteSentence(), false);
      return;
    }
    plainAlert();
    return;
  }
  if (occurrence != null) {
    occurrenceAlert(notice === 'offer');
    return;
  }
  if (notice === 'offer') choiceAlert();
  else plainAlert();
}
