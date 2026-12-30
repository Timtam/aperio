import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type Ref,
  type RefObject,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Alert,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
  type ViewInstance,
} from 'react-native';

import {
  carryChange,
  formatLongDay,
  fromFile,
  importedAs,
  importList,
  importWaits,
  offerOptions,
  openedRow,
  pendingEditorNote,
  SAVE_QUESTION,
  saveEventForm,
  say,
  type Asker,
  type ChangeToCarry,
  type ColorLabel,
  type EdgePick,
  type EdgeShown,
  type EdgeZoneShown,
  type EditScope,
  type EventFormChange,
  type EventRepeatChange,
  type InvitationWay,
  type Message,
  type OpenForm,
  type Question,
  type RepeatFieldShown,
  type Sentence,
  type TimePart,
  type TypedTime,
  type ZoneEdge,
} from '@aperio/shared';

import { useLanding } from '../a11y/landOn';
import { showSaid } from '../a11y/said';
import { useKeptCaret } from '../a11y/useKeptCaret';
import type { CalendarEvent } from '../api/calendar';
import { listColorLabels } from '../api/colorLabels';
import { AttendeesEditor, type GuestEntry } from '../components/AttendeesEditor';
import { AvailabilityChecker } from '../components/AvailabilityChecker';
import { CloseOnlyNotice } from '../components/CloseOnlyNotice';
import { ColorLabelSelect } from '../components/ColorLabelSelect';
import { ConferenceSection } from '../components/ConferenceSection';
import { DateTimeFieldButton } from '../components/DateTimeFieldButton';
import { DescriptionLinks } from '../components/DescriptionLinks';
import { FormScrollView } from '../components/FormScrollView';
import { MeetingControls } from '../components/MeetingControls';
import { QuickTimeButton } from '../components/QuickTimeButton';
import { RadioGroup } from '../components/RadioGroup';
import { ReadOnlyField } from '../components/ReadOnlyField';
import { RecurrenceSelector } from '../components/RecurrenceSelector';
import { RemindersEditor } from '../components/RemindersEditor';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { SignatureButton } from '../components/SignatureButton';
import { SoundSelect } from '../components/SoundSelect';
import { SwitchRow } from '../components/SwitchRow';
import { TitleField } from '../components/TitleField';
import { TitleSuggestions } from '../components/TitleSuggestions';
import { useActionHeader } from '../components/useActionHeader';
import { useCancelHeader } from '../components/useCancelHeader';
import { YourAnswer } from '../components/YourAnswer';
import { ZonePickerDialog } from '../components/ZonePickerDialog';
import type { RootStackScreenProps } from '../navigation/types';
import { beginQuestions } from '../state/askQuestion';
import { editorTitle, useOpenedEditor, type EventEditorParams } from '../state/eventEditors';
import { askAndDeleteEvent } from '../state/eventRemoval';
import { markImportedFromEditor } from '../state/importProgress';
import { askForInvitation } from '../state/sendInvitation';
import { stepWriteWait, waitForRead } from '../state/stepWriteWait';
import { useSound } from '../state/useCalendarSettings';
import { useEventAnswers } from '../state/useEventAnswers';
import { useTitleSuggestions } from '../state/useTitleSuggestions';
import { useUnsaved } from '../state/useUnsaved';
import { useThemedStyles, type ThemeColors } from '../theme';

type Navigation = RootStackScreenProps<'EventEditor'>['navigation'];

/** Creates an event, changes one, or shows one (DESIGN.md §7.2). The desktop's `EventDialog`. */
export default function EventEditorModal({
  route,
  navigation,
}: RootStackScreenProps<'EventEditor'>) {
  const { t } = useTranslation();
  const opens = useOpenedEditor(route.params);
  const title = editorTitle(route.params.open, t);
  if (opens === null) return <Awaited title={title} navigation={navigation} />;
  if ('why' in opens) {
    return <NotThere title={title} why={opens.why} navigation={navigation} />;
  }
  if ('birthday' in opens.editor) {
    return <Birthday event={opens.editor.birthday} navigation={navigation} />;
  }
  const { importNote, importedFrom } = route.params;
  return (
    <EventForm
      open={opens.editor.form}
      importNote={importNote}
      importedFrom={importedFrom}
      navigation={navigation}
    />
  );
}

