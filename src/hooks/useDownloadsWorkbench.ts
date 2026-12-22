import { useEffect, useRef, useState } from "react";
import { DEFAULT_SETTINGS, tauriApi } from "@/services/tauriApi";
import type {
  AddDownloadRequest,
  AppSettings,
  BrowserBatchPayload,
  BrowserDownloadPayload,
  DownloadTask,
} from "@/types/download";
import {
  applyProgressUpdate,
  shouldNotifyCompleted,
  upsertTask,
} from "@/utils/downloadFilters";
import { formatError } from "@/utils/format";

export function useDownloadsWorkbench() {
  const [tasks, setTasks] = useState<DownloadTask[]>([]);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [completedQueue, setCompletedQueue] = useState<DownloadTask[]>([]);
  const [clipboardUrl, setClipboardUrl] = useState<string | null>(null);
  const [browserDownloadQueue, setBrowserDownloadQueue] = useState<
    BrowserDownloadPayload[]
  >([]);
  const [batchPayload, setBatchPayload] = useState<BrowserBatchPayload | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const seenCompletedRef = useRef<Set<string>>(new Set());
  const removedIdsRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    let active = true;
    void tauriApi
      .listDownloads()
      .then((loaded) => {
        if (!active) return;
        for (const task of loaded) {
          if (task.status === "completed") {
            seenCompletedRef.current.add(task.id);
          }
        }
        setTasks(loaded);
      })
      .catch((err) => {
        if (active) setActionError(formatError(err));
      });

    void tauriApi
      .getSettings()
      .then((loaded) => {
        if (active) setSettings(loaded);
      })
      .catch((err) => {
        if (active) setActionError(formatError(err));
      });

    let unlisten: (() => void) | undefined;
    void tauriApi
      .onDownloadProgress((updated) => {
        if (!active) return;
        const isRemovedTask = removedIdsRef.current.has(updated.id);
        if (isRemovedTask) return;
        setTasks((prev) =>
          applyProgressUpdate(prev, updated, removedIdsRef.current),
        );
        const shouldQueueCompletion = shouldNotifyCompleted(
          updated,
          seenCompletedRef.current,
          removedIdsRef.current,
        );
        if (shouldQueueCompletion) {
          seenCompletedRef.current.add(updated.id);
          setCompletedQueue((prev) => [...prev, updated]);
        }
      })
      .then((fn) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      })
      .catch((err) => {
        if (active) setActionError(formatError(err));
      });

    let unlistenClipboard: (() => void) | undefined;
    void tauriApi
      .onClipboardUrl((detectedUrl) => {
        if (active) setClipboardUrl(detectedUrl);
      })
      .then((fn) => {
        if (active) {
          unlistenClipboard = fn;
        } else {
          fn();
        }
      })
      .catch((err) => {
        if (active) setActionError(formatError(err));
      });

    let unlistenBrowserDownload: (() => void) | undefined;
    void tauriApi
      .takePendingBrowserDownloads()
      .then((pending) => {
        if (active && pending.length > 0) {
          setBrowserDownloadQueue((prev) => [...prev, ...pending]);
        }
      })
      .catch((err) => {
        if (active) setActionError(formatError(err));
      });

    void tauriApi
      .onBrowserDownloadRequest((payload) => {
        if (active) setBrowserDownloadQueue((prev) => [...prev, payload]);
      })
      .then((fn) => {
        if (active) {
          unlistenBrowserDownload = fn;
        } else {
          fn();
        }
      })
      .catch((err) => {
        if (active) setActionError(formatError(err));
      });

    let unlistenBatch: (() => void) | undefined;
    void tauriApi
      .onBrowserBatchLinks((payload) => {
        if (active) setBatchPayload(payload);
      })
      .then((fn) => {
        if (active) {
          unlistenBatch = fn;
        } else {
          fn();
        }
      })
      .catch((err) => {
        if (active) setActionError(formatError(err));
      });

    return () => {
      active = false;
      unlisten?.();
      unlistenClipboard?.();
      unlistenBrowserDownload?.();
      unlistenBatch?.();
    };
  }, []);

  async function runAction(action: () => Promise<void>) {
    setActionError(null);
    try {
      await action();
    } catch (err) {
      setActionError(formatError(err));
    }
  }

  async function addDownload(req: AddDownloadRequest): Promise<DownloadTask> {
    const created = await tauriApi.addDownload(req);
    removedIdsRef.current.delete(created.id);
    setActionError(null);
    setTasks((prev) => upsertTask(prev, created, false));
    return created;
  }

  async function addBatchDownloads(requests: AddDownloadRequest[]): Promise<void> {
    setActionError(null);
    const errors: string[] = [];
    for (const req of requests) {
      try {
        await addDownload(req);
      } catch (err) {
        errors.push(`${req.url}: ${formatError(err)}`);
      }
    }
    if (errors.length > 0) {
      setActionError(
        `Added ${requests.length - errors.length}/${requests.length} links. Failed: ${errors[0]}`,
      );
    }
  }

  async function pauseById(id: string) {
    await runAction(() => tauriApi.pauseDownload(id));
  }

  async function resumeById(id: string) {
    await runAction(() => tauriApi.resumeDownload(id));
  }

  async function openFolder(task: DownloadTask) {
    await runAction(() => tauriApi.openDownloadFolder(task.saveDir, task.filename));
  }

  async function removeById(id: string, deleteFile = false): Promise<boolean> {
    const alreadyMarkedRemoved = removedIdsRef.current.has(id);
    removedIdsRef.current.add(id);
    let removed = false;
    await runAction(async () => {
      await tauriApi.removeDownload(id, deleteFile);
      seenCompletedRef.current.delete(id);
      setCompletedQueue((prev) => prev.filter((t) => t.id !== id));
      setTasks((prev) => prev.filter((t) => t.id !== id));
      removed = true;
    });
    const shouldRollbackRemovalMark = !removed && !alreadyMarkedRemoved;
    if (shouldRollbackRemovalMark) {
      removedIdsRef.current.delete(id);
    }
    return removed;
  }

  async function saveSettings(next: AppSettings) {
    const saved = await tauriApi.updateSettings(next);
    setSettings(saved);
  }

  return {
    tasks,
    settings,
    completedQueue,
    clipboardUrl,
    clearClipboardUrl: () => setClipboardUrl(null),
    browserDownloadQueue,
    shiftBrowserDownload: () => setBrowserDownloadQueue((prev) => prev.slice(1)),
    batchPayload,
    clearBatchPayload: () => setBatchPayload(null),
    actionError,
    dismissError: () => setActionError(null),
    shiftCompleted: () => setCompletedQueue((prev) => prev.slice(1)),
    addDownload,
    addBatchDownloads,
    pauseById,
    resumeById,
    openFolder,
    removeById,
    saveSettings,
  };
}
