// What an event, a task, a calendar or a list is drawn in (DESIGN.md §8.2): the
// core decides (`cal_core::shown_color`), this gathers what it decides on.
//
// `labelName` is there only for the item's own label. A view appends it to the
// accessible name, so that the colour is not the only sign (WCAG 1.4.1).

import { coreRule } from './core';
import type {
  Calendar,
  CalendarEvent,
  ColorLabel,
  ColorSources,
  ContainerColor,
  Section,
  ShownColor,
  Task,
  TaskList,
} from './types';

export type LabelsById = ReadonlyMap<string, ColorLabel>;

/** A calendar, a task list or an address book. */
interface ColoredContainer {
  color: ContainerColor | null;
  color_label: string | null;
}

function shownColor(sources: Partial<ColorSources>, labelsById: LabelsById): ShownColor {
  const all: ColorSources = {
    label: null,
    native: null,
    section: null,
    containerLabel: null,
    containerNative: null,
    ...sources,
  };
  // Of all labels only those it could take.
  const named = [all.label, all.containerLabel].flatMap((id) => (id && labelsById.get(id)) || []);
  return coreRule('shown_color', all, named);
}

const inside = (container: ColoredContainer | undefined): Partial<ColorSources> => ({
  containerLabel: container?.color_label ?? null,
  containerNative: container?.color?.hex ?? null,
});

/** The colour of a container itself, named by the label it is bound to. */
export function containerColor(container: ColoredContainer, labelsById: LabelsById): ShownColor {
  const sources = { label: container.color_label, native: container.color?.hex ?? null };
  return shownColor(sources, labelsById);
}

export function resolveEventColor(
  event: Pick<CalendarEvent, 'color_label' | 'color_hex' | 'calendar_id'>,
  calendarsById: ReadonlyMap<string, Calendar>,
  labelsById: LabelsById,
): ShownColor {
  const own = { label: event.color_label, native: event.color_hex ?? null };
  return shownColor({ ...own, ...inside(calendarsById.get(event.calendar_id)) }, labelsById);
}

/** `sectionColorById`: {@link sectionColorMap}. */
export function resolveTaskColor(
  task: Pick<Task, 'color_label' | 'list_id' | 'section_id'>,
  listsById: ReadonlyMap<string, TaskList>,
  labelsById: LabelsById,
  sectionColorById: ReadonlyMap<string, string>,
): ShownColor {
  const own = {
    label: task.color_label,
    section: (task.section_id ? sectionColorById.get(task.section_id) : null) ?? null,
  };
  return shownColor({ ...own, ...inside(listsById.get(task.list_id)) }, labelsById);
}

/** Section id → its colour now, of every section that has one. */
export function sectionColorMap(sections: Section[], labelsById: LabelsById): Map<string, string> {
  const map = new Map<string, string>();
  for (const { id, color_label } of sections) {
    const { hex } = containerColor({ color: null, color_label: color_label ?? null }, labelsById);
    if (hex !== null) map.set(id, hex);
  }
  return map;
}

export function labelsLookup(labels: ColorLabel[]): Map<string, ColorLabel> {
  return new Map(labels.map((label) => [label.id, label]));
}

/** The colour `text` stands for, as `#rrggbb`; `null` where it is not one. */
export const hexTyped = (text: string): string | null => coreRule('hex_typed', text);
