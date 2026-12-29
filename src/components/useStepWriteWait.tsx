import { useCallback, useMemo, useRef, useState, type ReactNode } from 'react';

import { useTranslation } from 'react-i18next';

import { type ReadWait, type StepWriteWait, waitingWhenSlow } from '@aperio/shared';

import { focusReturned } from '../a11y/focusReturned';
import { StepWriteWaitDialog, type WaitTexts } from './StepWriteWait';

/**
 * The wait for a surface that is a dialog itself: `waitDialog` goes into its
 * JSX beside its own Modal, `wait` around the write. The dialog is closed, and
 * focus is back where it was before it opened, before `wait` settles, so what
 * the caller says or opens next comes after it.
 *
 * `readWait` is the same dialog around the read before a question, with its
 * own words, where that takes longer than a moment.
 */
export function useStepWriteWait(texts?: WaitTexts): {
  waitDialog: ReactNode;
  wait: StepWriteWait;
  readWait: ReadWait;
} {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [reading, setReading] = useState(false);
  const opened = useRef(false);
  const close = useCallback(async () => {
    opened.current = false;
    setOpen(false);
    await focusReturned();
  }, []);
  const wait = useCallback<StepWriteWait>(
    async (inSteps, write) => {
      if (!inSteps) return write();
      if (!opened.current) {
        opened.current = true;
        setReading(false);
        setOpen(true);
      }
      try {
        return await write();
      } finally {
        await close();
      }
    },
    [close],
  );
  const readWait = useCallback(
    <T,>(read: () => Promise<T>): Promise<T> =>
      waitingWhenSlow(read, {
        show: () => {
          if (opened.current) return false;
          opened.current = true;
          setReading(true);
          setOpen(true);
          return true;
        },
        hide: close,
      }),
    [close],
  );
  // `texts` by its strings: a caller builds the object anew on every render.
  const words = reading
    ? { title: t('dialogs.stepWrite.title'), body: t('dialogs.stepWrite.reading') }
    : texts;
  const title = words?.title;
  const body = words?.body;
  const waitDialog = useMemo(
    () => (
      <StepWriteWaitDialog
        open={open}
        texts={title != null && body != null ? { title, body } : undefined}
      />
    ),
    [open, title, body],
  );
  return { waitDialog, wait, readWait };
}
