// src/app/menus · useEntityMenu: a thing's native menu (bise fait mac, page native-mac mockup 9 and
// decision d4): the same menu on a right click and on its '…' (ds MoreButton), built from one pure
// action registry (registry.ts) and shown by macOS (window.bise.popupMenu, Electron's Menu.popup);
// a pick runs through run.ts. useAgentMenuBar keeps the menu bar's Agent menu on the agent in
// view (main/agentmenu.ts), with the same items. Every screen wires it in its own files:
// <ListRow onContextMenu={m.onContextMenu} end={<MoreButton menu={m} />} />. The facts are read
// from the store when the menu opens (no subscription per row). Owner: nm-menus.
import { useContext, useEffect, useMemo, type MouseEvent } from 'react';
import type { EntityMenu } from '@/ds';
import type { Agent, Artifact, Proc, ProjectRow, ScheduledTask } from '@/proto';
import { threadKey, useAgents, useStore, type Store } from '@/store';
import type { BiseApi, PopupAt } from '@/shared/api';
import { entityKey, type Entity } from '@/shared/entity';
import { closeOtherTabs, closeTab, moveTab, openTab, tabEntity, tabMoveable } from '../panel/tabs';
import { panelState } from '../panel/state';
import { isPinned, pinnedIn, pinSetOf, pinsOf, pinThing, procPinId, type PinKind } from '../pins';
import type { Prefs } from '@/settings/prefs';
import { MAIN, type Route } from '../route';
import { RouterContext, useRoute, useRouter, type Router } from '../router';
import { emitAction } from '../menu';
import { askEntityAction } from './actions';
import { keepSheet } from '@/agents/sheet';
import { openChange } from '@/review/openChange';
import { menuOf, type Act, type MenuFacts } from './registry';
import { runAct, type MenuFx } from './run';
import { viewsStore } from '@/views/window';
import { askMove, lastAt, movedWords, tellMoved, worksWithout } from '@/tasks/moveTo';

/** What the facts are read from: the store's rows, and the app's own view state. */
export interface FactReads {
  readonly projects: () => readonly ProjectRow[];
  readonly agents: (project: string) => readonly Agent[];
  readonly artifacts: (project: string) => readonly Artifact[];
  /** a task's name by its id (an artifact's Remove from <task>); none: its id */
  readonly taskName?: (project: string, id: string) => string | undefined;
  /** the feature flag tasks is on (docs/flags.md): off, no Move to task… rows */
  readonly tasksOn?: () => boolean;
  readonly processes: (project: string) => readonly Proc[];
  readonly scheduled: (project: string) => readonly ScheduledTask[];
  readonly pinned: (project: string, agent: string) => boolean;
  /** an artifact, a process or a timer is pinned (pins.ts: its kind and its pin id) */
  readonly pinnedThing: (kind: PinKind, project: string, id: string) => boolean;
  readonly reply: (project: string, agent: string) => string | undefined;
  /** a panel tab's thing (none: New tab, a terminal), whether it moves, closes, whether others are open */
  readonly tab: (id: string) => { readonly inner: Entity | undefined; readonly moveable: boolean; readonly closable: boolean; readonly others: boolean };
}

/** `e`'s facts now: its row by its ids (an agent by its name, 'main' by its flag). Pure but for the reads. */
export function factsOf(e: Entity, r: FactReads): MenuFacts {
  switch (e.kind) {
    case 'agent': {
      const row = r.agents(e.project).find((a) => (e.agent === MAIN ? a.main : a.name === e.agent));
      return { e, row, pinned: row !== undefined && r.pinned(e.project, row.name), reply: row !== undefined && r.reply(e.project, row.name) !== undefined };
    }
    case 'project':
      return { e, row: r.projects().find((p) => p.project === e.project) };
    case 'artifact': {
      const row = r.artifacts(e.project).find((a) => a.id === e.id);
      const tasks = (row?.works ?? []).map((w) => r.taskName?.(e.project, w) ?? w);
      return { e, row, pinned: r.pinnedThing('artifact', e.project, e.id), tasks, taskMoves: r.tasksOn?.() ?? false };
    }
    case 'process':
      return { e, row: r.processes(e.project).find((p) => p.agent === e.agent && p.id === e.id), pinned: r.pinnedThing('process', e.project, procPinId(e.agent, e.id)) };
    case 'scheduled':
      return { e, row: r.scheduled(e.project).find((t) => t.id === e.id), pinned: r.pinnedThing('schedule', e.project, String(e.id)) };
    case 'pr':
      return { e, row: r.artifacts(e.project).find((a) => a.pr != null && a.url === e.url) };
    case 'tab': {
      const t = r.tab(e.id);
      return { e, inner: t.inner === undefined ? undefined : factsOf(t.inner, r), moveable: t.moveable, closable: t.closable, others: t.others };
    }
    case 'skill':
    case 'view':
    case 'file':
      return { e };
    default:
      return { e };
  }
}

