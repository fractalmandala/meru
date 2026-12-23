#!/usr/bin/env node
// Converts the theme sets in docs/themes-raw into Meru theme files in assets/themes.
//
// Usage:
//   node scripts/themes/convert-raw-themes.mjs              write assets/themes
//   node scripts/themes/convert-raw-themes.mjs --check      compare assets/themes with a new conversion
//   node scripts/themes/convert-raw-themes.mjs --install [--dir <path>]
//   node scripts/themes/convert-raw-themes.mjs --uninstall [--dir <path>]
//
// Only Node built-in modules are used.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const RAW_DIR = path.join(ROOT, 'docs', 'themes-raw');
const OUT_DIR = path.join(ROOT, 'assets', 'themes');
const SCRIPT = 'scripts/themes/convert-raw-themes.mjs';
const EXPECTED = { base16: 338, fracta: 38, vecta: 76 };
const TOTAL = 452;
const MIN_CONTRAST = 4.5;

// OKLCH helpers --------------------------------------------------------------------------------

/** Reads `oklch(L% C H)` or `oklch(L C H)` into { l, c, h } with l in 0..1. */
function parseOklch(text) {
  const m = /^oklch\(\s*([\d.]+)(%?)\s+([\d.]+)\s+([\d.]+)\s*\)$/.exec(text);
  if (!m) throw new Error(`cannot read the OKLCH value ${text}`);
  const l = Number(m[1]) / (m[2] ? 100 : 1);
  return { l, c: Number(m[3]), h: Number(m[4]) };
}

function toOklab({ l, c, h }) {
  const rad = (h * Math.PI) / 180;
  return { l, a: c * Math.cos(rad), b: c * Math.sin(rad) };
}

/** OKLab to an sRGB `#rrggbb` code, with each channel clamped to the sRGB range. */
function oklabToHex({ l, a, b }) {
  const l_ = l + 0.3963377774 * a + 0.2158037573 * b;
  const m_ = l - 0.1055613458 * a - 0.0638541728 * b;
  const s_ = l - 0.0894841775 * a - 1.291485548 * b;
  const [L, M, S] = [l_ ** 3, m_ ** 3, s_ ** 3];
  const linear = [
    4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S,
    -1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S,
    -0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S,
  ];
  return (
    '#' +
    linear
      .map((x) => {
        const v = x <= 0.0031308 ? 12.92 * x : 1.055 * Math.max(x, 0) ** (1 / 2.4) - 0.055;
        const byte = Math.round(Math.min(1, Math.max(0, v)) * 255);
        return byte.toString(16).padStart(2, '0');
      })
      .join('')
  );
}

/** shift(x, d): adds `d` to the OKLCH lightness of `x`. */
function shift(color, d) {
  if (!color) return undefined;
  const lch = parseOklch(color.oklch);
  return oklabToHex(toOklab({ ...lch, l: Math.min(1, Math.max(0, lch.l + d)) }));
}

/** mix(x, y, t): mixes `x` and `y` in OKLab, with `t` the share of `y`. */
function mix(x, y, t) {
  if (!x || !y) return undefined;
  const p = toOklab(parseOklch(x.oklch));
  const q = toOklab(parseOklch(y.oklch));
  return oklabToHex({
    l: p.l + (q.l - p.l) * t,
    a: p.a + (q.a - p.a) * t,
    b: p.b + (q.b - p.b) * t,
  });
}

