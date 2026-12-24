import { useTranslation } from 'react-i18next';
import {
  pendingGlyph,
  pendingWords,
  type CalendarEvent,
  type Contact,
  type Task,
} from '@aperio/shared';

/**
 * The visible mark of a task, contact or event whose change has not arrived,
 * beside its title; nothing for any other. The mouse gets its words. A screen
 * reader hears them in the row's name (`pendingSuffix`), so the mark is hidden
 * from it.
 */
export function PendingGlyph({ item }: { item: Pick<Task | Contact | CalendarEvent, 'pending'> }) {
  const { t } = useTranslation();
  const glyph = pendingGlyph(item);
  if (glyph == null) return null;
  return (
    <span className="pending-glyph" aria-hidden="true" title={pendingWords(t, item) ?? undefined}>
      {glyph}
    </span>
  );
}
