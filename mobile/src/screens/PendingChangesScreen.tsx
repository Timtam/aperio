import { type ElementRef, useCallback, useEffect, useRef, useState } from 'react';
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
  decidePendingChange,
  discardPendingChange,
  type Message,
  type OpensItem,
  pausePendingChanges,
  type PendingAccountRow,
  type PendingActions,
  type PendingEntry,
  type PendingList,
  readErrorMessage,
  retryPendingChange,
  say,
  writeErrorMessage,
} from '@aperio/shared';

import { sayAfterFocusMoveEverywhere } from '../a11y/said';
import { announceAround, sayWhole } from '../a11y/speechHold';
import { askNative } from '../components/askNative';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import {
  pendingListNow,
  reloadPendingChanges,
  usePendingChanges,
} from '../state/pendingChanges';
import { isReordered, pendingFocusAfter } from '../state/pendingFocus';
import { whenAlertCanShow } from '../state/whenAlertCanShow';
import { useThemedStyles, type ThemeColors } from '../theme';
import { useOpenEditor } from '../state/eventEditors';

// Settings → Pending changes: what has not reached its provider yet, what needs
// your decision, and the last changes that arrived. The phone's twin of the
// desktop's settings page (DESIGN-write-operations.md §9.4.7); the host says what
// there is, what can be done with it and what became of that
// (`host_core::pending_words`).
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
type Sentence = (now: PendingList | null, cameBack: boolean) => string | null;

