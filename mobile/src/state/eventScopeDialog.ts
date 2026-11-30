import { Alert, Platform } from 'react-native';

// Bridge for the shared event-scope chooser. The calendar surfaces call
// confirmDeleteEvent / editEventWithScope from row handlers with no dialog
// state of their own; those push a config here. On iOS it is a native alert,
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
  /** Run once the dialog is gone after Cancel (or the system back), as an
   *  option's run is: for a caller that puts the cursor somewhere then. */
  onCancel?: () => void;
}

let emit: ((cfg: EventScopeDialogConfig) => void) | null = null;

/** Open the shared event-scope chooser: a native alert on iOS, the app's own
 *  dialog on Android (a no-op there if the host isn't mounted). */
export function showEventScopeDialog(cfg: EventScopeDialogConfig): void {
  if (Platform.OS === 'ios') {
    showNativeChoice(cfg);
    return;
  }
  emit?.(cfg);
}

/** A choice as a native alert on both platforms: every option a button,
 *  Cancel at the bottom on iOS, at the left on Android. For a choice that fits Android's three buttons — at most two
 *  options and Cancel; more would be cut. One answer only: a dismissal after
 *  a choice runs nothing. */
export function showNativeChoice(cfg: EventScopeDialogConfig): void {
  let answered = false;
  const once = (fn?: () => void) => () => {
    if (answered) return;
    answered = true;
    fn?.();
  };
  Alert.alert(
    cfg.title,
    cfg.message,
    [
      // Cancel first: Android lays the buttons out in this order (neutral,
      // negative, positive), so Cancel stands on its own at the left; iOS
      // puts a cancel button last whatever its place.
      { text: cfg.cancelLabel, style: 'cancel' as const, onPress: once(cfg.onCancel) },
      ...cfg.options.map((option) => ({
        text: option.label,
        style: option.destructive ? ('destructive' as const) : ('default' as const),
        onPress: once(option.run),
      })),
    ],
    { cancelable: true, onDismiss: once(cfg.onCancel) },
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
