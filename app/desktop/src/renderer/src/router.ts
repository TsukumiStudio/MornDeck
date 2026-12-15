import { createRouter, createWebHashHistory } from 'vue-router'
import ChatView from './views/ChatView.vue'
import ConnectView from './views/ConnectView.vue'
import DeckView from './views/DeckView.vue'
import EmptyView from './views/EmptyView.vue'

export const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: '/connect', name: 'connect', component: ConnectView },
    {
      path: '/',
      component: DeckView,
      children: [
        { path: '', name: 'home', component: EmptyView },
        { path: 'tab/:id', name: 'tab', component: ChatView, props: true },
      ],
    },
  ],
})
