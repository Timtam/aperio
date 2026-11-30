import { useEffect } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';

import type { CalendarEvent } from '../api/types';

// Imported up front, not inside a test: the first test would otherwise pay
// for loading the whole dialog (1-3 s alone, many times that while the
// machine is busy) inside its own time limit, and a test that timed out
// while loading went on to render into the next one.
import { DialogHost } from './DialogHost';

/**
 * "Send the invitation now?" follows the carry question once it is answered,
 * where the save had something to tell the guests (DESIGN-invitation-file.md,
 * E11; review round 1, finding 17).
 */

const { state } = vi.hoisted(() => ({
  state: {
    mode: { kind: 'none' } as Record<string, unknown>,
    close: vi.fn(),
    openSendInvitation: vi.fn(),
  },
}));

vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    mode: state.mode,
    close: state.close,
    invalidateData: () => {},
    chooseEventEditScope: () => {},
    openSendInvitation: state.openSendInvitation,
  }),
}));
// The carry dialog answers at once.
vi.mock('./EventGroupCarryDialog', () => ({
  EventGroupCarryDialog: ({ onClose }: { onClose: () => void }) => {
    useEffect(() => {
      onClose();
    }, [onClose]);
    return null;
  },
}));

afterEach(() => {
  state.close.mockClear();
  state.openSendInvitation.mockClear();
});

const LANDED = { id: 'S:IID|CK2', calendar_id: 'cal-ex' } as unknown as CalendarEvent;

describe('DialogHost → the carry question', () => {
  it('asks to send the invitation once it is answered', async () => {
    state.mode = {
      kind: 'eventGroupCarry',
      group: {},
      anchor: { calendar_id: 'cal-ex', event_id: 'S:IID|CK2' },
      before: {},
      after: {},
      followUp: { event: LANDED, offer: 'update' },
    };
    render(<DialogHost />);
    expect(state.close).toHaveBeenCalledTimes(1);
    expect(state.openSendInvitation).toHaveBeenCalledWith({ event: LANDED, offer: 'update' });
  });

  it('asks nothing more where there is nothing to send', async () => {
    state.mode = {
      kind: 'eventGroupCarry',
      group: {},
      anchor: { calendar_id: 'cal-ex', event_id: 'S:IID|CK2' },
      before: {},
      after: {},
      followUp: null,
    };
    render(<DialogHost />);
    expect(state.close).toHaveBeenCalledTimes(1);
    expect(state.openSendInvitation).not.toHaveBeenCalled();
  });
});
