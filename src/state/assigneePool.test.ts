import { describe, expect, it } from 'vitest';

import {
  assigneeField,
  assigneePoolErrorMessage,
  readRefusal,
  type AssigneePool,
} from '@aperio/shared';
import { Facts, coreError, phoneError } from '../testing/coreErrors';

/** Echoes the key and its values, so a test sees which sentence was chosen. */
const t = (key: string, values?: Record<string, unknown>) =>
  `${key}${values ? ` ${JSON.stringify(values)}` : ''}`;

const ready = (n: number): AssigneePool => ({
  status: 'ready',
  members: Array.from({ length: n }, (_, i) => ({ id: String(i), name: `p${i}`, email: null })),
});

describe('assigneeField', () => {
  it('hides the field only where the list cannot hold assignees', () => {
    expect(assigneeField('none', ready(2))).toBe('hidden');
    expect(assigneeField('none', { status: 'failed', error: new Error('x') })).toBe('hidden');
  });

  it('never hides it because the read failed or came back empty (130)', () => {
    expect(assigneeField('multiple', { status: 'loading' })).toBe('loading');
    expect(assigneeField('multiple', { status: 'failed', error: new Error('x') })).toBe('failed');
    expect(assigneeField('single', ready(0))).toBe('empty');
    expect(assigneeField('single', ready(1))).toBe('picker');
  });
});

describe('assigneePoolErrorMessage', () => {
  it('names the permission a refused token lacks', () => {
    const err = coreError(Facts.readRefused('token-refused', 'users search (projects)'));
    expect(readRefusal(err)?.refusal).toBe('token-refused');
    expect(assigneePoolErrorMessage(err, t)).toBe(
      'dialogs.task.assignees.tokenRefused {"permission":"users search (projects)"}',
    );
  });

  it('reads the refusal on the phone', () => {
    const refused = Facts.readRefused('token-refused', 'users search (projects)');
    expect(assigneePoolErrorMessage(phoneError(refused), t)).toBe(
      'dialogs.task.assignees.tokenRefused {"permission":"users search (projects)"}',
    );
    // Any other failure is said without Expo's words.
    expect(
      assigneePoolErrorMessage(
        { code: 'network', message: "Call to function 'x' has been rejected.\n\u2192 Caused by: offline" },
        t,
      ),
    ).toBe('dialogs.task.assignees.loadFailed {"detail":"network: offline"}');
  });

  it("never reads a host's own words as the refusal (stage 2-3d)", () => {
    expect(assigneePoolErrorMessage(new Error('token-refused: x'), t)).toBe(
      'dialogs.task.assignees.loadFailed {"detail":"token-refused: x"}',
    );
  });

  it('says any other failure with what the host said, never swallowing it', () => {
    expect(assigneePoolErrorMessage({ code: 'network', message: 'offline' }, t)).toBe(
      'dialogs.task.assignees.loadFailed {"detail":"network: offline"}',
    );
    expect(assigneePoolErrorMessage(new Error('boom'), t)).toBe(
      'dialogs.task.assignees.loadFailed {"detail":"boom"}',
    );
    // A core error's detail that starts like a token is words, not the fact.
    expect(readRefusal(coreError(Facts.plain('forbidden', 'token-refused: x')))).toBeNull();
  });

  it('says a failed read as every read does, never a code and a colon with nothing behind it', () => {
    // A provider's 404 with an empty body: its code alone, on every carrier.
    const empty = Facts.plain('not_found');
    for (const err of [coreError(empty), phoneError(empty)]) {
      expect(assigneePoolErrorMessage(err, t)).toBe(
        'dialogs.task.assignees.loadFailed {"detail":"not_found"}',
      );
    }
    // On the phone the reason is its words, as every read says it there.
    expect(assigneePoolErrorMessage(phoneError(Facts.plain('network', 'offline')), t)).toBe(
      'dialogs.task.assignees.loadFailed {"detail":"offline"}',
    );
  });
});

describe('a busy provider while the people load', () => {
  it('says it in words and that trying later may work, never as a token', () => {
    const said = assigneePoolErrorMessage(
      coreError(Facts.busy()),
      t,
    );
    expect(said).toMatch(/^dialogs\.task\.assignees\.loadFailed/);
    expect(said).toMatch(/dialogs\.event\.writeError\.reason\.providerBusy/);
    expect(said).toMatch(/common\.tryAgainLater$/);
    expect(said).not.toMatch(/forbidden|provider-busy/);
  });
});
