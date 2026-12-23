export const meta = {
  name: 'meru-design-sprint',
  description: 'Run one Meru Design sprint: mode "plan" writes the spec; mode "run" implements, tests, verifies and closes an approved spec.',
  phases: [{ title: 'Plan' }, { title: 'Housekeeping' }, { title: 'Implement' }, { title: 'Test' }, { title: 'Verify' }, { title: 'Close' }]
}

// args: { mode: 'plan' | 'run', sprint: '001', slug: 'follow-active-project', backlog: 'D-01', date: 'YYYY-MM-DD', root?: string, model?: string }
const ROOT = args.root || '/Users/amrit/fractaldesign/apps/meru'
const MAX_FIX_ROUNDS = 3
// an explicit model avoids the session default, which may be an offline local model
const ROUTE = args.model ? { model: args.model } : {}
// agent() turns recoverable failures into null: a missing result must stop the sprint, never pass silently
async function step(prompt, opts) {
  const out = await agent(prompt, { ...ROUTE, ...opts })
  if (out === null || out === undefined) throw new Error(`Agent ${opts.label} returned no result. See the run's agent errors.`)
  return out
}
for (const key of ['mode', 'sprint', 'slug', 'backlog', 'date']) {
  if (!args[key]) throw new Error(`Missing args.${key}`)
}
const NAME = `sprint-${args.sprint}-${args.slug}`
const SPEC = `docs/specs/${NAME}/spec.md`
const REPORT = `docs/reports/${NAME}.md`
const TEST_REPORT = `docs/test-reports/${NAME}.md`

const SKILLS = {
  writeSpecs: '/Users/amrit/.agents/skills/write-specs/SKILL.md',
  implementSpecs: '/Users/amrit/.agents/skills/implement-specs/SKILL.md',
  e2e: '/Users/amrit/.agents/skills/running-e2e-tests/SKILL.md',
  verify: '/Users/amrit/.fdesign/skills/verification-before-completion/SKILL.md',
  simpleEnglish: '/Users/amrit/.fdesign/skills/simple-english/SKILL.md'
}

const COMMON = `You work in the Meru repository at ${ROOT}. Sprint: ${NAME} (backlog item ${args.backlog}). Today: ${args.date}.
Before you start, read these files in full and follow them:
- ${ROOT}/AGENTS.md (document rules, names, frontmatter, build rules)
- ${ROOT}/docs/design-program/README.md (sprint process, rules, size rules, checks)
- ${SKILLS.simpleEnglish} (all documents you write use its Plain mode)
Hard rules: Rust builds only as \`nice -n 10 cargo <cmd> -j 2 -p <crate>\` for crates the sprint touches. Never replace /Applications/Meru.app. Never push to origin. Never run a workspace-wide cargo build. Never use mocks, fake providers, fake processes, stubs, or hand-written output of a real program in tests or checks: use the real programs. Stay inside the program scope in docs/design-program/README.md; put other problems in the parking lot of docs/design-program/BACKLOG.md.`

const VERDICT = {
  type: 'object',
  properties: {
    ok: { type: 'boolean' },
    failures: { type: 'array', items: { type: 'string' } },
    evidence: { type: 'string' }
  },
  required: ['ok', 'failures', 'evidence']
}

if (args.mode === 'plan') {
  phase('Plan')
  const spec = await step(
    `${COMMON}
Task: write the spec for this sprint. Follow ${SKILLS.writeSpecs}, with these changes for this program:
- Write the product part and the technical part in ONE document at ${ROOT}/${SPEC}, with frontmatter type: spec, status: draft.
- Do not stop between the two parts. The user approves the whole spec once, after you finish.
- Read the backlog item ${args.backlog} in docs/design-program/BACKLOG.md and inspect the real code before you write. Do not guess the architecture.
- Number every behavior item (B1, B2, ...). In the technical part, map each behavior item to a concrete test or check, using the checks table in the program README.
- If something is unclear, write it as an inline "Open question:" with your proposed default answer, so the user can approve or change it.
- Add a row to docs/design-program/SPRINTS.md with status "spec ready" and a link to the spec. Leave the other cells empty.
- Do not change any code.
Return a short plain-English summary of the spec: the goal, the number of behavior items, the files the work will change, and any open questions.`,
    { label: `spec-${args.sprint}`, phase: 'Plan' }
  )
  return { mode: 'plan', sprint: NAME, spec: SPEC, summary: spec }
}

