/**
 * The component harness: a page served by the project's own `vite dev` (see marks/plugin.ts `harness`) that renders
 * the `.svelte` files of one folder with the project's own compiler, aliases, dependencies and global styles, so a
 * host (Taksha's Canvas and Component modes) can show them pixel-accurately in an iframe.
 *
 * Node side only: this module builds the page and its entry module as source text. The browser code is the string
 * returned by `harnessEntry()`; it runs inside the project, so it may only import the project's own `svelte`.
 *
 * Host ⇄ harness messages use the bridge envelope `{ __surface: true, frame: HARNESS_FRAME, … }`:
 *   host → harness  { cmd: 'render', cards: [{ file, x, y, w, h, props? }] }   mount/position exactly these cards
 *                   { cmd: 'camera', matrix: [a, b, c, d, e, f] }               CSS transform of the world
 *                   { cmd: 'appearance', scheme: 'light' | 'dark' | null }      card background: that theme, or the page as loaded
 *                   { cmd: 'props', file, props }                              re-mount one card with new props;
 *                                                                               a snippet prop is { $snippet: text }
 *                   { cmd: 'component', file, props }                           one card fills the viewport
 *                   { cmd: 'variants', file, prop, values, props }              one cell per value of `prop`, in a grid;
 *                                                                               the cells are quiet: they post no status
 *   harness → host  { t: 'harness-style', style, ok, error? }                  each global style, loaded on its own
 *                   { t: 'harness-wrapper', wrapper, ok, error? }              the wrapper (cards render without it if it fails)
 *                   { t: 'harness-ready', files, styles, background, scheme }   files: project-relative paths; scheme: the page's color-scheme
 *                   { t: 'harness-appearance', background, scheme }              after { cmd: 'appearance', scheme }
 *                   { t: 'harness-ok', file, first, wrappedBy? }               a card mounted; first: {line, col} of its first rendered element
 *                   { t: 'harness-first', file, first, prev }                  the first rendered element moved (branch switched)
 *                   { t: 'harness-size', file, w, h }                          natural size after mount
 *                   { t: 'harness-error', file | null, phase, error }          phase: import (compile) | mount | runtime;
 *                                                                              error: { message, file?, line?, column?, frame?, plugin? }
 */
import { existsSync, readFileSync } from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { parseSvelte, type SvelteCompiler } from '../svelte/ast.js'

export const HARNESS_URL = '/__taksha/harness'
export const HARNESS_FRAME = 'harness'
/** dev-server endpoint returning a module's real compile/resolve error: `{ ok }` or `{ ok: false, message, file, line, column, frame, plugin }` */
export const CHECK_URL = '/__taksha/check'
/** the entry module's id: a path inside the project (it never exists on disk) so `#imports`, `$lib` and relative
 *  globs resolve exactly as they would from the project's own files */
export const HARNESS_ENTRY = '__taksha_harness__.js'

export interface HarnessOptions {
  /** absolute folder whose `.svelte` files are rendered; must be inside the project root */
  folder: string
  /** absolute global style files, in load order; replaces the detected ones (and taksha.config.js `styles`) when given */
  styles?: string[]
  /** absolute path of a .svelte file every card renders inside (Svelte 5 only; it gets the card as `children`) */
  wrapper?: string | null
  /** sets `data-theme` on the harness page's <html> when not null */
  colorScheme?: 'light' | 'dark' | null
  /** CSS color for the card backgrounds; null = the page's computed body background */
  background?: string | null
}

/** `taksha.config.js` at the project root: overrides for libraries whose look does not come from the root layout */
export interface TakshaConfig {
  /** global style imports (as written in an import statement, resolved from the project root) */
  styles?: string[]
  /** demo props by component name (file name without `.svelte`) */
  props?: Record<string, Record<string, unknown>>
}

const STYLE_RE = /\.(css|sass|scss|less|styl|pcss|postcss)(\?.*)?$/
const BARE_STYLE_EXPORT_RE = /(?:^|\/)(?:css|styles?)(\?.*)?$/i

export async function loadConfig(root: string): Promise<TakshaConfig> {
  for (const name of ['taksha.config.js', 'taksha.config.mjs']) {
    const file = path.join(root, name)
    if (!existsSync(file)) continue
    const mod = await import(pathToFileURL(file).href + `?t=${Date.now()}`)
    return (mod.default ?? mod) as TakshaConfig
  }
  return {}
}

