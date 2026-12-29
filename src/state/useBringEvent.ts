import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';

import {
  bringEvent,
  say,
  writeErrorMessage,
  type Asker,
  type Became,
  type Bringing,
  type EventBrought,
  type Step,
} from '@aperio/shared';

import { focusReturned } from '../a11y/focusReturned';
import { useAnnouncer } from '../a11y/announcerContext';
import type { CalendarEvent } from '../api/types';
import { useDialogState } from './dialogStateContext';

type Answer = Step<EventBrought>;

/** An answer that is to be read: thrown, so that the dialog that waited for it stays up and
 *  says it. */
class ToRead extends Error {
  constructor(
    readonly answer: Answer,
    readonly words: string,
  ) {
    super(words);
  }
}

/**
 * Moves, copies and duplicates events for a surface without a dialog of its own. The views
 * read again, also after a failure, as part of it may stand (277), and what became of it is
 * announced, or read in the dialog that waited for it where something went wrong (210).
 */
export function useBringEvent(): (
  event: CalendarEvent,
  bringing: Bringing,
  asker: Asker,
) => Promise<Became<EventBrought> | null> {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const announce = useAnnouncer();
  const { invalidateData, readWait, stepWriteWait } = useDialogState();
  return useCallback(
    async (event, bringing, asker) => {
      let isRead = false;
      const failure = (err: unknown) => {
        isRead = true;
        return err instanceof ToRead ? err.words : writeErrorMessage(err, t);
      };
      const read = readWait(failure);
      const write = stepWriteWait(failure);
      type Call = () => Promise<Answer>;
      const answered = async (wait: (call: Call) => Promise<Answer>, call: Call) => {
        try {
          return await wait(async () => {
            const answer = await call();
            if (answer.step === 'refused') throw new ToRead(answer, say(answer.why, t, language));
            if (answer.step === 'done' && answer.stands !== 'whole') {
              throw new ToRead(answer, say(answer.said, t, language));
            }
            return answer;
          });
        } catch (err) {
          if (err instanceof ToRead) return err.answer;
          throw err;
        }
      };
      const told = await bringEvent(event, bringing, t, language, asker, {
        read: (call) => answered(read, call),
        write: async (inSteps, call) => {
          // The question before it goes first.
          if (inSteps) await focusReturned();
          return answered((run) => write(inSteps, run), call);
        },
      });
      if (told === null) return null;
      invalidateData();
      if (!isRead && told.said !== '') announce(told.said);
      return told;
    },
    [announce, invalidateData, language, readWait, stepWriteWait, t],
  );
}
