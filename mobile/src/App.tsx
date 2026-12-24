import { createNativeBottomTabNavigator } from '@bottom-tabs/react-navigation';
import AsyncStorage from '@react-native-async-storage/async-storage';
import {
  NavigationContainer,
  type NavigationState,
  type PartialState,
} from '@react-navigation/native';
import { createNativeStackNavigator } from '@react-navigation/native-stack';
import { StatusBar } from 'expo-status-bar';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Platform } from 'react-native';
import { SafeAreaProvider } from 'react-native-safe-area-context';
import type { SFSymbol } from 'sf-symbols-typescript';

import { pendingNeedsYou, settingsBadge } from '@aperio/shared';

import calendarIcon from '../assets/tabs/calendar.png';
import contactsIcon from '../assets/tabs/contacts.png';
import settingsIcon from '../assets/tabs/settings.png';
import tasksIcon from '../assets/tabs/tasks.png';

// Activate the app-wide VoiceOver gesture host (window-level magic tap +
// three-finger swipe routing) from app start, independent of which screen loads
// first.
import './a11y/gestureHost';
import { useSyncTriggers } from './api/syncTriggers';
import { AppLockGate } from './components/AppLockGate';
import DayStartReviewModal from './components/DayStartReviewModal';
import { ReminderTapRouter } from './reminders/ReminderTapRouter';
import { EventScopeDialogHost } from './components/EventScopeDialogHost';
import { StepWriteWaitHost } from './components/StepWriteWaitHost';
import { DeviceAccessGate } from './components/DeviceAccessGate';
import { FirstLaunchWizardGate } from './components/FirstLaunchWizardGate';
import { SyncStatusButton } from './components/SyncStatusButton';
import { useTabBarInset } from './hooks/useTabBarInset';
import { useCacheUpdates } from './state/cacheObserver';
import { armStartupGate } from './state/startupGate';
import { SyncStatusContext } from './state/syncStatusContext';
import { ThemeProvider, useTheme, navigationThemeFor } from './theme';
import { loadThemeModePref } from './theme/themeMode';
import { readStartOnToday } from './settings/startOnToday';
import { readWeekNumbers } from './settings/weekNumbers';
import { readWeekStart } from './settings/weekStart';
import { navigationRef } from './navigation/navigationRef';
import { IncomingFileImport } from './state/IncomingFileImport';
import { InvitationSendOfferHost } from './state/InvitationSendOfferHost';
import type { RootStackParamList, RootTabParamList } from './navigation/types';
import { useReminderTriggers } from './reminders/scheduler';
import { useAppBadge } from './state/useAppBadge';
import { useWidgetSnapshot } from './state/widgetSnapshot';
import { useDayStartChecks } from './state/useDayStartChecks';
import { usePendingValue, watchPendingChanges } from './state/pendingChanges';
import { usePendingInBackground } from './state/pendingNotice';
import { showRequestNotices } from './state/requestNotice';
import { usePendingNews } from './state/usePendingNews';
import { startRefreshErrorsWatcher } from './state/useRefreshErrors';
import { useStoredLanguage } from './settings/language';
import { useSyncStatus } from './state/useSyncStatus';
import AccountsScreen from './screens/AccountsScreen';
import ContactEditorModal from './screens/ContactEditorModal';
import ColorLabelsScreen from './screens/ColorLabelsScreen';
import DayMarkersScreen from './screens/DayMarkersScreen';
import SignaturesScreen from './screens/SignaturesScreen';
import ConflictsScreen from './screens/ConflictsScreen';
import ContactListsScreen from './screens/ContactListsScreen';
import ContactsScreen from './screens/ContactsScreen';
import ContactsSettingsScreen from './screens/ContactsSettingsScreen';
import AgendaScreen from './screens/AgendaScreen';
import CalendarEditorModal from './screens/CalendarEditorModal';
import CalendarsScreen from './screens/CalendarsScreen';
import FileImportScreen from './screens/FileImportScreen';
import { importRouteId, taskEditorRouteId } from './navigation/importRouteId';
import EventEditorModal from './screens/EventEditorModal';
import EventsScreen from './screens/EventsScreen';
import GeneralSettingsScreen from './screens/GeneralSettingsScreen';
import PendingChangesScreen, { PendingChangesSheet } from './screens/PendingChangesScreen';
import ListEditorModal from './screens/ListEditorModal';
import ListsScreen from './screens/ListsScreen';
import LogsScreen from './screens/LogsScreen';
import FeedbackScreen from './screens/FeedbackScreen';
import FeedbackLogsScreen from './screens/FeedbackLogsScreen';
import MonthScreen from './screens/MonthScreen';
import EventGroupCarryModal from './screens/EventGroupCarryModal';
import EventGroupModal from './screens/EventGroupModal';
import MoveCopyModal from './screens/MoveCopyModal';
import PlanTaskModal from './screens/PlanTaskModal';
import QuickAddEventModal from './screens/QuickAddEventModal';
import QuickAddTaskModal from './screens/QuickAddTaskModal';
import RemindersScreen from './screens/RemindersScreen';
import SendInvitationModal from './screens/SendInvitationModal';
import SearchScreen from './screens/SearchScreen';
import SettingsScreen from './screens/SettingsScreen';
import SyncScreen from './screens/SyncScreen';
import TaskEditorModal from './screens/TaskEditorModal';
import TaskMembersScreen from './screens/TaskMembersScreen';
import TaskSettingsScreen from './screens/TaskSettingsScreen';
import TasksScreen from './screens/TasksScreen';
import WeekScreen from './screens/WeekScreen';
import YearScreen from './screens/YearScreen';
import { TaskStoreProvider } from './state/taskStore';