/** The agent's newest answer this window holds (its thread is open or was), as text. */
export function lastReply(store: Store, project: string, agent: string): string | undefined {
  const key = threadKey(project, agent);
  const order = store.threadOrder(key).order;
  for (let i = order.length - 1; i >= 0; i--) {
    const pos = order[i];
    if (pos === undefined) continue;
    const en = store.entry(key, pos);
    if (en?.kind === 'agent' && en.text.trim() !== '') return en.text;
  }
  return undefined;
}

function readsOf(store: Store): FactReads {
  return {
    projects: () => store.projects(),
    agents: (p) => store.agents(p),
    artifacts: (p) => store.artifacts(p),
    taskName: (p, id) => store.works(p).works.find((w) => w.id === id)?.name,
    tasksOn: () => store.flagOn('tasks'),
    processes: (p) => store.processes(p),
    scheduled: (p) => store.scheduled(p),
    pinned: (p, a) => isPinned(pinsOf(store.prefs() as Prefs | null), p, a),
    pinnedThing: (kind, p, id) => pinnedIn(pinSetOf(store.prefs() as Prefs | null, kind), p, id),
    reply: (p, a) => lastReply(store, p, a),
    tab: (id) => ({ inner: tabEntity(id), moveable: tabMoveable(id), closable: true, others: panelState.get().tabs.list.some((x) => x.id !== id) }),
  };
}

const biseOf = (): Partial<BiseApi> | undefined => (window as Partial<Window>).bise;

/** Is `route` the thread of `agent` (its screen takes ⌘.: it shows 'stopping'). Pure. */
export function inView(route: Route, project: string, agent: string, main: boolean): boolean {
  return route.screen === 'thread' && route.project === project && (route.agent === agent || (main && route.agent === MAIN));
}

/** The real effects, for this window. */
function fxOf(store: Store, router: Router | null): MenuFx {
  const bise = biseOf();
  return {
    command: (cmd) => {
      store.command(cmd);
    },
    stop: (project, agent) => {
      const main = store.agents(project).find((a) => a.name === agent)?.main === true;
      if (router !== null && inView(router.get(), project, agent, main)) emitAction('stop');
      else store.stop(project, agent);
    },
    rename: (e) => {
      if (askEntityAction('rename', e)) return;
      // nobody shows it to rename in place: the page that can (an agent's: its sheet, agents/sheet.ts)
      if (e.kind === 'agent') {
        keepSheet(e.project, { agent: e.agent, field: 'name' });
        router?.go({ screen: 'agents', project: e.project });
      } else if (e.kind === 'project') router?.go({ screen: 'settings', page: 'projects' });
    },
    changeModel: (e) => {
      if (askEntityAction('change-model', e) || e.kind !== 'agent') return;
      keepSheet(e.project, { agent: e.agent, field: 'model' });
      router?.go({ screen: 'agents', project: e.project });
    },
    openTab,
    // Open with: the document's tab (opened, or brought to the front) swaps its app (views store)
    setOpener: (project, type, pick) => {
      store.command({ cmd: 'opener_set', project, type, ...pick });
    },
    // Move to task… (F9, tasks/moveTo.ts): the picker where he clicked, or off one task at once
    moveTask: (project, id, how) => {
      const a = store.artifacts(project).find((x) => x.id === id);
      if (a === undefined) return;
      const thing = { kind: 'art' as const, project, id, page: a.kind === 'page', title: a.title, works: a.works ?? [] };
      if (how === 'move' || how === 'also') {
        askMove({ thing, mode: how, x: lastAt.x, y: lastAt.y });
        return;
      }
      const off = thing.works[how.remove];
      if (off === undefined) return;
      store.command({ cmd: 'task_move', project, art: id, page: thing.page, works: worksWithout(thing.works, off) });
      const name = store.works(project).works.find((w) => w.id === off)?.name ?? off;
      tellMoved({ thing, before: thing.works, words: movedWords('removed', a.title, name), at: Date.now() });
    },
    openWith: (project, id, pick) => {
      openTab({ kind: 'artifact', project, id });
      void viewsStore.reopen({ project, target: { kind: 'artifact', id } }, { pick });
    },
    openChange: (project, agent) => {
      openChange(store, router, project, { agent });
    },
    openWindow: (to) => bise?.openWindow?.(to),
    copy: (text) => void bise?.copy?.(text),
    showInFinder: (path) => void bise?.showInFinder?.(path),
    openPath: (path) => void bise?.openPath?.(path),
    quickLook: (path) => void bise?.quickLook?.(path),
    openExternal: (url) => void bise?.openExternal?.(url),
    pin: pinThing,
    reply: (p, a) => lastReply(store, p, a),
    closeTab,
    closeOtherTabs,
    moveTab,
  };
}

