// What a day was like: your own markers, and which of them a day has. What is noted, how
// it reads and in which order is the core's (`cal_core::day_marker`).

import type { DayNote } from './generated/DayNote';
import { hostCall } from './hostCall';
import { onHostEvent } from './hostEvents';

export type { DayNote };

/**
 * Show what the days from `from` to `to` (`YYYY-MM-DD`, both included) were marked with,
 * by their day, now and whenever it is another. Answers how to stop.
 *
 * A read that fails changes nothing: a note on a calendar must not take the calendar along.
 */
export function watchDayNotes(
  from: string,
  to: string,
  show: (notes: ReadonlyMap<string, DayNote>) => void,
): () => void {
  let begun = 0;
  let shown = 0;
  const read = async () => {
    const mine = (begun += 1);
    try {
      const notes = await hostCall('day_notes', { from, to });
      // Two reads can end in another order than they began.
      if (mine < shown) return;
      shown = mine;
      show(new Map(notes.map((note) => [note.day, note])));
    } catch {
      // What is shown stays.
    }
  };
  void read();
  const stop = onHostEvent('day_markers', () => void read());
  return () => {
    shown = Infinity;
    stop();
  };
}

/**
 * The ticks of one day while you make them. `show` is given the ids of the markers it has,
 * also those that come from another device meanwhile.
 */
export class OpenDay {
  private ticked: ReadonlySet<string> = new Set();
  private isOpen = true;
  /** Ticks that are on their way. */
  private writes = 0;
  /** The reads by their number: the last one begun, and the oldest one that counts. */
  private begun = 0;
  private counts = 1;
  private readonly stop: () => void;

  constructor(
    private readonly day: string,
    private readonly show: (ticked: ReadonlySet<string>) => void,
  ) {
    this.stop = onHostEvent('day_markers', () => void this.readAgain());
  }

  async read(): Promise<void> {
    const mine = (this.begun += 1);
    const { markers } = await hostCall('day_log', { day: this.day });
    // It may not know of a tick that is on its way.
    if (this.writes > 0 || mine < this.counts) return;
    this.counts = mine;
    this.put(new Set(markers));
  }

  /** Give the day the marker, or take it away. Shown at once; where it fails it is taken
   *  back, and why is thrown. */
  async tick(marker: string): Promise<void> {
    const marked = !this.ticked.has(marker);
    this.set(marker, marked);
    this.writes += 1;
    try {
      await hostCall('mark_day', { day: this.day, marker, marked });
    } catch (err) {
      this.set(marker, !marked);
      throw err;
    } finally {
      this.writes -= 1;
      if (this.writes === 0) {
        // What was begun until now may be from before the tick.
        this.counts = this.begun + 1;
        void this.readAgain();
      }
    }
  }

  close(): void {
    this.isOpen = false;
    this.stop();
  }

  private async readAgain(): Promise<void> {
    try {
      await this.read();
    } catch {
      // What is shown stays.
    }
  }

  private set(marker: string, marked: boolean): void {
    const ticked = new Set(this.ticked);
    if (marked) ticked.add(marker);
    else ticked.delete(marker);
    this.put(ticked);
  }

  private put(ticked: ReadonlySet<string>): void {
    this.ticked = ticked;
    if (this.isOpen) this.show(ticked);
  }
}
