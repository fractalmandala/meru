import { Console } from 'node:console';
import { randomBytes } from 'node:crypto';
import { existsSync, promises as fs } from 'node:fs';
import { createServer } from 'node:http';
import path from 'node:path';
import readline from 'node:readline';
import { HARNESS_URL, Surface, EditError, applyEdit, inspectAt, listPages, listProps, loadSvelte, outlineOf, resolveSvelteProject, startDevServer } from './index.js';
// BF-007: reserve stdout exclusively for line-delimited JSON-RPC messages.
const realStdoutWrite = process.stdout.write.bind(process.stdout);
process.stdout.write = process.stderr.write.bind(process.stderr);
const stderrConsole = new Console(process.stderr, process.stderr);
console.log = stderrConsole.log.bind(stderrConsole);
console.info = stderrConsole.info.bind(stderrConsole);
console.warn = stderrConsole.warn.bind(stderrConsole);
console.debug = stderrConsole.debug.bind(stderrConsole);
function sendJson(obj) {
    realStdoutWrite(JSON.stringify(obj) + '\n');
}
class RpcError extends Error {
    code;
    constructor(code, message) {
        super(message);
        this.code = code;
        this.name = 'RpcError';
    }
}
const COMPONENT_SKIP = new Set(['node_modules', '.svelte-kit', 'dist', 'build']);
const overlayToken = randomBytes(24).toString('hex');
const drafts = new Map();
let projectRoot = null;
let surface = null;
let activeDev = null;
let overlayServer = null;
let overlayPort = 0;
let shuttingDown = false;
function normalizeRel(file) {
    if (!projectRoot)
        throw new RpcError('no-project', 'No project is open.');
    const cleaned = file.replace(/\\/g, '/');
    const abs = path.resolve(projectRoot, cleaned);
    if (abs !== projectRoot && !abs.startsWith(projectRoot + path.sep)) {
        throw new RpcError('invalid', `File is outside the project root: ${file}`);
    }
    return path.relative(projectRoot, abs).split(path.sep).join('/');
}
async function readDraftOrDisk(rel) {
    if (!projectRoot)
        throw new RpcError('no-project', 'No project is open.');
    const draft = drafts.get(rel);
    if (draft !== undefined)
        return draft;
    try {
        return await fs.readFile(path.join(projectRoot, rel), 'utf8');
    }
    catch (err) {
        if (err.code === 'ENOENT') {
            throw new RpcError('not-found', `File not found: ${rel}`);
        }
        throw err;
    }
}
async function scanComponents(absRoot) {
    const srcRoot = path.join(absRoot, 'src');
    const out = [];
    const walk = async (dir) => {
        let entries;
        try {
            entries = await fs.readdir(dir, { withFileTypes: true });
        }
        catch {
            return;
        }
        for (const entry of entries) {
            if (COMPONENT_SKIP.has(entry.name))
                continue;
            const full = path.join(dir, entry.name);
            if (entry.isDirectory()) {
                await walk(full);
            }
            else if (entry.isFile() && entry.name.endsWith('.svelte')) {
                const rel = path.relative(absRoot, full).split(path.sep).join('/');
                const dirRel = path.posix.dirname(rel);
                let category;
                if (dirRel.startsWith('src/lib/')) {
                    category = dirRel.slice('src/lib/'.length);
                }
                else if (dirRel !== 'src/lib' && dirRel.startsWith('src/')) {
                    category = dirRel.slice('src/'.length);
                }
                const item = {
                    name: path.basename(entry.name, '.svelte'),
                    file: rel
                };
                if (category) {
                    item.category = category;
                }
                out.push(item);
            }
        }
    };
    await walk(srcRoot);
    return out.sort((a, b) => (a.file < b.file ? -1 : a.file > b.file ? 1 : 0));
}
async function stopActiveDev() {
    const dev = activeDev;
    activeDev = null;
    if (!dev)
        return;
    try {
        await Promise.race([
            dev.stop(),
            new Promise((resolve) => setTimeout(resolve, 3500))
        ]);
    }
    catch {
        /* ignore */
    }
    if (dev.process.exitCode === null && !dev.process.killed) {
        try {
            dev.process.kill('SIGKILL');
        }
        catch {
            /* already gone */
        }
    }
}
async function invalidateDev(files) {
    if (!activeDev)
        return;
    try {
        const r = await fetch(`${activeDev.url}/__surface/invalidate`, {
            method: 'POST',
            headers: {
                'content-type': 'application/json',
                'x-surface-token': overlayToken
            },
            body: JSON.stringify({ files })
        });
        void r.body?.cancel();
    }
    catch (err) {
        console.warn('invalidate failed:', err instanceof Error ? err.message : String(err));
    }
}
function startOverlayServer() {
    return new Promise((resolve, reject) => {
        const srv = createServer((req, res) => {
            if (req.headers['x-surface-token'] !== overlayToken) {
                res.writeHead(403, { 'content-type': 'text/plain; charset=utf-8' });
                res.end('forbidden');
                return;
            }
            const url = new URL(req.url ?? '/', 'http://127.0.0.1');
            if (req.method !== 'GET' || url.pathname !== '/overlay') {
                res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
                res.end('not found');
                return;
            }
            const fileParam = url.searchParams.get('file');
            if (!fileParam || !projectRoot) {
                res.writeHead(204);
                res.end();
                return;
            }
            let rel;
            try {
                rel = normalizeRel(fileParam);
            }
            catch {
                res.writeHead(204);
                res.end();
                return;
            }
            const draft = drafts.get(rel);
            if (draft === undefined) {
                res.writeHead(204);
                res.end();
                return;
            }
            res.writeHead(200, {
                'content-type': 'text/plain; charset=utf-8',
                'cache-control': 'no-store'
            });
            res.end(draft);
        });
        srv.once('error', reject);
        srv.listen(0, '127.0.0.1', () => {
            overlayServer = srv;
            const addr = srv.address();
            if (!addr || typeof addr === 'string') {
                reject(new Error('Failed to bind overlay server'));
                return;
            }
            overlayPort = addr.port;
            resolve(addr.port);
        });
    });
}
const overlayReady = startOverlayServer();
function requireStr(params, key) {
    const val = params[key];
    if (typeof val !== 'string' || !val.trim()) {
        throw new RpcError('invalid', `Missing or invalid "${key}" parameter.`);
    }
    return val;
}
function requireNum(params, key) {
    const val = params[key];
    if (typeof val !== 'number' || !Number.isFinite(val)) {
        throw new RpcError('invalid', `Missing or invalid "${key}" parameter.`);
    }
    return val;
}
async function handleMethod(method, params) {
    switch (method) {
        case 'ping':
            return { ok: true };
        case 'project.open': {
            const rootArg = requireStr(params, 'root');
            const absRoot = path.resolve(rootArg);
            let st;
            try {
                st = await fs.stat(absRoot);
            }
            catch {
                throw new RpcError('not-found', `Project directory does not exist: ${absRoot}`);
            }
            if (!st.isDirectory()) {
                throw new RpcError('invalid', `Project path is not a directory: ${absRoot}`);
            }
            await stopActiveDev();
            drafts.clear();
            const activeFile = typeof params.activeFile === 'string' && params.activeFile.trim() ? params.activeFile.trim() : undefined;
            const info = resolveSvelteProject(absRoot, activeFile);
            projectRoot = info.root;
            const io = {
                read: async (file) => readDraftOrDisk(normalizeRel(file)),
                write: async (file, text) => {
                    drafts.set(normalizeRel(file), text);
                }
            };
            surface = new Surface(info.root, { io });
            const [pages, components] = await Promise.all([listPages(info.root), scanComponents(info.root)]);
            return {
                kind: info.kind,
                root: info.root,
                pages,
                components
            };
        }
        case 'dev.start': {
            if (!projectRoot)
                throw new RpcError('no-project', 'No project is open.');
            await overlayReady;
            const mode = params.mode === 'component' ? 'component' : 'page';
            // one server serves the app routes and the component harness: a switch of mode or target, or a second
            // caller (a live frame of the canvas), reuses the running server. `project.open` and `dev.stop` stop it.
            let dev = activeDev;
            if (!dev || dev.process.exitCode !== null || dev.process.signalCode !== null) {
                await stopActiveDev();
                const overlayUrl = `http://127.0.0.1:${overlayPort}/overlay`;
                const srcDir = path.join(projectRoot, 'src');
                const marks = {
                    overlay: { url: overlayUrl, token: overlayToken },
                    bridgeOptions: { always: true },
                    harness: { folder: existsSync(srcDir) ? srcDir : projectRoot }
                };
                dev = await startDevServer(projectRoot, {
                    marks,
                    onLog: (line) => sendJson({ method: 'dev.log', params: { line } })
                });
                activeDev = dev;
            }
            let url;
            if (mode === 'component') {
                const componentRel = typeof params.componentFile === 'string' && params.componentFile.trim() ? normalizeRel(params.componentFile) : null;
                url = `${dev.url}${HARNESS_URL}` + (componentRel ? `?file=${encodeURIComponent(componentRel)}` : '');
            }
            else {
                const rawRoute = typeof params.route === 'string' ? params.route.trim() : '';
                const route = rawRoute ? (rawRoute.startsWith('/') ? rawRoute : `/${rawRoute}`) : '/';
                url = `${dev.url}${route}`;
            }
            return { url, port: dev.port, mode };
        }
        case 'dev.stop': {
            await stopActiveDev();
            return { stopped: true };
        }
        case 'draft.sync': {
            const rel = normalizeRel(requireStr(params, 'file'));
            const content = params.content;
            if (typeof content !== 'string') {
                throw new RpcError('invalid', 'Missing or invalid "content" parameter.');
            }
            drafts.set(rel, content);
            await invalidateDev([rel]);
            return { ok: true, file: rel };
        }
        case 'draft.clear': {
            const rel = normalizeRel(requireStr(params, 'file'));
            drafts.delete(rel);
            await invalidateDev([rel]);
            return { ok: true, file: rel };
        }
        case 'inspect.at': {
            if (!projectRoot)
                throw new RpcError('no-project', 'No project is open.');
            const rel = normalizeRel(requireStr(params, 'file'));
            const line = requireNum(params, 'line');
            const col = requireNum(params, 'col');
            const source = await readDraftOrDisk(rel);
            const svelte = await loadSvelte(projectRoot);
            return inspectAt(source, svelte, { line, col });
        }
        case 'inspect.outline': {
            if (!projectRoot)
                throw new RpcError('no-project', 'No project is open.');
            const rel = normalizeRel(requireStr(params, 'file'));
            const source = await readDraftOrDisk(rel);
            const svelte = await loadSvelte(projectRoot);
            return outlineOf(source, svelte);
        }
        case 'inspect.props': {
            if (!projectRoot)
                throw new RpcError('no-project', 'No project is open.');
            const rel = normalizeRel(requireStr(params, 'file'));
            const source = await readDraftOrDisk(rel);
            const svelte = await loadSvelte(projectRoot);
            return listProps(source, svelte);
        }
        case 'edit.apply': {
            if (!projectRoot)
                throw new RpcError('no-project', 'No project is open.');
            const rel = normalizeRel(requireStr(params, 'file'));
            const line = requireNum(params, 'line');
            const col = requireNum(params, 'col');
            const edit = params.edit;
            if (!edit || typeof edit !== 'object') {
                throw new RpcError('invalid', 'Missing or invalid "edit" parameter.');
            }
            const source = await readDraftOrDisk(rel);
            const svelte = await loadSvelte(projectRoot);
            return applyEdit(source, svelte, { line, col }, edit);
        }
        default:
            throw new RpcError('method-not-found', `Unknown method: ${method}`);
    }
}
let requestChain = Promise.resolve();
async function processLine(line) {
    const trimmed = line.trim();
    if (!trimmed)
        return;
    let req;
    try {
        req = JSON.parse(trimmed);
    }
    catch (err) {
        sendJson({
            id: null,
            error: { code: 'parse-error', message: err instanceof Error ? err.message : String(err) }
        });
        return;
    }
    const id = req.id ?? null;
    if (typeof req.method !== 'string' || !req.method) {
        sendJson({ id, error: { code: 'invalid-request', message: 'Missing method.' } });
        return;
    }
    const params = req.params && typeof req.params === 'object' ? req.params : {};
    try {
        await overlayReady;
        const result = await handleMethod(req.method, params);
        if (req.id !== undefined) {
            sendJson({ id, result });
        }
    }
    catch (err) {
        if (err instanceof RpcError || err instanceof EditError) {
            sendJson({ id, error: { code: err.code, message: err.message } });
        }
        else {
            sendJson({
                id,
                error: { code: 'internal', message: err instanceof Error ? err.message : String(err) }
            });
        }
    }
}
async function shutdown(why, waitForDrain) {
    if (shuttingDown)
        return;
    shuttingDown = true;
    if (waitForDrain) {
        await Promise.race([requestChain, new Promise((resolve) => setTimeout(resolve, 5000))]);
    }
    console.info(`daemon shutting down (${why})`);
    await stopActiveDev();
    if (overlayServer) {
        const srv = overlayServer;
        overlayServer = null;
        try {
            srv.closeAllConnections?.();
            await new Promise((resolve) => srv.close(() => resolve()));
        }
        catch {
            /* ignore */
        }
    }
    process.exit(0);
}
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
    requestChain = requestChain.then(() => processLine(line));
});
rl.on('close', () => void shutdown('rl-close', true));
process.stdin.on('end', () => void shutdown('stdin-end', true));
process.stdin.on('close', () => void shutdown('stdin-close', true));
process.on('SIGTERM', () => void shutdown('SIGTERM', false));
process.on('SIGINT', () => void shutdown('SIGINT', false));