function luminance(hex) {
  const channel = (i) => {
    const v = parseInt(hex.slice(1 + i * 2, 3 + i * 2), 16) / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(0) + 0.7152 * channel(1) + 0.0722 * channel(2);
}

function contrast(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

// Mapping tables -------------------------------------------------------------------------------

/** The colors of a theme by name. A missing name gives `undefined`. */
function colorsByName(theme) {
  const byName = new Map(theme.colors.map((c) => [c.name, c]));
  const hex = (name) => byName.get(name)?.hex?.toLowerCase();
  return { get: (name) => byName.get(name), hex };
}

function base16Colors(theme, dark) {
  const { get, hex } = colorsByName(theme);
  return {
    frame: dark ? shift(get('base00'), -0.03) : hex('base01'),
    card: hex('base00'),
    popup: dark ? hex('base01') : hex('base00'),
    text: hex('base05'),
    textMuted: hex('base04'),
    textDim: hex('base03'),
    accent: hex('base0D'),
    accentFill: hex('base0D'),
    selection: hex('base02'),
    error: hex('base08'),
    warning: hex('base0A'),
    gutter: { normal: hex('base03'), current: hex('base05') },
    git: {
      modified: hex('base0E'),
      added: hex('base0B'),
      deleted: hex('base08'),
      conflict: hex('base09'),
      untracked: hex('base0C'),
    },
    diff: { modified: hex('base0E'), added: hex('base0B'), deleted: hex('base08') },
    syntax: {
      text: hex('base05'),
      keyword: hex('base0E'),
      type: hex('base0A'),
      string: hex('base0B'),
      number: hex('base09'),
      comment: hex('base03'),
      function: hex('base0D'),
      decorator: hex('base0C'),
      property: hex('base08'),
      interpolation: hex('base0F'),
      variable: hex('base08'),
      parameter: hex('base09'),
      constant: hex('base09'),
      namespace: hex('base0A'),
      builtin: hex('base0C'),
      operator: hex('base05'),
      tag: hex('base08'),
      attribute: hex('base0A'),
      escape: hex('base0C'),
    },
    ansi: {
      black: hex('base00'),
      red: hex('base08'),
      green: hex('base0B'),
      yellow: hex('base0A'),
      blue: hex('base0D'),
      magenta: hex('base0E'),
      cyan: hex('base0C'),
      white: hex('base05'),
      brightBlack: hex('base03'),
      brightRed: hex('base08'),
      brightGreen: hex('base0B'),
      brightYellow: hex('base0A'),
      brightBlue: hex('base0D'),
      brightMagenta: hex('base0E'),
      brightCyan: hex('base0C'),
      brightWhite: hex('base07'),
    },
  };
}

function fractaColors(theme, dark) {
  const { get, hex } = colorsByName(theme);
  return {
    frame: hex('alt'),
    card: hex('bg'),
    popup: dark ? shift(get('bg'), 0.04) : hex('bg'),
    text: hex('fg'),
    textMuted: mix(get('fg'), get('comment'), 0.5),
    textDim: hex('comment'),
    accent: hex('accent'),
    accentFill: hex('accent'),
    selection: hex('sel'),
    gutter: { normal: hex('comment'), current: hex('fg') },
    syntax: {
      text: hex('fg'),
      keyword: hex('key'),
      type: hex('type'),
      string: hex('str'),
      number: hex('num'),
      comment: hex('comment'),
      function: hex('fn'),
      decorator: hex('fn'),
      property: hex('prop'),
      interpolation: hex('accent'),
      constant: hex('num'),
      namespace: hex('type'),
      builtin: hex('type'),
      operator: hex('op'),
      attribute: hex('prop'),
      escape: hex('num'),
    },
  };
}

function vectaColors(theme) {
  const { hex } = colorsByName(theme);
  return {
    frame: hex('bg-sunken'),
    card: hex('bg'),
    popup: hex('bg-popover'),
    text: hex('text-primary'),
    textMuted: hex('text-secondary'),
    textDim: hex('text-muted'),
    accent: hex('theme-color'),
    accentFill: hex('theme-color-alt'),
    selection: hex('state-selected'),
    error: hex('danger'),
    warning: hex('warning'),
    gutter: { normal: hex('text-muted'), current: hex('text-secondary') },
    git: {
      modified: hex('info'),
      added: hex('success'),
      deleted: hex('danger'),
      conflict: hex('warning'),
      untracked: hex('success'),
    },
    diff: { modified: hex('info'), added: hex('success'), deleted: hex('danger') },
    syntax: {
      text: hex('text-primary'),
      keyword: hex('theme-color'),
      type: hex('theme-color-alt'),
      string: hex('success'),
      number: hex('warning'),
      comment: hex('text-muted'),
      function: hex('info'),
      decorator: hex('theme-color-sub'),
      property: hex('text-secondary'),
      interpolation: hex('theme-color'),
    },
  };
}

const SETS = [
  {
    key: 'base16',
    file: 'themesBase16.json',
    label: 'Base16',
    id: (id) => id,
    colors: base16Colors,
  },
  {
    key: 'fracta',
    file: 'themesFracta.json',
    label: 'Fracta',
    id: (id) => id,
    colors: fractaColors,
  },
  {
    key: 'vecta',
    file: 'themesVecta.json',
    label: 'Vecta',
    id: (id) => id.replace(/^theme-/, 'vecta-'),
    colors: vectaColors,
  },
];

/** Removes the keys without a value, and the groups that become empty. */
function prune(colors) {
  const out = {};
  for (const [key, value] of Object.entries(colors)) {
    if (value === undefined) continue;
    if (typeof value === 'object') {
      const group = prune(value);
      if (Object.keys(group).length > 0) out[key] = group;
    } else {
      out[key] = value;
    }
  }
  return out;
}

// Conversion -----------------------------------------------------------------------------------

/** Converts all sets. Gives the files ({ id, name, text, colors }) and the contrast warnings. */
function convert() {
  const files = [];
  const warnings = [];
  for (const set of SETS) {
    const raw = JSON.parse(fs.readFileSync(path.join(RAW_DIR, set.file), 'utf8'));
    for (const theme of raw.themes) {
      const dark = theme.mode === 'dark';
      const id = set.id(theme.id);
      const name = `${set.label} ${theme.name}`;
      const colors = prune(set.colors(theme, dark));
      const body = JSON.stringify({ name, dark, colors }, null, 2);
      const text =
        `// Generated by ${SCRIPT} from docs/themes-raw/${set.file}. ` +
        'Do not edit this file: run the converter again.\n' +
        body +
        '\n';
      if (colors.text && colors.card) {
        const ratio = contrast(colors.text, colors.card);
        if (ratio < MIN_CONTRAST) {
          warnings.push(
            `${name}: the contrast of text ${colors.text} on card ${colors.card} is ` +
              `${ratio.toFixed(2)} to 1, less than ${MIN_CONTRAST} to 1`,
          );
        }
      }
      files.push({ set: set.key, id, name, dark, text, colors });
    }
  }
  return { files, warnings };
}

/** Problems with the files as a whole: the count, unique IDs, and `#rrggbb` colors. */
function validate(files) {
  const problems = [];
  if (files.length !== TOTAL) problems.push(`${files.length} themes, not ${TOTAL}`);
  for (const [key, count] of Object.entries(EXPECTED)) {
    const n = files.filter((f) => f.set === key).length;
    if (n !== count) problems.push(`${n} ${key} themes, not ${count}`);
  }
  const ids = new Set();
  const names = new Set();
  for (const file of files) {
    if (ids.has(file.id)) problems.push(`the ID ${file.id} is not unique`);
    if (names.has(file.name)) problems.push(`the name ${file.name} is not unique`);
    if (!/^(base16|fracta|vecta)-[a-z0-9-]+$/.test(file.id)) {
      problems.push(`the ID ${file.id} has an unexpected form`);
    }
    ids.add(file.id);
    names.add(file.name);
    const walk = (value, where) => {
      for (const [key, v] of Object.entries(value)) {
        if (typeof v === 'object') walk(v, `${where}.${key}`);
        else if (!/^#[0-9a-f]{6}$/.test(v)) problems.push(`${file.id}: ${where}.${key} is ${v}`);
      }
    };
    walk(file.colors, 'colors');
  }
  return problems;
}

// Commands -------------------------------------------------------------------------------------

function defaultThemesDir() {
  if (process.platform === 'darwin') {
    // Meru's config folder (crates/winc-config/src/files.rs: user_config_dir), not the old Winc one
    return path.join(os.homedir(), 'Library', 'Application Support', 'meru', 'themes');
  }
  return undefined;
}

function themesDir(args) {
  const at = args.indexOf('--dir');
  if (at >= 0) {
    const dir = args[at + 1];
    if (!dir) fail('--dir needs a path.');
    return path.resolve(dir);
  }
  const dir = defaultThemesDir();
  if (!dir) fail('On this platform, --install and --uninstall need --dir <path>.');
  return dir;
}

function fail(message) {
  console.error(message);
  process.exit(1);
}

function printWarnings(warnings) {
  for (const warning of warnings) console.warn(`warning: ${warning}`);
}

function write() {
  const { files, warnings } = convert();
  const problems = validate(files);
  if (problems.length > 0) fail(problems.join('\n'));
  printWarnings(warnings);
  fs.mkdirSync(OUT_DIR, { recursive: true });
  const names = new Set(files.map((f) => `${f.id}.json`));
  for (const entry of fs.readdirSync(OUT_DIR)) {
    if (entry.endsWith('.json') && !names.has(entry)) fs.unlinkSync(path.join(OUT_DIR, entry));
  }
  for (const file of files) fs.writeFileSync(path.join(OUT_DIR, `${file.id}.json`), file.text);
  console.log(`Wrote ${files.length} themes to ${path.relative(ROOT, OUT_DIR)}`);
}

function check() {
  const { files } = convert();
  const problems = validate(files);
  const present = fs.existsSync(OUT_DIR)
    ? fs.readdirSync(OUT_DIR).filter((entry) => entry.endsWith('.json'))
    : [];
  const expected = new Map(files.map((f) => [`${f.id}.json`, f.text]));
  for (const [name, text] of expected) {
    const file = path.join(OUT_DIR, name);
    if (!fs.existsSync(file)) problems.push(`missing: ${name}`);
    else if (fs.readFileSync(file, 'utf8') !== text) problems.push(`different: ${name}`);
  }
  for (const name of present) {
    if (!expected.has(name)) problems.push(`extra: ${name}`);
  }
  if (problems.length > 0) fail(problems.join('\n'));
  console.log(`${files.length} themes match`);
}

function install(args) {
  const dir = themesDir(args);
  const { files } = convert();
  fs.mkdirSync(dir, { recursive: true });
  let copied = 0;
  for (const file of files) {
    const name = `${file.id}.json`;
    fs.copyFileSync(path.join(OUT_DIR, name), path.join(dir, name));
    copied += 1;
  }
  console.log(`Copied ${copied} themes to ${dir}`);
}

function uninstall(args) {
  const dir = themesDir(args);
  const { files } = convert();
  let deleted = 0;
  for (const file of files) {
    const target = path.join(dir, `${file.id}.json`);
    if (fs.existsSync(target)) {
      fs.unlinkSync(target);
      deleted += 1;
    }
  }
  console.log(`Deleted ${deleted} themes from ${dir}`);
}

const args = process.argv.slice(2);
if (args.includes('--check')) check();
else if (args.includes('--install')) install(args);
else if (args.includes('--uninstall')) uninstall(args);
else if (args.length === 0) write();
else fail(`Unknown arguments: ${args.join(' ')}`);
