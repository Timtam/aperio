import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Alert, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import {
  isMailAddress,
  isSeriesOccurrence,
  mailAddressee,
  ownMailsSentence,
  replyAddressOffers,
  sentMailsSentence,
  seriesIdOf,
  type MailPlan,
} from '@aperio/shared';

import {
  getEventById,
  invitationMail,
  invitationMailPlan,
  type CalendarEvent,
} from '../api/calendar';
import { formatLongDate, formatLongDateTime } from '../intl/dateFormat';
import { FormScrollView } from '../components/FormScrollView';
import { TitleSuggestions, type SuggestionSpeech } from '../components/TitleSuggestions';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import { handInvitation, type InvitationHanded } from '../state/handInvitation';
import { useReplyAddress } from '../state/useReplyAddress';
import { useThemedStyles, type ThemeColors } from '../theme';

/** What each outcome of the hand-off says; `noMail` stays on the screen. */
const HANDED_SENTENCE: Record<Exclude<InvitationHanded, 'noMail'>, string> = {
  sent: 'dialogs.sendInvitation.sent',
  draft: 'dialogs.sendInvitation.draft',
  cancelled: 'dialogs.sendInvitation.abandoned',
  handed: 'dialogs.sendInvitation.handed',
  shared: 'dialogs.sendInvitation.shared',
  offered: 'dialogs.sendInvitation.offered',
};

/** The same for a cancellation (stage 7). */
const HANDED_CANCEL_SENTENCE: Record<Exclude<InvitationHanded, 'noMail'>, string> = {
  sent: 'dialogs.sendInvitation.sentCancel',
  draft: 'dialogs.sendInvitation.draft',
  cancelled: 'dialogs.sendInvitation.abandoned',
  handed: 'dialogs.sendInvitation.handedCancel',
  shared: 'dialogs.sendInvitation.sharedCancel',
  offered: 'dialogs.sendInvitation.offeredCancel',
};

/**
 * Sending an invitation as a file from the phone (DESIGN-invitation-file.md,
 * E2, E9, stage 5) — the twin of the desktop `SendInvitationDialog`: after a
 * save that has something to tell the guests (`offer`), or from the editor
 * and the event's actions (`'menu'`). The core writes the file; the mail
 * composer opens a new mail to the guests with it attached and the title as
 * subject, and the user writes the text there. "Reply to" is where the
 * answers go: the calendar's own setting, changeable for this one mail, with
 * the known addresses under the field (E9).
 *
 * A cancellation (stage 7) goes to `to` — the guests a save removed — or to
 * all of a deleted meeting's guests, made from the row read before the
 * delete; `occurrence` makes it the cancellation of that one occurrence, to
 * its guests (Toni, 2026-11-29). `then` (the update after it) takes this
 * screen's place once it is sent or left.
 *
 * The guests of a changed occurrence who are no guests of the series get a
 * mail of their own with that occurrence alone, one mail per occurrence,
 * after the series' mails; a guest of the series taken off a changed
 * occurrence gets a series of their own without it (Toni, 2026-11-30). The
 * screen names every such mail before anything is sent. Mirrors the desktop.
 */
