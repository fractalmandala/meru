// Running a project on a copy of its dependencies kept outside it (Taksha installs them into its own folder, so the
// project is never written to). Shared by the dev server launcher, the Node hooks and the wrapper config.
import { createRequire } from 'node:module';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
/** a package import (`svelte`, `@sveltejs/kit/vite`), not a path, alias, subpath import, builtin or virtual id */
export function isBareImport(spec) {
    return !/^[./#$~\0]/.test(spec) && !spec.includes(':') && !path.isAbsolute(spec);
}
/** where `name` resolves from inside `dir`, or null when `dir` does not hold it (folders above it do not count) */
export function resolveInside(dir, name) {
    try {
        const found = createRequire(path.join(dir, 'package.json')).resolve(`${name}/package.json`);
        return found.startsWith(path.resolve(dir) + path.sep) ? found : null;
    }
    catch {
        return null;
    }
}
/** Absolute path of the compiled Node hooks module (`node --import` cannot load `.ts`). */
export function depsHooksEntry() {
    const here = path.dirname(fileURLToPath(import.meta.url));
    for (const c of [path.join(here, 'deps-hooks.js'), path.join(here, '..', '..', 'dist', 'engine', 'orchestrator', 'deps-hooks.js')]) {
        if (existsSync(c))
            return c;
    }
    throw new Error('The engine is not built: run `pnpm build` first.');
}
