import type { Bridge } from '../../shared'

declare global {
  interface Window {
    morndeck: Bridge
  }
}
