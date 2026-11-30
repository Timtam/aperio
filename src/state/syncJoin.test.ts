import { describe, expect, it } from 'vitest';
import { joinDatasetQuestion, type JoinPreview } from '@aperio/shared';

import i18n from '../i18n';

const de = i18n.getFixedT('de') as unknown as (key: string, vars?: Record<string, unknown>) => string;
const when = (iso: string) => `[${iso.slice(0, 10)}]`;

const existing = (extra: Partial<Extract<JoinPreview, { kind: 'existing' }>> = {}): JoinPreview => ({
  kind: 'existing',
  snapshot_timestamp: '2026-11-20T08:00:00Z',
  devices: [
    { id: 'aaaaaaaa1111', name: 'Laptop', is_this_device: false },
    { id: 'bbbbbbbb2222', name: null, is_this_device: false },
  ],
  compatibility: { kind: 'ok' },
  ...extra,
});

// Connecting to a target that already holds a dataset asks first (Toni,
// 2026-11-30: "Sync-Datensatz beitreten", "Sync-Konto wechseln fragt").
describe('joinDatasetQuestion', () => {
  it('asks before joining, naming its state and its devices', () => {
    const q = joinDatasetQuestion(existing(), { mode: 'join', when, t: de });
    expect(q).toEqual({
      title: 'Diesem Datensatz beitreten?',
      message:
        'Hier liegt bereits ein Aperio-Datensatz (Snapshot vom [2026-11-20]; Geräte: Laptop und bbbbbbbb). ' +
        'Beim Beitreten übernimmt dieses Gerät, was der Datensatz enthält. Beitreten?',
      confirm: 'Beitreten',
    });
  });

  it('asks before merging through another account, naming the account', () => {
    const q = joinDatasetQuestion(
      existing({ snapshot_timestamp: null, devices: [{ id: 'cccccccc', name: 'iPhone', is_this_device: false }] }),
      { mode: 'merge', account: 'Nextcloud', when, t: de },
    );
    expect(q?.title).toBe('Mit diesem Datensatz zusammenführen?');
    expect(q?.message).toBe(
      'Bei Nextcloud liegt bereits ein Aperio-Datensatz (noch nicht kompaktiert; Gerät: iPhone). ' +
        'Dieses Gerät führt seine Daten beim nächsten Abgleich mit ihm zusammen; die anderen Geräte bekommen sie auch. ' +
        'Trotzdem verbinden?',
    );
    expect(q?.confirm).toBe('Verbinden');
  });

  it('asks nothing for an empty target, a dataset this device is on, or one it cannot read', () => {
    expect(joinDatasetQuestion({ kind: 'empty' }, { mode: 'join', when, t: de })).toBeNull();
    expect(
      joinDatasetQuestion(
        existing({ devices: [{ id: 'me', name: 'Dieser PC', is_this_device: true }] }),
        { mode: 'merge', when, t: de },
      ),
    ).toBeNull();
    expect(
      joinDatasetQuestion(existing({ compatibility: { kind: 'app_too_old' } }), {
        mode: 'join',
        when,
        t: de,
      }),
    ).toBeNull();
  });

  it('asks for a dataset whose schema is ahead, which is joined all the same', () => {
    // Only `app_too_old` blocks the connect; `schema_ahead` goes through
    // (review round 2).
    for (const mode of ['join', 'merge'] as const) {
      expect(
        joinDatasetQuestion(existing({ compatibility: { kind: 'schema_ahead' } }), {
          mode,
          account: 'Nextcloud',
          when,
          t: de,
        }),
      ).not.toBeNull();
    }
  });
});
