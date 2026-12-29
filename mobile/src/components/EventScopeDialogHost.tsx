import { useEffect, useRef, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { useThemedStyles, type ThemeColors } from '../theme';
import {
  registerEventScopeDialog,
  type EventScopeDialogConfig,
  type EventScopeOption,
} from '../state/eventScopeDialog';
import { AppDialog } from './AppDialog';

// Shared event-scope chooser on Android — the accessible in-app replacement
// for a multi-button Alert. React Native's Android Alert silently keeps only
// the first three buttons (buttons.slice(0, 3)), so a 4-way scope prompt
// (this occurrence / this and following / whole series / cancel) would make
// "whole series" unreachable. This renders every option as a real button
// inside the focus-trapping AppDialog. iOS asks the same in a native alert
// (Toni, 2026-11-30); an organizer's notify choice is a second, native
// question after the scope. The imperative opener lives in
// ../state/eventScopeDialog (showEventScopeDialog); this is the render host.

export function EventScopeDialogHost() {
  const styles = useThemedStyles(makeStyles);
  const [config, setConfig] = useState<EventScopeDialogConfig | null>(null);
  // Split "mounted" (config) from "shown" (visible) so the dismiss animation can
  // play and the chosen action runs only AFTER the modal is gone — see below.
  const [visible, setVisible] = useState(false);
  // The action to run once the dialog has closed: an option often navigates
  // or goes back, or asks a native question, which must not race the close.
  // A native Alert closes before firing its handler; this keeps that order.
  const pending = useRef<(() => void) | null>(null);
  const open = useRef<EventScopeDialogConfig | null>(null);

  useEffect(() => {
    // Whoever asked waits for an end, also where another dialog comes or the app's
    // screens go: an answer already taken counts, and one still open has none.
    const settle = () => {
      const run = pending.current ?? open.current?.onCancel;
      pending.current = null;
      open.current = null;
      run?.();
    };
    const unregister = registerEventScopeDialog((cfg) => {
      settle();
      open.current = cfg;
      setConfig(cfg);
      setVisible(true);
    });
    return () => {
      unregister();
      settle();
    };
  }, []);

  // Runs right after the close is committed (Android has no Modal onDismiss
  // and no present-while-dismissing constraint). Nulling `pending` first
  // makes a double-fire a no-op.
  const finish = () => {
    const run = pending.current;
    pending.current = null;
    setConfig(null);
    run?.();
  };

  if (config == null) return null;

  const dismiss = () => {
    setVisible(false);
    setTimeout(finish, 0);
  };
  const cancel = () => {
    pending.current = config.onCancel ?? null;
    open.current = null;
    dismiss();
  };
  const select = (opt: EventScopeOption) => {
    pending.current = opt.run;
    open.current = null;
    dismiss();
  };

  return (
    <AppDialog
      visible={visible}
      title={config.title}
      message={config.message}
      cancelLabel={config.cancelLabel}
      onCancel={cancel}
    >
      <View style={styles.options}>
        {config.options.map((opt) => (
          <Pressable
            key={opt.key}
            accessibilityRole="button"
            accessibilityLabel={opt.label}
            onPress={() => select(opt)}
            style={({ pressed }) => [
              opt.destructive ? styles.danger : styles.neutral,
              pressed && styles.pressed,
            ]}
          >
            <Text
              style={opt.destructive ? styles.dangerText : styles.neutralText}
            >
              {opt.label}
            </Text>
          </Pressable>
        ))}
      </View>
    </AppDialog>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    options: { gap: 10 },
    neutral: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    danger: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
    },
    pressed: { opacity: 0.7 },
    neutralText: {
      fontSize: 16,
      fontWeight: '600',
      color: c.textPrimary,
      textAlign: 'center',
    },
    dangerText: {
      fontSize: 16,
      fontWeight: '700',
      color: c.danger,
      textAlign: 'center',
    },
  });
