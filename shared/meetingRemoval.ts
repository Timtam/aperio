/**
 * The question before removing the meeting Aperio created or took over for an
 * event: removing takes it out of the event and deletes it at the provider —
 * a personal room only comes off the event, as the provider cannot delete
 * it, and the binding does not say which it is, so the question names both
 * (Toni, 2026-11-30: "Meeting entfernen"). `null` where the event holds no
 * meeting of ours: taking one over or creating one asks nothing.
 * `service` is the provider's short name (`kind_short_name`, "Webex").
 * `ofSeries`: asked from one date, but the meeting is that of all of them.
 */
export function removeMeetingQuestion(input: {
  owned: boolean;
  service?: string | null;
  ofSeries?: boolean;
}): { key: string; values: Record<string, string> } | null {
  if (!input.owned) return null;
  const service = input.service?.trim();
  const key = input.ofSeries
    ? 'conferencing.removeSeriesMeetingQuestion'
    : 'conferencing.removeMeetingQuestion';
  return service ? { key: `${key}Named`, values: { service } } : { key, values: {} };
}
