/** Result of `CalFfi.appVersion`: the installed app's own version and build
 *  number, read from the bundle (iOS) or the package (Android). Empty strings
 *  when the platform does not say. */
export type AppVersion = {
  version: string;
  build: string;
};

/** What is left of the pending changes, each named by its id. */
export type PendingLeft = {
  /** Those that go out by themselves as long as Aperio runs. */
  waiting: string[];
  /** Those that wait for your decision, of which you were not told yet. */
  questions: string[];
  /** Those that failed, of which you were not told yet. */
  failed: string[];
  /** Those that go once you signed in again. */
  signIn: string[];
  /** Whether one of them goes right now: `onPendingChanges` says what becomes of
   *  it. */
  goesNow: boolean;
};

/** Result of `CalFfi.parseAttendee`, produced by the Rust cal-core parser. */
export type ParsedAttendee = {
  /** Display name, or `null` for a bare email entry. */
  name: string | null;
  /** The email address. */
  email: string;
};
