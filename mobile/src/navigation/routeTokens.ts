import type { RootStackParamList } from './types';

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

/** The route id of a task's editor: a tapped reminder, or a row the day-start
 *  review opens, gets a route of its own. */
export function taskEditorRouteId({
  params,
}: {
  params: RootStackParamList['TaskEditor'];
}): string | undefined {
  return params.tapToken;
}

/** Every editor of an event is a route of its own (`eventEditors`). */
export const eventEditorRouteId = ({
  params,
}: {
  params: RootStackParamList['EventEditor'];
}): string => params.token;
