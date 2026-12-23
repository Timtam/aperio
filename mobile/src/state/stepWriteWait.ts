// Imperative bridge for the "please wait" dialog while a series is created in
// steps (decisions 227, 265): the calendar takes a new series without its
// deleted occurrences, and the adapter removes them again one by one, which can
// take up to half a minute. The editor, the carry, Move/Copy and the file
// import call `stepWriteWait` around such a write; the one
// <StepWriteWaitHost /> at the app root shows it as the system's own alert,
// which appears above any sheet (Toni, 2026-12-01). Kept apart from the host
// COMPONENT so that file only exports a component (Fast Refresh). Mirrors the
// desktop's useStepWriteWait. The feedback send uses the same dialog with its
// own words (`waitWithDialog`), and so does a series read before a question
// (`waitForRead`).

import { type StepWriteWait, waitingWhenSlow } from '@aperio/shared';

/** What a "please wait" dialog says, where it is not a series in steps. */
export interface WaitTexts {
  title: string;
  body: string;
}

/** What the mounted host does: show the dialog (with the series' words, or
 *  `texts`), and hide it again — settling only once it is gone, so what the
 *  caller presents or says next does not race its dismissal. */
export interface StepWriteWaitHost {
  open: (texts?: WaitTexts) => void;
  close: () => Promise<void>;
}

// Every mounted host, in the order they mounted; the last one opens the
// dialog. The app mounts one, at its root; a list, so a remount can register
// the new host before the old one is gone.
const hosts: StepWriteWaitHost[] = [];
/** The host the dialog is open in, until it is closed. */
let openIn: StepWriteWaitHost | null = null;
let held = 0;

/** A host registers itself here; returns an unsubscribe. */
export function registerStepWriteWaitHost(next: StepWriteWaitHost): () => void {
  hosts.push(next);
  return () => {
    const at = hosts.lastIndexOf(next);
    if (at !== -1) hosts.splice(at, 1);
    // Only forgotten here: the system's alert does not go with its host, so
    // the host closes an open one itself as it goes (StepWriteWaitHost).
    if (openIn === next) openIn = null;
  };
}

async function closeIfOpen(): Promise<void> {
  const host = openIn;
  if (host == null) return;
  openIn = null;
  await host.close();
}

/**
 * The wait every phone surface uses: `write` runs either way; where `inSteps`
 * holds, the dialog is up while it runs and gone before this settles. Without
 * a mounted host the write just runs.
 */
export const stepWriteWait: StepWriteWait = (inSteps, write) =>
  inSteps ? withDialog(undefined, write) : write();

/**
 * The same dialog around any long call, saying `texts`: up while `write`
 * runs, gone before this settles. Without a mounted host the call just runs.
 */
export function waitWithDialog<T>(texts: WaitTexts, write: () => Promise<T>): Promise<T> {
  return withDialog(texts, write);
}

/** How long a read runs before the phone shows that it waits. Longer than on
 *  the desktop: every read starts in a screen that is held meanwhile, and the
 *  system's alert takes its time to come and go. */
const SLOW_READ_MS = 1000;

/**
 * The same dialog around the read before a question (`waitingWhenSlow`), saying
 * `texts`, where it takes longer than a moment.
 */
export function waitForRead<T>(texts: WaitTexts, read: () => Promise<T>): Promise<T> {
  return waitingWhenSlow(
    read,
    {
      show: () => {
        const top = hosts[hosts.length - 1];
        if (openIn != null || top == null) return false;
        openIn = top;
        top.open(texts);
        return true;
      },
      hide: closeIfOpen,
    },
    SLOW_READ_MS,
  );
}

async function withDialog<T>(texts: WaitTexts | undefined, write: () => Promise<T>): Promise<T> {
  const top = hosts[hosts.length - 1];
  if (openIn == null && top == null) return write();
  if (openIn == null && top != null) {
    openIn = top;
    top.open(texts);
  }
  if (held > 0) return write();
  try {
    return await write();
  } finally {
    await closeIfOpen();
  }
}

/**
 * Keep the dialog up across several writes — the copies a carry writes one
 * after the other —, so it opens at the first that needs it and says itself
 * once; the release closes it, settling once it is gone.
 */
export function holdStepWriteWait(): () => Promise<void> {
  held += 1;
  let released = false;
  return async () => {
    if (released) return;
    released = true;
    held -= 1;
    if (held === 0) await closeIfOpen();
  };
}
