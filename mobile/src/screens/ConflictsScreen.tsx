import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type TextStyle,
  type ViewStyle,
} from 'react-native';

import {
  fieldIds,
  onHostEvent,
  readErrorMessage,
  resolveSyncConflicts,
  say,
  stillOpen,
  syncConflicts,
  writeErrorMessage,
  type ConflictCard,
  type ConflictField,
  type Message,
  type ResolutionChoice,
} from '@aperio/shared';

import { showSaid } from '../a11y/said';
import type { RootStackScreenProps } from '../navigation/types';
import { useThemedStyles, type ThemeColors } from '../theme';

// Sync-conflict resolution (DESIGN §19.3), the desktop's SyncConflictsDialog on the
// phone. A task edited on two devices differs in several fields; each item is ONE card
// with a "resolve all of this item" action, and the values and the buttons of a single
// field stay under it for the rare mixed resolution. What the card says comes from the
// host.
//
// Screen-reader-first (the primary user is BLIND): each card is NOT a single
// accessible node (so its buttons stay separately focusable), and every button's
// label carries the item NAME + (per-field) the field, so a button never reads
// identically to its siblings. Reading order per card: heading → group actions →
// per-field details.

/** Says a message of the host in the reader's language. */
type Say = (message: Message) => string;

export default function ConflictsScreen({ navigation }: RootStackScreenProps<'Conflicts'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const inWords: Say = (message) => say(message, t, i18n.language);
  const [cards, setCards] = useState<ConflictCard[]>([]);
  const count = cards.reduce((sum, card) => sum + card.fields.length, 0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // Why the last decision was not stored. The cards are read again after it, and that
  // they can be says nothing of this.
  const [undecided, setUndecided] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Screen-reader focus after a resolve: RN doesn't move VoiceOver/TalkBack
  // focus when the list shrinks, so without this the cursor strands at the top
  // and the user must swipe all the way back down. We register each group
  // heading's native tag + the intro, then re-park focus on the next surviving
  // item (or the empty-state intro) — the RN twin of the desktop reparkFocus().
  const groupTags = useRef<Record<string, number | null>>({});
  const introTag = useRef<number | null>(null);
  const pendingFocus = useRef<string | 'intro' | null>(null);
  const registerGroupTag = useCallback((key: string, tag: number | null) => {
    groupTags.current[key] = tag;
  }, []);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  const load = useCallback(async () => {
    try {
      setCards(await syncConflicts());
      setError(null);
    } catch (err) {
      showSaid(setError, readErrorMessage(err, t));
    } finally {
      setLoading(false);
    }
  }, [t]);

  // Load on mount, whenever the screen regains focus, and when a round found or
  // settled some while it is open.
  useEffect(() => {
    const unsubscribe = navigation.addListener('focus', () => void load());
    const unlisten = onHostEvent('sync_conflicts', () => void load());
    void load();
    return () => {
      unsubscribe();
      unlisten();
    };
  }, [navigation, load]);

  // Apply a pending SR-focus move AFTER the list re-renders without the resolved
  // items (the target's native tag is registered in the same commit, so it's
  // available here).
  useEffect(() => {
    const pf = pendingFocus.current;
    if (pf == null) return;
    pendingFocus.current = null;
    const tag = pf === 'intro' ? introTag.current : groupTags.current[pf];
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, [cards]);

  /** Decides the fields `ids` of `card`: they leave at once, and come back where the
   *  host could not store the decision. */
  const resolve = async (card: ConflictCard, ids: number[], choice: ResolutionChoice) => {
    if (busy) return;
    setBusy(true);
    setUndecided(null);
    // Focus target: the same item if it still has other fields, else the next
    // remaining item, else the (empty) intro.
    const remaining = stillOpen(cards, ids);
    const next = remaining.find((open) => open.key === card.key) ?? remaining[0];
    pendingFocus.current = next?.key ?? 'intro';
    setCards(remaining);
    try {
      const said = inWords(await resolveSyncConflicts(ids, choice));
      // The empty-state intro (focused above) already announces "no conflicts";
      // only confirm when work remains, so the two don't clobber each other.
      if (remaining.length > 0) announce(said);
    } catch (err) {
      const message = writeErrorMessage(err, t);
      setUndecided(message);
      announce(t('mobile.error', { message }));
      await load();
    } finally {
      setBusy(false);
    }
  };

  return (
    <View style={styles.screen}>
      <Text
        ref={(node) => {
          introTag.current = node ? (findNodeHandle(node) ?? null) : null;
        }}
        style={styles.intro}
        accessibilityRole="text"
        accessibilityLiveRegion="polite"
      >
        {loading
          ? t('mobile.loading')
          : count === 0
            ? t('dialogs.syncConflicts.empty')
            : t('dialogs.syncConflicts.intro', { count })}
      </Text>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}
      {undecided != null && (
        <Text style={styles.error} accessibilityRole="text">
          {undecided}
        </Text>
      )}

      <ScrollView
        accessibilityRole="list"
        accessibilityLabel={t('dialogs.syncConflicts.listLabel')}
        contentContainerStyle={styles.list}
        keyboardShouldPersistTaps="handled"
      >
        {cards.map((card) => (
          <Card
            key={card.key}
            card={card}
            styles={styles}
            t={t}
            inWords={inWords}
            busy={busy}
            onHeadingRef={registerGroupTag}
            onResolve={(ids, choice) => void resolve(card, ids, choice)}
          />
        ))}
      </ScrollView>
    </View>
  );
}

interface CardProps {
  card: ConflictCard;
  styles: ReturnType<typeof makeStyles>;
  t: ReturnType<typeof useTranslation>['t'];
  inWords: Say;
  busy: boolean;
  onHeadingRef: (key: string, tag: number | null) => void;
  onResolve: (ids: number[], choice: ResolutionChoice) => void;
}

function Card({ card, styles, t, inWords, busy, onHeadingRef, onResolve }: CardProps) {
  const kind = inWords(card.kind);
  const name = inWords(card.name);
  const count = card.fields.length;
  const countLabel = t('dialogs.syncConflicts.groupConflictCount', { count });
  // Context folded into every button's accessible name so an SR user knows which
  // item they're acting on without back-arrowing to the heading.
  const context = t('dialogs.syncConflicts.groupActionAriaContext', { kind, name, count });

  return (
    <View style={styles.card} accessibilityRole="none">
      <Text
        ref={(node) => onHeadingRef(card.key, node ? (findNodeHandle(node) ?? null) : null)}
        style={styles.cardName}
        accessibilityRole="header"
        accessibilityLabel={`${kind} ${name}, ${countLabel}`}
      >
        {kind}: {name} ({countLabel})
      </Text>
      <Text style={styles.cardSource} accessibilityRole="text">
        {inWords(card.source)}
      </Text>

      {/* Primary path: resolve ALL of this item's fields the same way. Only for
          multi-field items — a single-field group's buttons would just duplicate
          the field's own keep/take below. */}
      {count > 1 && (
        <View style={styles.actions}>
          <ChoiceButton
            label={t('dialogs.syncConflicts.actionKeepAllLocal')}
            context={context}
            busy={busy}
            style={styles.groupBtn}
            textStyle={styles.groupBtnText}
            pressedStyle={styles.pressed}
            onChoose={() => onResolve(fieldIds(card), 'keep_local')}
          />
          <ChoiceButton
            label={t('dialogs.syncConflicts.actionTakeAllRemote')}
            context={context}
            busy={busy}
            style={styles.groupBtn}
            textStyle={styles.groupBtnText}
            pressedStyle={styles.pressed}
            onChoose={() => onResolve(fieldIds(card), 'take_remote')}
          />
        </View>
      )}

      {/* Per-field detail + escape hatch (rare mixed resolution). */}
      <View style={styles.fields}>
        {card.fields.map((field) => (
          <FieldRow
            key={field.id}
            field={field}
            item={name}
            styles={styles}
            t={t}
            inWords={inWords}
            busy={busy}
            onResolve={(choice) => onResolve([field.id], choice)}
          />
        ))}
      </View>
    </View>
  );
}

interface FieldRowProps {
  field: ConflictField;
  /** What the item is called. */
  item: string;
  styles: ReturnType<typeof makeStyles>;
  t: ReturnType<typeof useTranslation>['t'];
  inWords: Say;
  busy: boolean;
  onResolve: (choice: ResolutionChoice) => void;
}

function FieldRow({ field, item, styles, t, inWords, busy, onResolve }: FieldRowProps) {
  const name = inWords(field.name);
  // Per-field context: item name + THIS field, so a per-field button doesn't
  // read identically to the group action or the sibling fields.
  const context = t('dialogs.syncConflicts.fieldActionAriaContext', { name: item, field: name });
  return (
    <View style={styles.field}>
      <Text style={styles.fieldLabel} accessibilityRole="text">
        {t('dialogs.syncConflicts.fieldLabel', { field: name })}
      </Text>
      <Text style={styles.cardValue} accessibilityRole="text">
        {inWords(field.here)}
      </Text>
      <Text style={styles.cardValue} accessibilityRole="text">
        {inWords(field.there)}
      </Text>
      <View style={styles.actions}>
        <ChoiceButton
          label={t('dialogs.syncConflicts.actionKeepLocal')}
          context={context}
          busy={busy}
          style={styles.actionBtn}
          textStyle={styles.actionText}
          pressedStyle={styles.pressed}
          onChoose={() => onResolve('keep_local')}
        />
        <ChoiceButton
          label={t('dialogs.syncConflicts.actionTakeRemote')}
          context={context}
          busy={busy}
          style={styles.actionBtn}
          textStyle={styles.actionText}
          pressedStyle={styles.pressed}
          onChoose={() => onResolve('take_remote')}
        />
      </View>
    </View>
  );
}

interface ChoiceButtonProps {
  label: string;
  context: string;
  busy: boolean;
  style: ViewStyle;
  textStyle: TextStyle;
  pressedStyle: ViewStyle;
  onChoose: () => void;
}

function ChoiceButton({
  label,
  context,
  busy,
  style,
  textStyle,
  pressedStyle,
  onChoose,
}: ChoiceButtonProps) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled: busy }}
      accessibilityLabel={`${label} — ${context}`}
      disabled={busy}
      onPress={onChoose}
      style={({ pressed }) => [style, pressed && pressedStyle]}
    >
      <Text style={textStyle}>{label}</Text>
    </Pressable>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    intro: { fontSize: 15, color: c.textLabel, padding: 16 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger, paddingHorizontal: 16 },
    list: { gap: 12, padding: 16 },
    card: {
      gap: 4,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    cardName: { fontSize: 17, fontWeight: '700', color: c.textPrimary },
    cardSource: { fontSize: 13, color: c.textSecondary },
    cardValue: { fontSize: 15, color: c.textPrimary },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: 10, marginTop: 8 },
    groupBtn: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.accent,
      backgroundColor: c.surface,
    },
    groupBtnText: { fontSize: 15, fontWeight: '700', color: c.accent },
    fields: {
      gap: 12,
      marginTop: 12,
      paddingTop: 12,
      borderTopWidth: 1,
      borderTopColor: c.border,
    },
    field: { gap: 4 },
    fieldLabel: { fontSize: 15, fontWeight: '600', color: c.textPrimary },
    actionBtn: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.background,
    },
    actionText: { fontSize: 15, fontWeight: '600', color: c.accent },
    pressed: { opacity: 0.7 },
  });
