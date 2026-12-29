import { useTranslation } from 'react-i18next';

import { channelLabelText, parseDayKey, type ContactForm } from '@aperio/shared';

import { formatLongDate } from '../intl/dateFormat';
import { ReadOnlyField } from './ReadOnlyField';

/** A contact of a book that can only be read: what there is of it, one stop each. */
export function ContactToRead({ form, book }: { form: ContactForm; book: string }) {
  const { t, i18n } = useTranslation();
  const day = (key: string | null) => {
    const parsed = key === null ? null : parseDayKey(key);
    return parsed ? formatLongDate(parsed, i18n.language) : '';
  };
  /** "Telefonnummer, Mobil" */
  const named = (what: string, label: string) =>
    [what, channelLabelText(label, t)].filter(Boolean).join(', ');
  const channels = (what: string, rows: ContactForm['emails']): [string, string][] =>
    rows.map(({ label, value }) => [named(t(what), label), value]);

  const fields: [label: string, value: string][] = [
    [t('dialogs.contact.displayNameLabel'), form.display_name],
    [t('dialogs.contact.givenNameLabel'), form.given_name],
    [t('dialogs.contact.familyNameLabel'), form.family_name],
    [t('dialogs.contact.namePrefixLabel'), form.name_prefix],
    [t('dialogs.contact.nameSuffixLabel'), form.name_suffix],
    [t('dialogs.contact.organizationLabel'), form.organization],
    [t('dialogs.contact.jobTitleLabel'), form.job_title],
    [t('dialogs.contact.departmentLabel'), form.department],
    [t('dialogs.contact.membersLabel'), form.members],
    ...channels('dialogs.contact.emailValue', form.emails),
    ...channels('dialogs.contact.phoneValue', form.phone_numbers),
    ...channels('dialogs.contact.urlValue', form.urls),
    [t('dialogs.contact.birthdayLabel'), day(form.birthday)],
    [t('dialogs.contact.anniversaryLabel'), day(form.anniversary)],
    ...form.addresses.map(
      ({ label, street, postal_code, city, region, country }, i): [string, string] => [
        named(t('dialogs.contact.addressLabel', { index: i + 1 }), label),
        [street, [postal_code, city].filter(Boolean).join(' '), region, country]
          .filter(Boolean)
          .join('\n'),
      ],
    ),
    [t('dialogs.contact.notesLabel'), form.notes],
    [t('dialogs.contact.listLabel'), book],
  ];
  return fields
    .filter(([, value]) => value.trim() !== '')
    .map(([label, value], index) => <ReadOnlyField key={index} label={label} value={value} />);
}
