import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type TextInstance,
} from 'react-native';

import {
  createRunsInSteps,
  heldSentence,
  heldStatusSentence,
  importConfirmation,
  oneQuestion,
  remindersQuestion,
  importedCreate,
  importInto,
  importOwner,
  importRowLabel,
  importWhen,
  IntoCalendarRefusedError,
  invitationListSentence,
  importedNotice,
  rechosenForHeld,
  selectableEventCalendars,
  skippedSentence,
  writeNeverLanded,
  zoneRefusedRows,
  zoneRefusedSentence,
  type ImportedEvent,
  type ImportInto,
} from '@aperio/shared';

import { selectableCheckState, selectableRole } from '../a11y/roles';
import { FOCUS_SAY_DELAY_MS, sayAfterFocusMove } from '../a11y/said';
import { createEvent, listCalendars, type Calendar } from '../api/calendar';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { askNative } from '../components/askNative';
import { useCancelHeader } from '../components/useCancelHeader';
import { formatLongDate } from '../intl/dateFormat';
import type { RootStackScreenProps } from '../navigation/types';
import { useShowHiddenCalendarTargets } from '../settings/hiddenTargets';
import { useCalendarVisibility } from '../state/calendarVisibility';
import { importTarget } from '../state/fileImportFlow';
import { onImportedFromEditor } from '../state/importProgress';
import { readLastUsedCalendar, writeLastUsedCalendar } from '../state/lastUsedCalendar';
import { useCalendarOwnAddress } from '../state/useCalendarOwnAddress';
import { useHeldOnImport } from '../state/useHeldOnImport';
import { holdStepWriteWait, stepWriteWait } from '../state/stepWriteWait';
import { useThemedStyles, type ThemeColors } from '../theme';

const announce = (message: string) => AccessibilityInfo.announceForAccessibility(message);

/**
 * The appointments of a calendar file that holds more than one
 * (DESIGN-file-import.md, I5): each to open in the editor, or all chosen ones
 * written to one calendar, one after another. Mirrors the desktop's
 * `ImportDialog`; one appointment never reaches it, the editor opens on it.
 *
 * A row is one element for the reader: a checkbox with "Edit …" as a rotor
 * action, the sighted-only twin of the visible Edit button, as the calendar
 * list's rows carry Manage.
 */
