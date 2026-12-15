import { readFileSync } from 'node:fs';

const builds = {
  frostBomb: 'duelist-knight-frost-bomb-19843ddc0937',
  iceShot: 'shadow-assassin-ice-shot-0ddd08bf0789',
  chayulaIceShot: 'monk-acolyte-of-chayula-ice-shot-72cced22ce69',
  iceNova: 'sorceress-chronomancer-ice-nova-b3502949c4dc',
  shieldWall: 'duelist-knight-shield-wall-daf2edf6a2f0',
} as const;

export function currentBuild(name: keyof typeof builds): string {
  return readFileSync(new URL(
    `../../examples/reference-builds/current/builds/user-2026-12-14-${builds[name]}/code.txt`,
    import.meta.url,
  ), 'utf8').trim();
}
