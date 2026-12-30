import type { Tap } from '@aperio/shared';

import { notifySystem } from '../api/client';

/**
 * A notification of the system, where it can be shown. It never hides anything: what it
 * says is announced in the app as well, so a failure is only logged. `context` names the
 * caller there; it never reaches the system.
 *
 * `tap` is what a click on the notification opens; without one a click only brings Aperio
 * forward.
 */
export async function notify(
  title: string,
  body: string,
  context = 'notification',
  tap?: Tap,
): Promise<void> {
  try {
    await notifySystem(title, body, tap);
  } catch (err) {
    console.warn(`${context} failed`, err);
  }
}
