/**
 * The one object a host talks to: project detection, pages, the marked dev
 * server, and "ref in → file edited". Ties marks ↔ bridge ↔ edit engine together.
 */
import path from 'node:path';
import { applyComponentEditToFile, applyEditToFile } from './edit/files.js';
import { listStates, listVariants } from './edit/component.js';
import { inspectAt, outlineOf } from './edit/inspect.js';
import { parseLoc } from './contract.js';
import { promises as fs } from 'node:fs';
import { loadSvelte } from './svelte/ast.js';
import { markFile } from './marks/plugin.js';
import { detectProject, listPages, scaffoldPage } from './orchestrator/project.js';
import { startDevServer } from './orchestrator/dev.js';
import { findUsages, importClosure } from './orchestrator/graph.js';
export class Surface {
    root;
    dev = null;
    io;
    /** `io`: read/write project files through this (e.g. in-memory drafts) instead of the disk. */
    constructor(root, options = {}) {
        this.root = path.resolve(root);
        this.io = options.io;
    }
    readFile(file) {
        return this.io ? this.io.read(file) : fs.readFile(path.join(this.root, file), 'utf8');
    }
    get info() {
        return detectProject(this.root);
    }
    compiler() {
        return loadSvelte(this.root);
    }
    pages() {
        return listPages(this.root);
    }
    newPage(route, options) {
        return scaffoldPage(this.root, route, options);
    }
    /** The marked source of one file, exactly as the dev server hands it to Svelte. */
    marked(file) {
        return markFile(this.root, file);
    }
    usages(componentFile) {
        return findUsages(this.root, componentFile);
    }
    closure(file, depth = 3) {
        return importClosure(this.root, file, depth);
    }
    /** Resolve a click's Ref / `data-fs` string to file + position. */
    resolve(at) {
        if (typeof at === 'string') {
            const loc = parseLoc(at);
            if (!loc)
                throw new Error(`Not a mark: ${at}`);
            return loc;
        }
        return { file: at.file, line: at.line, col: at.col };
    }
    /** Mark → edit: change the source file under the element the mark points at. */
    edit(at, edit, options) {
        const loc = this.resolve(at);
        return applyEditToFile(this.root, loc.file, { line: loc.line, col: loc.col }, edit, { ...options, io: this.io });
    }
    /**
     * A style gesture from the bridge (`commit` message) → source. Tailwind classes when the project has
     * Tailwind and the property maps, else the inline `style` attribute.
     */
    applyPatch(patch, options = {}) {
        const mode = options.mode ?? (this.info.hasTailwind ? 'auto' : 'inline');
        return this.edit(patch.ref, { op: 'patchStyle', props: patch.props, mode }, { dryRun: options.dryRun });
    }
    /** Host-side handler for frame messages: `commit` writes the patch; everything else is ignored here. */
    async onBridgeMessage(message) {
        const m = message;
        if (m.t === 'commit' && m.patch)
            return this.applyPatch(m.patch);
        return null;
    }
    /** Component authoring (variants) on a whole `.svelte` file. */
    componentEdit(file, edit, options) {
        return applyComponentEditToFile(this.root, file, edit, { ...options, io: this.io });
    }
    async variants(file) {
        return listVariants(await this.readFile(file), await this.compiler());
    }
    async states(file) {
        return listStates(await this.readFile(file), await this.compiler());
    }
    /** Panel data for the element a ref/mark points at (reads the file fresh). */
    async inspect(at) {
        const loc = this.resolve(at);
        return inspectAt(await this.readFile(loc.file), await this.compiler(), loc);
    }
    /** The top-level rendered elements of a component file: where a host that only knows the file starts selecting. */
    async outline(file) {
        return outlineOf(await this.readFile(file), await this.compiler());
    }
    async startDev(options) {
        if (this.dev)
            return this.dev;
        this.dev = await startDevServer(this.root, options);
        return this.dev;
    }
    async stopDev() {
        const d = this.dev;
        this.dev = null;
        await d?.stop();
    }
}
export function createSurface(root) {
    return new Surface(root);
}
