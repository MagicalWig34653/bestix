import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { fileURLToPath, URL } from 'node:url';

// Builds into dist/, which the Rust binary embeds and serves.
export default defineConfig({
  plugins: [svelte(), tailwindcss()],
  resolve: { alias: { $lib: fileURLToPath(new URL('./src/lib', import.meta.url)) } },
  server: {
    // Development: the API comes from the locally running service.
    proxy: { '/api': process.env.BESTIX_DEV_BACKEND ?? 'http://127.0.0.1:8080' },
  },
});