// Aperio mobile — navigation host (the faithful desktop port).
//
// A bottom-tab shell is the primary nav — the mobile equivalent of the desktop
// sidebar, and the predictable, screen-reader-friendly home for the primary
// views: Tasks, Calendar, Contacts, Settings. Each tab is a native-stack so
// drill-downs (Lists) and modal editors (TaskEditor / EventEditor /
// ContactEditor) push within their tab. Tab headers + titles come from i18next
// (@aperio/locales); every domain type from @aperio/shared; persistence through
// the shared Rust core via the cal-ffi bridge.

const Tab = createNativeBottomTabNavigator<RootTabParamList>();

const TAB_IMAGES = {
  tasks: tasksIcon,
  calendar: calendarIcon,
  contacts: contactsIcon,
  settings: settingsIcon,
};

/// One icon per platform, because the two tab bars take different things.
///
/// iOS gets an SF Symbol, which is what a UITabBarController wants and what
/// scales with the user's Dynamic Type setting. Android's side of the library
/// resolves icons through Coil from an image URI and has no notion of SF
/// Symbols at all — handing it `{ sfSymbol }` is not an error, it simply
/// produces no icon, which is how three of these tabs came to render as blank
/// space. The PNGs are flat silhouettes on transparency: Material tints
/// menu-item icons from its own active/inactive colour list, so one asset
/// serves both the light and the dark theme.
function tabIcon(key: keyof typeof TAB_IMAGES, sfSymbol: SFSymbol) {
  return Platform.OS === 'ios' ? { sfSymbol } : TAB_IMAGES[key];
}

const TasksStack = createNativeStackNavigator<RootStackParamList>();
const CalendarStack = createNativeStackNavigator<RootStackParamList>();
const ContactsStack = createNativeStackNavigator<RootStackParamList>();
const SettingsStack = createNativeStackNavigator<RootStackParamList>();

// Persisted last-open navigation state (the active tab + the view/route within
// it), so reopening the app restores where you left off — like the desktop.
// Survives launches via AsyncStorage; a corrupt value just falls back to the
// default tab.
// The navigation state holds whole rows in some route params (an import's
// events, an invitation's or a move's event). A build whose rows changed shape
// must not restore the older ones: the core reads them without what moved
// (0.3.0: the zone left the repeat, DESIGN-event-time-zone.md, T1). Such a
// change takes a new key.
const NAV_STATE_KEY = 'aperio.nav.state.v2';

// Screens that keep the native bottom tab bar: the four tab roots PLUS the
// alternate calendar views (Week/Month/Agenda/Year are siblings of the Day view
// reached via `navigation.replace`, not drill-downs, so the bar stays). On a
// real drill-down (Sync, Accounts, the editors, Lists, …) the bar is hidden so
// it doesn't sit in the screen's VoiceOver swipe order — a sub-screen should
// never let the user swipe left into the tab bar (reported on iOS).
const TAB_ROOT_ROUTES = new Set([
  'Tasks',
  'Events',
  'Contacts',
  'Settings',
  'Week',
  'Month',
  'Agenda',
  'Year',
]);

