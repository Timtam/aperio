import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import {
  fieldIds,
  onHostEvent,
  resolveSyncConflicts,
  say,
  stillOpen,
  syncConflicts,
  type ConflictCard,
  type ConflictField,
  type Message,
  type ResolutionChoice,
  writeErrorMessage,
} from '@aperio/shared';
import { Modal } from './Modal';

/**
 * Conflict-resolution dialog for the cross-device sync layer
 * (DESIGN.md §19.3).
 *
 * A task edited on two devices differs in several fields. Each item is ONE card
 * with a "resolve all of this item" action — you almost never want to keep 2 of
 * 3 fields from different devices; the values and the buttons of a single field
 * stay under it for the rare mixed resolution. What the card says comes from
 * the host.
 *
 * Loads on open + on every `sync_conflicts` the host tells. Resolutions
 * fire optimistically (the row/group vanishes on click; the next event re-syncs
 * the canonical state).
 */
export interface SyncConflictsDialogProps {
  isOpen: boolean;
  onClose: () => void;
}

/** Says a message of the host in the reader's language. */
type Say = (message: Message) => string;

export function SyncConflictsDialog({
  isOpen,
  onClose,
}: SyncConflictsDialogProps) {
  const { t, i18n } = useTranslation();
  const inWords: Say = (message) => say(message, t, i18n.language);
  const announce = useAnnouncer();
  const [cards, setCards] = useState<ConflictCard[]>([]);
  const count = cards.reduce((sum, card) => sum + card.fields.length, 0);
  // False until the first read settles. Without it the dialog
  // rendered the "Keine Konflikte" copy against the initial empty array before
  // the load returned — the user heard "no conflicts", pressed Escape, and left
  // real conflicts unresolved.
  const [loaded, setLoaded] = useState(false);
  // True when the load FAILED — distinct from a genuine empty result, so a
  // transient backend/IPC error doesn't render/announce the false "no conflicts".
  const [loadError, setLoadError] = useState(false);
  // The cards currently resolving — disables that card's buttons + marks it
  // aria-busy until the round-trip settles.
  const [busyKeys, setBusyKeys] = useState<Set<string>>(new Set());
  // Why the last decision was not stored.
  const [undecided, setUndecided] = useState<string | null>(null);
  const listRef = useRef<HTMLUListElement>(null);
  // Stable id for the always-rendered intro note so reparkFocus can fall back
  // to it once the list <ul> has unmounted (the last conflict resolved).
  const introId = useId();
  // The intro note holds focus on open but reads the "loading" text; once the
  // first load settles its text changes, but a focused element isn't re-read —
  // so announce the real count/empty state exactly once.
  const announcedLoadRef = useRef(false);

  const refresh = useCallback(() => {
    syncConflicts()
      .then((open) => {
        setCards(open);
        setLoadError(false);
      })
      .catch((err) => {
        console.warn('sync_conflicts failed', err);
        setLoadError(true);
      })
      .finally(() => setLoaded(true));
  }, []);

  useEffect(() => {
    if (!isOpen) return undefined;
    refresh();
    return onHostEvent('sync_conflicts', refresh);
  }, [isOpen, refresh]);

  // Speak the real state once the first load settles (see announcedLoadRef).
  useEffect(() => {
    if (!loaded || announcedLoadRef.current) return;
    announcedLoadRef.current = true;
    announce(
      loadError
        ? t('dialogs.syncConflicts.loadError')
        : count === 0
          ? t('dialogs.syncConflicts.empty')
          : t('dialogs.syncConflicts.intro', { count }),
    );
  }, [loaded, loadError, count, announce, t]);

  // Re-park focus on the listbox so the user keeps walking the remaining
  // cards after a row/group unmounts (otherwise focus drops to <body>).
  // On the LAST conflict the <ul> itself unmounts (replaced by the "Keine
  // Konflikte" intro), so listRef is null and focusing it would be a no-op that
  // strands focus on <body> — NVDA leaves application mode with the dialog
  // still up. Fall back to the always-rendered intro note (it now reads the
  // empty state) so focus stays inside the role="application" body and the new
  // state is spoken.
  const reparkFocus = useCallback(() => {
    requestAnimationFrame(() => {
      (listRef.current ?? document.getElementById(introId))?.focus({
        preventScroll: true,
      });
    });
  }, [introId]);

  // A REMOTE `sync_conflicts` refresh (another device resolved a
  // conflict) can unmount the card the user is focused in, dropping focus to
  // <body>. The local resolve paths already reparkFocus, but nothing handled the
  // remote case. Repark only when focus was actually stranded — a refresh that
  // leaves the focused card (or the Copy button) mounted must not steal it. The
  // first-commit skip avoids racing Modal's open-focus onto the intro.
  const seenCardsRef = useRef(false);
  useEffect(() => {
    if (!seenCardsRef.current) {
      seenCardsRef.current = true;
      return;
    }
    if (document.activeElement === document.body) reparkFocus();
  }, [cards, reparkFocus]);

  /** Decides the fields `ids` of `card`: they leave at once, and come back where
   *  the host could not store the decision. */
  const resolve = async (card: ConflictCard, ids: number[], choice: ResolutionChoice) => {
    setUndecided(null);
    setBusyKeys((prev) => new Set(prev).add(card.key));
    setCards((prev) => stillOpen(prev, ids));
    reparkFocus();
    try {
      announce(inWords(await resolveSyncConflicts(ids, choice)));
    } catch (err) {
      console.warn('resolve_sync_conflicts failed', err);
      const message = writeErrorMessage(err, t);
      setUndecided(message);
      announce(message, 'assertive');
      refresh();
    } finally {
      setBusyKeys((prev) => {
        const next = new Set(prev);
        next.delete(card.key);
        return next;
      });
    }
  };

  const onCopy = async () => {
    try {
      await navigator.clipboard.writeText(conflictsToText(cards, count, t, inWords));
      announce(t('dialogs.syncConflicts.copied'));
    } catch (err) {
      console.warn('copy sync conflicts failed', err);
      announce(t('dialogs.syncConflicts.copyFailed'), 'assertive');
    }
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.syncConflicts.title')}
      className="sync-conflicts-dialog"
    >
      <FocusableNote id={introId} className="sync-conflicts__intro">
        {!loaded
          ? t('dialogs.syncConflicts.loading')
          : loadError
            ? t('dialogs.syncConflicts.loadError')
            : count === 0
              ? t('dialogs.syncConflicts.empty')
              : t('dialogs.syncConflicts.intro', { count })}
      </FocusableNote>
      {undecided != null && (
        <FocusableNote className="sync-panel__error form__error">{undecided}</FocusableNote>
      )}
      {count > 0 && (
        <button
          type="button"
          className="sync-conflicts__copy"
          onClick={() => void onCopy()}
        >
          {t('dialogs.syncConflicts.copy')}
        </button>
      )}
      {cards.length > 0 && (
        <ul
          ref={listRef}
          tabIndex={-1}
          className="sync-conflicts__list"
          aria-label={t('dialogs.syncConflicts.listLabel')}
        >
          {cards.map((card) => (
            <Card
              key={card.key}
              card={card}
              t={t}
              inWords={inWords}
              busy={busyKeys.has(card.key)}
              onResolve={(ids, choice) => void resolve(card, ids, choice)}
            />
          ))}
        </ul>
      )}
    </Modal>
  );
}

