// How the sync stands, as the host tells it, for the tests of what shows and says it.

import type { SyncNews, SyncStanding, SyncWaitsFor } from '../index';

import { keyed, words } from './removals';

const SENTENCE = 'dialogs.settings.sync';

/** One that is synced; `over` says what is another. */
export const aStanding = (over: Partial<SyncStanding> = {}): SyncStanding => ({
  configured: true,
  in_flight: false,
  last_synced_at: null,
  e2e_enabled: false,
  schema_too_old: false,
  min_app_version_required: null,
  sustained_failure: false,
  stale_device_since: null,
  last_error_code: null,
  conflicts: 0,
  tone: 'synced',
  needs_you: false,
  label: keyed('syncStatus.synced'),
  failure: [],
  outdated: null,
  question: null,
  ...over,
});

/** One that waits for an answer, and asks for a passphrase where `passphrase` names it. */
export const askedAbout = (about: SyncWaitsFor, passphrase?: string): SyncStanding =>
  aStanding({
    tone: 'error',
    needs_you: true,
    label: keyed('syncStatus.waitsForYou'),
    question: {
      about,
      title: words('Die Frage'),
      text: words('Worum es geht.'),
      passphrase: passphrase === undefined ? null : words(passphrase),
      yes: words('Weiter'),
      busy_label: words('Läuft'),
    },
  });

/** One whose last round failed with `code`, and what the core says of it. */
export const failedWith = (code: string, label: string, failure: string): SyncStanding =>
  aStanding({
    last_error_code: code,
    tone: 'error',
    needs_you: true,
    label: keyed(`syncStatus.${label}`),
    failure: keyed(`${SENTENCE}.${failure}`),
  });

/** What the host tells of it. */
export const newsOf = (standing: SyncStanding, over: Partial<SyncNews> = {}): SyncNews => ({
  ...standing,
  said: [],
  urgent: false,
  report: null,
  ...over,
});

/** What a round did that did nothing. */
export const aReport = (over: Partial<NonNullable<SyncNews['report']>> = {}) =>
  ({ applied: 0, conflicts: 0, ...over }) as NonNullable<SyncNews['report']>;
