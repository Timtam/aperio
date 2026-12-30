import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { useTranslation } from 'react-i18next';
import {
  askedBetween,
  hostCall,
  onHostEvent,
  readErrorMessage,
  say,
  type SyncLogLine,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { useDateFormat } from '../intl/dateFormat';
import { useQuestions } from '../state/useQuestions';
import { useSyncActions } from '../state/useSyncActions';

export interface SyncProtocolSectionProps {
  /** Of the heading, for whoever comes into the section. */
  headingId: string;
}

/**
 * Settings → Synchronisation: how the last rounds went, the newest first (DESIGN.md §19.9).
 * The host words them and says when one was added.
 */
export function SyncProtocolSection({ headingId }: SyncProtocolSectionProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const fmt = useDateFormat();
  const actions = useSyncActions();
  const { begin, questionDialog } = useQuestions();
  /** `null` until they are read. */
  const [lines, setLines] = useState<SyncLogLine[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isClearing, setIsClearing] = useState(false);
  const emptyRef = useRef<HTMLParagraphElement>(null);
  const errorRef = useRef<HTMLParagraphElement>(null);

  const read = useCallback(() => {
    hostCall('sync_log').then(
      (all) => {
        setLines(all);
        setError(null);
      },
      (err: unknown) => setError(readErrorMessage(err, t)),
    );
  }, [t]);
  useEffect(() => read(), [read]);
  useEffect(() => onHostEvent('sync_log', read), [read]);

  const clear = async () => {
    const asker = isClearing ? null : begin();
    if (asker === null) return;
    setError(null);
    const told = await actions.clearLog(askedBetween(asker, setIsClearing));
    setIsClearing(false);
    if (told === null) return;
    const failed = told.stands === 'nothing';
    // The list and its button are gone, or the reason is to be read: landing on it does.
    if (failed) setError(told.said);
    else {
      setLines([]);
      announce(told.said);
    }
    requestAnimationFrame(() => {
      (failed ? errorRef : emptyRef).current?.focus({ preventScroll: true });
    });
  };

  // One stop for the whole list; the arrow keys go through it. The active row is named only
  // while the list has the focus: NVDA would read it aloud as soon as the list appears.
  const [active, setActive] = useState(0);
  const [hasFocus, setHasFocus] = useState(false);
  const idPrefix = useId();
  const optionId = (index: number) => `${idPrefix}-round-${index}`;
  const count = lines?.length ?? 0;
  useEffect(() => {
    setActive((index) => Math.min(index, Math.max(0, count - 1)));
  }, [count]);
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey || count === 0) return;
    const goes: Partial<Record<string, number>> = {
      ArrowDown: Math.min(active + 1, count - 1),
      ArrowUp: Math.max(active - 1, 0),
      Home: 0,
      End: count - 1,
    };
    const to = goes[e.key];
    if (to === undefined) return;
    e.preventDefault();
    setActive(to);
  };

  const row = (line: SyncLogLine, index: number) => {
    const { id, success } = line;
    const time = fmt.format(new Date(line.at), 'PPPp');
    const trigger = say(line.trigger, t, language);
    const took = line.took ? say(line.took, t, language) : null;
    const summary = say(line.summary, t, language);
    const isActive = hasFocus && index === active;
    return (
      <li
        key={id}
        id={optionId(index)}
        role="option"
        aria-selected={isActive}
        aria-label={[time, trigger, took, summary].filter(Boolean).join(', ')}
        className={
          `sync-panel__protocol-row sync-panel__protocol-row--${success ? 'ok' : 'fail'}` +
          (isActive ? ' sync-panel__protocol-row--active' : '')
        }
      >
        <span aria-hidden="true" className="sync-panel__protocol-glyph">
          {success ? '✓' : '✗'}
        </span>
        <div aria-hidden="true" className="sync-panel__protocol-meta">
          <span className="sync-panel__protocol-time">{time}</span>
          <span className="sync-panel__protocol-trigger">{trigger}</span>
          {took && <span className="sync-panel__protocol-duration">{took}</span>}
        </div>
        <p aria-hidden="true" className="sync-panel__protocol-summary">
          {summary}
        </p>
      </li>
    );
  };

  return (
    <section aria-labelledby={headingId} className="sync-panel__protocol">
      <h3 id={headingId}>{t('dialogs.settings.sync.protocolTitle')}</h3>
      <FocusableNote>{t('dialogs.settings.sync.protocolBody')}</FocusableNote>
      {error && (
        <FocusableNote ref={errorRef} className="sync-panel__error form__error">
          {error}
        </FocusableNote>
      )}
      {lines !== null && count === 0 && (
        <FocusableNote ref={emptyRef} className="sync-panel__hint">
          {t('dialogs.settings.sync.protocolEmpty')}
        </FocusableNote>
      )}
      {lines !== null && count > 0 && (
        <>
          <ul
            role="listbox"
            tabIndex={0}
            className="sync-panel__protocol-list"
            aria-label={t('dialogs.settings.sync.protocolListLabel')}
            aria-activedescendant={hasFocus ? optionId(active) : undefined}
            onFocus={() => setHasFocus(true)}
            onBlur={() => setHasFocus(false)}
            onKeyDown={onKeyDown}
          >
            {lines.map(row)}
          </ul>
          <div className="sync-panel__actions">
            <button
              type="button"
              aria-disabled={isClearing}
              aria-busy={isClearing}
              onClick={() => void clear()}
            >
              {isClearing
                ? t('dialogs.settings.sync.protocolClearing')
                : t('dialogs.settings.sync.protocolClear')}
            </button>
          </div>
        </>
      )}
      {questionDialog}
    </section>
  );
}
