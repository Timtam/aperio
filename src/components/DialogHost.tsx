import { useDialogState } from '../state/dialogStateContext';
import { ContactDialog } from './ContactDialog';
import { CreateChooserDialog } from './CreateChooserDialog';
import { DayStartReviewDialog } from './DayStartReviewDialog';
import { EditEventScopeDialog } from './EditEventScopeDialog';
import { EventDialog } from './EventDialog';
import { FirstLaunchWizardDialog } from './FirstLaunchWizardDialog';
import { NotificationShortcutHintDialog } from './NotificationShortcutHintDialog';
import { ImportDialog } from './ImportDialog';
import { EventGroupCarryDialog } from './EventGroupCarryDialog';
import { EventGroupDialog } from './EventGroupDialog';
import { MoveCopyDialog } from './MoveCopyDialog';
import { PlanTaskDialog } from './PlanTaskDialog';
import { QuickAddDialog } from './QuickAddDialog';
import { QuickAddTaskDialog } from './QuickAddTaskDialog';
import { RemindersDialog } from './RemindersDialog';
import { SearchDialog } from './SearchDialog';
import { SectionDialog } from './SectionDialog';
import { SendInvitationDialog } from './SendInvitationDialog';
import { SettingsDialog } from './SettingsDialog';
import { StepWriteDialog } from './StepWriteWait';
import { SyncAccountsConnectDialog } from './SyncAccountsConnectDialog';
import { SyncConflictsDialog } from './SyncConflictsDialog';
import { SyncSchemaTooOldDialog } from './SyncSchemaTooOldDialog';
import { SyncStaleResumeDialog } from './SyncStaleResumeDialog';
import { TaskDialog } from './TaskDialog';
import { TaskMembersDialog } from './TaskMembersDialog';

/** A key per dialog frame, by the frame's identity: the stack keeps each
 *  frame object for as long as it stands. */
const frameKeys = new WeakMap<object, number>();
let lastFrameKey = 0;
function frameKey(frame: object): number {
  let key = frameKeys.get(frame);
  if (key === undefined) {
    lastFrameKey += 1;
    key = lastFrameKey;
    frameKeys.set(frame, key);
  }
  return key;
}

/** The day-start review frames whose pass sentence (`lead`) was said. Only
 *  the top frame renders: a dialog opened over the review unmounts it, and
 *  its return must not say the morning's sentence again. */
const leadsSaid = new WeakSet<object>();

/**
 * Single host component that renders whichever dialog is currently
 * active. Sits at the app root so dialogs survive view switches and
 * always portal into the same place.
 */
