<script setup lang="ts">
import type { Tab } from '@api/types'
import { tr } from '../i18n'
import { previewOf, shortTime, tabTitle } from '../tabs'
import StateChip from './StateChip.vue'
import TabAvatar from './TabAvatar.vue'

defineProps<{ tab: Tab; current: boolean }>()
</script>

<template>
  <RouterLink
    class="tab"
    :to="{ name: 'tab', params: { id: tab.id } }"
    :aria-current="current ? 'page' : undefined"
    draggable="false"
  >
    <TabAvatar :tab="tab" />
    <span class="tab-name">{{ tabTitle(tab) }}</span>
    <span class="tab-time">{{ shortTime(tab.last?.time ?? tab.last_used) }}</span>
    <span class="tab-preview">{{ previewOf(tab) }}</span>
    <span class="tab-meta">
      <StateChip :state="tab.state ?? (tab.busy ? 'working' : null)" />
      <span v-if="tab.unread && !current" class="unread" role="img" :aria-label="tr('unread')" />
    </span>
  </RouterLink>
</template>
