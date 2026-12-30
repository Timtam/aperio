import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { CameIn, OpenedFile } from '@aperio/shared';

import i18n from '../i18n';
import { inFile } from '@aperio/shared/testing/fileImport';

/**
 * What a calendar file opens on the phone (DESIGN-file-import.md, I5), run
 * here because the phone has no test runner: one appointment in the editor,
 * several in the list, a notice for a file that failed or held nothing; and
 * how the editor tells the list which rows it created.
 *
 * Loaded through paths the type checker does not follow: the desktop's tsc
 * must not pull the phone's module graph in (CI has no mobile packages).
 */
const FLOW_MODULE = '../../mobile/src/state/fileImportFlow';
const PROGRESS_MODULE = '../../mobile/src/state/importProgress';
const ROUTES_MODULE = '../../mobile/src/navigation/routeTokens';

const h = vi.hoisted(() => ({ alert: vi.fn(), openEventEditor: vi.fn() }));
vi.mock('react-native', () => ({ Alert: { alert: h.alert } }));
vi.mock('../../mobile/src/state/eventEditors', () => ({ openEventEditor: h.openEventEditor }));

type Translate = (key: string, values?: Record<string, unknown>) => string;

interface Flow {
  showFile: (
    file: OpenedFile,
    words: { t: Translate; language: string },
    open: (screen: string, params: object) => void,
  ) => Promise<void>;
  pathOfPicked: (uri: string) => string;
  incomingFileOfUrl: (url: string) => { path: string; name: string } | null;
}

interface Progress {
  markImportedFromEditor: (token: string, index: number, came: CameIn) => void;
  onImportedFromEditor: (
    token: string,
    listener: (index: number, came: CameIn) => void,
  ) => () => void;
  newImportToken: () => string;
}

const flow = async () => (await import(/* @vite-ignore */ FLOW_MODULE)) as Flow;
const progress = async () => (await import(/* @vite-ignore */ PROGRESS_MODULE)) as Progress;

const t: Translate = (key, values) => i18n.t(key, values);

const WORDS = { t, language: 'de' };

beforeEach(() => {
  h.alert.mockClear();
  h.openEventEditor.mockReset();
});

describe('showFile', () => {
  const show = async (file: Partial<OpenedFile>) => {
    const { showFile } = await flow();
    const open = vi.fn();
    await showFile({ events: [], said: '', inVain: false, ...file }, WORDS, open);
    return open;
  };
  const [chor, yoga] = [inFile('Chorprobe'), inFile('Yoga')];

  it('opens one appointment in the editor, with what there is to say of the file', async () => {
    const open = await show({ events: [chor], said: 'Eine Aufgabe bleibt draußen.' });
    const [toOpen, words, go, more] = h.openEventEditor.mock.calls[0];
    expect([toOpen, words]).toEqual([{ opens: 'file', item: chor.event }, WORDS]);
    expect(more).toEqual({ importNote: 'Eine Aufgabe bleibt draußen.' });
    go({ token: 'one' });
    expect(open).toHaveBeenCalledWith('EventEditor', { token: 'one' });
    expect(h.alert).not.toHaveBeenCalled();
    await show({ events: [chor] });
    expect(h.openEventEditor.mock.lastCall?.[3]).toEqual({ importNote: null });
  });

  it('opens several in the list, which asks for the calendar itself', async () => {
    const open = await show({ events: [chor, yoga], said: 'Zwei Termine.' });
    const file = { events: [chor, yoga], said: 'Zwei Termine.', inVain: false };
    expect(open.mock.calls).toEqual([['FileImport', { file, token: expect.any(String) }]]);
    expect(h.openEventEditor).not.toHaveBeenCalled();
  });

  it('says what there is to say of a file without one', async () => {
    const open = await show({ said: 'Kein Termin.', inVain: true });
    expect(open).not.toHaveBeenCalled();
    expect(h.alert.mock.calls[0].slice(0, 2)).toEqual([t('fileImport.dialogTitle'), 'Kein Termin.']);
  });
});

describe('pathOfPicked', () => {
  it('turns a picked file URI into the path the plugin reads', async () => {
    const { pathOfPicked } = await flow();
    expect(pathOfPicked('file:///data/cache/Mein%20Export.ics')).toBe('/data/cache/Mein Export.ics');
    expect(pathOfPicked('/already/a/path.ics')).toBe('/already/a/path.ics');
  });
});

describe('incomingFileOfUrl', () => {
  it('takes a file an "Open in" handed over, and nothing else', async () => {
    const { incomingFileOfUrl } = await flow();
    expect(
      incomingFileOfUrl('file:///private/var/mobile/Containers/Data/Inbox/Jour%20fixe.ics'),
    ).toEqual({
      path: '/private/var/mobile/Containers/Data/Inbox/Jour fixe.ics',
      name: 'Jour fixe.ics',
    });
    // The OAuth callback comes the same way, and is no file.
    expect(incomingFileOfUrl('aperio://oauth-callback?code=1')).toBeNull();
    expect(incomingFileOfUrl('file:///')).toBeNull();
  });
});

describe('the route of an editor', () => {
  // Review round 10 of #324: a row the day-start review opens gets a route of
  // its own, as a tapped reminder does, so it never lands in an editor that
  // is already up.
  it('is one of its own for every tap', async () => {
    const { newTapToken, taskEditorRouteId, eventEditorRouteId } = (await import(
      /* @vite-ignore */ ROUTES_MODULE
    )) as {
      newTapToken: () => string;
      eventEditorRouteId: (route: { params: { token: string } }) => string;
      taskEditorRouteId: (route: { params: Record<string, unknown> }) => string | undefined;
    };
    const first = newTapToken();
    const second = newTapToken();
    expect(second).not.toBe(first);
    expect(taskEditorRouteId({ params: { taskId: 't1', listId: 'l', tapToken: first } })).toBe(
      first,
    );
    expect(taskEditorRouteId({ params: { taskId: 't1', listId: 'l' } })).toBeUndefined();
    expect(eventEditorRouteId({ params: { token: first } })).toBe(first);
  });
});

describe('importProgress', () => {
  it('tells the list behind a token which rows the editor created, until it stops listening', async () => {
    const { markImportedFromEditor, onImportedFromEditor, newImportToken } = await progress();
    const token = newImportToken();
    const other = newImportToken();
    expect(other).not.toBe(token);
    const heard: unknown[] = [];
    const stop = onImportedFromEditor(token, (...it) => heard.push(it));
    markImportedFromEditor(token, 2, 'in_part');
    markImportedFromEditor(other, 5, 'whole');
    stop();
    markImportedFromEditor(token, 3, 'whole');
    expect(heard).toEqual([[2, 'in_part']]);
  });
});
