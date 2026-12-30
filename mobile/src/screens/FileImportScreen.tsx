import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type TextInstance,
} from 'react-native';
import { useIsFocused } from '@react-navigation/native';

import {
  goesIn,
  importChosen,
  importList,
  importEditLabel,
  importRowText,
  importWaits,
  say,
} from '@aperio/shared';

import { selectableCheckState, selectableRole } from '../a11y/roles';
import { sayAfterFocusMoveEverywhere } from '../a11y/said';
import { listCalendars, type Calendar } from '../api/calendar';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import { beginQuestions } from '../state/askQuestion';
import { onImportedFromEditor } from '../state/importProgress';
import { stepWriteWait } from '../state/stepWriteWait';
import { useHomes } from '../state/useHomes';
import { useShown } from '../state/visibility';
import { useThemedStyles, type ThemeColors } from '../theme';
import { useOpenEditor } from '../state/eventEditors';

const announce = (message: string) => AccessibilityInfo.announceForAccessibility(message);

/**
 * The appointments of a calendar file that holds more than one
 * (DESIGN-file-import.md, I5): each to open in the editor, or all chosen ones
 * written to one calendar. Mirrors the desktop's `ImportDialog`; one
 * appointment never reaches it, the editor opens on it.
 *
 * A row is one element for the reader: a checkbox with "Edit …" as a rotor
 * action, the sighted-only twin of the visible Edit button, as the calendar
 * list's rows carry Manage.
 */
