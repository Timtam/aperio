// The links inside a plain text, for the bar under a description, and which links are opened
// at all (`cal_core::links`).

import { coreRule } from './core';
import type { TextLink } from './generated/TextLink';

export type { TextLink };

export const linksIn = (text: string | null | undefined): TextLink[] =>
  text ? coreRule('links_in', text) : [];

/** Whether a link may be handed to the system. Asked right before it is. */
export const mayOpen = (url: string): boolean => coreRule('may_open', url);
