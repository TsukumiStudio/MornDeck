<script setup lang="ts">
import { APP_OWNER, type Tab } from '@api/types'
import { ref } from 'vue'
import { tabs, updateTab } from '../deck'
import { tr } from '../i18n'
import ModalDialog from './ModalDialog.vue'

const { tab } = defineProps<{ tab: Tab }>()
const emit = defineEmits<{ close: [] }>()
const name = ref(tab.name ?? '')
const owner = ref(tab.owner ?? '')
const autoYes = ref(!!tab.auto_yes)
const owners = [...new Set(tabs.value.map((t) => t.owner).filter(Boolean))]
const foreign = tab.owner && tab.owner !== APP_OWNER
const original = tab.name || tab.id
const typed = ref('')
const error = ref('')
const busy = ref(false)

async function submit(): Promise<void> {
  if (busy.value) return
  busy.value = true
  const result = await updateTab({
    tab: tab.id,
    name: name.value.trim(),
    owner: owner.value.trim(),
    auto_yes: autoYes.value,
    confirm: typed.value.trim(),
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
    <input
      id="edit-owner"
      v-model="owner"
      list="owners"
      maxlength="32"
      autocomplete="off"
      spellcheck="false"
    />
    <datalist id="owners">
      <option v-for="o in owners" :key="o ?? ''" :value="o ?? ''"></option>
    </datalist>
    <label class="check"><input v-model="autoYes" type="checkbox" />{{ tr('autoYes') }}</label>
    <p class="hint">{{ tr('autoYesHint') }}</p>
    <template v-if="foreign">
      <label for="confirm">{{ tr('closeConfirm', { name: original }) }}</label>
      <input id="confirm" v-model="typed" autocomplete="off" spellcheck="false" />
    </template>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <div class="actions">
      <button type="button" class="secondary" @click="emit('close')">{{ tr('cancel') }}</button>
      <button
        type="submit"
        class="primary"
        :disabled="busy || (!!foreign && typed.trim() !== original)"
      >
        {{ tr('save') }}
      </button>
    </div>
  </ModalDialog>
</template>
