import { describe, expect, it } from 'vitest';

import {
  assigneeField,
  assigneesAfterMove,
  assigneePoolErrorMessage,
  readRefusal,
  type AssigneePool,
} from '@aperio/shared';
import { Facts, androidError, coreError, iosError } from '../testing/coreErrors';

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

  it("reads the refusal on the phone, behind Expo's wrapper", () => {
    // Android: Expo keeps the code and puts its sentence before the message;
    // iOS may drop the code. The object behind it says the refusal.
    const refused = Facts.readRefused('token-refused', 'users search (projects)');
    for (const err of [
      androidError(refused, 'taskListMembersJson'),
      iosError(refused, 'taskListMembersJson'),
    ]) {
      expect(assigneePoolErrorMessage(err, t)).toBe(
        'dialogs.task.assignees.tokenRefused {"permission":"users search (projects)"}',
      );
    }
    // Any other failure is said without the wrapper too.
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
    for (const err of [coreError(empty), androidError(empty), iosError(empty)]) {
      expect(assigneePoolErrorMessage(err, t)).toBe(
        'dialogs.task.assignees.loadFailed {"detail":"not_found"}',
      );
    }
    // On the phone the reason is its words, as every read says it there.
    expect(assigneePoolErrorMessage(androidError(Facts.plain('network', 'offline')), t)).toBe(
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

describe('assigneesAfterMove', () => {
  // Both editors' subtasks and both move paths ask it (Toni, 2026-12-16).
  const bob = { id: '3', name: 'bob', email: null };
  const row = { list_id: 'L1', assignees: [bob] };

  it('leaves the people of the list a task leaves behind', () => {
    expect(assigneesAfterMove(row, 'L2')).toEqual([]);
  });

  it('keeps them where the task stays', () => {
    expect(assigneesAfterMove(row, 'L1')).toEqual([bob]);
  });
});