const entriesOf = (list: PendingList | null): PendingEntry[] =>
  (list?.groups ?? []).flatMap((group) => group.entries);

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
  const { list, error } = usePendingChanges();
  /** What is being done: no second press goes out beside it. */
  const [acting, setActing] = useState<Acting | null>(null);
  const busy = acting != null;

  const introRef = useRef<ElementRef<typeof Text>>(null);
  const names = useRef(new Map<string, ElementRef<typeof Text>>());

  // Read afresh when the screen opens; the watcher at the app's root does the
  // rest (`watchPendingChanges`).
  useEffect(() => {
    void reloadPendingChanges();
  }, []);
  const inWords = (message: Message) => say(message, t, i18n.language);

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
    const after = entriesOf(listNow.current);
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
  const listNow = useRef(list);
  listNow.current = list;
  // The reader's place is lost with each move, even where the entry goes back.
  useEffect(() => {
    const now = entriesOf(list).map((entry) => entry.id);
    if (order.current && isReordered(order.current.before, now)) order.current.moved = true;
  }, [list]);
  // After the commit in which the entry went, or changed its buttons.
  useEffect(() => {
    if (!busy) settle();
  }, [busy, settle]);

  /** Do something, show what is there afterwards, and say how it went: `work`
   *  answers with the sentence, made from that list, and from whether Aperio was
   *  away meanwhile. `null`: the news says it. */
  const act = async (
    entry: PendingEntry,
    action: keyof PendingActions,
    work: () => Promise<Sentence>,
  ) => {
    if (busy) return;
    const { id, can } = entry;
    const title = inWords(entry.title);
    setActing({ id, can, sending: action === 'retry' });
    const pressed = Date.now();
    const before = entriesOf(list).map((one) => one.id);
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
    const said = sentence(pendingListNow(), cameBack);
    const stillThere =
      !gone.current && navigation.isFocused() && Date.now() - pressed < STILL_THERE_MS;
    if (said != null) {
      if (cameBack) void sayWhole(`${title}: ${said}`);
      else if (stillThere) done.current = { before, id, action, say: said };
      else announceAround(`${title}: ${said}`);
    }
    setActing(null);
  };

  const retry = (entry: PendingEntry) => {
    AccessibilityInfo.announceForAccessibility(t('pendingChanges.retrying'));
    void act(entry, 'retry', async () => {
      const after = await retryPendingChange(entry.id);
      // As it stands when it is said: that may be long after the answer.
      return (now, cameBack) => {
        const later = entriesOf(now).find(({ id }) => id === entry.id);
        const isAsBefore = later?.state === after.state;
        // While you were away it may wait for another reason by now, or until another time.
        if (later == null || (isAsBefore && !cameBack)) return inWords(after.said);
        const isOver = later.state !== 'waiting' && later.state !== 'sending';
        // What became of it after that answer, while you were away, is news, which is
        // told next.
        return cameBack && isOver && !isAsBefore ? null : inWords(later.standing);
      };
    });
  };
  const drop = (entry: PendingEntry, action: 'discard' | 'remove') =>
    act(entry, action, async () => {
      const said = inWords(await discardPendingChange(entry.id));
      return () => said;
    });
  const discard = async (entry: PendingEntry, message: Message) => {
    const question = {
      title: t('pendingChanges.discardTitle'),
      message: inWords(message),
      confirm: t('pendingChanges.discard'),
    };
    if (await askNative(question, t('mobile.cancel'), true)) await drop(entry, 'discard');
  };
  const decide = (entry: PendingEntry, mine: boolean) =>
    void act(entry, mine ? 'keep_mine' : 'keep_theirs', async () => {
      const said = inWords(await decidePendingChange(entry.id, mine));
      return () => said;
    });
  const openEditor = useOpenEditor(navigation);
  const open = (item: OpensItem) => {
    if (item.of === 'contact') {
      navigation.navigate('ContactEditor', { contactId: item.id, listId: item.list_id });
    } else if (item.of === 'event') {
      openEditor({ opens: 'row', id: item.id, calendar_id: item.calendar_id });
    } else {
      navigation.navigate('TaskEditor', { taskId: item.id, listId: item.list_id });
    }
  };
  const pause = async ({ account_id: id, name, paused }: PendingAccountRow) => {
    if (busy) return;
    setActing({ id });
    let said: string;
    try {
      await pausePendingChanges(id, !paused);
      said = t(`pendingChanges.account.${paused ? 'resumedNow' : 'pausedNow'}`, { account: name });
    } catch (err) {
      said = t('pendingChanges.failed', { reason: writeErrorMessage(err, t) });
    }
    await reloadPendingChanges();
    setActing(null);
    // The button stays, with its new name, unless nothing of the account is left
    // to show.
    const stays = pendingListNow()?.accounts.some((one) => one.account_id === id);
    if (stays || gone.current || !navigation.isFocused()) {
      AccessibilityInfo.announceForAccessibility(said);
    } else {
      sayAt(introRef.current, said);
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

  const card = (entry: PendingEntry) => {
    const now = acting?.id === entry.id ? acting : null;
    const can = now?.can ?? entry.can;
    const { keep_mine: mine, keep_theirs: theirs, open: item, discard: question } = can;
    const title = inWords(entry.title);
    return (
      <View key={entry.id} style={styles.card}>
        <Text
          ref={(node) => {
            if (node) names.current.set(entry.id, node);
            else names.current.delete(entry.id);
          }}
          style={styles.cardName}
          accessibilityRole="header"
          accessibilityLabel={`${title}, ${inWords(entry.summary)}`}
        >
          {title}
        </Text>
        <Text
          style={styles.kind}
          // The name above says it.
          accessibilityElementsHidden
          importantForAccessibility="no-hide-descendants"
        >
          {inWords(entry.does)}
        </Text>
        <Text style={styles.text}>
          {now?.sending ? t('pendingChanges.retrying') : inWords(entry.standing)}
        </Text>
        {entry.parts.map(inWords).map((part) => (
          <Text key={part} style={styles.text}>
            {part}
          </Text>
        ))}
        {entry.cannot_keep && <Text style={styles.text}>{inWords(entry.cannot_keep)}</Text>}
        <View style={styles.buttons}>
          {can.retry && button(t('pendingChanges.retry'), title, () => retry(entry))}
          {mine && button(inWords(mine), title, () => decide(entry, true))}
          {theirs && button(inWords(theirs), title, () => decide(entry, false))}
          {item && button(t(`pendingChanges.open.${item.of}`), title, () => open(item))}
          {question &&
            button(t('pendingChanges.discard'), title, () => void discard(entry, question))}
          {can.remove &&
            button(t('pendingChanges.remove'), title, () => void drop(entry, 'remove'))}
        </View>
      </View>
    );
  };

  return (
    <ScrollView style={styles.screen} contentContainerStyle={styles.content}>
      <Text ref={introRef} style={styles.text}>
        {list != null && list.groups.length === 0
          ? `${t('pendingChanges.empty')} ${t('pendingChanges.intro')}`
          : t('pendingChanges.intro')}
      </Text>
      {error != null && (
        <Text style={styles.error} accessibilityLiveRegion="polite">
          {t('pendingChanges.loadError', { reason: readErrorMessage(error, t) })}
        </Text>
      )}
      {list == null && error == null && (
        <Text style={styles.text}>{t('pendingChanges.loading')}</Text>
      )}
      {list?.groups.map((group) => (
        <View key={group.account_id} style={styles.group}>
          <Text style={styles.groupName} accessibilityRole="header">
            {group.name}
          </Text>
          {group.entries.map(card)}
        </View>
      ))}
      {list != null && list.accounts.length > 0 && (
        <View style={styles.group}>
          <Text style={styles.groupName} accessibilityRole="header">
            {t('pendingChanges.account.heading')}
          </Text>
          {list.accounts.map((account) => {
            const { account_id, name, paused, state } = account;
            const press = paused ? 'pendingChanges.account.resume' : 'pendingChanges.account.pause';
            return (
              <View key={account_id} style={styles.card}>
                <Text style={styles.text}>{state ? `${name}: ${inWords(state)}` : name}</Text>
                <View style={styles.buttons}>
                  {button(t(press, { account: name }), null, () => void pause(account))}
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
