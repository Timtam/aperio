type Screen = { name: string; params?: object };
type Tab = { name: string; params?: object; state?: { routes: readonly object[] } };
type Tabs = { routes: readonly Tab[] };

const routeOf = (tabs: Tabs | undefined, tab: string) =>
  tabs?.routes.find((route) => route.name === tab);

/** `routes` with `screen` on top, where it does not lie there already. */
function withOnTop(routes: readonly object[], screen: Screen): readonly object[] {
  const top = routes.at(-1) as Screen | undefined;
  const isThere = top?.name === screen.name && top.params === screen.params;
  return isThere ? routes : [...routes, screen];
}

/**
 * `noted`, the state the navigation holds, with `tab` in front and `screen` on top
 * of what that held when the app was closed; `null` where the tab is `mounted`
 * already, or held nothing.
 *
 * The tabs mount as they are first shown. Until then the screens a tab brought
 * back from the last session are only noted down, and React Navigation passes over
 * a screen that is named while it takes them (7.21): a tapped notification that
 * started the app would show the tab alone. So the screen is noted down with them.
 * What a tab was opened with before (`params`) named a screen too, and is over.
 * Marked `stale` the navigation puts the rest right, such as where "back" leads.
 */
export function onRestoredTab<Noted extends Tabs>(
  noted: Noted,
  mounted: Tabs | undefined,
  tab: string,
  screen: Screen,
): (Noted & { stale: true; index: number }) | null {
  const held = routeOf(noted, tab)?.state;
  if (held == null || routeOf(mounted, tab)?.state != null) return null;
  const now = { params: undefined, state: { routes: withOnTop(held.routes, screen) } };
  return {
    ...noted,
    stale: true,
    index: noted.routes.findIndex((route) => route.name === tab),
    routes: noted.routes.map((route) => (route.name === tab ? { ...route, ...now } : route)),
  };
}
