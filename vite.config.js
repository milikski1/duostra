import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { resolve } from 'node:path';

export default defineConfig({
  root: 'web',
  plugins: [react(), tailwindcss()],
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    rollupOptions: { input: { main: resolve('web/index.html'), overlay: resolve('web/overlay.html') } }
  },
  // `npm run dev:web` hot-reloads the UI against a running backend (`npm start`).
  server: { port: 5173, proxy: { '/api': 'http://localhost:4848', '/auth': 'http://localhost:4848', '/pair': 'http://localhost:4848', '/ws': { target: 'ws://localhost:4848', ws: true } } }
});
