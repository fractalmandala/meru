import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { createRequire } from 'node:module'
import path from 'node:path'
import readline from 'node:readline'
import { fileURLToPath } from 'node:url'

function loadPlaywright() {
  const candidates = [
    import.meta.url,
    '/Users/amrit/fractaldesign/apps/codesigui/package.json',
    '/Users/amrit/fractaldesign/packages/reelo/package.json',
    '/Users/amrit/fractaldesign/apps/temples-explorer/package.json',
    '/Users/amrit/fractaldesign/packages/grokbotmade/package.json'
  ]
  for (const base of candidates) {
    try {
      return createRequire(base)('playwright')
    } catch {
      /* try next */
    }
  }
  throw new Error('Could not resolve playwright from any known local workspace.')
}
const { chromium } = loadPlaywright()

const CHROMIUM_EXECUTABLE =
  '/Users/amrit/Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell'
const ENGINE_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const FRACTA_WORKSPACE = '/Users/amrit/fractaldesign/apps/fracta'
const FRACTA_UI_ROOT = path.join(FRACTA_WORKSPACE, 'ui')
const YUJ_WORKSPACE = '/Users/amrit/fractaldesign/apps/yuj'
const YUJ_UI_ROOT = path.join(YUJ_WORKSPACE, 'ui')
const APPS_WORKSPACE = '/Users/amrit/fractaldesign/apps'
const APP_FILE = 'src/App.svelte'
const STATUS_FILE = 'src/lib/components/Status.svelte'
const TITLEBAR_FILE = 'src/lib/components/TitlebarApp.svelte'

function createDaemonClient() {
  const child = spawn(process.execPath, ['dist/daemon.js'], {
    cwd: ENGINE_DIR,
    stdio: ['pipe', 'pipe', 'pipe']
  })

  const pending = new Map()
  const stderrLines = []
  let nextId = 1

  const rl = readline.createInterface({ input: child.stdout, crlfDelay: Infinity })
  rl.on('line', (line) => {
    const trimmed = line.trim()
    if (!trimmed) return
    let msg
    try {
      msg = JSON.parse(trimmed)
    } catch {
      return
    }
    if (msg.id !== undefined && msg.id !== null && pending.has(msg.id)) {
      const entry = pending.get(msg.id)
      pending.delete(msg.id)
      clearTimeout(entry.timer)
      if (msg.error) {
        entry.reject(new Error(`RPC ${entry.method} failed [${msg.error.code}]: ${msg.error.message}`))
      } else {
        entry.resolve(msg.result)
      }
    }
  })

  const stderrRl = readline.createInterface({ input: child.stderr, crlfDelay: Infinity })
  stderrRl.on('line', (line) => {
    stderrLines.push(line)
    if (stderrLines.length > 50) stderrLines.shift()
  })

  child.on('exit', (code, signal) => {
    for (const [id, entry] of pending) {
      pending.delete(id)
      clearTimeout(entry.timer)
      entry.reject(
        new Error(
          `Daemon exited (code=${code}, signal=${signal}) while awaiting ${entry.method}. Recent stderr:\n${stderrLines.join('\n')}`
        )
      )
    }
  })

  function rpc(method, params = {}, timeoutMs = 30000) {
    if (child.exitCode !== null) {
      return Promise.reject(new Error(`Daemon already exited with code ${child.exitCode}`))
    }
    const id = nextId++
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id)
        reject(new Error(`RPC timeout after ${timeoutMs}ms: ${method}`))
      }, timeoutMs)
      pending.set(id, { resolve, reject, timer, method })
      child.stdin.write(JSON.stringify({ id, method, params }) + '\n')
    })
  }

  async function close() {
    rl.close()
    stderrRl.close()
    if (child.exitCode === null && !child.killed) {
      try {
        child.stdin.end()
      } catch {
        /* ignore */
      }
      await new Promise((resolve) => {
        const timer = setTimeout(() => {
          if (child.exitCode === null && !child.killed) {
            try {
              child.kill('SIGKILL')
            } catch {
              /* ignore */
            }
          }
          resolve()
        }, 3000)
        child.once('exit', () => {
          clearTimeout(timer)
          resolve()
        })
      })
    }
  }

  return { pid: child.pid, rpc, close, stderrLines }
}

