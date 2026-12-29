import { useEffect, useId, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import {
  goesIn,
  importChosen,
  importRowText,
  importWaits,
  say,
  type ImportList,
  type OpenedFile,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { focusReturned } from '../a11y/focusReturned';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { useHomes } from '../state/useHomes';
import { useQuestions } from '../state/useQuestions';
import { Modal } from './Modal';
import { useStepWriteWait } from './useStepWriteWait';

interface ImportDialogProps {
  isOpen: boolean;
  onClose: () => void;
  file: OpenedFile;
  /** Where its appointments are on their way. It outlives this dialog, which
   *  the editor opened from it takes away. */
  list: ImportList;
}

/**
 * What is in a calendar file (DESIGN-file-import.md): its appointments where
 * there is more than one — each to open in the editor, or all chosen ones
 * written to one calendar —, or a sentence without any. The editor opens on a
 * single one.
 */
export function ImportDialog({ isOpen, onClose, file, list }: ImportDialogProps) {
  const { t } = useTranslation();
  if (file.events.length > 0) {
    return <EventsOfFile isOpen={isOpen} onClose={onClose} file={file} list={list} />;
  }
  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('fileImport.dialogTitle')}
      className="modal--form"
    >
      <div className="form">
        <FocusableNote className={file.inVain ? 'form__hint form__hint--warning' : 'form__hint'}>
          {file.said}
        </FocusableNote>
        <div className="form__actions">
          <button type="button" className="form__action form__action--primary" onClick={onClose}>
            {t('dialogs.close')}
          </button>
        </div>
      </div>
    </Modal>
  );
}

