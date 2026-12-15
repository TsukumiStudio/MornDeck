<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { openConsole } from '../../../../../terminal/console.js'
import '../../../../../terminal/console.css'
import { bus } from '../bus'
import NewTabDialog from '../components/NewTabDialog.vue'
import TabRow from '../components/TabRow.vue'
import { loaded, online, tabs } from '../deck'
import { tr } from '../i18n'
import { folderOf, groupTabs, tabTitle } from '../tabs'

const route = useRoute()
const router = useRouter()
const query = ref('')
const search = ref<HTMLInputElement>()
const creating = ref(false)
const terminalLabel = navigator.language.startsWith('ja') ? '共有端末' : 'Shared terminal'
function showConsole(): void {
  openConsole((body) => window.morndeck.call('/api/console', body))
}

const groups = computed(() => {
  const q = query.value.trim().toLowerCase()
  return groupTabs(
    tabs.value.filter((t) => !q || `${tabTitle(t)} ${folderOf(t)}`.toLowerCase().includes(q)),
  )
})

watch(
  () => bus.command,
  (c) => {
    if (c === 'new-tab') creating.value = true
    if (c === 'search') void nextTick(() => search.value?.select())
    bus.command = null
  },
  { immediate: true },
)

/** 絞り込んで Enter でいちばん上を開く */
function openFirst(): void {
  const t = groups.value[0]?.tabs[0]
  if (!t) return
  query.value = ''
  void router.push({ name: 'tab', params: { id: t.id } })
}
</script>

<template>
  <div class="deck">
    <aside class="side">
      <header class="side-head drag">
        <span v-if="!online" class="offline" role="status">{{ tr('offline') }}</span>
        <button
          type="button"
          class="icon"
          :aria-label="tr('newTab')"
          :title="tr('newTab')"
          @click="creating = true"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M5 12h14" /></svg>
        </button>
        <button
          type="button"
          class="icon"
          :title="terminalLabel"
          :aria-label="terminalLabel"
          @click="showConsole"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5l7 7-7 7M12 19h8" /></svg>
        </button>
      </header>
      <div class="filter">
        <input
          ref="search"
          v-model="query"
          type="search"
          :placeholder="tr('filter')"
          :aria-label="tr('filter')"
          spellcheck="false"
          @keydown.enter.prevent="!$event.isComposing && openFirst()"
          @keydown.esc="query = ''"
        />
      </div>
      <nav class="tabs" :aria-label="tr('tabs')">
        <p v-if="!loaded" class="notice">{{ tr('loading') }}</p>
        <p v-else-if="!tabs.length" class="notice">{{ tr('noTabs') }}</p>
        <p v-else-if="!groups.length" class="notice">{{ tr('noMatch', { q: query.trim() }) }}</p>
        <section v-for="g in groups" :key="g.key">
          <h2 v-if="g.label" :title="g.key">{{ g.label }}</h2>
          <TabRow v-for="t in g.tabs" :key="t.id" :tab="t" :current="route.params['id'] === t.id" />
        </section>
      </nav>
    </aside>
    <main class="main">
      <RouterView v-slot="{ Component }">
        <component :is="Component" :key="route.fullPath" />
      </RouterView>
    </main>
    <NewTabDialog v-if="creating" @close="creating = false" />
  </div>
</template>