/**
 * The project's global styles, as the app itself loads them: side-effect style imports in the root layout
 * (`src/routes/+layout.svelte`, or `src/App.svelte` / `src/main.*` for Vite + Svelte). Relative specifiers are made
 * absolute so they resolve from the harness entry; aliases (`$lib`, `#lib`, packages) are kept as written.
 */
export function findGlobalStyles(root: string, svelte: SvelteCompiler): string[] {
  const out: string[] = []
  const add = (spec: string, fromFile: string, sideEffect = false): void => {
    const isStyleFile = STYLE_RE.test(spec)
    const isBareStyleExport =
      sideEffect &&
      !spec.startsWith('.') &&
      !spec.startsWith('/') &&
      !spec.startsWith('$') &&
      !spec.startsWith('#') &&
      BARE_STYLE_EXPORT_RE.test(spec)
    if (!isStyleFile && !isBareStyleExport) return
    out.push(spec.startsWith('.') ? path.resolve(path.dirname(fromFile), spec) : spec)
  }
  for (const rel of ['src/routes/+layout.svelte', 'src/App.svelte']) {
    const file = path.join(root, rel)
    if (!existsSync(file)) continue
    try {
      const doc = parseSvelte(readFileSync(file, 'utf8'), svelte, rel)
      for (const script of [doc.instance, doc.module]) {
        for (const st of script?.content?.body ?? []) {
          if (st.type === 'ImportDeclaration') {
            add(String(st.source.value), file, (st.specifiers?.length ?? 0) === 0)
          }
        }
      }
    } catch {
      /* a layout that does not parse contributes nothing */
    }
  }
  for (const rel of ['src/main.ts', 'src/main.js']) {
    const file = path.join(root, rel)
    if (!existsSync(file)) continue
    for (const m of readFileSync(file, 'utf8').matchAll(/^\s*import\s+['"]([^'"]+)['"]/gm)) add(m[1]!, file, true)
  }
  return [...new Set(out)]
}

/**
 * The root layout's own `<style>` block (its `:global(...)` rules often set the page font or background), as the CSS
 * module vite-plugin-svelte serves for that component. Importing it loads the compiled CSS without running the layout.
 */
export function findLayoutStyleBlock(root: string): string | null {
  for (const rel of ['src/routes/+layout.svelte', 'src/App.svelte']) {
    const file = path.join(root, rel)
    if (!existsSync(file)) continue
    if (/<style[\s>]/.test(readFileSync(file, 'utf8').replace(/<!--[\s\S]*?-->/g, ''))) return `${file}?svelte&type=style&lang.css`
  }
  return null
}

/** `light`/`dark` from `<html data-mode="…">` / `<html data-theme="…">` (or a `dark`/`light` class on it) in `src/app.html` or `index.html` */
export function findColorScheme(root: string): 'light' | 'dark' | null {
  for (const rel of ['src/app.html', 'index.html']) {
    const file = path.join(root, rel)
    if (!existsSync(file)) continue
    const tag = readFileSync(file, 'utf8').match(/<html\b[^>]*>/i)?.[0] ?? ''
    const theme = tag.match(/data-(?:mode|theme)=["']?(light|dark)\b/i)?.[1] ?? tag.match(/class=["'][^"']*\b(light|dark)\b/i)?.[1]
    return theme ? (theme.toLowerCase() as 'light' | 'dark') : null
  }
  return null
}

