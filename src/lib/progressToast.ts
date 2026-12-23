import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';

export type Progress = { step?: string; current: number; total: number };

const OUTCOME_MS = 6000;
const closing = new Map<string, ReturnType<typeof setTimeout>>();

/** Sonner stops its own timer while it thinks the user is holding the toast. It never restarts if
 *  the mouse was pressed there during the progress and released elsewhere. */
function closeOutcomeLater(id: string) {
  closing.set(id, setTimeout(() => {
    closing.delete(id);
    toast.dismiss(id);
  }, OUTCOME_MS));
}

/**
 * Runs a long archive command behind one persistent toast (`id`) that follows its progress
 * events, so it is visible from every page. The caller then shows the outcome with the same
 * `id`, which replaces the progress in place and closes by itself.
 */
export async function invokeWithProgress<T>({ command, args, event, id, title, start, describe }: {
  command: string;
  args?: Record<string, unknown>;
  event: string;
  id: string;
  title: string;
  /** Shown until the first event */
  start: string;
  describe: (p: Progress) => string;
}): Promise<T> {
  const show = (description: string) => toast.loading(title, { id, description });
  // Started again before the last outcome closed: that timer must not close this progress
  clearTimeout(closing.get(id));
  show(start);
  // Files are processed in parallel: a late event must not move the count backwards
  let last: Progress | null = null;
  const unlisten = await listen<Progress>(event, ({ payload }) => {
    if (last && last.step === payload.step && payload.current <= last.current) return;
    last = payload;
    show(describe(payload));
  });
  // Stop listening before the outcome shows, or a late event would bring the spinner back
  return invoke<T>(command, args).finally(() => {
    unlisten();
    closeOutcomeLater(id);
  });
}
