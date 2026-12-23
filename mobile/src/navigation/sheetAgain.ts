type Route = { name: string; key?: string; params?: object };
type Tabs = { routes: readonly { name: string; state?: { routes: readonly object[] } }[] };

/** What tells one sheet from the next. */
interface SheetParams {
  tapToken: string;
}

/** A sheet that is shown, and over what. */
export interface ShownSheet {
  params: SheetParams;
  /** The keys of the screens that lay open in the other tabs then. */
  over: readonly string[];
}

const stackOf = (tabs: Tabs | undefined, tab: string) =>
  tabs?.routes.find((route) => route.name === tab)?.state?.routes as readonly Route[] | undefined;

/**
 * The sheet `screen` of `tab` to open from outside and over whatever is open: the
 * one that lies on top of its tab still, which comes to the front then, or a new
 * one, told by `token`. `noted` is what the navigation holds, of which nothing is
 * on the screen yet in a tab that is not `mounted`; without it nothing was opened
 * since the start.
 *
 * With `layered` sheets lie over one another across the tabs, as on iOS: an editor
 * opened since in another tab covers the sheet, whichever tab is in front. Then a
 * second one has to lie over the editor, as closing the first would take the
 * editor along. `shown` is the sheet opened last since the start. What an earlier
 * one lay over says nothing any more: a start shows the tabs in another order.
 */
export function sheetAgain(
  noted: Tabs | undefined,
  mounted: Tabs | undefined,
  tab: string,
  screen: string,
  token: string,
  shown: ShownSheet | null,
  layered: boolean,
): ShownSheet {
  const others = mounted?.routes.filter((route) => route.name !== tab) ?? [];
  const over = others
    .flatMap((route) => stackOf(mounted, route.name)?.slice(1) ?? [])
    .flatMap((route) => route.key ?? []);
  const top = stackOf(noted, tab)?.at(-1);
  if (top?.name === screen) {
    const params = top.params as SheetParams;
    // It is put on top of all there is only now.
    if (!layered || stackOf(mounted, tab) == null) return { params, over };
    const under = shown?.params.tapToken === params.tapToken ? shown.over : [];
    if (over.every((key) => under.includes(key))) return { params, over: under };
  }
  return { params: { tapToken: token }, over };
}