function EventsOfFile({ isOpen, onClose, file, list }: ImportDialogProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const { openEventDialog, invalidateData } = useDialogState();
  const { calendars, selectedCalendarIds } = useCalendarStore();
  const calendarFieldId = useId();

  const state = useSyncExternalStore(list.onChange, list.read);
  const { calendarId, came, rows } = state;
  const homes = useHomes('calendars', calendars, selectedCalendarIds);
  const targets = useMemo(() => homes.offered(calendarId ?? ''), [homes, calendarId]);
  const calendarName = targets.find((c) => c.id === calendarId)?.name ?? '';
  // The calendars may come after the dialog, and one may go.
  useEffect(() => {
    if (targets.some((c) => c.id === calendarId)) return;
    const home = homes.forNew();
    if (home !== null) list.into(home);
  }, [homes, targets, calendarId, list]);

  const { news } = state;
  useEffect(() => {
    if (news === null) return;
    const said = list.takeNews();
    if (said) announce(say(said, t, language));
  }, [news, list, announce, t, language]);

  // Each notice is a value of its own: the same sentence for a second press
  // is focused and said again.
  const noticeRef = useRef<HTMLParagraphElement>(null);
  const [notice, setNoticeState] = useState<{ text: string; seq: number } | null>(null);
  const setNotice = (text: string | null) =>
    setNoticeState((prev) => (text === null ? null : { text, seq: (prev?.seq ?? 0) + 1 }));
  useEffect(() => {
    if (notice) noticeRef.current?.focus();
  }, [notice]);

  const { begin, questionDialog } = useQuestions();
  const { waitDialog, wait } = useStepWriteWait();
  const [busy, setBusy] = useState(false);
  const importThem = async () => {
    const waits = importWaits(list, calendarName, t);
    if (waits !== null) {
      setNotice(waits);
      // Asked once more where that failed.
      if (calendarId !== null) list.into(calendarId);
      return;
    }
    const asker = busy ? null : begin();
    if (asker === null) return;
    setBusy(true);
    setNotice(null);
    const told = await importChosen(list, t, language, asker, async (inSteps, call) => {
      // The question before it goes first.
      if (inSteps) await focusReturned();
      return wait(inSteps, call);
    });
    setBusy(false);
    if (told === null) return;
    if (told.stands !== 'nothing') invalidateData();
    if (told.stands === 'whole') {
      announce(told.said);
      onClose();
    } else {
      setNotice(told.said);
    }
  };

  const count = file.events.filter((_, index) => goesIn(state, index)).length;
  const notes = state.notes.map((note) => say(note, t, language));
  if (state.problem) notes.push(importWaits(list, calendarName, t) ?? '');
  else if (rows === null && calendarId !== null) {
    notes.push(t('fileImport.held.checking', { calendar: calendarName }));
  }
  return (
    <>
      <Modal
        isOpen={isOpen}
        // Not while it writes: the outcome has to be said where it is seen.
        onClose={() => {
          if (!busy) onClose();
        }}
        title={t('fileImport.dialogTitle')}
        className="modal--form"
        dismissOnBackdrop={false}
      >
        <div className="form">
          <FocusableNote className="form__hint">{file.said}</FocusableNote>
          {notice && (
            <FocusableNote
              key={notice.seq}
              ref={noticeRef}
              className="form__hint form__hint--warning"
            >
              {notice.text}
            </FocusableNote>
          )}
          <div className="form__field">
            <label className="form__label" htmlFor={calendarFieldId}>
              {t('fileImport.list.calendar')}
            </label>
            <select
              id={calendarFieldId}
              value={calendarId ?? ''}
              // Held while it writes, without native disabled, which strands
              // focus: controlled, the value snaps back.
              aria-disabled={busy || undefined}
              onChange={(e) => {
                if (!busy) list.into(e.target.value);
              }}
            >
              {targets.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </div>
          {notes.map((note, index) => (
            // By its place: whoever stands on one while the calendar answers stays there.
            <FocusableNote key={index} className="form__hint">
              {note}
            </FocusableNote>
          ))}
          <ul className="import-list" aria-label={t('fileImport.list.listLabel')}>
            {file.events.map((row, index) => {
              const boxId = `import-${index}`;
              const text = importRowText(row, index, state, t, language);
              return (
                <li key={boxId} className="import-list__row">
                  {came.has(index) ? (
                    // A stop of its own, so the reader reaches it in the dialog.
                    <FocusableNote className="import-list__done">{text}</FocusableNote>
                  ) : (
                    <>
                      <input
                        id={boxId}
                        type="checkbox"
                        checked={goesIn(state, index)}
                        // A row the calendar cannot take stays unchecked, without
                        // native disabled, which strands focus: a press says why.
                        aria-disabled={busy || !!rows?.get(index)?.refused || undefined}
                        onChange={() => {
                          const why = busy ? null : list.toggle(index);
                          if (why) announce(say(why, t, language));
                        }}
                      />
                      <label htmlFor={boxId}>{text}</label>
                      <button
                        type="button"
                        className="section-field__button"
                        aria-label={t('fileImport.list.editLabel', { title: row.event.title })}
                        aria-disabled={busy || undefined}
                        onClick={() => {
                          if (busy) return;
                          openEventDialog(null, {
                            calendarId: calendarId ?? undefined,
                            importFrom: row.event,
                            onImported: (it) => list.arrived(new Map([[index, it]])),
                          });
                        }}
                      >
                        {t('fileImport.list.edit')}
                      </button>
                    </>
                  )}
                </li>
              );
            })}
          </ul>
          <div className="form__actions">
            <button
              type="button"
              className="form__action form__action--secondary"
              aria-disabled={busy || undefined}
              onClick={() => {
                if (!busy) onClose();
              }}
            >
              {t('dialogs.close')}
            </button>
            <button
              type="button"
              className="form__action form__action--primary"
              aria-disabled={busy || count === 0 || undefined}
              onClick={() => void importThem()}
            >
              {t('fileImport.list.importChosen', { count })}
            </button>
          </div>
        </div>
      </Modal>
      {waitDialog}
      {questionDialog}
    </>
  );
}
