import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import { dayWindowEdit, type DayWindowEdge } from '@aperio/shared';

vi.mock('../api/client', () => ({
  getUserPref: vi.fn(() => Promise.resolve(null)),
  setUserPref: vi.fn(() => Promise.resolve()),
}));
vi.mock('../../mobile/src/api/prefs', () => ({
  getUserPref: vi.fn(() => Promise.resolve(null)),
  setUserPref: vi.fn(() => Promise.resolve()),
  deleteUserPref: vi.fn(() => Promise.resolve()),
  getUserPrefJson: vi.fn(() => Promise.resolve(null)),
  setUserPrefJson: vi.fn(() => Promise.resolve()),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
}));

import {
  answerCountdownWrite,
  answerDayWindowWrite,
  answerDayWindowWrites,
  answerEffective,
  answerOverrideUpdate,
  answerRead,
  type EffectiveInput,
  num,
  type Num,
  type OverrideUpdateInput,
  type ReadInput,
  type WindowWritesInput,
} from './taskSettings.contractSupport';

/**
 * The task settings, as one table both surfaces answer.
 *
 * How the stored task and calendar preferences read, how a list's effective
 * settings resolve, and what a change writes back. The rules live once, in
 * `cal_core::task_settings`, behind the door `shared/taskSettings.ts` asks;
 * this file still runs BOTH surfaces — the desktop `TaskCascadeProvider` and
 * the mobile `taskBehaviour.ts` — on every case, so each surface's wiring to
 * the door is pinned as well. The rows were measured on the TypeScript before
 * the port, no row carries a desktop answer any more, and the core's contract
 * reads the same file.
 *
 * What stays out, and why, is written in the fixture's `notInThisTable`.
 */
interface Row<I> {
  name: string;
  note: string;
  input: I;
  expect: unknown;
  desktop?: unknown;
}

/**
 * The fixture, read with `JSON.parse` rather than imported. A JSON import is
 * compiled into an object literal, where the key `__proto__` sets the
 * prototype instead of making a field, so the row that keeps a list named
 * `__proto__` would expect nothing where both surfaces now hold the list.
 */
const contract = JSON.parse(
  readFileSync(resolve(process.cwd(), 'crates/cal-core/tests/fixtures/taskSettings.json'), 'utf8'),
) as Record<
  | 'read'
  | 'effective'
  | 'countdownWrite'
  | 'dayWindowWrite'
  | 'dayWindowEdit'
  | 'dayWindowWrites'
  | 'overrideUpdate',
  Row<unknown>[]
>;

/** A fixture section as rows of one input shape. */
const rows = <I,>(section: unknown): Row<I>[] => section as Row<I>[];

describe('taskSettings contract', () => {
  // Anti-silence: named rows, not a count.
  it('still carries the rows the rules turn on', () => {
    const named = (section: { name: string }[], ...needed: string[]) => {
      const names = new Set(section.map((r) => r.name));
      for (const n of needed) expect(names, `fixture lost ${n}`).toContain(n);
    };
    named(
      contract.read,
      'an-on-knob-turns-off-only-on-a-literal-false',
      'countdown-days-trailing-garbage-is-ignored',
      'an-out-of-order-window-is-the-whole-day',
      'a-trigger-off-the-list-is-midnight',
      'a-bad-field-leaves-the-good-ones',
      'one-failed-read',
      'countdown-days-too-long-for-a-number-is-the-default',
      'a-list-named-proto-is-an-ordinary-list',
    );
    named(contract.effective, 'an-override-wins-per-field', 'a-list-named-proto-is-an-ordinary-list');
    named(contract.countdownWrite, 'infinity-is-written-as-the-default');
    named(
      contract.dayWindowWrite,
      'an-edge-between-half-hours-snaps',
      'a-minute-just-below-a-midpoint-snaps-down',
    );
    named(
      contract.dayWindowEdit,
      'a-start-past-the-end-moves-the-end',
      'an-end-before-the-start-moves-the-start',
      'the-last-start-ends-at-midnight',
    );
    named(
      contract.dayWindowWrites,
      'a-pair-out-of-order-is-written-whole',
      'an-unstored-edge-at-its-default-stays-unstored',
      'a-failed-read-writes-nothing',
      'a-start-past-the-end-writes-the-end-first',
    );
    named(
      contract.overrideUpdate,
      'an-update-keeps-its-place',
      'fields-are-written-in-a-fixed-order',
      'a-list-named-proto',
      'array-index-ids-come-first',
    );
  });

  const replay = <I, T>(
    section: string,
    sectionRows: Row<I>[],
    answer: (input: I) => Promise<{ mobile: T; desktop: T }>,
  ) => {
    for (const row of sectionRows) {
      it(`${section}: ${row.name}`, async () => {
        const { mobile, desktop } = await answer(row.input);
        expect(mobile, `mobile — ${row.note}`).toEqual(row.expect);
        expect(desktop, `desktop — ${row.note}`).toEqual(row.desktop ?? row.expect);
      });
    }
  };

  replay('read', rows<ReadInput>(contract.read), answerRead);
  replay('effective', rows<EffectiveInput>(contract.effective), answerEffective);
  replay('countdown write', rows<{ value: Num }>(contract.countdownWrite), (i) =>
    answerCountdownWrite(i.value),
  );
  replay('day window write', rows<{ start: Num; end: Num }>(contract.dayWindowWrite), (i) =>
    answerDayWindowWrite(i.start, i.end),
  );
  // Which key each surface writes, in which order: both ask the core
  // (`dayWindowWrites`) and write its answer; run here through the phone's
  // `writeDayWindow` and the desktop provider's `setDayWindow`.
  replay(
    'day window writes',
    rows<WindowWritesInput>(contract.dayWindowWrites),
    answerDayWindowWrites,
  );
  replay('override update', rows<OverrideUpdateInput>(contract.overrideUpdate), answerOverrideUpdate);

  // Which edge moves when one is set: both settings screens ask this one door
  // (the desktop's CalendarsPanel, the phone's GeneralSettingsScreen through
  // `editDayWindow`), so the door answers the rows here; that they ask it and
  // follow its answer is pinned by `CalendarsPanel.dayWindow.test.tsx` (with
  // the sentence the panel says) and `dayWindowEdit.phone.test.ts` (the
  // phone's module; its screen says `dayWindowMovedSentence` of the answer).
  for (const row of rows<{ start: Num; end: Num; edge: DayWindowEdge; value: Num }>(
    contract.dayWindowEdit,
  )) {
    it(`day window edit: ${row.name}`, () => {
      const { start, end, edge, value } = row.input;
      const got = dayWindowEdit(num(start), num(end), edge, num(value));
      expect(
        { start: got.startMin, end: got.endMin, moved: got.moved },
        row.note,
      ).toEqual(row.expect);
    });
  }
});
