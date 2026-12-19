import type { Tab } from '../api/types'

export interface Group {
  key: string
  /** 見出し。出さないグループは null */
  label: string | null
  tabs: Tab[]
}

export function tabTitle(t: Tab): string
export function folderOf(t: Tab): string
export function groupTabs(tabs: Tab[]): Group[]
