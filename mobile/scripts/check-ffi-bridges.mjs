#!/usr/bin/env node
/**
 * The Rust host, the UniFFI bindings generated from it, and the two native
 * bridges all have to agree about every method — that it EXISTS and how many
 * arguments it takes.
 *
 * The Kotlin bindings used to be checked in, and the vendoring step that
 * refreshes the native `.so` did not refresh them. Nothing else on this side
 * of the fence looks: `tsc` and ESLint never read Kotlin or Swift. Sixteen Host
 * methods were missing when the first version of this script was written — the
 * whole event-group API and the whole day-marker API, two features that looked
 * finished and could never have run on Android. Since TODO 89a they are not in
 * the repository any more: this script generates them first
 * (`kotlin-bindings.mjs`, a `cargo build` of cal-ffi), into the place the
 * Android module compiles them from, and reads those. `--use-existing` reads
 * the ones already there instead: the Android workflow generates them next to
 * the release `.so` just before.
 *
 * That version compared NAMES only, and a later change slipped straight past
 * it: three Rust methods gained a `lang` parameter, the Kotlin bridge was
 * updated to pass it, and the regeneration step silently did not run. Every
 * name still matched, so the check said OK. What would have failed is
 * `:cal-ffi:compileReleaseKotlin`, minutes into an EAS build — and on iOS the
 * same class of mistake is only visible after an XCFramework build, which is
 * the most expensive feedback loop in this project.
 *
 * So it now checks arity, from three directions:
 *
 *   Rust  ↔ bindings  — the bindings came from another source, or this
 *                       script reads either side differently from UniFFI.
 *   bindings ↔ Kotlin — the Android bridge calls a shape that does not exist.
 *   Rust  ↔ Swift     — ditto for iOS, where nothing local ever compiles it.
 *
 * Then the interfaces Rust calls INTO (`with_foreign` traits): every method
 * implemented, with the same arity, by a class on each platform.
 *
 * And one more, from the other side: every function `CalFfiModule.ts` declares
 * has to be registered in BOTH native modules, as the same kind of function and
 * with the same number of parameters (see `declaredFunctions`).
 *
 * And the Android module's size: no method of it may hold so many
 * registrations that the JVM refuses to compile it (see
 * `MAX_REGISTRATIONS_PER_METHOD`).
 *
 * And the keys of the device's access status, which both bridges write and
 * Rust reads, against `shared/contracts/deviceAccessStatus.json` (see
 * `accessStatusKeys`).
 *
 * And the zone keys of a device event, which both bridges write into a row and
 * read from a write, and what each bridge's calendar listing says about zones,
 * against `shared/contracts/deviceEventZones.json` (see `eventZoneKeys`).
 *
 * Only methods a bridge actually calls are checked, so a Rust method no phone
 * uses is nobody's problem here.
 *
 * Run: node mobile/scripts/check-ffi-bridges.mjs
 */

import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

import { BINDINGS_FILE, generateKotlinBindings } from './kotlin-bindings.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');

const RUST = join(root, 'crates/cal-ffi/src/host.rs');
/** Generated, not checked in (TODO 89a) — see the header. */
const BINDINGS = BINDINGS_FILE;
const KOTLIN = join(
  root,
  'mobile/modules/cal-ffi/android/src/main/java/expo/modules/calffi/CalFfiModule.kt',
);
const SWIFT = join(root, 'mobile/modules/cal-ffi/ios/CalFfiModule.swift');
const NATIVE_DIR = { kotlin: dirname(KOTLIN), swift: dirname(SWIFT) };
/** Every native source of a platform: the module, and what stands beside it. */
const nativeSources = (language) =>
  readdirSync(NATIVE_DIR[language])
    .filter((f) => f.endsWith(language === 'kotlin' ? '.kt' : '.swift'))
    .map((f) => readFileSync(join(NATIVE_DIR[language], f), 'utf8'));
/** Free functions live here, not in `host.rs` — see `rustFreeArity`. */
const LIB = join(root, 'crates/cal-ffi/src/lib.rs');
/** The functions JavaScript sees, as the module declares them — see `declaredSurface`. */
const TS_MODULE = join(root, 'mobile/modules/cal-ffi/src/CalFfiModule.ts');

/** snake_case as Rust writes it → camelCase as UniFFI emits it. */
const camel = (name) => name.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());

/**
 * The text between the parenthesis at `open` and its match, plus the index just
 * past the closing one. Depth-aware, so a generic or a nested call inside an
 * argument does not end it early.
 */
function balanced(text, open) {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    const c = text[i];
    if (c === '(') depth += 1;
    else if (c === ')') {
      depth -= 1;
      if (depth === 0) return { inner: text.slice(open + 1, i), end: i + 1 };
    }
  }
  return null;
}

/**
 * Top-level comma-separated items. `<>`, `()` and `[]` all nest, so
 * `Map<String, Int>` and `foo(a, b)` each count as one. The `>` of an arrow
 * (`->`, `=>`) closes nothing.
 */
function splitTop(text) {
  const parts = [];
  let depth = 0;
  let current = '';
  for (const c of text) {
    const arrow = c === '>' && (current.endsWith('-') || current.endsWith('='));
    if (c === '<' || c === '(' || c === '[') depth += 1;
    if ((c === '>' && !arrow) || c === ')' || c === ']') depth -= 1;
    if (c === ',' && depth === 0) {
      parts.push(current);
      current = '';
    } else current += c;
  }
  parts.push(current);
  return parts.map((p) => p.trim()).filter((p) => p.length > 0);
}

/** The `#[uniffi::export] impl Host { … }` block — the methods a phone can call. */
function exportedImpl(rust) {
  const marker = rust.indexOf('#[uniffi::export]\nimpl Host {');
  if (marker < 0) return null;
  const open = rust.indexOf('{', marker);
  let depth = 0;
  for (let i = open; i < rust.length; i += 1) {
    if (rust[i] === '{') depth += 1;
    else if (rust[i] === '}') {
      depth -= 1;
      if (depth === 0) return rust.slice(open, i);
    }
  }
  return null;
}

