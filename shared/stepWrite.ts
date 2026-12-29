// A series created in steps (decisions 202-213, 227, 265): some calendars take a new
// series without its deleted and changed occurrences, and the adapter then writes them one
// by one, which can take up to a minute. The core says when (`Ahead::in_steps`).

/**
 * How a surface waits for a write: `write` runs either way; where `inSteps`
 * holds, the surface shows its "please wait" dialog while it runs and closes it
 * before the promise settles, so whatever the caller says or opens next comes
 * after the dialog is gone.
 */
export type StepWriteWait = <T>(inSteps: boolean, write: () => Promise<T>) => Promise<T>;
