import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';

import { WaitAlert } from '../../modules/wait-alert';
import {
  isAppLockCoverVisible,
  whenAppLockCoverGone,
  whenAppLockReleased,
} from '../state/appLock';
import { nativeWaitHost } from '../state/nativeWaitHost';
import { registerStepWriteWaitHost } from '../state/stepWriteWait';

// The "please wait" alert while a series is created in steps (decisions 227,
// 265), and with words of its own while feedback is sent. It is the system's
// own alert (modules/wait-alert; Toni, 2026-12-01), with VoiceOver's alert
// sound: no button, and neither the back button nor a tap outside closes it,
// since the write it waits for cannot be left halfway. It shows in a window
// of its own, above any screen shown as a sheet, so one host at the app root
// serves every screen. When it opens and closes: ../state/nativeWaitHost;
// the opener: ../state/stepWriteWait. Renders nothing.

const delay = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export function StepWriteWaitHost() {
  const { t } = useTranslation();
  // The words of a series in steps, in the language of the moment it opens.
  const tRef = useRef(t);
  useEffect(() => {
    tRef.current = t;
  }, [t]);

  useEffect(() => {
    let open = false;
    const host = nativeWaitHost({
      show: (texts) => {
        open = true;
        return WaitAlert.show(
          texts?.title ?? tRef.current('dialogs.stepWrite.title'),
          texts?.body ?? tRef.current('dialogs.stepWrite.body'),
        );
      },
      hide: () => {
        open = false;
        return WaitAlert.hide();
      },
      isCoverVisible: isAppLockCoverVisible,
      whenCoverGone: whenAppLockCoverGone,
      whenReleased: whenAppLockReleased,
      delay,
    });
    const unregister = registerStepWriteWaitHost(host);
    return () => {
      unregister();
      // The system's alert does not go with the host: an alert left open
      // would stay above the app with nothing to close it.
      if (open) void WaitAlert.hide();
    };
  }, []);

  return null;
}
