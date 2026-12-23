import { toast } from 'sonner';
import { useTranslation } from 'react-i18next';
import { invokeWithProgress } from '@/lib/progressToast';
import { useAppConfigStore } from '../stores/appConfigStore';
import { useUIStore } from '../stores/uiStore';
import { useArchiveBusy } from './useArchiveBusy';

type RegenerateThumbnailsResult = { regenerated: number; failed: number };

const TOAST_ID = 'regenerate-thumbnails';

export function useRegenerateThumbnails() {
  const { t } = useTranslation();
  const { config } = useAppConfigStore();
  const bumpThumbnailCacheBust = useUIStore((s) => s.bumpThumbnailCacheBust);
  const { archiveTask, setArchiveTask } = useUIStore();
  const isRegenerating = archiveTask === 'thumbnails';
  const isBusy = useArchiveBusy();

  const handleRegenerate = async () => {
    if (!config.archive_path || isBusy) return;
    setArchiveTask('thumbnails');
    try {
      const result = await invokeWithProgress<RegenerateThumbnailsResult>({
        command: 'regenerate_thumbnails',
        event: 'regen_thumbnails_progress',
        id: TOAST_ID,
        title: t('settings.regenThumbnailsRunning'),
        start: t('common.loading'),
        describe: ({ current, total }) => t('import.thumbnailingProgress', { current, total }),
      });
      toast.success(t('settings.regenThumbnailsDone', { count: result.regenerated }), {
        id: TOAST_ID,
        description: result.failed > 0
          ? t('settings.regenThumbnailsFailed', { count: result.failed })
          : null,
      });
      bumpThumbnailCacheBust();
    } catch (e) {
      toast.error(t('settings.regenThumbnailsError', { error: String(e) }), { id: TOAST_ID, description: null });
    } finally {
      setArchiveTask(null);
    }
  };

  return { isRegenerating, handleRegenerate };
}
