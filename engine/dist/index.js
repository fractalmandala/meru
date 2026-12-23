/**
 * @fractaldesign/svelte-surface — the single shared design→code surface for SvelteKit
 * pages and components.
 */
export * from './contract.js';
export { Surface, createSurface } from './surface.js';
export { loadSvelte, setPackageFallback, parseSvelte, walk, LineIndex } from './svelte/ast.js';
export { surfaceMarks, markFile, BRIDGE_URL } from './marks/plugin.js';
export { markSvelteSource } from './marks/transform.js';
export { installBridge, installBridgeOnce, refOfElement, buildLayers, snapshotDom, stampLate, watchMarks } from './bridge/browser.js';
export { bridgeSource, SNAPSHOT_SCRIPT, stampScript, WATCH_SCRIPT } from './bridge/source.js';
export * from './edit/index.js';
export * from './orchestrator/index.js';
export * from './harness/index.js';
export * from './harness/diagnose.js';