/** The title in the header. It is read out when the screen opens. */
function useHeaderTitle(navigation: Navigation, title: string) {
  useEffect(() => navigation.setOptions({ title }), [navigation, title]);
}

function Awaited({ title, navigation }: { title: string; navigation: Navigation }) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  useHeaderTitle(navigation, title);
  useCancelHeader(navigation);
  return (
    <View style={[styles.screen, styles.content]}>
      <Text style={styles.hint}>{t('mobile.loading')}</Text>
    </View>
  );
}

function NotThere({
  title,
  why,
  navigation,
}: {
  title: string;
  why: string;
  navigation: Navigation;
}) {
  const close = useCallback(() => navigation.goBack(), [navigation]);
  useHeaderTitle(navigation, title);
  useCancelHeader(navigation, 'dialogs.close');
  return <CloseOnlyNotice title={title} sentence={why} onClose={close} />;
}

/** A birthday comes from its contact (DESIGN.md §10.3), so there is nothing to edit. */
function Birthday({ event, navigation }: { event: CalendarEvent; navigation: Navigation }) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  useHeaderTitle(navigation, t('dialogs.event.birthdayTitle'));
  useCancelHeader(navigation, 'dialogs.close');
  return (
    <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
      <Text style={styles.birthdayName}>{event.title}</Text>
      {event.description ? (
        <Text style={styles.hint}>
          {t('dialogs.event.birthdayAge', { age: event.description })}
        </Text>
      ) : null}
      <Text style={styles.hint}>{t('dialogs.event.birthdayHint')}</Text>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.event.birthdayClose')}
        onPress={() => navigation.goBack()}
        style={({ pressed }) => [styles.primaryButton, pressed && styles.primaryPressed]}
      >
        <Text style={styles.primaryButtonText}>{t('dialogs.event.birthdayClose')}</Text>
      </Pressable>
    </FormScrollView>
  );
}

/** What the core says, in the language of the app. */
function useWords(): (said: Sentence | Message) => string {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useCallback(
    (said) => say(Array.isArray(said) ? said : [said], t, language),
    [t, language],
  );
}

/** Behind what the reader says of the control that was just used. */
const announce = (words: string) =>
  AccessibilityInfo.announceForAccessibilityWithOptions(words, { queue: true });

/** `asker`, and what is to be done where a question is left without an answer. */
const orElse = (asker: Asker, onNo: (question: Question) => void): Asker => ({
  async ask(question) {
    const choice = await asker.ask(question);
    if (choice === null) onNo(question);
    return choice;
  },
  done: asker.done,
});

