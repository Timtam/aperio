import { useCallback, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Platform } from 'react-native';

import { containerActions, type Asker, type Became, type ContainerActions } from '@aperio/shared';

import { showSaid } from '../a11y/said';
import { beginQuestions } from './askQuestion';

/** What you do with calendars, lists, address books, sections and the small things beside
 *  them; the screen says what became of it. */
export function useContainerActions(): ContainerActions {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(() => containerActions(t, language), [t, language]);
}

/** One of them at a time, for a screen that shows in a line what did not stand. */
export interface Acting {
  actions: ContainerActions;
  /** One is on its way; while something is asked, nothing is. */
  busy: boolean;
  /** For a line with a live region. */
  error: string | null;
  setError: (error: string | null) => void;
  /** What became of it, for the screen to say; `null` where nothing did, which is shown
   *  and said by then. */
  act: <T extends Became>(acting: () => Promise<T>) => Promise<T | null>;
  /** The same for one that asks first. */
  ask: <T extends Became>(acting: (asker: Asker) => Promise<T | null>) => Promise<T | null>;
}

export function useActing(): Acting {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const actions = useContainerActions();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const running = useRef(false);

  const run = useCallback(
    async <T extends Became>(acting: () => Promise<T | null>) => {
      running.current = true;
      setError(null);
      const told = await acting();
      running.current = false;
      setBusy(false);
      if (told === null) return null;
      if (told.stands === 'nothing') {
        showSaid(setError, told.said);
        return null;
      }
      if (told.stands !== 'partly') return told;
      setError(told.said);
      // TalkBack reads the line.
      return Platform.OS === 'android' ? { ...told, said: '' } : told;
    },
    [],
  );
  const act: Acting['act'] = useCallback(
    async (acting) => {
      if (running.current) return null;
      setBusy(true);
      return run(acting);
    },
    [run],
  );
  const ask: Acting['ask'] = useCallback(
    async (acting) => {
      const asker = running.current ? null : beginQuestions(t, language);
      if (asker === null) return null;
      const answered: Asker['ask'] = async (question) => {
        const answer = await asker.ask(question);
        if (answer !== null) setBusy(true);
        return answer;
      };
      return run(() => acting({ ...asker, ask: answered }));
    },
    [run, t, language],
  );
  return { actions, busy, error, setError, act, ask };
}
