import { useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Platform, Pressable, StyleSheet, Text } from 'react-native';

import { useThemedStyles, type ThemeColors } from '../theme';
import { AppDialog } from './AppDialog';

// Long-press action menu — the SIGHTED twin of the screen-reader custom
// actions ("wie Rotor", per Toni's tester): a row's long-press opens the SAME
// action list VoiceOver exposes via the rotor, so both audiences get the full
// per-item verb set (edit / delete / duplicate / plan / …) without a visible
// button per verb cluttering every row. Hosted in the focus-trapping AppDialog
// as a choice-only dialog (no Confirm — each action IS a choice; Cancel/
// tap-outside closes).

/** One menu entry — the same (name, label) pair the row already feeds to
 *  `accessibilityActions`, so screens reuse a single action list for both. */
export interface MenuAction {
  name: string;
  label: string;
  /** Styled as destructive (delete-class actions). */
  destructive?: boolean;
  /** Of a menu to choose from: the one that holds now. */
  isChosen?: boolean;
}

/** What a menu shows: the entries of a row, or what one of them is chosen from. */
export interface ActionsMenuContent {
  /** The item's title. */
  title: string;
  actions: MenuAction[];
  /** Called with the chosen action's `name`, once the menu is gone. */
  onAction: (name: string) => void;
}

export function ActionsMenu({
  visible,
  title,
  actions,
  onAction,
  onClose,
}: {
  visible: boolean;
  /** The item's title — names the menu for both audiences. */
  title: string;
  actions: readonly MenuAction[];
  /** Called with the chosen action's `name`, once the menu is gone. */
  onAction: (name: string) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  // The chosen action runs once the menu has gone: on iOS when its modal has
  // dismissed (onDismiss), as a native alert an action raises (the scope
  // question, a delete's confirmation) would otherwise be presented over a
  // modal still dismissing and go with it (Toni, 2026-11-30: native pop-ups
  // for decisions); on Android right after the close. It also keeps a
  // navigation the action starts from racing the menu's focus return.
  const pending = useRef<(() => void) | null>(null);
  const [closing, setClosing] = useState(false);
  const finish = () => {
    setClosing(false);
    const run = pending.current;
    pending.current = null;
    run?.();
  };
  // What the menu showed while it was open: the parents empty the title and
  // the actions as they close it, and the iOS modal fades out live, so
  // without this it would fade as an empty card with only Cancel left, and
  // VoiceOver could land on Cancel just before the action's question.
  const shown = useRef({ title, actions });
  if (visible) shown.current = { title, actions };
  if (!visible && !closing) return null;
  return (
    <AppDialog
      visible={visible}
      title={shown.current.title}
      cancelLabel={t('mobile.cancel')}
      onCancel={onClose}
      onDismiss={Platform.OS === 'ios' ? finish : undefined}
    >
      {shown.current.actions.map((a) => (
        <Pressable
          key={a.name}
          accessibilityRole="button"
          accessibilityLabel={a.label}
          accessibilityState={a.isChosen === undefined ? undefined : { selected: a.isChosen }}
          onPress={() => {
            if (pending.current != null) return;
            pending.current = () => onAction(a.name);
            if (Platform.OS === 'ios') {
              setClosing(true);
              onClose();
            } else {
              onClose();
              setTimeout(finish, 0);
            }
          }}
          style={({ pressed }) => [
            styles.action,
            a.destructive && styles.actionDestructive,
            pressed && styles.pressed,
          ]}
        >
          <Text style={[styles.actionText, a.destructive && styles.actionTextDestructive]}>
            {a.isChosen ? `✓ ${a.label}` : a.label}
          </Text>
        </Pressable>
      ))}
    </AppDialog>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    action: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      marginBottom: 8,
    },
    actionDestructive: {
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
    },
    pressed: { opacity: 0.7 },
    actionText: { fontSize: 16, fontWeight: '600', color: c.link, textAlign: 'center' },
    actionTextDestructive: { color: c.danger },
  });
