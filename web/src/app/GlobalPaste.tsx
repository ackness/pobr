import { useEffect, useRef } from 'react';
import { useAppDialogs } from '../components/shared/AppDialogs';
import type { BuildSession } from '../hooks/useBuildSession';
import { t, type Lang } from '../lib/i18n';
import { looksLikeBuild } from './pasteImport';
import { isTyping } from './shortcuts';

/** Paste a PoB code or a share link anywhere outside a text field and the app offers to import it. */
export function GlobalPaste({ session, lang, onImported }: { session: BuildSession; lang: Lang; onImported: () => void }) {
  const dialogs = useAppDialogs(lang);
  const sessionRef = useRef(session);
  sessionRef.current = session;
  const onImportedRef = useRef(onImported);
  onImportedRef.current = onImported;
  const pendingRef = useRef(false);
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);
  useEffect(() => {
    const onPaste = async (event: ClipboardEvent) => {
      if (isTyping(event.target)) return;
      const text = event.clipboardData?.getData('text') ?? '';
      if (!looksLikeBuild(text)) return;
      event.preventDefault();
      if (pendingRef.current || sessionRef.current.busy) return;
      pendingRef.current = true;
      try {
        if (!await dialogs.confirm(t(lang, 'import.confirmPastedBuild'))) return;
        if (!mountedRef.current || sessionRef.current.busy) return;
        if (await sessionRef.current.importCode(text.trim(), { destination: 'newBuild' }) && mountedRef.current) {
          onImportedRef.current();
        }
      } finally {
        pendingRef.current = false;
      }
    };
    document.addEventListener('paste', onPaste);
    return () => document.removeEventListener('paste', onPaste);
  }, [dialogs, lang]);
  return null;
}
