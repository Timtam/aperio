import { Linking } from 'react-native';

import { mayOpen } from '@aperio/shared';

/**
 * Opens a link outside of the app, the only place that does. A link can come from a text
 * somebody else wrote, and the system hands it to whatever app claims it; so whether it is
 * one that may be opened is asked here, whoever has checked it before.
 */
export async function openLink(url: string): Promise<void> {
  if (mayOpen(url)) await Linking.openURL(url);
}
