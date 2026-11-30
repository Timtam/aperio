import { useTranslation } from 'react-i18next';

import { ConfirmDialog } from './ConfirmDialog';

/**
 * The question before setting up over a Start menu entry called Aperio that
 * Aperio did not make (`useNotificationShortcut`'s `asking`): the settings
 * section, the first-launch wizard and the one-time hint ask it alike.
 */
export function ShortcutReplaceQuestion({
  asking,
  onConfirm,
  onDismiss,
}: {
  asking: boolean;
  onConfirm: () => void;
  onDismiss: () => void;
}) {
  const { t } = useTranslation();
  if (!asking) return null;
  return (
    <ConfirmDialog
      isOpen
      onClose={onDismiss}
      onConfirm={onConfirm}
      title={t('dialogs.notificationShortcut.replaceTitle')}
      message={t('dialogs.notificationShortcut.replaceQuestion')}
      confirmLabel={t('dialogs.notificationShortcut.replaceYes')}
    />
  );
}
