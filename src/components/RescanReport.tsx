import { useTranslation } from 'react-i18next';
import { useUIStore } from '../stores/uiStore';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';

/** Files and folders the last rescan could not read. Mounted once in `App`: a rescan starts from several places. */
export function RescanReport() {
  const { t } = useTranslation();
  const paths = useUIStore((s) => s.rescanUnreadable);
  const setPaths = useUIStore((s) => s.setRescanUnreadable);
  const close = () => setPaths([]);

  return (
    <Dialog open={paths.length > 0} onOpenChange={(open) => { if (!open) close(); }}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{t('settings.rescanUnreadableTitle', { count: paths.length })}</DialogTitle>
          <DialogDescription>{t('settings.rescanUnreadableDesc')}</DialogDescription>
        </DialogHeader>
        <ul className="max-h-[50vh] overflow-y-auto space-y-1 text-xs font-mono">
          {paths.map((path) => <li key={path} className="break-all">{path}</li>)}
        </ul>
        <DialogFooter>
          <Button onClick={close}>{t('common.close')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
