import { useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  isMailAddress,
  isSeriesOccurrence,
  ownMailsSentence,
  replyAddressOffers,
  sentMailsSentence,
  seriesIdOf,
  type InvitationOffer,
  type MailPlan,
  type OccurrenceCancel,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import {
  getEventById,
  invitationMailPlan,
  sendInvitationMail,
  type InvitationSent,
} from '../api/client';
import type { CalendarEvent } from '../api/types';
import { useDateFormat } from '../intl/dateFormat';
import { useReplyAddress } from '../state/useReplyAddress';
import { Modal } from './Modal';
import { TitleSuggestBox } from './TitleSuggestBox';

/**
 * Sending an invitation as a file (DESIGN-invitation-file.md, E2, E9, E11):
 * after a save that has something to tell the guests (`offer`), or from the
 * editor and the context menu (`'menu'`). The file goes to the mail program
 * as a new mail, with the guests as recipients and the title as subject; the
 * user writes the text there. "Reply to" is the address the answers come
 * back to: the calendar's own setting, changeable for this one mail.
 *
 * A cancellation (stage 7) goes to `to` — the guests a save removed — or to
 * all of a deleted meeting's guests. The meeting may be gone by then: the
 * file is made from the row read before the delete. `occurrence` makes it
 * the cancellation of that one occurrence, to its guests (Toni, 2026-11-29).
 *
 * The guests of a changed occurrence who are no guests of the series get a
 * mail of their own with that occurrence alone, one mail per occurrence,
 * after the series' mails; a guest of the series taken off a changed
 * occurrence gets a series of their own without it (Toni, 2026-11-30). The
 * dialog names every such mail before anything is sent.
 */
export function SendInvitationDialog({
  isOpen,
  onClose,
  event,
  offer,
  to,
  occurrence,
  gone,
  goneUnread,
}: {
  isOpen: boolean;
  onClose: () => void;
  event: CalendarEvent;
  offer: InvitationOffer | 'menu';
  to?: string[];
  occurrence?: OccurrenceCancel<CalendarEvent>;
  /** Changed occurrences a delete or a cut took, read before it: their own
   *  guests get their cancellation in the same send. */
  gone?: CalendarEvent[];
  /** Those could not be read before the delete or the cut: the dialog says
   *  that their own guests get no cancellation (review round 1). */
  goneUnread?: boolean;
}) {
  const { t } = useTranslation();
  const fmt = useDateFormat();
  // An occurrence where it is now: a moved one by its new time, an all-day
  // one by its day alone (review round 1).
  const when = (occurrence: { start: string; all_day: boolean }) =>
    fmt.format(new Date(occurrence.start), occurrence.all_day ? 'PPP' : 'PPPp');
  const announce = useAnnouncer();
  const messageId = useId();
  const sendRef = useRef<HTMLButtonElement>(null);
  const { initial, known, rememberUsed } = useReplyAddress(event.calendar_id);
  const [replyTo, setReplyTo] = useState('');
  const [touched, setTouched] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Whether this dialog is still the one on screen. Some mail programs keep
  // the hand-off open until their compose window closes; an answer that
  // comes back after the user left must close nothing, or it would close
  // whatever dialog is on top by then (review round 1, finding 10).
  const live = useRef(true);
  useEffect(() => {
    // Again on a remount: StrictMode runs the cleanup once in development,
    // which left every answer unheard there (review round 1).
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  const leave = () => {
    live.current = false;
    onClose();
  };

  useEffect(() => {
    if (initial != null && !touched) setReplyTo(initial);
  }, [initial, touched]);
  useEffect(() => {
    if (!isOpen) return;
    queueMicrotask(() => sendRef.current?.focus());
  }, [isOpen]);

  const cancel = offer === 'cancel';
  const update = offer === 'update';
  // The series an occurrence's send goes to, read with the plan: the
  // question counts its guests, whom the mail goes to, not the occurrence's
  // own (TODO: „Aktualisierung an N Teilnehmer“).
  const [series, setSeries] = useState<CalendarEvent | null>(null);
  const count = (
    occurrence ? occurrence.row.attendees : (to ?? (series ?? event).attendees)
  ).length;
  const question = occurrence
    ? t(
        to
          ? 'dialogs.sendInvitation.askCancelRemovedOccurrence'
          : 'dialogs.sendInvitation.askCancelOccurrence',
        {
          title: event.title,
          when: when(occurrence.row),
          count,
        },
      )
    : t(
        cancel
          ? to
            ? 'dialogs.sendInvitation.askCancelRemoved'
            : 'dialogs.sendInvitation.askCancel'
          : update
            ? 'dialogs.sendInvitation.askUpdate'
            : 'dialogs.sendInvitation.ask',
        { title: event.title, count },
      );

  // Who gets a mail of their own: the guests of single changed occurrences,
  // and guests taken off one, named before anything is sent. The plan reads
  // the series as the send will; until it is there, and where it fails, the
  // question stands alone.
  const [plan, setPlan] = useState<MailPlan[]>([]);
  // The plan as it will be, for a press of Send before it is there: the send
  // waits for it.
  // `null` where it failed: the send plans again (review round 2).
  const planned = useRef<Promise<MailPlan[] | null>>(Promise.resolve([]));
  // Whether those guests were named on a press of Send: the button the focus
  // lands on is read before the plan is there, so the first press names them
  // and the second sends (review round 1).
  const named = useRef(false);
  // The question as the focus first read it: one the series' count changed
  // since is said again on the first press, before anything is sent.
  const [askedFirst] = useState(question);
  // A cancellation plans only where gone occurrences add mails of their own.
  const plans = !cancel || (gone?.length ?? 0) > 0;
  useEffect(() => {
    if (!isOpen || !plans) return;
    let current = true;
    const loading = (async () => {
      try {
        const whole = isSeriesOccurrence(event)
          ? await getEventById(seriesIdOf(event), event.calendar_id)
          : event;
        if (whole != null && whole !== event && current && live.current) setSeries(whole);
        return whole == null
          ? null
          : await invitationMailPlan({ event: whole, to, cancel, gone });
      } catch (err) {
        // eslint-disable-next-line no-console
        console.warn('invitation mail plan failed', err);
        return null;
      }
    })();
    planned.current = loading;
    void loading.then((ready) => {
      if (ready != null && current && live.current) setPlan(ready);
    });
    return () => {
      current = false;
    };
  }, [isOpen, plans, cancel, event, to, gone]);
  const extra = ownMailsSentence(plan, update, t, when);
  const message = [
    question,
    goneUnread === true ? t('dialogs.sendInvitation.goneUnread') : '',
    extra,
  ]
    .filter(Boolean)
    .join(' ');
  // The button a second press goes to, named in the sentence the first says.
  const sendLabel = t(cancel ? 'dialogs.sendInvitation.sendCancel' : 'dialogs.sendInvitation.send');

  const send = async () => {
    if (busy) return;
    const address = replyTo.trim();
    if (!isMailAddress(address)) {
      setError(t('dialogs.sendInvitation.replyToInvalid'));
      return;
    }
    setError(null);
    setBusy(true);
    try {
      let ready = !plans || named.current ? [] : await planned.current;
      // Left while the plan was read: nothing is handed over yet.
      if (!live.current) return;
      // An occurrence stands for its series: the file invites to the whole
      // of it, under the series' UID. A cancellation is made from the row it
      // was offered with: a deleted meeting cannot be read again.
      // A series is sent as offered: the row a save returned, which the
      // cache may not hold yet (review round 8 — reading it again sent the
      // guests from before the save). An occurrence is read as its series,
      // and never sent as itself: it would become the whole series in the
      // guests' calendars (round 6).
      // The cancellation of one occurrence goes out under its series too: the
      // row it was offered with may be the occurrence (a guest taken off it).
      const whole =
        (!cancel || occurrence != null) && isSeriesOccurrence(event)
          ? await getEventById(seriesIdOf(event), event.calendar_id)
          : event;
      // Left while the series was read: nothing is handed over yet.
      if (!live.current) return;
      if (whole == null) {
        setError(t('dialogs.sendInvitation.seriesUnreadable', { title: event.title }));
        return;
      }
      if (ready == null) {
        // The plan failed on open: again, on the series this send reads.
        ready = await invitationMailPlan({ event: whole, to, cancel, gone }).catch(() => []);
        if (!live.current) return;
      }
      const ahead = named.current ? '' : ownMailsSentence(ready, update, t, when);
      // A question that changed since the focus read it (the series' count)
      // is said again before anything is sent.
      const restate = !named.current && question !== askedFirst;
      if (ahead || restate) {
        named.current = true;
        setPlan(ready);
        const sentence = [restate ? question : '', ahead].filter(Boolean).join(' ');
        announce(
          // "Die Mails nacheinander" only where there are several (review
          // round 3).
          t(ahead && ready.length > 1 ? 'dialogs.sendInvitation.ownMailsFirst' : 'dialogs.sendInvitation.restated', {
            sentence,
            button: sendLabel,
          }),
        );
        return;
      }
      // One mail, or several, handed one after the other: the series' (one
      // per set of changed occurrences its guests are off), then one per
      // changed occurrence to its guests who are no guests of the series,
      // then the cancellations of what a delete or a cut took.
      const sent = await sendInvitationMail({
        event: whole,
        replyTo: address,
        subject: whole.title,
        to,
        cancel,
        occurrence,
        gone,
      });
      await rememberUsed(address);
      // Per mail: an update also hands over the cancellations of what it cut;
      // in a cancellation every mail cancels.
      const said = (one: InvitationSent, cut: boolean) => {
        const cancelled = cancel || cut;
        return one.kind === 'handed'
          ? t(cancelled ? 'dialogs.sendInvitation.handedCancel' : 'dialogs.sendInvitation.handed')
          : one.kind === 'abandoned'
            ? t('dialogs.sendInvitation.abandoned')
            : t(cancelled ? 'dialogs.sendInvitation.savedCancel' : 'dialogs.sendInvitation.saved', {
                path: one.path,
              });
      };
      announce(sentMailsSentence(sent, said, t, when));
      if (live.current) onClose();
    } catch (err) {
      if (!live.current) return;
      const code = (err as { code?: string } | null)?.code;
      setError(
        code === 'invitation_no_uid'
          ? t('dialogs.sendInvitation.noUid')
          : code === 'invitation_no_attendees'
            ? t('dialogs.sendInvitation.noAttendees')
            : t(cancel ? 'dialogs.sendInvitation.failedCancel' : 'dialogs.sendInvitation.failed', {
                message: (err as { message?: string } | null)?.message ?? String(err),
              }),
      );
    } finally {
      if (live.current) setBusy(false);
    }
  };

  const offers = replyAddressOffers(known, replyTo).map((address) => ({
    id: address,
    title: address,
  }));

  return (
    <Modal
      isOpen={isOpen}
      onClose={leave}
      title={t(
        cancel
          ? 'dialogs.sendInvitation.cancelTitle'
          : update
            ? 'dialogs.sendInvitation.updateTitle'
            : 'dialogs.sendInvitation.title',
      )}
      className="modal--confirm"
      dismissOnBackdrop={false}
    >
      <p id={messageId} className="form__message">
        {message}
      </p>
      <FocusableNote className="form__hint">
        {t(cancel ? 'dialogs.sendInvitation.howCancel' : 'dialogs.sendInvitation.how')}
      </FocusableNote>
      <TitleSuggestBox
        label={t('dialogs.sendInvitation.replyTo')}
        value={replyTo}
        onChange={(next) => {
          setTouched(true);
          setReplyTo(next);
        }}
        options={offers}
        onAccept={(id) => {
          setTouched(true);
          setReplyTo(id);
        }}
        speech={{
          popupLabel: t('dialogs.sendInvitation.knownAddresses'),
          count: (n) => t('dialogs.sendInvitation.knownCount', { count: n }),
          applied: (address) => t('dialogs.sendInvitation.addressTaken', { address }),
        }}
      />
      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}
      <div className="form__actions">
        <button
          type="button"
          onClick={leave}
          className="form__action"
          aria-describedby={messageId}
        >
          {offer === 'menu'
            ? t('dialogs.confirm.cancel')
            : cancel
              ? t('dialogs.sendInvitation.skip')
              : t('dialogs.sendInvitation.later')}
        </button>
        <button
          ref={sendRef}
          type="button"
          onClick={() => void send()}
          className="form__action form__action--primary"
          aria-describedby={messageId}
          aria-disabled={busy || undefined}
        >
          {sendLabel}
        </button>
      </div>
    </Modal>
  );
}
