import { useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { errorMessage, OpenDay } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { CheckList } from './CheckList';
import { useDayMarkers } from '../state/useDayMarkers';
import { Modal } from './Modal';

/**
 * Tick a day with the user's own markers.
 *
 * One checkbox per marker, in the order the user arranged them, all of them
 * live: a tick writes straight through rather than waiting for a Save. The
 * whole point of the feature is that recording a day costs almost nothing, and
 * a confirm step at the end would be most of its cost.
 *
 * That makes the dialog's "Close" genuinely a close, not a cancel — which is
 * why there is no Cancel button offering an undo that does not exist. Unticking
 * is the undo.
 */
export function DayLogDialog({
  isOpen,
  onClose,
  day,
  dayLabel,
}: {
  isOpen: boolean;
  onClose: () => void;
  /** Local day key, `YYYY-MM-DD`. */
  day: string;
  /** The day as the user reads it, for the dialog title. */
  dayLabel: string;
}) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { markers, loading: loadingMarkers, error: markersFailed } = useDayMarkers();
  const [ticked, setTicked] = useState<ReadonlySet<string>>(new Set());
  const openDay = useRef<OpenDay | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The day's own read, apart from that of the markers: until it is there, the
  // checkboxes would say that the day has none.
  const [loadingLog, setLoadingLog] = useState(true);
  const [logFailed, setLogFailed] = useState(false);
  const introId = useId();
  const introRef = useRef<HTMLParagraphElement | null>(null);

  // Load the day each time the dialog opens, not once per mount: the same
  // dialog serves whichever day the user is standing on.
  useEffect(() => {
    if (!isOpen) return;
    const opened = new OpenDay(day, setTicked);
    openDay.current = opened;
    let cancelled = false;
    setTicked(new Set());
    setError(null);
    setLoadingLog(true);
    setLogFailed(false);
    void (async () => {
      try {
        await opened.read();
      } catch (err) {
        if (!cancelled) {
          setError(errorMessage(err));
          setLogFailed(true);
        }
      } finally {
        if (!cancelled) setLoadingLog(false);
      }
    })();
    return () => {
      cancelled = true;
      opened.close();
    };
  }, [isOpen, day]);

  const onToggle = async (id: string, name: string) => {
    try {
      await openDay.current?.tick(id);
    } catch (err) {
      setError(errorMessage(err));
      announce(t('dialogs.dayLog.writeFailed', { name }));
    }
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.dayLog.title', { day: dayLabel })}
      className="modal--form modal--narrow"
      initialFocusRef={introRef}
      describedById={introId}
    >
      <p id={introId} ref={introRef} tabIndex={-1} className="form__hint">
        {t('dialogs.dayLog.intro')}
      </p>

      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}

      {loadingMarkers || loadingLog ? (
        <p className="form__hint">{t('dialogs.dayLog.loading')}</p>
      ) : logFailed || markersFailed ? (
        // Say nothing about the vocabulary here. "You have no markers yet" is
        // an invitation to create one, and showing it to somebody who has ten
        // and hit a read error would be a lie — the error above is the truth.
        <p className="form__hint">{t('dialogs.dayLog.readFailed')}</p>
      ) : markers.length === 0 ? (
        <p className="form__hint">{t('dialogs.dayLog.noMarkers')}</p>
      ) : (
        <CheckList
          items={markers.map((m) => ({
            id: m.id,
            name: m.name,
            symbol: m.symbol,
            checked: ticked.has(m.id),
          }))}
          onToggle={(item) => void onToggle(item.id, item.name)}
        />
      )}

      <div className="modal__actions">
        <button type="button" className="form__action" onClick={onClose}>
          {t('dialogs.dayLog.close')}
        </button>
      </div>
    </Modal>
  );
}
