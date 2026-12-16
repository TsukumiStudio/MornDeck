<script setup lang="ts">
import { onMounted, ref } from 'vue'
import type { ConnectError } from '../../shared'
import { connect, start } from './deck'
import { bus } from './bus'
import { router } from './router'

const progress = ref('')
const ready = ref(false)

onMounted(async () => {
  window.morndeck.onUpdateProgress((text) => {
    progress.value = text
  })
  start((c) => {
    if (c.type === 'settings') void router.push({ name: 'connect' })
    else if (c.type === 'open') void router.push({ name: 'tab', params: { id: c.tab } })
    else bus.command = c.type
  })
  const url = await window.morndeck.savedUrl()
  let reason: ConnectError | undefined
  if (url) {
    const r = await connect(url)
    if (!r.ok) reason = r.reason
  }
  if (!url || reason) await router.replace({ name: 'connect', query: reason ? { reason } : {} })
  ready.value = true
})
</script>

<template>
  <RouterView v-if="ready" />
  <div v-if="progress" class="update-progress" role="status">{{ progress }}</div>
</template>

<style scoped>
.update-progress {
  position: fixed;
  z-index: 10;
  top: var(--panel);
  left: 50%;
  transform: translateX(-50%);
  padding: var(--gap) var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--gap);
  background: var(--bg);
  color: var(--text);
  box-shadow: 0 4px 16px rgb(0 0 0 / 14%);
  pointer-events: none;
}
</style>
