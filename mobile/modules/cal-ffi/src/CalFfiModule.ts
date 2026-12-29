import { NativeModule, requireNativeModule } from 'expo';

import { AppVersion } from './CalFfi.types';

/** Native→JS events the module emits (the external-cache push). `payload` /
 *  `status` are JSON strings (a `CacheUpdatedPayload` / `CacheRefreshStatus`). */
export type CalFfiModuleEvents = {
  onCacheUpdated: (event: { payload: string }) => void;
  onCacheRefreshStatus: (event: { status: string }) => void;
  /** A contact-sync pass finished; `payload` is a `ContactsSyncedPayload` JSON. */
  onContactsSynced: (event: { payload: string }) => void;
  /** The list of the pending changes changed; it is read again. */
  onPendingChanges: () => void;
};

declare class CalFfiModule extends NativeModule<CalFfiModuleEvents> {
  // The core's rules (`cal_core::rule_call`), synchronous. `shared/core.ts`
  // asks them for everybody.

  /** Ask the rule `name`: its arguments as a JSON array in, its answer as JSON
   *  out. */
  coreRule(name: string, argumentsJson: string): string;

  /** Which of two names comes first: -1, 0 or 1. */
  compareNames(a: string, b: string, languageTag: string): number;

  /** Which of two titles comes first: -1, 0 or 1. */
  compareTitles(a: string, b: string, languageTag: string): number;

  // The host, by the names in `aperio_host::calls` (`shared/hostCall.ts` is the
  // one caller): a JSON object in, a `HostAnswer` as JSON out. Rejects only where
  // the host did not open.
  hostCall(name: string, argumentsJson: string): Promise<string>;
  /** Where the host writes the files of an invitation for the mail composer. */
  cacheDirectory(): string;

