// Whom you invite, while you enter them (`cal_core::guests`).

import { coreRule } from './core';
import type { GuestEntered } from './generated/GuestEntered';
import type { GuestOffer } from './generated/GuestOffer';
import { hostCall } from './hostCall';

export type { GuestEntered, GuestOffer };

/** The guests after `entry` was entered. The `organizer` is part of the event anyway. */
export const enterGuest = (
  guests: string[],
  entry: string,
  organizer: string | null,
): GuestEntered => coreRule('enter_guest', guests, entry, organizer);

/** The contacts to invite that match what is `typed`. */
export const guestOffers = (typed: string, guests: string[]): Promise<GuestOffer[]> =>
  hostCall('guest_offers', { typed, guests });
