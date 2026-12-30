import { useCallback, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';

import { say, type AccountForm, type AccountFormField } from '@aperio/shared';

import { FocusableNote } from '../a11y/FocusableNote';

/**
 * The fields of an account, drawn in the order the core has them
 * (`host_core::account_form`), with what is to be known before they are filled in. Which
 * there are, and what they are called, their adapter declares: no provider is known here.
 *
 * ## Paths
 *
 * A `directory` or `file` field keeps its text input and gains a browse button
 * beside it. The input stays because typing a path is the reliable way in: it
 * works with the keyboard alone, it is what the SFTP key field has always
 * done, and a picker that REPLACED it would take that away. The button is the
 * convenience, not the mechanism.
 *
 * Cancelling changes nothing, deliberately — a picker that cleared the field on
 * cancel would destroy a path the user had typed, and "I changed my mind about
 * browsing" is not "I want this empty".
 */
export function AccountSchemaForm({
  form,
  values,
  onChange,
}: {
  form: AccountForm;
  /** What its fields hold, by their keys (`valuesOf`). */
  values: Record<string, string | boolean>;
  onChange: (key: string, value: string | boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  /** The path inputs, so focus can land on the one that just changed. */
  const pathInputs = useRef<Record<string, HTMLInputElement | null>>({});
  const [browseError, setBrowseError] = useState<string | null>(null);

  const browse = useCallback(
    async (field: AccountFormField, button: HTMLButtonElement | null) => {
      setBrowseError(null);
      let picked: string | null;
      try {
        picked = (await openFileDialog({
          multiple: false,
          directory: field.kind === 'directory',
        })) as string | null;
      } catch (err) {
        // Never silent: a dialog that refuses to open would otherwise look
        // like a button that does nothing, and the way out — type the path —
        // is not obvious unless it is said.
        setBrowseError(
          t('dialogs.accounts.browseFailed', {
            message: err instanceof Error ? err.message : String(err),
          }),
        );
        button?.focus();
        return;
      }
      // Cancelled. The field keeps whatever it had, and focus goes back to the
      // button the user pressed — nothing happened, so nothing should move.
      if (picked == null) {
        button?.focus();
        return;
      }
      onChange(field.key, picked);
      // Land on the input itself: the screen reader then reads the field and
      // its NEW value, which is the confirmation. Announcing it separately
      // would say the path twice.
      pathInputs.current[field.key]?.focus();
    },
    [onChange, t],
  );

  return (
    <>
      {form.notes.map((note, index) => (
        <FocusableNote key={index} className="form__hint">
          {say(note, t, i18n.language)}
        </FocusableNote>
      ))}
      {form.fields.map((field) => {
        const description = field.hint;
        const held = values[field.key];
        if (field.kind === 'bool') {
          return (
            <div key={field.key}>
              <label className="form__checkbox">
                <input
                  type="checkbox"
                  checked={held === true}
                  onChange={(e) => onChange(field.key, e.target.checked)}
                />
                <span>{field.label}</span>
              </label>
              {description && (
                <FocusableNote className="form__hint">
                  {description}
                </FocusableNote>
              )}
            </div>
          );
        }
        const value = typeof held === 'string' ? held : '';
        if (field.kind === 'choice') {
          // A native <select>, so the set stays closed and the browser gives
          // us keyboard behaviour and the listbox role for nothing. A text box
          // would let a typo through, and several adapters do not reject one —
          // the FTPS plugin falls back to explicit and connects differently
          // than the user asked, with nothing said.
          return (
            <label className="form__field" key={field.key}>
              <span className="form__label">{field.label}</span>
              <select
                value={value}
                onChange={(e) => onChange(field.key, e.target.value)}
                required={field.required}
              >
                {field.options.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
              {description && <span className="form__hint">{description}</span>}
            </label>
          );
        }
        const isPath = field.kind === 'directory' || field.kind === 'file';
        return (
          <label className="form__field" key={field.key}>
            <span className="form__label">{field.label}</span>
            <div className={isPath ? 'form__path' : undefined}>
              <input
                ref={
                  isPath
                    ? (el) => {
                        pathInputs.current[field.key] = el;
                      }
                    : undefined
                }
                type={
                  field.kind === 'secret'
                    ? 'password'
                    : field.kind === 'number'
                      ? 'number'
                      : 'text'
                }
                inputMode={
                  field.kind === 'url'
                    ? 'url'
                    : field.kind === 'number'
                      ? 'numeric'
                      : undefined
                }
                value={value}
                onChange={(e) => onChange(field.key, e.target.value)}
                autoComplete="off"
                spellCheck={false}
                required={field.required}
              />
              {isPath && (
                // Named after its field, because a form can carry two of these
                // — a folder to sync into and a key file — and "Browse" twice
                // in a row tells a screen-reader user nothing about which.
                <button
                  type="button"
                  className="form__action"
                  aria-label={t(
                    field.kind === 'directory'
                      ? 'dialogs.accounts.browseDirectoryNamed'
                      : 'dialogs.accounts.browseFileNamed',
                    { field: field.label },
                  )}
                  onClick={(e) => void browse(field, e.currentTarget)}
                >
                  {t('dialogs.accounts.browse')}
                </button>
              )}
            </div>
            {description && <span className="form__hint">{description}</span>}
          </label>
        );
      })}
      {browseError && (
        <FocusableNote className="form__error">{browseError}</FocusableNote>
      )}
    </>
  );
}
