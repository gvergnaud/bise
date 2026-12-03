// @vitest-environment happy-dom
// A Board or Task tab while the feature flag tasks is off (docs/flags.md): it closes, never a blank
// tab (designer m_68276); on, it stays. Owner: tasks.
import { cleanup, render } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CorePort } from '@/shared/api';
import { Store, StoreProvider } from '@/store';
import { createRouter, RouterContext } from '@/app/router';

const closed = vi.hoisted(() => [] as { id: string; remember: boolean | undefined }[]);
vi.mock('./state', async (orig) => ({
  ...(await orig<typeof import('./state')>()),
  closeTabId: (id: string, opts: { readonly remember?: boolean } = {}) => closed.push({ id, remember: opts.remember }),
}));

const { ThingTab } = await import('./Thing');
const P = 'acme-1a2b3c4d';

function tab(on: boolean, kind: 'tasks' | 'task') {
  const port: CorePort = { send: () => undefined, onEvent: () => () => undefined, onState: () => () => undefined, state: () => Promise.resolve('up') };
  const store = new Store(port);
  store.apply({ ev: 'flags', on: on ? ['tasks'] : [] });
  const e = kind === 'task' ? ({ kind: 'task', project: P, id: 'kb' } as const) : ({ kind: 'tasks', project: P } as const);
  return render(
    <StoreProvider store={store}>
      <RouterContext value={createRouter({ screen: 'bise' })}>
        <ThingTab e={e} tabId={`t-${kind}`} />
      </RouterContext>
    </StoreProvider>,
  );
}

describe('a Board or Task tab and the feature flag tasks', () => {
  afterEach(() => {
    cleanup();
    closed.length = 0;
  });

  it('off: the tab closes at once, and ⇧⌘T never brings it back', () => {
    tab(false, 'tasks');
    tab(false, 'task');
    expect(closed).toEqual([
      { id: 't-tasks', remember: false },
      { id: 't-task', remember: false },
    ]);
  });

  it('on: it stays', () => {
    tab(true, 'tasks');
    tab(true, 'task');
    expect(closed).toEqual([]);
  });
});
