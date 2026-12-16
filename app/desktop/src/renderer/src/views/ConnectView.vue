<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import type { ConnectError } from '../../../shared'
import { connect, loaded } from '../deck'
import icon from '../icon.svg'
import { type Key, tr } from '../i18n'

const route = useRoute()
const router = useRouter()
const url = ref('')
const busy = ref(false)
const reason = ref(route.query['reason'] as ConnectError | undefined)
const message = computed(() => reason.value && tr(`err.${reason.value}` as Key))
const input = ref<HTMLInputElement>()

onMounted(async () => {
  url.value = (await window.morndeck.savedUrl()) ?? ''
  input.value?.focus()
  input.value?.select()
})

async function submit(): Promise<void> {
  if (busy.value) return
  busy.value = true
  reason.value = undefined
  const r = await connect(url.value)
  busy.value = false
  if (r.ok) await router.replace({ name: 'home' })
  else reason.value = r.reason
}
</script>

<template>
  <main class="connect">
    <div class="drag" />
    <form class="connect-form" @submit.prevent="submit">
      <img :src="icon" alt="" width="56" height="56" />
      <h1>{{ tr('connectTitle') }}</h1>
      <p>{{ tr('connectHint') }}</p>
      <pre><code>mdeck app</code></pre>
      <label for="url">{{ tr('url') }}</label>
      <input
        id="url"
        ref="input"
        v-model="url"
        :type="url.includes('#') ? 'password' : 'text'"
        inputmode="url"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        placeholder="https://name.network.ts.net/mdeck"
        :aria-invalid="!!message"
        :aria-describedby="message ? 'connect-error' : undefined"
      />
      <p v-if="message" id="connect-error" class="error" role="alert">{{ message }}</p>
      <div class="actions">
        <button
          v-if="loaded"
          type="button"
          class="secondary"
          @click="router.push({ name: 'home' })"
        >
          {{ tr('back') }}
        </button>
        <button type="submit" class="primary" :disabled="busy || !url.trim()">
          {{ busy ? tr('connecting') : reason ? tr('retry') : tr('connect') }}
        </button>
      </div>
      <p class="hint">{{ tr('connectNeeds') }}</p>
    </form>
  </main>
</template>
