<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { drafts, send } from '../deck'
import { tr } from '../i18n'

const props = defineProps<{ id: string; blocked: string }>()
const emit = defineEmits<{ failed: [string]; sent: [] }>()

const box = ref<HTMLTextAreaElement>()
const sending = ref(false)
const text = computed({
  get: () => drafts[props.id] ?? '',
  set: (v) => (drafts[props.id] = v),
})
const ready = computed(() => !props.blocked && !sending.value && !!text.value.trim())

function grow(): void {
  const el = box.value
  if (!el) return
  el.style.height = 'auto'
  el.style.height = `${Math.min(el.scrollHeight + 2, window.innerHeight * 0.4)}px`
}
onMounted(() => {
  grow()
  box.value?.focus()
})
watch(text, () => void nextTick(grow))

async function submit(): Promise<void> {
  if (!ready.value) return
  sending.value = true
  const e = await send(props.id, text.value)
  sending.value = false
  if (e) emit('failed', `${tr('cannotSend')} ${e}`)
  else {
    text.value = ''
    emit('sent')
  }
  void nextTick(() => box.value?.focus())
}
function enter(e: KeyboardEvent): void {
  // 変換の確定の Enter では送らない
  if (e.shiftKey || e.isComposing) return
  e.preventDefault()
  void submit()
}
</script>

<template>
  <div class="composer-area">
    <form class="composer" @submit.prevent="submit">
      <textarea
        ref="box"
        v-model="text"
        rows="1"
        :placeholder="blocked || tr('message')"
        :aria-label="tr('message')"
        :title="tr('sendHint')"
        @keydown.enter="enter"
      />
      <button
        type="submit"
        class="send"
        :aria-label="tr('send')"
        :title="tr('send')"
        :disabled="!ready"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 19V5M6 11l6-6 6 6" /></svg>
      </button>
    </form>
  </div>
</template>