if (args.mode !== 'run') throw new Error(`Unknown mode: ${args.mode}`)

phase('Housekeeping')
const before = await step(
  `${COMMON}
Task: housekeeping before the sprint starts.
1. Make sure that ${ROOT}/${SPEC} exists and its frontmatter has status: approved. If not, stop and return "NOT APPROVED".
2. Run \`du -sh target\` in ${ROOT}. Apply the size rules in the program README (delete incremental folders if over 10 GB; cargo clean if still over 15 GB).
3. In docs/design-program/SPRINTS.md, set this sprint's status to "in progress" and write the size in "Target at start" (write both sizes if you cleaned).
4. Run \`git status --short\` and return its output with the size, so later agents know the starting state.`,
  { label: `housekeeping-${args.sprint}`, phase: 'Housekeeping' }
)
if (typeof before === 'string' && before.includes('NOT APPROVED')) {
  return { mode: 'run', sprint: NAME, status: 'not-approved', detail: before }
}

const WORK_ITEMS = Array.isArray(args.workItems) ? args.workItems : null
const implementPrompt = (item) => `${COMMON}
Starting state from housekeeping:
${before}

${item ? `This sprint is grouped. Implement ONLY this item now: ${item.id} - ${item.note || 'see the spec'}. The other items come in later steps; do not implement them.` : 'Implement the whole spec.'}

Task: implement the approved spec ${ROOT}/${SPEC}. Follow ${SKILLS.implementSpecs}:
- Create the report at ${ROOT}/${REPORT} before you write code (frontmatter type: report, status: in-progress).
- Implement every behavior item. Add the tests named in the technical part.
- If the work shows that the approved behavior must change, update the spec and write the reason in the report. Do not stop to ask the user.
- Run the checks for the areas you changed until they pass.
- Fill in the "After Implementation" section of the report as the skill describes: files changed, what changed, which behavior items each change addresses, the expected outcome, and your evaluation.
Do not commit. Return the list of changed files and the checks you ran with their pass counts.`

async function runImplementSteps() {
  if (WORK_ITEMS) {
    for (const item of WORK_ITEMS) {
      phase('Implement')
      await step(implementPrompt(item), { label: `implement-${args.sprint}-${item.id}`, phase: 'Implement', thread: 'implementer' })
    }
  } else {
    phase('Implement')
    await step(
      implementPrompt(null),
      { label: `implement-${args.sprint}`, phase: 'Implement', thread: 'implementer' }
    )
  }
}
await runImplementSteps()

