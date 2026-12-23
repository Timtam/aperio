import { useTranslation } from 'react-i18next';
import { pendingGlyph, pendingWords } from '@aperio/shared';

import type { Task } from '../api/types';

/**
 * The visible mark of a task whose change has not arrived, beside its title;
 * nothing for any other task. The mouse gets its words. A screen reader hears
 * them in the row's name (`pendingSuffix`), so the mark is hidden from it.
 */
export function PendingGlyph({ task }: { task: Pick<Task, 'pending'> }) {
  const { t } = useTranslation();
  const glyph = pendingGlyph(task);
  if (glyph == null) return null;
  return (
    <span className="pending-glyph" aria-hidden="true" title={pendingWords(t, task) ?? undefined}>
      {glyph}
    </span>
  );
}