/** `<link rel="stylesheet">` tags from SvelteKit's `src/app.html` or Vite's `index.html` (fonts, static CSS) */
export function findStyleLinks(root: string): string[] {
  for (const rel of ['src/app.html', 'index.html']) {
    const file = path.join(root, rel)
    if (!existsSync(file)) continue
    const html = readFileSync(file, 'utf8')
    return [...html.matchAll(/<link\b[^>]*rel=["']?stylesheet["']?[^>]*>/gi)].map((m) => m[0].replace(/%sveltekit\.assets%/g, ''))
  }
  return []
}

/** `data-*` attributes from `<html …>` in `src/app.html` or `index.html` (e.g. `data-mode="light" data-theme="fractalsvelte"`) */
export function findHtmlDataAttrs(root: string): string {
  for (const rel of ['src/app.html', 'index.html']) {
    const file = path.join(root, rel)
    if (!existsSync(file)) continue
    const tag = readFileSync(file, 'utf8').match(/<html\b[^>]*>/i)?.[0] ?? ''
    return [...tag.matchAll(/\bdata-[a-z0-9-]+(?:=(?:"[^"]*"|'[^']*'|[^\s>]+))?/gi)].map((m) => m[0]).join(' ')
  }
  return ''
}

// the harness shows its own error card per component: Vite's error overlay is hidden on this page only (app pages keep it)
export function harnessHtml(root: string): string {
  const attrs = findHtmlDataAttrs(root)
  return `<!doctype html>
<html lang="en"${attrs ? ' ' + attrs : ''}>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Taksha harness</title>
<style>vite-error-overlay { display: none !important; }</style>
${findStyleLinks(root).join('\n')}
<script type="module" src="/${HARNESS_ENTRY}"></script>
</head>
<body></body>
</html>
`
}

/**
 * The browser entry: imports the global styles, lists the folder's components with a lazy `import.meta.glob`, and
 * mounts them on command. Svelte 5 uses `mount`/`unmount`; Svelte 3/4 the component constructor.
 */
export function harnessEntry(root: string, options: HarnessOptions, styles: string[], config: TakshaConfig, svelteMajor: number): string {
  const folder = path.relative(root, options.folder).split(path.sep).join('/')
  const glob = `./${folder ? folder + '/' : ''}**/*.svelte`
  const modern = svelteMajor >= 5
  // the wrapper needs Svelte 5 snippets: on Svelte 3/4 the cards mount without it
  const wrapper = modern && options.wrapper ? options.wrapper : null
  const scheme = options.colorScheme ?? null
  const background = options.background ?? null
  // literal specifiers, so Vite's import analysis resolves aliases and marks them as module imports
  const loader = (spec: string): string => `[${JSON.stringify(spec)}, () => import(${JSON.stringify(spec)})]`
  return `import 'virtual:surface-bridge';
${modern ? "import { mount, unmount, createRawSnippet } from 'svelte';" : ''}

const FRAME = ${JSON.stringify(HARNESS_FRAME)};
const DEMO = ${JSON.stringify(config.props ?? {})};
const STYLE_LOADERS = [${styles.map(loader).join(', ')}];
const WRAPPER_LOADER = ${wrapper ? loader(wrapper) : 'null'};
const modules = import.meta.glob(${JSON.stringify(glob)});
const files = Object.keys(modules).map((k) => k.replace(/^\\.\\//, ''));
const moduleOf = (file) => modules['./' + file];
/** space around a component inside its card, included in the size reported to the host */
const CARD_PAD = 16;
const nameOf = (file) => file.split('/').pop().replace(/\\.svelte$/, '');
const post = (msg) => {
  const envelope = { ...msg, __surface: true, frame: FRAME };
  try {
    const wk = window.webkit?.messageHandlers?.meruSurface;
    if (wk && typeof wk.postMessage === 'function') { wk.postMessage(JSON.stringify(envelope)); return; }
    parent.postMessage(envelope, '*');
  } catch {}
};
const messageOf = (e) => (e && e.message) || String(e);
const extractMissingContext = (msg) => {
  const m = /Context\\s+["']([^"']+)["']\\s+not found/i.exec(msg || '');
  return m ? m[1] : null;
};
const findSiblingRoot = (file) => {
  const slash = file.lastIndexOf('/');
  const dir = slash >= 0 ? file.slice(0, slash + 1) : '';
  return files.find((f) => f !== file && f.startsWith(dir) && !f.slice(dir.length).includes('/') && /Root\\.svelte$/.test(f)) || null;
};

/** the real compile or resolve error for a module, from the dev server (the browser only says "failed to fetch") */
async function diagnose(spec, e) {
  try {
    const r = await fetch('${CHECK_URL}?spec=' + encodeURIComponent(spec));
    const c = await r.json();
    if (c && c.ok === false) return c;
  } catch {}
  return { ok: false, message: messageOf(e) };
}

// 1. global styles, each on its own: one that fails is reported and skipped, the rest still apply
for (const [spec, load] of STYLE_LOADERS) {
  try { await load(); post({ t: 'harness-style', style: spec, ok: true }); }
  catch (e) { post({ t: 'harness-style', style: spec, ok: false, error: await diagnose(spec, e) }); }
}

// 2. the wrapper: loaded, then mounted once empty, so a broken wrapper is reported and cards render without it
let WRAPPER = null;
if (WRAPPER_LOADER) {
  try {
    const W = (await WRAPPER_LOADER[1]()).default;
    const probe = document.createElement('div');
    unmount(mount(W, { target: probe, props: { children: createRawSnippet(() => ({ render: () => '<span></span>' })) } }));
    WRAPPER = W;
    post({ t: 'harness-wrapper', wrapper: WRAPPER_LOADER[0], ok: true });
  } catch (e) {
    post({ t: 'harness-wrapper', wrapper: WRAPPER_LOADER[0], ok: false, error: await diagnose(WRAPPER_LOADER[0], e) });
  }
}

${scheme ? `if (!document.documentElement.dataset.theme || document.documentElement.dataset.theme === 'light' || document.documentElement.dataset.theme === 'dark') document.documentElement.dataset.theme = ${JSON.stringify(scheme)}; document.documentElement.dataset.mode = ${JSON.stringify(scheme)};` : ''}
// the project's page background belongs to its components (light text on a dark page, …): keep it per card
// (the library's own background when set), and make the document itself transparent so the host's canvas shows between cards
const isClear = (c) => !c || c === 'transparent' || /^rgba\\(.*,\\s*0\\)$/.test(c);
// body background, else html's, else the browser's own page color (CSS \`Canvas\`, which follows color-scheme)
const FIXED_BACKGROUND = ${background ? JSON.stringify(background) : 'null'};
/** the page's background as the project's styles paint it right now (the document is made transparent below, so the
    inline override is lifted while it is read) */
function readPageBackground() {
  if (FIXED_BACKGROUND) return FIXED_BACKGROUND;
  const h = document.documentElement, b = document.body, hb = h.style.background, bb = b.style.background;
  h.style.background = ''; b.style.background = '';
  const c = [getComputedStyle(b).backgroundColor, getComputedStyle(h).backgroundColor].find((c) => !isClear(c)) ?? 'Canvas';
  h.style.background = hb; b.style.background = bb;
  return c;
}
let pageBackground = readPageBackground();
document.documentElement.style.background = 'transparent';
document.body.style.cssText += ';background:transparent;margin:0;overflow:hidden';
document.documentElement.style.setProperty('--taksha-card-bg', pageBackground);

/* the host's card-background choice: null = the page as loaded; 'light' / 'dark' = that theme (data-theme, data-mode and
   color-scheme, which the common theming conventions read), with the page's background in it */
const ORIGINAL = { theme: document.documentElement.getAttribute('data-theme'), mode: document.documentElement.getAttribute('data-mode'), scheme: document.documentElement.style.colorScheme };
const HAS_PALETTE_THEME = ORIGINAL.theme != null && ORIGINAL.theme !== 'light' && ORIGINAL.theme !== 'dark';
function setAttr(name, value) { if (value == null) document.documentElement.removeAttribute(name); else document.documentElement.setAttribute(name, value); }
function setAppearance(scheme) {
  const h = document.documentElement;
  if (scheme === 'light' || scheme === 'dark') { if (!HAS_PALETTE_THEME) setAttr('data-theme', scheme); setAttr('data-mode', scheme); h.style.colorScheme = scheme; }
  else { setAttr('data-theme', ORIGINAL.theme); setAttr('data-mode', ORIGINAL.mode); h.style.colorScheme = ORIGINAL.scheme; }
  pageBackground = readPageBackground();
  h.style.setProperty('--taksha-card-bg', pageBackground);
  post({ t: 'harness-appearance', background: pageBackground, scheme: getComputedStyle(h).colorScheme });
}
const world = document.createElement('div');
world.id = 'taksha-world';
world.style.cssText = 'position:absolute;left:0;top:0;transform-origin:0 0';
document.body.appendChild(world);

/** key (the file, or file#value for a variant cell) → { slot, inner, instance, wrappedBy, props, x, y, w, h, quiet? } */
const cards = new Map();
const keyOf = (c) => c.key ?? c.file;

function textSnippet(text) {
  const span = document.createElement('span');
  span.textContent = text;
  ${modern ? 'const html = span.outerHTML; return createRawSnippet(() => ({ render: () => html }));' : 'return undefined;'}
}

function children(name) {
  ${modern ? 'return createRawSnippet(() => ({ render: () => `<span>${name}</span>` }));' : 'return undefined;'}
}

${modern ? `function mountInCard(Comp, target, compProps) {
  if (!WRAPPER) return mount(Comp, { target, props: compProps });
  return mount(WRAPPER, {
    target,
    props: {
      children: createRawSnippet(() => ({
        render: () => '<div data-taksha-slot></div>',
        setup: (el) => {
          const inst = mount(Comp, { target: el, props: compProps });
          return () => { try { unmount(inst); } catch {} };
        }
      }))
    }
  });
}
` : ''}// 3. each component on its own: an import (compile) or mount failure is shown on that card only
async function mountCard(card) {
  card.wrappedBy = null;
  const load = moduleOf(card.file);
  if (!load) return showError(card, 'import', { ok: false, message: 'This file is not in the components folder.' });
  const name = nameOf(card.file);
  const props = { ...(DEMO[name] ?? {}), ...(card.props ?? {}) };
  ${modern ? "if (!('children' in props)) props.children = children(name);" : ''}
  // the host sends snippet props as { $snippet: text } (a function cannot cross postMessage): render that text
  ${modern ? "for (const [k, v] of Object.entries(props)) if (v && typeof v === 'object' && typeof v.$snippet === 'string') props[k] = textSnippet(v.$snippet);" : ''}
  let Component;
  try { Component = (await load()).default; }
  catch (e) { return showError(card, 'import', await diagnose('/' + card.file, e)); }
  if (cards.get(keyOf(card)) !== card) return; // re-rendered or removed while loading
  try {
    ${modern
      ? 'card.instance = mountInCard(Component, card.inner, props);'
      : 'card.instance = new Component({ target: card.inner, props });'}
  } catch (origErr) {
    card.inner.replaceChildren();
    const origMsg = messageOf(origErr);
    const missingContext = extractMissingContext(origMsg);
    const siblingRoot = ${modern ? 'missingContext ? findSiblingRoot(card.file) : null' : 'null'};
    if (siblingRoot) {
      const loadRoot = moduleOf(siblingRoot);
      if (!loadRoot) {
        return showError(card, 'mount', { ok: false, message: origMsg, missingContext, suggestedParent: nameOf(siblingRoot) });
      }
      try {
        const SiblingRoot = (await loadRoot()).default;
        if (cards.get(keyOf(card)) !== card) return;
        card.inner.replaceChildren();
        ${modern ? `const rootProps = {
          children: createRawSnippet(() => ({
            render: () => '<div data-taksha-slot></div>',
            setup: (el) => {
              const inst = mount(Component, { target: el, props });
              return () => { try { unmount(inst); } catch {} };
            }
          }))
        };
        const wrappedInstance = mountInCard(SiblingRoot, card.inner, rootProps);
        card.wrappedBy = siblingRoot;
        card.instance = wrappedInstance;` : ''}
      } catch (wrapErr) {
        card.inner.replaceChildren();
        return showError(card, 'mount', {
          ok: false,
          message: origMsg,
          missingContext,
          suggestedParent: nameOf(siblingRoot),
          autoWrapError: messageOf(wrapErr)
        });
      }
    } else if (missingContext) {
      return showError(card, 'mount', { ok: false, message: origMsg, missingContext });
    } else {
      return showError(card, 'mount', { ok: false, message: origMsg });
    }
  }
  // report the natural size (plus a margin) now and whenever it changes: fonts, images and async content settle later
  card.ro = new ResizeObserver(() => {
    const w = card.inner.offsetWidth + 2 * CARD_PAD, h = card.inner.offsetHeight + 2 * CARD_PAD;
    if (card.quiet) { card.natural = { w, h }; layoutVariants(); }
    else post({ t: 'harness-size', file: card.file, w, h });
  });
  card.ro.observe(card.inner);
  if (card.quiet) return; // a variant cell: its file's status and first element belong to the single card
  // the first element of this file that really rendered: a card's first element in source can sit in an {#if} branch
  // that is not taken (Button's <a> when there is no href), so selecting it would edit something nobody can see
  await new Promise((r) => requestAnimationFrame(r));
  if (cards.get(keyOf(card)) !== card) return;
  card.first = firstRendered(card);
  post({ t: 'harness-ok', file: card.file, first: card.first, wrappedBy: card.wrappedBy ? nameOf(card.wrappedBy) : undefined });
  window.__meruBridgeSelectRoot?.(card.file, !single);
  // an edit (HMR) or a state change can switch which branch renders: report the new first element when it moves
  let pending = 0;
  card.mo = new MutationObserver(() => {
    if (pending) return;
    pending = requestAnimationFrame(() => {
      pending = 0;
      const next = firstRendered(card);
      if ((next?.line ?? 0) === (card.first?.line ?? 0) && (next?.col ?? 0) === (card.first?.col ?? 0)) return;
      const prev = card.first;
      card.first = next;
      post({ t: 'harness-first', file: card.file, first: next, prev });
    });
  });
  card.mo.observe(card.inner, { childList: true, subtree: true });
}

function firstRendered(card) {
  const prefix = card.file + ':';
  const els = [...card.inner.querySelectorAll('[data-fs], [data-fsi]')];
  const el = els.find((e) => {
    const fs = e.getAttribute('data-fs');
    if (fs && fs.startsWith(prefix)) return true;
    const fsi = e.getAttribute('data-fsi');
    return Boolean(fsi && fsi.includes('|' + prefix));
  });
  const raw = el ? (el.getAttribute('data-fs') || el.getAttribute('data-fsi')) : null;
  const loc = raw ? /:(\\d+):(\\d+)$/.exec(raw) : null;
  return loc ? { line: Number(loc[1]), col: Number(loc[2]) } : null;
}

function unmountCard(card) {
  card.mo?.disconnect();
  card.mo = null;
  card.ro?.disconnect();
  card.ro = null;
  card.wrappedBy = null;
  try { ${modern ? 'if (card.instance) unmount(card.instance);' : 'card.instance?.$destroy();'} } catch {}
  card.instance = null;
  card.inner.replaceChildren();
}

/** a compact diagnostic card inside the card itself, and the full error for the host's status panel */
function showError(card, phase, error) {
  card.inner.replaceChildren();
  const box = document.createElement('div');
  if (error && error.missingContext) {
    box.style.cssText = 'max-width:440px;padding:16px 20px;border-radius:10px;border:1px solid color-mix(in srgb, #f87171 35%, transparent);background:color-mix(in srgb, #f87171 8%, transparent);font-family:system-ui,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;color:CanvasText;box-sizing:border-box;text-align:left';
    const heading = document.createElement('div');
    heading.style.cssText = 'font-size:13px;font-weight:600;line-height:1.4;color:#f87171;color:light-dark(#dc2626,#f87171);margin:0 0 6px 0';
    heading.textContent = 'Cannot render ' + nameOf(card.file) + ' in isolation';
    box.appendChild(heading);

    const explain = document.createElement('div');
    explain.style.cssText = 'font-size:12px;line-height:1.5;color:CanvasText;opacity:0.85;margin:0 0 8px 0';
    explain.textContent = 'Requires Svelte context "' + error.missingContext + '" from a parent component' + (error.suggestedParent ? ' (such as ' + error.suggestedParent + ')' : '') + '. Compound child primitives call getContext() on mount and cannot render standalone.';
    box.appendChild(explain);

    if (error.autoWrapError) {
      const wrapLine = document.createElement('div');
      wrapLine.style.cssText = 'font:11px/1.4 ui-monospace,SFMono-Regular,Menlo,monospace;color:CanvasText;opacity:0.72;margin:0 0 6px 0;white-space:pre-wrap;word-break:break-word';
      wrapLine.textContent = 'Auto-wrap in ' + (error.suggestedParent || 'parent') + ' also failed: ' + error.autoWrapError;
      box.appendChild(wrapLine);
    }

    const rawLine = document.createElement('div');
    rawLine.style.cssText = 'font:11px/1.4 ui-monospace,SFMono-Regular,Menlo,monospace;color:#ef4444;opacity:0.85;margin:0;white-space:pre-wrap;word-break:break-word';
    rawLine.textContent = 'Context "' + error.missingContext + '" not found';
    box.appendChild(rawLine);
  } else {
    box.style.cssText = 'max-width:440px;padding:14px 16px;border-radius:8px;border:1px solid color-mix(in srgb, #f87171 30%, transparent);background:color-mix(in srgb, #f87171 6%, transparent);font-family:system-ui,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;box-sizing:border-box;text-align:left';
    const title = document.createElement('div');
    title.style.cssText = 'font-size:12px;font-weight:600;line-height:1.4;color:#f87171;color:light-dark(#dc2626,#f87171);margin:0 0 4px 0';
    title.textContent = (phase === 'import' ? 'Failed to compile ' : 'Failed to render ') + nameOf(card.file);
    box.appendChild(title);

    const detail = document.createElement('div');
    detail.style.cssText = 'font:11px/1.45 ui-monospace,SFMono-Regular,Menlo,monospace;color:#f87171;color:light-dark(#dc2626,#f87171);white-space:pre-wrap;word-break:break-word;margin:0';
    detail.textContent = (error?.message || String(error || '')).split('\\n')[0];
    box.appendChild(detail);
  }
  card.inner.appendChild(box);
  if (!card.quiet) post({ t: 'harness-error', file: card.file, phase, error });
}

function place(card) {
  card.slot.style.cssText = 'position:absolute;display:flex;align-items:center;justify-content:center;overflow:hidden;box-sizing:border-box;'
    + 'left:' + card.x + 'px;top:' + card.y + 'px;width:' + card.w + 'px;height:' + card.h + 'px;background:var(--taksha-card-bg)'
    + (card.quiet ? ';border-radius:8px;box-shadow:0 0 0 1px color-mix(in srgb, CanvasText 12%, transparent)' : '');
}

function render(list) {
  const want = new Map(list.map((c) => [keyOf(c), c]));
  for (const [key, card] of cards) {
    if (!want.has(key)) { unmountCard(card); card.slot.remove(); cards.delete(key); }
  }
  for (const c of list) {
    let card = cards.get(keyOf(c));
    if (!card) {
      const slot = document.createElement('div');
      slot.setAttribute('data-taksha-card', c.file); // the bridge prefers an element in its own file's card
      const inner = document.createElement('div');
      // max-content, not the slot's width: the measured size is the component's own, so the card can grow to fit it
      inner.style.cssText = 'display:inline-block;width:max-content;max-width:none';
      slot.appendChild(inner);
      if (c.label) {
        const tag = document.createElement('div');
        tag.textContent = c.label;
        tag.style.cssText = 'position:absolute;left:8px;top:6px;font:500 10px/1 ui-monospace,SFMono-Regular,Menlo,monospace;letter-spacing:.02em;opacity:.55;color:CanvasText;pointer-events:none';
        slot.appendChild(tag);
      }
      world.appendChild(slot);
      card = { file: c.file, key: c.key, slot, inner, instance: null, wrappedBy: null, props: c.props };
      cards.set(keyOf(c), card);
      Object.assign(card, c);
      place(card);
      mountCard(card);
    } else {
      Object.assign(card, { x: c.x, y: c.y, w: c.w, h: c.h });
      place(card);
      // new demo props re-mount the card with them
      if (JSON.stringify(c.props ?? {}) !== JSON.stringify(card.props ?? {})) setProps(keyOf(c), c.props ?? {});
    }
  }
}

function setProps(key, props) {
  const old = cards.get(key);
  if (!old) return;
  unmountCard(old);
  const card = { ...old, props, instance: null, wrappedBy: null };
  cards.set(key, card);
  mountCard(card);
}

// variants mode: one cell per value of one prop, laid out in rows that grow to the tallest cell
let variants = null;
const CELL_MIN = 240, GAP = 16, EDGE = 24;
function cellsOf(v) {
  return v.values.map((value) => ({ key: v.file + '#' + String(value), file: v.file, quiet: true, label: v.prop + ' = ' + String(value), props: { ...v.props, [v.prop]: value } }));
}
function layoutVariants() {
  if (!variants) return;
  const list = cellsOf(variants);
  const natural = list.map((c) => cards.get(c.key)?.natural ?? { w: CELL_MIN, h: 120 });
  const cw = Math.max(CELL_MIN, ...natural.map((n) => n.w));
  const cols = Math.max(1, Math.min(list.length, Math.floor((window.innerWidth - 2 * EDGE + GAP) / (cw + GAP))));
  let y = EDGE;
  for (let r = 0; r * cols < list.length; r++) {
    const row = list.slice(r * cols, r * cols + cols);
    const h = Math.max(96, ...natural.slice(r * cols, r * cols + cols).map((n) => n.h)) + 24;
    row.forEach((c, i) => Object.assign(c, { x: EDGE + i * (cw + GAP), y, w: cw, h }));
    y += h + GAP;
  }
  for (const c of list) {
    const card = cards.get(c.key);
    if (card && (card.x !== c.x || card.y !== c.y || card.w !== c.w || card.h !== c.h)) { Object.assign(card, { x: c.x, y: c.y, w: c.w, h: c.h }); place(card); }
  }
  document.body.style.minHeight = y + 'px';
}
function renderVariants(v) {
  variants = v;
  world.style.transform = 'none';
  render(cellsOf(v).map((c) => ({ ...c, x: 0, y: 0, w: CELL_MIN, h: 120 })));
  layoutVariants();
}

// single-component mode: the one card follows the frame's size (panels open and close around the stage)
let single = null;
function handleHarnessCommand(m) {
  if (!m || m.__surface !== true || m.frame !== FRAME || !m.cmd) return;
  if (m.cmd === 'render') render(m.cards ?? []);
  else if (m.cmd === 'camera') world.style.transform = 'matrix(' + m.matrix.join(',') + ')';
  else if (m.cmd === 'props') setProps(m.file, m.props ?? {});
  else if (m.cmd === 'appearance') setAppearance(m.scheme ?? null);
  else if (m.cmd === 'component') {
    // single-component mode: one card fills the viewport and the world is not transformed
    const file = m.file;
    const props = m.props ?? {};
    single = { file, props };
    variants = null;
    document.body.style.minHeight = '';
    world.style.transform = 'none';
    render([{ file, x: 0, y: 0, w: window.innerWidth, h: window.innerHeight, props }]);
  }
  else if (m.cmd === 'variants') { single = null; renderVariants({ file: m.file, prop: m.prop, values: m.values ?? [], props: m.props ?? {} }); }
  if (m.cmd === 'render' || m.cmd === 'camera') { single = null; variants = null; }
}
addEventListener('message', (e) => {
  if (e.source !== parent) return;
  handleHarnessCommand(e.data);
});
if (window.__meruHostDispatch && window.__meruHostDispatch.__extra) {
  window.__meruHostDispatch.__extra.add(handleHarnessCommand);
  if (Array.isArray(window.__meruHostDispatch.__extraQueue) && window.__meruHostDispatch.__extraQueue.length) {
    const pending = window.__meruHostDispatch.__extraQueue.splice(0, window.__meruHostDispatch.__extraQueue.length);
    for (const cmd of pending) handleHarnessCommand(cmd);
  }
}
addEventListener('resize', () => {
  if (variants) return layoutVariants();
  if (!single) return;
  render([{ file: single.file, x: 0, y: 0, w: window.innerWidth, h: window.innerHeight, props: cards.get(single.file)?.props ?? single.props }]);
  // the bridge repaints its selection outline on resize, before this re-centres the card: once more after it
  requestAnimationFrame(() => dispatchEvent(new Event('scroll')));
});
// errors outside a mount (effects, timers, event handlers) cannot be tied to a card: report them as runtime errors
// (the browser's ResizeObserver loop notice is not an error in the library: cards resize while they are measured)
addEventListener('error', (e) => { if (!/^ResizeObserver loop/.test(e.message)) post({ t: 'harness-error', file: null, phase: 'runtime', error: { ok: false, message: e.message } }); });
addEventListener('unhandledrejection', (e) => post({ t: 'harness-error', file: null, phase: 'runtime', error: { ok: false, message: messageOf(e.reason) } }));

post({ t: 'harness-ready', files, styles: STYLE_LOADERS.map((l) => l[0]), background: pageBackground, scheme: getComputedStyle(document.documentElement).colorScheme });
const initialParams = new URLSearchParams(location.search);
const initialFile = initialParams.get('file');
const initialText = initialParams.get('text');
if (initialFile && files.includes(initialFile)) {
  // text (Meru's sprint 006b, B16) overrides the component name as the default children:
  // a children snippet prop, which the mount already turns into textSnippet (see mountCard).
  const props = initialText ? { children: { $snippet: initialText } } : {};
  handleHarnessCommand({ __surface: true, frame: FRAME, cmd: 'component', file: initialFile, props });
}
`
}
