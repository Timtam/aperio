// Day-start review flow.
//
// The selectors live in `@aperio/shared` (and behind it in the core), shared
// with the mobile day-start checks. What stays here is the snooze plumbing:
// it's localStorage-backed; the mobile checks use their own AsyncStorage
// marker.

// ── Snooze plumbing ────────────────────────────────────────────────────

const SNOOZE_KEY = 'aperio.dayStartReview.snoozeUntil';


/** Suppress the unified review for `hours` hours. */
export function snoozeDayStartReview(hours: number): void {
  try {
    const until = Date.now() + hours * 60 * 60 * 1000;
    localStorage.setItem(SNOOZE_KEY, String(until));
  } catch {
    // Storage unavailable; the dialog simply re-appears on the next tick / start.
  }
}

export function isDayStartReviewSnoozed(): boolean {
  try {
    const raw = localStorage.getItem(SNOOZE_KEY);
    if (!raw) return false;
    const until = Number.parseInt(raw, 10);
    return !Number.isNaN(until) && Date.now() < until;
  } catch {
    return false;
  }
}
