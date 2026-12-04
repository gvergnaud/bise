// plugins/doc-sheets · an xlsx opens in Sheets (plugins/sheets), bise's own view on @bise/view, in
// the desktop's document tab, and its grid draws its cells (xlsx-blank: in dark the tab showed its
// formula bar and sheet tabs over an empty grid). The break crossed the host's frame: the host
// gives the view its tokens (src/views/context.ts), dark's rules are `color-mix(...)`
// (src/ds/tokens.css), Sheets colored its gridlines with one and Univer's canvas threw on it in
// every render. On FakeCore, as plugins/doc-preview: the tab asks view/open, the core answers a
// live session, and a pages server here serves the view's origin as the hub does (the real
// sandbox proxy read from views.rs, Sheets' folder, bise's view kit and office reader under
// /f/<session>/, the CSP view_csp.rs writes for a document view with its own files). The
// workbook is made here with the office SDK (no file on disk).
// Passes when, light and dark, the grid's canvas has drawn pixels and the view threw nothing.
// The grid's bundle (built, gitignored) goes in Sheets' folder first: scripts/bins.sh office-sheet,
// this tree's build (a cache hit is a copy, a miss builds it); a clean release tree had none there
// (red in desktop-v2026.12.2's checks). Shots: doc-sheets-<theme>.png for designer. Owner: apps-host.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { FakeCore, launchDesktop, test, expect } from '../../harness';

const ROOT = path.resolve(__dirname, '..', '..', '..', '..', '..');
const VIEW_DIR = path.join(ROOT, 'plugins/sheets/ai.mistral.vibe/views/grid');
const KIT_DIR = path.join(ROOT, 'kit/view');
execFileSync('bash', [path.join(ROOT, 'scripts', 'bins.sh'), '--src', ROOT, 'office-sheet'], { stdio: 'ignore', timeout: 600_000 });
const OFFICE = path.join(ROOT, 'office/dist/office.js');

const HOME = 'bise-home-00000000';
const P = 'harness-1a2b3c4d';
const NOW = Date.now();
const MIN = 60_000;
const SID = '0123456789abcdef0123456789abcdef';
const HANDLE = 'view-file://fedcba9876543210fedcba9876543210';
const HASH = '0123456789abcdef';
const ID = 'achats';
const NAME = 'achats.xlsx';
const MIME = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
// view_csp.rs for a document view with its own files, nothing declared
const CSP = "default-src 'none'; script-src 'unsafe-inline' 'self'; style-src 'unsafe-inline' 'self'; img-src data: blob: 'self'; media-src data: blob: 'self'; font-src data: 'self'; connect-src 'self'; frame-src blob: 'self'; base-uri 'self'";
const TYPES: Record<string, string> = { '.css': 'text/css', '.js': 'text/javascript' };

/** The sandbox proxy the pages server writes (views.rs PROXY), read from the Rust source. */
function proxyPage(base: string): string {
  const src = readFileSync(path.join(ROOT, 'rust/switchboard/src/pages/views.rs'), 'utf8');
  const m = /const PROXY: &str = r#"([\s\S]*?)"#;/.exec(src);
  if (m?.[1] === undefined) throw new Error('no PROXY in views.rs');
  const js = (s: string) => JSON.stringify(s).replace(/</g, '\\u003c');
  return m[1].replace('__CSP__', js(CSP)).replace('__ALLOW__', js('')).replace('__BASE__', js(base));
}

/** A small workbook made with the office SDK: a list and its total. */
async function workbook(): Promise<Buffer> {
  type Office = { sheets: { create(o: { sheet: string; rows: unknown[][] }): Promise<{ save(): Promise<Uint8Array> }> } };
  // as an .mjs: office.js is an ES module in a folder with no package type, and the test's loader reads a .js as CommonJS
  const mjs = test.info().outputPath('office.mjs');
  mkdirSync(path.dirname(mjs), { recursive: true });
  copyFileSync(OFFICE, mjs);
  const { sheets } = (await import(pathToFileURL(mjs).href)) as Office;
  const book = await sheets.create({ sheet: 'totaux', rows: [['pièce', 'total'], ['séjour', 6574.4], ['cuisine', 1390.76], ['total', { formula: 'SUM(B2:B3)' }]] });
  return Buffer.from(await book.save());
}

