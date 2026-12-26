import { fileURLToPath, URL } from 'node:url';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig, type ProxyOptions, type UserConfig } from 'vite';

/** `cargo run -p rusttavern` (default port 8000). */
const BACKEND = 'http://127.0.0.1:8000';

/**
 * Paths owned by the Rust server: the `/api/v1` façade, the legacy invoke
 * bridge, and host resources (character cards, avatars, backgrounds,
 * thumbnails). Keys are regular expressions (leading `^`) so `/characters`
 * does not swallow unrelated paths and `User Avatars` also matches its `%20`
 * encoding. App routes live in the hash, so they never collide with these.
 */
const proxy: Record<string, ProxyOptions> = {
  '^/api(?=/|$|\\?)': { target: BACKEND },
  '^/__tt(?=/|$|\\?)': { target: BACKEND },
  '^/characters(?=/|$|\\?)': { target: BACKEND },
  '^/User(?:%20| )?Avatars(?=/|$|\\?)': { target: BACKEND },
  '^/backgrounds(?=/|$|\\?)': { target: BACKEND },
  '^/thumbnail(?=/|$|\\?)': { target: BACKEND },
};

export default defineConfig({
  base: '/',
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  server: { port: 5173, proxy },
  // Vite assets live under `/_app/*` so they never collide with the Rust host's
  // `/assets/{*path}` user-asset route.
  build: { outDir: 'dist', assetsDir: '_app', target: 'es2022', emptyOutDir: true },
}) satisfies UserConfig;