// The header sync indicator, shared by every main screen. The native tab bar
// announces each tab's own title fine, but it has no slot for an EXTRA custom
// accessible control like this status pill — so it lives in the header instead.
const syncHeaderRight = () => <SyncStatusButton />;

// Native header page titles ("Monatsansicht", …) render very large by
// default; a smaller title keeps the chrome proportionate to the content.
const stackScreenOptions = {
  headerTitleStyle: { fontSize: 15, fontWeight: '600' as const },
};

/**
 * A tab's stack options: on iOS its tab roots end at the top of the native
 * tab bar.
 *
 * The bar floats over the scene, and padding a root's scroll CONTENT (what
 * every root did) only made its last rows scrollable clear of it. The scroll
 * view itself still ran under the bar, so VoiceOver counted a row behind the
 * bar as on screen, did not scroll it up, and its double tap — a touch at the
 * row's centre — landed on the bar: the last setting opened the calendar tab.
 * Padding the scene keeps every row of every root, present or future, inside
 * the visible part, so VoiceOver scrolls a row up before it activates it.
 *
 * Keyed on {@link TAB_ROOT_ROUTES}, the set that decides where the bar is
 * shown at all, so the two cannot disagree. Android lays its bar out below
 * the scene, so nothing is needed there. Called inside each stack: the bar's
 * measured height is only known within the tab view.
 */
function useStackScreenOptions() {
  const inset = useTabBarInset();
  const rootOptions = useMemo(
    () => ({ ...stackScreenOptions, contentStyle: { paddingBottom: inset } }),
    [inset],
  );
  return useCallback(
    ({ route }: { route: { name: string } }) =>
      Platform.OS === 'ios' && TAB_ROOT_ROUTES.has(route.name)
        ? rootOptions
        : stackScreenOptions,
    [rootOptions],
  );
}

/** Name of the deepest focused route across the nested navigators. */
function deepestRouteName(
  state: NavigationState | PartialState<NavigationState> | undefined,
): string | undefined {
  if (state == null || state.routes.length === 0) return undefined;
  const index = state.index ?? state.routes.length - 1;
  const route = state.routes[index];
  return route.state ? deepestRouteName(route.state) : route.name;
}

/** Rewrite every restored route's `anchor` param to today's ISO (recursing
 *  into nested navigators), keeping route names + all other params intact.
 *  Backs the "start on today" pref: the app reopens on the same view/tab but
 *  centred on today. Screens seed their day from `route.params.anchor`, so
 *  overwriting it is all that's needed. */
function seedAnchorsToToday(
  state: PartialState<NavigationState>,
): PartialState<NavigationState> {
  const todayIso = new Date().toISOString();
  return {
    ...state,
    routes: state.routes.map((route) => {
      const params = route.params as Record<string, unknown> | undefined;
      return {
        ...route,
        ...(params && 'anchor' in params
          ? { params: { ...params, anchor: todayIso } }
          : {}),
        ...(route.state ? { state: seedAnchorsToToday(route.state) } : {}),
      };
    }),
  };
}

function TasksStackNav() {
  const { t } = useTranslation();
  const screenOptions = useStackScreenOptions();
  return (
    <TasksStack.Navigator initialRouteName="Tasks" screenOptions={screenOptions}>
      <TasksStack.Screen
        name="Tasks"
        component={TasksScreen}
        options={{ title: t('views.tasks.title'), headerRight: syncHeaderRight }}
      />
      <TasksStack.Screen
        name="Lists"
        component={ListsScreen}
        options={{ title: t('mobile.listsButtonLabel') }}
      />
      <TasksStack.Screen
        name="ListEditor"
        component={ListEditorModal}
        options={{ presentation: 'modal', title: t('mobile.manageList') }}
      />
      {/* Members manager — pushed from the list editor; its own header title is
          set per-list in the screen. */}
      <TasksStack.Screen
        name="TaskMembers"
        component={TaskMembersScreen}
        options={{ title: t('mobile.manageList') }}
      />
      <TasksStack.Screen
        name="QuickAdd"
        component={QuickAddTaskModal}
        options={{ presentation: 'modal', title: t('dialogs.quickAddTask.title') }}
      />
      <TasksStack.Screen
        name="TaskEditor"
        component={TaskEditorModal}
        getId={taskEditorRouteId}
        options={{ presentation: 'modal', title: t('mobile.newTaskLabel') }}
      />
      <TasksStack.Screen
        name="PlanTask"
        component={PlanTaskModal}
        options={{ presentation: 'modal', title: t('mobile.plan') }}
      />
      <TasksStack.Screen
        name="MoveCopy"
        component={MoveCopyModal}
        options={{ presentation: 'modal', title: t('mobile.moveCopy') }}
      />
      <TasksStack.Screen
        name="Search"
        component={SearchScreen}
        options={{ presentation: 'modal', title: t('dialogs.search.title') }}
      />
      {/* Search lists BOTH kinds, so an event hit must open its editor on THIS
          stack (else navigate() bubbles to the Calendar tab + strands Search). */}
      <TasksStack.Screen
        name="EventEditor"
        component={EventEditorModal}
        options={{ presentation: 'modal', title: t('dialogs.event.newTitle') }}
        getId={importRouteId}
      />
      <TasksStack.Screen
        name="SendInvitation"
        component={SendInvitationModal}
        options={{ presentation: 'modal', title: t('dialogs.sendInvitation.title') }}
      />
    </TasksStack.Navigator>
  );
}

