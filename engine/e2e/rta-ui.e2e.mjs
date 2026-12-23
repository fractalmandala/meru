import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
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
const BUTTON_PAGE_FILE = 'src/routes/components/button/+page.svelte'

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
        }, 2000)
        child.once('exit', () => {
          clearTimeout(timer)
          resolve()
        })
      })
    }
  }

  return { rpc, close, stderrLines }
}

function isDomSnapshotMessage(msg) {
  return Boolean(msg && (msg.t === 'dom-state' || (msg.t === 'computed' && 'liveTag' in msg)))
}

function assertLiveButtonDomSnapshot(msg, expected) {
  assert.ok(msg, 'Expected dom-state (or computed with live DOM fields) bridge message')
  assert.equal(msg.liveTag, expected.tag, `Expected liveTag=${expected.tag}, got ${JSON.stringify(msg.liveTag)}`)
  assert.ok(msg.liveAttrs && typeof msg.liveAttrs === 'object', 'Expected liveAttrs object')

  if (expected.variant !== undefined) {
    assert.equal(
      msg.liveAttrs['data-variant'],
      expected.variant,
      `Expected liveAttrs['data-variant']=${expected.variant}, got ${JSON.stringify(msg.liveAttrs['data-variant'])}`
    )
  }
  if (expected.size !== undefined) {
    assert.equal(
      msg.liveAttrs['data-size'],
      expected.size,
      `Expected liveAttrs['data-size']=${expected.size}, got ${JSON.stringify(msg.liveAttrs['data-size'])}`
    )
  } else {
    assert.ok(
      typeof msg.liveAttrs['data-size'] === 'string' && msg.liveAttrs['data-size'].length > 0,
      `Expected non-empty liveAttrs['data-size'], got ${JSON.stringify(msg.liveAttrs['data-size'])}`
    )
  }
  if (expected.requireShape) {
    assert.ok(
      typeof msg.liveAttrs['data-shape'] === 'string' && msg.liveAttrs['data-shape'].length > 0,
      `Expected non-empty liveAttrs['data-shape'], got ${JSON.stringify(msg.liveAttrs['data-shape'])}`
    )
  }
  if (expected.text !== undefined) {
    assert.equal(msg.liveText, expected.text, `Expected liveText=${expected.text}, got ${JSON.stringify(msg.liveText)}`)
  }
  if (expected.classes) {
    assert.ok(Array.isArray(msg.liveClasses), `Expected liveClasses array, got ${JSON.stringify(msg.liveClasses)}`)
    for (const cls of expected.classes) {
      assert.ok(msg.liveClasses.includes(cls), `Expected liveClasses to include '${cls}', got ${JSON.stringify(msg.liveClasses)}`)
    }
  }
  if (expected.checkCssOptions) {
    assert.ok(msg.cssOptions && typeof msg.cssOptions === 'object', 'Expected cssOptions object')
    for (const val of ['primary', 'secondary', 'outline', 'ghost']) {
      assert.ok(
        Array.isArray(msg.cssOptions.variant) && msg.cssOptions.variant.includes(val),
        `Expected cssOptions.variant to include '${val}', got ${JSON.stringify(msg.cssOptions.variant)}`
      )
    }
    for (const val of ['h-sm', 'h-lg']) {
      assert.ok(
        Array.isArray(msg.cssOptions.size) && msg.cssOptions.size.includes(val),
        `Expected cssOptions.size to include '${val}', got ${JSON.stringify(msg.cssOptions.size)}`
      )
    }
    for (const val of ['modern', 'round']) {
      assert.ok(
        Array.isArray(msg.cssOptions.shape) && msg.cssOptions.shape.includes(val),
        `Expected cssOptions.shape to include '${val}', got ${JSON.stringify(msg.cssOptions.shape)}`
      )
    }
    assert.ok(
      Array.isArray(msg.matchedRules) && msg.matchedRules.length >= 1,
      `Expected matchedRules length >= 1, got ${JSON.stringify(msg.matchedRules)}`
    )
  }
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

    function waitForMessage(predicate, timeoutMs = 10000, fromIndex = 0, label = 'bridge message') {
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

    // Step 1 — Component Mode Boot & Global CSS Loaded (ButtonRoot.svelte)
    await runStep('Step 1 — Component Mode Boot & Global CSS Loaded (ButtonRoot.svelte)', async () => {
      await daemon.rpc('project.open', { root: RTA_UI_ROOT })
      const dev = await daemon.rpc('dev.start', {
        mode: 'component',
        componentFile: BUTTON_ROOT_FILE
      })
      assert.ok(dev && typeof dev.url === 'string', 'dev.start did not return url')

      const cursor = messages.length
      await page.goto(dev.url)

      const btn = page.getByRole('button', { name: 'ButtonRoot' })
      await btn.waitFor({ state: 'visible', timeout: 15000 })
      await waitForMessage(
        (m) => m.t === 'harness-ok' && m.file === BUTTON_ROOT_FILE,
        15000,
        cursor,
        'harness-ok for ButtonRoot.svelte'
      )

      const computed = await btn.evaluate((el) => {
        const cs = getComputedStyle(el)
        return {
          backgroundColor: cs.backgroundColor,
          height: parseFloat(cs.height)
        }
      })
      assert.notEqual(
        computed.backgroundColor,
        'rgba(0, 0, 0, 0)',
        `Expected styled button backgroundColor, got ${computed.backgroundColor}`
      )
      assert.ok(computed.height >= 24, `Expected button height >= 24, got ${computed.height}`)
    })

    // Step 2 — Auto-Selection, Non-Empty Layers, and Live DOM Runtime Snapshot on Open
    await runStep('Step 2 — Auto-Selection, Non-Empty Layers, and Live DOM Runtime Snapshot on Open', async () => {
      const cursor = messages.length
      await page.evaluate(() => {
        window.__meruHostDispatch({ __surface: true, init: { wantTree: true, tool: 'select' } })
      })

      const layersMsg = await waitForMessage(
        (m) => m.t === 'layers' && Array.isArray(m.layers) && m.layers.length >= 1,
        5000,
        cursor,
        'non-empty layers message'
      )
      assert.ok(layersMsg.layers.length >= 1, 'Expected layers.length >= 1')

      const selectMsg = await waitForMessage(
        (m) => m.t === 'select' && m.ref?.file === BUTTON_ROOT_FILE,
        4000,
        0,
        'auto-select message for ButtonRoot.svelte on mount'
      )
      assert.equal(selectMsg.ref.file, BUTTON_ROOT_FILE)

      const domMsg = await waitForMessage(
        (m) => isDomSnapshotMessage(m),
        4000,
        0,
        'live dom-state/computed snapshot on mount'
      )
      assertLiveButtonDomSnapshot(domMsg, {
        tag: 'button',
        variant: 'primary',
        requireShape: true,
        classes: ['px-md', 'gap-sm'],
        checkCssOptions: true
      })
    })

    // Step 3 — Clicking ButtonRoot in Select Mode Emits select + Draws Selection Box (<surface-overlay>)
    await runStep('Step 3 — Clicking ButtonRoot in Select Mode Emits select + Draws Selection Box (<surface-overlay>)', async () => {
      for (let i = messages.length - 1; i >= 0; i--) {
        if (messages[i].t === 'select') messages.splice(i, 1)
      }
      const cursor = messages.length

      await page.getByRole('button', { name: 'ButtonRoot' }).click()
      const selectMsg = await waitForMessage(
        (m) => m.t === 'select' && m.ref?.file === BUTTON_ROOT_FILE,
        5000,
        cursor,
        'select message on click'
      )
      assert.equal(selectMsg.ref.file, BUTTON_ROOT_FILE)

      await page.waitForFunction(
        () => {
          const overlay = document.querySelector('surface-overlay')
          const box = overlay?.shadowRoot?.querySelector('.b.s')
          if (!box) return false
          const cs = getComputedStyle(box)
          const rect = box.getBoundingClientRect()
          return cs.display === 'block' && rect.width > 20
        },
        undefined,
        { timeout: 5000 }
      )
    })

    // Step 4 — Live Prop Change Updates Real DOM & Re-Emits Live dom-state
    await runStep('Step 4 — Live Prop Change Updates Real DOM & Re-Emits Live dom-state', async () => {
      const cursor = messages.length
      await page.evaluate((file) => {
        window.__meruHostDispatch({
          __surface: true,
          frame: 'harness',
          cmd: 'props',
          file,
          props: { variant: 'outline', size: 'h-sm', children: { $snippet: 'Deploy Now' } }
        })
      }, BUTTON_ROOT_FILE)

      const updatedBtn = page.getByRole('button', { name: 'Deploy Now' })
      await updatedBtn.waitFor({ state: 'visible', timeout: 5000 })
      await page.waitForFunction(
        () => {
          const buttons = Array.from(document.querySelectorAll('button'))
          const target = buttons.find((b) => (b.textContent ?? '').trim() === 'Deploy Now')
          return Boolean(
            target &&
              target.getAttribute('data-variant') === 'outline' &&
              target.getAttribute('data-size') === 'h-sm'
          )
        },
        undefined,
        { timeout: 5000 }
      )

      const domMsg = await waitForMessage(
        (m) => isDomSnapshotMessage(m) && m.liveText === 'Deploy Now',
        5000,
        cursor,
        'updated dom-state for Deploy Now'
      )
      assertLiveButtonDomSnapshot(domMsg, {
        tag: 'button',
        variant: 'outline',
        size: 'h-sm',
        text: 'Deploy Now'
      })
    })

    // Step 5 — Interact Mode Passes Real Browser Clicks Through & Hides Selection Overlay
    await runStep('Step 5 — Interact Mode Passes Real Browser Clicks Through & Hides Selection Overlay', async () => {
      await page.evaluate(() => {
        window.__meruHostDispatch({ __surface: true, setTool: 'preview' })
      })

      await page.waitForFunction(
        () => {
          const overlay = document.querySelector('surface-overlay')
          if (!overlay?.shadowRoot) return false
          const boxes = Array.from(overlay.shadowRoot.querySelectorAll('.b.s'))
          return boxes.length === 0 || boxes.every((b) => getComputedStyle(b).display === 'none')
        },
        undefined,
        { timeout: 5000 }
      )

      const beforeClickIdx = messages.length
      await page.getByRole('button').first().click()
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))))

      const selectsAfter = messages.slice(beforeClickIdx).filter((m) => m.t === 'select')
      assert.equal(
        selectsAfter.length,
        0,
        `Expected 0 select messages in preview mode, got ${JSON.stringify(selectsAfter)}`
      )
    })

    // Step 6 — Page Mode (/components/button) + Live draft.sync HMR Without Disk Write
    await runStep('Step 6 — Page Mode (/components/button) + Live draft.sync HMR Without Disk Write', async () => {
      const devPage = await daemon.rpc('dev.start', {
        mode: 'page',
        route: '/components/button'
      })
      assert.ok(devPage && typeof devPage.url === 'string', 'dev.start (page) did not return url')

      const cursor = messages.length
      await page.goto(devPage.url)

      const heading = page.getByRole('heading', { name: 'Button', exact: true })
      await heading.waitFor({ state: 'visible', timeout: 15000 })
      await waitForMessage((m) => m.t === 'ready', 10000, cursor, 'bridge ready in page mode')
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
        5000,
        cursor,
        'non-empty layers message in page mode'
      )
      assert.ok(layersMsg.layers.length >= 1, 'Expected layers.length >= 1 in page mode')

      const clickCursor = messages.length
      await heading.click()

      const selectMsg = await waitForMessage(
        (m) => m.t === 'select' && m.ref?.file === BUTTON_PAGE_FILE,
        5000,
        clickCursor,
        `select message for ${BUTTON_PAGE_FILE}`
      )
      assert.equal(selectMsg.ref.file, BUTTON_PAGE_FILE)

      const domMsg = await waitForMessage(
        (m) => isDomSnapshotMessage(m) && m.liveTag === 'h1',
        5000,
        clickCursor,
        'dom-state with liveTag === h1'
      )
      assert.equal(domMsg.liveTag, 'h1')

      // Verify live draft.sync HMR updates DOM without touching disk
      const absPagePath = path.join(RTA_UI_ROOT, BUTTON_PAGE_FILE)
      const originalDisk = await fs.readFile(absPagePath, 'utf8')
      const markerTitle = 'Button Draft HMR'
      assert.ok(originalDisk.includes('<h1 class="page-title">Button</h1>'), 'Expected original page title in +page.svelte')
      const drafted = originalDisk.replace('<h1 class="page-title">Button</h1>', `<h1 class="page-title">${markerTitle}</h1>`)

      try {
        await daemon.rpc('draft.sync', { file: BUTTON_PAGE_FILE, content: drafted })
        await page.getByRole('heading', { name: markerTitle, exact: true }).waitFor({ state: 'visible', timeout: 10000 })
        const diskAfter = await fs.readFile(absPagePath, 'utf8')
        assert.equal(diskAfter, originalDisk, 'Expected draft.sync NOT to write to disk')
      } finally {
        await daemon.rpc('draft.clear', { file: BUTTON_PAGE_FILE }).catch(() => {})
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
