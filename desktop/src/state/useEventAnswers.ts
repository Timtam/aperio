import { useEffect, useState } from 'react';

import { NO_ANSWERS, readEventAnswers, type EventFormOn } from '@aperio/shared';

/** The answers to the invitation an editor was opened on; none until they are read. */
export function useEventAnswers(on: EventFormOn) {
  const [answers, setAnswers] = useState(NO_ANSWERS);
  useEffect(() => {
    let isOpen = true;
    readEventAnswers(on).then(
      (read) => {
        if (isOpen) setAnswers(read);
      },
      (err) => console.warn('reading the answers to an invitation failed', err),
    );
    return () => {
      isOpen = false;
    };
  }, [on]);
  return answers;
}