interface CardProps {
  card: ConflictCard;
  t: ReturnType<typeof useTranslation>['t'];
  inWords: Say;
  busy: boolean;
  onResolve: (ids: number[], choice: ResolutionChoice) => void;
}

function Card({ card, t, inWords, busy, onResolve }: CardProps) {
  const headingId = useId();
  const kind = inWords(card.kind);
  const name = inWords(card.name);
  const count = card.fields.length;
  // Context folded into every button's accessible name so an SR user knows which
  // item they're acting on without back-arrowing to the heading.
  const context = t('dialogs.syncConflicts.groupActionAriaContext', { kind, name, count });

  return (
    <li
      className="sync-conflict-group"
      role="group"
      aria-labelledby={headingId}
      aria-busy={busy || undefined}
    >
      <div id={headingId} className="sync-conflict-group__heading">
        <span className="sync-conflict-group__kind">{kind}</span>
        <strong className="sync-conflict-group__name">{name}</strong>
        <span className="sync-conflict-group__count">
          {t('dialogs.syncConflicts.groupConflictCount', { count })}
        </span>
      </div>
      <p className="sync-conflict-group__source">{inWords(card.source)}</p>
      {/* Primary path: resolve ALL of this item's fields the same way. Only
          when there's more than one field — for a single-field item the group
          buttons would just duplicate the field's own keep/take below. */}
      {count > 1 && (
        <div className="sync-conflict-group__actions">
          <ChoiceButton
            label={t('dialogs.syncConflicts.actionKeepAllLocal')}
            context={context}
            busy={busy}
            onChoose={() => onResolve(fieldIds(card), 'keep_local')}
          />
          <ChoiceButton
            label={t('dialogs.syncConflicts.actionTakeAllRemote')}
            context={context}
            busy={busy}
            onChoose={() => onResolve(fieldIds(card), 'take_remote')}
          />
        </div>
      )}
      {/* Per-field detail + escape hatch (rare mixed resolution). */}
      <ul className="sync-conflict-group__fields">
        {card.fields.map((field) => (
          <FieldRow
            key={field.id}
            field={field}
            item={name}
            t={t}
            inWords={inWords}
            busy={busy}
            onResolve={(choice) => onResolve([field.id], choice)}
          />
        ))}
      </ul>
    </li>
  );
}

