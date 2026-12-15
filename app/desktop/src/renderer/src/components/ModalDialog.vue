<script setup lang="ts">
import { onMounted, ref } from 'vue'

defineProps<{ title: string }>()
const emit = defineEmits<{ close: []; submit: [] }>()
const el = ref<HTMLDialogElement>()
onMounted(() => el.value?.showModal())
</script>

<template>
  <dialog ref="el" class="dialog" aria-labelledby="dialog-title" @close="emit('close')">
    <form @submit.prevent="emit('submit')">
      <h2 id="dialog-title">{{ title }}</h2>
      <slot />
    </form>
  </dialog>
</template>
