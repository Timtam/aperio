import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  ActivityIndicator,
  findNodeHandle,
  Modal,
  Pressable,
  ScrollView,
  type StyleProp,
  StyleSheet,
  Text,
  type TextInstance,
  type TextStyle,
  View,
  type ViewStyle,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import {
  dayStartActions,
  FAILED_WRITE_WATCH_MS,
  lastingKey,
  NOT_READ,
  openReview,
  priorityMarker,
  prioritySuffix,
  type ReviewButton,
  type ReviewReminders,
  type ReviewRow,
  type ReviewSection,
  reviewSections,
  type ReviewSurface,
  rowSaid,
  say,
  type Task,
} from '@aperio/shared';

import { FOCUS_SAY_DELAY_MS } from '../a11y/said';
import { newTapToken } from '../navigation/importRouteId';
import { navigateNested } from '../navigation/navigationRef';
import { useTaskStore } from '../state/taskStoreContext';
import { useSettings } from '../state/useSettings';
import { useTaskActions } from '../state/useTaskActions';
import { useThemedStyles, type ThemeColors } from '../theme';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { PendingGlyph } from './PendingGlyph';

/** How long the first words wait for the review to be on screen: on iOS one that cannot
 *  present, over a page sheet, never says so. */
const SHOW_LATE_MS = 1500;

export interface DayStartReviewModalProps {
  visible: boolean;
  onClose: () => void;
  /** What the start of the day did, said with the first words of the review: before it, the
   *  title it reads on opening would cut it off. */
  lead: string;
}

/**
 * The review of the day (DESIGN.md § 9.5), as the desktop's `DayStartReviewDialog`: tasks whose
 * deadline or day has passed, each to be decided on, and what you are reminded of today. What
 * it holds and does is the core's (`host_core::day_start`), what it says as you go through it
 * `openReview`'s.
 *
 * It overlays any tab and is opened from above the navigator (`useDayStartChecks`), so it is
 * no screen. Each opening mounts it anew.
 */
