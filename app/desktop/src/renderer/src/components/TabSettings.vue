<script setup lang="ts">
import type { Tab } from '@api/types'
import { openWebhooks, ownerOptions } from '../../../../../settings.js'
import { ref } from 'vue'
import { updateTab } from '../deck'
import { tr } from '../i18n'
import ModalDialog from './ModalDialog.vue'

const { tab } = defineProps<{ tab: Tab }>()
const emit = defineEmits<{ close: [] }>()
const name = ref(tab.name ?? '')
const owner = ref(tab.owner ?? '')
const autoYes = ref(!!tab.auto_yes)
const owners = ref(ownerOptions(owner.value))
const none = window.morndeck.language === 'ja' ? '指定なし' : 'None'
function refresh(destinations: { owner: string }[]): void {
  owners.value = ownerOptions(tab.owner ?? '', destinations)
  if (!owners.value.includes(owner.value)) owner.value = tab.owner ?? ''
}
const call = (body: object) => window.morndeck.call('/api/settings', body)
void call({ action: 'read' }).then((result) => {
  const { destinations } = result as { destinations?: { owner: string }[] }
  if (destinations) refresh(destinations)
})
const error = ref('')
const busy = ref(false)

function manage(): void {
  openWebhooks(call, window.morndeck.language, owner.value, refresh)
}
async function submit(): Promise<void> {
  if (busy.value) return
  busy.value = true
  const result = await updateTab({
    tab: tab.id,
    name: name.value.trim(),
    owner: owner.value.trim(),
    auto_yes: autoYes.value,
    confirm: tab.id,
  })
  busy.value = false
  if (result.ok) emit('close')
  else error.value = result.error.message
}
</script>

<template>
  <ModalDialog :title="tr('settings')" @close="emit('close')" @submit="submit">
    <label for="edit-name">{{ tr('nameOptional') }}</label>
    <input id="edit-name" v-model="name" maxlength="32" autocomplete="off" spellcheck="false" />
    <label for="edit-owner">Webhook (owner)</label>
    <select id="edit-owner" v-model="owner">
      <option value="">{{ none }}</option>
      <option v-for="o in owners" :key="o" :value="o">{{ o }}</option>
    </select>
    <button class="secondary manage-webhooks" type="button" @click="manage">Webhook…</button>
    <label class="check"><input v-model="autoYes" type="checkbox" />{{ tr('autoYes') }}</label>
    <p class="hint">{{ tr('autoYesHint') }}</p>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <div class="actions">
      <button type="button" class="secondary" @click="emit('close')">{{ tr('cancel') }}</button>
      <button type="submit" class="primary" :disabled="busy">
        {{ tr('save') }}
      </button>
    </div>
  </ModalDialog>
</template>
