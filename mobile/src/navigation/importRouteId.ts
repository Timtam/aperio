import type { RootStackParamList } from './types';

/**
 * The route id of an event editor that must not reuse the one already up: an
 * appointment from a file (DESIGN-file-import.md, I5), or a tapped reminder
 * (`ReminderTapRouter`). Navigating to a screen of the same name otherwise
 * reuses the focused one and replaces its params under state seeded from the
 * old ones — unsaved edits gone, the old scope kept. Every other editor keeps
 * React Navigation's default (`undefined`).
 */
export function importRouteId({
  params,
}: {
  params: RootStackParamList['EventEditor'];
}): string | undefined {
  if (params.importToken != null) return `${params.importToken}:${params.importIndex ?? ''}`;
  return params.tapToken;
}

let tapCount = 0;

/** A route of its own for every tap — a reminder's, a row of the day-start
 *  review's: navigating to an editor of the same name otherwise reuses the one
 *  that is up and replaces its params under state seeded from the old ones —
 *  unsaved edits gone, the old scope kept, and a sentence handed over in the
 *  params (`say`) never read. */
export function newTapToken(): string {
  tapCount += 1;
  return `tap:${Date.now()}:${tapCount}`;
}

/** The same for the task editor: a tapped reminder, or a row the day-start
 *  review opens, gets a route of its own. */
export function taskEditorRouteId({
  params,
}: {
  params: RootStackParamList['TaskEditor'];
}): string | undefined {
  return params.tapToken;
}