function EventForm({
  open,
  importNote,
  importedFrom,
  navigation,
}: Pick<EventEditorParams, 'importNote' | 'importedFrom'> & {
  open: OpenForm;
  navigation: Navigation;
}) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const words = useWords();
  const styles = useThemedStyles(makeStyles);
  const { form, given, shown, note } = useSyncExternalStore(open.onChange, open.read);
  const { on } = given;
  const event = useMemo(() => openedRow(on), [on]);
  const isOccurrence = on.opens === 'stored' && on.slot !== null;
  const isToRead = shown.is_to_read;
  const answers = useEventAnswers(on);
  const title = words(shown.title);
  useHeaderTitle(navigation, title);

  const turn = useCallback(
    (change: EventFormChange, tell = announce, onNo = () => {}) =>
      open.turn(change, {
        t,
        language,
        tell,
        begin() {
          const asker = beginQuestions(t, language);
          return asker && orElse(asker, onNo);
        },
      }),
    [open, t, language],
  );

  const [error, setError] = useState<string | null>(null);
  /** What became of a save, where that is to be read and not only heard: closing it goes on
   *  to the other copies, or away. */
  const [notice, setNotice] = useState<{ said: string; goOn: () => Promise<void> } | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const guestEntry = useRef<GuestEntry>(null);
  const [isGuestTyped, setIsGuestTyped] = useState(false);
  const guestTyped = useRef(isGuestTyped);
  guestTyped.current = isGuestTyped;
  const isChanged = open.changed(isGuestTyped).is_changed;
  // The notice has its own way out.
  const leave = useUnsaved(isChanged && notice === null);
  const scopeButton = useRef<ViewInstance>(null);
  const startZone = useRef<ViewInstance>(null);
  const endZone = useRef<ViewInstance>(null);
  const land = useLanding();

  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  useEffect(() => {
    listColorLabels().then(setColorLabels, () => {});
  }, []);

  // Whoever left the editor is not asked any more, and is shown no notice.
  const isOpen = useRef(true);
  useEffect(() => {
    isOpen.current = true;
    return () => {
      isOpen.current = false;
    };
  }, []);

  // An event of a file: what its calendar takes it as (DESIGN-file-import.md, I6).
  const item = on.opens === 'file' ? on.item : null;
  const importing = useMemo(() => importList(item ? [item] : []), [item]);
  const file = useSyncExternalStore(importing.onChange, importing.read);
  useEffect(() => {
    if (item && form.calendar_id) importing.into(form.calendar_id);
  }, [item, importing, form.calendar_id]);
  // The list looks into the calendar chosen before, until the effect above has run.
  const becomes = item && file.calendarId === form.calendar_id ? importedAs(importing) : null;
  useEffect(() => {
    if (becomes !== null && becomes !== form.becomes) turn({ set: 'becomes', to: becomes });
  }, [becomes, form.becomes, turn]);
  const kept = file.rows?.get(0)?.kept;
  const keptNote = kept ? words(kept) : null;
  const saidKept = useRef<string | null>(null);
  useEffect(() => {
    if (keptNote && saidKept.current !== keptNote) announce(keptNote);
    saidKept.current = keptNote;
  }, [keptNote]);

  const earlier = useTitleSuggestions(form.title, 'events', on.opens === 'new');
  const offers = useMemo(() => offerOptions(earlier, t), [earlier, t]);
  // Stable, so that offers that come while it is dictated leave the field alone (`TitleField`).
  const onTitle = useCallback((typed: string) => open.set({ title: typed }), [open]);

  const description = useKeptCaret(form.description);

  /** Ask whether the other copies of the event follow; the form stays until that is through. */
  const carry = async (change: ChangeToCarry) => {
    const asker = isOpen.current ? beginQuestions(t, language) : null;
    if (asker === null) return;
    const said = await carryChange(change, t, language, {
      asker,
      begins: () =>
        AccessibilityInfo.announceForAccessibility(t('dialogs.eventGroupCarry.carrying')),
      wait: stepWriteWait,
    });
    if (said) AccessibilityInfo.announceForAccessibility(said);
  };

  /** Whether its calendar has the event of a file already is not known yet. */
  const isStillAsked = () => {
    const calendar = given.calendars.find(({ id }) => id === form.calendar_id)?.name ?? '';
    const why = item && importWaits(importing, calendar, t);
    if (why === null) return false;
    showSaid(setError, why, why, true);
    // Asked once more where that failed.
    if (form.calendar_id) importing.into(form.calendar_id);
    return true;
  };

  const save = async () => {
    if (isSaving) return;
    setError(null);
    if (guestEntry.current?.settle() === false) return;
    if (isStillAsked()) return;
    const run = beginQuestions(t, language);
    if (run === null) return;
    setIsSaving(true);
    try {
      const ask = async (question: Question) => (isOpen.current ? run.ask(question) : null);
      const asker = orElse({ ask, done: run.done }, ({ id }) => {
        // Where the zone was a reason, the way on is another one.
        const isOfZone =
          id === 'keep-zone' || (id === SAVE_QUESTION && open.read().shown.is_zone_refused);
        if (isOfZone) land(startZone);
      });
      const reading = {
        title: t('dialogs.stepWrite.title'),
        body: t('dialogs.stepWrite.reading'),
      };
      const held = fromFile(importing)?.held ?? null;
      const told = await saveEventForm(open, held, { t, language, asker }, {
        read: (call) => waitForRead(reading, call),
        write: stepWriteWait,
      });
      if (told === null) return;
      const { said, stands, answer } = told;
      // One of a file that may stand is not offered again by its list.
      if (importedFrom && (stands !== 'nothing' || answer?.may_stand)) {
        const came = answer?.may_stand ? 'in_part' : 'whole';
        markImportedFromEditor(importedFrom.list, importedFrom.index, came);
      }
      if (stands === 'nothing') {
        showSaid(setError, said, said, true);
        return;
      }
      const goOn = async () => {
        if (answer?.carry) await carry(answer.carry);
        if (!isOpen.current) return;
        const offers = answer?.to_send ?? [];
        leave(() => {
          if (offers.length > 0) navigation.replace('SendInvitation', { offers });
          else navigation.goBack();
        });
      };
      if (answer?.notice && isOpen.current) {
        setNotice({ said, goOn });
        return;
      }
      AccessibilityInfo.announceForAccessibility(said);
      await goOn();
    } finally {
      run.done();
      setIsSaving(false);
    }
  };

  const remove = async () => {
    if (event === null || isSaving) return;
    setError(null);
    // A save meanwhile could move the event out of its way.
    setIsSaving(true);
    // How much of its series is meant was said before.
    const reach = isOccurrence ? form.scope : undefined;
    const removal = await askAndDeleteEvent(event, t, language, { reach });
    setIsSaving(false);
    if (removal === null) return;
    if (!removal.removed) {
      showSaid(setError, removal.said, removal.said, true);
      return;
    }
    AccessibilityInfo.announceForAccessibility(removal.said);
    leave(() => navigation.goBack());
  };

  // Every way out of the notice goes on as its Close does, once: the header's button, the
  // swipe, and the back button of Android.
  const isLeaving = useRef(false);
  const leaveNotice = useCallback(() => {
    if (notice === null || isLeaving.current) return;
    isLeaving.current = true;
    setIsSaving(true);
    void notice.goOn().finally(() => setIsSaving(false));
  }, [notice]);
  useEffect(() => {
    if (notice === null) return;
    return navigation.addListener('beforeRemove', (e) => {
      if (isLeaving.current) return;
      e.preventDefault();
      leaveNotice();
    });
  }, [notice, navigation, leaveNotice]);

  // Not left while it saves: a write would run on with nowhere to say how it ended (210).
  useCancelHeader(navigation, 'mobile.cancel', {
    writing: isSaving,
    close: notice === null ? undefined : leaveNotice,
  });
  // On screen all the time: with the keyboard open, VoiceOver did not scroll down to one at the
  // end of the form.
  const saveNow = useRef(save);
  saveNow.current = save;
  const onSave = useCallback(() => void saveNow.current(), []);
  const saves = { label: t('mobile.save'), onPress: onSave, disabled: isSaving };
  useActionHeader(navigation, notice === null ? saves : null);

  if (notice !== null) {
    return <CloseOnlyNotice title={title} sentence={notice.said} onClose={leaveNotice} />;
  }

  const pendingNote = event && pendingEditorNote(t, event, 'event');
  const calendar = given.calendars.find((one) => one.id === form.calendar_id) ?? null;
  const edges = (['start', 'end'] as const).map((edge) => (
    <EdgeFields
      key={edge}
      edge={edge}
      time={form.times[edge]}
      shown={shown[edge]}
      isAllDay={form.all_day}
      isToRead={isToRead}
      onTime={(part, to) => turn({ set: 'time', edge, part, to })}
      zoneButton={edge === 'start' ? startZone : endZone}
      isBusy={isSaving}
      onZone={(pick) => {
        const button = edge === 'start' ? startZone : endZone;
        land(button);
        if (pick === null) return;
        turn({ set: 'zone', edge, pick }, (said) => land(button, said), () => land(button));
      }}
      onWaits={(why) => land(edge === 'start' ? startZone : endZone, why)}
    />
  ));

  return (
    <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
      {error !== null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {/* What is to know before the first field comes first. */}
      {pendingNote ? <Hint>{pendingNote}</Hint> : null}
      {shown.hint && (
        <Text style={styles.invitationHint} accessibilityRole="text">
          {words(shown.hint)}
        </Text>
      )}
      {importNote ? <Hint>{importNote}</Hint> : null}
      {keptNote ? <Hint>{keptNote}</Hint> : null}

      {isToRead ? (
        <ReadOnlyField label={t('dialogs.event.fields.title')} value={form.title} />
      ) : (
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>
            {t('dialogs.event.fields.title')}
          </Text>
          <TitleField
            style={styles.input}
            value={form.title}
            onChangeText={onTitle}
            accessibilityLabel={t('dialogs.event.fields.title')}
          />
          <TitleSuggestions
            options={offers}
            onAccept={(key) => {
              const source = earlier.find((offer) => offer.key === key)?.item;
              return source ? open.fill(source, { t, language }) : null;
            }}
            editable={!isSaving}
          />
        </View>
      )}

      {shown.is_calendar_to_read ? (
        <ReadOnlyField label={t('dialogs.event.fields.calendar')} value={calendar?.name ?? ''} />
      ) : (
        <SelectFieldButton<string>
          label={t('dialogs.event.fields.calendar')}
          value={form.calendar_id}
          options={shown.calendars.map(({ id, name }) => ({ value: id, label: name }))}
          onChange={(to) => {
            // What a save said of the calendar before does not speak of this one.
            if (to !== form.calendar_id) setError(null);
            turn({ set: 'calendar', to });
          }}
        />
      )}
      {note ? <Hint>{note}</Hint> : null}

      {!isToRead && (
        <SwitchRow
          label={t('dialogs.event.fields.allDay')}
          value={form.all_day}
          onToggle={() => turn({ set: 'all_day', to: !form.all_day })}
        />
      )}
      {edges}
      {shown.times_notes.map(({ label, text }, at) => (
        <ReadOnlyField key={at} label={words(label)} value={words(text)} />
      ))}

      {!isToRead ? (
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>
            {t('dialogs.event.fields.location')}
          </Text>
          <TextInput
            style={styles.input}
            value={form.location}
            onChangeText={(location) => open.set({ location })}
            accessibilityLabel={t('dialogs.event.fields.location')}
          />
        </View>
      ) : (
        form.location.trim() !== '' && (
          <ReadOnlyField label={t('dialogs.event.fields.location')} value={form.location} />
        )
      )}

      {!isToRead ? (
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>
            {t('dialogs.event.fields.description')}
          </Text>
          <TextInput
            style={[styles.input, styles.multiline]}
            ref={description.field}
            value={form.description}
            onChangeText={(typed) => open.set({ description: typed })}
            onSelectionChange={description.onSelectionChange}
            accessibilityLabel={t('dialogs.event.fields.description')}
            multiline
          />
          <SignatureButton
            boundTo={form.calendar_id}
            description={form.description}
            onChange={(signed) => open.set({ description: signed })}
          />
        </View>
      ) : (
        form.description.trim() !== '' && (
          <ReadOnlyField label={t('dialogs.event.fields.description')} value={form.description} />
        )
      )}
      <DescriptionLinks text={form.description} />
      {/* The meeting it has, whoever made it. */}
      <ConferenceSection location={form.location} description={form.description} />
      {/* The one Aperio makes. */}
      {!isToRead && (
        <MeetingControls
          on={on}
          scope={form.scope}
          title={form.title}
          begin={() => beginQuestions(t, language)}
          onLinked={(saved, ofSeries) =>
            description.keep(
              () => open.link(saved, ofSeries),
              () => open.read().form.description,
            )
          }
        />
      )}

      {shown.has_color && (
        <ColorLabelSelect
          value={form.color_label ?? ''}
          labels={colorLabels}
          onChange={(id) => open.set({ color_label: id || null })}
          disabled={isSaving}
        />
      )}

      {shown.scope.chosen && (
        <ReadOnlyField
          label={t('dialogs.event.scope.label')}
          value={words(shown.scope.chosen)}
        />
      )}
      {shown.scope.offered.length > 0 && (
        <SelectFieldButton<EditScope>
          buttonRef={scopeButton}
          label={t('dialogs.event.scope.label')}
          value={form.scope}
          options={shown.scope.offered.map(({ scope, label }) => ({
            value: scope,
            label: words(label),
          }))}
          onChange={(to) => turn({ set: 'scope', to }, (said) => land(scopeButton, said))}
        />
      )}
      {shown.scope.note && <Hint>{words(shown.scope.note)}</Hint>}

      <RepeatField
        shown={shown.repeat}
        onChange={(change) => turn({ set: 'repeat', change })}
      />

      <RemindersEditor
        value={form.reminders}
        onChange={(to) => turn({ set: 'reminders', to })}
        of={{
          of: 'event',
          all_day: form.all_day,
          calendar,
          is_to_read: shown.is_view_only,
        }}
      />
      {shown.sound_of !== null && <SoundOf id={shown.sound_of} disabled={isSaving} />}

      <AttendeesEditor
        readOnly={isToRead}
        value={form.attendees}
        onChange={(to, tell) => turn({ set: 'guests', to }, tell)}
        organizer={shown.organizer}
        entryRef={guestEntry}
        onTyped={setIsGuestTyped}
      />
      {shown.ways.length > 0 && (
        <RadioGroup<InvitationWay>
          label={t('dialogs.event.invitationWay.legend')}
          value={shown.ways.find((one) => one.is_chosen)?.way ?? 'provider'}
          options={shown.ways.map(({ way, label }) => ({ value: way, label: words(label) }))}
          onChange={(to) => turn({ set: 'way', to })}
          disabled={isSaving}
        />
      )}
      {shown.notice && (
        <Text style={styles.notice} accessibilityRole="text">
          {words(shown.notice)}
        </Text>
      )}
      {shown.asks_to_notify && (
        <SwitchRow
          label={t('dialogs.event.fields.notifyAttendees')}
          value={form.notify}
          onToggle={() => open.set({ notify: !form.notify })}
        />
      )}
      {answers.guests && (
        <ReadOnlyField
          label={words(answers.guests.label)}
          value={answers.guests.lines.map(words).join('\n')}
        />
      )}
      {event && shown.sends_invitation && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.sendInvitation.menu')}
          accessibilityState={{ disabled: isSaving }}
          disabled={isSaving}
          onPress={() => {
            // The file says what is saved.
            const later = open.changed(isGuestTyped).sends_later;
            if (later) Alert.alert(t('dialogs.sendInvitation.title'), words(later));
            else {
              void askForInvitation(event, { t, language }, (params) => {
                if (isOpen.current) navigation.replace('SendInvitation', params);
              });
            }
          }}
          style={({ pressed }) => [styles.selectButton, pressed && styles.pressed]}
        >
          <Text style={styles.selectButtonText}>{t('dialogs.sendInvitation.menu')}</Text>
        </Pressable>
      )}
      {shown.checks_availability && (
        <AvailabilityChecker
          calendarId={form.calendar_id}
          guests={form.attendees}
          takesPlace={shown.takes_place}
        />
      )}
      {on.opens === 'stored' && answers.yours && !shown.is_view_only && (
        <YourAnswer
          yours={answers.yours}
          on={on}
          scope={form.scope}
          note={shown.answer_note && words(shown.answer_note)}
          // What was changed besides is still to be saved, also while it was sent.
          onAnswered={() => {
            const isChangedNow = open.changed(guestTyped.current).is_changed;
            if (!isToRead && !isChangedNow) navigation.goBack();
          }}
        />
      )}

      {event && !shown.is_view_only && (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: isSaving }}
          accessibilityLabel={`${t('dialogs.event.delete')}: ${event.title}`}
          disabled={isSaving}
          onPress={() => void remove()}
          style={({ pressed }) => [
            styles.deleteButton,
            pressed && styles.pressed,
            isSaving && styles.deleteDisabled,
          ]}
        >
          <Text style={styles.deleteButtonText}>{t('dialogs.event.delete')}</Text>
        </Pressable>
      )}
    </FormScrollView>
  );
}

