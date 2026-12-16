import { app } from 'electron'
import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

export interface Settings {
  url: string | null
  pairing?: string
  bounds: { x?: number; y?: number; width: number; height: number }
  /** 回答が必要なときに知らせる */
  notifyAsk: boolean
  /** 返事が来たときに知らせる */
  notifyDone: boolean
}

const DEFAULTS: Settings = {
  url: null,
  bounds: { width: 1120, height: 760 },
  notifyAsk: true,
  notifyDone: false,
}

const file = () => join(app.getPath('userData'), 'settings.json')

export function load(): Settings {
  try {
    return { ...DEFAULTS, ...(JSON.parse(readFileSync(file(), 'utf8')) as Partial<Settings>) }
  } catch {
    return { ...DEFAULTS }
  }
}

export function save(s: Settings): void {
  mkdirSync(dirname(file()), { recursive: true })
  writeFileSync(`${file()}.tmp`, JSON.stringify(s, null, 2))
  renameSync(`${file()}.tmp`, file())
}
