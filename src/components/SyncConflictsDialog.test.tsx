import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  type ConflictCard,
  fieldIds,
  hostTold,
  installHost,
  type Message,
  stillOpen,
} from '@aperio/shared';

import { hostThat } from '@aperio/shared/testing/host';

/**
 * What two devices changed at once: a card for each item, in the host's words. A
 * decision takes its fields off the card at once; where it could not be stored,
 * that is said and the card is read again.
 */

const announce = vi.hoisted(() => vi.fn());
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

import { SyncConflictsDialog } from './SyncConflictsDialog';

const words = (text: string): Message => [{ words: text }];
const field = (id: number, name: string, here: string, there: string) => ({
  id,
  name: words(name),
  here: words(`Dieses Gerät: ${here}`),
  there: words(`Anderes Gerät: ${there}`),
});
const TASK: ConflictCard = {
  key: 'task:t-1',
  kind: words('Aufgabe'),
  name: words('Bericht'),
  source: words('Andere Version vom 24. Juni 2026 (Gerät abc)'),
  fields: [field(1, 'Titel', 'Bericht', 'Der Bericht'), field(2, 'Priorität', 'hoch', 'mittel')],
};
const LIST: ConflictCard = {
  key: 'task_list:L1',
  kind: words('Aufgabenliste'),
  name: words('Arbeit'),
  source: words('Andere Version vom 25. Juni 2026 (Gerät abc)'),
  fields: [field(3, 'Farbe', 'rot', 'blau')],
};

/** What the host still has to decide, and what it was told. */
let open: ConflictCard[];
const decided = vi.fn<[number[], string], void>();
let before: ReturnType<typeof installHost>;

beforeEach(() => {
  open = [TASK, LIST];
  announce.mockReset();
  decided.mockReset();
  before = installHost(
    hostThat({
      sync_conflicts: () => open,
      resolve_sync_conflicts: ({ ids, choice }) => {
        decided(ids, choice);
        open = stillOpen(open, ids);
        const slots = { count: ids.length };
        return [{ key: 'dialogs.syncConflicts.resolved', slots }];
      },
    }),
  );
});
afterEach(() => {
  installHost(before);
});

/** Open, with its conflicts read and told. */
async function shown() {
  render(<SyncConflictsDialog isOpen onClose={() => {}} />);
  await waitFor(() => expect(announce).toHaveBeenCalled());
  announce.mockReset();
}
const press = (name: string | RegExp) =>
  act(async () => {
    fireEvent.click(screen.getByRole('button', { name }));
  });
const names = () =>
  screen.queryAllByRole('group').map((group) => {
    const by = group.getAttribute('aria-labelledby')!.split(' ');
    return by.map((id) => document.getElementById(id)!.textContent).join(' ');
  });

describe('SyncConflictsDialog', () => {
  it('names each field with both versions', async () => {
    render(<SyncConflictsDialog isOpen onClose={() => {}} />);
    await waitFor(() =>
      expect(announce).toHaveBeenCalledWith(expect.stringMatching(/^3 Felder sind/)),
    );
    expect(names()).toEqual([
      'AufgabeBericht2 Konflikte',
      'Feld: Titel Dieses Gerät: Bericht Anderes Gerät: Der Bericht',
      'Feld: Priorität Dieses Gerät: hoch Anderes Gerät: mittel',
      'AufgabenlisteArbeit1 Konflikt',
      'Feld: Farbe Dieses Gerät: rot Anderes Gerät: blau',
    ]);
  });

  it('decides a card as a whole', async () => {
    await shown();
    await press('Alle anderen Versionen nehmen — Aufgabe Bericht, 2 Konflikte');
    expect(decided.mock.calls).toEqual([[[1, 2], 'take_remote']]);
    expect(announce.mock.calls).toEqual([['2 Konflikte gelöst.']]);
    expect(names()).toHaveLength(2);
  });

  it('decides one field and keeps the others', async () => {
    await shown();
    await press('Meine Version behalten — Bericht, Feld Titel');
    expect(decided.mock.calls).toEqual([[[1], 'keep_local']]);
    expect(announce.mock.calls).toEqual([['Konflikt gelöst.']]);
    expect(names().slice(0, 2)).toEqual([
      'AufgabeBericht1 Konflikt',
      'Feld: Priorität Dieses Gerät: hoch Anderes Gerät: mittel',
    ]);
  });

  it('says why a decision could not be stored, and shows it again', async () => {
    await shown();
    const stands = hostThat({
      sync_conflicts: () => open,
      resolve_sync_conflicts: () => {
        throw { code: 'internal', message: 'the disk is full' };
      },
    });
    installHost(stands);
    const quiet = vi.spyOn(console, 'warn').mockImplementation(() => {});
    await press('Meine Version behalten — Arbeit, Feld Farbe');
    quiet.mockRestore();
    expect(announce.mock.calls).toEqual([
      [expect.stringContaining('the disk is full'), 'assertive'],
    ]);
    await waitFor(() => expect(names()).toHaveLength(5));
  });

  it('follows what another device decided, down to the last one', async () => {
    await shown();
    open = [LIST];
    act(() => hostTold({ kind: 'sync_conflicts' }));
    await waitFor(() => expect(names()).toHaveLength(2));
    open = [];
    act(() => hostTold({ kind: 'sync_conflicts' }));
    await waitFor(() => expect(names()).toHaveLength(0));
    const dialog = screen.getByRole('dialog', { name: 'Sync-Konflikte' });
    within(dialog).getByText('Keine offenen Konflikte.');
  });

  it('puts them into the clipboard as they read', async () => {
    const writeText = vi.fn<[string], Promise<void>>(async () => {});
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } });
    try {
      await shown();
      open = [LIST];
      act(() => hostTold({ kind: 'sync_conflicts' }));
      await waitFor(() => expect(names()).toHaveLength(2));
      await press('Konflikte in die Zwischenablage kopieren');
    } finally {
      vi.unstubAllGlobals();
    }
    expect(writeText.mock.calls[0][0].split('\n')).toEqual([
      'Aperio-Sync-Konflikte (1)',
      '',
      '[1] Aufgabenliste: Arbeit (task_list:L1)',
      '    Andere Version vom 25. Juni 2026 (Gerät abc)',
      '    Feld: Farbe',
      '        Dieses Gerät: rot',
      '        Anderes Gerät: blau',
      '',
    ]);
    expect(announce).toHaveBeenCalledWith('Konflikte in die Zwischenablage kopiert.');
  });
});

describe('stillOpen', () => {
  it('takes a card away with its last field', () => {
    expect(fieldIds(TASK)).toEqual([1, 2]);
    expect(stillOpen([TASK, LIST], [2, 3])).toEqual([{ ...TASK, fields: [TASK.fields[0]] }]);
  });
});
