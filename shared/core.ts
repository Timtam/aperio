// The one way from here into the core's rules.
//
// A rule lives in `cal_core` and is asked for by its name while a view is
// drawn, so the call is synchronous. How Rust is reached is the frontend's:
// the desktop calls WebAssembly in its webview, the phone its native module.
// Each installs that one door at startup, before the first render. Which rules
// there are, and what each takes and answers, is generated from the table in
// `cal_core::rule_call`.

import type { CoreRules } from './generated/CoreRules';

export type { CoreRules };

/** How a frontend reaches the core. */
export interface CoreDoor {
  /** The rule `name`: its arguments as a JSON array in (`null` for a rule that
   *  takes none), its answer as JSON out. Throws where the core knows no such
   *  rule or cannot read the arguments. */
  rule(name: string, argumentsJson: string): string;
  /** Two names or two titles, for a sort. Beside the rules, because a list
   *  asks it many times. */
  compareNames(a: string, b: string, languageTag: string): number;
  compareTitles(a: string, b: string, languageTag: string): number;
  /** The language the user chose in Aperio, not the device's. Read at every
   *  question, for it can change while the app runs. */
  languageTag(): string;
}

let installed: CoreDoor | null = null;

/** Bind the frontend's door. Answers the one before, for a test to put back. */
export function installCore(door: CoreDoor | null): CoreDoor | null {
  const before = installed;
  installed = door;
  return before;
}

/** The installed door. Loud without one: a rule written again here as a
 *  fallback would be the second copy the core exists to replace. */
export function coreDoor(): CoreDoor {
  if (installed === null) {
    throw new Error(
      'a core rule was asked before installCore(), which a frontend calls at startup',
    );
  }
  return installed;
}

/** What is only read: a caller's own readonly list may be asked with. */
type Read<T> = T extends object ? { readonly [Key in keyof T]: Read<T[Key]> } : T;

type ArgumentsOf<Rule extends keyof CoreRules> =
  CoreRules[Rule]['arguments'] extends readonly unknown[]
    ? Read<CoreRules[Rule]['arguments']>
    : [];

/** Ask the core the rule `name`. */
export function coreRule<Rule extends keyof CoreRules>(
  name: Rule,
  ...rest: ArgumentsOf<Rule>
): CoreRules[Rule]['answer'] {
  const answer = coreDoor().rule(name, rest.length === 0 ? 'null' : JSON.stringify(rest));
  return JSON.parse(answer) as CoreRules[Rule]['answer'];
}