/** Sheets' origin on the pages server: its proxy, its folder, the kit and the office reader under its session. */
async function viewServer(): Promise<{ server: Server; origin: string }> {
  let origin = '';
  const server = createServer((req, res) => {
    const url = new URL(req.url ?? '/', 'http://x');
    const send = (status: number, type: string, body: string | Buffer) => {
      res.writeHead(status, { 'content-type': type, 'content-security-policy': CSP });
      res.end(body);
    };
    const f = new RegExp(`^/f/${SID}/(~kit/view/|~kit/office/v1/)?([a-z.-]+\\.(?:js|css))$`).exec(url.pathname);
    if (url.pathname === '/mcp-app' && url.searchParams.get('s') === SID) send(200, 'text/html; charset=utf-8', proxyPage(`${origin}/f/${SID}/`));
    else if (f?.[2] !== undefined) {
      const file = f[1] === '~kit/office/v1/' ? (f[2] === 'office.js' ? OFFICE : null) : path.join(f[1] === undefined ? VIEW_DIR : KIT_DIR, f[2]);
      let body: Buffer | null = null;
      try {
        body = file === null ? null : readFileSync(file);
      } catch {
        body = null;
      }
      if (body === null) send(404, 'text/plain', 'no such file');
      else send(200, TYPES[path.extname(f[2])] ?? 'text/plain', body);
    } else send(404, 'text/plain', 'no such file');
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  origin = `http://v-${HASH}.localhost:${String((server.address() as AddressInfo).port)}`;
  return { server, origin };
}

const opened = (origin: string, size: number) => ({
  kind: 'view',
  doc: SID,
  handle: HANDLE,
  document: { name: NAME, type: 'Excel workbook', version: 2, size, writable: false },
  opener: { plugin: 'sheets', tool: 'grid', app: 'Sheets' },
  origin,
  proxy: `${origin}/mcp-app?s=${SID}`,
  html: readFileSync(path.join(VIEW_DIR, 'index.html'), 'utf8'),
  csp: { connectDomains: [], resourceDomains: [], frameDomains: [], baseUriDomains: [] },
  permissions: [],
  declared: [],
  prefersBorder: false,
  toolInput: { file: { name: NAME, resourceUri: HANDLE } },
  toolResult: { structuredContent: {} },
  tool: { name: 'grid' },
});

const agent = (name: string) => ({ name, main: name === 'main', status: 'idle', archived: false, title: '', purpose: `${name}'s job`, since_ms: NOW - 14 * MIN, waits: 0, watching: [] });
const world = (theme: string) => [
  { ev: 'prefs', prefs: { onboarded: true, theme } },
  {
    ev: 'projects',
    projects: [
      { project: HOME, name: 'bise', path: '/nowhere', git: false, home: true, order: 0, agents: 1, working: 0, waits: 0, running: true },
      { project: P, name: 'harness', path: '/nowhere/harness', git: true, home: false, order: 1, agents: 2, working: 0, waits: 0, running: true },
    ],
  },
  { ev: 'welcome', project: P, proto: 1, workspace: '/nowhere/harness', name: 'harness' },
  { ev: 'agents', project: P, agents: [agent('main'), agent('perf')] },
  { ev: 'agents', project: HOME, agents: [agent('main')] },
  {
    ev: 'artifacts',
    project: P,
    items: [{ id: ID, kind: 'file', title: NAME, agent: 'perf', version: 2, at_ms: NOW - 5 * MIN, url: `/nowhere/w/${NAME}`, new: false, opener: { app: 'Sheets', plugin: 'sheets', tool: 'grid', type: '*.xlsx', type_title: 'Excel workbook' }, openers: [] }],
  },
];

for (const theme of ['light', 'dark']) {
  test(`plugins/doc-sheets: an xlsx in Sheets draws its cells (${theme})`, async () => {
    test.setTimeout(90_000);
    const bytes = await workbook();
    const v = await viewServer();
    const core = new FakeCore(world(theme) as unknown as ConstructorParameters<typeof FakeCore>[0], { hold: 'view_open' });
    const s = await launchDesktop({ core, route: `artifacts/${P}/${ID}`, size: '1400x900' });
    try {
      const thrown: string[] = [];
      s.page.on('pageerror', (e) => thrown.push(e.message));
      await core.result('view_open', undefined, opened(v.origin, bytes.length));
      await core.result('view_call', undefined, { contents: [{ uri: HANDLE, blob: bytes.toString('base64'), mimeType: MIME, _meta: { etag: 'e2', writable: false, size: bytes.length } }] });
      await core.release();
      await core.result('view_notes', undefined, { notes: [], detached: [] });
      await expect(s.page.getByTestId('app.panel.doc')).toBeVisible({ timeout: 10_000 });
      const frame = s.page.frameLocator('[data-testid^="views.frame."]').frameLocator('iframe');
      await expect(frame.locator('.g-univer canvas[data-u-comp="render-canvas"]').first()).toBeVisible({ timeout: 20_000 });
      // the grid's canvas (the largest render canvas: the formula bar's is one too) has drawn pixels
      const drawn = () =>
        frame.locator('body').evaluate(() => {
          const cs = Array.from(document.querySelectorAll<HTMLCanvasElement>('.g-univer canvas[data-u-comp="render-canvas"]'));
          const grid = cs.reduce<HTMLCanvasElement | null>((m, c) => (!m || c.width * c.height > m.width * m.height ? c : m), null);
          const data = grid && grid.width > 0 && grid.height > 0 ? grid.getContext('2d')?.getImageData(0, 0, grid.width, grid.height).data : undefined;
          let n = 0;
          if (data) for (let i = 3; i < data.length; i += 4) if ((data[i] ?? 0) > 0) n++;
          return n;
        });
      await expect.poll(drawn, { timeout: 10_000 }).toBeGreaterThan(1000);
      expect(thrown, 'the view threw while drawing').toEqual([]);
      await s.page.screenshot({ path: test.info().outputPath(`doc-sheets-${theme}.png`) });
    } finally {
      await s.close();
      v.server.close();
    }
  });
}
