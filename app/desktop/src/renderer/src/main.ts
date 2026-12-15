import { createApp } from 'vue'
import App from './App.vue'
import { lang } from './i18n'
import { router } from './router'
import './styles/main.scss'

document.documentElement.lang = lang
document.documentElement.dataset['platform'] = window.morndeck.platform
createApp(App).use(router).mount('#app')
