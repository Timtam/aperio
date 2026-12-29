import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { contactActions, type ContactActions } from '@aperio/shared';

/** What you do with contacts; the surface says what became of it. */
export function useContactActions(): ContactActions {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useMemo(() => contactActions(t, language), [t, language]);
}
