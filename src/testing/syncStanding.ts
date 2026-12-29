// How the sync stands, as the host tells it, for the tests of what shows and says it.

import type { Message, SyncNews, SyncStanding } from '@aperio/shared';

const SENTENCE = 'dialogs.settings.sync';

/** The core says `key`. */
export const keyed = (key: string): Message => [{ key, slots: {} }];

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
  ...over,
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
