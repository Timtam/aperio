import { type ElementRef, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
} from 'react-native';

import {
  accountOfChange,
  decidedSentence,
  discardedSentence,
  parseDayKey,
  pendingAccountState,
  pendingActions,
  pendingCannotKeep,
  pendingChoices,
  pendingDiscardMessage,
  pendingGroups,
  pendingKind,
  pendingParts,
  pendingStateText,
  pendingSubject,
  pendingSummary,
  pendingTitle,
  readErrorMessage,
  retriedSentence,
  standsNowSentence,
  writeErrorMessage,
  type PendingAccount,
  type PendingActions,
  type PendingChange,
  type PendingChanges,
  type PendingWords,
  type PriorityScale,
} from '@aperio/shared';

import { sayAfterFocusMoveEverywhere } from '../a11y/said';
import { announceAround, sayWhole } from '../a11y/speechHold';
import { listAccounts, type Account } from '../api/accounts';
import { listCalendars, type Calendar } from '../api/calendar';
import { listContactLists, type ContactList } from '../api/contacts';
import {
  decidePendingChange,
  discardPendingChange,
  pausePendingChanges,
  retryPendingChange,
} from '../api/pendingChanges';
import { askNative } from '../components/askNative';
import { useCancelHeader } from '../components/useCancelHeader';
import { formatLongDate, formatMoment } from '../intl/dateFormat';
import type { RootStackScreenProps } from '../navigation/types';
import {
  pendingListNow,
  reloadPendingChanges,
  usePendingChanges,
} from '../state/pendingChanges';
import { isReordered, pendingFocusAfter } from '../state/pendingFocus';
import { priorityScaleFor, readTaskBehaviour } from '../state/taskBehaviour';
import { useTaskStore } from '../state/taskStoreContext';
import { whenAlertCanShow } from '../state/whenAlertCanShow';
import { useThemedStyles, type ThemeColors } from '../theme';

// Settings → Pending changes: what has not reached its provider yet, what needs
// your decision, and the last changes that arrived. The phone's twin of the
// desktop's settings page (DESIGN-write-operations.md §9.4.7); the rules are the
// core's, the words are shared (shared/pendingChanges.ts).
//
// Screen-reader-first: each entry is a card headed by the title of its item, what
// the change does, where it stands and when it goes, so the headings alone tell
// the whole list. The buttons name the item again. The list follows the changes by
// itself; after a button did something, the focus goes to what is there now, and
// only then the sentence is said.

/** How long after the press the reader is taken to still stand on the button.
 *  Later only the sentence is said, and it names the item: moving the focus would
 *  pull the reader away from where it is by then. */
const STILL_THERE_MS = 3000;

/** What is being done, and with which entry or account. */
interface Acting {
  id: string;
  /** What the entry offered when its button was pressed. The button stays until
   *  that is over, also where the change is on its way meanwhile and offers less:
   *  the reader stands on it. */
  can?: PendingActions;
  /** It is being sent. */
  sending?: boolean;
}

/** What an action says, from the list as read afterwards and whether Aperio was
 *  away meanwhile; `null` where the news says it. */
type Sentence = (now: PendingChanges | null, cameBack: boolean) => string | null;

/** The list as a sheet of its own (see its place in `App.tsx`). */
export function PendingChangesSheet(props: RootStackScreenProps<'PendingChangesSheet'>) {
  useCancelHeader(props.navigation, 'dialogs.close');
  return <PendingChangesScreen {...props} />;
}

