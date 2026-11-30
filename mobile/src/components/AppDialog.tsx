import { useRef, type ReactNode } from 'react';
import {
  AccessibilityInfo,
  findNodeHandle,
  Modal,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInputInstance,
  type TextInstance,
} from 'react-native';

import { useThemedStyles, type ThemeColors } from '../theme';

// A reusable, screen-reader-trapping dialog — the app's popup primitive for
// destructive confirmations and secret-bearing decisions (e.g. the E2E
// "encrypted dataset found" join). Unlike the OS Alert it can host an input and
// a Confirm that stays disabled until the input is valid, and unlike an inline
// form section it TRAPS focus: a transparent <Modal> overlays a dimmed scrim,
// and the card carries `accessibilityViewIsModal` so VoiceOver can't reach the
// content behind it (and on Android the Modal owns its own window). Initial SR
// focus lands on the input when present (so the user starts typing), else the
// title. Tap-outside / hardware-back map to Cancel; both are blocked while busy.

export interface AppDialogInput {
  value: string;
  onChangeText: (v: string) => void;
  label: string;
  placeholder?: string;
  secureTextEntry?: boolean;
  autoCapitalize?: 'none' | 'sentences';
}

export function AppDialog({
  visible,
  title,
  message,
  confirmLabel,
  cancelLabel,
  onConfirm,
  onCancel,
  onDismiss,
  onShown,
  confirmDisabled = false,
  destructive = false,
  busy = false,
  cancelFirst = false,
  input,
  children,
}: {
  visible: boolean;
  title: string;
  message?: string;
  /** Omit (with `onConfirm`) for a choice-only dialog — e.g. a provider picker
   *  whose options live in `children`; then only Cancel renders. */
  confirmLabel?: string;
  cancelLabel: string;
  onConfirm?: () => void;
  onCancel: () => void;
  /** iOS-only: fires AFTER the modal has fully dismissed (visible→false). Use it
   *  to defer work that must not race the dismissal — e.g. presenting another
   *  native modal / navigating, which iOS refuses while a dismissal is in
   *  progress. Not called on Android (no such presentation constraint there). */
  onDismiss?: () => void;
  /** Once the dialog has shown and asked for its focus move. The move itself
   *  lands on a later turn of the main queue: a sentence for after it waits
   *  (`sayAfterFocusMove`), or the focus' read-out cuts it off. */
  onShown?: () => void;
  /** Greys + disables Confirm until the caller's validity gate passes. */
  confirmDisabled?: boolean;
  /** Confirm uses danger styling (irreversible action). */
  destructive?: boolean;
  /** Disables every control + blocks dismissal while an action is in flight. */
  busy?: boolean;
  /** Put Cancel first, after the message and before `children`, for a
   *  question whose answers are the children and whose first answer is to
   *  change nothing (the weekday question, 138a). The footer then holds only
   *  Confirm, if any. */
  cancelFirst?: boolean;
  /** Optional secure/plain field; when present, initial SR focus lands here. */
  input?: AppDialogInput;
  /** Escape hatch for richer bodies (e.g. a radio choice). */
  children?: ReactNode;
}) {
  const styles = useThemedStyles(makeStyles);
  const titleRef = useRef<TextInstance | null>(null);
  const inputRef = useRef<TextInputInstance | null>(null);

  const focusInitial = () => {
    const node = input ? inputRef.current : titleRef.current;
    const tag = findNodeHandle(node);
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    onShown?.();
  };

  const blocked = confirmDisabled || busy;

  const cancelButton = (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={cancelLabel}
      accessibilityState={{ disabled: busy }}
      disabled={busy}
      onPress={onCancel}
      style={({ pressed }) => [styles.ghost, pressed && styles.ghostPressed]}
    >
      <Text style={styles.ghostText}>{cancelLabel}</Text>
    </Pressable>
  );

  return (
    <Modal
      transparent
      visible={visible}
      animationType="fade"
      onRequestClose={busy ? undefined : onCancel}
      onShow={focusInitial}
      onDismiss={onDismiss}
    >
      <View style={styles.root}>
        {/* Dimmed scrim behind the card; tap-outside cancels (sighted users). */}
        <Pressable
          accessible={false}
          importantForAccessibility="no-hide-descendants"
          style={[StyleSheet.absoluteFill, styles.backdrop]}
          onPress={busy ? undefined : onCancel}
        />
        {/* VoiceOver's escape gesture (two-finger scrub) cancels, as a tap
            outside and Android's back button already do. */}
        <View
          accessibilityViewIsModal
          onAccessibilityEscape={busy ? undefined : onCancel}
          style={styles.card}
        >
          <Text ref={titleRef} style={styles.title} accessibilityRole="header">
            {title}
          </Text>
          <ScrollView
            style={styles.body}
            contentContainerStyle={styles.bodyContent}
            keyboardShouldPersistTaps="handled"
          >
            {message != null && (
              <Text style={styles.message} accessibilityRole="text">
                {message}
              </Text>
            )}
            {cancelFirst && cancelButton}
            {children}
            {input != null && (
              <TextInput
                ref={inputRef}
                style={styles.input}
                value={input.value}
                onChangeText={input.onChangeText}
                placeholder={input.placeholder}
                accessibilityLabel={input.label}
                secureTextEntry={input.secureTextEntry}
                autoCapitalize={input.autoCapitalize ?? 'none'}
                autoCorrect={false}
                returnKeyType="done"
                editable={!busy}
                onSubmitEditing={() => {
                  if (!blocked) onConfirm?.();
                }}
              />
            )}
          </ScrollView>
          {(!cancelFirst || confirmLabel != null) && (
            <View style={styles.buttons}>
              {!cancelFirst && cancelButton}
              {confirmLabel != null && (
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={confirmLabel}
                  accessibilityState={{ disabled: blocked, busy }}
                  disabled={blocked}
                  onPress={onConfirm}
                  style={({ pressed }) => [
                    destructive ? styles.danger : styles.primary,
                    pressed && !blocked && styles.confirmPressed,
                    blocked && styles.confirmDisabled,
                  ]}
                >
                  <Text style={destructive ? styles.dangerText : styles.primaryText}>
                    {confirmLabel}
                  </Text>
                </Pressable>
              )}
            </View>
          )}
        </View>
      </View>
    </Modal>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    root: { flex: 1, justifyContent: 'center', alignItems: 'center', padding: 24 },
    // The one justified literal: there is no dedicated scrim/overlay token.
    backdrop: { backgroundColor: 'rgba(0,0,0,0.5)' },
    card: {
      width: '100%',
      maxWidth: 480,
      maxHeight: '85%',
      gap: 14,
      padding: 20,
      borderRadius: 14,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    // Bounded, scrollable body so a long form (e.g. add-account credentials) or
    // large accessibility fonts stay reachable without pushing the buttons off.
    body: { flexShrink: 1 },
    bodyContent: { gap: 14 },
    title: { fontSize: 19, fontWeight: '700', color: c.textPrimary },
    message: { fontSize: 15, color: c.textSecondary, lineHeight: 21 },
    input: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.background,
    },
    buttons: { flexDirection: 'row', justifyContent: 'flex-end', gap: 10, marginTop: 4 },
    ghost: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    ghostPressed: { backgroundColor: c.surfacePressed },
    ghostText: { fontSize: 16, fontWeight: '600', color: c.link },
    primary: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
    },
    confirmPressed: { backgroundColor: c.accentPressed },
    confirmDisabled: { backgroundColor: c.accentDisabled },
    primaryText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    danger: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.dangerBg,
      borderWidth: 1,
      borderColor: c.dangerBorder,
    },
    dangerText: { fontSize: 16, fontWeight: '700', color: c.danger },
  });
