<script setup lang="ts">
import type { Chat, Option } from '@api/types'
import { computed, ref } from 'vue'
import { answer, choose } from '../deck'
import { tr } from '../i18n'
import { questionText } from '../tabs'

const props = defineProps<{ id: string; chat: Chat }>()
const emit = defineEmits<{ failed: [string] }>()

const text = ref('')
const busy = ref(false)
const q = computed(() => questionText(props.chat.question))
const isQuestion = computed(
  () =>
    typeof props.chat.question === 'object' &&
    ['AskUserQuestion', 'request_user_input'].includes(props.chat.question?.tool ?? ''),
)
// 起動時の確認は Esc でエージェントが終わるので、自由記述を出さない
const free = computed(() => props.chat.state !== 'blocked')
// 「Type something」は下の欄と同じ
const options = computed(() =>
  (props.chat.options ?? []).filter(
    (o) => !(free.value && isQuestion.value && /^type something/i.test(o.label)),
  ),
)

async function run(f: Promise<string | null>): Promise<void> {
  busy.value = true
  const e = await f
  busy.value = false
  if (e) emit('failed', `${tr('cannotChoose')} ${e}`)
}
const pick = (o: Option) => run(choose(props.id, o.n, o.label, q.value.title))
function reply(): void {
  const t = text.value.trim()
  // 質問は打った文が答えになる。許可の確認は打っても答えにならないので、断って指示として送る
  if (t) void run(answer(props.id, t, q.value.title, !isQuestion.value))
}
</script>

<template>
  <section class="ask">
    <p class="ask-label">
      {{ chat.state === 'blocked' ? tr('startupPrompt') : tr('needsAnswer') }}
    </p>
    <p v-if="q.title" class="ask-q">{{ q.title }}</p>
    <pre v-if="q.detail" tabindex="0"><code>{{ q.detail }}</code></pre>
    <div class="options">
      <button
        v-for="o in options"
        :key="o.n"
        type="button"
        class="option"
        :disabled="busy"
        @click="pick(o)"
      >
        <span class="n">{{ o.n }}</span>
        <span>{{ o.label }}</span>
      </button>
    </div>
    <form v-if="free" class="ask-free" @submit.prevent="reply">
      <input
        v-model="text"
        :placeholder="isQuestion ? tr('otherAnswer') : tr('declineWith')"
        :aria-label="isQuestion ? tr('otherAnswer') : tr('declineWith')"
        :disabled="busy"
        @keydown.enter="$event.isComposing && $event.preventDefault()"
      />
      <button type="submit" class="secondary" :disabled="busy || !text.trim()">
        {{ tr('answer') }}
      </button>
    </form>
  </section>
</template>