export default function PendingChangesScreen({
  navigation,
}: RootStackScreenProps<'PendingChanges' | 'PendingChangesSheet'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { colorLabels, sectionsByList, taskLists } = useTaskStore();
  const { list, error } = usePendingChanges();
  /** `null` until they are read: the groups are named by them. */
  const [accounts, setAccounts] = useState<Account[] | null>(null);
  const [accountsError, setAccountsError] = useState<unknown>(null);
  /** Where a moved event comes from and goes. */
  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [books, setBooks] = useState<ContactList[]>([]);
  const [scale, setScale] = useState<PriorityScale>('three');
  /** What is being done: no second press goes out beside it. */
  const [acting, setActing] = useState<Acting | null>(null);
  const busy = acting != null;

  const introRef = useRef<ElementRef<typeof Text>>(null);
  const names = useRef(new Map<string, ElementRef<typeof Text>>());

  // Read afresh when the screen opens; the watcher at the app's root does the
  // rest (`watchPendingChanges`).
  useEffect(() => {
    void reloadPendingChanges();
    readTaskBehaviour()
      .then(({ twoLevelPriority }) => setScale(priorityScaleFor(twoLevelPriority)))
      .catch((err) => console.warn('reading the priority setting failed', err));
  }, []);
  useEffect(() => {
    let left = false;
    listAccounts(i18n.language)
      .then((known) => {
        if (left) return;
        setAccounts(known);
        setAccountsError(null);
      })
      .catch((err) => {
        console.warn('listing the accounts failed', err);
        if (!left) setAccountsError(err);
      });
    listCalendars()
      .then((known) => {
        if (!left) setCalendars(known);
      })
      .catch((err) => console.warn('listing the calendars failed', err));
    listContactLists()
      .then((known) => {
        if (!left) setBooks(known);
      })
      .catch((err) => console.warn('listing the address books failed', err));
    return () => {
      left = true;
    };
  }, [i18n.language, list]);

  const words = useMemo<PendingWords>(
    () => ({
      t,
      language: i18n.language,
      moment: (ms) => formatMoment(new Date(ms), i18n.language),
      day: (key) => {
        const day = parseDayKey(key);
        return day ? formatLongDate(day, i18n.language) : key;
      },
      scale,
      names: {
        list: (id) => taskLists.find((list) => list.id === id)?.name,
        calendar: (id) => calendars.find((calendar) => calendar.id === id)?.name,
        book: (id) => books.find((book) => book.id === id)?.name,
        section: (id) =>
          Object.values(sectionsByList)
            .flat()
            .find((section) => section.id === id)?.name,
        colour: (id) => colorLabels.find((label) => label.id === id)?.name,
      },
    }),
    [books, calendars, colorLabels, i18n.language, scale, sectionsByList, t, taskLists],
  );

  const groups = useMemo(
    () => (list && accounts ? pendingGroups(list, accounts) : []),
    [accounts, list],
  );
  const nameOf = (id: string) =>
    accounts?.find((account) => account.id === id)?.display_name ??
    list?.changes.find((change) => change.account_id === id)?.account_name ??
    id;

  // What was done last, until the list that shows it is there: the entries as
  // they stood, the one it was done with, and what to say then.
  const done = useRef<{
    before: string[];
    id: string;
    action: keyof PendingActions;
    say: string;
  } | null>(null);
  /** The entries as they stood when a button was pressed, and whether one of
   *  them changed its place since. */
  const order = useRef<{ before: string[]; moved: boolean } | null>(null);
  const stopSaying = useRef<() => void>(() => {});
  const gone = useRef(false);
  useEffect(() => {
    gone.current = false;
    return () => {
      gone.current = true;
      stopSaying.current();
    };
  }, []);
  /** Move the reader onto `target` and say `text` there; only say it where there
   *  is nothing to move to. */
  const sayAt = useCallback((target: ElementRef<typeof Text> | null | undefined, text: string) => {
    const tag = target ? findNodeHandle(target) : null;
    if (tag == null) {
      AccessibilityInfo.announceForAccessibility(text);
      return;
    }
    AccessibilityInfo.setAccessibilityFocus(tag);
    stopSaying.current();
    stopSaying.current = sayAfterFocusMoveEverywhere(text);
  }, []);
  const settle = useCallback(() => {
    const last = done.current;
    done.current = null;
    if (last == null) return;
    const after = groupsNow.current.flatMap((group) => group.items);
    const moved = order.current?.moved ?? false;
    const focus = pendingFocusAfter(last.before, after, last.id, last.action, moved);
    const target =
      focus.to === 'entry'
        ? names.current.get(focus.id)
        : focus.to === 'start'
          ? introRef.current
          : null;
    sayAt(target, last.say);
  }, [sayAt]);
  const groupsNow = useRef(groups);
  groupsNow.current = groups;
  // The reader's place is lost with each move, even where the entry goes back.
  useEffect(() => {
    const now = groups.flatMap((group) => group.items.map((change) => change.id));
    if (order.current && isReordered(order.current.before, now)) order.current.moved = true;
  }, [groups]);
  // After the commit in which the entry went, or changed its buttons.
  useEffect(() => {
    if (!busy) settle();
  }, [busy, settle]);

  /** Do something, show what is there afterwards, and say how it went: `work`
   *  answers with the sentence, made from that list, and from whether Aperio was
   *  away meanwhile. `null`: the news says it. */
  const act = async (
    change: PendingChange,
    action: keyof PendingActions,
    work: () => Promise<Sentence>,
  ) => {
    if (busy) return;
    const { id } = change;
    const title = pendingTitle(change, words);
    setActing({ id, can: pendingActions(change), sending: action === 'retry' });
    const pressed = Date.now();
    const before = groups.flatMap((group) => group.items.map((change) => change.id));
    order.current = { before, moved: false };
    let sentence: Sentence;
    try {
      sentence = await work();
    } catch (err) {
      sentence = () => t('pendingChanges.failed', { reason: writeErrorMessage(err, t) });
    }
    await reloadPendingChanges();
    // Said only where you hear it, and never over the lock: the core takes the
    // outcome as told, so nothing says it again.
    const cameBack = await whenAlertCanShow();
    const say = sentence(pendingListNow(), cameBack);
    const stillThere =
      !gone.current && navigation.isFocused() && Date.now() - pressed < STILL_THERE_MS;
    if (say != null) {
      if (cameBack) void sayWhole(`${title}: ${say}`);
      else if (stillThere) done.current = { before, id, action, say };
      else announceAround(`${title}: ${say}`);
    }
    setActing(null);
  };

  const retry = (change: PendingChange) => {
    AccessibilityInfo.announceForAccessibility(t('pendingChanges.retrying'));
    void act(change, 'retry', async () => {
      const after = await retryPendingChange(change.id);
      // As it stands when it is said: that may be long after the answer.
      return (now, cameBack) => {
        const later = now?.changes.find(({ id }) => id === change.id) ?? after;
        const isOver = later?.state !== 'waiting' && later?.state !== 'sending';
        // What became of it while you were away is news, which is told next.
        if (cameBack && isOver && later?.state !== after?.state) return null;
        return retriedSentence(later, words);
      };
    });
  };
  const drop = (change: PendingChange, action: 'discard' | 'remove') =>
    act(change, action, async () => {
      const dropped = await discardPendingChange(change.id);
      return (now) => {
        if (!dropped) return standsNowSentence(change.id, now, words);
        return action === 'remove'
          ? t('pendingChanges.removed')
          : discardedSentence(change, now, words);
      };
    });
  const discard = async (change: PendingChange) => {
    const question = {
      title: t('pendingChanges.discardTitle'),
      message: pendingDiscardMessage(change, words),
      confirm: t('pendingChanges.discard'),
    };
    if (await askNative(question, t('mobile.cancel'), true)) await drop(change, 'discard');
  };
  const decide = (change: PendingChange, mine: boolean) =>
    void act(change, 'decide', async () => {
      const decided = await decidePendingChange(change.id, mine);
      return (now) =>
        decided
          ? decidedSentence(change, mine, now, words)
          : standsNowSentence(change.id, now, words);
    });
  const open = (change: PendingChange) => {
    const { item_id: id, list_id: listId } = change;
    if (pendingSubject(change) === 'contact') {
      navigation.navigate('ContactEditor', { contactId: id, listId });
    } else if (pendingSubject(change) === 'event') {
      navigation.navigate('EventEditor', { eventId: id, calendarId: listId });
    } else {
      navigation.navigate('TaskEditor', { taskId: id, listId });
    }
  };
  const pause = async (account: PendingAccount, name: string) => {
    if (busy) return;
    setActing({ id: account.account_id });
    let say: string;
    try {
      await pausePendingChanges(account.account_id, !account.paused);
      const said = account.paused ? 'resumedNow' : 'pausedNow';
      say = t(`pendingChanges.account.${said}`, { account: name });
    } catch (err) {
      say = t('pendingChanges.failed', { reason: writeErrorMessage(err, t) });
    }
    await reloadPendingChanges();
    setActing(null);
    // The button stays, with its new name, unless nothing of the account is left
    // to show.
    const stays = pendingListNow()?.accounts.some((one) => one.account_id === account.account_id);
    if (stays || gone.current || !navigation.isFocused()) {
      AccessibilityInfo.announceForAccessibility(say);
    } else {
      sayAt(introRef.current, say);
    }
  };

  /** `of`: the item or account it is about, for a name that says so. */
  const button = (label: string, of: string | null, onPress: () => void) => (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled: busy }}
      accessibilityLabel={of ? `${label}: ${of}` : label}
      onPress={() => {
        if (!busy) onPress();
      }}
      style={({ pressed }) => [
        styles.button,
        pressed && !busy && styles.pressed,
        busy && styles.disabled,
      ]}
    >
      <Text style={styles.buttonText}>{label}</Text>
    </Pressable>
  );

  const card = (change: PendingChange) => {
    const now = acting?.id === change.id ? acting : null;
    const can = now?.can ?? pendingActions(change);
    const account = accountOfChange(list, change);
    const summary = pendingSummary(change, account, words);
    const cannotKeep = pendingCannotKeep(change, words);
    const choices = pendingChoices(change, t);
    const title = pendingTitle(change, words);
    return (
      <View key={change.id} style={styles.card}>
        <Text
          ref={(node) => {
            if (node) names.current.set(change.id, node);
            else names.current.delete(change.id);
          }}
          style={styles.cardName}
          accessibilityRole="header"
          accessibilityLabel={`${title}, ${summary}`}
        >
          {title}
        </Text>
        <Text
          style={styles.kind}
          // The name above says it.
          accessibilityElementsHidden
          importantForAccessibility="no-hide-descendants"
        >
          {pendingKind(change, t)}
        </Text>
        <Text style={styles.text}>
          {now?.sending
            ? t('pendingChanges.retrying')
            : pendingStateText(change, account, words)}
        </Text>
        {pendingParts(change, words).map((part) => (
          <Text key={part} style={styles.text}>
            {part}
          </Text>
        ))}
        {cannotKeep && <Text style={styles.text}>{cannotKeep}</Text>}
        <View style={styles.buttons}>
          {can.retry && button(t('pendingChanges.retry'), title, () => retry(change))}
          {can.keepMine && button(choices.mine, title, () => decide(change, true))}
          {can.decide && button(choices.theirs, title, () => decide(change, false))}
          {can.open &&
            button(t(`pendingChanges.open.${pendingSubject(change)}`), title, () => open(change))}
          {can.discard && button(t('pendingChanges.discard'), title, () => void discard(change))}
          {can.remove &&
            button(t('pendingChanges.remove'), title, () => void drop(change, 'remove'))}
        </View>
      </View>
    );
  };

  const failed = error ?? accountsError;
  return (
    <ScrollView style={styles.screen} contentContainerStyle={styles.content}>
      <Text ref={introRef} style={styles.text}>
        {list != null && list.changes.length === 0
          ? `${t('pendingChanges.empty')} ${t('pendingChanges.intro')}`
          : t('pendingChanges.intro')}
      </Text>
      {failed != null && (
        <Text style={styles.error} accessibilityLiveRegion="polite">
          {t('pendingChanges.loadError', { reason: readErrorMessage(failed, t) })}
        </Text>
      )}
      {(list == null || accounts == null) && failed == null && (
        <Text style={styles.text}>{t('pendingChanges.loading')}</Text>
      )}
      {groups.map((group) => (
        <View key={group.id} style={styles.group}>
          <Text style={styles.groupName} accessibilityRole="header">
            {group.label}
          </Text>
          {group.items.map(card)}
        </View>
      ))}
      {list != null && accounts != null && list.accounts.length > 0 && (
        <View style={styles.group}>
          <Text style={styles.groupName} accessibilityRole="header">
            {t('pendingChanges.account.heading')}
          </Text>
          {list.accounts.map((account) => {
            const name = nameOf(account.account_id);
            const state = pendingAccountState(account, words);
            const label = account.paused
              ? 'pendingChanges.account.resume'
              : 'pendingChanges.account.pause';
            return (
              <View key={account.account_id} style={styles.card}>
                <Text style={styles.text}>{state ? `${name}: ${state}` : name}</Text>
                <View style={styles.buttons}>
                  {button(t(label, { account: name }), null, () => void pause(account, name))}
                </View>
              </View>
            );
          })}
        </View>
      )}
    </ScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { gap: 16, padding: 16 },
    text: { fontSize: 15, color: c.textPrimary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    group: { gap: 12 },
    groupName: { fontSize: 18, fontWeight: '700', color: c.textPrimary },
    card: {
      gap: 6,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    cardName: { fontSize: 17, fontWeight: '700', color: c.textPrimary },
    kind: { fontSize: 14, color: c.textSecondary },
    buttons: { flexDirection: 'row', flexWrap: 'wrap', gap: 10, marginTop: 6 },
    button: {
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.background,
    },
    buttonText: { fontSize: 15, fontWeight: '600', color: c.accent },
    pressed: { opacity: 0.7 },
    disabled: { opacity: 0.5 },
  });
