import { useNavigation, usePreventRemove } from '@react-navigation/native';
import { useCallback, useRef } from 'react';
import { useTranslation } from 'react-i18next';

import { closeEditor } from '@aperio/shared';

import { beginQuestions } from './askQuestion';

/**
 * Asks before an editor is left in which something `isChanged` that is not saved: by its
 * Cancel, a swipe, or the back button of Android. Gives the way to leave it once that is
 * saved or deleted, without asking.
 */
export function useUnsaved(isChanged: boolean): (leave: () => void) => void {
  const { t, i18n } = useTranslation();
  const navigation = useNavigation();
  const isThrough = useRef(false);
  usePreventRemove(isChanged, ({ data }) => {
    const leave = () => navigation.dispatch(data.action);
    closeEditor(!isThrough.current, () => beginQuestions(t, i18n.language), leave);
  });
  return useCallback((leave: () => void) => {
    isThrough.current = true;
    leave();
  }, []);
}
