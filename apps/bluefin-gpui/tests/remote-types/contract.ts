// The Wasm caller in src/settings/remote.rs owns the cancel and wake functions.
// This file is type-checked only. No generated JavaScript enters the player.
import type { canPreview, openRemote } from '../../remote.js'

type Start = NonNullable<Parameters<typeof openRemote>[0]>
type EventArgs = Parameters<Parameters<Start>[0]>
type Review = NonNullable<Parameters<typeof openRemote>[2]>
type Accept<T extends true> = T
type Reject<T extends false> = T

export type BridgeContract = [
  Accept<ReturnType<typeof canPreview> extends Promise<boolean> ? true : false>,
  Accept<['applied', number] extends EventArgs ? true : false>,
  Accept<['declined', number] extends EventArgs ? true : false>,
  Reject<['declined', string] extends EventArgs ? true : false>,
  Reject<['applied', string] extends EventArgs ? true : false>,
  Accept<['denied', ''] extends EventArgs ? true : false>,
  Reject<'invite' extends Parameters<typeof openRemote>[3] ? true : false>,
  Reject<['invite', string] extends EventArgs ? true : false>,
  Accept<['media', Uint8Array] extends EventArgs ? true : false>,
  Reject<['media', string] extends EventArgs ? true : false>,
  Reject<['media', MediaStream] extends EventArgs ? true : false>,
  Reject<['signal', string] extends EventArgs ? true : false>,
  Accept<['poll', ''] extends EventArgs ? true : false>,
  Accept<['ended', ''] extends EventArgs ? true : false>,
  Accept<['ready', '', () => void, (frame: Uint8Array) => boolean] extends EventArgs ? true : false>,
  Accept<['ready', 'preview', () => void, (frame: Uint8Array) => boolean] extends EventArgs ? true : false>,
  Reject<['ready', 'desktop', () => void, (frame: Uint8Array) => boolean] extends EventArgs ? true : false>,
  Reject<['ready', '', () => void] extends EventArgs ? true : false>,
  Reject<['ready', '', () => void, (frame: string) => boolean] extends EventArgs ? true : false>,
  Reject<['ready', ''] extends EventArgs ? true : false>,
  Reject<['signal', MediaStream] extends EventArgs ? true : false>,
  Reject<['input', string] extends EventArgs ? true : false>,
  Accept<ReturnType<Start> extends () => void ? true : false>,
  Accept<ReturnType<Review> extends [number, string] | string | null ? true : false>,
  Reject<[string, string] extends Parameters<Review> ? true : false>
]