/** camelCase name → argument count, from the Rust source. `self` does not count. */
function rustArity(rust) {
  const block = exportedImpl(rust);
  if (block === null) {
    console.error(
      'Could not find the `#[uniffi::export] impl Host` block in\n  ' +
        RUST +
        '\nThe check cannot run, which is a failure and not a pass.',
    );
    process.exit(1);
  }
  const out = new Map();
  for (const m of block.matchAll(/\bpub (?:async )?fn\s+([a-z][a-z0-9_]*)\s*\(/g)) {
    const args = balanced(block, m.index + m[0].length - 1);
    if (!args) continue;
    const params = splitTop(args.inner).filter(
      (p) => !/^(?:&(?:mut )?)?self$/.test(p.replace(/^&\s*/, '&')),
    );
    out.set(camel(m[1]), params.length);
  }
  return out;
}

/**
 * camelCase name → declared argument count, from `HostInterface` in the
 * generated bindings.
 *
 * Scoped to that one interface on purpose. The file also declares the callback
 * interfaces the host calls back INTO — `DeviceCalendarProviderInterface` among
 * them — and they share method names with Host: both have a `deleteEvent`, one
 * with a single parameter and one with three. A file-wide scan picks whichever
 * comes first and reports a disagreement that is not one.
 */
function bindingArity(bindings) {
  const start = bindings.indexOf('public interface HostInterface {');
  if (start < 0) {
    console.error(
      'Could not find `public interface HostInterface` in\n  ' +
        BINDINGS +
        '\nThe check cannot run, which is a failure and not a pass.',
    );
    process.exit(1);
  }
  const open = bindings.indexOf('{', start);
  let depth = 0;
  let end = bindings.length;
  for (let i = open; i < bindings.length; i += 1) {
    if (bindings[i] === '{') depth += 1;
    else if (bindings[i] === '}') {
      depth -= 1;
      if (depth === 0) {
        end = i;
        break;
      }
    }
  }
  const block = bindings.slice(open, end);
  const out = new Map();
  for (const m of block.matchAll(/\bfun\s+`?([A-Za-z][A-Za-z0-9_]*)`?\s*\(/g)) {
    const args = balanced(block, m.index + m[0].length - 1);
    if (!args) continue;
    out.set(m[1], splitTop(args.inner).length);
  }
  return out;
}

/** camelCase name → argument count passed, from a bridge's `host.<name>(…)` calls. */
function callArity(source, pattern) {
  const out = new Map();
  for (const m of source.matchAll(pattern)) {
    const args = balanced(source, m.index + m[0].length - 1);
    if (!args) continue;
    const count = splitTop(args.inner).length;
    // A method called twice with different shapes is itself the bug.
    const seen = out.get(m[1]);
    out.set(m[1], seen === undefined ? count : Math.max(seen, count));
  }
  return out;
}

/**
 * The `#[uniffi::export]` FREE functions in `crates/cal-ffi/src/lib.rs`, by
 * camelCase name → argument count.
 *
 * A second family, and until this was added an unwatched one. Everything above
 * follows methods called on the host OBJECT (`host.foo(…)`); a free function is
 * called by bare name on both bridges, so none of those patterns can see it.
 * `parseAttendee` had been crossing that way since it was written, and the
 * synchronous collation functions the frontends now sort with cross the same
 * way — which is precisely the boundary this file exists to watch.
 *
 * What this half checks is Rust ↔ bindings. It caught the failure that
 * happened while the bindings were checked in: the vendoring step refreshed
 * the native library and NOT them, so Rust grew a function, Kotlin called it,
 * and `:cal-ffi:compileReleaseKotlin` died minutes into an EAS build. With the
 * bindings generated here it holds this script's reading of the exports to
 * UniFFI's.
 *
 * It does not try to find free-function CALLS in Swift. A bare call there is
 * indistinguishable from any other function call, and a pattern loose enough
 * to catch it would match half the file. Swift is covered the same way it is
 * above — through the bindings, which both platforms generate from one source.
 */
function rustFreeArity(lib) {
  const out = new Map();
  for (const m of lib.matchAll(
    /#\[uniffi::export\]\s*\n(?:\s*\/\/[^\n]*\n)*\s*pub (?:async )?fn\s+([a-z][a-z0-9_]*)\s*\(/g,
  )) {
    const args = balanced(lib, m.index + m[0].length - 1);
    if (!args) continue;
    out.set(camel(m[1]), splitTop(args.inner).length);
  }
  return out;
}

/**
 * A free function as the bindings declare it, looked up BY NAME.
 *
 * Only the backtick-quoted form counts: UniFFI writes the public API that way
 * (`` fun `parseAttendee`(…) ``) while its own plumbing is plain
 * (`internal fun setValue(…)`), so the quoting is what separates the surface
 * from the machinery. A name that appears more than once with different
 * shapes is reported rather than resolved — picking one would be inventing an
 * answer.
 */
function bindingFreeArity(bindings, name) {
  const found = new Set();
  for (const m of bindings.matchAll(
    new RegExp('\\bfun\\s+`' + name + '`\\s*\\(', 'g'),
  )) {
    const args = balanced(bindings, m.index + m[0].length - 1);
    if (args) found.add(splitTop(args.inner).length);
  }
  if (found.size === 0) return null;
  if (found.size > 1) return 'ambiguous';
  return [...found][0];
}

if (!process.argv.includes('--use-existing')) {
  generateKotlinBindings();
} else if (!existsSync(BINDINGS)) {
  console.error(
    `--use-existing, but there are no Kotlin bindings at
  ${BINDINGS}
` +
      'Generate them first (node mobile/scripts/kotlin-bindings.mjs), or run without the flag.',
  );
  process.exit(1);
}

const rust = rustArity(readFileSync(RUST, 'utf8'));
const bindingsText = readFileSync(BINDINGS, 'utf8');
const declared = bindingArity(bindingsText);
const rustFree = rustFreeArity(readFileSync(LIB, 'utf8'));
// The module, and the job that sends without it (`PendingWorker.kt`).
const kotlin = callArity(
  nativeSources('kotlin').join('\n'),
  /\bhost\.`?([A-Za-z][A-Za-z0-9_]*)`?\s*\(/g,
);
const swift = callArity(
  readFileSync(SWIFT, 'utf8'),
  /\bself\.host\.([A-Za-z][A-Za-z0-9_]*)\s*\(/g,
);

const problems = [];

for (const [name, count] of rustFree) {
  const declaredFree = bindingFreeArity(bindingsText, name);
  if (declaredFree === null) {
    problems.push(
      `crates/cal-ffi exports the free function ${name}(), which the generated ` +
        'bindings do not declare — they came from another source, or this check ' +
        'reads the export differently from UniFFI',
    );
    continue;
  }
  if (declaredFree === 'ambiguous') {
    problems.push(
      `the generated bindings declare ${name}() more than once with different ` +
        'shapes, so this check cannot say which one a bridge would reach',
    );
    continue;
  }
  if (declaredFree !== count) {
    problems.push(
      `the generated bindings declare ${name}() with ${declaredFree} argument(s), ` +
        `but crates/cal-ffi declares ${count} — the bindings came from another source`,
    );
  }
}

for (const [name, count] of kotlin) {
  if (!declared.has(name)) {
    problems.push(
      `the Android bridge calls host.${name}(), which the generated bindings do not declare`,
    );
    continue;
  }
  if (declared.get(name) !== count) {
    problems.push(
      `the Android bridge passes ${count} argument(s) to host.${name}(), ` +
        `but the generated bindings declare ${declared.get(name)}`,
    );
  }
}

for (const [name, count] of new Map([...kotlin, ...swift])) {
  if (!rust.has(name)) {
    problems.push(
      `a bridge calls host.${name}(), which is not in the exported Rust impl — ` +
        'either it was renamed or it is not exported over UniFFI',
    );
    continue;
  }
  if (rust.get(name) !== count) {
    const which = kotlin.get(name) === count ? 'Android' : 'iOS';
    problems.push(
      `the ${which} bridge passes ${count} argument(s) to host.${name}(), ` +
        `but crates/cal-ffi declares ${rust.get(name)}`,
    );
  }
}

for (const [name, count] of declared) {
  if (!rust.has(name)) continue;
  if (rust.get(name) !== count) {
    problems.push(
      `the generated bindings declare host.${name}() with ${count} argument(s), ` +
        `but crates/cal-ffi declares ${rust.get(name)} — the bindings came from another source`,
    );
  }
}

/**
 * A source with its comments blanked out and its strings kept, or with the
 * contents of its strings blanked too (`strings: 'blank'`). Block comments nest
 * in Kotlin and Swift, not in TypeScript. Blanking keeps every line and column
 * where it was, so an index into one form is an index into the other.
 *
 * A registration that was commented out still compiles on both platforms, and
 * a name inside a comment is nothing JavaScript can call.
 */
function withoutComments(text, { nested, strings = 'keep' }) {
  const blank = (s) => s.replace(/[^\n]/g, ' ');
  const literal = (s, open, close) =>
    strings === 'blank'
      ? s.slice(0, open) + blank(s.slice(open, s.length - close)) + s.slice(s.length - close)
      : s;
  let out = '';
  let i = 0;
  while (i < text.length) {
    if (text.startsWith('"""', i)) {
      const end = text.indexOf('"""', i + 3);
      const stop = end < 0 ? text.length : end + 3;
      out += literal(text.slice(i, stop), 3, end < 0 ? 0 : 3);
      i = stop;
    } else if (text[i] === '"' || text[i] === "'" || text[i] === '`') {
      const quote = text[i];
      let j = i + 1;
      while (j < text.length && text[j] !== quote && (text[j] !== '\n' || quote === '`')) {
        j += text[j] === '\\' ? 2 : 1;
      }
      out += literal(text.slice(i, j + 1), 1, j < text.length ? 1 : 0);
      i = j + 1;
    } else if (text.startsWith('//', i)) {
      const end = text.indexOf('\n', i);
      const stop = end < 0 ? text.length : end;
      out += blank(text.slice(i, stop));
      i = stop;
    } else if (text.startsWith('/*', i)) {
      let depth = 1;
      let j = i + 2;
      while (j < text.length && depth > 0) {
        if (nested && text.startsWith('/*', j)) {
          depth += 1;
          j += 2;
        } else if (text.startsWith('*/', j)) {
          depth -= 1;
          j += 2;
        } else j += 1;
      }
      out += blank(text.slice(i, j));
      i = j;
    } else {
      out += text[i];
      i += 1;
    }
  }
  return out;
}

/** The text inside the brace at `open` and its match. */
function braced(text, open) {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    if (text[i] === '{') depth += 1;
    else if (text[i] === '}') {
      depth -= 1;
      if (depth === 0) return text.slice(open + 1, i);
    }
  }
  return null;
}

/** A declared return type: names, generics, arrays and unions, and nothing else. */
const isReturnType = (text) =>
  /^[\w$.[\]]+(?: ?\| ?[\w$.[\]]+)*$/.test(text.replace(/<[^<>]*(?:<[^<>]*>[^<>]*)*>/g, ''));

/**
 * The functions JavaScript can call, as `CalFfiModule.ts` declares them:
 * `members` maps a name to its parameter count, whether it returns a Promise,
 * and its return type. Only the body of `declare class CalFfiModule` counts;
 * the events type above it is not callable.
 *
 * Everything above follows calls INTO Rust. A free function such as
 * `seriesShift` is registered in each native module and called there by bare
 * name, which none of those patterns see: a module that forgot to register it
 * passed this check, and TypeScript trusts the declaration, so the gap showed
 * only on the phone, as "CalFfi.seriesShift is not a function".
 *
 * A member has to be one this reads — a method, `name(args): Result;`, or a
 * property holding a function, `name: (args) => Result;`. Anything else goes
 * into `unreadable` with its text instead of being skipped: a declaration the
 * check cannot read is one it cannot hold the native modules to.
 */
function declaredFunctions(ts) {
  const source = withoutComments(ts, { nested: false });
  const marker = source.search(/\bdeclare class CalFfiModule\b/);
  const body = marker < 0 ? null : braced(source, source.indexOf('{', marker));
  if (body === null) {
    console.error(
      'Could not find the body of `declare class CalFfiModule` in\n  ' +
        TS_MODULE +
        '\nThe check cannot run, which is a failure and not a pass.',
    );
    process.exit(1);
  }
  const members = new Map();
  const unreadable = [];
  let depth = 0;
  let current = '';
  const chunks = [];
  for (const c of body) {
    if (c === '(' || c === '{' || c === '[') depth += 1;
    if (c === ')' || c === '}' || c === ']') depth -= 1;
    if (c === ';' && depth === 0) {
      chunks.push(current);
      current = '';
    } else current += c;
  }
  chunks.push(current);
  for (const chunk of chunks) {
    const text = chunk.replace(/\s+/g, ' ').trim();
    if (text === '') continue;
    const head = /^([A-Za-z_$][\w$]*) ?(<[^()]*>)? ?([(:])/.exec(text);
    let signature = null;
    if (head !== null && head[3] === '(') {
      const args = balanced(text, head[0].length - 1);
      const ret = args && /^ ?: ?(.+)$/.exec(text.slice(args.end));
      if (ret) signature = { args: args.inner, returns: ret[1] };
    } else if (head !== null && !head[2]) {
      const rest = text.slice(head[0].length).trimStart();
      const args = rest.startsWith('(') ? balanced(rest, 0) : null;
      const ret = args && /^ ?=> ?(.+)$/.exec(rest.slice(args.end));
      if (ret) signature = { args: args.inner, returns: ret[1] };
    }
    const params = signature && splitTop(signature.args);
    if (
      signature === null ||
      !isReturnType(signature.returns) ||
      params.some((p) => !/^[A-Za-z_$][\w$]* ?: ?\S/.test(p))
    ) {
      unreadable.push({ name: head?.[1] ?? null, text });
      continue;
    }
    members.set(head[1], {
      params: params.length,
      async: /^Promise</.test(signature.returns),
      returns: signature.returns,
    });
  }
  return { members, unreadable };
}

/**
 * The parameters a native closure takes from JavaScript, or `null` when this
 * cannot read them. expo's trailing `Promise` parameter is not one JavaScript
 * passes. A closure that opens straight into its body takes none.
 *
 *   Kotlin: `{ inputJson: String -> … }`, `{ -> … }`, `{ host.foo() }`
 *   Swift:  `{ (inputJson: String) -> String in … }`, `{ self.host.foo() }`
 */
function closureParams(after, language) {
  let list = null;
  if (language === 'kotlin') {
    const param = String.raw`[A-Za-z_]\w*\s*:\s*[A-Za-z_][\w.]*(?:<[^{}()]*?>)?\??`;
    const typed = new RegExp(String.raw`^\s*(?:(${param}(?:\s*,\s*${param})*)\s*)?->`).exec(after);
    if (typed) list = typed[1] ? splitTop(typed[1]) : [];
    else if (/^\s*[A-Za-z_]\w*(?:\s*,\s*[A-Za-z_]\w*)*\s*->/.test(after)) return null;
    else list = [];
  } else {
    const open = /^\s*\(/.exec(after);
    const args = open && balanced(after, open[0].length - 1);
    if (args && /^\s*(?:async\s+)?(?:throws\s+)?(?:->[^{}]*?)?\s*\bin\b/.test(after.slice(args.end))) {
      list = splitTop(args.inner);
      if (list.some((p) => !/^(?:[A-Za-z_]\w*\s+)?[A-Za-z_]\w*\s*:\s*\S/.test(p))) return null;
    } else if (/^\s*[A-Za-z_]\w*(?:\s*,\s*[A-Za-z_]\w*)*\s+in\b/.test(after)) return null;
    else list = [];
  }
  return list.filter((p) => !/:\s*Promise\s*$/.test(p)).length;
}

/**
 * name → every registration of it in one native module: `Function("…")` or
 * `AsyncFunction("…")`, how many parameters its closure takes from
 * JavaScript (`null`: unreadable), and the queue it runs on (`queue`, see
 * `queueAfter`).
 *
 * Registrations are expected in the module file itself. Moving some into a
 * helper file reports them as missing, loudly, rather than passing. One
 * written any other way (a name of other characters, a template, type
 * arguments, the closure inside the parentheses) is not read here;
 * `unreadableRegistrations` names it instead.
 */
function registeredFunctions(source, language) {
  const code = withoutComments(source, { nested: true });
  const bare = codeOnly(source);
  const out = new Map();
  for (const m of code.matchAll(/\b(Async)?Function\s*\(\s*"([A-Za-z0-9_]+)"\s*\)\s*(\{)?/g)) {
    const params = m[3] ? closureParams(code.slice(m.index + m[0].length), language) : null;
    const queue = m[3] ? queueAfter(bare, m.index + m[0].length - 1) : null;
    out.set(m[2], [...(out.get(m[2]) ?? []), { async: Boolean(m[1]), params, queue }]);
  }
  return out;
}

/**
 * The queue a registration whose closure opens at `open` runs on: the name
 * given to `.runOnQueue(…)` right after the closure, or `"default"`, expo's
 * own serial queue. Read in `bare` (comments and strings blanked), so a brace
 * inside a string does not end the closure early. `null` when the closure
 * never closes.
 */
function queueAfter(bare, open) {
  const body = braced(bare, open);
  if (body === null) return null;
  const after = bare.slice(open + body.length + 2);
  return /^\s*\.runOnQueue\s*\(\s*([A-Za-z_]\w*)\s*\)/.exec(after)?.[1] ?? 'default';
}

/**
 * A registration as either module writes it, whatever its name looks like:
 * `Function(` or `AsyncFunction(`, with or without type arguments, in code. It
 * is looked for with comments and string contents blanked (`codeOnly`), so a
 * message that mentions one is not one, and `return@AsyncFunction` is a label.
 * A call with a receiver, `b.Function(` or `this.AsyncFunction(`, still is one.
 * `registeredFunctions` reads only the plain form, `READABLE_REGISTRATION`.
 */
const REGISTRATION = /(?<![\w@])(?:Async)?Function\s*(?:<[^(){};]*>)?\s*\(/g;
const READABLE_REGISTRATION = /^(Async)?Function\s*\(\s*"([A-Za-z0-9_]+)"\s*\)/;
const codeOnly = (source) => withoutComments(source, { nested: true, strings: 'blank' });
const lineAt = (code, index) => code.slice(0, index).split('\n').length;

/**
 * The lines of registrations `registeredFunctions` cannot read. Each would be a
 * function JavaScript can call that no declaration is held to, so it is named
 * rather than skipped.
 */
function unreadableRegistrations(source) {
  const code = withoutComments(source, { nested: true });
  const bare = codeOnly(source);
  return [...bare.matchAll(REGISTRATION)]
    .filter((m) => !READABLE_REGISTRATION.test(code.slice(m.index)))
    .map((m) => lineAt(bare, m.index));
}

const declaredSurface = declaredFunctions(readFileSync(TS_MODULE, 'utf8'));
const MODULE = { android: 'Android', ios: 'iOS' };
const nativeModules = new Map([
  ['android', registeredFunctions(readFileSync(KOTLIN, 'utf8'), 'kotlin')],
  ['ios', registeredFunctions(readFileSync(SWIFT, 'utf8'), 'swift')],
]);

/**
 * Functions only one platform has, each named with its reason. Their callers
 * guard on `Platform.OS`. A name listed here that turns up on both platforms, or
 * that is no longer declared, is reported too: an exception nobody needs any
 * more is how a real gap would hide behind it.
 */
const ONLY_ON = new Map([
  ['enableBackgroundRefresh', ['ios', 'the short BGAppRefreshTask wake-up exists only on iOS']],
  ['disableBackgroundRefresh', ['ios', 'cancels that iOS-only wake-up']],
  ['holdBackgroundTime', ['ios', 'Android does not suspend an app the moment it is left']],
  ['releaseBackgroundTime', ['ios', 'gives that iOS-only time back']],
  ['planPendingSend', ['android', 'a WorkManager job; iOS wakes no app for a network']],
  ['writeVoicePickers', ['ios', 'feeds the Siri intents, which exist only on iOS']],
  ...[
    'liveActivitySupportJson',
    'liveActivityListJson',
    'liveActivityStart',
    'liveActivitySchedule',
    'liveActivityUpdate',
    'liveActivityEnd',
    'liveActivityEnds',
  ].map((name) => [name, ['ios', 'ActivityKit; Android shows its live notification natively']]),
  ...[
    'liveActivityHandOver',
    'liveActivityClear',
    'liveActivityPromotionJson',
    'openLiveActivityPromotionSettings',
  ].map((name) => [name, ['android', 'the native ongoing notification; iOS uses ActivityKit']]),
  [
    'takeIncomingFileJson',
    ['android', 'a shared or opened file arrives as an Android intent; iOS hands it to Linking'],
  ],
  [
    'takeLaunchLink',
    ['android', 'once per launch intent; iOS reads its launch link from expo-linking'],
  ],
]);

/** What JavaScript can call and what the native modules register, kept apart
 *  from `problems`: regenerating bindings fixes none of these. */
const surface = [];
const unreadableNames = new Set(declaredSurface.unreadable.map((u) => u.name));

for (const { text } of declaredSurface.unreadable) {
  surface.push(
    `CalFfiModule.ts has a member this check cannot read, so it cannot hold the ` +
      `native modules to it: "${text.length > 80 ? `${text.slice(0, 77)}...` : text}"`,
  );
}
/**
 * The registrations that call the host without `hostCoded` or `groupCoded`,
 * the coder built on it (decision 273): an error of the Rust host would reach
 * JavaScript in its raw native shape, without the desktop's code, and a core
 * error's object would not be the message the core's reader
 * (`shellErrorRead`) reads. Read with comments and strings blanked.
 */
function unwrappedHostCalls(source, language) {
  const code = codeOnly(source);
  const host = language === 'kotlin' ? /(?<![\w.])host\./ : /\bself\.host\./;
  const out = [];
  for (const m of code.matchAll(/\bAsyncFunction\s*\(\s*"[^"\n]*"\s*\)\s*\{/g)) {
    const body = braced(code, m.index + m[0].length - 1);
    if (body === null) continue;
    if (host.test(body) && !/\b(?:hostCoded|groupCoded)\b/.test(body)) {
      const name = /"(\w+)"/.exec(source.slice(m.index, m.index + m[0].length));
      out.push(name ? `${name[1]}()` : `the registration on line ${lineAt(code, m.index)}`);
    }
  }
  return out;
}

/**
 * The variants of `StoreError` (crates/cal-ffi/src/lib.rs), each error the
 * Rust host can throw. Read with comments and strings blanked.
 */
function storeErrorVariants(lib) {
  const code = codeOnly(lib);
  const m = /\bpub\s+enum\s+StoreError\s*\{/.exec(code);
  if (m === null) return null;
  const body = braced(code, m.index + m[0].length - 1);
  if (body === null) return null;
  const variants = new Set();
  let depth = 0;
  let start = 0;
  for (let i = 0; i <= body.length; i += 1) {
    const c = body[i];
    if (c === '{' || c === '(') depth += 1;
    else if (c === '}' || c === ')') depth -= 1;
    else if ((c === ',' && depth === 0) || i === body.length) {
      const name = /^\s*(?:#\[[^\]]*\]\s*)*([A-Z]\w*)/.exec(body.slice(start, i));
      if (name !== null) variants.add(name[1]);
      start = i + 1;
    }
  }
  return variants;
}

/**
 * The `StoreError` variants a platform's `hostCoded` gives an arm, and the
 * body they sit in, or null when its `hostCoded` cannot be found: the arms of
 * the first `when (e)` (Kotlin, `is StoreException.X`) or `switch error`
 * (Swift, `.X` in a `case`) after its name.
 */
function hostCodedArms(source, language) {
  const code = codeOnly(source);
  const head =
    language === 'kotlin' ? /\bfun\s*<T>\s*hostCoded\s*\(/ : /\bfunc\s+hostCoded\s*<T>\s*\(/;
  const named = head.exec(code);
  if (named === null) return null;
  const dispatch = language === 'kotlin' ? /\bwhen\s*\(\s*e\s*\)\s*\{/g : /\bswitch\s+error\s*\{/g;
  dispatch.lastIndex = named.index;
  const m = dispatch.exec(code);
  if (m === null) return null;
  const body = braced(code, m.index + m[0].length - 1);
  if (body === null) return null;
  const arms = new Set();
  if (language === 'kotlin') {
    for (const arm of body.matchAll(/\bis\s+StoreException\.([A-Z]\w*)/g)) arms.add(arm[1]);
  } else {
    for (const line of body.matchAll(/\bcase\b([^:\n]*):/g)) {
      for (const arm of line[1].matchAll(/\.([A-Z]\w*)\b/g)) arms.add(arm[1]);
    }
  }
  return { arms, body };
}

/**
 * The one arm every core error passes on the phone, handing on its own code
 * and detail as they came (`map_store_err`): a code written in here would
 * turn every refusal into that code. Read in the body of `hostCoded` itself,
 * with comments and strings blanked, so a copy elsewhere cannot stand in.
 */
const CORE_ARM = {
  kotlin: /\bis\s+StoreException\.Core\s*->\s*CodedException\(\s*e\.code\s*,\s*e\.detail\s*,\s*e\s*\)/,
  swift:
    /\bcase\s+let\s+\.Core\(\s*(\w+)\s*,\s*(\w+)\s*\)\s*:\s*throw\s+EventCodedError\(\s*code:\s*\1\s*,\s*detail:\s*\2\s*\)/,
};

/**
 * Every error the Rust host throws needs an arm in both `hostCoded`s, or it
 * reaches JavaScript without its code (decision 273). Swift compiles first in
 * TestFlight, after the merge, so this is the one check before it.
 */
const storeErrors = storeErrorVariants(readFileSync(LIB, 'utf8'));
if (storeErrors === null || storeErrors.size === 0) {
  surface.push('this check cannot find the variants of StoreError in crates/cal-ffi/src/lib.rs');
}
for (const [platform, file, language] of [
  ['android', KOTLIN, 'kotlin'],
  ['ios', SWIFT, 'swift'],
]) {
  const coded = hostCodedArms(readFileSync(file, 'utf8'), language);
  if (coded === null) {
    surface.push(`this check cannot find hostCoded in the ${MODULE[platform]} module`);
    continue;
  }
  const { arms, body } = coded;
  for (const variant of storeErrors ?? []) {
    if (!arms.has(variant)) {
      surface.push(
        `the ${MODULE[platform]} module's hostCoded has no arm for StoreError::${variant}, ` +
          'so that error reaches JavaScript without its code (decision 273)',
      );
    }
  }
  for (const arm of arms) {
    if (storeErrors !== null && !storeErrors.has(arm)) {
      surface.push(
        `the ${MODULE[platform]} module's hostCoded names StoreError::${arm}, ` +
          'which crates/cal-ffi/src/lib.rs does not declare',
      );
    }
  }
  if (!CORE_ARM[language].test(body)) {
    surface.push(
      `the ${MODULE[platform]} module's hostCoded does not hand StoreError::Core on as it ` +
        'came, its own code and detail: every core error on the phone passes that one arm',
    );
  }
}

for (const [platform, file, language] of [
  ['android', KOTLIN, 'kotlin'],
  ['ios', SWIFT, 'swift'],
]) {
  for (const name of unwrappedHostCalls(readFileSync(file, 'utf8'), language)) {
    surface.push(
      `the ${MODULE[platform]} module's ${name} calls the host without hostCoded, so ` +
        'its errors reach JavaScript without their code (decision 273)',
    );
  }
  for (const line of unreadableRegistrations(readFileSync(file, 'utf8'))) {
    surface.push(
      `the ${MODULE[platform]} module registers a function on line ${line} that this ` +
        'check cannot read, so it cannot hold it to CalFfiModule.ts: write it as ' +
        'Function("name") { ... } or AsyncFunction("name") { ... }, with a name of ' +
        'letters, digits and underscores, no type arguments, and the closure after ' +
        'the parentheses',
    );
  }
}
for (const [platform, registered] of nativeModules) {
  const where = `the ${MODULE[platform]} module`;
  for (const name of declaredSurface.members.keys()) {
    if (ONLY_ON.has(name) && ONLY_ON.get(name)[0] !== platform) continue;
    if (!registered.has(name)) {
      surface.push(`CalFfiModule.ts declares ${name}(), which ${where} does not register`);
    }
  }
  for (const [name, found] of registered) {
    if (found.length > 1) surface.push(`${where} registers ${name}() ${found.length} times`);
    const fn = declaredSurface.members.get(name);
    if (fn === undefined) {
      if (!unreadableNames.has(name)) {
        surface.push(`${where} registers ${name}(), which CalFfiModule.ts does not declare`);
      }
      continue;
    }
    const [registration] = found;
    if (registration.async !== fn.async) {
      surface.push(
        fn.async
          ? `CalFfiModule.ts declares that ${name}() returns ${fn.returns}, but ${where} ` +
              'registers it with Function, so JavaScript gets no Promise'
          : `CalFfiModule.ts declares that ${name}() returns ${fn.returns}, but ${where} ` +
              'registers it with AsyncFunction, so JavaScript gets a Promise',
      );
    }
    if (registration.params === null) {
      surface.push(
        `this check cannot read the parameters ${where} gives ${name}() — ` +
          'write each one with its type',
      );
    } else if (registration.params !== fn.params) {
      surface.push(
        `CalFfiModule.ts declares ${name}() with ${fn.params} parameter(s), ` +
          `but ${where} takes ${registration.params}`,
      );
    }
  }
}
/**
 * Functions that run on a different queue on each platform, each with its
 * reason. A listed function that runs on the same queue on both again is
 * reported, as with `ONLY_ON`.
 */
const QUEUE_DIFFERS = new Map([
  [
    'requestDeviceCalendarAccess',
    'on iOS it shows the OS prompt and blocks until it is answered (accessQueue); ' +
      'on Android it only reports the permission, PermissionsAndroid asks',
  ],
]);

/**
 * The queue each async function runs on, by the name both modules give it:
 * `readQueue` in Swift and `readScope` in Kotlin are both `read`. A slow call
 * on expo's default queue holds up every other call there, so where each
 * function runs is chosen once, the same in CalFfiModule.swift and
 * CalFfiModule.kt (see the comments over `slowQueue` and `slowScope`).
 * Neither compiler sees the other platform, and the Swift module is compiled
 * only in an XCFramework build, so a queue that is not declared is caught
 * here too.
 */
const QUEUE_SUFFIX = { android: 'Scope', ios: 'Queue' };
const QUEUE_KEYWORD = { android: 'val', ios: 'let' };
const queueSources = new Map([
  ['android', codeOnly(readFileSync(KOTLIN, 'utf8'))],
  ['ios', codeOnly(readFileSync(SWIFT, 'utf8'))],
]);
const queueOf = new Map([
  ['android', new Map()],
  ['ios', new Map()],
]);
for (const [platform, registered] of nativeModules) {
  const where = `the ${MODULE[platform]} module`;
  const suffix = QUEUE_SUFFIX[platform];
  for (const [name, [registration]] of registered) {
    if (!registration.async) continue;
    const { queue } = registration;
    if (queue === null) {
      surface.push(`this check cannot find the end of ${name}() in ${where}, so not its queue`);
    } else if (queue === 'default') {
      queueOf.get(platform).set(name, 'default');
    } else if (!queue.endsWith(suffix) || queue === suffix) {
      surface.push(
        `${where} runs ${name}() on ${queue}; its queues are named like slow${suffix}`,
      );
    } else if (
      !new RegExp(String.raw`\b${QUEUE_KEYWORD[platform]}\s+${queue}\s*=`).test(
        queueSources.get(platform),
      )
    ) {
      surface.push(`${where} runs ${name}() on ${queue}, which it does not declare`);
    } else {
      queueOf.get(platform).set(name, queue.slice(0, -suffix.length));
    }
  }
}
for (const [name, android] of queueOf.get('android')) {
  const ios = queueOf.get('ios').get(name);
  if (ios === undefined) continue;
  if (ios !== android && !QUEUE_DIFFERS.has(name)) {
    surface.push(
      `${name}() runs on the ${ios} queue on iOS but on the ${android} queue on Android`,
    );
  }
  if (ios === android && QUEUE_DIFFERS.has(name)) {
    surface.push(
      `${name}() is listed in QUEUE_DIFFERS, but runs on the ${ios} queue on both platforms`,
    );
  }
}
for (const name of QUEUE_DIFFERS.keys()) {
  if (!queueOf.get('android').has(name) || !queueOf.get('ios').has(name)) {
    surface.push(`${name}() is listed in QUEUE_DIFFERS, but not both modules register it`);
  }
}

for (const [name, [platform]] of ONLY_ON) {
  if (!declaredSurface.members.has(name)) {
    surface.push(
      `${name}() is listed as ${MODULE[platform]} only, but CalFfiModule.ts no longer declares it`,
    );
  }
  const other = platform === 'ios' ? 'android' : 'ios';
  if (nativeModules.get(other).has(name)) {
    surface.push(
      `${name}() is listed as ${MODULE[platform]} only, but ` +
        `the ${MODULE[other]} module registers it too`,
    );
  }
}

/**
 * The callback interfaces Rust calls INTO, `#[uniffi::export(with_foreign)]`
 * traits, by name → camelCase method → argument count (`self` does not count).
 *
 * The other direction from everything above, and until this was added an
 * unwatched one. A method added to such a trait has to be implemented by a
 * class on each platform, and CI compiles neither: Kotlin first fails
 * minutes into an EAS build, Swift only in the XCFramework workflow. The
 * device calendar bridge gained `accessStatus` this way.
 */
function foreignTraits(rust) {
  const out = new Map();
  for (const m of rust.matchAll(
    /#\[uniffi::export\(with_foreign\)\]\s*\n\s*pub trait\s+([A-Za-z][A-Za-z0-9_]*)[^{]*\{/g,
  )) {
    const body = braced(rust, m.index + m[0].length - 1);
    if (body === null) continue;
    const methods = new Map();
    for (const f of body.matchAll(/\bfn\s+([a-z][a-z0-9_]*)\s*\(/g)) {
      const args = balanced(body, f.index + f[0].length - 1);
      if (!args) continue;
      const params = splitTop(args.inner).filter(
        (p) => !/^(?:&(?:mut )?)?self$/.test(p.replace(/^&\s*/, '&')),
      );
      methods.set(camel(f[1]), params.length);
    }
    out.set(m[1], methods);
  }
  return out;
}

/**
 * Every class in `sources` that declares conformance to `trait`, by class name
 * → camelCase method → argument count. Kotlin methods are the `override fun`s;
 * Swift ones every `func` in the class body.
 */
function implementations(sources, trait, language) {
  const out = new Map();
  const conformance =
    language === 'kotlin'
      ? /\bclass\s+([A-Za-z_]\w*)\s*(?:\([^{]*?\))?\s*:\s*([^{]*)\{/g
      : /\bclass\s+([A-Za-z_]\w*)\s*:\s*([^{]*)\{/g;
  const method =
    language === 'kotlin'
      ? /\boverride\s+fun\s+`?([A-Za-z_]\w*)`?\s*\(/g
      : /\bfunc\s+([A-Za-z_]\w*)\s*\(/g;
  for (const source of sources) {
    const code = withoutComments(source, { nested: true });
    for (const m of code.matchAll(conformance)) {
      if (!new RegExp(String.raw`(?:^|[\s,.])${trait}\b`).test(m[2])) continue;
      const body = braced(code, m.index + m[0].length - 1);
      if (body === null) continue;
      const methods = new Map();
      for (const f of body.matchAll(method)) {
        const args = balanced(body, f.index + f[0].length - 1);
        if (args) methods.set(f[1], splitTop(args.inner).length);
      }
      out.set(m[1], methods);
    }
  }
  return out;
}

const traits = foreignTraits(readFileSync(RUST, 'utf8'));
const traitSources = { kotlin: nativeSources('kotlin'), swift: nativeSources('swift') };
for (const [trait, methods] of traits) {
  for (const [language, label] of [
    ['kotlin', 'Android'],
    ['swift', 'iOS'],
  ]) {
    const classes = implementations(traitSources[language], trait, language);
    if (classes.size === 0) {
      problems.push(`no ${label} class implements ${trait}, which Rust calls into`);
      continue;
    }
    for (const [cls, implemented] of classes) {
      for (const [name, count] of methods) {
        if (!implemented.has(name)) {
          problems.push(`the ${label} class ${cls} does not implement ${trait}.${name}()`);
        } else if (implemented.get(name) !== count) {
          problems.push(
            `the ${label} class ${cls} implements ${trait}.${name}() with ` +
              `${implemented.get(name)} argument(s), but crates/cal-ffi declares ${count}`,
          );
        }
      }
    }
  }
}
const traitMethods = [...traits.values()].reduce((n, m) => n + m.size, 0);

/**
 * How many registrations each method of the Android module holds:
 * `definition()` and every `ModuleDefinitionBuilder` extension declared in it.
 *
 * The JVM caps one method's bytecode at 64 KB, and expo inlines each
 * `Function`/`AsyncFunction` registration into the method it sits in. CI
 * compiles no Kotlin, so a method that outgrew the cap was found at
 * `:cal-ffi:compileReleaseKotlin`, minutes into an EAS build ("Method too
 * large: CalFfiModule.definition"): with 140 registrations once, and with 130
 * after the first split, because new registrations kept landing in
 * definition() itself while the groups lifted out barely changed. 127 built.
 * Registrations are not all the same size, so the count is a proxy, kept
 * well under the smallest one that failed.
 */
const MAX_REGISTRATIONS_PER_METHOD = 70;

/**
 * `methods`: each method by name and line, with the registrations whose
 * innermost method it is. `outside`: the lines of registrations in none of
 * them. `nested`: methods declared inside another one.
 *
 * By position, not by comparing totals: a group counted twice and another
 * counted not at all would cancel out in a sum. And by line, not by name: two
 * classes in the file may each have a method of the same name.
 */
function registrationGroups(source) {
  const code = codeOnly(source);
  const methods = [];
  for (const m of code.matchAll(
    /\b(?:override\s+fun\s+(definition)\s*\(\s*\)\s*=\s*ModuleDefinition|fun\s+ModuleDefinitionBuilder\.([A-Za-z_]\w*)\s*\(\s*\))\s*\{/g,
  )) {
    const open = m.index + m[0].length - 1;
    const body = braced(code, open);
    if (body === null) continue;
    methods.push({
      name: m[1] ?? m[2],
      line: lineAt(code, m.index),
      open,
      close: open + body.length + 1,
      count: 0,
    });
  }
  const outside = [];
  for (const r of code.matchAll(REGISTRATION)) {
    const around = methods.filter((x) => x.open < r.index && r.index < x.close);
    if (around.length === 0) outside.push(lineAt(code, r.index));
    else around.reduce((a, b) => (b.open > a.open ? b : a)).count += 1;
  }
  const nested = methods.filter((x) =>
    methods.some((y) => y !== x && y.open < x.open && x.close <= y.close),
  );
  return { methods, outside, nested };
}

const kotlinGroups = registrationGroups(readFileSync(KOTLIN, 'utf8'));
/** A method of the Android module too large to compile, kept apart from
 *  `problems` and `surface`: neither regenerating nor declaring fixes it. */
const methodSize = [];
/** Registrations whose method this check cannot tell, so it cannot size it. */
const methodLayout = [];
for (const { name, line, count } of kotlinGroups.methods) {
  if (count > MAX_REGISTRATIONS_PER_METHOD) {
    methodSize.push(
      `${name}() on line ${line} of the Android module holds ${count} registrations, ` +
        `more than the ${MAX_REGISTRATIONS_PER_METHOD} one method may hold`,
    );
  }
}
if (kotlinGroups.outside.length > 0) {
  methodLayout.push(
    `the Android module registers functions on line(s) ${kotlinGroups.outside.join(', ')}, ` +
      'outside definition() and every ModuleDefinitionBuilder extension this check can ' +
      'read, so it cannot tell how large the method holding them is',
  );
}
for (const { name, line } of kotlinGroups.nested) {
  methodLayout.push(
    `${name}() on line ${line} is declared inside another method of the Android ` +
      'module, so this check cannot tell which method its registrations weigh on',
  );
}

/**
 * The access status each bridge's `accessStatus()` writes, held to the keys of
 * its platform's samples in `shared/contracts/deviceAccessStatus.json`, both
 * ways, by path: the flags inside `granted_this_run` are named like the
 * top-level keys, so `granted_this_run.events` missing would not show by name.
 *
 * Rust's test reads the same samples, so this closes the other end: nothing
 * here compiles Swift or runs either writer. A key spelled differently in a
 * writer is ignored by Rust without a word, and its `#[serde(default)]` reads
 * as "nothing granted this run" — the reminders iOS stated as never asked
 * after granting them would be withheld again (decision 187). A key the
 * contract does not know is one Rust does not read either.
 */
const ACCESS_CONTRACT = join(root, 'shared/contracts/deviceAccessStatus.json');
const ACCESS_WRITERS = {
  ios: {
    label: 'iOS',
    file: join(NATIVE_DIR.swift, 'IosDeviceEventStore.swift'),
    header: /\bfunc\s+accessStatus\s*\(\s*\)\s*->\s*String\s*\{/,
    paths: swiftKeyPaths,
  },
  android: {
    label: 'Android',
    file: join(NATIVE_DIR.kotlin, 'AndroidDeviceCalendar.kt'),
    header: /\bfun\s+accessStatus\s*\(\s*\)\s*:\s*String\s*\{/,
    paths: kotlinKeyPaths,
  },
};

/** Every key path of a JSON object: `events`, `granted_this_run.events`. */
function jsonKeyPaths(value, into = new Set(), prefix = '') {
  if (value && typeof value === 'object' && !Array.isArray(value)) {
    for (const [key, inner] of Object.entries(value)) {
      const path = prefix ? `${prefix}.${key}` : key;
      into.add(path);
      jsonKeyPaths(inner, into, path);
    }
  }
  return into;
}

/** The index just past the string literal opening at `open`. */
function pastString(text, open) {
  let i = open + 1;
  while (i < text.length && text[i] !== '"') i += text[i] === '\\' ? 2 : 1;
  return i + 1;
}

/** The innermost key path an open bracket belongs to, if any. */
const contextOf = (stack) => [...stack].reverse().find(Boolean) ?? '';
const joined = (context, key) => (context ? `${context}.${key}` : key);

/**
 * The key paths a Swift dictionary literal writes: `"events": …` at the top,
 * `"granted_this_run": ["events": …]` one level down. A key's value that opens
 * a literal (`[`) makes the key the context of what that literal holds; any
 * other value is `opaque`: a variable holding a dictionary is not followed.
 */
function swiftKeyPaths(body) {
  const paths = new Set();
  const opaque = new Set();
  const stack = [];
  let pending = null;
  for (let i = 0; i < body.length; ) {
    if (body[i] === '"') {
      const key = /^"([A-Za-z_]\w*)"\s*:/.exec(body.slice(i));
      if (key) {
        const path = joined(contextOf(stack), key[1]);
        paths.add(path);
        pending = /^\s*\[/.test(body.slice(i + key[0].length)) ? path : null;
        if (pending === null) opaque.add(path);
        i += key[0].length;
      } else {
        i = pastString(body, i);
      }
      continue;
    }
    if (body[i] === '[') {
      stack.push(pending);
      pending = null;
    } else if (body[i] === ']') {
      stack.pop();
    }
    i += 1;
  }
  return { paths, opaque };
}

/**
 * The key paths a Kotlin `JSONObject().put("events", …)` chain writes. A
 * `.put` whose value is another `JSONObject().put(…)` chain makes its key the
 * context of what that chain puts; any other value is `opaque`, as in
 * `swiftKeyPaths`.
 */
function kotlinKeyPaths(body) {
  const paths = new Set();
  const opaque = new Set();
  const stack = [];
  for (let i = 0; i < body.length; ) {
    if (body[i] === '"') {
      i = pastString(body, i);
      continue;
    }
    const put = /^\.put\(\s*"([A-Za-z_]\w*)"/.exec(body.slice(i));
    if (put) {
      const path = joined(contextOf(stack), put[1]);
      paths.add(path);
      if (!/^\s*,\s*JSONObject\s*\(\s*\)/.test(body.slice(i + put[0].length))) opaque.add(path);
      stack.push(path);
      i += put[0].length;
      continue;
    }
    if (body[i] === '(') stack.push(null);
    else if (body[i] === ')') stack.pop();
    i += 1;
  }
  return { paths, opaque };
}

function accessStatusKeys() {
  const out = [];
  const samples = JSON.parse(readFileSync(ACCESS_CONTRACT, 'utf8')).samples ?? [];
  for (const sample of samples) {
    if (!(sample.platform in ACCESS_WRITERS)) {
      out.push(
        `shared/contracts/deviceAccessStatus.json: the sample "${sample.name}" names ` +
          `no platform this check knows (${JSON.stringify(sample.platform)}), so no writer is held to it`,
      );
    }
  }
  for (const [platform, writer] of Object.entries(ACCESS_WRITERS)) {
    const expected = new Set();
    for (const sample of samples.filter((x) => x.platform === platform)) {
      jsonKeyPaths(sample.status, expected);
    }
    const code = withoutComments(readFileSync(writer.file, 'utf8'), { nested: true });
    const head = writer.header.exec(code);
    const body = head && braced(code, head.index + head[0].length - 1);
    if (expected.size === 0 || body === null) {
      out.push(
        expected.size === 0
          ? `shared/contracts/deviceAccessStatus.json has no ${writer.label} sample`
          : `this check cannot find accessStatus() in the ${writer.label} bridge`,
      );
      continue;
    }
    const { paths: written, opaque } = writer.paths(body);
    // A key the contract nests under, written from a value this check does
    // not follow: say so, instead of calling what is under it missing.
    const unread = [...opaque].filter(
      (path) => expected.has(path) && [...expected].some((e) => e.startsWith(`${path}.`)),
    );
    for (const path of unread) {
      out.push(
        `this check cannot read what the ${writer.label} bridge's accessStatus() writes ` +
          `under "${path}", which shared/contracts/deviceAccessStatus.json nests keys in: ` +
          'write it there as a literal',
      );
    }
    for (const key of expected) {
      if (!written.has(key) && !unread.some((path) => key.startsWith(`${path}.`))) {
        out.push(
          `the ${writer.label} bridge's accessStatus() does not write "${key}", which ` +
            'shared/contracts/deviceAccessStatus.json says it writes and Rust reads',
        );
      }
    }
    for (const key of written) {
      if (!expected.has(key)) {
        out.push(
          `the ${writer.label} bridge's accessStatus() writes "${key}", which ` +
            'shared/contracts/deviceAccessStatus.json does not know, so Rust does not read it',
        );
      }
    }
  }
  return out;
}

const accessStatus = accessStatusKeys();

/**
 * The zone keys of a device event (DESIGN-event-time-zone.md, 3e): each
 * bridge's reader writes them into the row Rust reads, and each bridge's
 * writer reads them from the write Rust sends. Held to the keys
 * `shared/contracts/deviceEventZones.json` names per platform, both ways.
 *
 * Rust's test reads the contract's samples and checks a write names every key
 * a bridge reads, so this closes the native end, where nothing compiles Swift.
 * A zone key spelled differently on either side reads as "no zone" without a
 * word: every device event would lose its zone in Aperio, and a save would
 * leave the platform's zone or write UTC where Aperio knew one.
 */
const ZONE_CONTRACT = join(root, 'shared/contracts/deviceEventZones.json');
const snakeCase = (name) => name.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
const ZONE_SITES = [
  {
    platform: 'ios',
    use: 'read',
    label: "the iOS bridge's eventDict()",
    file: join(NATIVE_DIR.swift, 'IosDeviceEventStore.swift'),
    header: /\bfunc\s+eventDict\s*\(/,
    key: /\bdict\[\s*"(\w*tzid)"\s*\]/g,
  },
  {
    platform: 'ios',
    use: 'write',
    label: "the iOS bridge's EventWrite",
    file: join(NATIVE_DIR.swift, 'IosDeviceEventStore.swift'),
    header: /\bstruct\s+EventWrite\b/,
    // Decoded with `.convertFromSnakeCase`: `endTzid` reads `end_tzid`.
    key: /\blet\s+(\w*[Tt]zid)\s*:/g,
    name: snakeCase,
  },
  {
    platform: 'android',
    use: 'read',
    label: "the Android bridge's getEvents()",
    file: join(NATIVE_DIR.kotlin, 'AndroidDeviceCalendar.kt'),
    header: /\bfun\s+getEvents\s*\(/,
    key: /\bputZone\(\s*obj\s*,\s*"(\w*tzid)"/g,
  },
  {
    platform: 'android',
    use: 'read',
    label: "the Android bridge's readEventById()",
    file: join(NATIVE_DIR.kotlin, 'AndroidDeviceCalendar.kt'),
    header: /\bfun\s+readEventById\s*\(/,
    key: /\bputZone\(\s*obj\s*,\s*"(\w*tzid)"/g,
  },
  {
    platform: 'android',
    use: 'write',
    label: "the Android bridge's applyZones()",
    file: join(NATIVE_DIR.kotlin, 'AndroidDeviceCalendar.kt'),
    header: /\bfun\s+applyZones\s*\(/,
    key: /\blistedZone\(\s*write\s*,\s*"(\w*tzid)"/g,
  },
];

/**
 * What each bridge's listCalendars says on a calendar row about zones (T8):
 * held to the contract's `calendar.facts`, key and value, as the value is the
 * platform's own statement (EventKit keeps no end zone, Android does). A key
 * left out reads in Rust as no end zone without a word. The row also lists
 * the platform's zone names under the contract's `calendar.zoneNames.key`
 * (P2); left out, Rust keeps every zone without a word.
 */
const CALENDAR_SITES = [
  {
    platform: 'ios',
    label: "the iOS bridge's listCalendars()",
    file: join(NATIVE_DIR.swift, 'IosDeviceEventStore.swift'),
    header: /\bfunc\s+listCalendars\s*\(/,
    fact: /"(\w+)"\s*:\s*(true|false)\b/g,
    lists: (key) => new RegExp(`"${key}"\\s*:`),
  },
  {
    platform: 'android',
    label: "the Android bridge's listCalendars()",
    file: join(NATIVE_DIR.kotlin, 'AndroidDeviceCalendar.kt'),
    header: /\bfun\s+listCalendars\s*\(/,
    fact: /\bobj\.put\(\s*"(\w+)"\s*,\s*(true|false)\s*\)/g,
    lists: (key) => new RegExp(`\\bobj\\.put\\(\\s*"${key}"\\s*,`),
  },
];

function eventZoneKeys() {
  const out = [];
  const whole = JSON.parse(readFileSync(ZONE_CONTRACT, 'utf8'));
  const contract = whole.keys ?? {};
  for (const site of CALENDAR_SITES) {
    const facts = Object.entries(whole.calendar?.facts?.[site.platform] ?? {});
    const code = withoutComments(readFileSync(site.file, 'utf8'), { nested: true });
    const head = site.header.exec(code);
    const open = head ? code.indexOf('{', head.index + head[0].length) : -1;
    const body = open >= 0 ? braced(code, open) : null;
    if (facts.length === 0 || body === null) {
      out.push(
        facts.length === 0
          ? `shared/contracts/deviceEventZones.json names no ${site.platform} calendar facts`
          : `this check cannot find ${site.label}`,
      );
      continue;
    }
    const said = new Map([...body.matchAll(site.fact)].map((m) => [m[1], m[2] === 'true']));
    for (const [key, value] of facts) {
      if (!said.has(key)) {
        out.push(
          `${site.label} does not say "${key}" on a calendar row, which ` +
            'shared/contracts/deviceEventZones.json names (Rust reads it as false)',
        );
      } else if (said.get(key) !== value) {
        out.push(
          `${site.label} says "${key}": ${said.get(key)}, but ` +
            `shared/contracts/deviceEventZones.json says ${value} for ${site.platform}`,
        );
      }
    }
    const zoneNames = whole.calendar?.zoneNames?.key;
    if (!zoneNames) {
      out.push('shared/contracts/deviceEventZones.json names no calendar.zoneNames.key');
    } else if (!site.lists(zoneNames).test(body)) {
      out.push(
        `${site.label} does not list the zone names under "${zoneNames}" on a ` +
          'calendar row, which shared/contracts/deviceEventZones.json names ' +
          '(Rust keeps every zone)',
      );
    }
  }
  for (const site of ZONE_SITES) {
    const expected = new Set(contract[site.platform]?.[site.use] ?? []);
    const code = withoutComments(readFileSync(site.file, 'utf8'), { nested: true });
    const head = site.header.exec(code);
    const open = head ? code.indexOf('{', head.index + head[0].length) : -1;
    const body = open >= 0 ? braced(code, open) : null;
    if (expected.size === 0 || body === null) {
      out.push(
        expected.size === 0
          ? `shared/contracts/deviceEventZones.json names no ${site.platform} ${site.use} keys`
          : `this check cannot find ${site.label}`,
      );
      continue;
    }
    const found = new Set(
      [...body.matchAll(site.key)].map((m) => (site.name ? site.name(m[1]) : m[1])),
    );
    for (const key of expected) {
      if (!found.has(key)) {
        out.push(
          `${site.label} does not ${
            site.use === 'read'
              ? `put the zone key "${key}" into the rows it hands Rust`
              : `take the zone key "${key}" from the writes Rust sends`
          }, which shared/contracts/deviceEventZones.json names`,
        );
      }
    }
    for (const key of found) {
      if (!expected.has(key)) {
        out.push(
          `${site.label} uses the zone key "${key}", which ` +
            'shared/contracts/deviceEventZones.json does not name, so Rust does not use it',
        );
      }
    }
  }
  return out;
}

const eventZones = eventZoneKeys();

// A parse that matched nothing would report no problems and mean nothing.
const floors = [
  ['exported Rust methods', rust.size, 100],
  ['declared bindings', declared.size, 100],
  ['Android bridge calls', kotlin.size, 100],
  ['iOS bridge calls', swift.size, 20],
  // Free functions are few by nature; the floor only has to prove the
  // parse found the family at all.
  ['exported Rust free functions', rustFree.size, 3],
  ['functions CalFfiModule.ts declares', declaredSurface.members.size, 100],
  ['Android module registrations', nativeModules.get('android').size, 100],
  ['iOS module registrations', nativeModules.get('ios').size, 100],
  ['foreign traits Rust calls into', traits.size, 4],
  ['methods of those traits', traitMethods, 15],
  // definition() at least. Fewer means the pattern no longer matches how the
  // module is written; an unsplit module still finds definition() and is
  // reported by its size, not here.
  ['methods of the Android module that register functions', kotlinGroups.methods.length, 1],
];
for (const [what, found, floor] of floors) {
  if (found < floor) {
    console.error(
      `Only found ${found} ${what} — the parse is wrong, so this check proves nothing.`,
    );
    process.exit(1);
  }
}

if (problems.length > 0) {
  console.error(
    `The Rust host, the generated UniFFI bindings and the native bridges ` +
      `disagree in ${problems.length} place(s):\n`,
  );
  for (const p of [...new Set(problems)].sort()) console.error(`  ${p}`);
  console.error(
    '\nA bridge that calls what the Rust does not export is fixed in the bridge.\n' +
      'Rust and the bindings disagreeing means the bindings came from another\n' +
      'source (with --use-existing), or this script reads one side differently\n' +
      'from UniFFI. The bindings and the .so that ships with them must come from\n' +
      'the SAME cal-ffi source, or JNA fails to resolve symbols at call time.',
  );
}

if (surface.length > 0) {
  console.error(
    `${problems.length > 0 ? '\n' : ''}CalFfiModule.ts and the native modules ` +
      `disagree in ${surface.length} place(s):\n`,
  );
  for (const p of [...new Set(surface)].sort()) console.error(`  ${p}`);
  console.error(
    '\nEvery function CalFfiModule.ts declares is registered in CalFfiModule.kt AND\n' +
      'CalFfiModule.swift: with AsyncFunction when it returns a Promise, with Function\n' +
      "otherwise, and with one closure parameter per declared parameter (expo's\n" +
      'trailing Promise parameter does not count). A function one platform lacks on\n' +
      'purpose goes into ONLY_ON in mobile/scripts/check-ffi-bridges.mjs, with its reason.\n' +
      'An async function runs on the same queue on both platforms: .runOnQueue(readQueue)\n' +
      'in Swift is .runOnQueue(readScope) in Kotlin, and no .runOnQueue is the default\n' +
      'queue. One that differs on purpose goes into QUEUE_DIFFERS, with its reason.',
  );
}

const methodIssues = methodSize.length + methodLayout.length;
if (methodIssues > 0) {
  console.error(
    `${problems.length > 0 || surface.length > 0 ? '\n' : ''}The Android module's ` +
      `methods and the JVM's 64 KB cap per method disagree in ${methodIssues} place(s):\n`,
  );
  for (const p of [...methodSize, ...methodLayout]) console.error(`  ${p}`);
  if (methodSize.length > 0) {
    console.error(
      '\nMove registrations from the method named above into the group they belong\n' +
        'to, or lift some into a group of their own,\n' +
        '`private fun ModuleDefinitionBuilder.someFunctions() { ... }`, called from\n' +
        'definition(), as CalFfiModule.kt does. Each extension compiles to its own\n' +
        'method, so the cap applies per group.',
    );
  }
  if (methodLayout.length > 0) {
    console.error(
      '\nWrite each group as a member of CalFfiModule,\n' +
        '`private fun ModuleDefinitionBuilder.someFunctions() { ... }`, called from\n' +
        'definition() and declared inside no other method, so this check can tell\n' +
        'how large each method is.',
    );
  }
}

if (accessStatus.length > 0) {
  console.error(
    `${problems.length > 0 || surface.length > 0 || methodIssues > 0 ? '\n' : ''}` +
      `The access status the native bridges write and ` +
      `shared/contracts/deviceAccessStatus.json disagree in ${accessStatus.length} place(s):\n`,
  );
  for (const p of accessStatus) console.error(`  ${p}`);
  console.error(
    '\nRust reads the keys the contract names and ignores any other without a word.\n' +
      'Change the writer, the contract and AccessStatusWire in\n' +
      'crates/adapter-device-calendar/src/lib.rs together.',
  );
}

if (eventZones.length > 0) {
  console.error(
    `${problems.length > 0 || surface.length > 0 || methodIssues > 0 || accessStatus.length > 0 ? '\n' : ''}` +
      `The zone keys the native bridges use and ` +
      `shared/contracts/deviceEventZones.json disagree in ${eventZones.length} place(s):\n`,
  );
  for (const p of eventZones) console.error(`  ${p}`);
  console.error(
    '\nRust reads and writes the keys the contract names, and serde ignores any other\n' +
      'without a word. Change the bridge, the contract and DeviceEvent /\n' +
      'DeviceEventWrite / DeviceCalendar in crates/adapter-device-calendar/src/lib.rs\n' +
      'together.',
  );
}

if (
  problems.length > 0 ||
  surface.length > 0 ||
  methodIssues > 0 ||
  accessStatus.length > 0 ||
  eventZones.length > 0
) {
  process.exit(1);
}

const onlyOn = Object.entries(MODULE)
  .map(([platform, label]) => {
    const names = [...ONLY_ON].filter(([, [p]]) => p === platform).map(([n]) => n);
    return names.length > 0 ? `${label} only: ${names.sort().join(', ')}` : null;
  })
  .filter(Boolean)
  .join('; ');

console.log(
  `FFI bridges OK — the ${declaredSurface.members.size} functions CalFfiModule.ts declares ` +
    `are registered in both native modules, as the same kind and with the same ` +
    `parameter count (${onlyOn}), each async one on the same queue ` +
    `(${QUEUE_DIFFERS.size} listed exception), both hostCoded give each of the ` +
    `${storeErrors.size} StoreError variants an arm and hand a core error on as it came, ` +
    `${kotlin.size} Android and ${swift.size} iOS calls agree ` +
    `with the generated bindings and with crates/cal-ffi, and its ` +
    `${rustFree.size} exported free functions ` +
    `(${[...rustFree.keys()].sort().join(', ')}) are all declared there; ` +
    `the ${traits.size} interfaces Rust calls into (${traitMethods} methods) are ` +
    'implemented on both platforms with the same argument counts, and no method ' +
    `of the Android module holds more than ${MAX_REGISTRATIONS_PER_METHOD} ` +
    `registrations (the largest of its ${kotlinGroups.methods.length}: ` +
    `${Math.max(...kotlinGroups.methods.map((x) => x.count))}); both bridges write ` +
    'the access status key paths shared/contracts/deviceAccessStatus.json names, and ' +
    `use the zone keys shared/contracts/deviceEventZones.json names (${ZONE_SITES.length} sites) ` +
    `and say what it says of their calendars (${CALENDAR_SITES.length} sites).`,
);
