// Every message between an artifact's frame and the window, by its `bise` kind (architect m_30630):
// the desktop's copy of kit/office/frame.js's FRAME, one list both sides name. Here in shared/ so
// main (guard.ts's injected esc forwarder) and the renderer (artifacts/frameNote.ts, which exports
// it, and the law that checks it equals the kit's) read the same one. Owner: art-desktop.
//
// - anchor: a selection, frame -> window (frameNote.ts readFrame)
// - quote: {text}, his selected words on a bise page and Tab, frame -> window (kit/notes.js;
//   frameNote.ts readFrame): a quote chip in the composer beside it, as in a thread
// - esc: an esc the page didn't use, frame -> window (guard.ts ESC_FORWARD; ArtifactView.tsx)
// - pinch: {dy, x, y, w}, a trackpad pinch the page didn't use, frame -> window (guard.ts injects
//   main/pinch.ts PINCH_FORWARD; useFrameNote.ts zooms the frame, artifacts/pagezoom.ts)
// - pan: {dx, dy, w}, two fingers while the page is zoomed with room that way, frame -> window
//   (PINCH_FORWARD; useFrameNote.ts)
// - room: {room}, how far the zoomed page can still pan each way, null at fit, window -> frame
//   (useFrameNote.ts; PINCH_FORWARD takes it only from its parent)
// - storage: {local}, a site copy's localStorage, site frame -> its parent (kit/storage.js). The
//   window never reads it: Sites (plugins/sites) seeds a page's storage through its view.
// - find: {q, at, seq}, ⌘F's needle and the current match (-1: none), window -> frame, and a
//   frame -> its own frames (main/findagent.ts FIND_AGENT, artifacts/FindBar.tsx)
// - found: {seq, n}, how many matches the frame and its own frames hold, frame -> parent (FIND_AGENT)
export const FRAME_KINDS = { anchor: 'anchor', quote: 'quote', esc: 'esc', pinch: 'pinch', pan: 'pan', room: 'room', storage: 'site-storage', find: 'find', found: 'found' } as const;
