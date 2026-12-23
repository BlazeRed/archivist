import { useState } from 'react';
import { CheckIcon, ImagesIcon, LoaderCircleIcon, SearchIcon, Trash2Icon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { useAppConfigStore } from '../stores/appConfigStore';
import { useTimelineStore } from '../stores/timelineStore';
import { useUIStore } from '../stores/uiStore';
import { useArchiveBusy } from '../hooks/useArchiveBusy';
import { useTrashImages } from '../hooks/useTrash';
import { ArchiveNotSet } from '../components/ArchiveNotSet';
import { InfoPill, ROW_BUTTON } from '../components/FloatingSelectionBar';
import { ImageDetail } from '../components/ImageDetail';
import { formatSize } from '../components/ImageMetadata';
import { FloatingScroll, ThumbnailCell } from '../components/ThumbnailGrid';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { cn } from '@/lib/utils';
import type { Image } from '../types';

const GROUPS_PER_PAGE = 50;

type SearchProgress = { current: number; total: number };

/** Similar photos, one card per group: the user picks which to keep, the others go to the Trash.
 *  Nothing is searched or moved without a click. */
export function SimilarPage() {
  const archivePath = useAppConfigStore((s) => s.config.archive_path);
  if (!archivePath) return <ArchiveNotSet />;
  // key: another archive starts from scratch
  return <SimilarFinder key={archivePath} />;
}

function SimilarFinder() {
  const { t } = useTranslation();
  const [groups, setGroups] = useState<Image[][] | null>(null);
  const [progress, setProgress] = useState<SearchProgress | null>(null);
  // The user went through every group: not the same as finding none
  const [reviewed, setReviewed] = useState(false);
  const [visible, setVisible] = useState(GROUPS_PER_PAGE);
  const [viewing, setViewing] = useState<Image[]>([]);
  const selectImage = useTimelineStore((s) => s.selectImage);

  const setArchiveTask = useUIStore((s) => s.setArchiveTask);
  const isBusy = useArchiveBusy();

  const search = async () => {
    if (isBusy) return;
    setArchiveTask('similar');
    setProgress({ current: 0, total: 0 });
    const unlisten = await listen<SearchProgress>('similar_progress', (e) =>
      setProgress((prev) => ({ current: Math.max(prev?.current ?? 0, e.payload.current), total: e.payload.total })));
    try {
      setGroups(await invoke<Image[][]>('find_similar'));
      setVisible(GROUPS_PER_PAGE);
      setReviewed(false);
    } catch (e) {
      console.error('Similar search failed:', e);
      toast.error(t('similar.error'));
    } finally {
      unlisten();
      setProgress(null);
      setArchiveTask(null);
    }
  };

  const removeGroup = (group: Image[]) => {
    setGroups((prev) => prev?.filter((g) => g !== group) ?? null);
    setReviewed(true);
  };

  const view = (group: Image[], image: Image) => {
    setViewing(group);
    selectImage(image);
  };

  const hasResults = progress === null && groups !== null && groups.length > 0;

  return (
    <div className="relative h-screen -mt-[var(--topbar-offset)]">
      <FloatingScroll
        toolbar={hasResults && (
          <>
            <InfoPill>{t('similar.groups', { count: groups.length })}</InfoPill>
            <Button variant="secondary" onClick={search} disabled={isBusy} className={ROW_BUTTON}>
              <SearchIcon />
              {t('similar.searchAgain')}
            </Button>
          </>
        )}
      >
        {!hasResults ? (
          <div className="flex items-center justify-center min-h-full">
            <SearchPanel
              progress={progress}
              outcome={groups === null ? null : reviewed ? 'reviewed' : 'none'}
              onSearch={search}
              disabled={isBusy}
            />
          </div>
        ) : (
          <div className="space-y-4">
            <p className="text-xs text-muted-foreground">{t('similar.trashNote')}</p>
            {groups.slice(0, visible).map((group) => (
              <SimilarGroup key={group[0].id} group={group} onDone={() => removeGroup(group)} onView={(image) => view(group, image)} />
            ))}
            {groups.length > visible && (
              <div className="flex justify-center">
                <Button variant="outline" onClick={() => setVisible((v) => v + GROUPS_PER_PAGE)}>{t('similar.more')}</Button>
              </div>
            )}
          </div>
        )}
      </FloatingScroll>

      <ImageDetail hideGroups navImages={viewing} />
    </div>
  );
}

/** Centre of the page whenever there are no groups to show: what the search does and its start
 *  button, then its progress, then the outcome. */
function SearchPanel({ progress, outcome, onSearch, disabled }: {
  progress: SearchProgress | null;
  outcome: 'none' | 'reviewed' | null;
  onSearch: () => void;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const searching = progress !== null;
  // Only photos not analysed before are counted; the comparison itself reports no progress
  const analysing = searching && progress.current < progress.total;

  return (
    <div className="squircle bg-card px-8 py-7 rounded-xl w-full max-w-md flex flex-col items-center text-center">
      <div className="size-12 rounded-full bg-primary/12 flex items-center justify-center mb-4">
        <ImagesIcon className="size-6 text-primary-ink" />
      </div>
      <h2 className="text-base font-semibold text-foreground">
        {t(searching || outcome === null ? 'similar.title' : `similar.${outcome}`)}
      </h2>

      {searching ? (
        <div className="mt-5 w-full">
          {analysing ? (
            <>
              <Progress value={(progress.current / progress.total) * 100} aria-label={t('similar.title')} className="h-1.5 bg-primary/12" />
              <p className="mt-3 text-sm text-muted-foreground tabular-nums">
                {t('similar.analysing', { current: progress.current, total: progress.total })}
              </p>
            </>
          ) : (
            <p className="flex items-center justify-center gap-2 text-sm text-muted-foreground">
              <LoaderCircleIcon className="animate-spin size-4 shrink-0" />
              {t('similar.comparing')}
            </p>
          )}
        </div>
      ) : outcome !== null ? (
        <Button variant="outline" onClick={onSearch} disabled={disabled} className="mt-5">
          <SearchIcon />
          {t('similar.searchAgain')}
        </Button>
      ) : (
        <>
          <p className="mt-1.5 text-sm text-balance text-muted-foreground">{t('similar.intro')}</p>
          <ol className="my-5 list-decimal list-inside space-y-1.5 text-left text-sm text-foreground marker:text-primary-ink marker:font-semibold">
            <li>{t('similar.step1')}</li>
            <li>{t('similar.step2')}</li>
            <li>{t('similar.step3')}</li>
          </ol>
          <Button onClick={onSearch} disabled={disabled}>
            <SearchIcon />
            {t('similar.start')}
          </Button>
          <p className="mt-3 text-xs text-muted-foreground">{t('similar.safeNote')}</p>
        </>
      )}
    </div>
  );
}

function SimilarGroup({ group, onDone, onView }: { group: Image[]; onDone: () => void; onView: (image: Image) => void }) {
  const { t } = useTranslation();
  const archivePath = useAppConfigStore((s) => s.config.archive_path);
  const cacheBust = useUIStore((s) => s.thumbnailCacheBust);
  const trashImages = useTrashImages();
  // The backend puts the best photo first
  const [keep, setKeep] = useState<Set<string>>(new Set([group[0].id]));
  const [busy, setBusy] = useState(false);
  const discarded = group.filter((img) => !keep.has(img.id));

  const toggleKeep = (id: string) => setKeep((prev) => {
    const next = new Set(prev);
    if (next.has(id)) next.delete(id); else next.add(id);
    return next;
  });

  const rememberKept = async (ids: string[]) => {
    try {
      await invoke('keep_similar', { imageIds: ids });
      return true;
    } catch (e) {
      console.error('Failed to remember the kept photos:', e);
      toast.error(t('similar.error'));
      return false;
    }
  };

  const keepAll = async () => {
    setBusy(true);
    if (await rememberKept(group.map((img) => img.id))) onDone();
    else setBusy(false);
  };

  const discard = async () => {
    setBusy(true);
    // Two or more kept together were compared by the user: do not suggest them again
    if (keep.size > 1) await rememberKept([...keep]);
    await trashImages(discarded.map((img) => img.id));
    onDone();
  };

  return (
    <section className="squircle bg-card rounded-xl p-4">
      <div className="grid gap-3 grid-cols-[repeat(auto-fill,minmax(180px,1fr))]">
        {group.map((image) => (
          <div key={image.id} className="min-w-0">
            <div className={cn('relative transition-opacity', !keep.has(image.id) && 'opacity-50 hover:opacity-100')}>
              <ThumbnailCell
                image={image}
                archivePath={archivePath}
                cacheBust={cacheBust}
                isSelectionMode={false}
                isSelected={keep.has(image.id)}
                isPreviewed={false}
                onImageClick={onView}
                onToggleSelect={toggleKeep}
              />
              {image.id === group[0].id && <Badge className="absolute bottom-1.5 left-1.5 pointer-events-none">{t('similar.suggested')}</Badge>}
            </div>
            <p className="mt-2 truncate text-xs text-foreground" title={image.file_path}>{image.filename}</p>
            <p className="text-[11px] text-muted-foreground tabular-nums">
              {[image.width && image.height && `${image.width}×${image.height}`, image.file_size && formatSize(image.file_size)].filter(Boolean).join(' · ')}
            </p>
            <Button
              variant={keep.has(image.id) ? 'default' : 'outline'}
              size="sm"
              aria-pressed={keep.has(image.id)}
              onClick={() => toggleKeep(image.id)}
              className="mt-2 w-full"
            >
              {keep.has(image.id) && <CheckIcon />}
              {t(keep.has(image.id) ? 'similar.kept' : 'similar.keep')}
            </Button>
          </div>
        ))}
      </div>
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="outline" onClick={keepAll} disabled={busy}>{t('similar.keepAll')}</Button>
        {/* At least one photo of the group always stays */}
        <Button variant="destructive" onClick={discard} disabled={busy || keep.size === 0 || discarded.length === 0}>
          <Trash2Icon />
          {t('similar.discard', { count: discarded.length })}
        </Button>
      </div>
    </section>
  );
}
