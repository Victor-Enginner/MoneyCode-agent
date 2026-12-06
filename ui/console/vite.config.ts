// SPDX-License-Identifier: Apache-2.0
// Build do Console servido pelo core em http://127.0.0.1:8791/console (ADR 0008).
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  base: '/console/',
  plugins: [react(), tailwindcss()],
  server: { proxy: { '/api': 'http://127.0.0.1:8791' } },
  build: { outDir: 'dist', emptyOutDir: true, sourcemap: false },
});
