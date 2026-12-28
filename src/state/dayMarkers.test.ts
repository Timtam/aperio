import { describe, expect, it } from 'vitest';

import {
  compactDaySummary,
  moveDayMarker,
  reorderDayMarkers,
  sameDayMarkerOrder,
  resolveDayMarkers,
  sortDayMarkers,
  spokenDaySummary,
  toggleDayMarker,
  type DayLog,
  type DayMarker,
} from '@aperio/shared';

/** A stored day. `updated_at` is required on the type because the backend
 *  rejects a log without one — the tests build real payloads, not shapes. */
const logOf = (day: string, markers: string[]): DayLog => ({
  day,
  markers,
  rating: null,
  updated_at: '2026-08-17T06:00:00Z',
});

const marker = (
  id: string,
  name: string,
  position: number,
  symbol: string | null = null,
): DayMarker => ({
  id,
  name,
  symbol,
  color_label: null,
  position,
  created_at: '2026-08-01T06:00:00Z',
  updated_at: '2026-08-01T06:00:00Z',
});

const vocab: DayMarker[] = [
  marker('sport', 'Sport', 0, '🏃'),
  marker('read', 'Gelesen', 1, '📖'),
  marker('quiet', 'Ruhiger Tag', 2),
];

describe('day markers', () => {
  it('reads a day in the vocabulary order, not the ticking order', () => {
    // The user arranged their markers; a day should read back that way, not
    // in whatever order they happened to tick them that morning.
    const log = logOf('2026-08-17', ['quiet', 'sport']);
    expect(resolveDayMarkers(log, vocab).map((m) => m.id)).toEqual([
      'sport',
      'quiet',
    ]);
  });

  it('drops an id the vocabulary no longer has', () => {
    // How a deleted marker disappears from history without anything rewriting
    // thousands of stored days.
    const log = logOf('2026-08-17', ['sport', 'deleted-one']);
    expect(resolveDayMarkers(log, vocab).map((m) => m.id)).toEqual(['sport']);
  });

  it('speaks names, never symbols', () => {
    // A screen reader announces an emoji by whatever name it has for it
    // ("man running"), which is not what the user called it.
    const log = logOf('2026-08-17', ['sport', 'quiet']);
    expect(spokenDaySummary(log, vocab, 'Festgehalten')).toBe(
      'Festgehalten: Sport, Ruhiger Tag',
    );
  });

  it('says nothing about a day that says nothing', () => {
    expect(spokenDaySummary(logOf('2026-08-17', []), vocab, 'X')).toBeNull();
    expect(spokenDaySummary(null, vocab, 'X')).toBeNull();
  });

  it('leaves a symbol-less marker out of the compact form only', () => {
    // A row of initials is noise; the spoken form carries the full truth.
    const log = logOf('2026-08-17', ['sport', 'quiet']);
    expect(compactDaySummary(log, vocab)).toBe('🏃');
    expect(spokenDaySummary(log, vocab, 'X')).toContain('Ruhiger Tag');
  });

  it('toggles both ways', () => {
    const log = logOf('2026-08-17', ['sport']);
    expect(toggleDayMarker(log, 'read').markers).toEqual(['sport', 'read']);
    expect(toggleDayMarker(log, 'sport').markers).toEqual([]);
  });

  it('breaks a position tie by name so the list does not shuffle', () => {
    const tied = [marker('b', 'Beta', 0), marker('a', 'Alpha', 0)];
    expect(sortDayMarkers(tied).map((m) => m.id)).toEqual(['a', 'b']);
  });

  it('renumbers every position on a move, leaving no gaps', () => {
    // Positions are a total order. Patching only the two that swapped leaves
    // gaps a later insert lands in the middle of.
    const moved = moveDayMarker(vocab, 'quiet', -1);
    expect(moved.map((m) => m.id)).toEqual(['sport', 'quiet', 'read']);
    expect(moved.map((m) => m.position)).toEqual([0, 1, 2]);
  });

  it('leaves an out-of-range move alone', () => {
    // So a caller can offer "move up" on the first row without special-casing.
    expect(moveDayMarker(vocab, 'sport', -1).map((m) => m.id)).toEqual([
      'sport',
      'read',
      'quiet',
    ]);
  });

  describe('reorderDayMarkers (the drag-and-drop drop)', () => {
    const ids = (list: DayMarker[]) => list.map((m) => m.id);

    it('moves a marker to the index the drop names', () => {
      expect(ids(reorderDayMarkers(vocab, 'quiet', 0))).toEqual([
        'quiet',
        'sport',
        'read',
      ]);
      expect(ids(reorderDayMarkers(vocab, 'sport', 2))).toEqual([
        'read',
        'quiet',
        'sport',
      ]);
    });

    it('renumbers every position, not just the ones that visibly moved', () => {
      // Positions are a total order. Patching only the pair that swapped
      // leaves gaps a later insert lands in the middle of.
      const moved = reorderDayMarkers(vocab, 'quiet', 0);
      expect(moved.map((m) => m.position)).toEqual([0, 1, 2]);
    });

    it('keeps the order for a drop that changes nothing', () => {
      // A drop back onto the row's own slot, and both ends of the range.
      for (const [id, to] of [
        ['read', 1],
        ['sport', -1],
        ['sport', 3],
      ] as const) {
        expect(ids(reorderDayMarkers(vocab, id, to))).toEqual([
          'sport',
          'read',
          'quiet',
        ]);
      }
    });

    it('reports "nothing moved" by ORDER, never by identity', () => {
      // Both helpers sort first, and sorting allocates — so `===` against the
      // input can never be true. The guard that used to rely on it was dead:
      // "move up" on the first row still flipped busy and announced a new
      // position for a move that had not happened.
      const noop = reorderDayMarkers(vocab, 'read', 1);
      expect(noop).not.toBe(vocab);
      expect(sameDayMarkerOrder(vocab, noop)).toBe(true);
      expect(sameDayMarkerOrder(vocab, reorderDayMarkers(vocab, 'read', 0))).toBe(
        false,
      );
    });

    it('ignores an id that is not in the list', () => {
      expect(ids(reorderDayMarkers(vocab, 'gone', 0))).toEqual([
        'sport',
        'read',
        'quiet',
      ]);
    });

    it('agrees with moveDayMarker, which is now expressed on top of it', () => {
      expect(ids(moveDayMarker(vocab, 'quiet', -1))).toEqual(
        ids(reorderDayMarkers(vocab, 'quiet', 1)),
      );
    });
  });
});
