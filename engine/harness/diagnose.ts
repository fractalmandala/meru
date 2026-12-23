/**
 * Turns a raw loading error (from the harness or the dev server) into a short hint the user can act on.
 * Pure and dependency-free: the Taksha UI imports it too. Patterns are general (Vite, Svelte, Sass, PostCSS, Node
 * resolution messages), never specific to one library.
 */

export type Stage = 'folder' | 'project' | 'deps' | 'safety' | 'dev' | 'style' | 'wrapper' | 'component'
export type Phase = 'import' | 'mount' | 'runtime'
export type Action = 'open-file' | 'remove-style' | 'clear-wrapper' | 'edit-setup' | 'install' | 'show-log' | 'retry' | 'library-mode' | 'demo-props'

export interface Diagnosis {
  /** one line: what went wrong */
  title: string
  /** one or two sentences: what the user can do */
  hint: string
  /** the most useful action first */
  actions: Action[]
}

interface Rule {
  test: RegExp
  diagnose: (m: RegExpMatchArray, stage: Stage) => Diagnosis
}

const RULES: Rule[] = [
  {
    test: /\$app\/(state|stores|navigation|environment|paths|forms|server)/,
    diagnose: (m) => ({
      title: `Uses SvelteKit's $app/${m[1]}, which only exists inside a route`,
      hint: 'This component needs a SvelteKit page around it. Open the project in Library mode (⌘3) to see it on a real page, or give it a wrapper that provides what it reads.',
      actions: ['library-mode', 'open-file']
    })
  },
  {
    test: /Failed to resolve import ["']([^"']+)["']/,
    diagnose: (m) => {
      const spec = m[1]!
      const relative = spec.startsWith('.') || spec.startsWith('/')
      const alias = spec.startsWith('$') || spec.startsWith('#') || spec.startsWith('~')
      if (relative) return {
        title: `Imports a file that does not exist: "${spec}"`,
        hint: 'The path does not point at a file from where it is imported. Fix the import, or restore the file.',
        actions: ['open-file', 'retry']
      }
      return {
        title: `Cannot find "${spec}"`,
        hint: alias
          ? `"${spec}" goes through an alias. Either the file it points to does not exist, or the project root is not the folder whose Vite config or package.json "imports" defines the alias.`
          : `"${spec}" is not installed in this project. Add it to the project's dependencies and install, or check that the project root is right.`,
        actions: alias ? ['open-file', 'edit-setup'] : ['install', 'open-file']
      }
    }
  },
  {
    test: /Cannot find (?:module|package) ['"]([^'"]+)['"]/,
    diagnose: (m) => ({
      title: `Cannot find "${m[1]}"`,
      hint: 'A dependency is missing. Install the project\'s dependencies, then retry.',
      actions: ['install', 'retry']
    })
  },
  {
    test: /\[(sass|scss|less|postcss|stylus)\]|Sass|SassError|Tabs and spaces may not be mixed|expected selector|CssSyntaxError/i,
    diagnose: (_m, stage) => ({
      title: 'This stylesheet does not compile',
      hint: stage === 'style'
        ? 'Fix the file at the line shown, or remove it from Global styles. The other styles and components still load.'
        : 'A <style> block or stylesheet this file imports does not compile. Fix it at the line shown.',
      actions: stage === 'style' ? ['open-file', 'remove-style', 'retry'] : ['open-file', 'retry']
    })
  },
  {
    test: /props_invalid|missing_props|required prop|prop .* is required/i,
    diagnose: () => ({
      title: 'A required prop was not given',
      hint: 'Set demo props for this component so it has what it needs to render.',
      actions: ['demo-props', 'open-file']
    })
  },
  {
    test: /getContext\(|context (?:was )?(?:not|never) (?:set|provided)|missing context/i,
    diagnose: () => ({
      title: 'Needs a context that nothing provided',
      hint: 'This component reads a context its parent normally sets. Choose a wrapper component that provides it.',
      actions: ['edit-setup', 'open-file']
    })
  },
  {
    // compound components: Tooltip.Trigger, Menu.Item, … render only inside their root
    test: /must be (?:used|rendered|placed) (?:within|inside|in) (?:an? )?([\w.<>-]+)|outside (?:of )?(?:an? )?<?([\w.]+)>?|Context ["']([^"']+)["'] not found/i,
    diagnose: (m) => {
      const parent = m[1] ?? m[2] ?? m[3]
      return {
        title: `A part that only works inside ${parent}`,
        hint: `This file is a piece of a compound component and needs its ${parent} around it. Exclude such parts from the canvas (Edit setup → Exclude), or choose a wrapper that renders ${parent}.`,
        actions: ['edit-setup', 'open-file']
      }
    }
  },
  {
    test: /\$\$props\.(\w+) is not iterable/,
    diagnose: (m) => ({
      title: `Needs a "${m[1]}" prop`,
      hint: `"${m[1]}" was not given, so there is nothing to loop over. Set demo props for this component.`,
      actions: ['demo-props', 'open-file']
    })
  },
  {
    test: /Cannot (?:read|set) properties of (?:undefined|null) \((?:reading|setting) '([^']+)'\)|(\w+) is (?:undefined|not defined)|undefined is not iterable/,
    diagnose: (m) => ({
      title: m[1] || m[2] ? `Used "${m[1] ?? m[2]}" on something that was not there` : 'Looped over something that was not there',
      hint: 'Usually a prop that was not given, or a context nothing provided. Set demo props for this component, or a wrapper that provides its context.',
      actions: ['demo-props', 'edit-setup', 'open-file']
    })
  },
  {
    test: /Unknown file extension|No loader is configured|Unexpected token|Expected [^ ]+ but found|ParseError|parse error/i,
    diagnose: (_m, stage) => ({
      title: stage === 'style' ? 'This stylesheet cannot be parsed' : 'This file cannot be parsed',
      hint: 'The project may need a preprocessor its Vite config does not set up, or the file has a syntax error at the line shown.',
      actions: ['open-file', 'retry']
    })
  },
  {
    test: /EADDRINUSE|address already in use/i,
    diagnose: () => ({
      title: 'The dev server port was taken',
      hint: 'Retry; Taksha picks another port.',
      actions: ['retry', 'show-log']
    })
  },
  {
    test: /failed to load config|vite\.config/i,
    diagnose: () => ({
      title: "The project's Vite config failed to load",
      hint: 'The error is in the project\'s own vite.config. Check the log, fix the config, then retry.',
      actions: ['show-log', 'retry']
    })
  }
]

