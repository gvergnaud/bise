import { describe, expect, it } from 'vitest';
import type { ComposerActions } from '@/composer';
import { readFrame } from './frameNote';
import { actInto } from './useFrameNote';

/** A composer that keeps what it was asked: the calls the screen around it made. */
function composer(): { acts: ComposerActions; calls: unknown[][] } {
  const calls: unknown[][] = [];
  const rec = (name: string) => (...args: unknown[]) => {
    calls.push([name, ...args]);
  };
  const acts = new Proxy({} as ComposerActions, { get: (_t, name) => rec(String(name)) });
  return { acts, calls };
}

const SRV = 'http://127.0.0.1:47438';
const w = { name: 'the frame' };
const at = { origin: SRV, source: w };
const fr = { origin: SRV, window: w };

describe("tab on a bise page's selected words: the thread's quote chip in the composer beside it (art-quote)", () => {
  it('{bise: quote} from that frame goes in as quote(text, the artifact title), the words read as a thread quote', () => {
    const m = readFrame({ bise: 'quote', text: 'Les replays viennent du cache plein\n\n' }, at, fr);
    expect(m).toEqual({ kind: 'quote', text: 'Les replays viennent du cache plein\n\n' });
    if (m?.kind !== 'quote') return;
    const { acts, calls } = composer();
    actInto(acts, { project: 'p', id: 'alertes-vibebot', file: 'alertes vibebot', quote: m.text });
    // the same call as threadQuote.tsx's take(): acts.quote(quoteText(selection), from)
    expect(calls).toEqual([['quote', 'Les replays viennent du cache plein', 'alertes vibebot']]);
  });

  it('only from that frame, only some words, never past FRAME_QUOTE_MAX', () => {
    expect(readFrame({ bise: 'quote', text: 'x' }, { origin: SRV, source: { name: 'another' } }, fr)).toBeNull();
    expect(readFrame({ bise: 'quote', text: 'x' }, { origin: 'https://evil.example', source: w }, fr)).toBeNull();
    expect(readFrame({ bise: 'quote', text: '  \n ' }, at, fr)).toBeNull();
    expect(readFrame({ bise: 'quote', text: 3 }, at, fr)).toBeNull();
    expect(readFrame({ bise: 'quote', text: 'a'.repeat(100_001) }, at, fr)).toBeNull();
  });

  it("a view's selection still goes in as its numbered attachment, his typed key after it", () => {
    const { acts, calls } = composer();
    const anchor = { kind: 'cell' as const, sheet: 'Summary', range: 'B4' };
    actInto(acts, { project: 'p', id: 'q3', file: 'q3.xlsx', note: { artifact: 'q3', version: 2, anchor, key: 'w' } });
    expect(calls).toEqual([['anchor', { artifact: 'q3', version: 2, anchor, file: 'q3.xlsx' }], ['insertText', 'w']]);
  });
});
