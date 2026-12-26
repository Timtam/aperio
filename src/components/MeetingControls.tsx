import { Fragment, useCallback, useContext, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { eventWriteLeftover, isToBeCreated, meetingFailureSentence, removeMeetingQuestion } from '@aperio/shared';

import { FocusableNote } from '../a11y/FocusableNote';
import { ConfirmDialog } from './ConfirmDialog';
import { useAnnouncer } from '../a11y/announcerContext';
import {
  adoptMeeting,
  attachMeeting,
  detachMeeting,
  getEventById,
  inspectEventMeeting,
  listAccounts,
  type EventMeetingInspection,
} from '../api/client';
import type { Account, CalendarEvent } from '../api/types';
import { SUPPORTED_LANGUAGES } from '../i18n';
import { ToastContext } from '../state/toastContext';
import { withWaiting } from '../state/waitingWords';

/**
 * Creating and removing the meeting for an event.
 *
 * Distinct from `ConferenceSection`, which shows the meeting an event *has* —
 * from any tool, in any language. This is about the meeting Aperio *owns*: one
 * it created, recorded, and can therefore take back down. An event carrying a
 * colleague's Webex link gets a Join button and no remove button, which is
 * correct — it is not ours to delete.
 *
 * Only offered for a saved event. A meeting minted for an event that is then
 * cancelled would stand on the provider with nothing pointing at it, so the
 * button waits until there is something to attach it to.
 */
export function MeetingControls({
  event,
  onEventChanged,
}: {
  /** The saved event, or `null` while it is still being composed. */
  event: CalendarEvent | null;
  /** Called with the event as saved once a meeting is attached or removed. */
  onEventChanged: (event: CalendarEvent) => void;
}) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [found, setFound] = useState<EventMeetingInspection | null>(null);
  // Whether it is known what the event has. Until then no meeting is made for it: a
  // second one would stand beside the first, whose link this may be.
  const [looked, setLooked] = useState(false);
  const lookingId = useId();
  const controlsRef = useRef<HTMLDivElement>(null);
  const [accountId, setAccountId] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Which accounts can mint a meeting: the ones whose adapter has no calendars
  // of its own. Asking the account list rather than naming providers means a
  // videoconference adapter added later shows up here without a change.
  useEffect(() => {
    let cancelled = false;
    listAccounts()
      .then((all) => {
        if (cancelled) return;
        const vc = all.filter((acc) => acc.is_videoconference);
        setAccounts(vc);
        setAccountId((current) =>
          vc.some((acc) => acc.id === current) ? current : (vc[0]?.id ?? ''),
        );
      })
      .catch((err) => {
        console.warn('listAccounts failed', err);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const eventId = event?.id ?? null;
  const calendarId = event?.calendar_id ?? null;
  useEffect(() => {
    if (!eventId || !calendarId) {
      setFound(null);
      return;
    }
    let cancelled = false;
    setLooked(false);
    inspectEventMeeting({ event_id: eventId, calendar_id: calendarId })
      .then((result) => {
        if (cancelled) return;
        // What the focus is on may go with this answer.
        if (controlsRef.current?.contains(document.activeElement)) setRefocus(true);
        setFound(result);
      })
      .catch((err) => {
        console.warn('inspect_event_meeting failed', err);
      })
      .finally(() => {
        if (!cancelled) setLooked(true);
      });
    return () => {
      cancelled = true;
    };
  }, [eventId, calendarId]);

  // The event shown now. A provider takes its time, and the editor may be
  // closed or show another event before it answers: what came back is then
  // said, never written into an editor it does not belong to.
  const shownRef = useRef<string | null>(null);
  useEffect(() => {
    shownRef.current = eventId;
    return () => {
      shownRef.current = null;
    };
  }, [eventId]);

  // Which language the join details are written in. Defaults to the app's,
  // because that is the best guess about who the organizer is inviting — but it
  // is a per-meeting choice, since a German user inviting English colleagues
  // wants an English invitation. It has to be decided here: the block is frozen
  // into the event the moment it is written and lands in other people's
  // calendars, where nothing can re-render it.
  const [lang, setLang] = useState<string>(() => {
    // i18next hands back whatever it resolved, which may be a regional tag.
    // The adapter catalogue falls back from `de-AT` to `de` on its own, but the
    // picker's own <option> values are the plain codes, so normalise here or
    // the control renders with nothing selected.
    const base = i18n.language?.toLowerCase().split(/[-_]/, 1)[0];
    return SUPPORTED_LANGUAGES.find((code) => code === base) ?? 'en';
  });
  const langFieldId = useId();

  // The button of what the event has now: it makes a meeting, takes one over or removes
  // it. Where the focused one goes, the focus moves here rather than to the page.
  const actionRef = useRef<HTMLButtonElement>(null);
  const [refocus, setRefocus] = useState(false);
  useEffect(() => {
    if (!refocus) return;
    setRefocus(false);
    // Only where the focus was lost with its button: a person who
    // moved on while the provider answered keeps their place (review
    // round 3).
    const active = document.activeElement;
    if (active !== null && active !== document.body && active.isConnected) return;
    actionRef.current?.focus();
  }, [refocus, found]);

  /** Say why it did not work: beside the buttons, or once the editor is gone, where the
   *  app is. A meeting that may stand at the provider is nobody's to miss. */
  const toasts = useContext(ToastContext);
  const failed = useCallback(
    (err: unknown, of: CalendarEvent) => {
      const sentence = meetingFailureSentence(err, t);
      announce(sentence);
      if (shownRef.current === of.id) setError(sentence);
      else toasts?.showToast({ message: sentence, announced: true, durationMs: 0 });
    },
    [announce, t, toasts],
  );

  const create = useCallback(
    async (usePersonalRoom: boolean) => {
    if (busy || !looked || !event || !accountId) return;
    const still = () => shownRef.current === event.id;
    setBusy(true);
    setError(null);
    try {
      const attached = await attachMeeting({
        event_id: event.id,
        calendar_id: event.calendar_id,
        account_id: accountId,
        use_personal_room: usePersonalRoom,
        invitation_lang: lang,
      });
      announce(t('conferencing.meetingCreated'));
      if (!still()) return;
      setFound({
        binding: {
          event_id: event.id,
          account_id: accountId,
          meeting_id: attached.meeting.id,
          join_url: attached.meeting.join_url,
          created_at: new Date().toISOString(),
        },
        meeting: attached.meeting,
        account_id: accountId,
      });
      setRefocus(true);
      onEventChanged(attached.event);
    } catch (err) {
      // Made in part: the meeting stands and is the event's own, so it is
      // offered to be removed.
      if (eventWriteLeftover(err)) {
        const at = { event_id: event.id, calendar_id: event.calendar_id };
        const now = await inspectEventMeeting(at).catch(() => null);
        if (now && still()) {
          setFound(now);
          setRefocus(true);
        }
      }
      failed(err, event);
    } finally {
      setBusy(false);
    }
    },
    [accountId, announce, busy, event, failed, lang, looked, onEventChanged, t],
  );

  // Removing deletes the meeting at the provider too: asked first, as a
  // question one cannot read past (Toni, 2026-11-30: "Meeting entfernen").
  const [askRemove, setAskRemove] = useState<{
    key: string;
    values: Record<string, string>;
  } | null>(null);
  const remove = useCallback(async () => {
    if (!event) return;
    const still = () => shownRef.current === event.id;
    setBusy(true);
    setError(null);
    try {
      const saved = await detachMeeting({
        event_id: event.id,
        calendar_id: event.calendar_id,
      });
      if (still()) {
        setFound(null);
        setRefocus(true);
        if (saved[0]) onEventChanged(saved[0]);
      }
      // The meeting is gone; the event, or a copy, may still wait to lose its link.
      announce(await withWaiting(t('conferencing.meetingRemoved'), saved, t));
    } catch (err) {
      // Removed in part: the meeting is gone, but an event still carries its
      // link (decision 277). Removing it again would say it was removed and
      // leave the link, so it is no longer offered — and its button goes, so
      // the focus moves to the create button as after a full removal. That
      // event may be another one: this one is read as it stands now.
      if (eventWriteLeftover(err)) {
        const now = await getEventById(event.id, event.calendar_id).catch(() => null);
        if (still()) {
          setFound(null);
          setRefocus(true);
          if (now) onEventChanged(now);
        }
      }
      failed(err, event);
    } finally {
      setBusy(false);
    }
  }, [announce, event, failed, onEventChanged, t]);

  /** Take over a meeting that is already on the event but not yet ours. */
  const adopt = useCallback(async () => {
    if (busy || !event || !found?.meeting || !found.account_id) return;
    const still = () => shownRef.current === event.id;
    setBusy(true);
    setError(null);
    try {
      const binding = await adoptMeeting({
        event_id: event.id,
        calendar_id: event.calendar_id,
        account_id: found.account_id,
        meeting_id: found.meeting.id,
        join_url: found.meeting.join_url,
      });
      if (still()) {
        setFound({ ...found, binding });
        setRefocus(true);
      }
      announce(t('conferencing.meetingAdopted'));
    } catch (err) {
      failed(err, event);
    } finally {
      setBusy(false);
    }
  }, [announce, busy, event, failed, found, t]);

  // No videoconference account, nothing to offer. Silent rather than a
  // disabled control explaining an absence — Settings is where accounts are
  // added, and a dead button in the editor teaches nothing.
  if (accounts.length === 0) return null;

  if (!event) {
    return (
      <FocusableNote className="form__hint">
        {t('conferencing.saveEventFirst')}
      </FocusableNote>
    );
  }
  // The meeting would stand, and its guests hear of it, before the event does.
  if (isToBeCreated(event)) {
    return (
      <FocusableNote className="form__hint">
        {t('conferencing.eventNotThereYet')}
      </FocusableNote>
    );
  }

  return (
    <div className="form__field" ref={controlsRef}>
      {/* Who the PROVIDER says is invited. Kept apart from the event's own
          attendee list rather than merged into it: an event auto-created from
          an invitation mail often lists only the recipient and the provider's
          sending address, and quietly replacing one list with the other would
          misstate what the calendar entry actually holds. */}
      {found?.meeting?.invitees && found.meeting.invitees.length > 0 && (
        <>
          <FocusableNote className="form__label">
            {t('conferencing.meetingInvitees')}
          </FocusableNote>
          {found.meeting.invitees.map((invitee) => (
            <FocusableNote key={invitee.email} className="form__hint">
              {invitee.co_host
                ? t('conferencing.inviteeCoHost', {
                    name: invitee.display_name ?? invitee.email,
                    email: invitee.email,
                  })
                : t('conferencing.invitee', {
                    name: invitee.display_name ?? invitee.email,
                    email: invitee.email,
                  })}
            </FocusableNote>
          ))}
        </>
      )}

      {/* Keys: a focused button never turns into one that does something else. */}
      {found?.binding ? (
        <Fragment key="own">
          <FocusableNote className="form__hint">
            {t('conferencing.meetingOwned')}
          </FocusableNote>
          <button
            ref={actionRef}
            type="button"
            className="form__action"
            onClick={() => {
              if (busy) return;
              setAskRemove(
                removeMeetingQuestion({
                  owned: true,
                  service: accounts.find((a) => a.id === found.binding?.account_id)
                    ?.kind_short_name,
                }),
              );
            }}
            aria-disabled={busy || undefined}
          >
            {t('conferencing.removeMeeting')}
          </button>
          {askRemove && (
            <ConfirmDialog
              isOpen
              onClose={() => setAskRemove(null)}
              onConfirm={() => {
                setAskRemove(null);
                void remove();
              }}
              title={t('conferencing.removeMeetingTitle')}
              message={t(askRemove.key, askRemove.values)}
              confirmLabel={t('conferencing.removeMeetingYes')}
            />
          )}
        </Fragment>
      ) : found?.meeting ? (
        <Fragment key="other">
          {/* The event already has a meeting. Offering "create" here would mint
              a SECOND one and write its link in alongside the first. */}
          <FocusableNote className="form__hint">
            {t('conferencing.meetingNotOwned')}
          </FocusableNote>
          <button
            ref={actionRef}
            type="button"
            className="form__action"
            onClick={() => void adopt()}
            aria-disabled={busy || undefined}
          >
            {t('conferencing.adoptMeeting')}
          </button>
        </Fragment>
      ) : (
        <Fragment key="none">
          {accounts.length > 1 && (
            <label className="form__field">
              <span className="form__label">
                {t('conferencing.meetingAccount')}
              </span>
              <select
                value={accountId}
                onChange={(e) => setAccountId(e.target.value)}
              >
                {accounts.map((acc) => (
                  <option key={acc.id} value={acc.id}>
                    {acc.display_name}
                  </option>
                ))}
              </select>
            </label>
          )}
          {!looked && (
            <p className="form__hint" id={lookingId}>
              {t('conferencing.lookingForMeeting')}
            </p>
          )}
          {/* Two buttons rather than one button and a dialog. Which kind of
              meeting this should be is a real choice, but it is a choice
              between two named things — so naming them IS the control, and it
              costs one stop instead of four. */}
          <button
            ref={actionRef}
            type="button"
            className="form__action"
            onClick={() => void create(false)}
            aria-disabled={busy || !looked || !accountId || undefined}
            aria-describedby={looked ? undefined : lookingId}
          >
            {t('conferencing.createMeeting')}
          </button>
          <button
            type="button"
            className="form__action"
            onClick={() => void create(true)}
            aria-disabled={busy || !looked || !accountId || undefined}
            aria-describedby={looked ? undefined : lookingId}
          >
            {t('conferencing.usePersonalRoom')}
          </button>
          <FocusableNote className="form__hint">
            {t('conferencing.personalRoomHint')}
          </FocusableNote>
          <label className="form__field" htmlFor={langFieldId}>
            <span className="form__label">
              {t('conferencing.invitationLanguage')}
            </span>
            <select
              id={langFieldId}
              className="form__input"
              value={lang}
              onChange={(e) => setLang(e.target.value)}
              aria-describedby={`${langFieldId}-hint`}
            >
              {SUPPORTED_LANGUAGES.map((code) => (
                <option key={code} value={code}>
                  {t(`conferencing.language.${code}`)}
                </option>
              ))}
            </select>
          </label>
          <FocusableNote className="form__hint" id={`${langFieldId}-hint`}>
            {t('conferencing.invitationLanguageHint')}
          </FocusableNote>
        </Fragment>
      )}
      {error && (
        <FocusableNote className="form__error">{error}</FocusableNote>
      )}
    </div>
  );
}