function CalendarStackNav() {
  const { t } = useTranslation();
  const screenOptions = useStackScreenOptions();
  return (
    <CalendarStack.Navigator initialRouteName="Events" screenOptions={screenOptions}>
      <CalendarStack.Screen
        name="Events"
        component={EventsScreen}
        options={{ title: t('mobile.eventsTitle'), headerRight: syncHeaderRight }}
      />
      <CalendarStack.Screen
        name="Week"
        component={WeekScreen}
        options={{ title: t('views.week.title'), headerRight: syncHeaderRight }}
      />
      <CalendarStack.Screen
        name="Month"
        component={MonthScreen}
        options={{ title: t('views.month.title'), headerRight: syncHeaderRight }}
      />
      <CalendarStack.Screen
        name="Agenda"
        component={AgendaScreen}
        options={{ title: t('views.agenda.title'), headerRight: syncHeaderRight }}
      />
      <CalendarStack.Screen
        name="Year"
        component={YearScreen}
        options={{ title: t('views.year.title'), headerRight: syncHeaderRight }}
      />
      <CalendarStack.Screen
        name="Calendars"
        component={CalendarsScreen}
        options={{ title: t('sidebar.calendars') }}
      />
      <CalendarStack.Screen
        name="FileImport"
        component={FileImportScreen}
        options={{ presentation: 'modal', title: t('fileImport.dialogTitle') }}
        getId={({ params }) => params.token}
      />
      <CalendarStack.Screen
        name="CalendarEditor"
        component={CalendarEditorModal}
        options={{ presentation: 'modal', title: t('sidebar.calendars') }}
      />
      <CalendarStack.Screen
        name="EventEditor"
        component={EventEditorModal}
        options={{ presentation: 'modal', title: t('dialogs.event.newTitle') }}
        getId={importRouteId}
      />
      <CalendarStack.Screen
        name="SendInvitation"
        component={SendInvitationModal}
        options={{ presentation: 'modal', title: t('dialogs.sendInvitation.title') }}
      />
      {/* Quick-adds reachable from the calendar create affordances (header
          "New Event", per-day "+ new event / + new task", day activation) so
          the modal stays in the calendar tab instead of bubbling to Tasks. */}
      <CalendarStack.Screen
        name="QuickAddEvent"
        component={QuickAddEventModal}
        options={{ presentation: 'modal', title: t('dialogs.quickAdd.title') }}
      />
      <CalendarStack.Screen
        name="QuickAdd"
        component={QuickAddTaskModal}
        options={{ presentation: 'modal', title: t('dialogs.quickAddTask.title') }}
      />
      <CalendarStack.Screen
        name="MoveCopy"
        component={MoveCopyModal}
        options={{ presentation: 'modal', title: t('mobile.moveCopy') }}
      />
      {/* Event groups are reached from an event row, which only the calendar
          stack has — the tasks stack never shows one. */}
      <CalendarStack.Screen
        name="EventGroup"
        component={EventGroupModal}
        options={{ presentation: 'modal', title: t('dialogs.eventGroup.title') }}
      />
      <CalendarStack.Screen
        name="EventGroupCarry"
        component={EventGroupCarryModal}
        options={{
          presentation: 'modal',
          title: t('dialogs.eventGroupCarry.title'),
        }}
      />
      <CalendarStack.Screen
        name="Search"
        component={SearchScreen}
        options={{ presentation: 'modal', title: t('dialogs.search.title') }}
      />
      {/* Search lists BOTH kinds, so a task hit must open its editor on THIS
          stack (else navigate() bubbles to the Tasks tab + strands Search). */}
      <CalendarStack.Screen
        name="TaskEditor"
        component={TaskEditorModal}
        getId={taskEditorRouteId}
        options={{ presentation: 'modal', title: t('mobile.newTaskLabel') }}
      />
    </CalendarStack.Navigator>
  );
}

