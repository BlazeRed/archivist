import { useState } from 'react';
import { ChevronDownIcon, TriangleAlertIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useImportStore } from '../stores/importStore';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

/** "25 CR2, 13 PDF": most frequent first. */
function countByExtension(paths: string[]): string {
  const counts = new Map<string, number>();
  for (const path of paths) {
    const name = path.split(/[\\/]/).pop() ?? '';
    const ext = name.includes('.') ? name.split('.').pop()!.toUpperCase() : '?';
    counts.set(ext, (counts.get(ext) ?? 0) + 1);
  }
  return [...counts].sort((a, b) => b[1] - a[1]).map(([ext, n]) => `${n} ${ext}`).join(', ');
}

/** Files of the source that stay out of the archive, with the full list on request.
 *  Shown before the import and before offering to delete the source. */
export function LeftBehind() {
  const { t } = useTranslation();
  const unsupported = useImportStore((s) => s.unsupported);
  const unreadable = useImportStore((s) => s.unreadable);
  const [open, setOpen] = useState(false);
  const total = unsupported.length + unreadable.length;
  if (total === 0) return null;

  return (
    <div className="mb-4 px-4 py-3 bg-muted rounded-lg border border-border text-sm text-foreground shrink-0">
      <div className="flex items-center gap-3">
        <TriangleAlertIcon className="size-4 text-warning-ink shrink-0" />
        <div className="flex-1 min-w-0">
          <p className="font-medium">{t('import.leftBehind', { count: total })}</p>
          {unsupported.length > 0 && (
            <p className="text-xs text-muted-foreground">{t('import.leftUnsupported', { list: countByExtension(unsupported) })}</p>
          )}
          {unreadable.length > 0 && (
            <p className="text-xs text-muted-foreground">{t('import.leftUnreadable', { count: unreadable.length })}</p>
          )}
        </div>
        <Button variant="ghost" size="sm" onClick={() => setOpen((v) => !v)} aria-expanded={open} className="shrink-0">
          {t('import.showList')}
          <ChevronDownIcon className={cn('transition-transform', open && 'rotate-180')} />
        </Button>
      </div>
      {open && (
        <ul className="mt-3 max-h-48 overflow-y-auto space-y-1 text-xs font-mono">
          {[...unreadable, ...unsupported].map((path) => <li key={path} className="break-all">{path}</li>)}
        </ul>
      )}
    </div>
  );
}
