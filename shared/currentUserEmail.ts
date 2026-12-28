/**
 * Cache for "who am I on this calendar?", the connected account's email.
 *
 * `read` asks the provider, so the answer is kept per calendar, and concurrent
 * callers share one request; a failed one is asked again. It finds the account's
 * own attendee row to answer an invitation. Whether the account organizes an
 * event is not decided here but by the adapter on read (`organized_elsewhere`,
 * decision 70a), which the delete flows read through `cancellationNotice`.
 *
 * Identity does not change for an account's lifetime, so nothing invalidates it:
 * the cache goes with the page or the JS context.
 */
export function currentUserEmails(
  read: (calendarId: string) => Promise<string | null>,
): (calendarId: string) => Promise<string | null> {
  const known = new Map<string, string | null>();
  const inflight = new Map<string, Promise<string | null>>();
  return (calendarId) => {
    if (known.has(calendarId)) return Promise.resolve(known.get(calendarId) ?? null);
    const running = inflight.get(calendarId);
    if (running) return running;
    const asked = read(calendarId)
      .then((email) => {
        known.set(calendarId, email);
        return email;
      })
      .finally(() => inflight.delete(calendarId));
    inflight.set(calendarId, asked);
    return asked;
  };
}
