import {
  holdMeeting,
  say,
  type Asker,
  type EventForm,
  type EventFormOn,
  type MeetingAct,
  type Sentence,
} from '@aperio/shared';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Alert,
  Pressable,
  StyleSheet,
  Text,
  type TextInstance,
  View,
} from 'react-native';

import { useLanding } from '../a11y/landOn';
import type { CalendarEvent } from '../api/calendar';
import { useThemedStyles, type ThemeColors } from '../theme';
import { SelectFieldButton } from './SelectFieldButton';

/** The meeting of the event: to make one, to take over the one it has, or to remove it. The
 *  twin of the desktop's. */
export function MeetingControls({
  on,
  scope,
  title,
  begin,
  onLinked,
}: {
  /** What the editor is open on. */
  on: EventFormOn;
  /** How much of the series is meant. */
  scope: EventForm['scope'];
  /** What the event is called. */
  title: string;
  /** Starts a run of questions, `null` while another is on. */
  begin: () => Asker | null;
  /** The event was saved, with the link or without it. */
  onLinked: (saved: CalendarEvent, ofSeries: boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const words = (said: Sentence) => say([said], t, language);
  const styles = useThemedStyles(makeStyles);
  const land = useLanding();
  const noteRef = useRef<TextInstance>(null);
  const [held] = useState(holdMeeting);
  const { shown, isWorking, error } = useSyncExternalStore(held.onChange, held.read);
  useEffect(() => held.attend(), [held]);
  useEffect(() => held.look(on, scope, language), [held, on, scope, language]);
  const [picked, setPicked] = useState('');
  const [linesIn, setLinesIn] = useState<string | null>(null);

  if (shown === null) return null;

  const act = (what: MeetingAct) =>
    void held.act(what, {
      t,
      language,
      begin,
      linked: onLinked,
      tell: (said, failed, isOpen) => {
        if (failed && !isOpen) Alert.alert(title, said);
        // The button went with the meeting.
        else if (isOpen && held.read().shown?.is === 'not_yet') land(noteRef, said);
        else AccessibilityInfo.announceForAccessibility(said);
      },
    });

  const make = shown.is === 'to_make' ? shown : null;
  const there = shown.is === 'there' ? shown : null;
  const account = make?.accounts.find(({ id }) => id === picked) ?? make?.accounts[0];
  const inLanguage = linesIn ?? make?.language ?? language;
  const making = (room: boolean): MeetingAct => ({
    does: 'make',
    account_id: account?.id ?? '',
    room,
    language: inLanguage,
  });
  const why = make?.waits ? words(make.waits) : undefined;
  const note = shown.is === 'not_yet' ? shown.why : shown.note;
  const waits = isWorking || why !== undefined;
  const label = there ? words(there.label) : t('conferencing.createMeeting');

  return (
    <View style={styles.group}>
      {there?.invited && (
        <>
          <Text style={styles.label}>{words(there.invited.label)}</Text>
          {there.invited.lines.map((line, at) => (
            <Text key={at} style={styles.hint}>
              {words(line)}
            </Text>
          ))}
        </>
      )}
      {note && (
        <Text ref={noteRef} style={styles.hint}>
          {words(note)}
        </Text>
      )}
      {make && make.accounts.length > 1 && account && (
        <SelectFieldButton
          label={t('conferencing.meetingAccount')}
          value={account.id}
          options={make.accounts.map(({ id, name }) => ({ value: id, label: name }))}
          onChange={setPicked}
          disabled={isWorking}
        />
      )}
      {why && <Text style={styles.hint}>{why}</Text>}
      {/* One button for all of it: the cursor stays on it while its meaning changes. */}
      {(make || there) && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={label}
          accessibilityHint={why}
          accessibilityState={{ disabled: waits }}
          onPress={() => act(there ? there.act : making(false))}
          disabled={waits}
          style={({ pressed }) => [styles.button, pressed && styles.pressed]}
        >
          <Text style={styles.buttonText}>{label}</Text>
        </Pressable>
      )}
      {make && (
        <>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('conferencing.usePersonalRoom')}
            accessibilityHint={why}
            accessibilityState={{ disabled: waits }}
            onPress={() => act(making(true))}
            disabled={waits}
            style={({ pressed }) => [styles.button, pressed && styles.pressed]}
          >
            <Text style={styles.buttonText}>{t('conferencing.usePersonalRoom')}</Text>
          </Pressable>
          <Text style={styles.hint}>{t('conferencing.personalRoomHint')}</Text>
          {/* One button per language: two named choices are two stops, and a picker is a
              screen here. */}
          <Text style={styles.hint} accessibilityRole="header">
            {t('conferencing.invitationLanguage')}
          </Text>
          {make.languages.map(({ code, name }) => (
            <Pressable
              key={code}
              accessibilityRole="radio"
              accessibilityLabel={words(name)}
              accessibilityState={{ selected: inLanguage === code, disabled: isWorking }}
              onPress={() => setLinesIn(code)}
              disabled={isWorking}
              style={({ pressed }) => [styles.button, pressed && styles.pressed]}
            >
              <Text style={styles.buttonText}>{words(name)}</Text>
            </Pressable>
          ))}
          <Text style={styles.hint}>{t('conferencing.invitationLanguageHint')}</Text>
        </>
      )}
      {error != null && <Text style={styles.error}>{error}</Text>}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    group: { gap: 8 },
    label: { fontSize: 15, fontWeight: '600', color: c.textPrimary },
    hint: { fontSize: 13, color: c.textSecondary },
    button: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
      alignItems: 'center',
    },
    pressed: { opacity: 0.7 },
    buttonText: { fontSize: 16, fontWeight: '600', color: c.textPrimary },
    error: { fontSize: 13, color: c.danger },
  });
