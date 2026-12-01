import { type ReactNode } from 'react';
import {
  Platform,
  ScrollView,
  StyleSheet,
  View,
  type StyleProp,
  type ViewStyle,
} from 'react-native';

// The editors' and forms' root scroll container, and how it lives with the
// keyboard.
//
// On iOS the scroll view keeps its full height and runs on under the
// keyboard; React Native sets the covered part as its bottom content inset,
// natively and in window coordinates (`automaticallyAdjustKeyboardInsets`),
// and scrolls the focused input into view. That is how UIKit's own forms do it
// (Contacts, "New Contact").
//
// The inset alone does not take VoiceOver past the keyboard: it drops every
// view lying wholly behind the keyboard from its swipe order (build 76). What
// does is native and app-wide (modules/a11y-gestures, KeyboardFocusFollower,
// chosen in diagnostic build 78): while the keyboard is up, the scroll view
// follows VoiceOver's focus, so the next field is always above the keyboard.
//
// The earlier approach shortened the form instead (a KeyboardAvoidingView,
// later its own bottom padding), so the scroll view ended at the keyboard's
// edge. The fields below it then lay, on screen, under the keyboard's window:
// swiping right past the last visible field, VoiceOver went into the keyboard
// rather than scrolling on (Toni, builds 72 to 75: the feedback form's Send, a
// new task's Priority and Effort; Apple's Contacts scrolled on). The shortened
// form had been chosen against a report of focus jumping when the keyboard
// opened (6dad7a5a, 2026-06-20); if that comes back, it is the trade to
// revisit, not the shortening.
//
// Android resizes the window for the keyboard itself.

export function FormScrollView({
  style,
  contentContainerStyle,
  accessibilityViewIsModal,
  children,
}: {
  style?: StyleProp<ViewStyle>;
  contentContainerStyle?: StyleProp<ViewStyle>;
  accessibilityViewIsModal?: boolean;
  children: ReactNode;
}) {
  return (
    <View accessibilityViewIsModal={accessibilityViewIsModal} style={[styles.flex, style]}>
      <ScrollView
        style={styles.flex}
        contentContainerStyle={contentContainerStyle}
        keyboardShouldPersistTaps="handled"
        // Set once, at mount: React Native reads it when the keyboard moves,
        // and a change while the keyboard is up would be missed.
        automaticallyAdjustKeyboardInsets={Platform.OS === 'ios'}
        automaticallyAdjustsScrollIndicatorInsets={Platform.OS === 'ios'}
      >
        {children}
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({ flex: { flex: 1 } });