function Hint({ children }: { children: string }) {
  const styles = useThemedStyles(makeStyles);
  return (
    <Text style={styles.hint} accessibilityRole="text">
      {children}
    </Text>
  );
}

/** The sound of the reminders of one event. */
function SoundOf({ id, disabled }: { id: string; disabled: boolean }) {
  const { t } = useTranslation();
  const sound = useSound({ of: 'item', id });
  if (sound.loading) return null;
  return (
    <SoundSelect
      label={t('reminders.sound.label')}
      value={sound.value}
      allowInherit
      onChange={sound.save}
      disabled={disabled}
    />
  );
}

/** The day, the time and the zone of the start or the end. */
function EdgeFields({
  edge,
  time,
  shown,
  isAllDay,
  isToRead,
  isBusy,
  onTime,
  zoneButton,
  onZone,
  onWaits,
}: {
  edge: ZoneEdge;
  time: TypedTime;
  shown: EdgeShown;
  isAllDay: boolean;
  isToRead: boolean;
  isBusy: boolean;
  onTime: (part: TimePart, to: string) => void;
  zoneButton: RefObject<ViewInstance | null>;
  /** The choice once its dialog is gone; `null` where nothing was chosen. */
  onZone: (pick: EdgePick | null) => void;
  /** Why none can be chosen yet. */
  onWaits: (why: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const words = useWords();
  const styles = useThemedStyles(makeStyles);
  const dateLabel = words(shown.date_label);
  const timeLabel = words(shown.time_label);
  const field = (label: string, mode: TimePart) => (
    <>
      <Text style={styles.label} accessibilityElementsHidden importantForAccessibility="no">
        {label}
      </Text>
      <DateTimeFieldButton
        label={label}
        mode={mode}
        value={time[mode]}
        onChange={(to) => onTime(mode, to)}
      />
    </>
  );
  const date = formatLongDay(time.date, i18n.language);

  return (
    <>
      {isToRead ? (
        <>
          <ReadOnlyField
            label={dateLabel}
            value={isAllDay ? t('dialogs.event.invitation.allDayValue', { date }) : date}
          />
          {!isAllDay && <ReadOnlyField label={timeLabel} value={time.time} />}
        </>
      ) : (
        <>
          <View style={styles.field}>{field(dateLabel, 'date')}</View>
          {!isAllDay && (
            <View style={styles.field}>
              {field(timeLabel, 'time')}
              {shown.gap && (
                // Said as it appears, on both platforms: no live region besides.
                <Text style={styles.error} accessibilityRole="text">
                  {words(shown.gap)}
                </Text>
              )}
              <QuickTimeButton value={time.time} onPick={(to) => onTime('time', to)} />
            </View>
          )}
        </>
      )}
      {shown.zone && (
        <ZoneField
          key={edge}
          zone={shown.zone}
          buttonRef={zoneButton}
          isBusy={isBusy}
          onPick={onZone}
          onWaits={onWaits}
        />
      )}
    </>
  );
}

/** A zone to choose, or to read. */
function ZoneField({
  zone,
  buttonRef,
  isBusy,
  onPick,
  onWaits,
}: {
  zone: EdgeZoneShown;
  buttonRef: Ref<ViewInstance>;
  isBusy: boolean;
  onPick: (pick: EdgePick | null) => void;
  onWaits: (why: string) => void;
}) {
  const { t } = useTranslation();
  const words = useWords();
  const styles = useThemedStyles(makeStyles);
  const [isPicking, setIsPicking] = useState(false);
  const label = words(zone.label);
  if (zone.list === null) return <ReadOnlyField label={label} value={words(zone.zone)} />;
  return (
    <View style={styles.field}>
      {/* Shown; the button says it itself. */}
      <Text style={styles.label} importantForAccessibility="no" accessibilityElementsHidden>
        {label}
      </Text>
      <Pressable
        ref={buttonRef}
        accessibilityRole="button"
        accessibilityLabel={words(zone.button)}
        accessibilityHint={t('mobile.selectFieldHint')}
        onPress={() => {
          if (isBusy) return;
          if (zone.waits) onWaits(words(zone.waits));
          else setIsPicking(true);
        }}
        style={({ pressed }) => [styles.selectButton, pressed && styles.pressed]}
      >
        <Text style={styles.selectButtonText}>{words(zone.zone)}</Text>
      </Pressable>
      {/* In this screen: a dialog at the root of the app does not appear over the sheet of the
          editor on iOS. */}
      {isPicking && (
        <ZonePickerDialog
          title={label}
          asked={zone.list}
          onDone={(pick) => {
            setIsPicking(false);
            onPick(pick);
          }}
        />
      )}
    </View>
  );
}

/** How it repeats, to choose or to read. */
function RepeatField({
  shown,
  onChange,
}: {
  shown: RepeatFieldShown;
  onChange: (change: EventRepeatChange) => void;
}) {
  const { t } = useTranslation();
  const words = useWords();
  if (shown.is === 'unsaid') return null;
  if (shown.is === 'to_read') {
    return <ReadOnlyField label={t('dialogs.event.recurrence.label')} value={words(shown.text)} />;
  }
  return (
    <>
      {shown.beyond && (
        <ReadOnlyField label={words(shown.beyond.label)} value={words(shown.beyond.text)} />
      )}
      {shown.note && <Hint>{words(shown.note)}</Hint>}
      <RecurrenceSelector
        repeat={shown.repeat}
        shown={shown.fields}
        untilLabel={words(shown.until_label)}
        onChange={onChange}
      />
    </>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 14 },
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    input: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    multiline: { minHeight: 88, textAlignVertical: 'top' },
    primaryButton: {
      marginTop: 8,
      paddingVertical: 14,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    primaryPressed: { backgroundColor: c.accentPressed },
    primaryButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    deleteButton: {
      marginTop: 8,
      paddingVertical: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
      alignItems: 'center',
    },
    deleteDisabled: { opacity: 0.5 },
    deleteButtonText: { fontSize: 16, fontWeight: '700', color: c.danger },
    birthdayName: { fontSize: 22, fontWeight: '700', color: c.textPrimary },
    hint: { fontSize: 15, color: c.textSecondary },
    notice: { fontSize: 16, color: c.textPrimary },
    pressed: { opacity: 0.7 },
    // The reason a meeting somebody else organizes cannot be changed: a
    // paragraph above the fields it explains, not a field of its own.
    invitationHint: {
      fontSize: 15,
      color: c.textPrimary,
      padding: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceSubtle,
    },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    // The select fields' button (`SelectFieldButton`), for the zone button.
    selectButton: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'center',
      gap: 10,
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    selectButtonText: { fontSize: 16, fontWeight: '600', color: c.link },
  });
