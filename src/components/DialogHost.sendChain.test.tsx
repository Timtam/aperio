import { useEffect } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';
import type { InvitationOffered } from '@aperio/shared';

import { offered } from '@aperio/shared/testing/invitationSend';

// Imported up front, not inside a test: the first test would otherwise pay
// for loading the whole dialog (1-3 s alone, many times that while the
// machine is busy) inside its own time limit, and a test that timed out
// while loading went on to render into the next one.
import { DialogHost } from './DialogHost';

/**
 * Several mails to the guests are offered one after the other. The next one takes the place
 * of the one before in the same render, and must be a dialog of its own: a kept instance
 * neither moved the focus nor said its question.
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
    openSendInvitation: state.openSendInvitation,
  }),
}));
vi.mock('./SendInvitationDialog', () => ({
  SendInvitationDialog: ({
    offered: { mail },
    onClose,
  }: {
    offered: InvitationOffered;
    onClose: () => void;
  }) => {
    // Once per mount, on purpose: a kept instance must not count again.
    useEffect(() => {
      mounts.push(mail.offer);
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    closers.push(onClose);
    return <p>{mail.offer}</p>;
  },
}));

afterEach(() => {
  state.close.mockClear();
  state.openSendInvitation.mockClear();
  mounts.length = 0;
  closers.length = 0;
});

const CANCELLATION = offered('Bo ist nicht mehr eingeladen.', { offer: 'cancel' });
const UPDATE = offered('Aktualisierung verschicken?', { offer: 'update' });

describe('DialogHost: the mails to the guests', () => {
  it('offers the next once one was sent or left, and nothing after the last', () => {
    state.mode = { kind: 'sendInvitation', offers: [CANCELLATION, UPDATE] };
    const view = render(<DialogHost />);
    closers.at(-1)?.();
    expect(state.close).toHaveBeenCalledTimes(1);
    expect(state.openSendInvitation.mock.calls).toEqual([[[UPDATE]]]);
    state.mode = { kind: 'sendInvitation', offers: [UPDATE] };
    view.rerender(<DialogHost />);
    closers.at(-1)?.();
    expect(state.close).toHaveBeenCalledTimes(2);
    expect(state.openSendInvitation).toHaveBeenCalledTimes(1);
  });

  it('mounts a fresh dialog for each', () => {
    state.mode = { kind: 'sendInvitation', offers: [CANCELLATION, UPDATE] };
    const view = render(<DialogHost />);
    state.mode = { kind: 'sendInvitation', offers: [UPDATE] };
    view.rerender(<DialogHost />);
    expect(mounts).toEqual(['cancel', 'update']);
  });
});
