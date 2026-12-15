import { reactive } from 'vue'

/** メニューから画面への指示。受けた側が null に戻す */
export const bus = reactive<{ command: 'new-tab' | 'search' | null }>({ command: null })
