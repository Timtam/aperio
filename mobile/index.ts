import { registerRootComponent } from 'expo';

import { hostTold, installCore, installHost } from '@aperio/shared';
import type { HostEvent } from '@aperio/shared';

// Initialise i18next (shared translations) before the app renders.
import i18n from './i18n';
import CalFfi from './modules/cal-ffi';
import App from './src/App';

// The one door every rule is asked through (`shared/core.ts`), a synchronous
// bridge call because a view asks while it is drawn. Installed before anything
// can render or run in the background: the reminder and widget passes ask too.
// It names the language at each question, the one chosen in Aperio.
installCore({
  rule: (name, argumentsJson) => CalFfi.coreRule(name, argumentsJson),
  compareNames: (a, b, languageTag) => CalFfi.compareNames(a, b, languageTag),
  compareTitles: (a, b, languageTag) => CalFfi.compareTitles(a, b, languageTag),
  languageTag: () => i18n.language,
});

// And the one to the host (`shared/hostCall.ts`).
installHost((name, argumentsJson) => CalFfi.hostCall(name, argumentsJson));

// And what the host tells by itself (`shared/hostEvents.ts`).
CalFfi.addListener('onHostEvent', ({ event }) => hostTold(JSON.parse(event) as HostEvent));

registerRootComponent(App);
