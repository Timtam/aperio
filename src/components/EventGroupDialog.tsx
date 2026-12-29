import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import {
  type Grouping,
  groupingKey,
  groupWith,
  leaveGroup,
  readErrorMessage,
  readGrouping,
  say,
  shownOf,
  writeErrorMessage,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { dissolveEventGroup } from '../api/client';
import type { CalendarEvent } from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { Modal } from './Modal';

/**
 * "These events mean the same appointment" (`DESIGN-event-groups.md`).
 *
 * The same commitment routinely exists several times over — in the work
 * calendar so colleagues see it, copied into a private calendar because that
 * is the one a voice assistant reads out. This is where the user says so.
 *
 * ONE event at a time, deliberately. A multi-select spanning calendars is a
 * pointing gesture with no keyboard equivalent worth the name; naming a second
 * event from a list is the same statement, reachable by everyone. The list is
 * the OTHER events of that day, which is where a duplicate of an appointment
 * lives by definition.
 *
 * Nothing here touches a provider: grouping two events changes neither of
 * them, and ungrouping leaves both exactly as they were.
 */
export interface EventGroupDialogProps {
  isOpen: boolean;
  onClose: () => void;
  /** The event the user opened the menu on. */
  event: CalendarEvent;
  /** Re-read the views once the grouping changed. */
  onChanged?: () => void;
}

export function EventGroupDialog({
  isOpen,
  onClose,
  event,
  onChanged,
}: EventGroupDialogProps) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { calendars, selectedCalendarIds } = useCalendarStore();
  const { openEventDialog, dataVersion } = useDialogState();
  const hidden = useMemo(
    () => calendars.map((c) => c.id).filter((id) => !selectedCalendarIds.has(id)),
    [calendars, selectedCalendarIds],
  );

  /** `null` until the host has answered: the dialog says nothing about the
   *  event before. */
  const [grouping, setGrouping] = useState<Grouping | null>(null);
  const [picked, setPicked] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const messageId = useId();

  // Offered once per opening, and only into an empty picker: whoever cleared
  // it, or chose something else, must not have the suggestion pushed back.
  const suggestionOffered = useRef(false);
  const loadTurn = useRef(0);
  const load = useCallback(async () => {
    const turn = ++loadTurn.current;
    try {
      const read = await readGrouping(event, hidden, i18n.language);
      // A later load answers for the event as it is now.
      if (turn !== loadTurn.current) return;
      setGrouping(read);
      if (read.suggested === null || suggestionOffered.current) return;
      suggestionOffered.current = true;
      const copy = groupingKey(read.candidates[read.suggested]);
      setPicked((current) => (current === '' ? copy : current));
    } catch (err) {
      if (turn === loadTurn.current) setError(readErrorMessage(err, t));
    }
  }, [event, hidden, i18n.language, t]);

  // What the user is doing here goes only as the dialog opens: the event may
  // follow a new id while it is open, and a save elsewhere is read again.
  useEffect(() => {
    if (!isOpen) return;
    suggestionOffered.current = false;
    setGrouping(null);
    setPicked('');
    setError(null);
  }, [isOpen]);
  useEffect(() => {
    if (isOpen) void load();
    // `dataVersion`: a save can hand a copy back under a new id (Exchange's
    // ChangeKey), and a row still held under the old one opened an editor
    // that could not find it (Toni's manual round, 2026-11-28).
  }, [isOpen, load, dataVersion]);

  // Focus Close on open: everything else here changes data.
  useEffect(() => {
    if (!isOpen) return;
    queueMicrotask(() => closeRef.current?.focus());
  }, [isOpen]);

  /**
   * Land focus back on Close after an action removes the control the user is
   * standing on.
   *
   * Taking the last-but-one member out dissolves the group, so "Take this
   * event out" and "Dissolve group" both UNMOUNT the moment they succeed —
   * with focus on them. Focus then falls to `<body>`, NVDA leaves application
   * mode, and Escape and Tab go dead inside a dialog that is still open. The
   * rAF runs after the removal commits and before the Modal's last-resort
   * recovery frame, so this informed repark wins.
   */
  const reparkFocus = useCallback(() => {
    requestAnimationFrame(() => closeRef.current?.focus({ preventScroll: true }));
  }, []);

  /** Do `write`, read the group again and say what came of it. */
  const change = async (write: () => Promise<string | null>, parks: boolean) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const said = await write();
      if (said === null) return;
      await load();
      announce(said);
      if (parks) reparkFocus();
      onChanged?.();
    } catch (err) {
      setError(writeErrorMessage(err, t));
    } finally {
      setBusy(false);
    }
  };

  const addPicked = () =>
    change(async () => {
      const row = candidates.find((one) => groupingKey(one) === picked);
      const other = row && shownOf(row);
      if (!other) return null;
      const step = await groupWith(event, other);
      if (step.step === 'refused') setError(say(step.why, t));
      if (step.step !== 'done') return null;
      setPicked('');
      return say(step.said, t);
    }, false);

  // Both buttons unmount with the membership the user was standing on.
  const removeSelf = () => change(async () => say((await leaveGroup(event)).said, t), true);

  const dissolve = () =>
    change(async () => {
      if (!grouping?.group_id) return null;
      await dissolveEventGroup(grouping.group_id);
      return t('dialogs.eventGroup.dissolved');
    }, true);

  const members = grouping?.members ?? [];
  const candidates = grouping?.candidates ?? [];

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.eventGroup.title')}
      describedById={messageId}
    >
      {/* The dialog's whole answer — grouped or not, and with what — is prose,
          and prose is invisible to NVDA inside the Modal's role="application"
          body. `describedById` alone speaks it once at open and never again,
          so a state that CHANGES under the user (they just grouped something)
          would be stated only in the announcement. FocusableNote makes each
          line something the reading cursor can stop on, at any time. */}
      <FocusableNote id={messageId} className="form__message">
        {grouping ? say(grouping.said, t) : t('dialogs.eventGroup.loading')}
      </FocusableNote>

      {members.length > 0 && (
        <ul className="form__list group-members" aria-label={t('dialogs.eventGroup.membersLabel')}>
          {members.map((row) => {
            const live = shownOf(row);
            const label = say(row.said, t);
            return (
              <li key={groupingKey(row)}>
                {live ? (
                  // Activatable: from here you can open any copy's own editor
                  // and come back — the group dialog stays underneath. Reading
                  // the members was possible before; reaching them was not, so
                  // "which of the four is the one with the reminder" meant
                  // leaving, hunting for the row, and starting again.
                  <button
                    type="button"
                    className="form__list-action"
                    onClick={() => openEventDialog(live)}
                  >
                    {label}
                  </button>
                ) : (
                  // No row for it in this day: the member is real but not in
                  // hand (its id was re-minted, or the copy was deleted
                  // elsewhere), so it is named and not offered — a button that
                  // opens nothing is worse than a line that says what it knows.
                  <FocusableNote className="form__message">{label}</FocusableNote>
                )}
              </li>
            );
          })}
        </ul>
      )}

      <label className="form__field">
        <span className="form__label">{t('dialogs.eventGroup.pickLabel')}</span>
        {/* Never `disabled`: a disabled control leaves the tab order, taking
            the hint below it out of reach — and "there is no other event that
            day" is exactly what a user standing here needs to hear. With no
            candidates it holds its placeholder alone and Group refuses. */}
        <select value={picked} onChange={(e) => setPicked(e.target.value)}>
          <option value="">{t('dialogs.eventGroup.pickNone')}</option>
          {candidates.map((row) => (
            <option key={groupingKey(row)} value={groupingKey(row)}>
              {say(row.said, t, i18n.language)}
            </option>
          ))}
        </select>
        {grouping && <span className="form__hint">{say(grouping.hint, t)}</span>}
      </label>

      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}

      <div className="form__actions">
        <button ref={closeRef} type="button" onClick={onClose} className="form__action">
          {t('dialogs.eventGroup.close')}
        </button>
        <button
          type="button"
          onClick={() => void addPicked()}
          className="form__action form__action--primary"
          // aria-disabled, not `disabled`: a disabled button drops out of the
          // tab order, so a screen-reader user never hears that the action
          // exists or why it is unavailable. The handler guards instead.
          aria-disabled={busy || picked === '' || undefined}
        >
          {t('dialogs.eventGroup.add')}
        </button>
        {members.length > 0 && (
          <>
            <button
              type="button"
              onClick={() => void removeSelf()}
              className="form__action"
              aria-disabled={busy || undefined}
            >
              {t('dialogs.eventGroup.removeSelf')}
            </button>
            <button
              type="button"
              onClick={() => void dissolve()}
              className="form__action form__action--danger"
              aria-disabled={busy || undefined}
            >
              {t('dialogs.eventGroup.dissolve')}
            </button>
          </>
        )}
      </div>
    </Modal>
  );
}
