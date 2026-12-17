// One-shot skip of the CalendarPager's NEXT period announcement, registered
// by a programmatic jump ("Go to the current task") just before it moves the
// anchor. The pager's period announce is deliberately interrupting, so on a
// jump into another period it would cut off what the jump says. The jump
// moves the screen reader's focus onto the real row and says the target day
// (and week) after that read-out (CalendarDayList, TODO B14 from #310), so
// the pager says nothing this once.
//
// Short-lived by design: the pager consumes it on the very next commit, and
// the expiry keeps a registration whose jump did NOT change the period
// (consumed nothing) from silencing a later manual page flip. Lives in its
// own file (not CalendarPager.tsx) per the react-refresh
// only-export-components rule.

let skipUntil: number | null = null;

export function skipNextPeriodAnnounce(): void {
  skipUntil = Date.now() + 2_000;
}

/** Whether the next period announcement is skipped; consumes the request. */
export function takePeriodAnnounceSkip(): boolean {
  const held = skipUntil;
  skipUntil = null;
  return held != null && Date.now() <= held;
}
