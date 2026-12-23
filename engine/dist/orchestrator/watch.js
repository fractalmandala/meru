import { watch } from 'node:fs';
import path from 'node:path';
/** Debounced recursive watcher over `src/` for .svelte changes; calls back with project-relative files. */
export function watchSources(root, onChange, debounceMs = 120) {
    const pending = new Set();
    let timer;
    const w = watch(path.join(root, 'src'), { recursive: true }, (_ev, name) => {
        if (!name || !String(name).endsWith('.svelte'))
            return;
        pending.add(path.join('src', String(name)).split(path.sep).join('/'));
        clearTimeout(timer);
        timer = setTimeout(() => {
            const files = [...pending];
            pending.clear();
            onChange(files);
        }, debounceMs);
    });
    return () => {
        clearTimeout(timer);
        w.close();
    };
}
