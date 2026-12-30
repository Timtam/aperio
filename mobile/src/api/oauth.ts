// The page of a provider to sign in at, in the browser sheet of the system. What it is
// opened with, and what the address it comes back to means, is the host's
// (`host_core::account_actions`).

import * as WebBrowser from 'expo-web-browser';

/** The address the sheet waits for: the app's own scheme (`app.json`), as the adapters name
 *  it by default (`redirect_uri` in their manifest) and as it is registered with their
 *  providers. */
const REDIRECT_URI = 'aperio://oauth-callback';

/** Opens `url` and answers the address it came back to, or `null` where it was closed
 *  before. */
export async function openSignInPage(url: string): Promise<string | null> {
  const result = await WebBrowser.openAuthSessionAsync(url, REDIRECT_URI);
  return result.type === 'success' ? result.url : null;
}