const FALLBACK: Record<Stage, Diagnosis> = {
  folder: { title: 'The components folder cannot be used', hint: 'Choose another folder.', actions: ['edit-setup'] },
  project: { title: 'The project root cannot be used', hint: 'Choose the folder with the package.json that lists svelte and vite.', actions: ['edit-setup'] },
  deps: { title: 'Dependencies are not installed', hint: 'Install them, then retry.', actions: ['install', 'retry'] },
  safety: { title: 'This project has uncommitted changes', hint: 'Edits are drafts until you save, but confirm before loading.', actions: ['edit-setup'] },
  dev: { title: "The project's dev server did not start", hint: 'Check the log, fix the problem, then retry.', actions: ['show-log', 'retry'] },
  style: { title: 'This stylesheet failed to load', hint: 'Fix it, or remove it from Global styles. Everything else still loads.', actions: ['open-file', 'remove-style', 'retry'] },
  wrapper: { title: 'The wrapper component failed', hint: 'Cards render without it until it is fixed. Fix it, or clear the wrapper.', actions: ['open-file', 'clear-wrapper', 'retry'] },
  component: { title: 'This component failed to render', hint: 'Open the file to see the error in context.', actions: ['open-file', 'retry'] }
}

/** components fail differently by phase: compiling, mounting, or later (timers, effects, events: no card to blame) */
const COMPONENT_FALLBACK: Record<Phase, Diagnosis> = {
  import: { title: 'This component does not compile', hint: 'Fix the error at the line shown; the other components still load.', actions: ['open-file', 'retry'] },
  mount: FALLBACK.component,
  runtime: { title: 'An error was thrown after rendering', hint: 'Something in the library threw from a timer, effect or event handler. The message names the cause; reload after fixing it.', actions: ['retry'] }
}

export function classify(message: string, stage: Stage, phase?: Phase): Diagnosis {
  for (const rule of RULES) {
    const m = message.match(rule.test)
    if (m) return rule.diagnose(m, stage)
  }
  return stage === 'component' && phase ? COMPONENT_FALLBACK[phase] : FALLBACK[stage]
}
