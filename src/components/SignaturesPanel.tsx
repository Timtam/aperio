import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import {
  addSignature,
  changeSignature,
  removeSignature,
  writeErrorMessage,
  type Signature,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useSignatures } from '../state/useCalendarSettings';
import {
  SettingsSelectorDetail,
  type SettingsSelectorGroup,
} from './SettingsSelectorDetail';

/**
 * Signature blocks, managed from Settings.
 *
 * A signature is a named piece of text that goes at the end of a description —
 * a room's join details, a standing note, a department's dial-in.
 *
 * This page WRITES them. Which calendar carries which is set on the calendar,
 * beside its default reminders, and a calendar that has one puts it on new
 * appointments by itself. Every signature stays pickable in the editors
 * regardless of the calendar, because "usually this one" is a default, not a
 * restriction.
 *
 * Plain text, deliberately and only: see `shared/signatures.ts` for why an
 * invitation cannot carry anything else.
 *
 * Laid out as the shared master/detail selector (Calendars, Tasks, Plugins):
 * ONE listbox of signatures — a single tab stop, arrows walk it — and a
 * detail pane editing only the selected one. Every signature used to render
 * its name field, text area and delete button inline, three tab stops each,
 * none of them saying which signature they belonged to.
 */
export function SignaturesPanel() {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  // Authoring only. WHICH calendar carries which signature is a property of
  // the calendar and is set in the calendar's own detail, beside its default
  // reminders — a matrix of every calendar was a poor way to answer a question
  // about one, and it only appeared once a signature existed, so the binding
  // read as missing entirely.
  const { signatures, loading } = useSignatures();

  const [newName, setNewName] = useState('');
  const [newBody, setNewBody] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const sectionRef = useRef<HTMLDivElement>(null);

  const onAdd = useCallback(async () => {
    const name = newName.trim();
    if (!name) {
      setError(t('dialogs.settings.signatures.nameRequired'));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await addSignature(name, newBody);
      setNewName('');
      setNewBody('');
      announce(t('dialogs.settings.signatures.added', { name }));
    } catch (err) {
      setError(writeErrorMessage(err, t));
    } finally {
      setBusy(false);
    }
  }, [newName, newBody, announce, t]);

  const onChange = useCallback(
    async (id: string, patch: Partial<Signature>) => {
      setError(null);
      try {
        const before = signatures.find((s) => s.id === id);
        if (before) await changeSignature({ ...before, ...patch });
        return true;
      } catch (err) {
        setError(writeErrorMessage(err, t));
        return false;
      }
    },
    [signatures, t],
  );

  // Where the selection should land after a delete: the deleted signature's
  // neighbour (the next one, else the previous), not the top of the list.
  const [preferredId, setPreferredId] = useState<string | null>(null);

  const onDelete = useCallback(
    async (sig: Signature) => {
      setBusy(true);
      setError(null);
      const index = signatures.findIndex((s) => s.id === sig.id);
      const neighbour = signatures[index + 1] ?? signatures[index - 1] ?? null;
      setPreferredId(neighbour?.id ?? null);
      try {
        await removeSignature(sig.id);
        refocus.current = true;
        // Deliberately NOT unbinding the calendars that pointed at it: a
        // binding to a signature that no longer exists simply offers nothing,
        // and rewriting other people's calendar settings to tidy up would be a
        // bigger action than the one asked for.
        announce(t('dialogs.settings.signatures.deleted', { name: sig.name }));
      } catch (err) {
        setError(writeErrorMessage(err, t));
      } finally {
        setBusy(false);
      }
    },
    [signatures, announce, t],
  );

  // After a delete, once the list shows without the signature: the delete
  // button unmounted with its detail pane, and without a new home focus falls
  // to <body> and the screen reader leaves application mode. The list is the
  // stable stop and announces the signature the selection moved on to; when
  // the LAST signature went, the list is gone as well, so the panel itself
  // takes focus.
  const refocus = useRef(false);
  useEffect(() => {
    if (busy || !refocus.current) return;
    refocus.current = false;
    const list = sectionRef.current?.querySelector<HTMLElement>('[role="listbox"]');
    (list ?? sectionRef.current)?.focus();
  }, [busy]);

  const groups = useMemo<SettingsSelectorGroup<Signature>[]>(
    () => [{ id: 'all', label: '', items: signatures }],
    [signatures],
  );
  const summaryOf = useCallback(
    (sig: Signature) => {
      const firstLine = sig.body
        .split('\n')
        .map((line) => line.trim())
        .find((line) => line.length > 0);
      if (!firstLine) return t('dialogs.settings.signatures.summaryEmpty');
      // Code points, not UTF-16 units — a slice through an emoji would leave a
      // lone surrogate in the option's name.
      const chars = Array.from(firstLine);
      return chars.length > 60 ? `${chars.slice(0, 60).join('')}…` : firstLine;
    },
    [t],
  );

  return (
    <div className="settings-panel" ref={sectionRef} tabIndex={-1}>
      <h3>{t('dialogs.settings.signatures.heading')}</h3>
      <p className="form__hint">{t('dialogs.settings.signatures.intro')}</p>

      {error && (
        <p className="form__error" role="alert">
          {error}
        </p>
      )}

      {loading ? (
        <p className="form__hint">{t('dialogs.settings.signatures.loading')}</p>
      ) : signatures.length === 0 ? (
        <p className="form__hint">{t('dialogs.settings.signatures.empty')}</p>
      ) : (
        <SettingsSelectorDetail<Signature>
          groups={groups}
          getItemId={signatureId}
          getItemName={(sig) => sig.name}
          getItemSummary={summaryOf}
          // The same summary the option SPEAKS, shown — sighted users get
          // the same "which one is this" cue as screen-reader users.
          getItemBadge={summaryOf}
          preferredItemId={preferredId}
          selectorLabel={t('dialogs.settings.signatures.selectorLabel')}
          optionLabel={({ name, summary }) =>
            t('dialogs.settings.signatures.optionLabel', { name, summary })
          }
          detailHeading={({ name }) =>
            t('dialogs.settings.signatures.detailHeading', { name })
          }
          // The panel's own heading above is an <h3>; a second one in the
          // same section would read as its sibling rather than as the
          // selected signature's detail.
          detailHeadingLevel={4}
          renderDetail={(sig) => (
            <SignatureDetail
              signature={sig}
              busy={busy}
              onChange={onChange}
              onDelete={() => void onDelete(sig)}
            />
          )}
        />
      )}

      <form
        className="form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!busy) void onAdd();
        }}
      >
        <h4>{t('dialogs.settings.signatures.addHeading')}</h4>
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.settings.signatures.nameLabel')}
          </span>
          <input
            type="text"
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            autoComplete="off"
          />
        </label>
        <label className="form__field">
          <span className="form__label">
            {t('dialogs.settings.signatures.bodyLabel')}
          </span>
          <textarea
            rows={4}
            value={newBody}
            onChange={(e) => setNewBody(e.target.value)}
          />
          <span className="form__hint">
            {t('dialogs.settings.signatures.bodyHint')}
          </span>
        </label>
        <button type="submit" className="form__action" aria-disabled={busy}>
          {t('dialogs.settings.signatures.add')}
        </button>
      </form>
    </div>
  );
}

