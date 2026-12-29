/**
 * Whether the editor is telling the host that NO reminder choice was made, so
 * the calendar's attached defaults may still be written into the appointment.
 *
 * The wire flag is `use_calendar_defaults`, and it is optional on all four
 * sides — `#[serde(default)]` in both hosts, an optional field in both request
 * types. That makes forgetting it indistinguishable from declining it: the
 * appointment saves, the editor looks right, and the alarm the user configured
 * simply never reaches the provider. Nothing but a phone staying quiet would
 * say otherwise, which is why both editors ask the same function rather than
 * each spelling the rule out.
 *
 * Untouched AND empty is the only case. A list the user emptied is a decision
 * — "no reminder" — and an appointment that carries reminders has its own.
 */
export function madeNoReminderChoice(
  remindersTouched: boolean,
  remindersOnTheWire: readonly unknown[],
): boolean {
  return !remindersTouched && remindersOnTheWire.length === 0;
}
