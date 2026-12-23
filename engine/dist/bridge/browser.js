const A_FS = 'data-fs';
const A_FSI = 'data-fsi';
const A_FSU = 'data-fsu';
const A_FSC = 'data-fsc';
const MARK_SEL = `[${A_FS}], [${A_FSI}]`;
function ensureHostDispatch() {
    if (typeof window === 'undefined')
        return null;
    const w = window;
    if (!w.__meruHostDispatch) {
        const queue = [];
        const extraQueue = [];
        const extra = new Set();
        const fn = (cmd) => {
            if (fn.__deliver) {
                fn.__deliver(cmd);
            }
            else {
                queue.push(cmd);
            }
            if (extra.size > 0) {
                for (const listener of extra)
                    listener(cmd);
            }
            else {
                extraQueue.push(cmd);
            }
        };
        fn.__queue = queue;
        fn.__extraQueue = extraQueue;
        fn.__extra = extra;
        w.__meruHostDispatch = fn;
    }
    return w.__meruHostDispatch;
}
if (typeof window !== 'undefined') {
    ensureHostDispatch();
}
function parseLocLocal(loc) {
    if (!loc)
        return null;
    const bare = loc.includes('|') ? loc.slice(loc.indexOf('|') + 1) : loc;
    const m = /^(.*):(\d+):(\d+)$/.exec(bare);
    return m ? { file: m[1], line: Number(m[2]), col: Number(m[3]) } : null;
}
function markLocOf(el) {
    const fs = el.getAttribute(A_FS);
    if (fs)
        return { fs };
    const fsi = el.getAttribute(A_FSI);
    if (!fsi)
        return null;
    const pipe = fsi.indexOf('|');
    const component = pipe >= 0 ? fsi.slice(0, pipe) : undefined;
    const fsLoc = pipe >= 0 ? fsi.slice(pipe + 1) : fsi;
    return { fs: fsLoc, component: component || undefined, fsi };
}
function matchingElements(fs) {
    const all = Array.from(document.querySelectorAll(MARK_SEL));
    const exact = all.filter((e) => e.getAttribute(A_FS) === fs);
    if (exact.length > 0)
        return exact;
    return all.filter((e) => {
        const fsi = e.getAttribute(A_FSI);
        return fsi === fs || (fsi !== null && fsi.endsWith('|' + fs));
    });
}
export function refOfElement(el) {
    const host = el?.closest?.(MARK_SEL) ?? null;
    if (!host)
        return null;
    const mark = markLocOf(host);
    if (!mark)
        return null;
    const loc = parseLocLocal(mark.fs);
    if (!loc)
        return null;
    const fsu = host.closest(`[${A_FSU}]`)?.getAttribute(A_FSU) ?? undefined;
    const fsc = host.getAttribute(A_FSC) ?? host.closest(`[${A_FSC}]`)?.getAttribute(A_FSC) ?? undefined;
    const chain = fsu ? fsu.split(/\s+/).filter(Boolean) : fsc ? fsc.split(/\s+/).filter(Boolean) : [];
    const last = chain.length ? chain[chain.length - 1] : undefined;
    const component = mark.component ?? (last && last.includes('|') ? last.slice(0, last.indexOf('|')) : undefined);
    const fsi = mark.fsi ?? last;
    // copy index: how many elements share this mark and come before this one
    const same = matchingElements(mark.fs);
    const i = same.length > 1 ? same.indexOf(host) : undefined;
    const ref = {
        file: loc.file,
        line: loc.line,
        col: loc.col,
        tag: host.localName,
        text: (host.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 200),
        fs: mark.fs
    };
    if (component)
        ref.component = component;
    if (fsi)
        ref.fsi = fsi;
    if (fsu)
        ref.fsu = fsu;
    if (i !== undefined && i >= 0)
        ref.i = i;
    return ref;
}
function elementOfRef(ref) {
    if (!ref)
        return null;
    const fs = ref.fs ?? `${ref.file}:${ref.line}:${ref.col}`;
    const all = matchingElements(fs);
    // on the canvas harness one component also renders inside others (ButtonGroup's Buttons): without an instance index,
    // the element in the selected file's own card is the one meant, not the first in document order
    if (ref.i === undefined && all.length > 1) {
        const own = all.find((e) => e.closest('[data-taksha-card]')?.getAttribute('data-taksha-card') === ref.file);
        if (own)
            return own;
    }
    return all[ref.i ?? 0] ?? all[0] ?? null;
}
export function buildLayers() {
    const roots = [];
    const walk = (el, depth, into) => {
        for (const child of Array.from(el.children)) {
            if (child.hasAttribute(A_FS) || child.hasAttribute(A_FSI)) {
                const ref = refOfElement(child);
                if (!ref)
                    continue;
                const name = (child.hasAttribute(A_FSU) || child.hasAttribute(A_FSI) ? ref.component : undefined) ?? ref.tag;
                const layer = { ref, name, depth, children: [] };
                into.push(layer);
                walk(child, depth + 1, layer.children);
            }
            else
                walk(child, depth, into);
        }
    };
    walk(document.body, 0, roots);
    return roots;
}
export function installBridge(options = {}) {
    const win = window;
    const wkWin = win;
    const hasWk = Boolean(wkWin.webkit?.messageHandlers?.meruSurface);
    const framed = win.parent !== win;
    if (!framed && !options.always && !hasWk)
        return null;
    const q = new URLSearchParams(win.location.search);
    const frame = options.frame ?? q.get('fsframe') ?? (win.name || 'main');
    let tool = 'select';
    let zoom = 1;
    let wantTree = false;
    let selected = [];
    let hovered = null;
    const emit = (message) => {
        const envelope = { ...message, __surface: true, frame };
        try {
            const handler = wkWin.webkit?.messageHandlers?.meruSurface;
            if (typeof handler?.postMessage === 'function') {
                handler.postMessage(JSON.stringify(envelope));
                return;
            }
            win.parent.postMessage(envelope, '*');
        }
        catch (e) {
            /* host went away */
        }
    };
    const log = (level, message) => emit({ t: 'log', level, message });
    /* ---------- overlay ---------- */
    const host = document.createElement('surface-overlay');
    host.setAttribute('style', 'all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483647;');
    const shadow = host.attachShadow({ mode: 'open' });
    shadow.innerHTML =
        '<style>.b{position:fixed;pointer-events:none;box-sizing:border-box;display:none}' +
            '.h{border:calc(1px/var(--z,1)) solid #3b82f6;background:rgba(59,130,246,.08)}' +
            '.s{border:calc(2px/var(--z,1)) solid #3b82f6}' +
            '.tag{position:absolute;left:0;top:calc(-18px/var(--z,1));padding:calc(2px/var(--z,1)) calc(5px/var(--z,1));' +
            'border-radius:calc(3px/var(--z,1));background:#3b82f6;color:#fff;' +
            'font:600 calc(10px/var(--z,1))/1.2 ui-monospace,SFMono-Regular,Menlo,monospace;white-space:nowrap;pointer-events:none;display:none}' +
            '.h>.tag{background:rgba(59,130,246,.85)}' +
            '.hd{position:fixed;width:calc(8px/var(--z,1));height:calc(8px/var(--z,1));margin:calc(-4px/var(--z,1)) 0 0 calc(-4px/var(--z,1));' +
            'background:#fff;border:calc(1px/var(--z,1)) solid #3b82f6;box-sizing:border-box;pointer-events:auto;display:none}' +
            '.hd.rot{border-radius:50%;background:#3b82f6;cursor:grab}' +
            '.pin{position:fixed;display:none;box-sizing:border-box;border-radius:50% 50% 50% 0;transform:translate(-50%,-100%) rotate(-45deg);' +
            'background:#f59e0b;color:#fff;font:600 10px/1 system-ui;align-items:center;justify-content:center;pointer-events:none}' +
            '.pin>i{transform:rotate(45deg);font-style:normal}.pin.res{background:#9ca3af}.pin.act{background:#3b82f6}</style>';
    const hoverBox = document.createElement('div');
    hoverBox.className = 'b h';
    shadow.appendChild(hoverBox);
    const selBoxes = [];
    document.documentElement.appendChild(host);
    /* ---------- handles (resize / rotate), pins, style previews ---------- */
    let handles = { w: true, h: true, style: true };
    let pins = [];
    let dragging = false;
    const previews = new Map();
    const DIRS = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];
    const CURSOR = { nw: 'nwse-resize', se: 'nwse-resize', ne: 'nesw-resize', sw: 'nesw-resize', n: 'ns-resize', s: 'ns-resize', e: 'ew-resize', w: 'ew-resize' };
    const handleEls = {};
    for (const d of [...DIRS, 'rot']) {
        const h = document.createElement('div');
        h.className = d === 'rot' ? 'hd rot' : 'hd';
        h.dataset.handle = d;
        h.style.cursor = d === 'rot' ? 'grab' : CURSOR[d];
        shadow.appendChild(h);
        handleEls[d] = h;
    }
    const pinEls = [];
    const cssNum = (v) => parseFloat(v) || 0;
    const rotationOf = (el) => {
        const r = win.getComputedStyle(el).getPropertyValue('rotate');
        return r && r !== 'none' ? parseFloat(r) || 0 : 0;
    };
    const paintHandles = () => {
        const el = selected.length === 1 && handles.style && tool !== 'preview' ? elementOfRef(selected[0]) : null;
        for (const d of Object.keys(handleEls))
            handleEls[d].style.display = 'none';
        if (!el)
            return;
        const r = el.getBoundingClientRect();
        const pos = {
            nw: [r.left, r.top], n: [r.left + r.width / 2, r.top], ne: [r.right, r.top], e: [r.right, r.top + r.height / 2],
            se: [r.right, r.bottom], s: [r.left + r.width / 2, r.bottom], sw: [r.left, r.bottom], w: [r.left, r.top + r.height / 2],
            rot: [r.left + r.width / 2, r.top - 22 / zoom]
        };
        for (const d of Object.keys(pos)) {
            const horizontal = d.includes('e') || d.includes('w');
            const vertical = d.includes('n') || d.includes('s');
            const show = d === 'rot' ? true : horizontal && vertical ? handles.w && handles.h : horizontal ? handles.w : handles.h;
            const h = handleEls[d];
            if (!show)
                continue;
            h.style.display = 'block';
            h.style.left = `${pos[d][0]}px`;
            h.style.top = `${pos[d][1]}px`;
        }
    };
    const paintPins = () => {
        const docW = Math.max(document.documentElement.scrollWidth, 1);
        const docH = Math.max(document.documentElement.scrollHeight, 1);
        while (pinEls.length < pins.length) {
            const p = document.createElement('div');
            p.className = 'pin';
            shadow.appendChild(p);
            pinEls.push(p);
        }
        pinEls.forEach((el, i) => {
            const spec = pins[i];
            if (!spec) {
                el.style.display = 'none';
                return;
            }
            const size = (spec.active ? 26 : 20) / zoom;
            el.className = 'pin' + (spec.resolved ? ' res' : '') + (spec.active ? ' act' : '');
            el.dataset.pin = spec.id;
            el.style.display = 'flex';
            el.style.width = el.style.height = `${size}px`;
            el.style.left = `${spec.fx * docW - win.scrollX}px`;
            el.style.top = `${spec.fy * docH - win.scrollY}px`;
            el.innerHTML = `<i>${spec.draft ? '+' : spec.n ?? ''}</i>`;
        });
    };
    const send = (t, patch) => emit({ t, patch });
    const restoreInline = (el, orig) => {
        if (orig === null)
            el.removeAttribute('style');
        else
            el.setAttribute('style', orig);
    };
    /** drag a resize or rotate handle: live while moving, commit on release */
    const startDrag = (dir, e) => {
        const ref = selected[0];
        const el = ref ? elementOfRef(ref) : null;
        if (!ref || !el || !(el instanceof HTMLElement))
            return;
        e.preventDefault();
        e.stopPropagation();
        const r0 = el.getBoundingClientRect();
        const cs = win.getComputedStyle(el);
        const pad = cs.boxSizing === 'border-box' ? { w: 0, h: 0 } : {
            w: cssNum(cs.paddingLeft) + cssNum(cs.paddingRight) + cssNum(cs.borderLeftWidth) + cssNum(cs.borderRightWidth),
            h: cssNum(cs.paddingTop) + cssNum(cs.paddingBottom) + cssNum(cs.borderTopWidth) + cssNum(cs.borderBottomWidth)
        };
        const orig = el.getAttribute('style');
        const x0 = e.clientX;
        const y0 = e.clientY;
        const cx = r0.left + r0.width / 2;
        const cy = r0.top + r0.height / 2;
        const a0 = rotationOf(el);
        const aStart = (Math.atan2(y0 - cy, x0 - cx) * 180) / Math.PI;
        let last = null;
        dragging = true;
        const onDrag = (ev) => {
            const props = {};
            let label;
            if (dir === 'rot') {
                const a = (Math.atan2(ev.clientY - cy, ev.clientX - cx) * 180) / Math.PI;
                let deg = a0 + (a - aStart);
                if (ev.shiftKey)
                    deg = Math.round(deg / 15) * 15;
                deg = Math.round(deg * 10) / 10;
                props['rotate'] = `${deg}deg`;
                el.style.setProperty('rotate', props['rotate']);
                label = 'Rotate';
            }
            else {
                const dx = ev.clientX - x0;
                const dy = ev.clientY - y0;
                let w = r0.width;
                let h = r0.height;
                if (dir.includes('e'))
                    w = r0.width + dx;
                if (dir.includes('w'))
                    w = r0.width - dx;
                if (dir.includes('s'))
                    h = r0.height + dy;
                if (dir.includes('n'))
                    h = r0.height - dy;
                if (ev.shiftKey && dir.length === 2) {
                    const k = Math.max(w / r0.width, h / r0.height);
                    w = r0.width * k;
                    h = r0.height * k;
                }
                if (dir.includes('e') || dir.includes('w'))
                    props['width'] = `${Math.max(1, Math.round(w - pad.w))}px`;
                if (dir.includes('n') || dir.includes('s'))
                    props['height'] = `${Math.max(1, Math.round(h - pad.h))}px`;
                if (dir.length === 2 && ev.shiftKey) {
                    props['width'] = `${Math.max(1, Math.round(w - pad.w))}px`;
                    props['height'] = `${Math.max(1, Math.round(h - pad.h))}px`;
                }
                for (const [k, v] of Object.entries(props))
                    el.style.setProperty(k, v);
                label = `Resize ${Object.keys(props).join(' and ')}`;
            }
            last = { ref, props, label };
            send('live', last);
            repaint();
        };
        const onUp = () => {
            dragging = false;
            win.removeEventListener('mousemove', onDrag, true);
            win.removeEventListener('mouseup', onUp, true);
            if (last)
                send('commit', last);
            restoreInline(el, orig);
            repaint();
        };
        win.addEventListener('mousemove', onDrag, true);
        win.addEventListener('mouseup', onUp, true);
    };
    for (const d of Object.keys(handleEls)) {
        handleEls[d].addEventListener('mousedown', (e) => startDrag(d, e));
    }
    const previewStyle = (ref, style) => {
        const el = elementOfRef(ref);
        if (!(el instanceof HTMLElement))
            return;
        if (style === null) {
            if (previews.has(el))
                restoreInline(el, previews.get(el));
            previews.delete(el);
            return;
        }
        if (!previews.has(el))
            previews.set(el, el.getAttribute('style'));
        for (const [k, v] of Object.entries(style))
            el.style.setProperty(k, v);
    };
    const ensureTagPill = (box) => {
        let pill = box.querySelector(':scope > .tag');
        if (!pill) {
            pill = document.createElement('span');
            pill.className = 'tag';
            box.appendChild(pill);
        }
        return pill;
    };
    const place = (box, el, ref) => {
        const pill = ensureTagPill(box);
        if (tool === 'preview' || !el) {
            box.style.display = 'none';
            pill.style.display = 'none';
            return;
        }
        const r = el.getBoundingClientRect();
        box.style.display = 'block';
        box.style.left = `${r.left}px`;
        box.style.top = `${r.top}px`;
        box.style.width = `${r.width}px`;
        box.style.height = `${r.height}px`;
        if (tool === 'select' && ref) {
            pill.textContent = ref.component ? `${ref.component} · <${ref.tag}>` : `<${ref.tag}>`;
            pill.style.display = 'block';
            pill.style.top = r.top < 20 ? '0px' : '';
        }
        else {
            pill.style.display = 'none';
        }
    };
    /** tell the host the selected element's real values whenever they change (selection, edits, reloads) */
    const COMPUTED_STYLES = ['width', 'height', 'rotate', 'opacity', 'background-color', 'color', 'border-radius', 'border-width', 'border-color', 'padding', 'margin', 'font-size', 'font-weight', 'line-height', 'letter-spacing', 'text-align', 'display'];
    const SKIP_CSS_ATTR_RE = /^(?:fs(?:i|u|c)?$|fs-|taksha)/i;
    const DATA_ATTR_RE = /\[data-([a-z0-9-]+)\s*=\s*(?:"([^"]+)"|'([^']+)'|([^\]\s]+))\s*\]/gi;
    const SKIP_LIVE_ATTRS = new Set([
        'data-fs',
        'data-fsi',
        'data-fsu',
        'data-fsc',
        'data-fs-iso',
        'data-fs-probe',
        'class',
        'style'
    ]);
    const toCamel = (kebab) => kebab.replace(/-([a-z0-9])/g, (_, ch) => ch.toUpperCase());
    const STATE_PSEUDO_TAIL_RE = /(?::hover|:active|:focus-visible|:focus|:disabled)\s*$/i;
    let cachedCssSig = '';
    let cachedCssEntries = [];
    const splitSelectorParts = (selectorText) => {
        const parts = [];
        let paren = 0;
        let bracket = 0;
        let quote = '';
        let start = 0;
        for (let i = 0; i < selectorText.length; i++) {
            const ch = selectorText[i];
            if (quote) {
                if (ch === '\\') {
                    i++;
                    continue;
                }
                if (ch === quote)
                    quote = '';
            }
            else if (ch === '"' || ch === "'") {
                quote = ch;
            }
            else if (ch === '(') {
                paren++;
            }
            else if (ch === ')' && paren > 0) {
                paren--;
            }
            else if (ch === '[') {
                bracket++;
            }
            else if (ch === ']' && bracket > 0) {
                bracket--;
            }
            else if (ch === ',' && paren === 0 && bracket === 0) {
                parts.push(selectorText.slice(start, i));
                start = i + 1;
            }
        }
        parts.push(selectorText.slice(start));
        return parts;
    };
    const stripTrailingStatePseudos = (sel) => {
        let s = sel.trim();
        while (s) {
            if (STATE_PSEUDO_TAIL_RE.test(s)) {
                s = s.replace(STATE_PSEUDO_TAIL_RE, '').trim();
                continue;
            }
            if (s.endsWith(')')) {
                let depth = 0;
                let quote = '';
                let openIdx = -1;
                for (let i = s.length - 1; i >= 0; i--) {
                    const ch = s[i];
                    if (quote) {
                        if (ch === quote && s[i - 1] !== '\\')
                            quote = '';
                    }
                    else if (ch === '"' || ch === "'") {
                        quote = ch;
                    }
                    else if (ch === ')') {
                        depth++;
                    }
                    else if (ch === '(') {
                        depth--;
                        if (depth === 0) {
                            openIdx = i;
                            break;
                        }
                    }
                }
                if (openIdx >= 4 && s.slice(openIdx - 4, openIdx).toLowerCase() === ':not') {
                    s = s.slice(0, openIdx - 4).trim();
                    continue;
                }
            }
            break;
        }
        return s;
    };
    const walkStyleRules = (rules, visit, checkMedia) => {
        for (let i = 0; i < rules.length; i++) {
            const rule = rules[i];
            if (!rule)
                continue;
            const sel = rule.selectorText;
            if (typeof sel === 'string') {
                visit(rule);
            }
            try {
                const nested = rule.cssRules;
                if (nested && nested.length > 0) {
                    if (checkMedia && typeof CSSMediaRule !== 'undefined' && rule instanceof CSSMediaRule && rule.media?.mediaText) {
                        if (!win.matchMedia(rule.media.mediaText).matches)
                            continue;
                    }
                    walkStyleRules(nested, visit, checkMedia);
                }
            }
            catch {
                /* ignore inaccessible nested rules */
            }
        }
    };
    const getCssEntries = () => {
        let ruleSum = 0;
        for (let i = 0; i < document.styleSheets.length; i++) {
            try {
                ruleSum += document.styleSheets[i].cssRules.length;
            }
            catch {
                ruleSum -= 1;
            }
        }
        const sig = `${document.styleSheets.length}:${ruleSum}`;
        if (sig === cachedCssSig)
            return cachedCssEntries;
        const entries = [];
        for (let i = 0; i < document.styleSheets.length; i++) {
            let rules;
            try {
                rules = document.styleSheets[i].cssRules;
            }
            catch {
                continue;
            }
            walkStyleRules(rules, (rule) => {
                for (const rawPart of splitSelectorParts(rule.selectorText)) {
                    const part = rawPart.trim();
                    if (!part || part.includes('::'))
                        continue;
                    DATA_ATTR_RE.lastIndex = 0;
                    let m;
                    while ((m = DATA_ATTR_RE.exec(part)) !== null) {
                        const rawKey = m[1];
                        if (SKIP_CSS_ATTR_RE.test(rawKey))
                            continue;
                        const key = toCamel(rawKey);
                        const val = (m[2] ?? m[3] ?? m[4] ?? '').trim();
                        if (!val)
                            continue;
                        const withoutAttr = part.slice(0, m.index) + part.slice(m.index + m[0].length);
                        const stripped = stripTrailingStatePseudos(withoutAttr);
                        const baseSelector = !stripped || stripped === '*' ? null : stripped;
                        entries.push({ key, val, baseSelector });
                    }
                }
            }, false);
        }
        cachedCssSig = sig;
        cachedCssEntries = entries;
        return entries;
    };
    const scanCssOptions = (el) => {
        const out = {};
        const seen = new Map();
        const matchCache = new Map();
        for (const entry of getCssEntries()) {
            if (entry.baseSelector !== null) {
                let matched = matchCache.get(entry.baseSelector);
                if (matched === undefined) {
                    try {
                        matched = el.matches(entry.baseSelector);
                    }
                    catch {
                        matched = false;
                    }
                    matchCache.set(entry.baseSelector, matched);
                }
                if (!matched)
                    continue;
            }
            let set = seen.get(entry.key);
            if (!set) {
                set = new Set();
                seen.set(entry.key, set);
                out[entry.key] = [];
            }
            if (!set.has(entry.val)) {
                set.add(entry.val);
                out[entry.key].push(entry.val);
            }
        }
        return out;
    };
    const collectMatchedRules = (el) => {
        const matched = [];
        for (let i = 0; i < document.styleSheets.length; i++) {
            let rules;
            try {
                rules = document.styleSheets[i].cssRules;
            }
            catch {
                continue;
            }
            walkStyleRules(rules, (rule) => {
                const sel = rule.selectorText;
                if (!sel || sel.includes('::'))
                    return;
                const decl = rule.style?.cssText?.trim();
                if (!decl)
                    return;
                try {
                    if (el.matches(sel)) {
                        matched.push({ selector: sel, declarations: decl });
                    }
                }
                catch {
                    /* invalid or unsupported selector */
                }
            }, true);
        }
        return matched.length > 16 ? matched.slice(-16) : matched;
    };
    let lastComputed = '';
    const reportComputed = () => {
        const ref = selected[0] ?? null;
        const el = ref ? elementOfRef(ref) : null;
        const styles = {};
        if (el) {
            const cs = win.getComputedStyle(el);
            for (const p of COMPUTED_STYLES)
                styles[p] = cs.getPropertyValue(p);
        }
        const sig = JSON.stringify([ref?.file, ref?.line, ref?.col, styles]);
        if (sig === lastComputed)
            return;
        lastComputed = sig;
        emit({ t: 'computed', ref, styles });
    };
    const emitDomState = (ref) => {
        const el = ref ? elementOfRef(ref) : null;
        if (!el) {
            emit({ t: 'computed', ref: null, styles: {} });
            return;
        }
        const liveRef = refOfElement(el) ?? ref;
        const styles = {};
        const cs = win.getComputedStyle(el);
        for (const p of COMPUTED_STYLES)
            styles[p] = cs.getPropertyValue(p);
        lastComputed = JSON.stringify([liveRef?.file, liveRef?.line, liveRef?.col, styles]);
        const liveAttrs = {};
        for (const attr of Array.from(el.attributes)) {
            if (!SKIP_LIVE_ATTRS.has(attr.name)) {
                liveAttrs[attr.name] = attr.value;
            }
        }
        const r = el.getBoundingClientRect();
        emit({ t: 'computed', ref: liveRef, styles });
        emit({
            t: 'dom-state',
            ref: liveRef,
            liveTag: el.tagName.toLowerCase(),
            liveText: (el.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 240),
            liveClasses: Array.from(el.classList),
            liveAttrs,
            box: { width: Math.round(r.width * 10) / 10, height: Math.round(r.height * 10) / 10 },
            styles,
            matchedRules: collectMatchedRules(el),
            cssOptions: scanCssOptions(el)
        });
    };
    const repaint = () => {
        host.style.setProperty('--z', String(zoom));
        place(hoverBox, tool === 'preview' ? null : elementOfRef(hovered), hovered);
        while (selBoxes.length < selected.length) {
            const b = document.createElement('div');
            b.className = 'b s';
            shadow.appendChild(b);
            selBoxes.push(b);
        }
        selBoxes.forEach((b, i) => {
            const ref = selected[i] ?? null;
            place(b, tool === 'preview' || !ref ? null : elementOfRef(ref), ref);
        });
        paintHandles();
        paintPins();
        reportComputed();
    };
    /* ---------- page events ---------- */
    const targetRef = (e) => refOfElement(e.target instanceof Element ? e.target : null);
    const sameRef = (a, b) => (a?.fs ?? '') === (b?.fs ?? '') && a?.i === b?.i;
    const onMove = (e) => {
        if (tool === 'preview')
            return;
        const r = targetRef(e);
        if (sameRef(r, hovered))
            return;
        hovered = r;
        emit({ t: 'hover', ref: r });
        repaint();
    };
    const onClick = (e) => {
        if (tool === 'preview')
            return;
        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();
        const r = targetRef(e);
        if (tool === 'comment') {
            // where on the page: fractions of the document, so the pin survives scrolling and zoom
            const docW = Math.max(document.documentElement.scrollWidth, 1);
            const docH = Math.max(document.documentElement.scrollHeight, 1);
            const fx = (e.clientX + win.scrollX) / docW;
            const fy = (e.clientY + win.scrollY) / docH;
            const id = `c${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
            if (r)
                emit({ t: 'select', ref: r, add: false, parent: false });
            emit({ t: 'pin', comment: { id, fx, fy } });
            pins = [...pins.filter((p) => !p.draft), { id, fx, fy, draft: true, active: true }];
            repaint();
            return;
        }
        if (!r)
            return;
        selected = e.shiftKey ? [...selected, r] : [r];
        emit({ t: 'select', ref: r, add: e.shiftKey, parent: e.metaKey || e.ctrlKey });
        repaint();
        emitDomState(selected[0] ?? null);
    };
    const onDbl = (e) => {
        if (tool === 'preview')
            return;
        e.preventDefault();
        const r = targetRef(e);
        if (r)
            emit({ t: 'dblclick', ref: r });
    };
    const swallow = (e) => {
        if (tool !== 'preview')
            e.preventDefault();
    };
    const onLeave = () => {
        if (hovered) {
            hovered = null;
            emit({ t: 'hover', ref: null });
            repaint();
        }
    };
    win.addEventListener('mousemove', onMove, true);
    win.addEventListener('click', onClick, true);
    win.addEventListener('dblclick', onDbl, true);
    win.addEventListener('submit', swallow, true);
    document.addEventListener('mouseleave', onLeave);
    win.addEventListener('scroll', repaint, true);
    win.addEventListener('resize', repaint);
    const onKey = (e) => {
        if (e.key === 'Escape' && pins.some((p) => p.draft)) {
            pins = pins.filter((p) => !p.draft);
            emit({ t: 'pin', comment: null });
            repaint();
        }
    };
    win.addEventListener('keydown', onKey, true);
    /* ---------- host → frame ---------- */
    const sendTree = () => {
        if (wantTree)
            emit({ t: 'layers', layers: buildLayers() });
    };
    const dispatchHostCommand = (c) => {
        if (!c || c.__surface !== true)
            return;
        if (c.frame !== undefined && c.frame !== frame)
            return;
        try {
            if (c.init) {
                if (c.init.tool)
                    tool = c.init.tool;
                if (c.init.zoom)
                    zoom = c.init.zoom;
                if (c.init.wantTree)
                    wantTree = true;
                sendTree();
            }
            if (c.setTool) {
                tool = c.setTool;
                if (tool === 'preview')
                    hovered = null;
            }
            if (c.setHandles)
                handles = c.setHandles;
            if (c.pin !== undefined)
                pins = c.pin ?? [];
            if (c.previewStyle)
                previewStyle(c.previewStyle.ref, c.previewStyle.style);
            if (c.setZoom)
                zoom = c.setZoom;
            if (c.setHover !== undefined)
                hovered = c.setHover;
            if (c.select)
                selected = c.select.ref ? (c.select.add ? [...selected, c.select.ref] : [c.select.ref]) : [];
            if (c.reveal)
                elementOfRef(c.reveal.ref)?.scrollIntoView({ block: 'center', inline: 'nearest' });
            if (typeof c.scrollTo === 'number')
                win.scrollTo(0, c.scrollTo);
            if (c.navigate)
                win.location.assign(c.navigate);
            repaint();
            if (c.select || (c.init && selected[0])) {
                emitDomState(selected[0] ?? null);
            }
        }
        catch (err) {
            log('error', err instanceof Error ? `${err.name}: ${err.message}` : String(err));
        }
    };
    const onMessage = (event) => {
        if (event.source !== win.parent)
            return;
        dispatchHostCommand(event.data);
    };
    win.addEventListener('message', onMessage);
    const hostDispatch = ensureHostDispatch();
    if (hostDispatch) {
        hostDispatch.__deliver = dispatchHostCommand;
        if (hostDispatch.__queue?.length) {
            const pending = hostDispatch.__queue.splice(0, hostDispatch.__queue.length);
            for (const cmd of pending)
                dispatchHostCommand(cmd);
        }
    }
    const selectRoot = (file, preserveExisting = true) => {
        const existing = selected[0] ?? null;
        const existingEl = existing ? elementOfRef(existing) : null;
        if (existing && existingEl) {
            if (preserveExisting || !file || existing.file === file) {
                const refreshed = refOfElement(existingEl) ?? existing;
                selected = [refreshed, ...selected.slice(1)];
                repaint();
                if (!file || refreshed.file === file) {
                    emitDomState(refreshed);
                }
                return;
            }
        }
        const cardRoot = file
            ? Array.from(document.querySelectorAll('[data-taksha-card]')).find((c) => c.getAttribute('data-taksha-card') === file) ??
                document.body
            : document.body;
        const candidates = Array.from(cardRoot.querySelectorAll(MARK_SEL));
        const rootEl = (file ? candidates.find((el) => markLocOf(el)?.fs.startsWith(file + ':')) : undefined) ??
            candidates[0] ??
            null;
        const r = refOfElement(rootEl);
        if (!r)
            return;
        selected = [r];
        emit({ t: 'select', ref: r, add: false, parent: false });
        repaint();
        emitDomState(r);
    };
    wkWin.__meruBridgeSelectRoot = selectRoot;
    /* ---------- route + tree tracking ---------- */
    const route = () => win.location.pathname + win.location.search;
    const emitRoute = () => emit({ t: 'route', route: route() });
    // Never wrap history.pushState/replaceState: SvelteKit (dev) warns about foreign wrappers and its own
    // router calls would go through ours. Watch the location instead.
    let lastRoute = route();
    const checkRoute = () => {
        const r = route();
        if (r !== lastRoute) {
            lastRoute = r;
            emitRoute();
        }
    };
    win.addEventListener('popstate', checkRoute);
    const routePoll = setInterval(checkRoute, 250);
    let timer;
    const mo = new MutationObserver((records) => {
        if (dragging || previews.size > 0)
            return;
        const hasReal = records.some((m) => m.target !== host && !host.contains(m.target));
        if (!hasReal)
            return;
        clearTimeout(timer);
        timer = setTimeout(() => {
            if (dragging || previews.size > 0)
                return;
            sendTree();
            repaint();
            if (selected[0]) {
                const el = elementOfRef(selected[0]);
                if (el)
                    selected[0] = refOfElement(el) ?? selected[0];
                emitDomState(selected[0]);
            }
        }, 120);
    });
    mo.observe(document.documentElement, { childList: true, subtree: true, attributes: true, characterData: true });
    emit({
        t: 'ready',
        url: win.location.href,
        title: document.title,
        route: route(),
        height: document.documentElement.scrollHeight
    });
    return {
        frame,
        tool: () => tool,
        refOf: refOfElement,
        layers: buildLayers,
        dispose() {
            win.removeEventListener('mousemove', onMove, true);
            win.removeEventListener('click', onClick, true);
            win.removeEventListener('dblclick', onDbl, true);
            win.removeEventListener('submit', swallow, true);
            document.removeEventListener('mouseleave', onLeave);
            win.removeEventListener('scroll', repaint, true);
            win.removeEventListener('resize', repaint);
            win.removeEventListener('message', onMessage);
            if (hostDispatch && hostDispatch.__deliver === dispatchHostCommand) {
                hostDispatch.__deliver = undefined;
            }
            if (wkWin.__meruBridgeSelectRoot === selectRoot) {
                wkWin.__meruBridgeSelectRoot = undefined;
            }
            win.removeEventListener('keydown', onKey, true);
            for (const [el, orig] of previews)
                restoreInline(el, orig);
            previews.clear();
            win.removeEventListener('popstate', checkRoute);
            clearInterval(routePoll);
            mo.disconnect();
            clearTimeout(timer);
            host.remove();
        }
    };
}
/* ------------------------------------------------------------------ *
 * Page scripts for the main process (executeJavaScript / page.evaluate).
 * Each function is fully self-contained so `fn.toString()` is a valid script.
 * ------------------------------------------------------------------ */
/** DOM walk (≤8000 els) → rows `[parent, tag, class, id, text, attrs, childCount]`. */
export function snapshotDom() {
    const rows = [];
    const keep = ['data-fs', 'data-fsi', 'data-fsu', 'href', 'src', 'alt', 'type', 'name'];
    const walk = (el, parent) => {
        if (rows.length >= 8000)
            return;
        const idx = rows.length;
        let own = '';
        for (const n of Array.from(el.childNodes))
            if (n.nodeType === 3)
                own += n.textContent ?? '';
        const attrs = {};
        for (const k of keep) {
            const v = el.getAttribute(k);
            if (v !== null)
                attrs[k] = v;
        }
        rows.push([parent, el.localName, el.getAttribute('class') ?? '', el.id, own.trim().replace(/\s+/g, ' ').slice(0, 80), attrs, el.children.length]);
        for (const c of Array.from(el.children))
            walk(c, idx);
    };
    if (document.body)
        walk(document.body, -1);
    return rows;
}
/**
 * Retro-stamp `data-fs` on late-rendered elements that lack one, from Svelte's
 * dev-mode `__svelte_meta.loc` ({file, line, column(0-based)}). Returns how many.
 */
export function stampLate(root) {
    let n = 0;
    const rel = (f) => {
        const norm = f.replace(/\\/g, '/');
        const r = root.replace(/\\/g, '/').replace(/\/$/, '');
        return r && norm.startsWith(r + '/') ? norm.slice(r.length + 1) : norm.replace(/^\//, '');
    };
    for (const el of Array.from(document.querySelectorAll('*'))) {
        if (el.hasAttribute('data-fs'))
            continue;
        const loc = el.__svelte_meta?.loc;
        if (!loc)
            continue;
        el.setAttribute('data-fs', `${rel(loc.file)}:${loc.line}:${loc.column + 1}`);
        n++;
    }
    return n;
}
/** Resolves with the number of marked elements once marks exist and the DOM has been quiet for 120 ms. */
export function watchMarks(timeoutMs = 5000) {
    return new Promise((resolve) => {
        let quiet;
        let hard;
        const finish = () => {
            obs.disconnect();
            clearTimeout(quiet);
            clearTimeout(hard);
            resolve(document.querySelectorAll('[data-fs], [data-fsi]').length);
        };
        const check = () => {
            clearTimeout(quiet);
            quiet = setTimeout(() => {
                if (document.querySelector('[data-fs], [data-fsi]'))
                    finish();
            }, 120);
        };
        const obs = new MutationObserver(check);
        obs.observe(document.documentElement, { childList: true, subtree: true, attributes: true });
        hard = setTimeout(finish, timeoutMs);
        check();
    });
}
/** Install once per window; safe to call on the server (does nothing). */
export function installBridgeOnce(options = {}) {
    if (typeof window === 'undefined' || typeof document === 'undefined')
        return null;
    const w = window;
    if (w.__surfaceBridge === undefined) {
        const go = () => {
            w.__surfaceBridge = installBridge(options);
        };
        if (document.readyState === 'loading') {
            w.__surfaceBridge = null;
            document.addEventListener('DOMContentLoaded', go);
        }
        else
            go();
    }
    return w.__surfaceBridge ?? null;
}
/* ------------------------------------------------------------------ *
 * Auto-install when served as `/@surface/bridge.js`.
 * ------------------------------------------------------------------ */
if (typeof document !== 'undefined' && typeof window !== 'undefined') {
    const tag = document.querySelector('script[data-surface-bridge]');
    if (tag) {
        let cfg = {};
        try {
            cfg = JSON.parse(tag.getAttribute('data-surface-bridge') || '{}');
        }
        catch (e) {
            /* ignore */
        }
        installBridgeOnce(cfg);
    }
}