function ContactsStackNav() {
  const { t } = useTranslation();
  const screenOptions = useStackScreenOptions();
  return (
    <ContactsStack.Navigator initialRouteName="Contacts" screenOptions={screenOptions}>
      <ContactsStack.Screen
        name="Contacts"
        component={ContactsScreen}
        options={{ title: t('sidebar.contactLists'), headerRight: syncHeaderRight }}
      />
      <ContactsStack.Screen
        name="ContactLists"
        component={ContactListsScreen}
        options={{ title: t('mobile.manageContactLists') }}
      />
      <ContactsStack.Screen
        name="ContactEditor"
        component={ContactEditorModal}
        options={{ presentation: 'modal', title: t('dialogs.contact.createTitle') }}
      />
    </ContactsStack.Navigator>
  );
}

function SettingsStackNav() {
  const { t } = useTranslation();
  const screenOptions = useStackScreenOptions();
  return (
    <SettingsStack.Navigator initialRouteName="Settings" screenOptions={screenOptions}>
      <SettingsStack.Screen
        name="Settings"
        component={SettingsScreen}
        options={{ title: t('dialogs.settings.title') }}
      />
      <SettingsStack.Screen
        name="General"
        component={GeneralSettingsScreen}
        options={{ title: t('dialogs.settings.tabs.general') }}
      />
      <SettingsStack.Screen
        name="Accounts"
        component={AccountsScreen}
        options={{ title: t('dialogs.accounts.title') }}
      />
      <SettingsStack.Screen
        name="Sync"
        component={SyncScreen}
        options={{ title: t('mobile.syncTitle') }}
      />
      <SettingsStack.Screen
        name="Conflicts"
        component={ConflictsScreen}
        options={{ title: t('dialogs.syncConflicts.title') }}
      />
      <SettingsStack.Screen
        name="PendingChanges"
        component={PendingChangesScreen}
        options={{ title: t('pendingChanges.title') }}
      />
      {/* From its notification, which may be tapped while an editor is open: a
          card of this stack would come up behind the editor's sheet on iOS. */}
      <SettingsStack.Screen
        name="PendingChangesSheet"
        component={PendingChangesSheet}
        getId={({ params }) => params.tapToken}
        options={{ presentation: 'modal', title: t('pendingChanges.title') }}
      />
      <SettingsStack.Screen
        name="Reminders"
        component={RemindersScreen}
        options={{ title: t('dialogs.reminders.title') }}
      />
      {/* The reminders overview drills into the underlying item, so its editors
          must live on THIS stack (else navigate() bubbles to another tab). */}
      <SettingsStack.Screen
        name="TaskEditor"
        component={TaskEditorModal}
        getId={taskEditorRouteId}
        options={{ presentation: 'modal', title: t('mobile.newTaskLabel') }}
      />
      <SettingsStack.Screen
        name="EventEditor"
        component={EventEditorModal}
        options={{ presentation: 'modal', title: t('dialogs.event.newTitle') }}
        getId={importRouteId}
      />
      <SettingsStack.Screen
        name="SendInvitation"
        component={SendInvitationModal}
        options={{ presentation: 'modal', title: t('dialogs.sendInvitation.title') }}
      />
      <SettingsStack.Screen
        name="ColorLabels"
        component={ColorLabelsScreen}
        options={{ title: t('dialogs.colorLabels.title') }}
      />
      <SettingsStack.Screen
        name="DayMarkers"
        component={DayMarkersScreen}
        options={{ title: t('dialogs.settings.dayMarkers.heading') }}
      />
      <SettingsStack.Screen
        name="Signatures"
        component={SignaturesScreen}
        options={{ title: t('dialogs.settings.signatures.heading') }}
      />
      <SettingsStack.Screen
        name="Logs"
        component={LogsScreen}
        options={{ title: t('dialogs.settings.tabs.logs') }}
      />
      <SettingsStack.Screen
        name="Feedback"
        component={FeedbackScreen}
        options={{ title: t('dialogs.settings.tabs.feedback') }}
      />
      <SettingsStack.Screen
        name="FeedbackLogs"
        component={FeedbackLogsScreen}
        options={{ title: t('dialogs.settings.feedback.logsLabel') }}
      />
      <SettingsStack.Screen
        name="TaskSettings"
        component={TaskSettingsScreen}
        options={{ title: t('dialogs.settings.tabs.tasks') }}
      />
      {/* Contacts settings live under Settings (not the Contacts tab) — the
          desktop groups them under settings, so this is their only home. */}
      <SettingsStack.Screen
        name="ContactSettings"
        component={ContactsSettingsScreen}
        options={{ title: t('dialogs.settings.tabs.contacts') }}
      />
      {/* The Settings hub cross-links to the calendar/list catalogs (the
          per-container settings live in their editors), so the catalogs AND
          their whole drill chain (editor, members) must live on THIS stack —
          navigate() to a route only another tab's stack knows is silently
          dropped (same rule as the reminders editors above). */}
      <SettingsStack.Screen
        name="Calendars"
        component={CalendarsScreen}
        options={{ title: t('sidebar.calendars') }}
      />
      <SettingsStack.Screen
        name="FileImport"
        component={FileImportScreen}
        options={{ presentation: 'modal', title: t('fileImport.dialogTitle') }}
        getId={({ params }) => params.token}
      />
      <SettingsStack.Screen
        name="CalendarEditor"
        component={CalendarEditorModal}
        options={{ presentation: 'modal', title: t('sidebar.calendars') }}
      />
      <SettingsStack.Screen
        name="Lists"
        component={ListsScreen}
        options={{ title: t('mobile.listsButtonLabel') }}
      />
      <SettingsStack.Screen
        name="ListEditor"
        component={ListEditorModal}
        options={{ presentation: 'modal', title: t('mobile.manageList') }}
      />
      <SettingsStack.Screen
        name="TaskMembers"
        component={TaskMembersScreen}
        options={{ title: t('mobile.manageList') }}
      />
    </SettingsStack.Navigator>
  );
}

