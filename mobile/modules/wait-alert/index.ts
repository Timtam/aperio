import { NativeModule, requireNativeModule } from 'expo';

// The system's own "please wait" alert (ios/WaitAlertModule.swift,
// android/.../WaitAlertModule.kt): no button, closed only from here.
// src/components/StepWriteWaitHost.tsx decides when.

declare class WaitAlertNativeModule extends NativeModule {
  /** Shows the alert; settles once it is on screen. */
  show(title: string, message: string): Promise<void>;
  /** Closes it; settles once it is gone. */
  hide(): Promise<void>;
}

export const WaitAlert = requireNativeModule<WaitAlertNativeModule>('WaitAlert');
