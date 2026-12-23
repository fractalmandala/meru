/**
 * One normalized view over the Svelte 5 ("modern") and Svelte 4 ("legacy") ASTs,
 * parsed with the *project's own* `svelte/compiler`.
 */
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import path from 'node:path';
const cache = new Map();
/** Load `svelte/compiler` from the project at `root` (falls back to this package's copy). */
/** where a host keeps a project's packages outside it (Taksha's dependency copy), for projects with none installed */
let packageDirFor = null;
export function setPackageFallback(fn) {
    packageDirFor = fn;
}
export function loadSvelte(root) {
    const key = path.resolve(root);
    let p = cache.get(key);
    if (!p) {
        p = (async () => {
            // the project's own compiler, else the host's copy of the project's packages, else the engine's own
            const from = (dir) => {
                try {
                    return pathToFileURL(createRequire(path.join(dir, 'package.json')).resolve('svelte/compiler')).href;
                }
                catch {
                    return null;
                }
            };
            const alt = packageDirFor?.(key);
            const url = from(key) ?? (alt ? from(alt) : null) ?? import.meta.resolve('svelte/compiler');
            const mod = (await import(url));
            return typeof mod.parse === 'function' ? mod : mod.default; // CJS build via require condition
        })();
        cache.set(key, p);
        // a failure is not kept: the packages may be installed next
        p.catch(() => { if (cache.get(key) === p)
            cache.delete(key); });
    }
    return p;
}
const SCRIPT_RE = /<script\b([^>]*)>([\s\S]*?)<\/script>/g;
export function scanScripts(source) {
    const out = [];
    for (const m of source.matchAll(SCRIPT_RE)) {
        const attrs = m[1] ?? '';
        const start = m.index;
        const contentStart = start + m[0].indexOf('>') + 1;
        out.push({
            start,
            end: start + m[0].length,
            contentStart,
            contentEnd: contentStart + (m[2]?.length ?? 0),
            module: /\bcontext\s*=\s*["']module["']|\bmodule\b/.test(attrs),
            ts: /\blang\s*=\s*["'](?:ts|typescript)["']/.test(attrs)
        });
    }
    return out;
}
/** Replace TS script bodies with spaces (newlines kept) so Svelte 4's acorn can parse the template. Same length. */
export function blankTsScripts(source, scripts = scanScripts(source)) {
    let out = source;
    for (const sc of scripts) {
        if (!sc.ts)
            continue;
        out = out.slice(0, sc.contentStart) + out.slice(sc.contentStart, sc.contentEnd).replace(/[^\n]/g, ' ') + out.slice(sc.contentEnd);
    }
    return out;
}
const VOID = new Set(['area', 'base', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'param', 'source', 'track', 'wbr']);
const MODERN_ELEMENT = new Set(['RegularElement', 'SvelteElement']);
const LEGACY_ELEMENT = new Set(['Element']);
const COMPONENT = new Set(['Component', 'InlineComponent', 'SvelteComponent', 'SvelteSelf']);
const SPECIAL = new Set([
    'SvelteHead', 'SvelteWindow', 'SvelteBody', 'SvelteDocument', 'SvelteFragment', 'SvelteBoundary', 'SvelteOptions',
    'SlotElement', 'TitleElement', 'Head', 'Window', 'Body', 'Document', 'Options', 'Slot', 'SlotTemplate', 'Title'
]);
const BLOCK = new Set(['IfBlock', 'EachBlock', 'AwaitBlock', 'KeyBlock', 'SnippetBlock', 'ElseBlock', 'PendingBlock', 'ThenBlock', 'CatchBlock']);
const EXPR = new Set(['ExpressionTag', 'MustacheTag', 'HtmlTag', 'RawMustacheTag', 'ConstTag', 'DebugTag', 'RenderTag', 'AttachTag']);
const CHILD_KEYS = ['fragment', 'consequent', 'alternate', 'body', 'fallback', 'pending', 'then', 'catch', 'else'];
function listOf(v) {
    if (!v || typeof v !== 'object')
        return [];
    if (Array.isArray(v.nodes))
        return v.nodes;
    if (Array.isArray(v.children))
        return v.children;
    if (v.type && typeof v.start === 'number')
        return [v]; // a bare node (else-if)
    return [];
}
function rawChildren(n) {
    const out = [];
    if (Array.isArray(n.children))
        out.push(...n.children);
    for (const k of CHILD_KEYS) {
        const v = n[k];
        if (v)
            out.push(...listOf(v));
    }
    const seen = new Set();
    return out.filter((c) => (seen.has(c) ? false : (seen.add(c), true))).sort((a, b) => a.start - b.start);
}
function classify(type) {
    if (MODERN_ELEMENT.has(type) || LEGACY_ELEMENT.has(type))
        return 'element';
    if (COMPONENT.has(type))
        return 'component';
    if (SPECIAL.has(type))
        return 'special';
    if (type === 'Text')
        return 'text';
    if (type === 'Comment')
        return 'comment';
    if (EXPR.has(type))
        return 'expr';
    if (BLOCK.has(type))
        return 'block';
    return 'other';
}
function normAttr(source, a) {
    const base = { name: a.name ?? '', start: a.start, end: a.end, parts: [] };
    if (a.type === 'SpreadAttribute' || a.type === 'Spread')
        return { ...base, kind: 'spread' };
    if (a.type !== 'Attribute')
        return { ...base, kind: 'directive' };
    if (a.value === true)
        return { ...base, kind: 'boolean' };
    const vals = Array.isArray(a.value) ? a.value : [a.value];
    const parts = vals.map((v) => v.type === 'Text'
        ? { type: 'text', start: v.start, end: v.end, data: v.data }
        : { type: 'expr', start: v.start, end: v.end });
    const dynamic = parts.some((p) => p.type === 'expr');
    const eq = source.indexOf('=', a.start + base.name.length);
    let quote = '';
    let valueStart;
    let valueEnd;
    if (eq >= 0 && eq < a.end) {
        let i = eq + 1;
        while (/\s/.test(source[i] ?? ''))
            i++;
        const ch = source[i];
        if (ch === '"' || ch === "'") {
            quote = ch;
            valueStart = i + 1;
            valueEnd = a.end - 1;
        }
        else {
            valueStart = i;
            valueEnd = a.end;
        }
    }
    return { ...base, kind: dynamic ? 'dynamic' : 'static', parts, valueStart, valueEnd, quote };
}
function build(source, raw, parent, flat) {
    const kind = classify(raw.type);
    const isTag = kind === 'element' || kind === 'component' || kind === 'special';
    const attrs = isTag ? (raw.attributes ?? []).map((a) => normAttr(source, a)) : [];
    const name = raw.name ?? '';
    const nameEnd = isTag ? raw.start + 1 + (name && source.startsWith(name, raw.start + 1) ? name.length : 0) : raw.start;
    let openEnd = raw.start;
    let closeStart = -1;
    let selfClosing = false;
    if (isTag) {
        const from = attrs.length ? Math.max(...attrs.map((a) => a.end)) : nameEnd;
        const gt = source.indexOf('>', from);
        openEnd = gt >= 0 ? gt + 1 : raw.end;
        selfClosing = source[openEnd - 2] === '/';
        if (!selfClosing && !VOID.has(name) && openEnd < raw.end) {
            const cand = source.lastIndexOf('</', raw.end);
            if (cand >= openEnd - 0 && source.startsWith('</' + name, cand))
                closeStart = cand;
        }
    }
    const node = {
        kind, type: raw.type, name, start: raw.start, end: raw.end, nameEnd, openEnd, closeStart, selfClosing,
        attrs, children: [], parent, data: raw.type === 'Text' ? raw.data : undefined, raw
    };
    if (isTag)
        flat.push(node);
    else if (kind === 'block')
        flat.push(node);
    for (const c of rawChildren(raw))
        node.children.push(build(source, c, node, flat));
    return node;
}
/** Parse a `.svelte` source. Throws when it does not parse. */
export function parseSvelte(source, svelte, filename = 'file.svelte') {
    const major = Number(String(svelte.VERSION).split('.')[0]);
    const modern = major >= 5;
    const scripts = scanScripts(source);
    const blanked = !modern && scripts.some((x) => x.ts);
    const parseSource = blanked ? blankTsScripts(source, scripts) : source;
    const ast = modern ? svelte.parse(source, { modern: true, filename }) : svelte.parse(parseSource, { filename });
    const rootNodes = modern ? ast.fragment.nodes : ast.html?.children ?? [];
    const flat = [];
    const root = rootNodes.map((r) => build(source, r, null, flat));
    flat.sort((a, b) => a.start - b.start);
    const placeholder = (module) => {
        const sc = scripts.find((x) => x.module === module);
        return blanked && sc ? { start: sc.start, end: sc.end, content: { body: [] } } : null;
    };
    return {
        source, version: svelte.VERSION, modern, root, nodes: flat,
        instance: ast.instance ?? placeholder(false), module: ast.module ?? placeholder(true), ast, blanked, scripts
    };
}
export function walk(nodes, fn) {
    for (const n of nodes) {
        if (fn(n) === false)
            continue;
        walk(n.children, fn);
    }
}
/** Line/column ↔ offset. Lines and columns are 1-based. */
export class LineIndex {
    source;
    starts = [0];
    constructor(source) {
        this.source = source;
        for (let i = 0; i < source.length; i++)
            if (source.charCodeAt(i) === 10)
                this.starts.push(i + 1);
    }
    locate(offset) {
        let lo = 0;
        let hi = this.starts.length - 1;
        while (lo < hi) {
            const mid = (lo + hi + 1) >> 1;
            if (this.starts[mid] <= offset)
                lo = mid;
            else
                hi = mid - 1;
        }
        return { line: lo + 1, col: offset - this.starts[lo] + 1 };
    }
    offsetAt(line, col) {
        const s = this.starts[Math.min(Math.max(line, 1), this.starts.length) - 1] ?? 0;
        return Math.min(Math.max(s + col - 1, 0), this.source.length);
    }
}