export default function SendInvitationModal({
  route,
  navigation,
}: RootStackScreenProps<'SendInvitation'>) {
  const { event, offer, to, occurrence, gone, goneUnread, then } = route.params;
  const { t, i18n } = useTranslation();
  // An occurrence where it is now: a moved one by its new time, an all-day
  // one by its day alone (review round 1). Mirrors the desktop.
  const when = useCallback(
    (occurrence: { start: string; all_day: boolean }) =>
      (occurrence.all_day ? formatLongDate : formatLongDateTime)(
        new Date(occurrence.start),
        i18n.language,
      ),
    [i18n.language],
  );
  const styles = useThemedStyles(makeStyles);
  const { initial, known, rememberUsed } = useReplyAddress(event.calendar_id);
  const [replyTo, setReplyTo] = useState('');
  const [touched, setTouched] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const live = useRef(true);
  useEffect(() => {
    // Again on a remount: StrictMode runs the cleanup once in development
    // (review round 1). Mirrors the desktop.
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);


  const update = offer === 'update';
  const cancel = offer === 'cancel';
  useLayoutEffect(() => {
    navigation.setOptions({
      title: t(
        cancel
          ? 'dialogs.sendInvitation.cancelTitle'
          : update
            ? 'dialogs.sendInvitation.updateTitle'
            : 'dialogs.sendInvitation.title',
      ),
    });
  }, [navigation, t, update, cancel]);

  // Sent or left: the next send takes this screen's place, else back.
  const leaving = useRef(false);
  const leave = useCallback(() => {
    leaving.current = true;
    if (then) navigation.replace('SendInvitation', { ...then });
    else navigation.goBack();
  }, [navigation, then]);
  // Every other way out offers the next send too: the header button, the
  // swipe, Android's back button, VoiceOver's escape (review round 6), as
  // the carry screen does. The replace itself passes, marked by `leaving`.
  useEffect(() => {
    if (!then) return;
    return navigation.addListener('beforeRemove', (event) => {
      if (leaving.current) return;
      event.preventDefault();
      leave();
    });
  }, [then, navigation, leave]);
  const header = useMemo(
    () => ({
      setOptions: (options: Parameters<typeof navigation.setOptions>[0]) =>
        navigation.setOptions(options),
      goBack: leave,
    }),
    [navigation, leave],
  );
  useCancelHeader(header, 'mobile.cancel', { writing: busy });

  useEffect(() => {
    if (initial != null && !touched) setReplyTo(initial);
  }, [initial, touched]);

  // Who gets a mail of their own: the guests of single changed occurrences,
  // and guests taken off one, named before anything is sent. The plan reads
  // the series as the send will; until it is there, and where it fails, the
  // question stands alone.
  const [plan, setPlan] = useState<MailPlan[]>([]);
  // The plan as it will be, for a press of Send before it is there: the send
  // waits for it. The first press names those guests, the second sends
  // (review round 1). Mirrors the desktop.
  // `null` where it failed: the send plans again (review round 2).
  const planned = useRef<Promise<MailPlan[] | null>>(Promise.resolve([]));
  const named = useRef(false);
  // The series an occurrence's send goes to, read with the plan: the
  // question counts its guests, whom the mail goes to. Mirrors the desktop.
  const [series, setSeries] = useState<CalendarEvent | null>(null);
  const question = occurrence
    ? t(
        to
          ? 'dialogs.sendInvitation.askCancelRemovedOccurrence'
          : 'dialogs.sendInvitation.askCancelOccurrence',
        {
          title: event.title,
          when: when(occurrence.row),
          count: occurrence.row.attendees.length,
        },
      )
    : t(
        cancel
          ? to
            ? 'dialogs.sendInvitation.askCancelRemoved'
            : 'dialogs.sendInvitation.askCancel'
          : update
            ? 'dialogs.sendInvitation.askUpdate'
            : 'dialogs.sendInvitation.ask',
        { title: event.title, count: (to ?? (series ?? event).attendees).length },
      );
  // The question as the screen first said it: one the series' count changed
  // since is said again on the first press, before anything is sent.
  const [askedFirst] = useState(question);
  // A cancellation plans only where gone occurrences add mails of their own.
  const plans = !cancel || (gone?.length ?? 0) > 0;
  useEffect(() => {
    if (!plans) return;
    let current = true;
    const loading = (async () => {
      try {
        const whole = isSeriesOccurrence(event)
          ? await getEventById(seriesIdOf(event), event.calendar_id)
          : event;
        if (whole != null && whole !== event && current && live.current) setSeries(whole);
        return whole == null
          ? null
          : await invitationMailPlan({ event: whole, to, cancel, gone });
      } catch (err) {
        // eslint-disable-next-line no-console
        console.warn('invitation mail plan failed', err);
        return null;
      }
    })();
    planned.current = loading;
    void loading.then((ready) => {
      if (ready != null && current && live.current) setPlan(ready);
    });
    return () => {
      current = false;
    };
  }, [plans, cancel, event, to, gone]);

  // The button a second press goes to, named in the sentence the first
  // says. Mirrors the desktop.
  const sendLabel = t(cancel ? 'dialogs.sendInvitation.sendCancel' : 'dialogs.sendInvitation.send');
  // The further mails, named before anything is sent: guests of single
  // occurrences, and series of their own.
  const ownMails = ownMailsSentence(plan, update, t, when);

  // One mail of several: open it, or skip it. A cancellation among an
  // update's mails (what a cut took) is titled as one (review round 1).
  const askNextMail = useCallback(
    (message: string, cancelling: boolean) =>
      new Promise<boolean>((resolve) => {
        Alert.alert(
          t(
            cancel || cancelling
              ? 'dialogs.sendInvitation.cancelTitle'
              : update
                ? 'dialogs.sendInvitation.updateTitle'
                : 'dialogs.sendInvitation.title',
          ),
          message,
          [
            { text: t('dialogs.sendInvitation.skipMail'), style: 'cancel', onPress: () => resolve(false) },
            { text: t('dialogs.sendInvitation.openMail'), onPress: () => resolve(true) },
          ],
          { cancelable: true, onDismiss: () => resolve(false) },
        );
      }),
    [t, cancel, update],
  );

  const fail = useCallback((message: string) => {
    setError(message);
    AccessibilityInfo.announceForAccessibility(message);
  }, []);

  const send = useCallback(async () => {
    if (busy) return;
    const address = replyTo.trim();
    if (!isMailAddress(address)) {
      fail(t('dialogs.sendInvitation.replyToInvalid'));
      return;
    }
    setError(null);
    setBusy(true);
    try {
      let ready = !plans || named.current ? [] : await planned.current;
      if (!live.current) return;
      // An occurrence stands for its series: the file invites to the whole
      // of it, under the series' UID. A cancellation is made from the row it
      // was offered with: a deleted meeting cannot be read again. Mirrors the
      // desktop.
      // A series is sent as offered: the row a save returned, which the
      // cache may not hold yet (review round 8). An occurrence is read as its
      // series, and never sent as itself (round 6). Mirrors the desktop.
      // The cancellation of one occurrence goes out under its series too: the
      // row it was offered with may be the occurrence. Mirrors the desktop.
      const whole =
        (!cancel || occurrence != null) && isSeriesOccurrence(event)
          ? await getEventById(seriesIdOf(event), event.calendar_id)
          : event;
      if (!live.current) return;
      if (whole == null) {
        fail(t('dialogs.sendInvitation.seriesUnreadable', { title: event.title }));
        return;
      }
      if (ready == null) {
        // The plan failed on open: again, on the series this send reads.
        ready = await invitationMailPlan({ event: whole, to, cancel, gone }).catch(() => []);
        if (!live.current) return;
      }
      const ahead = named.current ? '' : ownMailsSentence(ready, update, t, when);
      // A question that changed since it was first said (the series' count)
      // is said again before anything is sent. Mirrors the desktop.
      const restate = !named.current && question !== askedFirst;
      if (ahead || restate) {
        named.current = true;
        setPlan(ready);
        const sentence = [restate ? question : '', ahead].filter(Boolean).join(' ');
        AccessibilityInfo.announceForAccessibility(
          // "Die Mails nacheinander" only where there are several (review
          // round 3).
          t(ahead && ready.length > 1 ? 'dialogs.sendInvitation.ownMailsFirst' : 'dialogs.sendInvitation.restated', {
            sentence,
            button: sendLabel,
          }),
        );
        return;
      }
      // One mail, or several, handed one after the other: the series' (one
      // per set of changed occurrences its guests are off), then one per
      // changed occurrence to its guests who are no guests of the series,
      // then the cancellations of what a delete or a cut took. The composer
      // answers once it has closed, so the next opens on a free screen.
      const files = await invitationMail({
        event: whole,
        replyTo: address,
        to,
        cancel,
        occurrence,
        gone,
      });
      const sent: {
        recipients: MailPlan['recipients'];
        occurrences: MailPlan['occurrences'];
        cancel?: boolean;
        left_out?: MailPlan['left_out'];
        sent: Exclude<InvitationHanded, 'noMail'>;
      }[] = [];
      for (const [index, file] of files.entries()) {
        // Which mail opens next, in a native alert the screen reader reads
        // whole before anything else opens: the share sheet carries no
        // recipients, the files share a name, and a spoken sentence was cut
        // off by the sheet (review rounds 1 and 2). The user opens it, or
        // skips it.
        if (files.length > 1) {
          const open = await askNextMail(
            t(
              file.cancel === true && !cancel
                ? 'dialogs.sendInvitation.nextMailCancel'
                : 'dialogs.sendInvitation.nextMail',
              {
                n: index + 1,
                total: files.length,
                addressee: mailAddressee(file, t, when),
              },
            ),
            file.cancel === true,
          );
          if (!live.current) return;
          if (!open) {
            sent.push({
              recipients: file.recipients,
              occurrences: file.occurrences,
              cancel: file.cancel,
              left_out: file.left_out,
              sent: 'cancelled',
            });
            continue;
          }
        }
        const handed = await handInvitation(file, whole.title);
        if (!live.current) return;
        if (handed === 'noMail') {
          fail(t('dialogs.sendInvitation.noMail'));
          return;
        }
        sent.push({
          recipients: file.recipients,
          occurrences: file.occurrences,
          cancel: file.cancel,
          left_out: file.left_out,
          sent: handed,
        });
      }
      await rememberUsed(address);
      AccessibilityInfo.announceForAccessibility(
        sentMailsSentence(
          sent,
          // In a cancellation every mail cancels; an update's own mails may.
          (handed, cut) =>
            t((cancel || cut ? HANDED_CANCEL_SENTENCE : HANDED_SENTENCE)[handed]),
          t,
          when,
        ),
      );
      leave();
    } catch (err) {
      if (!live.current) return;
      const code = (err as { code?: string } | null)?.code;
      fail(
        code === 'invitation_no_uid'
          ? t('dialogs.sendInvitation.noUid')
          : code === 'invitation_no_attendees'
            ? t('dialogs.sendInvitation.noAttendees')
            : t(cancel ? 'dialogs.sendInvitation.failedCancel' : 'dialogs.sendInvitation.failed', {
                message: (err as { message?: string } | null)?.message ?? String(err),
              }),
      );
    } finally {
      if (live.current) setBusy(false);
    }
  }, [busy, replyTo, event, fail, leave, rememberUsed, t, to, cancel, occurrence, gone, plans, question, askedFirst, update, when, askNextMail, sendLabel]);

  const offers = useMemo(
    () => replyAddressOffers(known, replyTo).map((address) => ({ id: address, title: address })),
    [known, replyTo],
  );
  const speech = useMemo<SuggestionSpeech>(
    () => ({
      count: (n) => t('dialogs.sendInvitation.knownBelow', { count: n }),
      acceptHint: t('dialogs.sendInvitation.addressHint'),
      applied: (address) => t('dialogs.sendInvitation.addressTaken', { address }),
    }),
    [t],
  );
  const changeReplyTo = useCallback((next: string) => {
    setTouched(true);
    setReplyTo(next);
  }, []);

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      <Text style={styles.heading} accessibilityRole="header">
        {question}
      </Text>
      {goneUnread === true && (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.sendInvitation.goneUnread')}
        </Text>
      )}
      {ownMails.length > 0 && (
        <Text style={styles.hint} accessibilityRole="text">
          {ownMails}
        </Text>
      )}
      <Text style={styles.hint} accessibilityRole="text">
        {t(cancel ? 'dialogs.sendInvitation.howCancel' : 'dialogs.sendInvitation.how')}
      </Text>
      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}
      <View style={styles.field}>
        <Text style={styles.legend} accessibilityElementsHidden importantForAccessibility="no">
          {t('dialogs.sendInvitation.replyTo')}
        </Text>
        <TextInput
          style={styles.input}
          value={replyTo}
          onChangeText={changeReplyTo}
          accessibilityLabel={t('dialogs.sendInvitation.replyTo')}
          keyboardType="email-address"
          textContentType="emailAddress"
          autoComplete="email"
          autoCapitalize="none"
          autoCorrect={false}
          editable={!busy}
          returnKeyType="send"
          onSubmitEditing={() => void send()}
        />
        <TitleSuggestions
          options={offers}
          onAccept={changeReplyTo}
          editable={!busy}
          speech={speech}
        />
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={sendLabel}
        accessibilityState={{ disabled: busy }}
        disabled={busy}
        onPress={() => void send()}
        style={({ pressed }) => [
          styles.button,
          pressed && styles.buttonPressed,
          busy && styles.buttonDisabled,
        ]}
      >
        <Text style={styles.buttonText}>{sendLabel}</Text>
      </Pressable>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={
          offer === 'menu'
            ? t('dialogs.confirm.cancel')
            : cancel
              ? t('dialogs.sendInvitation.skip')
              : t('dialogs.sendInvitation.later')
        }
        accessibilityState={{ disabled: busy }}
        disabled={busy}
        onPress={leave}
        style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
      >
        <Text style={styles.ghostButtonText}>
          {offer === 'menu'
            ? t('dialogs.confirm.cancel')
            : cancel
              ? t('dialogs.sendInvitation.skip')
              : t('dialogs.sendInvitation.later')}
        </Text>
      </Pressable>
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 20, gap: 16 },
    heading: { fontSize: 20, fontWeight: '700', color: c.textPrimary },
    hint: { fontSize: 14, color: c.textSecondary },
    field: { gap: 10 },
    legend: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    input: {
      minHeight: 44,
      borderWidth: 1,
      borderColor: c.border,
      borderRadius: 8,
      paddingHorizontal: 12,
      fontSize: 16,
      color: c.textPrimary,
      backgroundColor: c.surface,
    },
    button: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonPressed: { backgroundColor: c.accentPressed },
    buttonDisabled: { opacity: 0.5 },
    buttonText: { fontSize: 17, fontWeight: '700', color: c.textOnAccent },
    ghostButton: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    ghostPressed: { backgroundColor: c.surfacePressed },
    ghostButtonText: { fontSize: 17, fontWeight: '600', color: c.link },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
