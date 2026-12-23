import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { useTranslation } from 'react-i18next';
import { invokeWithProgress } from '@/lib/progressToast';
import { useAppConfigStore } from '../stores/appConfigStore';
import { useTimelineStore } from '../stores/timelineStore';
import { useMapStore } from '../stores/mapStore';
import { useUIStore } from '../stores/uiStore';
import { useArchiveBusy } from './useArchiveBusy';

type MissingImage = { id: string; filename: string };

type RescanResult = {
  added: number;
  missing: MissingImage[];
  repaired: number;
  moved: number;
  relinked: number;
  refreshed: number;
  merged: number;
  unreadable: string[];
  thumbnailed: number;
  previews: number;
  folders_removed: number;
  gps_repaired: number;
};

// One toast for the whole rescan: progress first, then its outcome in the same place
const TOAST_ID = 'rescan';

export function useRescan() {
  const { t } = useTranslation();
  const { config } = useAppConfigStore();
  const { archiveTask, setArchiveTask } = useUIStore();
  const isRescanning = archiveTask === 'rescan';
  const isBusy = useArchiveBusy();
  const fetchImages = useTimelineStore((s) => s.fetchImages);

  const handleRescan = async () => {
    if (!config.archive_path || isBusy) return;
    setArchiveTask('rescan');
    try {
      const result = await invokeWithProgress<RescanResult>({
        command: 'rescan_archive',
        event: 'rescan_progress',
        id: TOAST_ID,
        title: t('settings.rescanRunning'),
        start: t('settings.rescanStep.searching'),
        describe: ({ step, ...count }) => t(`settings.rescanStep.${step}`, count),
      });
      let msg = t('settings.rescanFound', { count: result.added });
      if (result.repaired > 0)        msg += ` · ${t('settings.rescanRepaired',       { count: result.repaired })}`;
      if (result.moved > 0)           msg += ` · ${t('settings.rescanMoved',          { count: result.moved })}`;
      if (result.relinked > 0)        msg += ` · ${t('settings.rescanRelinked',       { count: result.relinked })}`;
      if (result.refreshed > 0)       msg += ` · ${t('settings.rescanRefreshed',      { count: result.refreshed })}`;
      if (result.merged > 0)          msg += ` · ${t('settings.rescanMerged',         { count: result.merged })}`;
      if (result.thumbnailed > 0)     msg += ` · ${t('settings.rescanThumbnailed',    { count: result.thumbnailed })}`;
      if (result.previews > 0)        msg += ` · ${t('settings.rescanPreviews',       { count: result.previews })}`;
      if (result.folders_removed > 0) msg += ` · ${t('settings.rescanFoldersRemoved', { count: result.folders_removed })}`;
      if (result.gps_repaired > 0)    msg += ` · ${t('settings.rescanGpsRepaired',    { count: result.gps_repaired })}`;
      toast.success(t('settings.rescanDone'), { id: TOAST_ID, description: msg });
      useUIStore.getState().setRescanUnreadable(result.unreadable);
      fetchImages();
      useMapStore.getState().fetchLocations();

      if (result.missing.length > 0) {
        const missingIds = result.missing.map((m) => m.id);
        toast.warning(t('settings.rescanMissingTitle', { count: missingIds.length }), {
          description: t('settings.rescanMissingDesc'),
          duration: Infinity,
          // Persistent: needs its own way out. Ignore first, then the destructive action (red: it deletes DB records)
          cancel: { label: t('settings.rescanMissingDismiss'), onClick: () => {} },
          classNames: { actionButton: 'ml-1.5! bg-destructive! text-destructive-foreground!' },
          action: {
            label: t('settings.rescanMissingConfirm'),
            onClick: async () => {
              try {
                await invoke('remove_missing_images', { ids: missingIds });
                fetchImages();
                toast.success(t('settings.rescanMissingRemoved', { count: missingIds.length }));
              } catch (e) {
                toast.error(t('settings.rescanError', { error: String(e) }));
              }
            },
          },
        });
      }
    } catch (e) {
      toast.error(t('settings.rescanError', { error: String(e) }), { id: TOAST_ID, description: null });
    } finally {
      setArchiveTask(null);
    }
  };

  return { isRescanning, isBusy, handleRescan };
}