export default function FileImportScreen({
  route,
  navigation,
}: RootStackScreenProps<'FileImport'>) {
  const { file, token } = route.params;
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const styles = useThemedStyles(makeStyles);

  const [list] = useState(() => importList(file.events.map(({ event }) => event)));
  const state = useSyncExternalStore(list.onChange, list.read);
  const { calendarId, came, rows } = state;
  // The editor tells this list which of its rows it created.
  useEffect(
    () => onImportedFromEditor(token, (index, it) => list.arrived(new Map([[index, it]]))),
    [token, list],
  );

  const [busy, setBusy] = useState(false);
  // Close; not while it writes, when the button is marked unavailable and the
  // swipe and the back button are held: the outcome has to be said where it
  // is seen.
  useCancelHeader(navigation, 'dialogs.close', { writing: busy });

  const [calendars, setCalendars] = useState<Calendar[]>([]);
  useEffect(() => {
    void listCalendars()
      .catch(() => [] as Calendar[])
      .then(setCalendars);
  }, []);
  const homes = useHomes('calendars', calendars, useShown('calendars', calendars).ids);
  const targets = useMemo(() => homes.offered(calendarId ?? ''), [homes, calendarId]);
  const calendarName = targets.find((c) => c.id === calendarId)?.name ?? '';
  useEffect(() => {
    if (targets.some((c) => c.id === calendarId)) return;
    const home = homes.forNew();
    if (home !== null) list.into(home);
  }, [homes, targets, calendarId, list]);

  // Not over the editor, and behind the read-out of the picker the focus
  // returns to.
  const isFocused = useIsFocused();
  const unsay = useRef<() => void>(() => {});
  useEffect(() => () => unsay.current(), [isFocused]);
  const { news } = state;
  useEffect(() => {
    if (!isFocused || news === null) return;
    const said = list.takeNews();
    if (said === null) return;
    unsay.current();
    unsay.current = sayAfterFocusMoveEverywhere(say(said, t, language));
  }, [isFocused, news, list, t, language]);

  // Each notice is a value of its own: the same sentence for a second press
  // is focused and said again.
  const [notice, setNoticeState] = useState<{ text: string; seq: number } | null>(null);
  const setNotice = (text: string | null) =>
    setNoticeState((prev) => (text == null ? null : { text, seq: (prev?.seq ?? 0) + 1 }));
  const noticeRef = useRef<TextInstance>(null);
  useEffect(() => {
    if (notice == null) return;
    requestAnimationFrame(() => {
      const tag = findNodeHandle(noticeRef.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    });
  }, [notice]);

  const openEditor = useOpenEditor(navigation);
  const edit = (index: number) => {
    if (busy) return;
    if (calendarId === null) {
      setNotice(t('fileImport.noCalendar'));
      return;
    }
    // A notice is about the list as it was, and the editor may change it.
    setNotice(null);
    const { event: item } = file.events[index];
    const importedFrom = { list: token, index };
    openEditor({ opens: 'file', item, calendar_id: calendarId }, { importedFrom });
  };

  const importThem = async () => {
    const waits = importWaits(list, calendarName, t);
    if (waits !== null) {
      setNotice(waits);
      // Asked once more where that failed.
      if (calendarId !== null) list.into(calendarId);
      return;
    }
    const asker = busy ? null : beginQuestions(t, language);
    if (asker === null) return;
    setBusy(true);
    setNotice(null);
    const told = await importChosen(list, t, language, asker, stepWriteWait);
    setBusy(false);
    if (told === null) return;
    if (told.stands === 'whole') {
      announce(told.said);
      navigation.goBack();
    } else {
      setNotice(told.said);
    }
  };

  const count = file.events.filter((_, index) => goesIn(state, index)).length;
  const notes = state.notes.map((note) => say(note, t, language));
  if (state.problem) notes.push(importWaits(list, calendarName, t) ?? '');
  else if (rows === null && calendarId !== null) {
    notes.push(t('fileImport.held.checking', { calendar: calendarName }));
  }
  return (
    <ScrollView style={styles.screen} contentContainerStyle={styles.body}>
      <Text style={styles.summary} accessibilityRole="text">
        {file.said}
      </Text>
      {notice != null && (
        <Text
          key={notice.seq}
          ref={noticeRef}
          style={styles.notice}
          accessibilityRole="text"
          accessibilityLiveRegion="assertive"
        >
          {notice.text}
        </Text>
      )}
      {targets.length > 0 && (
        <SelectFieldButton<string>
          label={t('fileImport.list.calendar')}
          value={calendarId ?? ''}
          options={targets.map((c) => ({ value: c.id, label: c.name }))}
          onChange={list.into}
          disabled={busy}
        />
      )}
      {notes.map((note, index) => (
        // By its place: whoever stands on one while the calendar answers stays there.
        <Text key={index} style={styles.hint} accessibilityRole="text">
          {note}
        </Text>
      ))}
      <View
        accessibilityRole="list"
        accessibilityLabel={t('fileImport.list.listLabel')}
        style={styles.list}
      >
        {file.events.map((row, index) => {
          const key = `import-${index}`;
          const text = importRowText(row, index, state, t, language);
          if (came.has(index)) {
            return (
              <Text key={key} style={styles.done} accessibilityRole="text">
                {text}
              </Text>
            );
          }
          const checked = goesIn(state, index);
          const editLabel = importEditLabel(row, t, language);
          return (
            <View key={key} style={styles.row}>
              <Pressable
                accessible
                accessibilityRole={selectableRole('checkbox')}
                accessibilityState={{ ...selectableCheckState(checked), disabled: busy }}
                accessibilityLabel={text}
                accessibilityActions={[{ name: 'edit', label: editLabel }]}
                onAccessibilityAction={(e) => {
                  if (e.nativeEvent.actionName === 'edit') edit(index);
                }}
                disabled={busy}
                // A row the calendar cannot take stays unchecked; not marked
                // unavailable, so its Edit action, the way to another zone,
                // stays at hand: a tap says why (K3).
                onPress={() => {
                  const why = list.toggle(index);
                  if (why) announce(say(why, t, language));
                }}
                style={({ pressed }) => [
                  styles.option,
                  checked && styles.optionChecked,
                  !!rows?.get(index)?.refused && styles.optionRefused,
                  pressed && styles.pressed,
                ]}
              >
                <Text style={styles.marker} importantForAccessibility="no">
                  {checked ? '☑' : '☐'}
                </Text>
                <Text style={styles.optionLabel} importantForAccessibility="no">
                  {text}
                </Text>
              </Pressable>
              {/* Sighted-only twin of the row's Edit action, taken out of the
                  reader's tree so the row stays one element. */}
              <Pressable
                accessibilityElementsHidden
                importantForAccessibility="no-hide-descendants"
                disabled={busy}
                onPress={() => edit(index)}
                style={({ pressed }) => [styles.editButton, pressed && styles.pressed]}
              >
                <Text style={styles.editButtonText}>{t('fileImport.list.edit')}</Text>
              </Pressable>
            </View>
          );
        })}
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ disabled: busy || count === 0 }}
        onPress={() => void importThem()}
        style={({ pressed }) => [styles.primary, pressed && styles.primaryPressed]}
      >
        <Text style={styles.primaryText}>{t('fileImport.list.importChosen', { count })}</Text>
      </Pressable>
    </ScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    body: { gap: 14, padding: 16 },
    summary: { fontSize: 16, color: c.textPrimary },
    notice: {
      fontSize: 15,
      fontWeight: '600',
      color: c.danger,
      backgroundColor: c.dangerBg,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      borderRadius: 8,
      paddingHorizontal: 10,
      paddingVertical: 8,
    },
    hint: { fontSize: 14, color: c.textSecondary },
    list: { gap: 10 },
    row: { flexDirection: 'row', alignItems: 'center', gap: 10 },
    option: {
      flex: 1,
      flexDirection: 'row',
      alignItems: 'center',
      gap: 12,
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    optionChecked: { borderColor: c.accent, backgroundColor: c.surfaceSelected },
    optionRefused: { borderStyle: 'dashed' },
    pressed: { backgroundColor: c.surfacePressed },
    marker: { fontSize: 20, width: 24, textAlign: 'center', color: c.textPrimary },
    optionLabel: { flex: 1, fontSize: 16, color: c.textPrimary },
    done: { fontSize: 15, color: c.textSecondary, paddingVertical: 8 },
    editButton: {
      paddingVertical: 10,
      paddingHorizontal: 12,
      borderRadius: 8,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.background,
    },
    editButtonText: { fontSize: 15, fontWeight: '600', color: c.accent },
    primary: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    primaryPressed: { backgroundColor: c.accentPressed },
    primaryText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
  });
