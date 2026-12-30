import { Alert, Platform } from 'react-native';

// Bridge for the shared chooser: whether an occurrence or its series is edited, and
// the core's questions with more than two answers (`askQuestion.ts`). Row handlers
// have no dialog state of their own; they push a config here. On iOS it is a native alert,
// which shows every option and lies above any sheet (Toni, 2026-11-30:
// native pop-ups for decisions). Android shows at most three buttons in a
// native alert, so there the single <EventScopeDialogHost /> mounted at the
// app root renders it (Toni: "Android behält App-Dialog"). Kept separate from
// the host COMPONENT so the component file only exports a component (Fast
// Refresh requirement).

export interface EventScopeOption {
  key: string;
  label: string;
  /** Danger styling for a delete/cancel action (never for a plain edit scope). */
  destructive?: boolean;
  /** Run the action, once the chooser is gone. */
  run: () => void;
}

export interface EventScopeDialogConfig {
  title: string;
  message?: string;
  options: EventScopeOption[];
  cancelLabel: string;
  /** Whoever cancels, or closes it without an answer, runs this. */
  onCancel?: () => void;
}

let emit: ((cfg: EventScopeDialogConfig) => void) | null = null;

/** Open the shared event-scope chooser: a native alert on iOS, the app's own
 *  dialog on Android, where it is cancelled if its host isn't mounted. */
export function showEventScopeDialog(cfg: EventScopeDialogConfig): void {
  if (Platform.OS === 'ios') {
    showNativeChoice(cfg);
    return;
  }
  if (emit) emit(cfg);
  else cfg.onCancel?.();
}

/** A choice as a native alert on both platforms: every option a button,
 *  Cancel at the bottom on iOS, and on Android at the left, or at the bottom
 *  where long buttons stack. Two long answers go in reversed there: the last
 *  one stands on top. For a choice that fits Android's three buttons —
 *  at most two options and Cancel; more would be cut. Cancel, a tap outside
 *  and Android's back run `onCancel` alone. */
export function showNativeChoice(cfg: EventScopeDialogConfig): void {
  const stacks = Platform.OS === 'android' && cfg.options.some(({ label }) => label.length > 20);
  const options = stacks ? [...cfg.options].reverse() : cfg.options;
  Alert.alert(
    cfg.title,
    cfg.message,
    [
      // Cancel first: Android lays the buttons out in this order (neutral,
      // negative, positive), so Cancel stands on its own at the left; iOS
      // puts a cancel button last whatever its place.
      { text: cfg.cancelLabel, style: 'cancel' as const, onPress: cfg.onCancel },
      ...options.map((option) => ({
        text: option.label,
        style: option.destructive ? ('destructive' as const) : ('default' as const),
        onPress: option.run,
      })),
    ],
    { cancelable: true, onDismiss: cfg.onCancel },
  );
}

/** The host registers its open-handler here; returns an unsubscribe. */
export function registerEventScopeDialog(
  fn: (cfg: EventScopeDialogConfig) => void,
): () => void {
  emit = fn;
  return () => {
    if (emit === fn) emit = null;
  };
}
