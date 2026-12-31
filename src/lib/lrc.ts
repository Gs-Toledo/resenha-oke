import type { LyricsLine } from "../types";

export function findActiveLyricIndex(
  lines: LyricsLine[],
  currentTimeSec: number,
  offsetSec: number
): number {
  if (!lines.length) return -1;
  const effective = currentTimeSec + offsetSec;
  let lo = 0;
  let hi = lines.length - 1;
  let ans = -1;

  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].timeSec <= effective) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}

export function formatTime(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || !Number.isFinite(sec)) {
    return "--:--";
  }
  const safe = Math.max(0, Math.floor(sec));
  const mins = Math.floor(safe / 60);
  const rem = safe % 60;
  return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export interface AutoAdvanceInput {
  itemId: string | null;
  loadedItemId: string | null;
  alreadyAdvancedId: string | null;
  finished: boolean;
  isConvertedReady: boolean;
}

export function shouldAutoAdvanceTrack(input: AutoAdvanceInput): boolean {
  if (!input.itemId || !input.isConvertedReady || !input.finished) {
    return false;
  }
  if (input.loadedItemId !== input.itemId) {
    return false;
  }
  return input.alreadyAdvancedId !== input.itemId;
}