/** Stable accessor for the selector (module scope — it feeds the navigation
 *  memos, so its identity must not change per render). */
function signatureId(sig: Signature): string {
  return sig.id;
}

/** The selected signature, edited in place. Writes on blur, like the phone's
 *  marker rows: no Save to hunt for, and backing out cannot lose an edit.
 *  Remounted by the selector whenever the selection changes. */
function SignatureDetail({
  signature,
  busy,
  onChange,
  onDelete,
}: {
  signature: Signature;
  busy: boolean;
  /** Answers whether it is stored. */
  onChange: (id: string, patch: Partial<Signature>) => Promise<boolean>;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  // What was typed stays until it is stored.
  const [typed, setTyped] = useState<{ name?: string; body?: string }>({});
  const name = typed.name ?? signature.name;
  const body = typed.body ?? signature.body;
  const underWay = useRef({ name: 0, body: 0 });
  const save = async (field: 'name' | 'body', value: string) => {
    const was = typed[field];
    if (value !== signature[field]) {
      underWay.current[field] += 1;
      const stored = await onChange(signature.id, { [field]: value });
      underWay.current[field] -= 1;
      if (!stored) return;
    }
    // The signature shows what is being stored already. Only once that is through is it known.
    if (underWay.current[field] > 0) return;
    setTyped((now) => (now[field] === was ? { ...now, [field]: undefined } : now));
  };

  return (
    // A plain form block: the detail region already draws the border, and
    // the bordered list-row class inside it drew a second one.
    <div className="form">
      <label className="form__field">
        <span className="form__label">
          {t('dialogs.settings.signatures.nameLabel')}
        </span>
        <input
          type="text"
          value={name}
          onChange={(e) => setTyped((now) => ({ ...now, name: e.target.value }))}
          onBlur={() => {
            if (name.trim()) void save('name', name.trim());
          }}
        />
      </label>
      <label className="form__field">
        <span className="form__label">
          {t('dialogs.settings.signatures.bodyLabel')}
        </span>
        <textarea
          rows={4}
          value={body}
          onChange={(e) => setTyped((now) => ({ ...now, body: e.target.value }))}
          onBlur={() => void save('body', body)}
        />
      </label>
      <button
        type="button"
        className="form__action form__action--destructive"
        aria-disabled={busy}
        aria-label={`${t('dialogs.settings.signatures.delete')}: ${signature.name}`}
        onClick={() => {
          if (!busy) onDelete();
        }}
      >
        {t('dialogs.settings.signatures.delete')}
      </button>
    </div>
  );
}