export default function App() {
  // ThemeProvider sits above everything that needs the OS-derived theme (the
  // nav chrome, the status bar, every screen via useThemedStyles).
  return (
    <SafeAreaProvider>
      <ThemeProvider>
        {/* The optional app lock covers EVERYTHING below it (device-local,
            default off) — content stays mounted behind the cover, so sync,
            reminders and navigation state survive a lock. */}
        <AppLockGate>
          <AppContent />
        </AppLockGate>
      </ThemeProvider>
    </SafeAreaProvider>
  );
}

/** Runs the day-start checks (it needs the task store, so it lives inside
 *  TaskStoreProvider) and renders the review modal when the gate opens it. The
 *  modal overlays whatever tab is focused — it's app-global, not per-stack. */
function DayStartChecks() {
  const { reviewOpen, closeReview, reviewRequested, reviewLead } = useDayStartChecks();
  return (
    <DayStartReviewModal
      visible={reviewOpen}
      onClose={closeReview}
      requested={reviewRequested}
      lead={reviewLead}
    />
  );
}

/** Keeps the app-icon badge (today's open tasks + upcoming events) in sync. It
 *  reads the task store's dataVersion, so it mounts inside TaskStoreProvider. */
function AppBadge() {
  useAppBadge();
  return null;
}

/** Keeps the home-screen widgets fed with what is next. Same reason it lives
 *  here as the badge: it reads the task store's dataVersion. */
function WidgetSnapshot() {
  useWidgetSnapshot();
  return null;
}

