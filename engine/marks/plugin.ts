/**
 * The Vite plugin. Placed FIRST (enforce: 'pre') so it reads each `.svelte`
 * file before Svelte's own plugin compiles it, using the project's own
 * `svelte/compiler`. Also loads the in-iframe bridge:
 *  - Vite + Svelte: a <script> injected through `transformIndexHtml`;
 *  - SvelteKit (which does not support `transformIndexHtml`): a side-effect import of
 *    a virtual module, written into the entry components (`+layout/+page/+error.svelte`, `App.svelte`).
 */
import path from 'node:path'
import { readFileSync } from 'node:fs'
import type { Plugin } from 'vite'
import { loadSvelte, type SvelteCompiler } from '../svelte/ast.js'
import { markSvelteSource, type MarkOptions } from './transform.js'
import { bridgeSource } from '../bridge/source.js'
import { CHECK_URL, HARNESS_ENTRY, HARNESS_URL, findGlobalStyles, harnessEntry, harnessHtml, loadConfig, type HarnessOptions } from '../harness/index.js'

export interface SurfaceMarksOptions extends Omit<MarkOptions, 'bridgeImport'> {
  /** project root; defaults to Vite's resolved root */
  root?: string
  /** a token set as the x-taksha-probe header on every response: the starter accepts only the server it started */
  probe?: string
  /** load the bridge into the page; default true */
  bridge?: boolean
  /** bridge options (frame id etc.) */
  bridgeOptions?: { frame?: string; always?: boolean; root?: string }
  /** include files under node_modules (libraries); default false */
  includeNodeModules?: boolean
  /**
   * Draft overlay: a host keeps unsaved file contents in memory and serves them at
   * `GET <url>?file=<project-relative path>` with `x-surface-token: <token>` header
   * (200 = draft text, 204 = none). The plugin loads drafts instead of disk, and
   * `POST /__surface/invalidate` on the dev server ({ files: [rel] }, with the
   * `x-surface-token` header) invalidates the module graph and triggers HMR.
   */
  overlay?: { url: string; token: string }
  /** serve the component harness (`/__taksha/harness`) for the `.svelte` files of this folder; see harness/index.ts */
  harness?: HarnessOptions
}

export const BRIDGE_URL = '/@surface/bridge.js'
export const BRIDGE_VIRTUAL = 'virtual:surface-bridge'
const RESOLVED_VIRTUAL = '\0' + BRIDGE_VIRTUAL
const ENTRY_RE = /(?:^|\/)(?:\+layout|\+page|\+error|App)\.svelte$/

function hasKit(root: string): boolean {
  try {
    const pkg = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'))
    return '@sveltejs/kit' in { ...pkg.dependencies, ...pkg.devDependencies }
  } catch {
    return false
  }
}

