/**
 * Which colour a write sends with an event (DESIGN.md §8.5).
 *
 * `color_label` is a label of this device, `color_hex` the colour the
 * provider gave the event. The two go together: the host turns a label into
 * its colour for a calendar that stores colours, and sends the colour as it
 * was read where no label is named (`host_core::calendar_facts::send_colour`).
 * It never guesses whether a colour was taken away, so a surface says it, with
 * neither of the two.
 */
export interface EventColour {
  color_label: string | null;
  color_hex: string | null;
}

/** The parts of an event these rules read. */
type Coloured = { color_label?: string | null; color_hex?: string | null };

/**
 * The colour a save sends once the label `chosen` stands in the editor for
 * `row`: the colour the row was read with only while the choice is the row's
 * own, so one no label here matches outlives a save that did not touch it.
 * `row` is what the save writes over or derives from, `null` for a new event.
 */
export function colourSent(row: Coloured | null | undefined, chosen: string | null): EventColour {
  const kept = chosen === (row?.color_label ?? null);
  return { color_label: chosen, color_hex: (kept ? row?.color_hex : null) ?? null };
}

/**
 * The colour of `source`, for a create derived from it: a copy, a duplicate,
 * an occurrence that leaves its series, a carried copy, a split's tail. Spread
 * next to `organizerOf(source)`. A calendar that stores no colours needs the
 * label given to the new event on this device as well (`setEventColor`); for an
 * occurrence that leaves its series and a split's tail the core does that.
 */
export function colourOf(source: Coloured): EventColour {
  return colourSent(source, source.color_label ?? null);
}
