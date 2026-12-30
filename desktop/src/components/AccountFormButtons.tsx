import { useId } from 'react';
import { useTranslation } from 'react-i18next';

import { TESTING, type OpenAccountForm } from '../state/useAccountForm';

/**
 * The buttons an adapter offers in the form of its accounts, and the one that tries what is
 * typed, where there is something to try. `busy`: the form is being saved.
 */
export function AccountFormButtons({
  open,
  busy,
}: {
  open: OpenAccountForm;
  busy: boolean;
}) {
  const { t } = useTranslation();
  const id = useId();
  const { form, running, run, test } = open;
  if (form === null) return null;
  const rests = running !== null || busy;
  return (
    <>
      {form.actions.map((action) => (
        <button
          key={action.key}
          type="button"
          className="form__action"
          onClick={() => {
            if (!rests) void run(action);
          }}
          aria-disabled={rests || undefined}
          aria-describedby={action.hint ? `${id}-${action.key}` : undefined}
        >
          {(running === action.key && action.busy_label) || action.label}
          {action.hint && (
            <span id={`${id}-${action.key}`} hidden>
              {action.hint}
            </span>
          )}
        </button>
      ))}
      {form.can_test && (
        <button
          type="button"
          className="form__action"
          onClick={() => {
            if (!rests) void test();
          }}
          aria-disabled={rests || undefined}
        >
          {t(
            running === TESTING
              ? 'dialogs.accounts.testing'
              : 'dialogs.accounts.testConnection',
          )}
        </button>
      )}
    </>
  );
}
