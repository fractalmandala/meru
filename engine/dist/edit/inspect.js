/** What an editor panel needs to know about the element a mark points at. */
import { LineIndex } from '../svelte/ast.js';
import { VOID, attrNamed, findAt, parseOrThrow } from './engine.js';
import { EditError } from './types.js';
const isTag = (x) => x.kind === 'element' || x.kind === 'component' || x.kind === 'special';
const isShown = (x) => x.kind === 'element' || x.kind === 'component';
/** rendered elements/components in `nodes` that are not inside another one: looks through blocks and wrappers like
 *  <svelte:boundary>, not into {#snippet} or <svelte:head> (as `topElements`, but components count too) */
function shownIn(nodes, first = false) {
    const out = [];
    const visit = (xs) => {
        for (const x of xs) {
            if (first && out.length)
                return;
            if (isShown(x))
                out.push(x);
            else if (x.kind === 'special' && x.type !== 'SvelteHead' && x.type !== 'Head')
                visit(x.children);
            else if (x.kind === 'block' && x.type !== 'SnippetBlock')
                visit(x.children);
        }
    };
    visit(nodes);
    return out;
}
/**
 * Where a whole component file starts: its top-level rendered elements/components, in order. A host that knows
 * only a file (a Canvas card) selects the first one and walks from there with prev/next/child.
 */
export function outlineOf(source, svelte) {
    const lines = new LineIndex(source);
    return shownIn(parseOrThrow(source, svelte).root).map((n) => lines.locate(n.start));
}
export function inspectAt(source, svelte, at) {
    const doc = parseOrThrow(source, svelte);
    const n = findAt(doc, at.line, at.col);
    if (!n)
        throw new EditError('not-found', 'No element at that position; the file changed since the preview.');
    const lines = new LineIndex(source);
    const pos = (x) => (x ? lines.locate(x.start) : null);
    const sibs = (n.parent ? n.parent.children : doc.root).filter(isTag);
    const i = sibs.indexOf(n);
    const cls = attrNamed(n, 'class');
    const textParts = cls?.parts.filter((p) => p.type === 'text') ?? [];
    const attrs = n.attrs
        .filter((a) => a.kind !== 'directive' && a.kind !== 'spread')
        .map((a) => ({
        name: a.name,
        dynamic: a.kind === 'dynamic',
        value: a.kind === 'boolean' ? null : a.kind === 'static' ? a.parts.map((p) => p.data ?? '').join('') : source.slice(a.valueStart ?? a.start, a.valueEnd ?? a.end)
    }));
    const hasBody = n.kind === 'element' && !n.selfClosing && n.closeStart >= 0;
    const onlyText = hasBody && n.children.every((c) => c.kind === 'text');
    return {
        kind: n.kind,
        name: n.name,
        ...lines.locate(n.start),
        classes: cls ? (cls.kind === 'boolean' ? '' : textParts.map((p) => p.data ?? '').join(' ').split(/\s+/).filter(Boolean).join(' ')) : null,
        classesDynamic: !!cls && cls.kind === 'dynamic',
        classesLocked: !!cls && cls.kind === 'dynamic' && !textParts.length,
        attrs,
        text: onlyText ? n.children.map((c) => c.data ?? '').join('').trim().replace(/\s+/g, ' ') : null,
        textLocked: n.kind !== 'element' || n.selfClosing || VOID.has(n.name) || !hasBody || !onlyText,
        canHaveChildren: hasBody || (n.kind !== 'element' && !n.selfClosing),
        child: pos(shownIn(n.children, true)[0]),
        prev: pos(sibs[i - 1]),
        next: pos(sibs[i + 1]),
        parent: pos(n.parent && isTag(n.parent) ? n.parent : null)
    };
}
