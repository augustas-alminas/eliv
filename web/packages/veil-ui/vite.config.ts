import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

// Controls are `.svelte.ts` classes whose state is runes; the test run needs the compiler that makes them state.
export default defineConfig({ plugins: [svelte()] });
