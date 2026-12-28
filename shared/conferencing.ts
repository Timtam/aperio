/**
 * Finding the online meeting in an event: the shell around
 * `cal_core::conferencing`.
 *
 * What the rule finds is written down in
 * `crates/cal-core/tests/fixtures/conferencing.json`: every input, and why the
 * answer is the right one.
 */
export type { ConferenceProvider } from './generated/ConferenceProvider';
export type { ConferenceSource } from './generated/ConferenceSource';
export type { ConferenceLink } from './generated/ConferenceLink';
export type { ConferenceDetail } from './generated/ConferenceDetail';
import { coreRule } from './core';
import type { ConferenceSourcesInput } from './generated/ConferenceSourcesInput';

import type { ConferenceLink } from './generated/ConferenceLink';

/**
 * The fields a detector looks at, in the order it prefers them.
 *
 * Every one is optional here even though the Rust twin declares them all: a
 * caller passes what it has, and both call sites in this repository pass a
 * location and a description and nothing else.
 */
export interface ConferenceSources {
  /** A join URL a provider stated outright — Google `conferenceData`, Graph
   *  `onlineMeeting`. Nothing can be more authoritative than that. */
  providerField?: string | null;
  /** RFC 7986 `CONFERENCE` values. */
  icalendarConference?: string[];
  /** Vendor X-property values. */
  vendorProperties?: string[];
  location?: string | null;
  description?: string | null;
}

/**
 * Find the meeting, or decide there is none.
 *
 * Sources are tried in order of authority. Within one source the longest
 * matching URL wins: Webex's newer join links nest a shorter-looking URL inside
 * their query string, and taking the first match hands back a fragment that
 * joins nothing.
 */
export function detectConference(
  sources: ConferenceSources,
): ConferenceLink | null {
  // Absent fields are sent explicitly rather than omitted. The Rust side
  // defaults them either way, but writing them out means the payload always has
  // the same shape, which is one less thing to wonder about when a detection
  // goes wrong.
  const input: ConferenceSourcesInput = {
    providerField: sources.providerField ?? null,
    icalendarConference: sources.icalendarConference ?? [],
    vendorProperties: sources.vendorProperties ?? [],
    location: sources.location ?? null,
    description: sources.description ?? null,
  };
  return coreRule('detect_conference', input);
}