function AppContent() {
  const { t } = useTranslation();
  const theme = useTheme();
  // Apply the stored language override (if any) over the device-locale default.
  useStoredLanguage();
  // JS-driven sync: full round on launch + every foreground-resume, a push on
  // background, and a debounced push after each mutation (wired in the api
  // clients). The mobile stand-in for the desktop SyncScheduler.
  useSyncTriggers();
  // Schedule reminders as ahead-of-time OS notifications (reschedule on launch +
  // foreground + after mutations). The mobile stand-in for the desktop reminder
  // worker; triggers come from the shared core via cal-ffi.
  useReminderTriggers();
  // External-cache live-update: a background refresh / warm pass pushes
  // `cache_updated`; this announces it politely + live-reloads the focused view
  // (the user-chosen behaviour). The bus the screens subscribe to via
  // useCacheReload is driven here.
  useCacheUpdates();
  // App-root refresh-error watcher: fetches the per-account refresh-error
  // aggregate no matter which screen the user lands on, and makes the ONE
  // polite announcement when a new account starts failing. Screens (Sync /
  // Calendars / Lists banners, the header sync button) only subscribe.
  useEffect(() => {
    startRefreshErrorsWatcher();
  }, []);
  // The pending changes, read once here and again whenever the core says so:
  // the settings, their badge and the header button only subscribe.
  useEffect(() => watchPendingChanges(), []);
  // Says once what became of the changes that waited for their provider.
  usePendingNews();
  // What was asked of Siri and failed, where the app ended before it said so.
  useEffect(() => void showRequestNotices(), []);
  // Sends them on as the app is left, and says what is left then.
  usePendingInBackground();
  const pending = usePendingValue(pendingNeedsYou);
  // App-wide sync status: a Settings-tab badge for sighted users + spoken
  // announcements of attention-class transitions (conflict / failure /
  // schema-too-old) for screen-reader users. The data is already bridged.
  const sync = useSyncStatus();
  // Hide the native tab bar on every drill-down screen (it belongs only on the
  // four tab roots), so VoiceOver can't reach it from a sub-screen's content.
  const [tabBarHidden, setTabBarHidden] = useState(false);
  // Restore the last-open view on launch + persist it on every navigation, so
  // reopening lands where you left off (desktop parity). A corrupt/unreadable
  // saved value falls back to the default initial route.
  const [navReady, setNavReady] = useState(false);
  const [initialNavState, setInitialNavState] = useState<
    PartialState<NavigationState> | undefined
  >(undefined);
  // Once the navigation tree is about to paint, arm the startup gate that
  // holds back the app-global scans (badge, day-start, reminder replan)
  // until the first paint has settled — their fan-outs otherwise compete
  // with the visible screen's first reads.
  useEffect(() => {
    if (!navReady) return;
    return armStartupGate();
  }, [navReady]);
  useEffect(() => {
    let cancelled = false;
    // Load the device-local theme choice alongside the nav state: both gate
    // `navReady`, so a pinned theme is resolved BEFORE the first visible
    // frame (the splash screen covers the wait) instead of racing it and
    // flashing the system palette on cold start. The synced start-on-today
    // pref joins them so, when on, the restored views open on today, and the
    // two week prefs so the calendar screens start on the stored week start
    // and week numbers instead of correcting their heading after opening.
    const navRestore = Promise.all([
      AsyncStorage.getItem(NAV_STATE_KEY),
      readStartOnToday(),
    ])
      .then(([saved, startToday]) => {
        if (cancelled || saved == null) return;
        try {
          let parsed = JSON.parse(saved) as PartialState<NavigationState>;
          // Start-on-today: keep WHICH view/tab was open, but reset its date to
          // today by rewriting every restored route's `anchor` param (screens
          // seed their day from it). Off (default) restores the last day as-is.
          if (startToday) parsed = seedAnchorsToToday(parsed);
          setInitialNavState(parsed);
          // onStateChange does NOT fire for a restored initialState, so compute
          // the tab-bar visibility from it here — otherwise relaunching the app
          // on a drill-down screen shows the bar (in VoiceOver's swipe order)
          // until the next navigation.
          setTabBarHidden(!TAB_ROOT_ROUTES.has(deepestRouteName(parsed) ?? ''));
        } catch {
          // Corrupt value — ignore and use the default initial route.
        }
      })
      .catch(() => {});
    Promise.allSettled([
      navRestore,
      loadThemeModePref(),
      readWeekStart(),
      readWeekNumbers(),
    ]).then(() => {
      if (!cancelled) setNavReady(true);
    });
    return () => {
      cancelled = true;
    };
  }, []);
  // Memoize the navigator so an unrelated app-shell re-render (e.g. the 30s
  // sync-status poll) doesn't reconcile the native nav/tab views — that
  // reconciliation resets the VoiceOver cursor mid-navigation. It rebuilds ONLY
  // when something the tabs actually render changes (language, the sync badge,
  // tab-bar visibility).
  const tabBadge = settingsBadge(sync.badge, pending);
  const tabs = useMemo(
    () => (
      <Tab.Navigator
        initialRouteName="TasksTab"
        tabBarHidden={tabBarHidden}
        // Android only, and not cosmetic. TabView defaults this to
        // `Platform.OS !== 'android' ? true : undefined`, and on Android
        // undefined means Material's LABEL_VISIBILITY_AUTO — which from FOUR
        // items on shows the label of the SELECTED item only. With four tabs
        // that hid three of the four labels, and together with icons that
        // existed for iOS alone it left three tabs as blank space, appearing
        // only once tapped. iOS already defaults to true; this just says so.
        labeled
      >
        <Tab.Screen
          name="TasksTab"
          component={TasksStackNav}
          options={{
            title: t('views.tasks.title'),
            tabBarIcon: () => tabIcon('tasks', 'checklist'),
          }}
        />
        <Tab.Screen
          name="CalendarTab"
          component={CalendarStackNav}
          options={{
            title: t('mobile.eventsButtonLabel'),
            tabBarIcon: () => tabIcon('calendar', 'calendar'),
          }}
        />
        <Tab.Screen
          name="ContactsTab"
          component={ContactsStackNav}
          options={{
            title: t('sidebar.contactLists'),
            tabBarIcon: () => tabIcon('contacts', 'person.2'),
          }}
        />
        <Tab.Screen
          name="SettingsTab"
          component={SettingsStackNav}
          options={{
            title: t('dialogs.settings.title'),
            tabBarIcon: () => tabIcon('settings', 'gearshape'),
            // Flag sync issues and changes that wait for a decision on the
            // Settings tab (both live under it) with a badge. The native tab bar has no per-tab slot for an EXTRA custom
            // accessibility announcement (the tab's own title is announced, but
            // there's no hook to fold the sync state into it), so the spoken
            // sync state comes from useSyncStatus's live-region announcements of
            // attention-class transitions plus the header indicator.
            tabBarBadge: tabBadge,
          }}
        />
      </Tab.Navigator>
    ),
    [t, tabBarHidden, tabBadge],
  );
  // Hold the first render until the saved nav state is loaded, so we don't flash
  // the default tab before restoring (the splash screen covers this brief gap).
  if (!navReady) return null;
  return (
    <>
      {/* Dark status-bar glyphs on the light background, light glyphs on the
          dark / high-contrast backgrounds. */}
      <StatusBar style={theme.mode === 'light' ? 'dark' : 'light'} />
      <NavigationContainer
        ref={navigationRef}
        theme={navigationThemeFor(theme)}
        initialState={initialNavState}
        onStateChange={(state) => {
          setTabBarHidden(!TAB_ROOT_ROUTES.has(deepestRouteName(state) ?? ''));
          if (state) void AsyncStorage.setItem(NAV_STATE_KEY, JSON.stringify(state));
        }}
      >
        <TaskStoreProvider>
          {/* Day-start checks (deadline-pin + the review modal) — need the task
              store, so they mount inside the provider; the review modal overlays
              the focused tab when the gate opens it. */}
          <DayStartChecks />
          {/* A tap on a reminder opens its appointment or task, on the
              day-start notification the review (TODO A5). After the unlock,
              like the review: both present above the lock cover. */}
          <ReminderTapRouter />
          {/* §19.11 first-launch wizard gate. On a genuinely fresh instance (no
              account / no sync / empty store) it opens the wizard once;
              otherwise it's a no-op. */}
          <FirstLaunchWizardGate />
          {/* Asks the OS for the device calendars when it never asked on
              this phone and a "this device" account exists (decision 166;
              on Android, Aperio's own record of having asked decides,
              decision 172), and notices a grant given in the OS settings on
              the return. */}
          <DeviceAccessGate />
          {/* App-icon badge: today's open tasks + upcoming events. */}
          <AppBadge />
          <WidgetSnapshot />
          {/* Shared event-scope chooser (delete/edit "this occurrence / this and
              all following / whole series") on Android; iOS asks it in a native
              alert. App-global so the row handlers can open it imperatively;
              overlays whatever tab/editor is focused. */}
          {Platform.OS === 'android' && <EventScopeDialogHost />}
          {/* The "please wait" alert of a write in steps or a feedback send,
              the system's own, above whatever screen or sheet is open. */}
          <StepWriteWaitHost />
          {/* A calendar file shared into Aperio or opened in it from another
              app (DESIGN-file-import.md, I5): opens the editor or the import
              list in the calendar tab, over whatever is focused. */}
          <IncomingFileImport />
          <InvitationSendOfferHost />
          {/* The root sync-status poll feeds the per-screen header indicator
              (the native tab bar has no slot for an extra custom control). */}
          <SyncStatusContext.Provider value={sync}>{tabs}</SyncStatusContext.Provider>
        </TaskStoreProvider>
      </NavigationContainer>
    </>
  );
}
