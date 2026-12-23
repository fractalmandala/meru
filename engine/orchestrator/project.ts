import { promises as fs, existsSync, readdirSync, readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import path from 'node:path'

export type ProjectKind = 'sveltekit' | 'vite-svelte' | 'unknown'

export interface ProjectInfo {
  root: string
  name: string
  kind: ProjectKind
  /** matches FrameworkId in `@shared/types` */
  frameworkId: 'sveltekit' | 'svelte-vite' | null
  staticDir: 'static' | 'public'
  routesDir: string | null
  hasTailwind: boolean
  versions: { svelte?: string; kit?: string; vite?: string }
  devScript?: string
}

function readJson(file: string): any | null {
  try {
    return JSON.parse(readFileSync(file, 'utf8'))
  } catch {
    return null
  }
}

function installedVersion(root: string, pkg: string): string | undefined {
  try {
    const req = createRequire(path.join(root, 'package.json'))
    return readJson(req.resolve(`${pkg}/package.json`))?.version
  } catch {
    return undefined
  }
}

/** `@sveltejs/kit` → SvelteKit; else `vite` + `svelte` → Vite + Svelte. Both run through the same Vite path. */
export function detectProject(root: string): ProjectInfo {
  root = path.resolve(root)
  const pkg = readJson(path.join(root, 'package.json')) ?? {}
  const deps: Record<string, string> = { ...pkg.dependencies, ...pkg.devDependencies }
  const has = (n: string): boolean => n in deps
  const kind: ProjectKind = has('@sveltejs/kit') ? 'sveltekit' : has('vite') && has('svelte') ? 'vite-svelte' : 'unknown'
  const routes = path.join(root, 'src', 'routes')
  return {
    root,
    name: pkg.name ?? path.basename(root),
    kind,
    frameworkId: kind === 'sveltekit' ? 'sveltekit' : kind === 'vite-svelte' ? 'svelte-vite' : null,
    staticDir: kind === 'sveltekit' ? 'static' : 'public',
    routesDir: kind === 'sveltekit' && existsSync(routes) ? routes : null,
    hasTailwind: has('tailwindcss') || has('@tailwindcss/vite'),
    versions: { svelte: installedVersion(root, 'svelte'), kit: installedVersion(root, '@sveltejs/kit'), vite: installedVersion(root, 'vite') },
    devScript: pkg.scripts?.dev
  }
}

const SKIP_DIRS = new Set([
  'node_modules',
  '.git',
  '.build',
  'build',
  'dist',
  'target',
  '.svelte-kit',
  'vendor',
  'verify-evidence',
  '.verify',
  'coverage'
])

const NON_UI_DIRS = new Set([
  'Sources',
  'Resources',
  'Tests',
  'scripts',
  'docs',
  'native',
  'bridge-schema'
])

const CONTAINER_DIRS = new Set([
  'apps',
  'packages',
  'clients',
  'frontend',
  'web',
  'ui',
  'workspaces'
])

const PRIORITY_UI_DIRS = ['ui', 'web', 'frontend', 'client', 'app', 'renderer', 'svelte']

function isWithinRoot(absRoot: string, target: string): boolean {
  const prefix = absRoot.endsWith(path.sep) ? absRoot : absRoot + path.sep
  return target === absRoot || target.startsWith(prefix)
}

function hasSkippedSegment(absRoot: string, target: string): boolean {
  const rel = path.relative(absRoot, target)
  if (!rel) return false
  return rel.split(path.sep).filter(Boolean).some((seg) => SKIP_DIRS.has(seg))
}

function uiPriorityRank(dirName: string): number {
  const idx = PRIORITY_UI_DIRS.indexOf(dirName)
  return idx >= 0 ? idx : PRIORITY_UI_DIRS.length
}

/**
 * Resolve a Svelte/SvelteKit/Vite project from `root`, checking `root` itself,
 * then walking upward from `preferredFile` (if strictly inside `root` without skipped segments),
 * then scanning depth-1 UI directories and depth-2 monorepo container subdirectories.
 */
export function resolveSvelteProject(root: string, preferredFile?: string): ProjectInfo {
  const absRoot = path.resolve(root)
  const rootInfo = detectProject(absRoot)
  if (rootInfo.kind !== 'unknown') return rootInfo

  const trimmedPreferred = typeof preferredFile === 'string' ? preferredFile.trim() : ''
  if (trimmedPreferred) {
    const absFile = path.resolve(absRoot, trimmedPreferred)
    if (isWithinRoot(absRoot, absFile) && !hasSkippedSegment(absRoot, absFile)) {
      let dir = absFile === absRoot ? absRoot : path.dirname(absFile)
      while (isWithinRoot(absRoot, dir)) {
        if (!hasSkippedSegment(absRoot, dir)) {
          const info = detectProject(dir)
          if (info.kind !== 'unknown') return info
        }
        if (dir === absRoot) break
        const up = path.dirname(dir)
        if (up === dir) break
        dir = up
      }
    }
  }

  const candidates: Array<{ dir: string; depth: number; rank: number; rel: string }> = []
  const shouldVisit = (name: string): boolean => !name.startsWith('.') && !SKIP_DIRS.has(name) && !NON_UI_DIRS.has(name)

  let depth1: import('node:fs').Dirent[] = []
  try {
    depth1 = readdirSync(absRoot, { withFileTypes: true })
  } catch {
    return rootInfo
  }

  for (const entry of depth1) {
    if (!entry.isDirectory() || !shouldVisit(entry.name)) continue
    const dir1 = path.join(absRoot, entry.name)
    candidates.push({
      dir: dir1,
      depth: 1,
      rank: uiPriorityRank(entry.name),
      rel: entry.name
    })
    if (CONTAINER_DIRS.has(entry.name)) {
      let depth2: import('node:fs').Dirent[] = []
      try {
        depth2 = readdirSync(dir1, { withFileTypes: true })
      } catch {
        continue
      }
      for (const sub of depth2) {
        if (!sub.isDirectory() || !shouldVisit(sub.name)) continue
        const dir2 = path.join(dir1, sub.name)
        candidates.push({
          dir: dir2,
          depth: 2,
          rank: uiPriorityRank(sub.name),
          rel: `${entry.name}/${sub.name}`
        })
      }
    }
  }

  candidates.sort((a, b) => a.rank - b.rank || a.depth - b.depth || (a.rel < b.rel ? -1 : a.rel > b.rel ? 1 : 0))

  for (const candidate of candidates) {
    const info = detectProject(candidate.dir)
    if (info.kind !== 'unknown') return info
  }

  return rootInfo
}

export interface PageEntry {
  /** address, e.g. `/about`, `/blog/[slug]` */
  route: string
  /** project-relative `+page.svelte` (null when the page is `+page.ts/.js/.md` only) */
  file: string | null
  dynamic: boolean
}

const PAGE_FILES = ['+page.svelte', '+page.ts', '+page.js', '+page.md']

/** Every `src/routes/**` folder holding a +page. `(group)` folders add nothing to the address. */
export async function listPages(root: string): Promise<PageEntry[]> {
  const absRoot = path.resolve(root)
  const routes = path.join(absRoot, 'src', 'routes')
  const out: PageEntry[] = []
  const walk = async (dir: string, segs: string[]): Promise<void> => {
    let entries: import('node:fs').Dirent[]
    try {
      entries = await fs.readdir(dir, { withFileTypes: true })
    } catch {
      return
    }
    const names = new Set(entries.filter((e) => e.isFile()).map((e) => e.name))
    if (PAGE_FILES.some((f) => names.has(f))) {
      const rel = path.relative(routes, dir).split(path.sep).filter(Boolean)
      out.push({
        route: '/' + segs.join('/'),
        file: names.has('+page.svelte') ? path.posix.join('src/routes', ...rel, '+page.svelte') : null,
        dynamic: segs.some((s) => s.startsWith('['))
      })
    }
    for (const e of entries.filter((x) => x.isDirectory()).sort((a, b) => a.name.localeCompare(b.name))) {
      const grouped = /^\(.*\)$/.test(e.name)
      await walk(path.join(dir, e.name), grouped ? segs : [...segs, e.name])
    }
  }
  await walk(routes, [])
  if (out.length === 0 && detectProject(absRoot).kind === 'vite-svelte') {
    return [
      {
        route: '/',
        file: existsSync(path.join(absRoot, 'src', 'App.svelte')) ? 'src/App.svelte' : null,
        dynamic: false
      }
    ]
  }
  return out.sort((a, b) => a.route.localeCompare(b.route))
}

export interface ScaffoldOptions {
  title?: string
  /** write Tailwind classes; default: detected */
  tailwind?: boolean
}

/** Make `src/routes/<route>/+page.svelte`. Refuses to overwrite. Returns the project-relative path. */
export async function scaffoldPage(root: string, route: string, options: ScaffoldOptions = {}): Promise<string> {
  const info = detectProject(root)
  if (info.kind !== 'sveltekit') throw new Error('New pages are only offered in SvelteKit projects.')
  const clean = route.replace(/^\/+|\/+$/g, '')
  if (clean.split('/').some((s) => s === '..' || s === '.' || (s !== '' && !/^[\w()[\].=~@-]+$/.test(s))))
    throw new Error(`"${route}" is not a valid page path.`)
  const rel = path.posix.join('src/routes', clean, '+page.svelte')
  const abs = path.join(info.root, rel)
  if (existsSync(abs)) throw new Error(`${rel} already exists.`)
  const last = clean.split('/').filter((s) => s && !/^\(.*\)$/.test(s)).pop() ?? 'Home'
  const title = options.title ?? (last.replace(/[-_[\]]/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase()).trim() || 'Home')
  const tw = options.tailwind ?? info.hasTailwind
  const body = tw
    ? `<main class="mx-auto max-w-3xl px-6 py-24">\n  <h1 class="text-4xl font-semibold">${title}</h1>\n  <p class="mt-4">A new page, made in Surface.</p>\n</main>\n`
    : `<main>\n  <h1>${title}</h1>\n  <p>A new page, made in Surface.</p>\n</main>\n`
  await fs.mkdir(path.dirname(abs), { recursive: true })
  await fs.writeFile(abs, body, { flag: 'wx' })
  return rel
}

/** The project a folder of components belongs to: the nearest folder at or above it whose package.json has
 *  SvelteKit, or Vite + Svelte. Its own `vite dev` compiles those components (aliases, deps, global styles). */
export function findOwningProject(folder: string): ProjectInfo | null {
  let dir = path.resolve(folder)
  for (;;) {
    if (existsSync(path.join(dir, 'package.json'))) {
      const info = detectProject(dir)
      if (info.kind !== 'unknown') return info
    }
    const up = path.dirname(dir)
    if (up === dir) return null
    dir = up
  }
}
