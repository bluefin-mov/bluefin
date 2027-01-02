export type MusicKind = 'artists' | 'albums' | 'playlists' | 'songs'
export interface MusicDescriptor {
  id: string; provider: 'appleMusic'; kind: MusicKind; title: string;
  artists: string[]; album: string; durationMs?: number; isrc?: string; explicit?: boolean; artwork?: string; playable: boolean;
}
export interface MusicSnapshot {
  authorized: boolean; prepared: boolean; busy: boolean; error: string; setup: string;
  hasPlayback: boolean; playing: boolean; nowPlaying?: MusicDescriptor;
  position: number; duration: number; rows: MusicDescriptor[];
}
export interface MusicPage { rows: MusicDescriptor[]; hasMore: boolean; loading: boolean; error: string }
export interface AppleMusicSource {
  snapshot(): MusicSnapshot;
  prepare(): Promise<MusicSnapshot>;
  /** Call directly from the user's gesture after prepare() succeeds. */
  authorize(): Promise<MusicSnapshot>;
  importLibrary(signal: AbortSignal, collect: (collection: {
    name: string; skipped: number;
    tracks: {title: string; artists: string[]; album?: string; isrc?: string; explicit?: boolean; durationMs?: number}[];
  }) => void): Promise<void>;
  list(request: {kind: MusicKind; query?: string; source?: 'library'|'catalog'; more?: boolean}): Promise<MusicPage>;
  detail(id: string, more?: boolean): Promise<MusicPage>;
  play(id: string): Promise<void>;
  control(action: 'play'|'pause'|'stop'|'next'|'previous'|'seek'|'volume'|'shuffle'|'repeat', value?: number): Promise<void>;
  disconnect(): Promise<void>;
  bind(accountKey: string): void;
  destroy(): Promise<void>;
}
export function createAppleMusicSource(options?: {
  browser?: typeof globalThis; changed?: (snapshot: MusicSnapshot)=>void;
  beforePlay?: ()=>Promise<void>; controllerFactory?: Function; read?: typeof fetch;
}): AppleMusicSource;
