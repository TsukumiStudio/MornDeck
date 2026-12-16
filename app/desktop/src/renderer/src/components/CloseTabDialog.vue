<script setup lang="ts">
import { APP_OWNER, type Tab } from '@api/types'
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { closeTab } from '../deck'
import { tr } from '../i18n'
import { tabTitle } from '../tabs'
import ModalDialog from './ModalDialog.vue'

const props = defineProps<{ tab: Tab }>()
const emit = defineEmits<{ close: [] }>()
const router = useRouter()
const error = ref('')
const busy = ref(false)
const name = computed(() => tabTitle(props.tab))
const foreign = computed(() => !!props.tab.owner && props.tab.owner !== APP_OWNER)

async function submit(): Promise<void> {
  if (busy.value) return
  busy.value = true
  const v = await closeTab(props.tab.id)
  busy.value = false
  if (!v.ok) {
    error.value = v.error.message
    return
  }
  emit('close')
  void router.replace({ name: 'home' })
}
</script>

<template>
  <ModalDialog :title="tr('closeTitle', { name })" @close="emit('close')" @submit="submit">
    <p v-if="foreign">{{ tr('closeForeign', { owner: tab.owner ?? '' }) }}</p>
    <p>{{ tr('closeBody') }}</p>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <div class="actions">
      <button type="button" class="secondary" autofocus @click="emit('close')">
        {{ tr('cancel') }}
      </button>
      <button type="submit" class="danger" :disabled="busy">
        {{ tr('closeTab') }}
      </button>
    </div>
  </ModalDialog>
</template>
