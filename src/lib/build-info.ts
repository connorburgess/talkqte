import { invoke, isTauri } from '@tauri-apps/api/core';

export type BuildInfo = {
  version: string;
  commit: string;
  dirty: boolean | null;
  profile: string;
  target: string;
  sourceDateEpoch: number | null;
};

/** Short 7-char revision for compact footers, or 'unknown source'. */
export function formatBuildRevision(commit: string): string {
  return /^[a-f0-9]{40}$/.test(commit) ? commit.slice(0, 7) : 'unknown source';
}

/** Human-readable working-tree cleanliness for Settings build details. */
export function formatBuildSourceChanges(dirty: boolean | null): string {
  if (dirty === null) return 'Unknown';
  return dirty ? 'Uncommitted changes' : 'Clean at build';
}

/** Single-line sidebar build identity string, omitting ' · clean' noise. */
export function formatBuildSummary(info: BuildInfo): string {
  const revision = formatBuildRevision(info.commit);
  const changes =
    info.dirty === true
      ? ' · modified'
      : info.dirty === null
        ? ' · changes unknown'
        : '';
  return `${info.version} · ${revision}${changes}`;
}

/** Native identity only: browser previews never claim an installed version. */
export async function readBuildInfo(): Promise<BuildInfo | null> {
  return isTauri() ? invoke<BuildInfo>('build_info') : null;
}