let verdict = null
for (let round = 1; round <= MAX_FIX_ROUNDS; round++) {
  phase('Test')
  await step(
    `${COMMON}
Task: test round ${round}. Follow ${SKILLS.e2e}. Write the test report to ${ROOT}/${TEST_REPORT} (frontmatter type: test-report). If the file exists, add a new section "Round ${round}" and keep the old rounds.
Run, fresh, in ${ROOT}:
- the engine end-to-end suite: \`cd engine && npm run build && npm run test:e2e\` (real Playwright browser tests against fracta and yuj),
- every check in the program README for the areas this sprint changed (see \`git status --short\` and \`git diff --stat\`),
- the tests that the spec's technical part names.
Record for each suite: the command, the pass, fail and skip counts, the time, and the full text of every failure. Do not fix code. Return a short summary with the counts.`,
    { label: `test-${args.sprint}-r${round}`, phase: 'Test' }
  )

  phase('Verify')
  verdict = await step(
    `${COMMON}
Task: verification round ${round}. You are independent: do not trust any earlier agent report. Follow ${SKILLS.verify} exactly.
1. Read the spec ${ROOT}/${SPEC}. Make a checklist of every numbered behavior item.
2. Read \`git diff\` and \`git status --short\` in ${ROOT}. Make sure that the changes match the spec and stay inside the program scope.
3. Run every check for the changed areas again, fresh, and read the full output and exit codes. Format rule: \`cargo fmt --all --check\` failed before the program started (see the parking lot), so do not use it as a pass/fail check. Instead, for each changed .rs file, run \`rustfmt --edition 2024 --check <file>\` and count the lines that start with "Diff in". The total must not be larger than the baseline before the sprint: ${args.fmtBaseline || 'the count recorded by housekeeping in the report'}.
4. For each new regression test: revert only the fix (keep the test), run the test and see it FAIL, restore the fix, run it and see it PASS. After this, make sure that \`git diff\` is the same as in step 2.
5. For each behavior item, write the evidence (command and result, or file and line). An item without evidence is a failure.
6. Make sure that ${REPORT} and ${TEST_REPORT} exist, have the frontmatter from AGENTS.md, and follow the simple-english Plain rules. If a document has only wording problems (long sentences, banned words), fix the wording yourself and do NOT fail the round for them: wording never fails a sprint. A missing document or wrong frontmatter still fails.
7. Append a "Verification record (round ${round})" section to ${ROOT}/${REPORT} with the checklist, the commands, and the result.
Return ok=true only if every item has fresh passing evidence. Otherwise ok=false and list each failure in one sentence.`,
    { label: `verify-${args.sprint}-r${round}`, phase: 'Verify', schema: VERDICT }
  )
  log(`round ${round}: ok=${verdict.ok} failures=${verdict.failures.length}`)
  if (verdict.ok) break
  if (round < MAX_FIX_ROUNDS) {
    phase('Implement')
    await step(
      `The independent verifier found these failures in round ${round}:
${verdict.failures.map((f, i) => `${i + 1}. ${f}`).join('\n')}
Evidence: ${verdict.evidence}
Fix each failure. Keep the spec and the report in step with the code. Run the checks for the areas you changed. Do not commit. Return what you changed.`,
      { label: `fix-${args.sprint}-r${round}`, phase: 'Implement', thread: 'implementer' }
    )
  }
}

phase('Close')
// a sprint with a live check is only "verified" here: the orchestrator does the live check in the real window, then marks it done
const status = verdict && verdict.ok ? (args.liveCheck ? 'verified' : 'done') : 'blocked'
const closing = await step(
  `${COMMON}
Task: close the sprint with status "${status}".
1. Make sure that the spec, ${REPORT}, and ${TEST_REPORT} follow the simple-english Plain rules (run its self-check). Fix the wording only, not the facts.
2. Set the frontmatter status of the report and the test report to "${status}" and "updated" to ${args.date}. Set the spec status to "${status === 'blocked' ? 'approved' : status}".
3. ${status !== 'blocked'
    ? 'Add a "User guide" section to the report: where the feature is in Meru and how to use it, step by step.'
    : `Add a "Blocked" section to the report with the remaining failures: ${JSON.stringify(verdict ? verdict.failures : [])}.`}
4. If the spec has no live check, delete target/debug. If it has a live check, delete only target/debug/incremental, because the orchestrator needs the build for the live check and deletes target/debug after it. Then run \`du -sh target\` and apply the other size rules.
5. In docs/design-program/SPRINTS.md, fill this sprint's row: status, links to the spec, report, and test report, and "Target at end".
6. In docs/design-program/BACKLOG.md, ${status === 'done' ? `move ${args.backlog} to Done with sprint ${args.sprint}` : status === 'verified' ? `mark ${args.backlog} as "verified, live check pending"` : `mark ${args.backlog} as blocked`}, and add any follow-ups from the report to the list.
7. Stage only the files of this sprint (code, tests, docs) and make one local commit with the subject "${status === 'blocked' ? 'chore' : 'feat'}: design sprint ${args.sprint} ${args.slug.replace(/-/g, ' ')}". Do not push. Then write the short hash of that commit into the Commit cell of the SPRINTS.md row and make a second local commit with only that change, subject "docs: record design sprint ${args.sprint} commit". Do not amend.
Return the commit hash, the target size at the end, and the user guide (or the blocked failures).`,
  { label: `close-${args.sprint}`, phase: 'Close' }
)

return { mode: 'run', sprint: NAME, status, verdict, closing }
