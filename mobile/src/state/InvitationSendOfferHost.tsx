import { useEffect } from 'react';

import { navigateNested } from '../navigation/navigationRef';
import { onInvitationSendOffer } from './invitationSendOffers';

/**
 * Opens the send screen for what a delete offers (stage 7): the cancellation
 * of a deleted meeting invited by file, or the update of its series. Mounted
 * once beside the navigation; renders nothing.
 */
export function InvitationSendOfferHost(): null {
  useEffect(
    () =>
      onInvitationSendOffer((offer) =>
        navigateNested('CalendarTab', 'SendInvitation', { ...offer }),
      ),
    [],
  );
  return null;
}
