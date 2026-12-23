declare module '@sveltejs/vite-plugin-svelte' {
  import type { PluginOption } from 'vite'
  export function svelte(options?: Record<string, unknown>): PluginOption
  export function vitePreprocess(options?: Record<string, unknown>): unknown
}

declare module '@sveltejs/kit/vite' {
  import type { PluginOption } from 'vite'
  export function sveltekit(options?: Record<string, unknown>): Promise<PluginOption[]> | PluginOption[]
}
