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
 * A cancellation to removed guests is followed by the update to the others
 * (DESIGN-invitation-file.md, stage 7). The update takes the cancellation's
 * place in the same render, and must be a dialog of its own: a kept instance
 * neither moved focus nor spoke its question, and kept the cancellation's
 * busy and left state (review round 6).
 */

const { state, mounts, closers } = vi.hoisted(() => ({
  state: {
    mode: { kind: 'none' } as Record<string, unknown>,
    close: vi.fn(),
    openSendInvitation: vi.fn(),
  },
  mounts: [] as string[],
  closers: [] as Array<() => void>,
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
vi.mock('./SendInvitationDialog', () => ({
  SendInvitationDialog: ({ offer, onClose }: { offer: string; onClose: () => void }) => {
    // Once per mount, on purpose: a kept instance must not count again.
    useEffect(() => {
      mounts.push(offer);
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    closers.push(onClose);
    return <p>{offer}</p>;
  },
}));

afterEach(() => {
  state.close.mockClear();
  state.openSendInvitation.mockClear();
  mounts.length = 0;
  closers.length = 0;
});

const LANDED = { id: 'S:IID|CK2', calendar_id: 'cal-ex' } as unknown as CalendarEvent;

describe('DialogHost → the cancellation, then the update', () => {
  it('offers the update once the cancellation is sent or left', async () => {
    const then = { event: LANDED, offer: 'update' };
    state.mode = { kind: 'sendInvitation', event: LANDED, offer: 'cancel', to: ['bo@x.org'], then };
    render(<DialogHost />);
    closers[closers.length - 1]();
    expect(state.close).toHaveBeenCalledTimes(1);
    expect(state.openSendInvitation).toHaveBeenCalledWith(then);
  });

  it('mounts a fresh dialog for the next frame', async () => {
    state.mode = { kind: 'sendInvitation', event: LANDED, offer: 'cancel', to: ['bo@x.org'] };
    const view = render(<DialogHost />);
    state.mode = { kind: 'sendInvitation', event: LANDED, offer: 'update' };
    view.rerender(<DialogHost />);
    expect(mounts).toEqual(['cancel', 'update']);
  });
});
