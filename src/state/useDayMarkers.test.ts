import { describe, expect, it, vi } from 'vitest';
import { renderHook, waitFor } from '@testing-library/react';

const invokeMock = vi.hoisted(() =>
  vi.fn((cmd: string) =>
    cmd === 'list_day_markers'
      ? Promise.reject({ code: 'internal', message: 'database is locked' })
      : Promise.resolve(null),
  ),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

import { useDayMarkers } from './useDayMarkers';

/**
 * A failed read of the day markers says what the host said, through the
 * shared reader (stage 2-3c): a desktop command error is a plain object, which
 * read "[object Object]" before.
 */
describe('useDayMarkers after a failed read', () => {
  it('says the host error as code and text', async () => {
    const { result } = renderHook(() => useDayMarkers());
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.error).toBe('internal: database is locked');
    expect(result.current.markers).toEqual([]);
  });
});