function listChildPids(parentPid) {
  if (!parentPid) return []
  try {
    const out = execFileSync('pgrep', ['-P', String(parentPid)], { encoding: 'utf8' })
    return out
      .split(/\s+/)
      .map((s) => Number(s.trim()))
      .filter((n) => Number.isInteger(n) && n > 0)
  } catch {
    return []
  }
}

function isPidAlive(pid) {
  if (!pid) return false
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

async function main() {
  const daemon = createDaemonClient()
  let browser = null
  const observedChildPids = new Set()

  const results = []
  async function runStep(name, fn) {
    try {
      await fn()
      console.log(`PASS: ${name}`)
      results.push({ name, ok: true })
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      console.error(`FAIL: ${name}\n  ${msg}`)
      results.push({ name, ok: false, error: msg })
    }
  }

  try {
    browser = await chromium.launch({
      headless: true,
      executablePath: CHROMIUM_EXECUTABLE
    })
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } })

    await context.addInitScript(() => {
      window.__meruMessages = []
      window.webkit = {
        messageHandlers: {
          meruSurface: {
            postMessage(raw) {
              const parsed = typeof raw === 'string' ? JSON.parse(raw) : raw
              window.__meruMessages.push(parsed)
              window.__onMeruMessage?.(parsed)
            }
          }
        }
      }
    })

    const page = await context.newPage()
    const pageErrors = []
    page.on('pageerror', (err) => {
      pageErrors.push(err instanceof Error ? err.message : String(err))
    })

    const messages = []
    const waiters = new Set()

    await page.exposeFunction('__onMeruMessage', (msg) => {
      const idx = messages.length
      messages.push(msg)
      for (const w of Array.from(waiters)) {
        if (idx >= w.fromIndex && w.predicate(msg)) {
          waiters.delete(w)
          clearTimeout(w.timer)
          w.resolve(msg)
        }
      }
    })

    function waitForMessage(predicate, timeoutMs = 15000, fromIndex = 0, label = 'bridge message') {
      for (let i = fromIndex; i < messages.length; i++) {
        if (predicate(messages[i])) return Promise.resolve(messages[i])
      }
      return new Promise((resolve, reject) => {
        const entry = {
          predicate,
          fromIndex,
          resolve,
          reject,
          timer: setTimeout(() => {
            waiters.delete(entry)
            const seen = messages.slice(fromIndex).map((m) => m.t)
            reject(new Error(`Timed out after ${timeoutMs}ms waiting for ${label}. Seen message types since cursor: ${JSON.stringify(seen)}`))
          }, timeoutMs)
        }
        waiters.add(entry)
      })
    }

    // Step 1 — Opening parent fracta workspace auto-discovers fracta/ui
    await runStep('Step 1 — Nested project.open on fracta workspace discovers fracta/ui + pages + components', async () => {
      const info = await daemon.rpc('project.open', { root: FRACTA_WORKSPACE })
      assert.equal(info.kind, 'vite-svelte', `Expected kind=vite-svelte, got ${info.kind}`)
      assert.equal(info.root, FRACTA_UI_ROOT, `Expected root=${FRACTA_UI_ROOT}, got ${info.root}`)
      assert.ok(Array.isArray(info.pages), 'Expected pages array')
      assert.ok(
        info.pages.some((p) => p.route === '/' && p.file === APP_FILE),
        `Expected pages to contain { route: '/', file: '${APP_FILE}' }, got ${JSON.stringify(info.pages)}`
      )
      const files = new Set((info.components ?? []).map((c) => c.file))
      assert.ok(files.has(APP_FILE), `Expected components to include ${APP_FILE}`)
      assert.ok(files.has(STATUS_FILE), `Expected components to include ${STATUS_FILE}`)
      assert.ok(files.has(TITLEBAR_FILE), `Expected components to include ${TITLEBAR_FILE}`)
    })

    // Step 2 — BF-003: activeFile inside node_modules never hijacks project resolution
    await runStep('Step 2 — BF-003: activeFile inside node_modules still resolves fracta/ui', async () => {
      const info = await daemon.rpc('project.open', {
        root: FRACTA_WORKSPACE,
        activeFile: path.join(FRACTA_UI_ROOT, 'node_modules/@fractaldesign/fractalsvelte-ui/Button.svelte')
      })
      assert.equal(info.kind, 'vite-svelte')
      assert.equal(info.root, FRACTA_UI_ROOT)
    })

    // Step 3 — Opening yuj workspace (no root package.json, Vite 8 in ui/) auto-discovers yuj/ui
    await runStep('Step 3 — Nested project.open on yuj workspace (Vite 8 in ui/) discovers yuj/ui', async () => {
      const info = await daemon.rpc('project.open', { root: YUJ_WORKSPACE })
      assert.equal(info.kind, 'vite-svelte', `Expected kind=vite-svelte, got ${info.kind}`)
      assert.equal(info.root, YUJ_UI_ROOT, `Expected root=${YUJ_UI_ROOT}, got ${info.root}`)
      assert.ok(
        info.pages.some((p) => p.route === '/' && p.file === APP_FILE),
        `Expected pages to contain { route: '/', file: '${APP_FILE}' }, got ${JSON.stringify(info.pages)}`
      )
      assert.ok(
        info.components.some((c) => c.file === APP_FILE),
        `Expected yuj components to include ${APP_FILE}`
      )
    })

    // Step 4 — Page Mode (/) on fracta boots bridge, renders non-empty layers/DOM, zero page errors
    await runStep('Step 4 — Page Mode (/) on fracta boots bridge, renders non-empty layers/DOM, zero page errors', async () => {
      await daemon.rpc('project.open', { root: FRACTA_WORKSPACE })
      const devPage = await daemon.rpc('dev.start', { mode: 'page', route: '/' })
      assert.ok(devPage && typeof devPage.url === 'string', 'dev.start (page) did not return url')
      for (const pid of listChildPids(daemon.pid)) observedChildPids.add(pid)

      const cursor = messages.length
      pageErrors.length = 0
      await page.goto(devPage.url)

      await waitForMessage((m) => m.t === 'ready', 15000, cursor, 'bridge ready in fracta page mode')
      await page.waitForFunction(
        () => typeof window.__meruHostDispatch === 'function',
        undefined,
        { timeout: 10000 }
      )
      await page.evaluate(() => {
        window.__meruHostDispatch({ __surface: true, init: { wantTree: true, tool: 'select' } })
      })

      const layersMsg = await waitForMessage(
        (m) => m.t === 'layers' && Array.isArray(m.layers) && m.layers.length >= 1,
        10000,
        cursor,
        'non-empty layers message in fracta page mode'
      )
      assert.ok(layersMsg.layers.length >= 1, 'Expected layers.length >= 1 in fracta page mode')

      const domRendered = await page.evaluate(() => {
        const appEl = document.getElementById('app')
        return Boolean(appEl && appEl.children.length > 0)
      })
      assert.ok(domRendered, 'Expected #app to have rendered children in Page Mode')
      assert.equal(pageErrors.length, 0, `Expected zero uncaught page errors, got: ${JSON.stringify(pageErrors)}`)
    })

    // Step 5 — Component Mode mounts App.svelte cleanly, then switches IN-PLACE to Status.svelte with global styles
    await runStep('Step 5 — Component Mode mounts App.svelte and switches in-place to Status.svelte with global styles', async () => {
      const devComp = await daemon.rpc('dev.start', {
        mode: 'component',
        componentFile: APP_FILE
      })
      assert.ok(devComp && typeof devComp.url === 'string', 'dev.start (component) did not return url')
      for (const pid of listChildPids(daemon.pid)) observedChildPids.add(pid)

      const cursor = messages.length
      pageErrors.length = 0
      await page.goto(devComp.url)

      await waitForMessage(
        (m) => m.t === 'harness-ready' && Array.isArray(m.files) && m.files.includes(APP_FILE) && m.files.includes(STATUS_FILE),
        15000,
        cursor,
        'harness-ready listing both App.svelte and Status.svelte'
      )
      await waitForMessage(
        (m) => m.t === 'harness-ok' && m.file === APP_FILE,
        15000,
        cursor,
        'harness-ok for src/App.svelte'
      )

      const switchCursor = messages.length
      await page.evaluate((file) => {
        window.__meruHostDispatch({
          __surface: true,
          frame: 'harness',
          cmd: 'component',
          file,
          props: {}
        })
      }, STATUS_FILE)

      await waitForMessage(
        (m) => m.t === 'harness-ok' && m.file === STATUS_FILE,
        15000,
        switchCursor,
        'harness-ok for src/lib/components/Status.svelte after in-place switch'
      )

      const statusHeading = page.getByRole('heading', { name: 'No characters yet' })
      await statusHeading.waitFor({ state: 'visible', timeout: 10000 })

      const styleLoadedMsgs = messages.filter((m) => m.t === 'harness-style' && m.ok === true)
      assert.ok(
        styleLoadedMsgs.length >= 1,
        `Expected at least one global harness-style ok message, got ${JSON.stringify(messages.filter((m) => m.t === 'harness-style'))}`
      )

      const btnStyles = await page.locator('.btn-lined').evaluate((el) => {
        const cs = getComputedStyle(el)
        return {
          display: cs.display,
          height: parseFloat(cs.height),
          paddingLeft: parseFloat(cs.paddingLeft),
          sheetCount: document.styleSheets.length
        }
      })
      assert.ok(btnStyles.sheetCount >= 1, 'Expected loaded stylesheets in harness')
      assert.equal(btnStyles.display, 'flex', `Expected global .btn-lined display=flex, got ${btnStyles.display}`)
      assert.equal(btnStyles.height, 25, `Expected global .btn-lined height=25, got ${btnStyles.height}`)
      assert.ok(btnStyles.paddingLeft >= 12, `Expected global .btn-lined paddingLeft >= 12, got ${btnStyles.paddingLeft}`)
      assert.equal(pageErrors.length, 0, `Expected zero uncaught page errors, got: ${JSON.stringify(pageErrors)}`)
    })

    // Step 5b — B21: one daemon follows activeFile across nested projects of one open folder
    await runStep('Step 5b — B21: repeated project.open on apps/ follows activeFile from fracta/ui to yuj/ui', async () => {
      const fracta = await daemon.rpc('project.open', {
        root: APPS_WORKSPACE,
        activeFile: path.join(FRACTA_UI_ROOT, APP_FILE)
      })
      assert.equal(fracta.root, FRACTA_UI_ROOT, `Expected root=${FRACTA_UI_ROOT}, got ${fracta.root}`)

      const yuj = await daemon.rpc('project.open', {
        root: APPS_WORKSPACE,
        activeFile: path.join(YUJ_UI_ROOT, APP_FILE)
      })
      assert.equal(yuj.root, YUJ_UI_ROOT, `Expected root=${YUJ_UI_ROOT}, got ${yuj.root}`)

      const devPage = await daemon.rpc('dev.start', { mode: 'page', route: '/' })
      assert.ok(devPage && typeof devPage.url === 'string', 'dev.start (page) on yuj/ui did not return url')
      for (const pid of listChildPids(daemon.pid)) observedChildPids.add(pid)
    })

    // Step 6 — Zero leaked child processes on daemon shutdown
    await runStep('Step 6 — Zero leaked child processes on daemon shutdown', async () => {
      await browser?.close().catch(() => {})
      browser = null
      await daemon.rpc('dev.stop', {}, 5000).catch(() => {})
      await daemon.close()

      // Give OS a brief moment to reap exiting children
      await new Promise((r) => setTimeout(r, 200))

      assert.equal(isPidAlive(daemon.pid), false, `Expected daemon PID ${daemon.pid} to have exited`)
      for (const childPid of observedChildPids) {
        assert.equal(isPidAlive(childPid), false, `Expected child Vite PID ${childPid} to have exited cleanly`)
      }
    })
  } finally {
    await browser?.close().catch(() => {})
    await daemon.rpc('dev.stop', {}, 5000).catch(() => {})
    await daemon.close()
  }

  const failed = results.filter((r) => !r.ok)
  console.log(`\nSummary: ${results.length - failed.length}/${results.length} steps passed`)
  if (failed.length > 0) {
    process.exitCode = 1
  }
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
