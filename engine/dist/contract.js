/**
 * The wire/ref contracts, mirrored from the upstream contract files (kept as parse-only copies in reference/) so this package is
 * self-contained: it runs inside a user's project and imports nothing from outside this package.
 *
 * KEEP IN SYNC with, and checked by `test/contract-sync.test.ts` against:
 *  - reference/shared-types.ts         (Fs, FsI, FsU, Ref, Layer)
 *  - reference/bridge-protocol.ts      (MARK_ATTR, Tool, StylePatch, PinSpec, BridgeMessage, HostCommand, parseLoc, refName, refFile)
 * The only allowed divergence is `EXTENSIONS` below.
 */
/**
 * Deliberate extensions over the scaffold (the sync test allows exactly these):
 *  - MARK_ATTR.fsc: usage chain handed down when a component instance is itself
 *    a top element of another component.
 */
export const EXTENSIONS = { MARK_ATTR: ['fsc'] };
export const MARK_ATTR = {
    /** `file:line:col` — where the element's half-open tag is written */
    fs: 'data-fs',
    /** `Name|file:line:col` — the component instance that rendered it */
    fsi: 'data-fsi',
    /** `Ref1 Ref2 …` — where the component is used, outermost first */
    fsu: 'data-fsu',
    /** the frame is showing one component in isolation */
    iso: 'data-fs-iso',
    /** temporary, while probing which element sits under an embed */
    probe: 'data-fs-probe',
    /** incremented to force a restyle when the injected stylesheet must re-apply */
    kick: '--fs-kick',
    fsc: 'data-fsc'
};
/** `file:line:col` → `{file, line, col}`. Tolerates a `Name|` prefix. */
export function parseLoc(loc) {
    if (!loc)
        return null;
    const bare = loc.includes('|') ? loc.slice(loc.indexOf('|') + 1) : loc;
    const m = /^(.*):(\d+):(\d+)$/.exec(bare);
    if (!m)
        return null;
    return { file: m[1], line: Number(m[2]), col: Number(m[3]) };
}
/** The `Name` of a `Name|file:line:col` ref, or null. */
export function refName(ref) {
    if (!ref || !ref.includes('|'))
        return null;
    return ref.slice(0, ref.indexOf('|'));
}
/** `file:line:col` → `file`, dropping the numbers. */
export function refFile(ref) {
    const loc = parseLoc(ref);
    return loc ? loc.file : null;
}
export function formatLoc(file, line, col) {
    return `${file}:${line}:${col}`;
}
export function isBridgeMessage(data) {
    if (!data || typeof data !== 'object')
        return false;
    const d = data;
    return d.__surface === true && typeof d.t === 'string';
}
export function isHostCommand(data) {
    if (!data || typeof data !== 'object')
        return false;
    return data.__surface === true;
}
