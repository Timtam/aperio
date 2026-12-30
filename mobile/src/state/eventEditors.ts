// The editors of events that are open. One is read before its screen comes: what has to be
// asked first is asked over the screen you are on, and why there is none is said there. A
// route keeps what is to be opened, for a screen that comes back with the navigation a launch
// restores.

import type { NativeStackNavigationProp } from '@react-navigation/native-stack';
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Alert } from 'react-native';

import {
  filledNote,
  openEvent,
  type EventToOpen,
  type Filled,
  type OpenEditor,
  type Opens,
} from '@aperio/shared';

import { newTapToken } from '../navigation/routeTokens';
import type { RootStackParamList } from '../navigation/types';
import { beginQuestions } from './askQuestion';
import { whenAlertCanShow } from './whenAlertCanShow';

/** What the route of an event's editor holds. */
export interface EventEditorParams {
  open: EventToOpen;
  /** Its route's own, so that no other one takes the place of an editor that is up. */
  token: string;
  /** What there is to say of the file an event is from. */
  importNote?: string | null;
  /** The list it is from, which is told once it is created (`importProgress`). */
  importedFrom?: { list: string; index: number };
}

/** What is known of an event besides what is opened. */
type More = Pick<EventEditorParams, 'importNote' | 'importedFrom'>;
type Words = { t: (key: string, vars?: Record<string, unknown>) => string; language: string };

const opened = new Map<string, OpenEditor>();

const NOTHING_ASKED = { ask: async () => null, done: () => {} };

/** `open` for the same editor once more: how much of its series is meant was said by now. */
function again(open: EventToOpen, editor: OpenEditor): EventToOpen {
  if (open.opens !== 'row' || !('form' in editor)) return open;
  const { form, given } = editor.form.read();
  const isAsked = given.on.opens === 'stored' && given.on.is_scope_asked;
  return isAsked ? { ...open, scope: form.scope } : open;
}

/** Read the editor for `open`, and what its screen is opened with, or why there is none.
 *  `null` where you did not say how much of a series you mean, or are asked something else. */
export async function readEditor(
  open: EventToOpen,
  { t, language }: Words,
  more: More = {},
): Promise<{ params: EventEditorParams; editor: OpenEditor } | { why: string } | null> {
  const asks = open.opens === 'row' && !open.is_to_look_at;
  const asker = asks ? beginQuestions(t, language) : NOTHING_ASKED;
  if (asker === null) return null;
  const opens = await openEvent(open, t, language, asker);
  if (opens === null || 'why' in opens) return opens;
  const token = newTapToken();
  const { editor } = opens;
  opened.set(token, editor);
  return { params: { ...more, open: again(open, editor), token }, editor };
}

/** Say why there is no editor for `open`. */
export async function tellWhyNot(open: EventToOpen, why: string, t: Words['t']): Promise<void> {
  await whenAlertCanShow();
  Alert.alert(editorTitle(open, t), why, [{ text: t('dialogs.close'), style: 'cancel' }]);
}

/** A second tap opens nothing while the first is read. */
let isOpening = false;

/** Open the editor for `open` with `go`, or say why there is none. Answers the note its form
 *  opened with, `false` where no editor did. */
export async function openEventEditor(
  open: EventToOpen,
  words: Words,
  go: (params: EventEditorParams) => void,
  more?: More,
): Promise<Filled> {
  if (isOpening) return false;
  isOpening = true;
  try {
    const read = await readEditor(open, words, more);
    if (read === null) return false;
    if ('why' in read) {
      await tellWhyNot(open, read.why, words.t);
      return false;
    }
    go(read.params);
    return filledNote(read.editor);
  } finally {
    isOpening = false;
  }
}

/** The same over the screen of `navigation`. */
export function useOpenEditor(
  navigation: Pick<NativeStackNavigationProp<RootStackParamList>, 'navigate'>,
): (open: EventToOpen, more?: More) => void {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useCallback(
    (open, more) => {
      const go = (params: EventEditorParams) => navigation.navigate('EventEditor', params);
      void openEventEditor(open, { t, language }, go, more);
    },
    [navigation, t, language],
  );
}

/** What a screen is called before its editor is there. */
export const editorTitle = (open: EventToOpen, t: Words['t']): string =>
  t(open.opens === 'row' ? 'dialogs.event.editTitle' : 'dialogs.event.newTitle');

/** The editor of a route, or why there is none; `null` until that is known. One that is not
 *  open any more is read again. It asks nothing: its form does. */
export function useOpenedEditor({ open, token }: EventEditorParams): Opens | null {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const [opens, setOpens] = useState<Opens | null>(() => {
    const editor = opened.get(token);
    return editor ? { editor } : null;
  });
  // The screen has it from here on.
  useEffect(() => void opened.delete(token), [token]);
  const isMissing = opens === null;
  useEffect(() => {
    if (!isMissing) return;
    let isCurrent = true;
    const quietly = open.opens === 'row' ? { ...open, is_to_look_at: true } : open;
    void openEvent(quietly, t, language, NOTHING_ASKED).then((found) => {
      if (isCurrent && found !== null) setOpens(found);
    });
    return () => {
      isCurrent = false;
    };
  }, [isMissing, open, t, language]);
  return opens;
}
