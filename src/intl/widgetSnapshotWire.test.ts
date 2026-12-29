import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { describe, expect, it, vi } from 'vitest';

import type { Upcoming, UpcomingItem } from '@aperio/shared';

import { widgetFile } from '../../mobile/src/state/widgetFile';

// The widgets' file crosses a language boundary no compiler sees both sides of: the
// core and the app write the JSON (`cal_core::upcoming`, `mobile/src/state/widgetFile`),
// and Swift structs in `mobile/targets/widget/` decode it. Adding a field on one side
// and forgetting the other compiles cleanly here, passes every other test, and then
// fails twenty-five minutes into an iOS build — which is exactly how `strings.complete`
// shipped to CI missing from the Swift side.
//
// So this reads the actual Swift and checks it declares everything that is written. It
// is a text check on purpose: the alternative is a code generator, and a generator for
// three small structs would be more machinery than the problem deserves.

vi.mock('../../mobile/i18n', () => ({ default: { language: 'de', t: (key: string) => key } }));

function swift(relative: string): string {
  // Relative to the repo root, which is where vitest runs. `import.meta.url`
  // does not survive the transform intact here.
  return readFileSync(resolve(process.cwd(), 'mobile/targets/widget', relative), 'utf8').replaceAll(
    '\r\n',
    '\n',
  );
}

/** Property names declared in `struct <name>`. */
function declaredFields(source: string, name: string): Set<string> {
  const start = source.indexOf(`struct ${name}`);
  expect(start, `struct ${name} not found`).toBeGreaterThanOrEqual(0);
  const open = source.indexOf('{', start);
  // The structs are flat — no nested braces — so the first closing brace ends it.
  const end = source.indexOf('\n}', open);
  const body = source.slice(open, end);
  const fields = new Set<string>();
  for (const match of body.matchAll(/^\s*let\s+([A-Za-z_][A-Za-z0-9_]*)\s*:/gm)) {
    fields.add(match[1]!);
  }
  return fields;
}

/** An item with every field there is: one left out would silently pass a check for "the
 *  Swift side knows it". */
const item: Required<UpcomingItem> = {
  kind: 'task',
  id: 't1',
  title: 'thing',
  at: '2026-08-04T07:00:00Z',
  until: '2026-08-04T07:00:00Z',
  untimed: false,
  rank: 0,
  containerId: 'list',
  color: '#3b82f6',
  status: 'open',
  completable: true,
};
const upcoming: Upcoming = {
  generatedAt: '2026-08-03T05:00:00Z',
  horizonEnd: '2026-08-10T05:00:00Z',
  items: [item],
};

describe('the widget snapshot decodes on the Swift side', () => {
  const source = swift('Snapshot.swift');
  const snapshot = widgetFile(upcoming);

  it('declares every envelope field the builder writes', () => {
    const declared = declaredFields(source, 'WidgetSnapshot');
    for (const key of Object.keys(snapshot)) {
      expect(declared, `WidgetSnapshot is missing \`${key}\``).toContain(key);
    }
  });

  it('declares every string the builder writes', () => {
    const declared = declaredFields(source, 'WidgetStrings');
    for (const key of Object.keys(snapshot.strings)) {
      expect(declared, `WidgetStrings is missing \`${key}\``).toContain(key);
    }
  });

  it('declares every item field the builder writes', () => {
    const declared = declaredFields(source, 'WidgetItem');
    for (const key of Object.keys(item)) {
      expect(declared, `WidgetItem is missing \`${key}\``).toContain(key);
    }
  });

  const kotlin = (relative: string) =>
    readFileSync(
      resolve(
        process.cwd(),
        'mobile/modules/cal-ffi/android/src/main/java/expo/modules/calffi',
        relative,
      ),
      'utf8',
    );

  it('carries the version both platforms read', () => {
    expect(source).toContain(`let supportedSnapshotVersion = ${snapshot.version}\n`);
    expect(kotlin('AperioWidget.kt')).toContain(`SUPPORTED_VERSION = ${snapshot.version}\n`);
  });

  it('orders at RENDER time on both platforms, not from the file', () => {
    // The one invariant a reader is most likely to undo, because the array
    // arrives sorted and re-sorting it looks redundant.
    //
    // It is not. `sortInstant` depends on the clock — a running event orders by
    // when it ENDS, so the innermost of several overlapping ones comes first —
    // and the app froze its answer hours before the widget draws. Trusting the
    // file's order is how a "working hours 10 to 16" block came to sit in front
    // of every meeting inside it, all day, on the one widget that shows a single
    // row.
    expect(source, 'Snapshot.swift no longer derives a sort key').toContain(
      'func sortInstant(at date: Date)',
    );
    expect(source, 'items(after:) no longer sorts').toMatch(/\.sorted\s*\{/);
    expect(kotlin('WidgetStore.kt'), 'WidgetStore.kt no longer derives a sort key').toContain(
      'fun sortInstant(',
    );
    expect(kotlin('AperioWidget.kt'), 'visibleItems no longer sorts').toContain(
      'sortWith(WidgetStore.displayOrder(',
    );
  });

  it('gives the no-data fallback a value for every string', () => {
    // A missing one here is not a decode failure but a compile failure: Swift's
    // memberwise initialiser takes every property, so `fallbackStrings` has to
    // name them all.
    const fallback = swift('Formatting.swift');
    const block = fallback.slice(fallback.indexOf('var fallbackStrings'));
    for (const key of Object.keys(snapshot.strings)) {
      expect(block, `fallbackStrings does not set \`${key}\``).toContain(`${key}:`);
    }
  });
});