export function surfaceMarks(options: SurfaceMarksOptions = {}): Plugin {
  let root = options.root ?? process.cwd()
  let svelte: Promise<SvelteCompiler> | null = null
  const withBridge = options.bridge !== false
  const kit = hasKit(root)
  const cfg = JSON.stringify({ always: true, ...options.bridgeOptions })
  const overlay = options.overlay

  let plugins: readonly Plugin[] = []
  /** the harness entry's module id: a path inside the project that never exists on disk */
  const harnessId = (): string => path.join(root, HARNESS_ENTRY)
  /**
   * The project's own `compilerOptions.runes` for this file, as vite-plugin-svelte resolved it (svelte.config.js or
   * inline `sveltekit({ compilerOptions })`; it may be a function of the filename). `undefined` = not forced: the
   * transform then decides per file. Without this, a rune-free component in a project that forces runes mode gets
   * legacy `$$props` receivers, which the compiler rejects.
   */
  function projectRunes(file: string): boolean | undefined {
    const api = plugins.find((p) => (p as { api?: { options?: unknown } }).api?.options) as { api: { options: { compilerOptions?: { runes?: unknown } } } } | undefined
    const runes = api?.api.options.compilerOptions?.runes
    const value = typeof runes === 'function' ? runes({ filename: file }) : runes
    return typeof value === 'boolean' ? value : undefined
  }
  /** project-relative path of a module id we may have a draft for (skips Svelte virtual sub-modules, ?url, node_modules) */
  function parseOverlayId(id: string): { rel: string; raw: boolean } | null {
    if (!overlay || id.startsWith('\0')) return null
    const qIdx = id.indexOf('?')
    const file = qIdx >= 0 ? id.slice(0, qIdx) : id
    const query = qIdx >= 0 ? id.slice(qIdx + 1) : ''
    if (query) {
      if (/(^|&)svelte(&|$)/.test(query) || /(^|&)type=(style|script)(&|$)/.test(query) || /(^|&)url(&|$)/.test(query)) {
        return null
      }
    }
    const abs = path.resolve(file)
    if (!abs.startsWith(root + path.sep)) return null
    const rel = path.relative(root, abs).split(path.sep).join('/')
    if (rel.startsWith('node_modules/') || rel.includes('/node_modules/') || rel.startsWith('.svelte-kit/')) return null
    return { rel, raw: /(^|&)raw(&|$)/.test(query) }
  }
  function overlayRel(id: string): string | null {
    return parseOverlayId(id)?.rel ?? null
  }
  async function fetchDraft(rel: string): Promise<string | null> {
    try {
      const r = await fetch(`${overlay!.url}?file=${encodeURIComponent(rel)}`, {
        headers: { 'x-surface-token': overlay!.token }
      })
      if (r.status !== 200) {
        void r.body?.cancel()
        return null
      }
      return await r.text()
    } catch {
      return null
    }
  }

  const plugin: Plugin = {
    name: 'surface-marks',
    enforce: 'pre',
    configResolved(config) {
      if (!options.root) root = config.root
      plugins = config.plugins
    },
    resolveId(id) {
      if (id === BRIDGE_VIRTUAL || id === BRIDGE_URL) return RESOLVED_VIRTUAL
      if (options.harness && (id === '/' + HARNESS_ENTRY || id === harnessId())) return harnessId()
      return null
    },
    async load(id) {
      if (id === RESOLVED_VIRTUAL) {
        // the module guards on `window`/`document`, so importing it during SSR is a no-op
        return `${bridgeSource()}\ninstallBridgeOnce(${cfg})\n`
      }
      if (options.harness && id === harnessId()) {
        svelte ??= loadSvelte(root)
        const compiler = await svelte
        const config = await loadConfig(root)
        // a library's confirmed styles (absolute paths, used as they are) win over the guessed ones
        const styles = options.harness.styles ?? config.styles ?? findGlobalStyles(root, compiler)
        return harnessEntry(root, options.harness, styles, config, Number(String(compiler.VERSION).split('.')[0]))
      }
      const parsed = parseOverlayId(id)
      if (!parsed) return null
      const draft = await fetchDraft(parsed.rel)
      if (draft === null) return null
      return parsed.raw ? `export default ${JSON.stringify(draft)}` : draft
    },
    async handleHotUpdate(ctx) {
      // Svelte's HMR re-reads the changed file through `ctx.read()`, which reads the disk: point it at the draft
      const rel = overlayRel(ctx.file)
      const draft = rel ? await fetchDraft(rel) : null
      if (draft !== null) ctx.read = async () => draft
      return undefined
    },
    configureServer(server) {
      // SvelteKit's dev middleware writes responses itself and bypasses Vite's server.headers: set the probe on every
      // response at the middleware layer instead, so the starter can tell this server from one squatting on the port
      if (options.probe) {
        const probe = options.probe
        server.middlewares.use((req, res, next) => { res.setHeader('x-taksha-probe', probe); next() })
      }
      if (options.harness) {
        // the real error for one module (a style, the wrapper, a component): resolve it as the harness entry would,
        // then run Vite's transform pipeline (Sass/PostCSS, the Svelte compiler, import analysis) and report what throws
        server.middlewares.use(async (req, res, next) => {
          if (req.method !== 'GET' || req.url?.split('?')[0] !== CHECK_URL) return next()
          const spec = new URL(req.url, 'http://x').searchParams.get('spec') ?? ''
          let result: Record<string, unknown>
          try {
            const resolved = await server.pluginContainer.resolveId(spec, harnessId())
            if (!resolved) throw Object.assign(new Error(`Cannot resolve "${spec}" from the project root.`), { plugin: 'resolve' })
            const id = resolved.id
            const url = id.startsWith(root + path.sep) ? '/' + path.relative(root, id).split(path.sep).join('/') : id.startsWith('/') ? '/@fs' + id : id
            await server.transformRequest(url)
            result = { ok: true }
          } catch (e) {
            const err = e as { message?: string; loc?: { file?: string; line?: number; column?: number }; id?: string; frame?: string; plugin?: string }
            result = {
              ok: false,
              message: String(err.message ?? e),
              file: err.loc?.file ?? err.id ?? null,
              line: err.loc?.line ?? null,
              column: err.loc?.column ?? null,
              frame: err.frame ?? null,
              plugin: err.plugin ?? null
            }
          }
          res.setHeader('content-type', 'application/json')
          res.setHeader('cache-control', 'no-store')
          res.end(JSON.stringify(result))
        })
        server.middlewares.use(async (req, res, next) => {
          if (req.method !== 'GET' || req.url?.split('?')[0] !== HARNESS_URL) return next()
          try {
            const html = await server.transformIndexHtml(req.url, harnessHtml(root))
            res.setHeader('content-type', 'text/html; charset=utf-8')
            res.setHeader('cache-control', 'no-store')
            res.end(html)
          } catch (e) {
            next(e)
          }
        })
      }
      if (overlay) {
        const isLoopback = (addr: string | undefined): boolean =>
          !addr || addr === '127.0.0.1' || addr === '::1' || addr === '::ffff:127.0.0.1'
        server.middlewares.use((req, res, next) => {
          const pathname = req.url?.split('?')[0]
          if (req.method !== 'POST' || (pathname !== '/__surface/invalidate' && pathname !== '/__surface/overlay-changed')) {
            return next()
          }
          if (!isLoopback(req.socket.remoteAddress) || req.headers['x-surface-token'] !== overlay.token) {
            res.statusCode = 403
            res.end('forbidden')
            return
          }
          let body = ''
          req.on('data', (c) => (body += c))
          req.on('end', () => {
            try {
              const parsed = JSON.parse(body || '{}') as { files?: string[]; file?: string }
              const list = Array.isArray(parsed.files) ? parsed.files : parsed.file ? [parsed.file] : []
              for (const rel of list) {
                const absPath = path.resolve(root, rel)
                if (absPath !== root && !absPath.startsWith(root + path.sep)) continue
                const mods = server.moduleGraph.getModulesByFile(absPath)
                if (mods && mods.size > 0) {
                  for (const mod of mods) server.moduleGraph.invalidateModule(mod)
                  server.watcher.emit('change', absPath)
                } else {
                  server.watcher.emit('change', absPath)
                  server.ws.send({ type: 'full-reload' })
                }
              }
              res.statusCode = 200
              res.end('ok')
            } catch {
              res.statusCode = 400
              res.end('bad request')
            }
          })
        })
      }
      if (!withBridge) return
      server.middlewares.use((req, res, next) => {
        if (req.url?.split('?')[0] !== BRIDGE_URL) return next()
        res.setHeader('content-type', 'text/javascript')
        res.setHeader('cache-control', 'no-store')
        res.end(bridgeSource())
      })
    },
    async transform(code, id) {
      const [file, query] = id.split('?')
      if (!file || !file.endsWith('.svelte')) return null
      if (query && /(^|&)type=(style|script)/.test(query)) return null
      if (!options.includeNodeModules && file.includes('/node_modules/')) return null
      svelte ??= loadSvelte(root)
      const compiler = await svelte
      const rel = path.relative(root, file).split(path.sep).join('/')
      try {
        const result = markSvelteSource(code, rel, compiler, {
          ...options,
          runes: options.runes ?? projectRunes(file),
          bridgeImport: withBridge && kit && ENTRY_RE.test(rel) ? BRIDGE_VIRTUAL : undefined
        })
        if (!result) return null
        return { code: result.code, map: result.map as any }
      } catch (e) {
        this.warn(`surface: could not mark ${rel}: ${e instanceof Error ? e.message : String(e)}`)
        return null
      }
    }
  }
  if (withBridge && !kit) {
    plugin.transformIndexHtml = () => [
      { tag: 'script', attrs: { type: 'module', src: BRIDGE_URL, 'data-surface-bridge': cfg }, injectTo: 'head-prepend' as const }
    ]
  }
  return plugin
}

/** Convenience for tests/CLI: read a file from disk and mark it. */
export async function markFile(root: string, rel: string, options: MarkOptions = {}): Promise<string | null> {
  const svelte = await loadSvelte(root)
  const src = readFileSync(path.join(root, rel), 'utf8')
  return markSvelteSource(src, rel, svelte, options)?.code ?? null
}

export default surfaceMarks