export default function DayStartReviewModal({ visible, onClose, lead }: DayStartReviewModalProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const styles = useThemedStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const { invalidateData, dataVersion } = useTaskStore();
  const settings = useSettings();
  const { priorityScale } = settings;
  const taskActions = useTaskActions();
  const actions = useMemo(
    () => dayStartActions(t, language, taskActions),
    [t, language, taskActions],
  );

  // What it says comes behind the read-out of what takes the focus, which would cut it off,
  // and with the last words where it closes before.
  const titleRef = useRef<TextInstance>(null);
  const isOnScreen = useRef(false);
  const unsaid = useRef('');
  const speaks = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const takeUnsaid = () => {
    clearTimeout(speaks.current);
    const words = unsaid.current;
    unsaid.current = '';
    return words;
  };
  const speakSoon = () => {
    clearTimeout(speaks.current);
    if (unsaid.current === '') return;
    speaks.current = setTimeout(
      () => AccessibilityInfo.announceForAccessibilityWithOptions(takeUnsaid(), { queue: true }),
      isOnScreen.current ? FOCUS_SAY_DELAY_MS : SHOW_LATE_MS,
    );
  };
  const onShow = () => {
    isOnScreen.current = true;
    focusOn(titleRef.current);
    speakSoon();
  };
  useEffect(() => () => clearTimeout(speaks.current), []);

  const [shown, setShown] = useState(NOT_READ);
  const surface: ReviewSurface = {
    t,
    actions,
    show: setShown,
    say(words) {
      if (!visible) {
        AccessibilityInfo.announceForAccessibility(words);
        return;
      }
      unsaid.current = [unsaid.current, words].filter((part) => part !== '').join(' ');
      speakSoon();
    },
    close() {
      const words = takeUnsaid();
      if (words !== '') AccessibilityInfo.announceForAccessibility(words);
      onClose();
    },
    changed: invalidateData,
  };
  const surfaceNow = useRef(surface);
  useLayoutEffect(() => {
    surfaceNow.current = surface;
  });
  const [review] = useState(() =>
    openReview({ lead, opensOnHint: false }, () => surfaceNow.current),
  );
  useEffect(() => {
    if (visible) void review.read();
  }, [visible, review, dataVersion, settings]);
  useEffect(() => {
    if (visible) return () => review.leave();
  }, [visible, review]);
  const { left, notice, isBusy } = shown;

  // A row that goes takes the focus along: it moves on to the next one, or to the title. After
  // a failure the row stays, but what the provider holds may take it away a moment later.
  const rowTitles = useRef(new Map<string, TextInstance | null>());
  const acted = useRef<{ keys: string[]; until: number | null } | null>(null);
  useEffect(() => {
    const on = acted.current;
    if (on === null || left === null || isBusy) return;
    const keys = [...left.overdue, ...left.slipped].map(({ task }) => lastingKey(task));
    if (on.keys.some((key) => keys.includes(key))) {
      on.until ??= Date.now() + FAILED_WRITE_WATCH_MS;
      return;
    }
    acted.current = null;
    if (on.until !== null && Date.now() >= on.until) return;
    focusOn(keys.length > 0 ? rowTitles.current.get(keys[0]) : titleRef.current);
  }, [left, isBusy]);

  // The review overlays the navigator: it closes first, or the editor would come up behind it.
  // In the stack of the tasks, whatever tab is open, and as a screen of its own: one that is
  // open already would lose what was typed. It says what the review had still to say.
  const openTask = (task: Task) => {
    const words = takeUnsaid();
    onClose();
    navigateNested('TasksTab', 'TaskEditor', {
      taskId: task.id,
      listId: task.list_id,
      tapToken: newTapToken(),
      ...(words === '' ? {} : { say: words }),
    });
  };

  const isDecided = left !== null && left.holds !== 'decisions';
  const leaves = isDecided || left === null ? review.acknowledge : () => void review.putOff();
  const title = t('dialogs.dayStartReview.title');

  if (notice !== null) {
    return (
      <Modal visible={visible} animationType="slide" onRequestClose={onClose}>
        <View style={[styles.screen, { paddingTop: insets.top + 12 }]}>
          <Text accessibilityRole="header" style={styles.title}>
            {title}
          </Text>
          <CloseOnlyNotice title={title} sentence={notice} onClose={onClose} />
        </View>
      </Modal>
    );
  }

  function button<T>(
    { label, act }: ReviewButton<T>,
    on: T,
    rows: ReviewRow[],
    look: { button: StyleProp<ViewStyle>; text: StyleProp<TextStyle> },
  ) {
    return (
      <Pressable
        key={label}
        accessibilityRole="button"
        accessibilityLabel={label}
        accessibilityState={{ disabled: isBusy }}
        disabled={isBusy}
        onPress={() => {
          acted.current = { keys: rows.map(({ task }) => lastingKey(task)), until: null };
          void review.act(() => act(on));
        }}
        style={({ pressed }) => [
          look.button,
          pressed && !isBusy && styles.actionPressed,
          isBusy && styles.actionDisabled,
        ]}
      >
        <Text style={look.text} importantForAccessibility="no">
          {label}
        </Text>
      </Pressable>
    );
  }

  const looks = {
    primary: {
      button: [styles.actionButton, styles.actionPrimary],
      text: [styles.actionText, styles.actionTextPrimary],
    },
    danger: {
      button: [styles.actionButton, styles.actionDestructive],
      text: [styles.actionText, styles.actionTextDestructive],
    },
    plain: {
      button: [styles.actionButton, styles.actionGhost],
      text: [styles.actionText, styles.actionTextGhost],
    },
    all: { button: [styles.bulkButton, styles.bulkButtonFlex], text: styles.bulkText },
  };

  const rowView = (row: ReviewRow, each: ReviewSection['each']) => {
    const { task, why } = row;
    const { priority } = task;
    const marker = priorityMarker(priority, priorityScale);
    const key = lastingKey(task);
    return (
      <View key={key} style={styles.row}>
        <Text
          ref={(node) => {
            rowTitles.current.set(key, node);
          }}
          accessible
          accessibilityRole="text"
          accessibilityLabel={rowSaid(
            row,
            t,
            language,
            prioritySuffix(t, priority, priorityScale),
          )}
          style={styles.rowTitle}
        >
          <PendingGlyph item={task} />
          {task.title}
          {marker !== '' ? (
            <Text style={styles.rowPriority} importantForAccessibility="no">
              {'  '}
              {marker}
            </Text>
          ) : null}
        </Text>
        <Text style={styles.rowMeta} aria-hidden>
          {say(why, t, language)}
        </Text>
        <View style={styles.rowActions}>
          {each.map((does) => button(does, task, [row], looks[does.look ?? 'plain']))}
        </View>
      </View>
    );
  };

  const sectionView = (shows: ReviewSection | null) =>
    shows && (
      <View style={styles.section}>
        <Text accessibilityRole="header" style={styles.sectionHeading}>
          {shows.heading}
        </Text>
        {shows.rows.map((row) => rowView(row, shows.each))}
        <View style={styles.bulkRow}>
          {shows.all.map((does) =>
            button(
              does,
              shows.rows.map(({ task }) => task),
              shows.rows,
              looks.all,
            ),
          )}
        </View>
      </View>
    );

  const remindersView = (reminders: ReviewReminders[]) =>
    reminders.length > 0 && (
      <View style={styles.section}>
        <Text accessibilityRole="header" style={styles.sectionHeading}>
          {t('dialogs.dayStartReview.reminders.heading')}
        </Text>
        {reminders.map(({ summary, rows }) => {
          const words = say(summary, t, language);
          return (
            <View key={words} style={styles.reminderGroup}>
              <Text style={styles.reminderSummary}>{words}</Text>
              {rows.map((row) => (
                <Pressable
                  key={lastingKey(row.task)}
                  accessibilityRole="button"
                  accessibilityLabel={rowSaid(row, t, language)}
                  onPress={() => openTask(row.task)}
                  style={({ pressed }) => [styles.reminderRow, pressed && styles.actionPressed]}
                >
                  <Text style={styles.reminderTaskTitle} importantForAccessibility="no">
                    <PendingGlyph item={row.task} />
                    {row.task.title}
                  </Text>
                </Pressable>
              ))}
            </View>
          );
        })}
      </View>
    );

  const listView = () => {
    if (left === null) {
      return (
        <View
          style={styles.center}
          accessible
          accessibilityRole="text"
          accessibilityLabel={t('mobile.loadingLabel')}
        >
          <ActivityIndicator />
          <Text style={styles.muted}>{t('mobile.loading')}</Text>
        </View>
      );
    }
    const { deadlines, carryOver } = reviewSections(left, t, actions, taskActions.begin);
    const leave = t(
      isDecided ? 'dialogs.dayStartReview.acknowledge' : 'dialogs.dayStartReview.snooze',
    );
    return (
      <ScrollView
        contentContainerStyle={[styles.list, { paddingBottom: insets.bottom + 24 }]}
        keyboardShouldPersistTaps="handled"
      >
        {remindersView(left.reminders)}
        {sectionView(deadlines)}
        {sectionView(carryOver)}
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={leave}
          onPress={leaves}
          style={({ pressed }) => [
            styles.snoozeButton,
            isDecided && styles.acknowledgeButton,
            pressed && styles.actionPressed,
          ]}
        >
          <Text
            style={[styles.snoozeText, isDecided && styles.acknowledgeText]}
            importantForAccessibility="no"
          >
            {leave}
          </Text>
        </Pressable>
      </ScrollView>
    );
  };

  return (
    <Modal visible={visible} animationType="slide" onRequestClose={leaves} onShow={onShow}>
      <View style={[styles.screen, { paddingTop: insets.top + 12 }]}>
        <Text ref={titleRef} accessibilityRole="header" style={styles.title}>
          {title}
        </Text>
        <Text style={styles.hint}>
          {t(
            isDecided
              ? 'dialogs.dayStartReview.hintRemindersOnly'
              : 'dialogs.dayStartReview.hint',
          )}
        </Text>
        {listView()}
      </View>
    </Modal>
  );
}