  /** Android: note that Aperio asked for the calendar permission on this
   *  device (decision 172), in a record Auto Backup does not carry, so the
   *  start check asks once per device. A no-op on iOS, which knows itself
   *  whether it asked. */
  noteDeviceCalendarAsked(): void;
  /** Android only: the calendar file a share or an "open with" brought,
   *  copied into the cache, as JSON `{path, name}` — `null` when there is
   *  none, or it was taken already. iOS hands an opened file to `Linking` as
   *  a `file://` URL instead. */
  takeIncomingFileJson(): Promise<string | null>;
  /** Android only: the `aperio:` link that started the activity (a tap on the
   *  ongoing appointment notification), once per launch — `null` when there
   *  is none, or it was taken already. An activity Android recreates carries
   *  the same intent and gets `null`. iOS reads its launch link from
   *  expo-linking. */
  takeLaunchLink(): Promise<string | null>;
  /** Have a job of its own send what waits as soon as there is a network, with
   *  or without the app. Nothing is planned where nothing waits. `anew` as the app is left: a job planned before gives way;
   *  else one that is there stays. Android only: iOS wakes no app for that. */
  planPendingSend(anew: boolean): Promise<void>;
  /** Go on running for a while after the app was left, until
   *  `releaseBackgroundTime` with the number this returns, or for as long as iOS
   *  grants (about half a minute). iOS only. */
  holdBackgroundTime(): number;
  /** The background time is not needed any longer. iOS only. */
  releaseBackgroundTime(id: number): void;
  /** The installed app's own version and build number (EAS assigns the build
   *  at build time, so app.json does not know it). */
  appVersion(): AppVersion;
  /** JSON `{available, enabled, canSchedule, previews, build, endedByWake}`:
   *  an iPhone on iOS 17 or later (the widget extension that draws an activity
   *  needs it; an iPad has none), iOS's per-app switch, iOS 26 or later (an
   *  activity can be scheduled ahead), the notification preview setting
   *  (`always`, `whenUnlocked`, `never`) the activity follows on the lock
   *  screen, the app's build, and the ids of the activities the native wake
   *  ended at their end during the last day. */
  liveActivitySupportJson(): Promise<string>;
  /** JSON `[{id, chainKey, state}]` of Aperio's activities, `state` one of
   *  `pending`, `active`, `stale`, `ended`, `dismissed`. */
  liveActivityListJson(): Promise<string>;
  /** Start an activity now, without an alert; `contentJson` is an
   *  `ActivityContent`. Resolves with its id. Throws when iOS refuses. */
  liveActivityStart(chainKey: string, contentJson: string): Promise<string>;
  /** iOS 26: schedule an activity to start at `startAt` (RFC 3339) with an
   *  alert. Resolves with its id. Throws when iOS refuses or is older. */
  liveActivitySchedule(
    chainKey: string,
    contentJson: string,
    startAt: string,
    alertTitle: string,
    alertBody: string,
  ): Promise<string>;
  /** Change a running activity's content. */
  liveActivityUpdate(id: string, contentJson: string): Promise<void>;
  /** End an activity at once (a waiting one never starts). */
  liveActivityEnd(id: string): Promise<void>;
  /** Each activity's end, as JSON `{id: RFC 3339}` (`activityEnds`), replacing
   *  the last one handed over. Only a running Aperio can end an activity: the
   *  native side brings the short background wake-up (`enableBackgroundRefresh`)
   *  forward to the earliest end, where that comes before its interval, and
   *  when woken ends the overdue ones before the round's JS runs. Still a
   *  floor iOS may exceed; it arms nothing while background sync is off. iOS
   *  only. */
  liveActivityEnds(endsJson: string): Promise<void>;
  /** Hand the plan (`AndroidHandover` JSON) to the native notifier, which from
   *  then on shows and arms everything itself. `rangJson` is a JSON array of
   *  the past reminders Expo still held, and so rang (`rangByExpo`): they
   *  count as rung. Throws when it cannot be handed over; the notifier then
   *  holds nothing, and the reminders stay Expo's. */
  liveActivityHandOver(planJson: string, rangJson: string): Promise<void>;
  /** Switched off: remove the notification, the alarm and the plan. */
  liveActivityClear(): Promise<void>;
  /** JSON `{supported, allowed}`: Android 16 or later can promote the
   *  notification to a Live Update, and whether it may for Aperio. */
  liveActivityPromotionJson(): Promise<string>;
  /** Open the system page that allows the promotion. */
  openLiveActivityPromotionSettings(): Promise<void>;
  /** ANDROID: create (once) a NotificationChannel `channelId` whose sound is the
   *  custom audio file at `soundPath` (a FileProvider content URI), so an OS
   *  notification on that channel plays it. iOS: a no-op (the OS can't use a
   *  runtime file as a notification sound). Best-effort — the caller falls back
   *  to the default sound on rejection. */
  ensureCustomSoundChannel(
    channelId: string,
    soundPath: string,
    channelName: string,
  ): Promise<void>;
  /** Hand the home-screen widgets a fresh snapshot (a `WidgetSnapshot` JSON) and
   *  ask WidgetKit to redraw.
   *
   *  Best-effort by design: it resolves even when there is no container to
   *  write to and no widget on the home screen. Both platforms implement it;
   *  Android needs no App Group, because its widget runs in this same process
   *  under the same uid. */
  writeWidgetSnapshot(json: string): Promise<void>;
  /** Taps queued by a widget button, as a JSON array of
   *  `{id, version, action, itemId, containerId, at}`.
   *
   *  A widget cannot complete a task itself — completion cascades, self-assigns,
   *  advances a series and queues a sync push, none of which an extension can
   *  reach — so it records the request and the app performs it. Resolves to
   *  `[]` when there is nothing queued. */
  pendingWidgetActionsJson(): Promise<string>;
  /** Drop one queued action by its `id`, after ATTEMPTING it. */
  clearWidgetAction(id: string): Promise<void>;
  /** Hand the Siri intents the calendars and task lists they may offer, as a
   *  `{calendars, taskLists}` JSON document of `{id, name}` rows.
   *
   *  iOS ONLY — there is no counterpart on Android, so callers must check the
   *  platform rather than rely on a rejected promise. An intent has to resolve
   *  "which calendar?" before it runs, with no bridge to this layer and no
   *  business opening the database, so it reads the answer from a file the same
   *  way the widget reads its agenda. */
  writeVoicePickers(json: string): Promise<void>;
  /** Arm a second, SHORT background wake-up — `BGAppRefreshTask`, the class iOS
   *  schedules across the day — alongside the long overnight one that
   *  `expo-background-task` asks for.
   *
   *  iOS ONLY; callers must check the platform. `minutes` is a floor the system
   *  is free to exceed, never a schedule. Resolves even when nothing was armed
   *  (Background App Refresh off, identifier not permitted) — an unavailable
   *  convenience is not an error. */
  enableBackgroundRefresh(minutes: number): Promise<void>;
  /** Cancel it, so switching background sync off takes effect at once rather
   *  than after the next wake-up. iOS only. */
  disableBackgroundRefresh(): Promise<void>;
}

export default requireNativeModule<CalFfiModule>('CalFfi');