export default function FileImportScreen({
  route,
  navigation,
}: RootStackScreenProps<'FileImport'>) {
  const { fileName, read, token } = route.params;
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { hidden } = useCalendarVisibility();
  const includeHidden = useShowHiddenCalendarTargets();

  const [busy, setBusyState] = useState(false);
  // Read where a render may not have caught up yet: a second tap before the
  // render that holds the controls starts nothing twice.
  const busyRef = useRef(false);
  const setBusy = useCallback((value: boolean) => {
    busyRef.current = value;
    setBusyState(value);
  }, []);
  // Close; not while it writes, when the button is marked unavailable and the
  // swipe and the back button are held: the outcome has to be said where it
  // is seen.
  useCancelHeader(navigation, 'dialogs.close', { writing: busy });

  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [calendarId, setCalendarId] = useState('');
  const calendarTouched = useRef(false);
  // Read by the load below as they are when it lands, without loading again
  // whenever they change: the first pick is made once, on open.
  const hiddenRef = useRef(hidden);
  hiddenRef.current = hidden;
  const includeHiddenRef = useRef(includeHidden);
  includeHiddenRef.current = includeHidden;
  useEffect(() => {
    void (async () => {
      const [cals, lastUsed] = await Promise.all([
        listCalendars().catch(() => [] as Calendar[]),
        readLastUsedCalendar().catch(() => null),
      ]);
      setCalendars(cals);
      // The pick is the person's once they made one.
      if (!calendarTouched.current) {
        setCalendarId(
          importTarget(cals, lastUsed, hiddenRef.current, includeHiddenRef.current) ?? '',
        );
      }
    })();
  }, []);
  const targets = useMemo(
    () =>
      selectableEventCalendars(calendars, {
        selectedIds: new Set(calendars.filter((c) => !hidden.has(c.id)).map((c) => c.id)),
        currentId: calendarId || undefined,
        includeHidden,
      }),
    [calendars, hidden, includeHidden, calendarId],
  );
  const calendar = targets.find((c) => c.id === calendarId);
  const calendarName = calendar?.name ?? '';

  const events = read.events;
  const [chosen, setChosen] = useState<ReadonlySet<number>>(
    () => new Set(events.map((_, i) => i)),
  );
  const [imported, setImported] = useState<ReadonlySet<number>>(() => new Set());
  const [inPart, setInPart] = useState<ReadonlySet<number>>(() => new Set());
  // A row that stands only in part is not offered again either: importing it
  // again would make it twice (decision 277).
  const markImported = useCallback((index: number, onlyInPart = false) => {
    setImported((prev) => new Set(prev).add(index));
    if (onlyInPart) setInPart((prev) => new Set(prev).add(index));
  }, []);
  // The editor tells this list which of its rows it created.
  useEffect(() => onImportedFromEditor(token, markImported), [token, markImported]);

  // Each notice is a value of its own: the same sentence for a second press
  // is focused and said again.
  const [notice, setNoticeState] = useState<{ text: string; seq: number } | null>(null);
  const setNotice = useCallback((text: string | null) => {
    setNoticeState((prev) => (text == null ? null : { text, seq: (prev?.seq ?? 0) + 1 }));
  }, []);
  const noticeRef = useRef<TextInstance>(null);
  useEffect(() => {
    if (notice == null) return;
    requestAnimationFrame(() => {
      const tag = findNodeHandle(noticeRef.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    });
  }, [notice]);

  // What the chosen calendar holds already (I4): unchecked when the answer
  // comes, and imported as a copy, under a UID of its own, when checked again.
  const held = useHeldOnImport(
    calendarId,
    events,
    calendars.length === 0 ? undefined : calendar?.keeps_uid,
  );
  const isHeld = (index: number) => held.status === 'known' && held.held.has(index);
  // Each answer is taken once: its rows unchecked, and the rows unchecked for
  // the calendar asked before checked again where this one does not hold them.
  // A calendar that cannot tell answers with one and the same value for
  // every calendar: an answer is told apart by its calendar too.
  const lastAnswer = useRef<{ calendarId: string; held: typeof held } | null>(null);
  const uncheckedRows = useRef<ReadonlySet<number>>(new Set());

  // Whose each one is, as the chosen calendar tells: the account's own meeting
  // is a new appointment, someone else's an invitation the calendar keeps or
  // cannot keep quietly (I6).
  const own = useCalendarOwnAddress(
    calendarId,
    events.some((event) => event.organizer?.trim()),
  );
  // Not known before the calendars are: until they load, a calendar that keeps
  // invitations would read as one that does not.
  const intoOf = (event: ImportedEvent): ImportInto =>
    calendars.length === 0 ? { kind: 'checking' } : importInto(importOwner(event, own), calendar);
  const invitationSentence = calendarId
    ? invitationListSentence(events.map(intoOf), calendarName, t)
    : null;
  // Whose each one is is known for the calendar chosen.
  const intosKnown = !events.some((event) => intoOf(event).kind === 'checking');
  // The rows the chosen calendar cannot take for their zones (K3): shown
  // unchecked, with the reason, and never written; the person's choice stays
  // underneath, so another calendar that takes them shows them as chosen
  // again. Another calendar, or the editor and another zone there, is the way
  // out. Mirrors the desktop.
  const refused = useMemo(() => zoneRefusedRows(events, calendar), [events, calendar]);
  const zoneSentence = zoneRefusedSentence(events, refused, calendarName, t, { imported });
  const heldStatus = calendarId
    ? heldStatusSentence(events, held, calendarName, t, refused)
    : null;
  const summary = [
    t('fileImport.list.summary', { file: fileName, count: events.length }),
    skippedSentence(read.skipped, t),
    invitationSentence,
  ]
    .filter(Boolean)
    .join(' ');
  // What a calendar's answers change is said once, in one announcement: the
  // rows it holds, and how it takes the invitations — on a change of calendar
  // the summary above changes where nobody is reading.
  const saidInvitation = useRef<string | null>(null);
  // The calendar the rows were last judged for: a change of calendar says
  // which it cannot take, the first one (when the calendars load) leaves it
  // to the note under the picker. What a change brings is held back until
  // that calendar's answers are all in and said with them in one
  // announcement (review round 1), on iOS queued behind the read-out of the
  // picker the focus returns to, on Android after as long. Mirrors the
  // desktop.
  const judgedFor = useRef<string | null>(null);
  // The zone sentence is made when it is said, from the rows as they are
  // then (review round 3).
  const heldBack = useRef<{ zone: boolean; said: string[] } | null>(null);
  const unsay = useRef<() => void>(() => {});
  useEffect(() => () => unsay.current(), []);
  useEffect(() => {
    const said: string[] = [];
    if (calendar && judgedFor.current !== calendar.id) {
      const changed = judgedFor.current !== null;
      judgedFor.current = calendar.id;
      heldBack.current = changed ? { zone: true, said: [] } : null;
    }
    const fresh =
      lastAnswer.current?.held !== held || lastAnswer.current?.calendarId !== calendarId;
    if (held.status !== 'checking' && fresh) {
      const first = lastAnswer.current === null;
      lastAnswer.current = { calendarId, held };
      if (held.status === 'failed') {
        said.push(t('fileImport.held.checkFailed', { calendar: calendarName }));
      } else if (held.status === 'unknowable') {
        // Nothing found, nothing to uncheck: the rows another calendar held
        // are checked again. Said where a change of calendar brought it; on
        // open the note under the picker says it.
        const before = uncheckedRows.current;
        uncheckedRows.current = new Set();
        setChosen((prev) => rechosenForHeld(prev, before, new Set()));
        if (!first) said.push(t('fileImport.held.unknowable', { calendar: calendarName }));
      } else {
        const before = uncheckedRows.current;
        uncheckedRows.current = held.held;
        setChosen((prev) => rechosenForHeld(prev, before, held.held));
        if (held.held.size > 0) {
          said.push(heldSentence(events, held.held, calendarName, t, refused));
        }
      }
    }
    if (invitationSentence && saidInvitation.current !== invitationSentence) {
      said.push(invitationSentence);
    }
    saidInvitation.current = invitationSentence;
    if (heldBack.current) {
      heldBack.current.said.push(...said);
      said.length = 0;
      if (held.status !== 'checking' && intosKnown) {
        if (heldBack.current.zone && zoneSentence) said.push(zoneSentence);
        said.push(...heldBack.current.said);
        heldBack.current = null;
      }
    }
    if (said.length === 0) return;
    const sentence = said.join(' ');
    // TalkBack, too, reads the picker the focus returns to: the sentence
    // waits as long, as the editor's picker sentence does (review round 2).
    let cancel: () => void;
    if (Platform.OS === 'ios') {
      cancel = sayAfterFocusMove(sentence);
    } else {
      const timer = setTimeout(() => announce(sentence), FOCUS_SAY_DELAY_MS);
      cancel = () => clearTimeout(timer);
    }
    const before = unsay.current;
    unsay.current = () => {
      before();
      cancel();
    };
  }, [
    held,
    invitationSentence,
    intosKnown,
    calendar,
    calendarId,
    calendarName,
    events,
    refused,
    t,
    zoneSentence,
  ]);

  const time = useMemo(
    () => new Intl.DateTimeFormat(i18n.language, { timeStyle: 'short' }),
    [i18n.language],
  );
  const when = (event: ImportedEvent): string =>
    importWhen(
      event,
      { date: (at) => formatLongDate(at, i18n.language), time: (at) => time.format(at) },
      t,
    );

  const toImport = events
    .map((event, index) => ({ event, index }))
    .filter(({ index }) => chosen.has(index) && !imported.has(index) && !refused.has(index));

  // As the file has it: the editor decides, for the calendar it ends up in,
  // whether an invitation keeps its people.
  const edit = (event: ImportedEvent, index: number) => {
    if (busyRef.current) return;
    if (!calendarId) {
      setNotice(t('fileImport.noCalendar'));
      return;
    }
    // A notice is about the list as it was: the editor may change it, as the
    // desktop's list, unmounted under the editor, forgets it too (review
    // round 1). So are sentences still held back or waiting to be said: not
    // over the editor (review round 3).
    setNotice(null);
    heldBack.current = null;
    unsay.current();
    unsay.current = () => {};
    navigation.navigate('EventEditor', {
      eventId: null,
      calendarId,
      importFrom: event,
      importNote: null,
      importToken: token,
      importIndex: index,
    });
  };

  // A question open: a second press asks nothing more.
  const asking = useRef(false);
  const importChosen = async (confirmed = false) => {
    if (busyRef.current || asking.current) return;
    if (!calendarId || !calendar) {
      setNotice(t('fileImport.noCalendar'));
      return;
    }
    if (toImport.length === 0) {
      setNotice(
        [
          t('fileImport.list.noneChosen'),
          zoneRefusedSentence(events, refused, calendarName, t, { imported, chosen }),
        ]
          .filter(Boolean)
          .join(' '),
      );
      return;
    }
    // Which are there already decides which keep their UID.
    if (held.status === 'checking') {
      setNotice(t('fileImport.held.stillChecking', { calendar: calendarName }));
      return;
    }
    // Whose they are decides which keep their people.
    if (toImport.some(({ event }) => intoOf(event).kind === 'checking')) {
      setNotice(t('fileImport.invitation.listStillChecking'));
      return;
    }
    // The one question before the import writes, in a native alert (Toni,
    // 2026-11-30): someone else's invitations set aside, appointments the
    // calendar holds already, a calendar that cannot tell. Mirrors the
    // desktop.
    if (!confirmed) {
      // And the file's reminders the calendar does not keep, in the same
      // question (review round 5). Mirrors the desktop.
      const question = oneQuestion(
        importConfirmation(
          {
            events,
            rows: toImport.map(({ index }) => index),
            into: (index) => intoOf(events[index]),
            held,
            calendar: calendarName,
            surface: 'list',
          },
          t,
        ),
        remindersQuestion(
          { calendar, appointments: toImport.map(({ index }) => events[index]), action: 'import' },
          t,
        ),
      );
      if (question) {
        asking.current = true;
        const yes = await askNative(question, t('dialogs.confirm.cancel'));
        asking.current = false;
        if (yes) await importChosen(true);
        return;
      }
    }
    setBusy(true);
    setNotice(null);
    const failed: { title: string; err: unknown }[] = [];
    const standing: { title: string; err: unknown }[] = [];
    let done = 0;
    // One after the other: a provider asked many times at once may turn the
    // rest away as busy. The "please wait" dialog opens at the first series
    // that needs it and stays until the last is written.
    const releaseWait = holdStepWriteWait();
    for (const { event: entry, index } of toImport) {
      try {
        // A series whose calendar writes its deletions one by one is created
        // in steps: the "please wait" dialog says so (decisions 227, 265).
        // Someone else's meeting kept as theirs goes in at once.
        const create = importedCreate(entry, intoOf(entry), calendar, isHeld(index));
        await stepWriteWait(createRunsInSteps(calendar, create, own), () =>
          createEvent(create),
        );
        done += 1;
        markImported(index);
      } catch (err) {
        // Only one that surely never landed is offered again; any other may
        // stand (decision 277, review round 16 of #128). One the calendar
        // refused for its zones (K3) was never sent.
        if (err instanceof IntoCalendarRefusedError || writeNeverLanded(err)) {
          failed.push({ title: entry.title, err });
        } else {
          standing.push({ title: entry.title, err });
          markImported(index, true);
        }
      }
    }
    await releaseWait();
    setBusy(false);
    if (done > 0 || standing.length > 0) void writeLastUsedCalendar(calendarId);
    // Chosen rows the calendar cannot take keep the list open, named, with
    // another calendar and "Edit …" at hand (K3).
    const stays = importedNotice(
      {
        failed,
        standing,
        done,
        count: toImport.length,
        calendar: calendarName,
        // Only the rows the import was to write: one unchecked by the
        // person, or as held, was not left out for its zone.
        notImported: zoneRefusedSentence(events, refused, calendarName, t, {
          imported,
          chosen,
          after: true,
        }),
      },
      t,
    );
    if (stays === null) {
      announce(t('fileImport.list.done', { count: done, calendar: calendarName }));
      navigation.goBack();
      return;
    }
    setNotice(stays);
  };

  return (
    <ScrollView style={styles.screen} contentContainerStyle={styles.body}>
      <Text style={styles.summary} accessibilityRole="text">
        {summary}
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
          value={calendarId}
          options={targets.map((c) => ({ value: c.id, label: c.name }))}
          onChange={(id) => {
            calendarTouched.current = true;
            setCalendarId(id);
          }}
          disabled={busy}
        />
      )}
      {heldStatus != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {heldStatus}
        </Text>
      )}
      {zoneSentence != null && (
        <Text style={styles.hint} accessibilityRole="text">
          {zoneSentence}
        </Text>
      )}
      <View
        accessibilityRole="list"
        accessibilityLabel={t('fileImport.list.listLabel')}
        style={styles.list}
      >
        {events.map((event, index) => {
          const key = `import-${index}`;
          if (imported.has(index)) {
            return (
              <Text key={key} style={styles.done} accessibilityRole="text">
                {`${event.title}, ${when(event)}, ${t(
                  inPart.has(index) ? 'fileImport.list.importedInPart' : 'fileImport.list.imported',
                )}`}
              </Text>
            );
          }
          const refusal = refused.get(index);
          const checked = chosen.has(index) && !refusal;
          const editLabel = t('fileImport.list.editLabel', { title: event.title });
          return (
            <View key={key} style={styles.row}>
              <Pressable
                accessible
                accessibilityRole={selectableRole('checkbox')}
                accessibilityState={{ ...selectableCheckState(checked), disabled: busy }}
                accessibilityLabel={importRowLabel(
                  event,
                  when(event),
                  isHeld(index),
                  checked,
                  calendarName,
                  t,
                  refusal,
                )}
                accessibilityActions={[{ name: 'edit', label: editLabel }]}
                onAccessibilityAction={(e) => {
                  if (e.nativeEvent.actionName === 'edit') edit(event, index);
                }}
                disabled={busy}
                // A row the calendar cannot take stays unchecked; not marked
                // unavailable, so its Edit action, the way to another zone,
                // stays at hand: a tap says why (K3).
                onPress={() => {
                  if (refusal) {
                    announce(
                      zoneRefusedSentence(events, new Map([[index, refusal]]), calendarName, t) ??
                        '',
                    );
                    return;
                  }
                  setChosen((prev) => {
                    const next = new Set(prev);
                    if (next.has(index)) next.delete(index);
                    else next.add(index);
                    return next;
                  });
                }}
                style={({ pressed }) => [
                  styles.option,
                  checked && styles.optionChecked,
                  refusal && styles.optionRefused,
                  pressed && styles.pressed,
                ]}
              >
                <Text style={styles.marker} importantForAccessibility="no">
                  {checked ? '☑' : '☐'}
                </Text>
                <Text style={styles.optionLabel} importantForAccessibility="no">
                  {importRowLabel(
                    event,
                    when(event),
                    isHeld(index),
                    checked,
                    calendarName,
                    t,
                    refusal,
                  )}
                </Text>
              </Pressable>
              {/* Sighted-only twin of the row's Edit action, taken out of the
                  reader's tree so the row stays one element. */}
              <Pressable
                accessibilityElementsHidden
                importantForAccessibility="no-hide-descendants"
                disabled={busy}
                onPress={() => edit(event, index)}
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
        accessibilityState={{ disabled: busy || toImport.length === 0 }}
        onPress={() => void importChosen()}
        style={({ pressed }) => [styles.primary, pressed && styles.primaryPressed]}
      >
        <Text style={styles.primaryText}>
          {t('fileImport.list.importChosen', { count: toImport.length })}
        </Text>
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
