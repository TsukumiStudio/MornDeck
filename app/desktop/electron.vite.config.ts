import vue from '@vitejs/plugin-vue'
import { resolve } from 'node:path'
import { defineConfig } from 'electron-vite'

const alias = { '@api': resolve(import.meta.dirname, '../../api') }

export default defineConfig({
  main: { resolve: { alias }, build: { externalizeDeps: true } },
  // sandbox の preload は CommonJS だけを読める
  preload: {
    resolve: { alias },
    build: { rollupOptions: { output: { format: 'cjs', entryFileNames: '[name].cjs' } } },
  },
  renderer: { resolve: { alias }, plugins: [vue()] },
})
