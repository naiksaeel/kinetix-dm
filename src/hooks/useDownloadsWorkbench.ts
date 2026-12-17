import { useEffect, useRef, useState } from "react";
import { DEFAULT_SETTINGS, tauriApi } from "@/services/tauriApi";
import type {
  AddDownloadRequest,
  AppSettings,
  DownloadTask,
} from "@/types/download";
import { upsertTask } from "@/utils/downloadFilters";
import { formatError } from "@/utils/format";

export function useDownloadsWorkbench() {
  const [tasks, setTasks] = useState<DownloadTask[]>([]);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [completedQueue, setCompletedQueue] = useState<DownloadTask[]>([]);
  const [actionError, setActionError] = useState<string | null>(null);
  const seenCompletedRef = useRef<Set<string>>(new Set());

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
        setTasks((prev) => upsertTask(prev, updated, true));
        if (updated.status === "completed" && !seenCompletedRef.current.has(updated.id)) {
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

    return () => {
      active = false;
      unlisten?.();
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
    setActionError(null);
    setTasks((prev) => upsertTask(prev, created, false));
    return created;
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
    let removed = false;
    await runAction(async () => {
      await tauriApi.removeDownload(id, deleteFile);
      setTasks((prev) => prev.filter((t) => t.id !== id));
      removed = true;
    });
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
    actionError,
    dismissError: () => setActionError(null),
    shiftCompleted: () => setCompletedQueue((prev) => prev.slice(1)),
    addDownload,
    pauseById,
    resumeById,
    openFolder,
    removeById,
    saveSettings,
  };
}
