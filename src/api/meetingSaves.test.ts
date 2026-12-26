import { afterEach, describe, expect, it, vi } from 'vitest';

import { onSavedEventIdChange, type SavedEventIdChange } from '@aperio/shared';

/**
 * Creating or removing a meeting writes its link into the event, and that
 * save may hand the event back under a new id (Exchange's ChangeKey). The
 * wrappers report it as `updateEvent` does, so a group dialog waiting under
 * the editor follows (review of the group fix, 2026-11-28).
 */
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

import { attachMeeting, detachMeeting } from './client';

const heard: SavedEventIdChange[] = [];
const stop = onSavedEventIdChange((change) => heard.push(change));

afterEach(() => {
  heard.length = 0;
  invokeMock.mockReset();
});

describe('meeting saves report a new id', () => {
  it('reports the id the attach came back with', async () => {
    invokeMock.mockResolvedValueOnce({
      event: { id: 'S:A|ck2', calendar_id: 'work' },
      meeting: { id: 'm1' },
    });
    await attachMeeting({ event_id: 'S:A|ck1', calendar_id: 'work', account_id: 'webex' });
    expect(heard).toEqual([
      { fromCalendar: 'work', from: 'S:A|ck1', toCalendar: 'work', to: 'S:A|ck2' },
    ]);
  });

  it('reports the id the detach came back with, and nothing without a row', async () => {
    const copy = { id: 'copy', calendar_id: 'home' };
    invokeMock.mockResolvedValueOnce([{ id: 'S:A|ck3', calendar_id: 'work' }, copy]);
    await detachMeeting({ event_id: 'S:A|ck2', calendar_id: 'work' });
    invokeMock.mockResolvedValueOnce([]);
    await detachMeeting({ event_id: 'S:A|ck3', calendar_id: 'work' });
    expect(heard).toEqual([
      { fromCalendar: 'work', from: 'S:A|ck2', toCalendar: 'work', to: 'S:A|ck3' },
    ]);
    stop();
  });
});
