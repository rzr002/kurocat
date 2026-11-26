import { invoke } from '@tauri-apps/api/core';
import { isMacPlatform, t } from './i18n';

export type LyricsState = 'loading' | 'ready' | 'instrumental' | 'missing' | 'retrying';
export interface PlayerView {
  status: 'checking' | 'waiting' | 'permission' | 'connecting' | 'paused' | 'reading' | LyricsState;
  connected: boolean;
  playing: boolean;
  track: string;
}
export const initialPlayerView: PlayerView = { status: 'checking', connected: false, playing: false, track: '' };
type PlayerAction = 'play' | 'pause' | 'previous' | 'next' | 'open' | 'permissions';

export function makeMusicControls(toggleLyrics: () => void) {
  const root = document.getElementById('music-controls')!;
  root.innerHTML = `<div class="music-heading"><strong data-i18n="music.title"></strong>
    <button class="music-lyrics" data-music="lyrics" type="button" data-i18n="music.lyrics"></button></div>
    <div class="music-status" role="status"></div><div class="music-track" dir="auto"></div>
    <div class="music-transport"><button class="kb-pill" data-music="previous" type="button" data-i18n="music.previous"></button>
    <button class="kb-pill" data-music="playback" type="button"></button>
    <button class="kb-pill" data-music="next" type="button" data-i18n="music.next"></button></div>
    <button class="kb-pill music-open" data-music="open" type="button"></button>`;
  const status = root.querySelector<HTMLElement>('.music-status')!;
  const track = root.querySelector<HTMLElement>('.music-track')!;
  const transport = root.querySelector<HTMLElement>('.music-transport')!;
  const buttons = Array.from(root.querySelectorAll('button'));
  const lyrics = buttons[0];
  const playback = root.querySelector<HTMLButtonElement>('[data-music="playback"]')!;
  const open = root.querySelector<HTMLButtonElement>('[data-music="open"]')!;
  let view = initialPlayerView;
  let busy = false;
  let errorTimer: number | undefined;

  function render() {
    const message = t('music.' + (errorTimer === undefined ? view.status : 'error'));
    if (status.textContent !== message) status.textContent = message;
    status.classList.toggle('connected', view.connected && errorTimer === undefined);
    track.textContent = view.track;
    track.title = view.track;
    track.hidden = !view.track;
    transport.hidden = !view.connected;
    open.hidden = view.connected || view.status === 'checking';
    playback.textContent = t(view.playing ? 'music.pause' : 'music.play');
    open.textContent = t(view.status === 'permission' ? 'music.permissions' : 'music.open');
    for (const button of buttons) if (button !== lyrics) button.disabled = busy;
  }
  root.addEventListener('click', async event => {
    const choice = (event.target as HTMLElement).closest<HTMLButtonElement>('button')?.dataset.music;
    if (!choice) return;
    if (choice === 'lyrics') { toggleLyrics(); return; }
    if (busy) return;
    const action: PlayerAction = choice === 'playback' ? (view.playing ? 'pause' : 'play')
      : choice === 'open' && view.status === 'permission' ? 'permissions' : choice as PlayerAction;
    busy = true;
    window.clearTimeout(errorTimer);
    errorTimer = undefined;
    render();
    try {
      await invoke('netease_control', { action });
    } catch {
      errorTimer = window.setTimeout(() => { errorTimer = undefined; render(); }, 3500);
    } finally {
      busy = false;
      render();
    }
  });
  return {
    syncSettings(breed: string, showLyrics: boolean) {
      root.hidden = !isMacPlatform() || breed === 'dafeiyu';
      lyrics.setAttribute('aria-pressed', String(showLyrics));
      render();
    },
    update(next: PlayerView) { view = next; render(); },
  };
}
