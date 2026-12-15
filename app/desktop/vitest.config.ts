import vue from '@vitejs/plugin-vue'
import { resolve } from 'node:path'
import { defineConfig } from 'vitest/config'

export default defineConfig({
  plugins: [vue()],
  resolve: { alias: { '@api': resolve(import.meta.dirname, '../../api') } },
  test: { include: ['tests/**/*.test.ts'] },
})
