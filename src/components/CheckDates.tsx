import { useState } from 'react';
import { ArrowRightIcon, LoaderCircleIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { useTimelineStore } from '../stores/timelineStore';
import { useUIStore } from '../stores/uiStore';
import { formatTaken } from './ImageMetadata';
import { invokeWithProgress } from '@/lib/progressToast';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';

/** Backend `DateChange` */
interface DateChange {
  id: string;
  filename: string;
  old_date: string | null;
  new_date: string;
  moves: boolean;
}

const TOAST_ID = 'check-dates';

/** Re-reads the dates of the archive and shows the wrong ones. Nothing changes until the user confirms. */
export function CheckDates({ disabled }: { disabled: boolean }) {
  const { t } = useTranslation();
  const setArchiveTask = useUIStore((s) => s.setArchiveTask);
  const [checking, setChecking] = useState(false);
  const [changes, setChanges] = useState<DateChange[] | null>(null);
  const [excluded, setExcluded] = useState<Set<string>>(new Set());
  const [applying, setApplying] = useState(false);

  const check = async () => {
    setChecking(true);
    setArchiveTask('dates');
    try {
      const found = await invokeWithProgress<DateChange[]>({
        command: 'check_dates',
        event: 'check_dates_progress',
        id: TOAST_ID,
        title: t('dates.checking'),
        start: t('common.loading'),
        describe: ({ current, total }) => t('settings.rescanStep.reading', { current, total }),
      });
      setExcluded(new Set());
      if (found.length === 0) toast.success(t('dates.allRight'), { id: TOAST_ID, description: null });
      else {
        toast.dismiss(TOAST_ID); // the dialog is the outcome
        setChanges(found);
      }
    } catch (e) {
      toast.error(t('dates.error', { error: String(e) }), { id: TOAST_ID, description: null });
    } finally {
      setChecking(false);
      setArchiveTask(null);
    }
  };

  const chosen = (changes ?? []).filter((c) => !excluded.has(c.id));

  const apply = async () => {
    setApplying(true);
    setArchiveTask('dates');
    try {
      const result = await invoke<{ changed: number; failed: number }>('apply_date_changes', { imageIds: chosen.map((c) => c.id) });
      toast.success(t('dates.done', { count: result.changed }));
      if (result.failed > 0) toast.error(t('dates.failed', { count: result.failed }));
      setChanges(null);
    } catch (e) {
      toast.error(t('dates.error', { error: String(e) }));
    }
    useTimelineStore.getState().fetchImages();
    setApplying(false);
    setArchiveTask(null);
  };

  const toggle = (id: string) => setExcluded((prev) => {
    const next = new Set(prev);
    if (next.has(id)) next.delete(id); else next.add(id);
    return next;
  });

  return (
    <div>
      <Button onClick={check} disabled={disabled || checking} variant="secondary" className="gap-2 w-full">
        {checking && <LoaderCircleIcon className="animate-spin size-4" />}
        {t('dates.check')}
      </Button>
      <p className="mt-1 text-[11px] text-muted-foreground">{t('dates.checkDesc')}</p>

      <Dialog open={changes !== null} onOpenChange={(open) => { if (!open && !applying) setChanges(null); }}>
        <DialogContent className="sm:max-w-2xl">
          <DialogHeader>
            <DialogTitle>{t('dates.title', { count: changes?.length ?? 0 })}</DialogTitle>
            <DialogDescription>{t('dates.body', { count: chosen.filter((c) => c.moves).length })}</DialogDescription>
          </DialogHeader>
          <ul className="max-h-[50vh] overflow-y-auto space-y-1 text-sm">
            {changes?.map((c) => (
              <li key={c.id}>
                <label className="flex items-center gap-3 px-2 py-1.5 rounded-sm hover:bg-accent">
                  <Checkbox checked={!excluded.has(c.id)} onCheckedChange={() => toggle(c.id)} />
                  <span className="flex-1 min-w-0 truncate" title={c.filename}>{c.filename}</span>
                  <span className="shrink-0 text-muted-foreground tabular-nums">{formatTaken(c.old_date, t('detail.noDate'), true)}</span>
                  <ArrowRightIcon className="size-3.5 shrink-0 text-muted-foreground" />
                  <span className="shrink-0 tabular-nums">{formatTaken(c.new_date, '', true)}</span>
                </label>
              </li>
            ))}
          </ul>
          <div className="flex justify-end gap-2">
            <Button variant="outline" onClick={() => setChanges(null)} disabled={applying}>{t('common.cancel')}</Button>
            <Button onClick={apply} disabled={applying || chosen.length === 0}>
              {applying && <LoaderCircleIcon className="animate-spin size-4" />}
              {t('dates.apply', { count: chosen.length })}
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}