/** The '…' button's box when it has the focus (a row's MoreButton, the bar's BarMore), else none: at the pointer. */
function moreBox(): PopupAt | undefined {
  const el = document.activeElement;
  if (!(el instanceof HTMLElement) || el.getAttribute('aria-haspopup') !== 'menu') return undefined;
  const b = el.getBoundingClientRect();
  return { x: b.left, y: b.top, width: b.width, height: b.height };
}

/** Opens `e`'s menu now (under `at`, else at the pointer) and runs his pick. */
async function show(e: Entity, store: Store, router: Router | null, at: PopupAt | undefined): Promise<void> {
  const popup = biseOf()?.popupMenu;
  if (popup === undefined) return;
  const facts = factsOf(e, readsOf(store));
  const items = menuOf(facts);
  if (items.length === 0) return;
  const id = await popup(items, at);
  if (id !== null) runAct(id as Act, factsOf(e, readsOf(store)), fxOf(store, router));
}

/**
 * Runs one of the registry's acts on `e` with the same effects as its native menu: a screen that
 * draws its own menu (the gallery's ⋯, with its keys) and lists some of the registry's items (Open
 * with) runs his pick here, never a second copy of what it does.
 */
export function useRunAct(): (e: Entity, act: Act) => void {
  const store = useStore();
  const router = useContext(RouterContext);
  return useMemo(() => (e: Entity, act: Act) => { runAct(act, factsOf(e, readsOf(store)), fxOf(store, router)); }, [store, router]);
}

/** `e`'s menu: onContextMenu for a right click on its row or tab, open() for its '…'. */
export function useEntityMenu(e: Entity): EntityMenu {
  const store = useStore();
  // a row drawn outside the shell's router (a screen's own test, the gallery) still has its menu
  const router = useContext(RouterContext);
  // an Entity is a fresh object each render: its key is its identity
  const key = entityKey(e);
  return useMemo(
    () => ({
      onContextMenu: (ev: MouseEvent<HTMLElement>) => {
        ev.preventDefault();
        ev.stopPropagation();
        void show(e, store, router, undefined);
      },
      open: () => {
        void show(e, store, router, moreBox());
      },
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [key, store, router],
  );
}

/** The agent a route shows, if any. Pure. */
export function agentInView(route: Route): Entity | undefined {
  return route.screen === 'thread' ? { kind: 'agent', project: route.project, agent: route.agent } : undefined;
}

/**
 * In the shell: the menu bar's Agent menu is the agent in view's (its items again on every change
 * of its row); none in view: main dims every item (agentmenu.ts); a pick there runs like the '…'s.
 */
export function useAgentMenuBar(): void {
  const store = useStore();
  const router = useRouter();
  const route = useRoute();
  const e = agentInView(route);
  const agents = useAgents(e?.kind === 'agent' ? e.project : '');
  const items = useMemo(() => (e === undefined ? null : menuOf(factsOf(e, readsOf(store)))), [e?.kind === 'agent' ? e.agent : '', agents, store]); // eslint-disable-line react-hooks/exhaustive-deps
  const json = JSON.stringify(items);
  useEffect(() => {
    biseOf()?.agentMenu?.(items);
    // its items' words, not their object: a new agents event with the same menu sends nothing
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [json]);
  useEffect(() => {
    const on = biseOf()?.onAgentMenu;
    if (on === undefined) return;
    return on((id) => {
      const now = agentInView(router.get());
      if (now !== undefined) runAct(id as Act, factsOf(now, readsOf(store)), fxOf(store, router));
    });
  }, [store, router]);
}
