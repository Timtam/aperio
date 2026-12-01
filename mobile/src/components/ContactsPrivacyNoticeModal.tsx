import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Alert, Linking } from 'react-native';

import { ALLOWED_LINK_SCHEMES, schemeOf } from '@aperio/shared';

import type { AdapterKind } from '../api/accounts';
import { whenAlertCanShow } from '../state/whenAlertCanShow';

// One-shot privacy notice (DESIGN.md §10.6) — the RN twin of the desktop
// ContactsPrivacyNoticeModal. Shown the first time a contacts-capable account is
// connected; acknowledging writes the `contacts.privacyNoticeAcknowledged` pref
// so it never re-appears (the same body lives as a standing reference in
// ContactsSettingsScreen). There's no cancel path — the account already exists,
// so a cancel-shaped action would mislead.
//
// The system's own alert (Toni, 2026-12-01: notices on the phone as native
// pop-ups), with VoiceOver's alert sound. Its buttons: the provider's privacy
// policy, where there is one, and "Got it"; either counts as read, as do
// VoiceOver's escape scrub, a tap outside and Android's back. It opens only
// with the app in front and unlocked. The line that leads to the policy comes last in
// the message, just above its button. Renders nothing.

interface ProviderPolicy {
  name: string;
  url: string;
}

/** Map an adapter kind to the provider whose privacy policy to link. CardDAV is
 *  generic (the user-supplied server is the source of truth), so it shows the
 *  generic line. Mirrors the desktop `providerPolicyFor`. */
function providerPolicyFor(kind: AdapterKind | null): ProviderPolicy | null {
  switch (kind) {
    case 'google':
      return { name: 'Google', url: 'https://policies.google.com/privacy' };
    case 'microsoft_graph':
    case 'ews':
      return { name: 'Microsoft', url: 'https://privacy.microsoft.com/privacystatement' };
    default:
      return null;
  }
}

export interface ContactsPrivacyNoticeModalProps {
  /** Adapter kind of the just-connected account; `null` shows nothing. */
  adapterKind: AdapterKind | null;
  onAcknowledge: () => void;
}

export default function ContactsPrivacyNoticeModal({
  adapterKind,
  onAcknowledge,
}: ContactsPrivacyNoticeModalProps) {
  const { t } = useTranslation();
  const onAcknowledgeRef = useRef(onAcknowledge);
  useEffect(() => {
    onAcknowledgeRef.current = onAcknowledge;
  }, [onAcknowledge]);
  // Once per account kind that asks, counted when it opens: a second run of
  // the same effect (React's StrictMode) must not stack a second alert, and
  // a run cancelled while it waited must not count.
  const shownFor = useRef<AdapterKind | null>(null);

  useEffect(() => {
    if (adapterKind === null) {
      shownFor.current = null;
      return;
    }
    if (shownFor.current === adapterKind) return;
    let cancelled = false;
    const provider = providerPolicyFor(adapterKind);
    let read = false;
    const acknowledge = () => {
      if (read) return;
      read = true;
      onAcknowledgeRef.current();
    };
    const openPolicy = async (url: string) => {
      const scheme = schemeOf(url);
      if (scheme == null || !ALLOWED_LINK_SCHEMES.has(scheme)) return;
      try {
        await Linking.openURL(url);
      } catch (err) {
        AccessibilityInfo.announceForAccessibility(
          t('mobile.error', { message: err instanceof Error ? err.message : String(err) }),
        );
      }
    };
    const message = [
      t('dialogs.accounts.privacyNotice.body'),
      ...(provider
        ? [
            t('dialogs.accounts.privacyNotice.cacheHint'),
            t('dialogs.accounts.privacyNotice.providerLine', { provider: provider.name }),
          ]
        : [
            t('dialogs.accounts.privacyNotice.providerGeneric'),
            t('dialogs.accounts.privacyNotice.cacheHint'),
          ]),
    ].join('\n\n');
    const show = () => Alert.alert(
      t('dialogs.accounts.privacyNotice.title'),
      message,
      [
        ...(provider
          ? [
              {
                text: t('dialogs.accounts.privacyNotice.providerLink', {
                  provider: provider.name,
                }),
                onPress: () => {
                  acknowledge();
                  void openPolicy(provider.url);
                },
              },
            ]
          : []),
        // Cancel-styled only so that VoiceOver's escape scrub counts as read
        // too; it is no cancel.
        {
          text: t('dialogs.accounts.privacyNotice.acknowledge'),
          style: 'cancel' as const,
          onPress: acknowledge,
        },
      ],
      { cancelable: true, onDismiss: acknowledge },
    );
    // Only with the app in front and unlocked (`whenAlertCanShow`).
    void whenAlertCanShow().then(() => {
      if (cancelled || shownFor.current === adapterKind) return;
      shownFor.current = adapterKind;
      show();
    });
    return () => {
      cancelled = true;
    };
  }, [adapterKind, t]);

  return null;
}
