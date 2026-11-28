import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

export default defineConfig({
  base: './',
  plugins: [svelte()],
  server: {
    port: 5175,
    strictPort: true,
    // The daemon answers only requests naming its own host and origin.
    proxy: {
      '/api': {
        target: 'http://127.0.0.1:7420',
        changeOrigin: true,
        headers: { origin: 'http://127.0.0.1:7420' },
      },
      '/ws': {
        target: 'ws://127.0.0.1:7420',
        ws: true,
        changeOrigin: true,
        headers: { origin: 'http://127.0.0.1:7420' },
      },
    },
  },
  resolve: {
    alias: {
      $core: fileURLToPath(new URL('./src/core', import.meta.url)),
    },
  },
});
