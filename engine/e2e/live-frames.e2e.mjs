// Sprint 006a (live frames), engine part: one dev server for pages and components (B11, B12, B16), Vite's error
// overlay hidden on the harness page only (B24), and unsaved drafts reaching a page and the harness on the same
// running server (B13). The real daemon, the real `vite dev` of rta-ui, real Chromium. No mocks.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { promises as fs } from 'node:fs'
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
const RTA_UI_ROOT = '/Users/amrit/fractaldesign/packages/rta-ui'
const BUTTON_ROOT_FILE = 'src/lib/components/button/ButtonRoot.svelte'
const HARNESS_URL = '/__taksha/harness'
const DRAFT_TEXT = 'Live Draft B13'
// LIVE_FRAMES_SHOTS=<dir>: also write screenshots of the draft and the error states, to look at
const SHOTS = process.env.LIVE_FRAMES_SHOTS || ''
async function shot(page, name) {
  if (!SHOTS) return
  await fs.mkdir(SHOTS, { recursive: true })
  await page.screenshot({ path: path.join(SHOTS, `${name}.png`) })
}

function createDaemonClient() {
  const child = spawn(process.execPath, ['dist/daemon.js'], { cwd: ENGINE_DIR, stdio: ['pipe', 'pipe', 'pipe'] })
  const pending = new Map()
  const stderrLines = []
  let nextId = 1

  const rl = readline.createInterface({ input: child.stdout, crlfDelay: Infinity })
  rl.on('line', (line) => {
    let msg
    try {
      msg = JSON.parse(line.trim())
    } catch {
      return
    }
    if (msg.id === undefined || msg.id === null || !pending.has(msg.id)) return
    const entry = pending.get(msg.id)
    pending.delete(msg.id)
    clearTimeout(entry.timer)
    if (msg.error) entry.reject(new Error(`RPC ${entry.method} failed [${msg.error.code}]: ${msg.error.message}`))
    else entry.resolve(msg.result)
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
      entry.reject(new Error(`Daemon exited (code=${code}, signal=${signal}) while awaiting ${entry.method}.\n${stderrLines.join('\n')}`))
    }
  })

  function rpc(method, params = {}, timeoutMs = 60000) {
    if (child.exitCode !== null) return Promise.reject(new Error(`Daemon already exited with code ${child.exitCode}`))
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
    if (child.exitCode !== null) return
    try {
      child.stdin.end()
    } catch {
      /* ignore */
    }
    await new Promise((resolve) => {
      const timer = setTimeout(() => {
        if (child.exitCode === null) child.kill('SIGKILL')
        resolve()
      }, 4000)
      child.once('exit', () => {
        clearTimeout(timer)
        resolve()
      })
    })
  }

  return { rpc, close, pid: child.pid }
}

/** pid of the process listening on the port (the vite dev server), or null */
function listenerPid(port) {
  try {
    const out = execFileSync('lsof', ['-nP', '-t', `-iTCP:${port}`, '-sTCP:LISTEN'], { encoding: 'utf8' })
    const pids = [...new Set(out.split('\n').map((s) => s.trim()).filter(Boolean))]
    assert.equal(pids.length, 1, `Expected one listener on port ${port}, got ${JSON.stringify(pids)}`)
    return Number(pids[0])
  } catch (err) {
    if (err && err.status === 1) return null // lsof: nothing listens
    throw err
  }
}

function parentPid(pid) {
  return Number(execFileSync('ps', ['-o', 'ppid=', '-p', String(pid)], { encoding: 'utf8' }).trim())
}

