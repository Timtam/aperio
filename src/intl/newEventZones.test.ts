import { afterEach, describe, expect, it, vi } from 'vitest';

import { newEventZones } from '../../shared/eventZoneForm';

/**
 * The zones a new event gets where no editor asks the core: quick add on both
 * devices and Siri (E1, DESIGN-event-time-zone.md, 3.1). The core's default,
 * the same at both edges, or none.
 */

const calendar = (time_zones: 'all' | 'none' | string[]) => ({
  time_zones,
  end_zone: true,
  occurrence_zone: true,
  clears_zone: true,
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('newEventZones', () => {
  it("gives both edges the device's zone where the calendar stores it", () => {
    expect(newEventZones(calendar('all'), 'Europe/Berlin')).toEqual({
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    });
    expect(newEventZones(calendar(['America/New_York']), 'America/New_York')).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
  });

  it("reads a calendar that is not known as one storing every zone (the core's default)", () => {
    expect(newEventZones(null, 'Europe/Berlin').tzid).toBe('Europe/Berlin');
    expect(newEventZones(undefined, 'Europe/Berlin').end_tzid).toBe('Europe/Berlin');
  });

  it('gives none, without a question, where the calendar cannot store it (T10)', () => {
    expect(newEventZones(calendar(['Asia/Tokyo']), 'Europe/Berlin')).toEqual({ tzid: null, end_tzid: null });
    expect(newEventZones(calendar('none'), 'Europe/Berlin')).toEqual({ tzid: null, end_tzid: null });
  });

  it.each(['UTC', 'Etc/UTC', 'Zulu', 'Etc/Unknown'])('gives none on a device reporting %s (26a)', (zone) => {
    expect(newEventZones(calendar('all'), zone)).toEqual({ tzid: null, end_tzid: null });
  });

  it('writes the zone as the core spells it for this device (117a)', () => {
    expect(newEventZones(calendar('all'), 'Asia/Calcutta').tzid).toBe('Asia/Kolkata');
    expect(newEventZones(calendar(['Asia/Kolkata']), 'Asia/Calcutta').end_tzid).toBe('Asia/Kolkata');
  });

  it("reads the device's zone from the runtime where none is given", () => {
    const real = new Intl.DateTimeFormat().resolvedOptions();
    vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
      ...real,
      timeZone: 'Pacific/Auckland',
    });
    expect(newEventZones(calendar('all'))).toEqual({
      tzid: 'Pacific/Auckland',
      end_tzid: 'Pacific/Auckland',
    });
    // An absent zone (a Siri request an older build queued) reads the same.
    expect(newEventZones(calendar('all'), undefined).tzid).toBe('Pacific/Auckland');
  });

  it('reads the zone the device is in now, after it changed while the app ran', () => {
    // A formatter fixes its zone when it is built, so the runtime is asked
    // through a new one: one kept from an earlier read would still name the
    // zone the device started in.
    const Real = Intl.DateTimeFormat;
    let deviceZone = 'Europe/Berlin';
    vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(function (
      locales?: string | string[],
      options?: Intl.DateTimeFormatOptions,
    ) {
      return new Real(locales, { timeZone: deviceZone, ...options });
    } as unknown as typeof Intl.DateTimeFormat);
    expect(newEventZones(calendar('all')).tzid).toBe('Europe/Berlin');
    deviceZone = 'America/New_York';
    expect(newEventZones(calendar('all'))).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
  });
});
