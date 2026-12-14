import { createContext, useContext, useId, useLayoutEffect, useMemo, useState, useSyncExternalStore, type ReactNode } from 'react';
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from '../ui/alert-dialog';
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from '../ui/dialog';
import { Button } from '../ui/button';
import { Input } from '../ui/input';
import { messages, type Lang } from '../../lib/i18n';
import { DialogRequests, type DialogRequest } from './dialogRequests';
import './appDialogs.css';

const DialogContext = createContext<DialogRequests | null>(null);

export function AppDialogsProvider({ children, scope }: { children: ReactNode; scope?: string }) {
  const requests = useMemo(() => new DialogRequests(), [scope]);
  const request = useSyncExternalStore(requests.subscribe, requests.snapshot, () => null);
  useLayoutEffect(() => { requests.activate(); return () => requests.dispose(); }, [requests]);
  return <DialogContext value={requests}>
    {children}
    {request && <RequestDialog key={`${scope}:${request.id}`} request={request} requests={requests} />}
  </DialogContext>;
}

export function useAppDialogs(lang: Lang): {
  confirm: (message: string, acceptLabel?: string, returnFocus?: HTMLElement | null) => Promise<boolean>;
  prompt: (message: string, defaultValue?: string) => Promise<string | null>;
} {
  const requests = useContext(DialogContext);
  return useMemo(() => ({
    confirm: async (message: string, acceptLabel?: string, returnFocus?: HTMLElement | null) => await requests?.open('confirm', message, lang, '', acceptLabel, returnFocus) === true,
    prompt: async (message: string, defaultValue = '') => {
      const value = await requests?.open('prompt', message, lang, defaultValue);
      return typeof value === 'string' ? value : null;
    },
  }), [requests, lang]);
}

function RequestDialog({ request, requests }: { request: DialogRequest; requests: DialogRequests }) {
  const text = messages(request.lang, 'appDialog');
  const [value, setValue] = useState(request.defaultValue);
  const inputId = useId();
  const style = 'app-dialog shell-dialog';
  const cancel = () => requests.finish(request, request.kind === 'confirm' ? false : null);
  const finalFocus = () => (request.trigger?.isConnected ? request.trigger : null);
  if (request.kind === 'confirm') return <AlertDialog open onOpenChange={(open, details) => {
    if (!open) requests.finish(request, details.returnValue === 'confirm');
  }}>
    <AlertDialogContent overlayClassName="app-dialog-overlay" className={style} finalFocus={finalFocus}>
      <AlertDialogTitle>{text.confirm}</AlertDialogTitle>
      <AlertDialogDescription>{request.message}</AlertDialogDescription>
      <div className="app-dialog-actions">
        <AlertDialogCancel>{text.cancel}</AlertDialogCancel>
        <AlertDialogAction value="confirm" data-agent-confirm={request.message}>{request.acceptLabel ?? text.accept}</AlertDialogAction>
      </div>
    </AlertDialogContent>
  </AlertDialog>;
  return <Dialog open onOpenChange={open => { if (!open) cancel(); }}>
    <DialogContent overlayClassName="app-dialog-overlay" className={style} showCloseButton={false}
      initialFocus={() => document.getElementById(inputId) as HTMLElement | null}
      finalFocus={finalFocus}>
      <DialogTitle>{text.prompt}</DialogTitle>
      <DialogDescription>{request.message}</DialogDescription>
      <form onSubmit={event => { event.preventDefault(); requests.finish(request, value); }}>
        <Input id={inputId} aria-label={request.message} value={value} onChange={event => setValue(event.target.value)} autoComplete="off" />
        <div className="app-dialog-actions">
          <DialogClose render={<Button type="button" variant="outline" />}>{text.cancel}</DialogClose>
          <Button type="submit">{text.save}</Button>
        </div>
      </form>
    </DialogContent>
  </Dialog>;
}