function focusOn(text: TextInstance | null | undefined) {
  const tag = text == null ? null : findNodeHandle(text);
  if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background, paddingHorizontal: 16 },
    title: { fontSize: 24, fontWeight: '800', color: c.textPrimary },
    hint: { fontSize: 15, color: c.textSecondary, marginTop: 8, marginBottom: 8 },
    center: { alignItems: 'center', gap: 8, paddingVertical: 32 },
    muted: { fontSize: 15, color: c.textSecondary },
    list: { gap: 20, paddingTop: 8 },
    section: { gap: 10 },
    sectionHeading: { fontSize: 18, fontWeight: '700', color: c.textPrimary },
    // Read-only reminders: a count summary per group, then each task as a tap
    // target that opens its editor. Lighter chrome than the actionable rows —
    // these inform, they don't carry per-row buttons.
    reminderGroup: { gap: 6 },
    reminderSummary: { fontSize: 15, fontWeight: '600', color: c.textSecondary },
    reminderRow: {
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      minHeight: 44,
      justifyContent: 'center',
    },
    reminderTaskTitle: { fontSize: 16, fontWeight: '600', color: c.link },
    row: {
      gap: 8,
      padding: 14,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowTitle: { fontSize: 17, fontWeight: '600', color: c.textPrimary },
    // Neutral marker — the glyph count (! vs !!!) conveys the level; colour
    // stays neutral so "low" isn't mis-signalled as danger. The SR label spells
    // the priority out via prioritySuffix.
    rowPriority: { fontSize: 15, color: c.textSecondary, fontWeight: '700' },
    rowMeta: { fontSize: 14, color: c.textSecondary },
    rowActions: { flexDirection: 'row', flexWrap: 'wrap', gap: 8, marginTop: 4 },
    actionButton: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      minHeight: 44,
      justifyContent: 'center',
      alignItems: 'center',
    },
    actionPrimary: { backgroundColor: c.accent },
    actionGhost: { borderWidth: 1, borderColor: c.border, backgroundColor: c.surface },
    actionDestructive: { borderWidth: 1, borderColor: c.danger, backgroundColor: c.surface },
    actionPressed: { backgroundColor: c.surfacePressed },
    actionDisabled: { opacity: 0.5 },
    actionText: { fontSize: 15, fontWeight: '600' },
    actionTextPrimary: { color: c.textOnAccent },
    actionTextGhost: { color: c.link },
    actionTextDestructive: { color: c.danger },
    bulkRow: { flexDirection: 'row', gap: 8 },
    bulkButton: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceSubtle,
      minHeight: 44,
      justifyContent: 'center',
      alignItems: 'center',
    },
    bulkButtonFlex: { flex: 1 },
    bulkText: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    snoozeButton: {
      paddingVertical: 14,
      paddingHorizontal: 16,
      borderRadius: 10,
      alignItems: 'center',
      marginTop: 8,
    },
    snoozeText: { fontSize: 16, fontWeight: '600', color: c.link },
    // Reminders-only: OK is the modal's PRIMARY and only explicit exit, so it
    // gets a filled button instead of the borderless link styling — otherwise
    // it reads as just another link like the reminder rows above it.
    acknowledgeButton: {
      backgroundColor: c.accent,
      minHeight: 44,
      justifyContent: 'center',
    },
    acknowledgeText: { color: c.textOnAccent },
  });
