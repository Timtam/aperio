import React from 'react';
import ReactDOM from 'react-dom/client';

import { installCore } from '@aperio/shared';

import { hostTzdataVersion } from './api/client';
import { App } from './App';
import { installConsoleBridge } from './dev/consoleBridge';
import { applyThemeMode, readThemeMode } from './state/themeMode';
import { applyUiScale, readUiScale } from './state/uiScale';
import { initCoreRules, moduleTzdataVersion, wasmCoreDoor } from './wasm/coreRules';
import i18n from './i18n';
import './styles.css';

// Mirror webview console output into the Rust log stream in EVERY build.
// In dev it surfaces in the terminal; in release it flows into the
// persistent log file so a user's exported log (Settings → Protokolle)
// captures frontend errors too.
installConsoleBridge();

// Apply the device-local UI scale (root font-size) BEFORE the first paint so
// the interface never renders at 100% and then jumps. Every rem token follows.
applyUiScale(readUiScale());

// Same for the device-local theme mode: resolve light/dark/system onto
// <html data-theme> before anything renders, so the palette never flashes.
applyThemeMode(readThemeMode());

// The core rules, compiled into this webview as WebAssembly, are the desktop's
// only SYNCHRONOUS road into `cal-core` — Tauri's `invoke` is IPC and a React
// render cannot await. Compiling the module is the one asynchronous step, and
// it happens here, once, before the first render: afterwards every call is an
// ordinary function call, including the ones inside `Array.sort` comparators.
//
// A failure is fatal and SAID, not swallowed. Rules that silently fall back to
// a second implementation are the thing this exists to remove, and a blank
// window would tell a screen-reader user nothing at all.
initCoreRules()
  .then(async () => {
    // One tzdata source for the host and this module, built into both
    // (decision 104a). A module built from another release, a stale
    // package in development, must not start: the form would read a
    // series' times on other rules than the adapters write them with.
    const hostTzdata = await hostTzdataVersion();
    const moduleTzdata = moduleTzdataVersion();
    if (hostTzdata !== moduleTzdata) {
      throw new Error(
        `die Zeitzonendaten des Programms (${hostTzdata}) und seines WebAssembly-Moduls (${moduleTzdata}) unterscheiden sich`,
      );
    }

    // The one door every rule is asked through (`shared/core.ts`). It names
    // the language at each question, so a change of language needs no second
    // installation.
    installCore(wasmCoreDoor(() => i18n.language));

    ReactDOM.createRoot(document.getElementById('root')!).render(
      <React.StrictMode>
        <App />
      </React.StrictMode>,
    );
  })
  .catch((err: unknown) => {
    console.error('the core rules failed to load', err);
    const root = document.getElementById('root');
    if (root) {
      root.setAttribute('role', 'alert');
      root.textContent = `Aperio konnte seine Kernregeln nicht laden: ${
        err instanceof Error ? err.message : String(err)
      }`;
    }
  });
