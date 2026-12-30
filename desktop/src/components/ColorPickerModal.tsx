import { useEffect, useState, type FormEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { hexTyped, writeErrorMessage } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { getOrCreateAdHocColorLabel } from '../api/client';
import type { ColorLabel } from '../api/types';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useContainerActions } from '../state/useContainerActions';
import { ColorComposer } from './ColorComposer';
import { Modal } from './Modal';

const DEFAULT_HEX = '#e53935';

export interface ColorPickerModalProps {
  isOpen: boolean;
  onClose: () => void;
  /** Seed color for the composer (e.g. the item/container's current color). */
  initialHex?: string | null;
  /** Called with the chosen/created color label once the user applies. Answers true where
   *  it said by itself what came of it. */
  onResolve: (label: ColorLabel) => void | Promise<boolean>;
}

/**
 * Compose an arbitrary custom color and apply it. The accessible
 * {@link ColorComposer} (hex text input + hidden native swatch) is the
 * input. "Apply" alone resolves the color to a hidden, hex-deduplicated
 * ad-hoc color label (so the palette stays clean); ticking "save to
 * palette" + a name creates a normal named label instead. Either way the
 * chosen label id is handed back via `onResolve` — the caller decides
 * whether to set a form field (event/task dialog) or write a container
 * binding (sidebar).
 *
 * Rendered as a *local* `<Modal>` by each host, so an opener that is itself
 * a dialog (the event/task editor) keeps its form state mounted underneath.
 */
export function ColorPickerModal({
  isOpen,
  onClose,
  initialHex,
  onResolve,
}: ColorPickerModalProps) {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  const { refreshColorLabels } = useCalendarStore();
  const { createLabel } = useContainerActions();

  const [hex, setHex] = useState(initialHex || DEFAULT_HEX);
  const [saveToPalette, setSaveToPalette] = useState(false);
  const [name, setName] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  // Reset the form each time the modal opens.
  useEffect(() => {
    if (isOpen) {
      setHex(initialHex || DEFAULT_HEX);
      setSaveToPalette(false);
      setName('');
      setError(null);
    }
  }, [isOpen, initialHex]);

  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    if (hexTyped(hex) === null) {
      setError(t('common.colorComposer.invalidHex'));
      return;
    }
    setSubmitting(true);
    try {
      let label: ColorLabel;
      if (saveToPalette) {
        const { said, answer } = await createLabel(name, hex);
        if (!answer?.label) {
          setError(said);
          return;
        }
        label = answer.label;
      } else {
        label = await getOrCreateAdHocColorLabel(hex);
      }
      // Make the new/used label resolvable for the live swatch before the
      // caller binds it.
      await refreshColorLabels();
      if (!(await onResolve(label))) announce(t('dialogs.colorPicker.applied'));
      onClose();
    } catch (err) {
      setError(writeErrorMessage(err, t));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.colorPicker.title')}
      className="modal--color-picker"
      dismissOnBackdrop={false}
    >
      <form className="form" onSubmit={(e) => void onSubmit(e)}>
        {/* FocusableNote (not a static <p>): in Modal's role="application"
            body a bare paragraph is skipped by NVDA's focus-mode traversal, so
            the explanation of Apply vs. "save to palette" was never spoken. */}
        <FocusableNote className="form__hint">
          {t('dialogs.colorPicker.intro')}
        </FocusableNote>
        <div className="form__field">
          <span className="form__label">
            {t('dialogs.colorPicker.colorLabel')}
          </span>
          <ColorComposer
            value={hex}
            onChange={setHex}
            label={t('dialogs.colorPicker.colorLabel')}
          />
        </div>
        <label className="color-picker__save-toggle">
          <input
            type="checkbox"
            checked={saveToPalette}
            onChange={(e) => setSaveToPalette(e.target.checked)}
          />
          <span>{t('dialogs.colorPicker.saveToPalette')}</span>
        </label>
        {saveToPalette && (
          <label className="form__field">
            <span className="form__label">
              {t('dialogs.colorPicker.nameLabel')}
            </span>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              autoComplete="off"
            />
          </label>
        )}
        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}
        <div className="form__actions">
          <button type="button" className="form__action" onClick={onClose}>
            {t('dialogs.cancel')}
          </button>
          <button
            type="submit"
            className="form__action form__action--primary"
            aria-disabled={submitting || undefined}
          >
            {t('dialogs.colorPicker.applyAction')}
          </button>
        </div>
      </form>
    </Modal>
  );
}
