import type { Tab } from '../api/types'

export interface Group {
  key: string
  /** 見出し。出さないグループは null */
  label: string | null
  tabs: Tab[]
}

export function tabTitle(t: Tab): string
export function folderOf(t: Tab): string
export type TabOrder = 'name' | 'execution'
export function loadTabOrder(): TabOrder
export function saveTabOrder(order: TabOrder): void
export function groupTabs(tabs: Tab[], order?: TabOrder): Group[]