export function DialogHost() {
  const { mode, close, invalidateData, chooseEventEditScope, openSendInvitation } =
    useDialogState();

  switch (mode.kind) {
    case 'event':
      return (
        <EventDialog
          isOpen
          onClose={close}
          event={mode.event}
          defaultCalendarId={mode.calendarId}
          defaultDate={mode.defaultDate}
          defaultTime={mode.defaultTime}
          defaultTitle={mode.defaultTitle}
          initialScope={mode.initialScope}
          shownOccurrence={mode.shownOccurrence}
          prefillFrom={mode.prefillFrom}
          targetPinned={mode.targetPinned}
          importFrom={mode.importFrom}
          importNote={mode.importNote}
          onImported={mode.onImported}
        />
      );
    case 'fileImport':
      return (
        <ImportDialog
          isOpen
          onClose={close}
          fileName={mode.fileName}
          outcome={mode.outcome}
        />
      );
    case 'eventEditScope':
      return (
        <EditEventScopeDialog
          isOpen
          onClose={close}
          title={mode.event.title}
          onOccurrence={() => chooseEventEditScope('occurrence')}
          onThisAndFuture={() => chooseEventEditScope('this_and_future')}
          onSeries={() => chooseEventEditScope('series')}
          seriesLoadFailed={mode.seriesLoadFailed}
          seriesLoadFailedScope={mode.seriesLoadFailedScope}
        />
      );
    case 'task':
      return (
        <TaskDialog
          isOpen
          onClose={close}
          task={mode.task}
          defaultListId={mode.listId}
          defaultDate={mode.defaultDate}
          defaultTitle={mode.defaultTitle}
          prefillFrom={mode.prefillFrom}
          targetPinned={mode.targetPinned}
        />
      );
    case 'quickAdd':
      return (
        <QuickAddDialog isOpen onClose={close} defaultDate={mode.defaultDate} />
      );
    case 'quickAddTask':
      return (
        <QuickAddTaskDialog
          isOpen
          onClose={close}
          defaultDate={mode.defaultDate}
        />
      );
    case 'createChooser':
      return (
        <CreateChooserDialog
          isOpen
          onClose={close}
          defaultDate={mode.defaultDate}
        />
      );
    case 'settings':
      return (
        <SettingsDialog
          isOpen
          onClose={close}
          initialTab={mode.initialTab}
        />
      );
    case 'search':
      return <SearchDialog isOpen onClose={close} />;
    case 'reminders':
      return <RemindersDialog isOpen onClose={close} />;
    case 'moveCopy':
      return (
        <MoveCopyDialog isOpen onClose={close} target={mode.target} />
      );
    case 'stepWrite':
      return (
        <StepWriteDialog reading={mode.reading} notice={mode.notice} onClose={close} />
      );
    case 'eventGroup':
      return (
        <EventGroupDialog
          isOpen
          onClose={close}
          event={mode.event}
          onChanged={invalidateData}
        />
      );
    case 'sendInvitation':
      return (
        <SendInvitationDialog
          // A fresh dialog for every frame: the update after a cancellation
          // takes the cancellation's place in the same render, and a kept
          // instance would neither move focus nor speak its question, and
          // would keep the cancellation's busy and left state (review round
          // 6).
          key={frameKey(mode)}
          isOpen
          event={mode.event}
          offer={mode.offer}
          to={mode.to}
          occurrence={mode.occurrence}
          gone={mode.gone}
          goneUnread={mode.goneUnread}
          onClose={() => {
            // The update after a cancellation to removed guests (stage 7),
            // whether the cancellation went out or not.
            const then = mode.then ?? null;
            close();
            if (then) openSendInvitation(then);
          }}
        />
      );
    case 'eventGroupCarry':
      return (
        <EventGroupCarryDialog
          isOpen
          onClose={() => {
            // Then the invitation file, where the save had something to tell
            // the guests (E11; review round 1, finding 17).
            const followUp = mode.followUp;
            close();
            if (followUp) openSendInvitation(followUp);
          }}
          group={mode.group}
          anchor={mode.anchor}
          before={mode.before}
          after={mode.after}
          scope={mode.scope}
          occurrence={mode.occurrence}
          successor={mode.successor}
          zoneMove={mode.zoneMove ?? null}
          zoneVerdicts={mode.zoneVerdicts ?? null}
          copyZones={mode.copyZones ?? null}
          occurrences={mode.occurrences ?? null}
          future={mode.future ?? null}
          onChanged={invalidateData}
        />
      );
    case 'planTask':
      return (
        <PlanTaskDialog
          isOpen
          onClose={close}
          task={mode.task}
          onPlanned={invalidateData}
        />
      );
    case 'sectionEdit':
      return (
        <SectionDialog
          isOpen
          onClose={close}
          listId={mode.listId}
          section={mode.section}
        />
      );
    case 'taskMembers':
      return (
        <TaskMembersDialog
          isOpen
          onClose={close}
          listId={mode.listId}
          listName={mode.listName}
          capabilities={mode.capabilities}
        />
      );
    case 'dayStartReview':
      return (
        <DayStartReviewDialog
          isOpen
          onClose={close}
          lead={leadsSaid.has(mode) ? undefined : mode.lead}
          onLeadSaid={() => leadsSaid.add(mode)}
        />
      );
    case 'contact':
      return (
        <ContactDialog
          isOpen
          onClose={close}
          contact={mode.contact}
          defaultListId={mode.listId}
        />
      );
    case 'syncConflicts':
      return <SyncConflictsDialog isOpen onClose={close} />;
    case 'syncSchemaTooOld':
      return (
        <SyncSchemaTooOldDialog
          isOpen
          onClose={close}
          required={mode.required}
          running={mode.running}
        />
      );
    case 'syncStaleResume':
      return (
        <SyncStaleResumeDialog
          isOpen
          onClose={close}
          snapshotAt={mode.snapshotAt}
        />
      );
    case 'syncAccountsConnect':
      return (
        <SyncAccountsConnectDialog
          isOpen
          onClose={close}
          accounts={mode.accounts}
          reason={mode.reason}
        />
      );
    case 'firstLaunchWizard':
      return (
        <FirstLaunchWizardDialog
          isOpen
          onClose={close}
          notificationStep={mode.notificationStep}
        />
      );
    case 'notificationShortcutHint':
      return <NotificationShortcutHintDialog isOpen onClose={close} />;
    case 'none':
    default:
      return null;
  }
}
