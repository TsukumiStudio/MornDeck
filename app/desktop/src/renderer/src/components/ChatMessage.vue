<script setup lang="ts">
import type { Message } from '@api/types'
import { computed } from 'vue'
import { tr } from '../i18n'
import { MarkdownText } from '../markdown'
import { clock, questionText } from '../tabs'

const props = defineProps<{ message: Message; same: boolean }>()

const user = computed(() => props.message.role === 'user')
const question = computed(() =>
  props.message.kind === 'choose' ? questionText(props.message.question).title : '',
)
const via = computed(() => {
  if (!user.value) return ''
  if (props.message.source === 'terminal') return tr('viaTerminal')
  return props.message.source === 'api' ? tr('viaApi') : ''
})
</script>

<template>
  <article class="row" :class="[user ? 'user' : 'agent', { same }]">
    <div class="bubble">
      <span v-if="question" class="q">{{ question }}</span>
      <template v-if="user">{{ message.text }}</template>
      <pre v-else-if="message.kind === 'shell'">{{ message.text }}</pre>
      <MarkdownText v-else :text="String(message.text ?? '')" />
    </div>
    <p class="meta">
      {{ clock(message.time) }}<template v-if="via"> · {{ via }}</template>
    </p>
  </article>
</template>
