// Loaded into the dev server process with `node --import` when the project runs on Taksha's own copy of its
// dependencies (TAKSHA_DEPS_DIR, see dev.ts `depsDir`): every bare import made outside that folder resolves from it
// first, then as usual. Covers what Node loads itself: the project's vite.config, svelte.config and their imports.
import module from 'node:module'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { isBareImport } from './deps.js'

const DEPS = process.env.TAKSHA_DEPS_DIR

type Resolved = { url: string }
type Next = (spec: string, ctx: { parentURL?: string }) => Resolved
type Hooks = { resolve(spec: string, ctx: { parentURL?: string }, next: Next): Resolved }

if (DEPS) {
  const depsUrl = pathToFileURL(DEPS + path.sep).href
  const anchor = pathToFileURL(path.join(DEPS, 'package.json')).href
  const register = (module as unknown as { registerHooks?: (hooks: Hooks) => void }).registerHooks
  // registerHooks covers both import and require (Node 22.15+); older Node runs on the project's own packages
  register?.({
    resolve(spec, ctx, next) {
      // Node's hook chain can carry a context changed by an earlier `next` call: keep the real importer
      const parentURL = ctx.parentURL
      if (isBareImport(spec) && !parentURL?.startsWith(depsUrl)) {
        try {
          const r = next(spec, { ...ctx, parentURL: anchor })
          // Node also searches the folders above Taksha's copy: only a package from the copy itself counts
          if (r.url.startsWith(depsUrl) || r.url.startsWith('node:')) return r
        } catch { /* not in Taksha's copy: resolve as usual */ }
      }
      return next(spec, { ...ctx, parentURL })
    }
  })
}
