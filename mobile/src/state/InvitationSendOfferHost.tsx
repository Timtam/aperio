import { useEffect } from 'react';

import { navigateNested, navigationRef } from '../navigation/navigationRef';
import type { RootTabParamList } from '../navigation/types';
import { onInvitationSendOffer } from './invitationSendOffers';

/** The tab the person is in, where its stack has the send screen (the
 *  calendar's, the search in Tasks, the reminders in Settings), else the
 *  calendar's: an offer never takes them away from where the delete was
 *  (review round 6). */
function tabForOffer(): keyof RootTabParamList {
  const root = navigationRef.isReady() ? navigationRef.getRootState() : undefined;
  const focused = root?.routes?.[root.index ?? 0] as
    | { name?: string; state?: { routeNames?: string[] } }
    | undefined;
  const name = focused?.name as keyof RootTabParamList | undefined;
  return name && focused?.state?.routeNames?.includes('SendInvitation') ? name : 'CalendarTab';
}

/**
 * Opens the send screen for what a delete offers (stage 7): the cancellation
 * of a deleted meeting invited by file, or the update of its series. Mounted
 * once beside the navigation; renders nothing.
 */
export function InvitationSendOfferHost(): null {
  useEffect(
    () =>
      onInvitationSendOffer((offer) =>
        navigateNested(tabForOffer(), 'SendInvitation', { ...offer }),
      ),
    [],
  );
  return null;
}
