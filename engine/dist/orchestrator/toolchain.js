import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { createRequire, isBuiltin } from 'node:module';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { isBareImport } from './deps.js';
/** Works from engine/, dist/engine/ and the packaged app; never consults the opened folder. */
export function toolchainRoot() {
    let dir = path.dirname(fileURLToPath(import.meta.url));
    for (;;) {
        const pkg = path.join(dir, 'package.json');
        if (existsSync(pkg) && ['taksha', 'taksha-runtime'].includes(JSON.parse(readFileSync(pkg, 'utf8')).name))
            return dir;
        const parent = path.dirname(dir);
        if (parent === dir)
            throw new Error('Cannot locate the Taksha toolchain.');
        dir = parent;
    }
}
export function toolchainResolve(spec) {
    return createRequire(path.join(toolchainRoot(), 'package.json')).resolve(spec);
}
export function isToolingImport(spec) {
    return /^(?:svelte|@sveltejs\/kit|@sveltejs\/vite-plugin-svelte|vite|sass|sass-embedded|less|stylus|svelte-preprocess)(?:\/|$)/.test(spec);
}
/** Find a user package without accidentally inheriting Taksha's unrelated dependencies. */
export function projectPackageDir(spec, importer, root) {
    const name = spec.startsWith('@') ? spec.split('/').slice(0, 2).join('/') : spec.split('/')[0];
    const app = toolchainRoot();
    let dir = path.dirname(importer.split('?')[0]);
    if (!path.isAbsolute(dir))
        dir = root;
    for (;;) {
        // Fixtures (and folders opened inside Taksha) must not inherit its node_modules.
        if (dir !== app) {
            const candidate = path.join(dir, 'node_modules', name);
            if (existsSync(candidate))
                return candidate;
        }
        const parent = path.dirname(dir);
        if (parent === dir || dir === app)
            return null;
        dir = parent;
    }
}
export function ownedImport(importer, workDir) {
    const app = toolchainRoot();
    return [workDir, path.join(app, 'node_modules'), path.join(app, 'dist/engine'), path.join(app, 'engine')]
        .some((dir) => importer.startsWith(dir + path.sep));
}
/** Runtime helper imported by the generated native Vite config. */
export async function createToolchainConfig(root, workDir, marksPlugin, harness, kitConfig, bridge = true) {
    const app = toolchainRoot();
    const { svelte, vitePreprocess } = await import('@sveltejs/vite-plugin-svelte');
    const anchor = path.join(app, 'package.json');
    const imports = {
        name: 'taksha:owned-toolchain',
        enforce: 'pre',
        async resolveId(source, importer, options) {
            if (!isBareImport(source) || isBuiltin(source))
                return null;
            if (isToolingImport(source)) {
                // Keep Vite's browser/SSR export conditions, but anchor every Svelte subpath
                // to the same app installation (including imports made by user dependencies).
                return this.resolve(source, anchor, { ...options, skipSelf: true });
            }
            if (importer && ownedImport(importer, workDir))
                return null;
            const from = importer ?? path.join(root, '__taksha_entry.js');
            const pkg = projectPackageDir(source, from, root);
            if (!pkg)
                this.error(`Cannot resolve "${source}" from the opened folder. This import is not supplied by Taksha.`);
            const resolved = await this.resolve(source, from, { ...options, skipSelf: true });
            if (!resolved)
                this.error(`Cannot resolve "${source}" from ${from}.`);
            return resolved;
        },
        async transform(code, id) {
            // A raw routes folder has no package manifest for surfaceMarks' Kit detection.
            // Kit does not run transformIndexHtml, so ensure its page/layout entries load the bridge.
            if (kitConfig && bridge && /(?:^|\/)(?:\+page|\+layout|\+error)\.svelte$/.test(id) && !code.includes('virtual:surface-bridge')) {
                const { loadSvelte, parseSvelte } = await import('../svelte/ast.js');
                const doc = parseSvelte(code, await loadSvelte(root), id);
                const script = doc.module ?? doc.instance;
                const statement = "\nimport 'virtual:surface-bridge';\n";
                const at = script ? code.indexOf('>', script.start) + 1 : 0;
                return { code: script ? code.slice(0, at) + statement + code.slice(at) : `<script>${statement}</script>\n${code}`, map: null };
            }
            return null;
        },
        configResolved(config) {
            // Plugins add optimizeDeps.include themselves. No eager scan/prebundle: one
            // broken component must not poison startup or introduce a second Svelte runtime.
            config.optimizeDeps.noDiscovery = true;
            config.optimizeDeps.include = [];
            // vite-plugin-svelte normally dedupes against Vite's project root. Here
            // that root is user content, not the installation owning the runtime.
            config.resolve.dedupe = [];
            for (const environment of Object.values(config.environments)) {
                environment.resolve.dedupe = [];
                environment.optimizeDeps.noDiscovery = true;
                environment.optimizeDeps.include = [];
            }
        }
    };
    const preprocess = vitePreprocess();
    const framework = kitConfig
        ? await (await import('@sveltejs/kit/vite')).sveltekit({ ...kitConfig, preprocess, prebundleSvelteLibraries: false })
        : svelte({ configFile: false, preprocess, prebundleSvelteLibraries: false });
    return {
        root: kitConfig ? workDir : root,
        envDir: workDir,
        cacheDir: path.join(workDir, '.vite'),
        publicDir: path.join(root, existsSync(path.join(root, 'static')) ? 'static' : 'public'),
        plugins: [marksPlugin, imports, framework],
        resolve: { alias: { $lib: path.join(root, 'src/lib') } },
        css: { postcss: {}, preprocessorMaxWorkers: 0 },
        optimizeDeps: { noDiscovery: true, include: [], exclude: ['svelte'] },
        // Transform user dependencies through the same resolver in SSR as in the browser.
        ssr: { noExternal: true },
        server: {
            hmr: harness ? { overlay: false } : undefined,
            fs: { allow: [root, workDir, app, realpathSync(path.dirname(toolchainResolve('svelte/package.json')))] }
        }
    };
}
export function toolchainEntry() {
    const here = path.dirname(fileURLToPath(import.meta.url));
    for (const file of [path.join(here, 'toolchain.js'), path.join(toolchainRoot(), 'dist/engine/orchestrator/toolchain.js')]) {
        if (existsSync(file))
            return file;
    }
    throw new Error('The engine is not built: run `pnpm build` first.');
}
export function toolchainModuleUrl(spec) {
    return pathToFileURL(toolchainResolve(spec)).href;
}
