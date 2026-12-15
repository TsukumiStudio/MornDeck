<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { folders, openTab } from '../deck'
import { tr } from '../i18n'
import ModalDialog from './ModalDialog.vue'

const emit = defineEmits<{ close: [] }>()
const router = useRouter()
const cwd = ref('')
const agent = ref('claude')
const name = ref('')
const autoYes = ref(true)
const known = ref<string[]>([])
const error = ref('')
const busy = ref(false)
const agents = ['claude', 'codex', 'copilot', 'shell']

onMounted(async () => {
  const v = await folders()
  if (!v.ok) return
  known.value = v.folders
  cwd.value ||= v.folders[0] ?? v.home ?? ''
})

async function submit(): Promise<void> {
  if (busy.value) return
  busy.value = true
  const v = await openTab({
    cwd: cwd.value,
    agent: agent.value,
    name: name.value,
    auto_yes: autoYes.value,
  })
  busy.value = false
  if (!v.ok) {
    error.value = v.error.message
    return
  }
  emit('close')
  if (v.tab) void router.push({ name: 'tab', params: { id: v.tab.id } })
}
</script>

<template>
  <ModalDialog :title="tr('newTab')" @close="emit('close')" @submit="submit">
    <label for="cwd">{{ tr('folder') }}</label>
    <input id="cwd" v-model="cwd" list="folders" required autocomplete="off" spellcheck="false" />
    <datalist id="folders">
      <option v-for="f in known" :key="f" :value="f" />
    </datalist>
    <fieldset class="segmented">
      <legend>{{ tr('agent') }}</legend>
      <label v-for="a in agents" :key="a">
        <input v-model="agent" type="radio" name="agent" :value="a" />
        <span>{{ a === 'shell' ? tr('shell') : a }}</span>
      </label>
    </fieldset>
    <label for="name">{{ tr('nameOptional') }}</label>
    <input id="name" v-model="name" maxlength="32" autocomplete="off" spellcheck="false" />
    <template v-if="agent !== 'shell'">
      <label class="check">
        <input v-model="autoYes" type="checkbox" />
        <span>{{ tr('autoYes') }}</span>
      </label>
      <p class="hint">{{ tr('autoYesHint') }}</p>
    </template>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <div class="actions">
      <button type="button" class="secondary" @click="emit('close')">{{ tr('cancel') }}</button>
      <button type="submit" class="primary" :disabled="busy || !cwd.trim()">
        {{ tr('open') }}
      </button>
    </div>
  </ModalDialog>
</template>
