<script setup lang="ts">
import type { Tab } from '@api/types'
import { computed } from 'vue'
import { tabTitle } from '../tabs'

const props = defineProps<{ tab: Tab }>()

/** 同じエージェントのタブどうしも見分けられるよう、色は名前から決める */
const tone = computed(() => {
  if (!props.tab.agent) return 'shell'
  let h = 2166136261
  for (const ch of tabTitle(props.tab)) h = Math.imul(h ^ ch.codePointAt(0)!, 16777619) >>> 0
  return `c${h % 6}`
})
const letter = computed(() => [...tabTitle(props.tab)][0]?.toUpperCase())
</script>

<template>
  <span class="avatar" :class="tone" aria-hidden="true">{{ letter }}</span>
</template>
