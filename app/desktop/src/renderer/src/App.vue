<script setup lang="ts">
import { onMounted, ref } from 'vue'
import type { ConnectError } from '../../shared'
import { connect, start } from './deck'
import { bus } from './bus'
import { router } from './router'

const ready = ref(false)

onMounted(async () => {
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
</template>
