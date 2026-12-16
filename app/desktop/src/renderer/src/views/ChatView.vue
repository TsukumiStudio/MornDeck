<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import AskCard from '../components/AskCard.vue'
import ChatMessage from '../components/ChatMessage.vue'
import TabSettings from '../components/TabSettings.vue'
import CloseTabDialog from '../components/CloseTabDialog.vue'
import MessageBox from '../components/MessageBox.vue'
import StateChip from '../components/StateChip.vue'
import TabAvatar from '../components/TabAvatar.vue'
import { chat, chatError, interrupt, loadChat, openChat, tabs } from '../deck'
import { tr } from '../i18n'
import { dayName, folderOf, tabTitle } from '../tabs'

const props = defineProps<{ id: string }>()

const tab = computed(() => tabs.value.find((t) => t.id === props.id) ?? { id: props.id })
const shown = computed(() => (chat.value?.id === props.id ? chat.value : null))
const asking = computed(
  () =>
    (shown.value?.state === 'waiting' || shown.value?.state === 'blocked') &&
    !!shown.value.options?.length,
)
const sub = computed(() =>
  [folderOf(tab.value), tab.value.model || tab.value.agent, tab.value.effort]
    .filter(Boolean)
    .join(' · '),
)
const blocked = computed(() => {
  switch (shown.value?.state) {
    case 'waiting':
    case 'blocked':
      return tr('cannot.waiting')
    case 'starting':
      return tr('cannot.starting')
    case 'auth_required':
      return tr('cannot.auth_required')
    default:
      return shown.value ? '' : tr('loading')
  }
})
/** 日の境目と、同じ人が続けて話したかを付ける */
const rows = computed(() => {
  const all = shown.value?.messages ?? []
  return all.map((m, i) => {
    const prev = all[i - 1]
    const day = dayName(m.time)
    const newDay = !prev || dayName(prev.time) !== day
    return {
      m,
      key: `${m.time}-${i}`,
      day: newDay ? day : '',
      same: !newDay && prev.role === m.role && m.time - prev.time < 120,
    }
  })
})

const failure = ref('')
const stopping = ref(false)
const editing = ref(false)
const closing = ref(false)
const list = ref<HTMLElement>()
/** 下に付いている間だけ、新しい発言に合わせて下へ送る */
const pinned = ref(true)

function toBottom(): void {
  pinned.value = true
  void nextTick(() => list.value?.scrollTo({ top: list.value.scrollHeight }))
}
function onScroll(): void {
  const el = list.value
  if (el) pinned.value = el.scrollHeight - el.scrollTop - el.clientHeight < 80
}
onMounted(() => openChat(props.id))
onBeforeUnmount(() => openChat(null))
watch(shown, () => pinned.value && toBottom(), { flush: 'post' })

async function stop(): Promise<void> {
  stopping.value = true
  await interrupt(props.id)
  stopping.value = false
}
</script>

<template>
  <div class="chat">
    <header class="chat-head drag">
      <TabAvatar :tab="tab" />
      <div class="chat-title">
        <h1>{{ tabTitle(tab) }}</h1>
        <p :title="tab.cwd ?? ''">{{ sub }}</p>
      </div>
      <StateChip :state="tab.state" />
      <button
        type="button"
        class="icon"
        :title="tr('settings')"
        :aria-label="tr('settings')"
        @click="editing = true"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M3 7h5m4 0h9M3 17h10m4 0h4" />
          <circle cx="10" cy="7" r="2" />
          <circle cx="15" cy="17" r="2" />
        </svg>
      </button>
      <button
        type="button"
        class="icon"
        :aria-label="tr('closeTab')"
        :title="tr('closeTab')"
        @click="closing = true"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12" />
        </svg>
      </button>
    </header>
    <div ref="list" class="messages" tabindex="0" @scroll.passive="onScroll">
      <div class="column">
        <p v-if="chatError && !shown" class="notice error" role="alert">
          {{ tr('cannotLoad') }}
          <button type="button" class="secondary" @click="loadChat">{{ tr('retry') }}</button>
        </p>
        <p v-else-if="!shown" class="notice">{{ tr('loading') }}</p>
        <p v-else-if="!rows.length" class="notice">{{ tr('noMessages') }}</p>
        <template v-for="r in rows" :key="r.key">
          <p v-if="r.day" class="day">{{ r.day }}</p>
          <ChatMessage :message="r.m" :same="r.same" />
        </template>
        <AskCard v-if="shown && asking" :id="id" :chat="shown" @failed="failure = $event" />
        <div v-else-if="shown?.state === 'working'" class="busy" role="status">
          <span class="dots" aria-hidden="true"><i /><i /><i /></span>
          <span>{{ tr('working') }}</span>
          <button
            v-if="tab.agent"
            type="button"
            class="secondary"
            :title="tr('stopTitle')"
            :disabled="stopping"
            @click="stop"
          >
            {{ tr('stop') }}
          </button>
        </div>
        <p v-else-if="shown?.state === 'auth_required'" class="notice error">
          {{ tr('authNotice') }}
        </p>
      </div>
    </div>
    <button v-if="!pinned" type="button" class="latest" @click="toBottom">
      {{ tr('latest') }}
    </button>
    <p v-if="failure" class="failure" role="alert">{{ failure }}</p>
    <MessageBox
      :id="id"
      :blocked="blocked"
      @failed="failure = $event"
      @sent="((failure = ''), toBottom())"
    />
    <TabSettings v-if="editing" :key="tab.id" :tab="tab" @close="editing = false" />
    <CloseTabDialog v-if="closing" :tab="tab" @close="closing = false" />
  </div>
</template>
