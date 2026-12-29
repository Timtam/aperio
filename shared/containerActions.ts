// What you do with calendars, task lists, address books and sections themselves, and with
// the small things you keep beside them: colour labels, check-in items, signatures. The core
// asks, writes and says what became of it (`host_core::container_actions`).

import { acting, type Became } from './acting';
import { ALL_SIGNATURES, signatures } from './calendarSettings';
import { coreRule } from './core';
import type { ColorLabel } from './generated/ColorLabel';
import type { ContainerAt } from './generated/ContainerAt';
import type { ContainerMade } from './generated/ContainerMade';
import type { ContainerOffer } from './generated/ContainerOffer';
import type { DayMarker } from './generated/DayMarker';
import type { HostCalls } from './generated/HostCalls';
import type { LabelSaved } from './generated/LabelSaved';
import type { ListPlaces } from './generated/ListPlaces';
import type { NewContainer } from './generated/NewContainer';
import type { Outcome } from './generated/Outcome';
import type { Section } from './generated/Section';
import type { SectionSaved } from './generated/SectionSaved';
import type { SectionToSave } from './generated/SectionToSave';
import type { Signature } from './generated/Signature';
import type { SourceKind } from './generated/SourceKind';
import { hostCall } from './hostCall';
import { sectionsWritten } from './sections';
import type { Asker } from './steps';
import type { TaskList } from './types';

export type { ContainerAt, ContainerOffer, ListPlaces, NewContainer, SectionToSave };

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** A row of the calendars, task lists or address books. */
type Row = { account_id: string; read_only: boolean; birthdays?: unknown } & Partial<
  Pick<TaskList, 'task_capabilities'>
>;

/** What the menu or the editor of `row` offers, in the order of a menu. */
export const containerOffers = (kind: SourceKind, row: Row): ContainerOffer[] =>
  coreRule('container_offers', {
    kind,
    account_id: row.account_id,
    shows_birthdays: row.birthdays != null,
    read_only: row.read_only,
    task_capabilities: row.task_capabilities,
  });

/** Whether the sections of `list` can be created, renamed and deleted. */
export const canEditSections = (list: TaskList | undefined): boolean =>
  list !== undefined && containerOffers('tasks', list).includes('sections');

/** Where the list `id` can go. */
export const placesFor = (id: string, lists: readonly TaskList[]): ListPlaces =>
  coreRule(
    'places_for',
    id,
    lists.map(({ id, account_id, parent_id }) => ({ id, account_id, parent_id })),
  );

type NewMarker = HostCalls['create_day_marker']['arguments'];

/** None of them rejects; `null` where a question was left without an answer, so nothing
 *  happened. */
export interface ContainerActions {
  create(container: NewContainer): Promise<Became<ContainerMade>>;
  /** An empty name gives a calendar or a list back the one it has at its provider. */
  rename(at: ContainerAt, name: string): Promise<Became>;
  /** Give it the colour of a label, or none. */
  colour(at: ContainerAt, label: string | null): Promise<Became>;
  /** Put a list below another, or on the top level. */
  moveList(list: { id: string; name: string }, below: string | null): Promise<Became>;
  remove(at: ContainerAt, asker: Asker): Promise<Became | null>;
  /** Create a section, or give one another name and colour. */
  saveSection(section: SectionToSave): Promise<Became<SectionSaved>>;
  removeSection(section: Section, asker: Asker): Promise<Became | null>;
  renameAccount(id: string, name: string): Promise<Became>;
  createLabel(name: string, hex: string): Promise<Became<LabelSaved>>;
  updateLabel(label: ColorLabel): Promise<Became<LabelSaved>>;
  removeLabel(label: ColorLabel, asker: Asker): Promise<Became | null>;
  createMarker(marker: NewMarker): Promise<Became>;
  updateMarker(marker: DayMarker): Promise<Became>;
  removeMarker(marker: DayMarker, asker: Asker): Promise<Became | null>;
  addSignature(name: string, body: string): Promise<Became>;
  /** What it is now shows at once, and what is stored once that is through. */
  changeSignature(signature: Signature): Promise<Became>;
  /** The calendars that had it start with none. */
  removeSignature(signature: Signature, asker: Asker): Promise<Became | null>;
}

/** What was done stands, whatever becomes of the look at it. */
const notRead = (err: unknown) => console.error('what was written is not read', err);

/** What you do with them, said in `language`. */
export function containerActions(t: Translate, language: string): ContainerActions {
  const { done, asked } = acting(t, language);
  /** Once `told` is there, whoever shows it shows what stands then. */
  const shown = async <B extends Became | null>(
    acted: Promise<B>,
    anew: () => Promise<unknown>,
  ): Promise<B> => {
    const told = await acted;
    if (told !== null && told.stands !== 'nothing') {
      await anew().catch(notRead);
    }
    return told;
  };
  const listed = () =>
    signatures.change(
      ALL_SIGNATURES,
      (now) => now,
      () => hostCall('list_signatures'),
    );
  return {
    create: (container) => done(hostCall('create_container', { new: container })),
    rename: (container, name) => done(hostCall('rename_container', { container, name })),
    colour: (container, colour) => done(hostCall('colour_container', { container, colour })),
    moveList: ({ id, name }, below) => done(hostCall('move_task_list', { id, name, below })),
    remove: (container, asker) =>
      asked<Outcome>((said) => hostCall('delete_container', { container, said }), asker),
    saveSection: (section) =>
      shown(done(hostCall('save_section', { section })), () => sectionsWritten(section.list_id)),
    removeSection: (section, asker) =>
      shown(
        asked<Outcome>((said) => hostCall('delete_section', { section, said }), asker),
        () => sectionsWritten(section.list_id),
      ),
    renameAccount: (id, new_name) => done(hostCall('rename_account', { id, new_name })),
    createLabel: (name, hex) => done(hostCall('create_color_label', { name, hex })),
    updateLabel: (label) => done(hostCall('update_color_label', { label })),
    removeLabel: (label, asker) =>
      asked<Outcome>((said) => hostCall('delete_color_label', { label, said }), asker),
    removeMarker: (marker, asker) =>
      asked<Outcome>((said) => hostCall('delete_day_marker', { marker, said }), asker),
    createMarker: (marker) => done(hostCall('create_day_marker', marker)),
    updateMarker: (marker) => done(hostCall('update_day_marker', { marker })),
    addSignature: (name, body) => shown(done(hostCall('add_signature', { name, body })), listed),
    changeSignature: async (signature) => {
      const told = done(hostCall('change_signature', { signature }));
      const showing = signatures.change(
        ALL_SIGNATURES,
        (now) => now.map((one) => (one.id === signature.id ? signature : one)),
        async () => {
          await told;
          return hostCall('list_signatures');
        },
      );
      await showing.catch(notRead);
      return told;
    },
    removeSignature: (signature, asker) =>
      shown(
        asked<Outcome>((said) => hostCall('remove_signature', { signature, said }), asker),
        listed,
      ),
  };
}
