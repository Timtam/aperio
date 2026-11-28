import { useEffect } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';

import type { CalendarEvent } from '../api/types';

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
    const { DialogHost } = await import('./DialogHost');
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
    const { DialogHost } = await import('./DialogHost');
    render(<DialogHost />);
    expect(state.close).toHaveBeenCalledTimes(1);
    expect(state.openSendInvitation).not.toHaveBeenCalled();
  });
});
