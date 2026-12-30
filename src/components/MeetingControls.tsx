import {
  Fragment,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  holdMeeting,
  say,
  type Asker,
  type EventForm,
  type EventFormOn,
  type MeetingAct,
  type MeetingToMake,
  type Sentence,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import type { CalendarEvent } from '../api/types';
import { ToastContext } from '../state/toastContext';

export interface MeetingControlsProps {
  /** What the editor is open on. */
  on: EventFormOn;
  /** How much of the series is meant. */
  scope: EventForm['scope'];
  /** Starts a run of questions, `null` while another is on. */
  begin: () => Asker | null;
  /** The event was saved, with the link or without it. */
  onLinked: (saved: CalendarEvent, ofSeries: boolean) => void;
}

/** The meeting of the event: to make one, to take over the one it has, or to remove it. */
export function MeetingControls({ on, scope, begin, onLinked }: MeetingControlsProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const words = (said: Sentence) => say([said], t, language);
  const announce = useAnnouncer();
  const toasts = useContext(ToastContext);
  const [held] = useState(holdMeeting);
  const controlsRef = useRef<HTMLDivElement>(null);
  const actionRef = useRef<HTMLButtonElement>(null);
  const noteRef = useRef<HTMLParagraphElement>(null);
  // What the focus is on may go with the next thing shown.
  const mayStrand = useRef(false);
  const onChange = useCallback(
    (changed: () => void) =>
      held.onChange(() => {
        if (controlsRef.current?.contains(document.activeElement)) mayStrand.current = true;
        changed();
      }),
    [held],
  );
  const { shown, isWorking, error } = useSyncExternalStore(onChange, held.read);
  // Chosen once, they count for the next one that is made here as well.
  const [picked, setPicked] = useState('');
  const [linesIn, setLinesIn] = useState<string | null>(null);
  useEffect(() => held.attend(), [held]);
  useEffect(() => held.look(on, scope, language), [held, on, scope, language]);

  useEffect(() => {
    if (!mayStrand.current) return;
    mayStrand.current = false;
    // Whoever moved on while a provider answered keeps their place.
    const { activeElement } = document;
    if (activeElement !== null && activeElement !== document.body) return;
    (actionRef.current ?? noteRef.current)?.focus();
  }, [shown]);

  if (shown === null) return null;

  const act = async (what: MeetingAct) => {
    await held.act(what, {
      t,
      language,
      begin,
      linked: onLinked,
      tell: (said, failed, isOpen) => {
        announce(said);
        if (failed && !isOpen) {
          toasts?.showToast({ message: said, announced: true, durationMs: 0 });
        }
      },
    });
  };
  const hint = (said: Sentence | null) =>
    said && (
      <FocusableNote ref={noteRef} className="form__hint">
        {words(said)}
      </FocusableNote>
    );

  return (
    <div className="form__field" ref={controlsRef}>
      {/* Keys: a focused button never turns into one that does something else. */}
      {shown.is === 'not_yet' && <Fragment key="not_yet">{hint(shown.why)}</Fragment>}
      {shown.is === 'to_make' && (
        <Fragment key="to_make">
          {hint(shown.note)}
          <ToMake
            make={shown}
            picked={picked}
            onPick={setPicked}
            language={linesIn ?? shown.language}
            onLanguage={setLinesIn}
            isWorking={isWorking}
            act={act}
            actionRef={actionRef}
          />
        </Fragment>
      )}
      {shown.is === 'there' && (
        <Fragment key={shown.act.does}>
          {shown.invited && (
            <>
              <FocusableNote className="form__label">{words(shown.invited.label)}</FocusableNote>
              {shown.invited.lines.map((line, at) => (
                <FocusableNote key={at} className="form__hint">
                  {words(line)}
                </FocusableNote>
              ))}
            </>
          )}
          {hint(shown.note)}
          <button
            ref={actionRef}
            type="button"
            className="form__action"
            onClick={() => void act(shown.act)}
            aria-disabled={isWorking || undefined}
          >
            {words(shown.label)}
          </button>
        </Fragment>
      )}
      {error && <FocusableNote className="form__error">{error}</FocusableNote>}
    </div>
  );
}

/** Makes one. */
function ToMake({
  make,
  picked,
  onPick,
  language,
  onLanguage,
  isWorking,
  act,
  actionRef,
}: {
  make: MeetingToMake;
  /** The account that was chosen, by its id. */
  picked: string;
  onPick: (account: string) => void;
  /** That of the lines written into the event. */
  language: string;
  onLanguage: (language: string) => void;
  isWorking: boolean;
  act: (act: MeetingAct) => Promise<void>;
  actionRef: React.Ref<HTMLButtonElement>;
}) {
  const { t, i18n } = useTranslation();
  const words = (said: Sentence) => say([said], t, i18n.language);
  const waitsId = useId();
  const languageId = useId();
  const account = make.accounts.find(({ id }) => id === picked) ?? make.accounts[0];
  const button = (room: boolean) => ({
    type: 'button' as const,
    className: 'form__action',
    onClick: () => void act({ does: 'make', account_id: account.id, room, language }),
    'aria-disabled': isWorking || make.waits !== null || undefined,
    'aria-describedby': make.waits ? waitsId : undefined,
  });

  return (
    <>
      {make.accounts.length > 1 && (
        <label className="form__field">
          <span className="form__label">{t('conferencing.meetingAccount')}</span>
          <select value={account.id} onChange={(e) => onPick(e.target.value)}>
            {make.accounts.map(({ id, name }) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
        </label>
      )}
      {make.waits && (
        <p className="form__hint" id={waitsId}>
          {words(make.waits)}
        </p>
      )}
      {/* Two buttons, each named after its kind of meeting: one stop more instead of a
          dialog. */}
      <button ref={actionRef} {...button(false)}>
        {t('conferencing.createMeeting')}
      </button>
      <button {...button(true)}>{t('conferencing.usePersonalRoom')}</button>
      <FocusableNote className="form__hint">{t('conferencing.personalRoomHint')}</FocusableNote>
      <label className="form__field" htmlFor={languageId}>
        <span className="form__label">{t('conferencing.invitationLanguage')}</span>
        <select
          id={languageId}
          className="form__input"
          value={language}
          onChange={(e) => onLanguage(e.target.value)}
          aria-describedby={`${languageId}-hint`}
        >
          {make.languages.map(({ code, name }) => (
            <option key={code} value={code}>
              {words(name)}
            </option>
          ))}
        </select>
      </label>
      <FocusableNote className="form__hint" id={`${languageId}-hint`}>
        {t('conferencing.invitationLanguageHint')}
      </FocusableNote>
    </>
  );
}
