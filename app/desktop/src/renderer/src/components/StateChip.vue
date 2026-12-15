<script setup lang="ts">
import type { TabState } from '@api/types'
import { stateText } from '../i18n'

defineProps<{ state?: TabState | null }>()
</script>

<template>
  <span class="state" :class="state ?? 'shell'">{{ stateText(state) }}</span>
</template>
