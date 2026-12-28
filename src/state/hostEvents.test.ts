import { describe, expect, it, vi } from 'vitest';

import { hostTold, onHostEvent } from '@aperio/shared';

describe('what the host tells by itself', () => {
  it('reaches whoever listens for its kind, with what it carries', () => {
    const settings = vi.fn();
    const log = vi.fn();
    const stops = [onHostEvent('settings', settings), onHostEvent('sync_log', log)];
    hostTold({ kind: 'settings', of: ['view.showCancelledEvents'] });
    expect(settings.mock.calls).toEqual([[['view.showCancelledEvents']]]);
    expect(log).not.toHaveBeenCalled();
    hostTold({ kind: 'sync_log' });
    expect(log.mock.calls).toEqual([[undefined]]);
    stops.forEach((stop) => stop());
  });

  it('goes to nobody once they stopped, and to each as often as they listen', () => {
    const heard = vi.fn();
    const [first, second] = [onHostEvent('sync_log', heard), onHostEvent('sync_log', heard)];
    hostTold({ kind: 'sync_log' });
    expect(heard).toHaveBeenCalledTimes(2);
    first();
    first();
    hostTold({ kind: 'sync_log' });
    expect(heard).toHaveBeenCalledTimes(3);
    second();
    hostTold({ kind: 'sync_log' });
    expect(heard).toHaveBeenCalledTimes(3);
  });

  it('still reaches the others where one fails, or stops while it is told', () => {
    const said = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const heard = vi.fn();
    const stopFailing = onHostEvent('day_markers', () => {
      stopFailing();
      throw new Error('gone');
    });
    const stop = onHostEvent('day_markers', heard);
    hostTold({ kind: 'day_markers' });
    hostTold({ kind: 'day_markers' });
    expect(heard).toHaveBeenCalledTimes(2);
    expect(said).toHaveBeenCalledTimes(1);
    stop();
    said.mockRestore();
  });
});