interface FieldRowProps {
  field: ConflictField;
  /** What the item is called. */
  item: string;
  t: ReturnType<typeof useTranslation>['t'];
  inWords: Say;
  busy: boolean;
  onResolve: (choice: ResolutionChoice) => void;
}

function FieldRow({ field, item, t, inWords, busy, onResolve }: FieldRowProps) {
  const nameId = useId();
  const hereId = useId();
  const thereId = useId();
  const name = inWords(field.name);
  // Per-field context: item name + THIS field, so a per-field button doesn't
  // read identically to the group action or the sibling fields.
  const context = t('dialogs.syncConflicts.fieldActionAriaContext', { name: item, field: name });
  return (
    // The label ties together the field name AND both candidate values, so the
    // whole "Field: X — this device Y, other device Z" reads when a SR user tabs
    // into the group. Without the values in the accessible name they'd be
    // unreachable: the Modal body is role="application" (NVDA stays in focus
    // mode), where only focusable elements — not the static value text — are
    // navigable.
    <li
      className="sync-conflict-field"
      role="group"
      aria-labelledby={`${nameId} ${hereId} ${thereId}`}
    >
      <div id={nameId} className="sync-conflict-field__label">
        {t('dialogs.syncConflicts.fieldLabel', { field: name })}
      </div>
      <div className="sync-conflict-field__values">
        <div id={hereId}>{inWords(field.here)}</div>
        <div id={thereId}>{inWords(field.there)}</div>
      </div>
      <div className="sync-conflict-field__actions">
        <ChoiceButton
          label={t('dialogs.syncConflicts.actionKeepLocal')}
          context={context}
          busy={busy}
          onChoose={() => onResolve('keep_local')}
        />
        <ChoiceButton
          label={t('dialogs.syncConflicts.actionTakeRemote')}
          context={context}
          busy={busy}
          onChoose={() => onResolve('take_remote')}
        />
      </div>
    </li>
  );
}

function ChoiceButton({
  label,
  context,
  busy,
  onChoose,
}: {
  label: string;
  context: string;
  busy: boolean;
  onChoose: () => void;
}) {
  return (
    <button
      type="button"
      disabled={busy}
      aria-label={`${label} — ${context}`}
      onClick={onChoose}
    >
      {label}
    </button>
  );
}

/** Every conflict as a readable, paste-able block — for reporting a sync problem
 *  from the dialog. */
function conflictsToText(
  cards: ConflictCard[],
  count: number,
  t: ReturnType<typeof useTranslation>['t'],
  inWords: Say,
): string {
  const items = cards.map((card, at) => [
    `[${at + 1}] ${inWords(card.kind)}: ${inWords(card.name)} (${card.key})`,
    `    ${inWords(card.source)}`,
    ...card.fields.flatMap((field) => [
      `    ${t('dialogs.syncConflicts.fieldLabel', { field: inWords(field.name) })}`,
      `        ${inWords(field.here)}`,
      `        ${inWords(field.there)}`,
    ]),
    '',
  ]);
  return [t('dialogs.syncConflicts.copyHeader', { count }), '', ...items.flat()].join('\n');
}
