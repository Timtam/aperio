import { describe, expect, it } from 'vitest';

import { compareNames, compareTitles } from '@aperio/shared';

/**
 * The text ordering, exercised through the door the desktop actually uses.
 *
 * `src/test-setup.ts` installs the real WebAssembly module as the way to the
 * core, so every assertion here runs `cal_core::collation` — the
 * same code the app runs, not a stand-in. The rules themselves are pinned in
 * Rust (`crates/cal-core/src/collation.rs`); what this file pins is the CHAIN:
 * that `@aperio/shared`'s comparators reach it.
 *
 * There is deliberately no parity test against `localeCompare` here, unlike
 * `coreRules.parity.test.ts`. `localeCompare` is what this replaced, and its
 * answer depends on the runtime — pinning Rust to it would pin the app to
 * whichever collation the CI's Node happens to ship.
 */
describe('text ordering comes from the core', () => {
  it('files umlauts with their base letter, not behind every ASCII word', () => {
    // The case German lists are full of and the one codepoint order gets
    // worst: `Ä` is U+00C4, so a naive compare files "Äpfel" after "Zebra".
    expect(compareTitles('Äpfel', 'Zebra')).toBeLessThan(0);
    expect(compareNames('Ärger', 'Zebra')).toBeLessThan(0);
  });

  it('orders digit runs in titles by value', () => {
    expect(compareTitles('Kapitel 2', 'Kapitel 10')).toBeLessThan(0);
    expect(compareTitles('Kapitel 10', 'Kapitel 2')).toBeGreaterThan(0);
  });

  it('treats two spellings of one NAME as one name', () => {
    // What `sensitivity: 'base'` meant at the call sites this replaced: a
    // sidebar mixing "Arbeit" and "arbeit" must not split into two blocks.
    expect(compareNames('Arbeit', 'arbeit')).toBe(0);
  });

  it('keeps two TITLES apart when only their case differs', () => {
    // Unlike names: answering equal would make their order depend on which
    // was read first, which is how a list reshuffles itself between renders.
    expect(compareTitles('Arbeit', 'arbeit')).not.toBe(0);
  });
});