async function main() {
  const daemon = createDaemonClient()
  let browser = null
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

  const absButtonRoot = path.join(RTA_UI_ROOT, BUTTON_ROOT_FILE)
  const originalDisk = await fs.readFile(absButtonRoot, 'utf8')
  let origin = ''
  let port = 0
  let vitePid = 0
  let appPage = null
  let harnessPage = null

  try {
    browser = await chromium.launch({ headless: true, executablePath: CHROMIUM_EXECUTABLE })
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } })

    await runStep('B11/B12 — dev.start in Page mode serves / and /__taksha/harness on one port', async () => {
      await daemon.rpc('project.open', { root: RTA_UI_ROOT })
      const dev = await daemon.rpc('dev.start', { mode: 'page', route: '/' })
      assert.equal(dev.mode, 'page')
      const url = new URL(dev.url)
      assert.equal(url.pathname, '/', `Expected the page URL at /, got ${dev.url}`)
      origin = url.origin
      port = dev.port
      assert.equal(Number(url.port), port, 'Expected the URL port to be the returned port')

      vitePid = listenerPid(port)
      assert.ok(vitePid, `Expected a vite process listening on ${port}`)
      assert.equal(parentPid(vitePid), daemon.pid, 'Expected the listener to be the daemon’s own vite child')

      const home = await fetch(`${origin}/`)
      assert.equal(home.status, 200, `GET / -> ${home.status}`)
      void home.body?.cancel()
      const harness = await fetch(`${origin}${HARNESS_URL}`)
      assert.equal(harness.status, 200, `GET ${HARNESS_URL} -> ${harness.status}`)
      assert.match(await harness.text(), /<title>Taksha harness<\/title>/, 'Expected the harness page from the Page-mode server')

      // both render in a real browser from the same server
      appPage = await context.newPage()
      await appPage.goto(`${origin}/components/button`)
      await appPage.getByRole('heading', { name: 'Button', exact: true }).waitFor({ state: 'visible', timeout: 20000 })
      harnessPage = await context.newPage()
      await harnessPage.goto(`${origin}${HARNESS_URL}?file=${encodeURIComponent(BUTTON_ROOT_FILE)}`)
      await harnessPage.getByRole('button', { name: 'ButtonRoot' }).waitFor({ state: 'visible', timeout: 20000 })
    })

    await runStep('B12/B16 — a second dev.start (Component mode, then another route) reuses the running server', async () => {
      const comp = await daemon.rpc('dev.start', { mode: 'component', componentFile: BUTTON_ROOT_FILE })
      assert.equal(comp.mode, 'component')
      assert.equal(comp.port, port, `Expected the same port ${port}, got ${comp.port}`)
      assert.equal(comp.url, `${origin}${HARNESS_URL}?file=${encodeURIComponent(BUTTON_ROOT_FILE)}`)
      assert.equal(listenerPid(port), vitePid, 'Expected the same vite process (no restart) after the Component-mode dev.start')

      const page = await daemon.rpc('dev.start', { mode: 'page', route: 'components/button' })
      assert.equal(page.port, port)
      assert.equal(page.url, `${origin}/components/button`)
      const bare = await daemon.rpc('dev.start', { mode: 'component' })
      assert.equal(bare.url, `${origin}${HARNESS_URL}`)
      assert.equal(listenerPid(port), vitePid, 'Expected the same vite process (no restart) after more dev.start calls')

      // the pages opened before the second dev.start are still served (not a dead server)
      await harnessPage.getByRole('button', { name: 'ButtonRoot' }).waitFor({ state: 'visible', timeout: 5000 })
      await appPage.getByRole('heading', { name: 'Button', exact: true }).waitFor({ state: 'visible', timeout: 5000 })
    })

    await runStep('B13 — draft.sync of a .svelte file reaches a page and the harness on the same server by HMR', async () => {
      // a full reload would drop these markers; HMR keeps them
      await appPage.evaluate(() => { window.__liveMark = 'app' })
      await harnessPage.evaluate(() => { window.__liveMark = 'harness' })
      const needle = '\t{@render children?.()}\n'
      assert.ok(originalDisk.includes(needle), 'Expected the children render in ButtonRoot.svelte')
      const drafted = originalDisk.replace(needle, `${needle}\t<span class="e2e-live-draft">${DRAFT_TEXT}</span>\n`)
      try {
        await daemon.rpc('draft.sync', { file: BUTTON_ROOT_FILE, content: drafted })
        // every button of the page gets the span; some sit in closed menus, so wait for a visible one
        await appPage.locator('.e2e-live-draft:visible').first().waitFor({ state: 'visible', timeout: 15000 })
        await harnessPage.locator('.e2e-live-draft:visible').first().waitFor({ state: 'visible', timeout: 15000 })
        assert.equal(await appPage.locator('.e2e-live-draft:visible').first().textContent(), DRAFT_TEXT)
        assert.equal(await harnessPage.locator('.e2e-live-draft:visible').first().textContent(), DRAFT_TEXT)
        await shot(appPage, 'b13-app')
        await shot(harnessPage, 'b13-harness')
        assert.equal(await appPage.evaluate(() => window.__liveMark), 'app', 'The app page reloaded instead of HMR')
        assert.equal(await harnessPage.evaluate(() => window.__liveMark), 'harness', 'The harness page reloaded instead of HMR')
        assert.equal(listenerPid(port), vitePid, 'Expected no server restart for a draft')
        assert.equal(await fs.readFile(absButtonRoot, 'utf8'), originalDisk, 'Expected draft.sync NOT to write to disk')
      } finally {
        await daemon.rpc('draft.clear', { file: BUTTON_ROOT_FILE }).catch(() => {})
      }
      // draft.clear goes back to the file on disk, on both pages
      await appPage.waitForFunction(() => !document.querySelector('.e2e-live-draft'), undefined, { timeout: 15000 })
      await harnessPage.waitForFunction(() => !document.querySelector('.e2e-live-draft'), undefined, { timeout: 15000 })
    })

    await runStep('B24 — the harness page hides the Vite error overlay; an app page keeps it', async () => {
      // a real compile error in a draft: Vite reports it to every page of the server
      const broken = originalDisk.replace('{#snippet inner()}', '{#snippet inner()}\n\t{#if}')
      assert.notEqual(broken, originalDisk)
      try {
        await daemon.rpc('draft.sync', { file: BUTTON_ROOT_FILE, content: broken })
        await appPage.waitForFunction(() => {
          const el = document.querySelector('vite-error-overlay')
          return Boolean(el && getComputedStyle(el).display !== 'none' && el.getBoundingClientRect().width > 0)
        }, undefined, { timeout: 15000 })
        // the same error reaches the harness page; there the overlay element exists but is not displayed
        await harnessPage.waitForFunction(() => Boolean(document.querySelector('vite-error-overlay')), undefined, { timeout: 15000 })
        const harnessOverlay = await harnessPage.evaluate(() => {
          const el = document.querySelector('vite-error-overlay')
          const r = el.getBoundingClientRect()
          return { display: getComputedStyle(el).display, w: r.width, h: r.height }
        })
        assert.deepEqual(harnessOverlay, { display: 'none', w: 0, h: 0 }, `Harness overlay: ${JSON.stringify(harnessOverlay)}`)
        // the hiding rule is the harness page's own: the app page has none
        const appHides = await appPage.evaluate(() =>
          [...document.styleSheets].some((s) => {
            try {
              return [...s.cssRules].some((r) => r.cssText.includes('vite-error-overlay'))
            } catch {
              return false
            }
          })
        )
        await shot(appPage, 'b24-app')
        await shot(harnessPage, 'b24-harness')
        assert.equal(appHides, false, 'Expected no vite-error-overlay rule on the app page')
        // a harness page opened while the file is broken shows the harness's own error card, not the overlay
        await harnessPage.reload()
        await harnessPage.getByText('Failed to compile ButtonRoot', { exact: false }).waitFor({ state: 'visible', timeout: 15000 })
        const overlayShown = await harnessPage.evaluate(() =>
          [...document.querySelectorAll('vite-error-overlay')].some((el) => getComputedStyle(el).display !== 'none')
        )
        assert.equal(overlayShown, false, 'Expected no visible Vite overlay on the harness page')
        await shot(harnessPage, 'b24-harness-reload')
        assert.equal(listenerPid(port), vitePid, 'Expected no server restart for a broken draft')
      } finally {
        await daemon.rpc('draft.clear', { file: BUTTON_ROOT_FILE }).catch(() => {})
      }
    })

    await runStep('project.open and dev.stop still stop the server; the next dev.start starts a new one', async () => {
      await daemon.rpc('dev.stop', {})
      assert.equal(listenerPid(port), null, `Expected nothing listening on ${port} after dev.stop`)
      const again = await daemon.rpc('dev.start', { mode: 'component', componentFile: BUTTON_ROOT_FILE })
      const pid2 = listenerPid(again.port)
      assert.ok(pid2 && pid2 !== vitePid, 'Expected a new vite process after dev.stop')
      assert.match(again.url, /\/__taksha\/harness\?file=/)
      await daemon.rpc('project.open', { root: RTA_UI_ROOT })
      assert.equal(listenerPid(again.port), null, `Expected nothing listening on ${again.port} after project.open`)
    })
  } finally {
    await browser?.close().catch(() => {})
    await daemon.rpc('dev.stop', {}, 5000).catch(() => {})
    await daemon.close()
    const diskNow = await fs.readFile(absButtonRoot, 'utf8')
    if (diskNow !== originalDisk) {
      console.error('FAIL: ButtonRoot.svelte changed on disk during the test')
      process.exitCode = 1
    }
  }

  const failed = results.filter((r) => !r.ok)
  console.log(`\nSummary: ${results.length - failed.length}/${results.length} steps passed`)
  if (failed.length > 0) process.exitCode = 1
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
