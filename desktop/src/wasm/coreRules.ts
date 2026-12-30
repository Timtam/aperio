/**
 * The desktop's way into the core's rules: the core compiled into this webview
 * as WebAssembly.
 *
 * The only road from a webview to the Tauri process is `invoke`, which is
 * asynchronous, and a view being drawn or a sort cannot wait. Loading the
 * module is asynchronous once: `initCoreRules()` is awaited before the first
 * render (`main.tsx`), because browsers refuse to compile a module this size
 * synchronously. After that every call is an ordinary function call.
 *
 * A call before the module is ready throws. A quiet fallback would be a second
 * copy of the rules.
 */
import init, {
  compareNames,
  compareTitles,
  coreRule,
  tzdataVersion,
} from '../../../crates/cal-core-wasm/pkg/cal_core_wasm';

import type { CoreDoor } from '@aperio/shared';

let ready = false;

/** Compile and instantiate the core rules. Idempotent; await once at startup. */
export async function initCoreRules(): Promise<void> {
  if (ready) return;
  await init();
  ready = true;
}

/**
 * Declare the module already instantiated.
 *
 * For the test environment only, which compiles it synchronously with
 * `initSync` (Node allows that at any size; browsers do not, which is why the
 * app awaits instead). Exported rather than inferred so there is exactly one
 * place that can lie about readiness, and it says so.
 */
export function markCoreRulesReady(): void {
  ready = true;
}

function assertReady(): void {
  if (!ready) {
    throw new Error(
      'core rules used before initCoreRules() resolved — await it in the app bootstrap',
    );
  }
}

/** The door `shared/core.ts` asks through, in the language `languageTag` names
 *  at each question. */
export function wasmCoreDoor(languageTag: () => string): CoreDoor {
  return {
    rule: (name, argumentsJson) => {
      assertReady();
      return coreRule(name, argumentsJson);
    },
    compareNames: (a, b, tag) => {
      assertReady();
      return compareNames(a, b, tag);
    },
    compareTitles: (a, b, tag) => {
      assertReady();
      return compareTitles(a, b, tag);
    },
    languageTag,
  };
}

/** The tzdata release this module's zones are from; `main.tsx` compares it
 *  with the host's before the first render. */
export function moduleTzdataVersion(): string {
  assertReady();
  return tzdataVersion();
}
