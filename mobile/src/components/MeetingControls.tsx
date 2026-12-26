import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { eventWriteLeftover, isToBeCreated, meetingFailureSentence, removeMeetingQuestion } from '@aperio/shared';
import { AccessibilityInfo, Alert, Pressable, StyleSheet, Text, View } from 'react-native';

import { listAccounts, type Account } from '../api/accounts';
import { getEventById, type CalendarEvent } from '../api/calendar';
import {
  adoptMeeting,
  attachMeeting,
  detachMeeting,
  inspectEventMeeting,
  type EventMeetingInspection,
} from '../api/meetings';
import { SUPPORTED_LANGUAGES, type SupportedLanguage } from '../../i18n';
import { withWaiting } from '../state/waitingWords';
import { useThemedStyles, type ThemeColors } from '../theme';

/**
 * Creating and removing the meeting for an event — the mobile twin of the
 * desktop `MeetingControls`.
 *
 * Distinct from `ConferenceSection`, which shows the meeting an event *has*,
 * from any tool and in any language. This is about the meeting Aperio *owns*:
 * one it created and recorded, and can therefore take back down. An event
 * carrying a colleague's link gets Join and no Remove, which is correct — it is
 * not ours to delete.
 */
export function MeetingControls({
  event,
  onEventChanged,
}: {
  /** The saved event, or `null` while it is still being composed. */
  event: CalendarEvent | null;
  onEventChanged: (event: CalendarEvent) => void;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [found, setFound] = useState<EventMeetingInspection | null>(null);
  // Whether it is known what the event has. Until then no meeting is made for it: a
  // second one would stand beside the first, whose link this may be.
  const [looked, setLooked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Which accounts can mint a meeting comes from the account list itself, so a
  // videoconference adapter added later appears here without a change.
  useEffect(() => {
    let cancelled = false;
    listAccounts()
      .then((all) => {
        if (!cancelled) setAccounts(all.filter((acc) => acc.is_videoconference));
      })
      .catch(() => {
        // Nothing offered is the honest outcome of not knowing.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const eventId = event?.id ?? null;
  const calendarId = event?.calendar_id ?? null;
  useEffect(() => {
    if (!eventId || !calendarId) {
      setFound(null);
      return;
    }
    let cancelled = false;
    setLooked(false);
    inspectEventMeeting({ event_id: eventId, calendar_id: calendarId })
      .then((result) => {
        if (!cancelled) setFound(result);
      })
      .catch(() => {
        // Treated as "nothing known", which offers Create — the same thing the
        // editor did before any of this existed.
      })
      .finally(() => {
        if (!cancelled) setLooked(true);
      });
    return () => {
      cancelled = true;
    };
  }, [eventId, calendarId]);

  // The event shown now. A provider takes its time, and the editor may be
  // closed or show another event before it answers: what came back is then
  // said, never written into an editor it does not belong to.
  const shownRef = useRef<string | null>(null);
  useEffect(() => {
    shownRef.current = eventId;
    return () => {
      shownRef.current = null;
    };
  }, [eventId]);

  const announce = (message: string) =>
    AccessibilityInfo.announceForAccessibility(message);

  // Which language the join details are written in. Defaults to the app's, but
  // it is a per-meeting choice: the block is frozen into the event the moment
  // it is written and lands in other people's calendars, where nothing can
  // re-render it. Mirrors the desktop MeetingControls.
  const [lang, setLang] = useState<string>(() => {
    const base = i18n.language?.toLowerCase().split(/[-_]/, 1)[0];
    return SUPPORTED_LANGUAGES.find((code: SupportedLanguage) => code === base) ?? 'en';
  });

  /** Say why it did not work: beside the buttons, or once the editor is gone, in an
   *  alert. A meeting that may stand at the provider is nobody's to miss. */
  const failed = useCallback(
    (err: unknown, of: CalendarEvent) => {
      const sentence = meetingFailureSentence(err, t);
      if (shownRef.current !== of.id) {
        Alert.alert(of.title, sentence);
        return;
      }
      setError(sentence);
      announce(sentence);
    },
    [t],
  );

  const create = useCallback(
    async (usePersonalRoom: boolean) => {
    const account = accounts[0];
    if (!event || !account) return;
    const still = () => shownRef.current === event.id;
    setBusy(true);
    setError(null);
    try {
      const attached = await attachMeeting({
        event_id: event.id,
        calendar_id: event.calendar_id,
        account_id: account.id,
        use_personal_room: usePersonalRoom,
        invitation_lang: lang,
      });
      announce(t('conferencing.meetingCreated'));
      if (!still()) return;
      setFound({
        binding: {
          event_id: event.id,
          account_id: account.id,
          meeting_id: attached.meeting.id,
          join_url: attached.meeting.join_url,
          created_at: new Date().toISOString(),
        },
        meeting: attached.meeting,
        account_id: account.id,
      });
      onEventChanged(attached.event);
    } catch (err) {
      // Made in part: the meeting stands and is the event's own, so it is
      // offered to be removed.
      if (eventWriteLeftover(err)) {
        const at = { event_id: event.id, calendar_id: event.calendar_id };
        const now = await inspectEventMeeting(at).catch(() => null);
        if (now && still()) setFound(now);
      }
      failed(err, event);
    } finally {
      setBusy(false);
    }
    },
    [accounts, event, failed, lang, onEventChanged, t],
  );

  const remove = useCallback(async () => {
    if (!event) return;
    const still = () => shownRef.current === event.id;
    setBusy(true);
    setError(null);
    try {
      const saved = await detachMeeting({
        event_id: event.id,
        calendar_id: event.calendar_id,
      });
      if (still()) {
        setFound(null);
        if (saved[0]) onEventChanged(saved[0]);
      }
      // The meeting is gone; the event, or a copy, may still wait to lose its link.
      announce(await withWaiting(t('conferencing.meetingRemoved'), saved, t));
    } catch (err) {
      // Removed in part: the meeting is gone, but an event still carries its
      // link (decision 277). Removing it again would say it was removed and
      // leave the link, so it is no longer offered. That event may be another
      // one: this one is read as it stands now.
      if (eventWriteLeftover(err)) {
        const now = await getEventById(event.id, event.calendar_id).catch(() => null);
        if (still()) {
          setFound(null);
          if (now) onEventChanged(now);
        }
      }
      failed(err, event);
    } finally {
      setBusy(false);
    }
  }, [event, failed, onEventChanged, t]);

  // Removing deletes the meeting at the provider too: asked first in a
  // native alert (Toni, 2026-11-30: "Meeting entfernen"). Mirrors the
  // desktop.
  const askRemove = useCallback(() => {
    if (busy) return;
    const ask = removeMeetingQuestion({
      owned: found?.binding != null,
      service: accounts.find((a) => a.id === found?.binding?.account_id)?.kind_short_name,
    });
    if (ask == null) return;
    Alert.alert(t('conferencing.removeMeetingTitle'), t(ask.key, ask.values), [
      { text: t('dialogs.confirm.cancel'), style: 'cancel' },
      {
        text: t('conferencing.removeMeetingYes'),
        style: 'destructive',
        onPress: () => void remove(),
      },
    ]);
  }, [accounts, busy, found, remove, t]);

  /** Take over a meeting that is on the event but not yet ours. */
  const adopt = useCallback(async () => {
    if (!event || !found?.meeting || !found.account_id) return;
    const still = () => shownRef.current === event.id;
    setBusy(true);
    setError(null);
    try {
      const binding = await adoptMeeting({
        event_id: event.id,
        calendar_id: event.calendar_id,
        account_id: found.account_id,
        meeting_id: found.meeting.id,
        join_url: found.meeting.join_url,
      });
      if (still()) setFound({ ...found, binding });
      announce(t('conferencing.meetingAdopted'));
    } catch (err) {
      failed(err, event);
    } finally {
      setBusy(false);
    }
  }, [event, failed, found, t]);

  // No videoconference account, nothing to offer — and a disabled button
  // explaining an absence teaches nothing that Settings does not.
  if (accounts.length === 0) return null;

  if (!event) {
    return <Text style={styles.hint}>{t('conferencing.saveEventFirst')}</Text>;
  }
  // The meeting would stand, and its guests hear of it, before the event does.
  if (isToBeCreated(event)) {
    return <Text style={styles.hint}>{t('conferencing.eventNotThereYet')}</Text>;
  }

  // Three states, and the middle one is the point: an event that ALREADY has a
  // meeting must not be offered "create", which would mint a second one and
  // write its link in alongside the first.
  const owned = found?.binding != null;
  const adoptable = !owned && found?.meeting != null;
  const label = owned
    ? t('conferencing.removeMeeting')
    : adoptable
      ? t('conferencing.adoptMeeting')
      : t('conferencing.createMeeting');
  const note = owned
    ? t('conferencing.meetingOwned')
    : adoptable
      ? t('conferencing.meetingNotOwned')
      : null;
  const invitees = found?.meeting?.invitees ?? [];
  const unknown = !looked && !owned && !adoptable;
  const waits = busy || unknown;
  const why = unknown ? t('conferencing.lookingForMeeting') : undefined;

  return (
    <View style={styles.group}>
      {/* Who the PROVIDER says is invited, kept apart from the event's own
          attendee list: an event auto-created from an invitation mail often
          lists only the recipient and the provider's sending address. */}
      {invitees.length > 0 && (
        <>
          <Text style={styles.label}>{t('conferencing.meetingInvitees')}</Text>
          {invitees.map((invitee) => {
            const line = invitee.co_host
              ? t('conferencing.inviteeCoHost', {
                  name: invitee.display_name ?? invitee.email,
                  email: invitee.email,
                })
              : t('conferencing.invitee', {
                  name: invitee.display_name ?? invitee.email,
                  email: invitee.email,
                });
            return (
              <Text key={invitee.email} style={styles.hint} accessibilityLabel={line}>
                {line}
              </Text>
            );
          })}
        </>
      )}
      {(why ?? note) != null && <Text style={styles.hint}>{why ?? note}</Text>}
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={label}
        accessibilityHint={why}
        accessibilityState={{ disabled: waits }}
        onPress={() =>
          void (owned ? askRemove() : adoptable ? adopt() : create(false))
        }
        disabled={waits}
        style={({ pressed }) => [styles.button, pressed && styles.pressed]}
      >
        <Text style={styles.buttonText}>{label}</Text>
      </Pressable>
      {/* The second kind of meeting, named rather than hidden behind a dialog:
          one more stop instead of four, and each says what it does. */}
      {!owned && !adoptable && (
        <>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('conferencing.usePersonalRoom')}
            accessibilityHint={why}
            accessibilityState={{ disabled: waits }}
            onPress={() => void create(true)}
            disabled={waits}
            style={({ pressed }) => [styles.button, pressed && styles.pressed]}
          >
            <Text style={styles.buttonText}>
              {t('conferencing.usePersonalRoom')}
            </Text>
          </Pressable>
          <Text style={styles.hint}>{t('conferencing.personalRoomHint')}</Text>
          {/* One button per language rather than a picker: two named choices
              are two stops, and a picker on this platform is a screen. */}
          <Text style={styles.hint} accessibilityRole="header">
            {t('conferencing.invitationLanguage')}
          </Text>
          {SUPPORTED_LANGUAGES.map((code: SupportedLanguage) => (
            <Pressable
              key={code}
              accessibilityRole="radio"
              accessibilityLabel={t(`conferencing.language.${code}`)}
              accessibilityState={{ selected: lang === code, disabled: busy }}
              onPress={() => setLang(code)}
              disabled={busy}
              style={({ pressed }) => [styles.button, pressed && styles.pressed]}
            >
              <Text style={styles.buttonText}>
                {t(`conferencing.language.${code}`)}
              </Text>
            </Pressable>
          ))}
          <Text style={styles.hint}>
            {t('conferencing.invitationLanguageHint')}
          </Text>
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
