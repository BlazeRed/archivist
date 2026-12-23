import { isBusyPhase, useImportStore } from '../stores/importStore';
import { useUIStore } from '../stores/uiStore';

/** True while an import or another long operation works on the archive: no second one may start. */
export function useArchiveBusy(): boolean {
  const importing = useImportStore((s) => isBusyPhase(s.phase));
  const task = useUIStore((s) => s.archiveTask);
  return importing || task !== null;
}
