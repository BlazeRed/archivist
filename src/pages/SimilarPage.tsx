import { useState } from 'react';
import { CheckIcon, LoaderCircleIcon, SearchIcon, Trash2Icon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast } from 'sonner';
import { useAppConfigStore } from '../stores/appConfigStore';
import { useTimelineStore } from '../stores/timelineStore';
import { useUIStore } from '../stores/uiStore';
import { useTrashImages } from '../hooks/useTrash';
import { ArchiveNotSet } from '../components/ArchiveNotSet';
import { InfoPill, ROW_BUTTON } from '../components/FloatingSelectionBar';
import { ImageDetail } from '../components/ImageDetail';
import { formatSize } from '../components/ImageMetadata';
import { FloatingScroll, ThumbnailCell } from '../components/ThumbnailGrid';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import type { Image } from '../types';

const GROUPS_PER_PAGE = 50;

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
  const [progress, setProgress] = useState<{ current: number; total: number } | null>(null);
  const [visible, setVisible] = useState(GROUPS_PER_PAGE);
  const [viewing, setViewing] = useState<Image[]>([]);
  const selectImage = useTimelineStore((s) => s.selectImage);

  const search = async () => {
    setProgress({ current: 0, total: 0 });
    const unlisten = await listen<{ current: number; total: number }>('similar_progress', (e) =>
      setProgress((prev) => ({ current: Math.max(prev?.current ?? 0, e.payload.current), total: e.payload.total })));
    try {
      setGroups(await invoke<Image[][]>('find_similar'));
      setVisible(GROUPS_PER_PAGE);
    } catch (e) {
      console.error('Similar search failed:', e);
      toast.error(t('similar.error'));
    } finally {
      unlisten();
      setProgress(null);
    }
  };

  const removeGroup = (group: Image[]) => setGroups((prev) => prev?.filter((g) => g !== group) ?? null);

  const view = (group: Image[], image: Image) => {
    setViewing(group);
    selectImage(image);
  };

  return (
    <div className="relative h-screen -mt-[var(--topbar-offset)]">
      <FloatingScroll
        toolbar={
          <>
            {groups !== null && groups.length > 0 && <InfoPill>{t('similar.groups', { count: groups.length })}</InfoPill>}
            <Button onClick={search} disabled={progress !== null} className={ROW_BUTTON}>
              {progress !== null ? <LoaderCircleIcon className="animate-spin" /> : <SearchIcon />}
              {progress !== null && progress.total > 0
                ? t('similar.searching', { current: progress.current, total: progress.total })
                : t('similar.search')}
            </Button>
          </>
        }
      >
        {groups === null || groups.length === 0 ? (
          <div className="flex items-center justify-center h-full">
            <p className="text-muted-foreground text-sm text-center max-w-sm">{t(groups === null ? 'similar.intro' : 'similar.none')}</p>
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
            <div className="relative">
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
