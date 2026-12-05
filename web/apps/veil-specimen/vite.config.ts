import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

export default defineConfig({
  base: './',
  plugins: [svelte()],
  server: {
    host: '127.0.0.1',
    port: 5176,
    strictPort: true,
  },
  resolve: {
    alias: {
      $core: fileURLToPath(new URL('./src/core', import.meta.url)),
    },
  },
});
