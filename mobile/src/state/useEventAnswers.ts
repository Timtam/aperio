import { NO_ANSWERS, readEventAnswers, type EventFormOn } from '@aperio/shared';
import { useEffect, useState } from 'react';

import { logLine } from '../api/logs';

/** The answers to the invitation an editor was opened on; none until they are read. */
export function useEventAnswers(on: EventFormOn) {
  const [answers, setAnswers] = useState(NO_ANSWERS);
  useEffect(() => {
    let isOpen = true;
    readEventAnswers(on).then(
      (read) => {
        if (isOpen) setAnswers(read);
      },
      (err: unknown) =>
        void logLine('warn', `reading the answers to an invitation failed: ${String(err)}`),
    );
    return () => {
      isOpen = false;
    };
  }, [on]);
  return answers;
}
