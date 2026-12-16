import { useEffect, useMemo, useRef, useState } from "react";
import { X } from "lucide-react";
import { DownloadTable } from "@/components/downloads/DownloadTable";
import { SegmentInspector } from "@/components/downloads/SegmentInspector";
import { AppShell } from "@/components/layout/AppShell";
import { CategorySidebar } from "@/components/layout/CategorySidebar";
import { StatusBar } from "@/components/layout/StatusBar";
import { TitleToolbar } from "@/components/layout/TitleToolbar";
import { AddDownloadModal } from "@/components/modals/AddDownloadModal";
import { DownloadCompleteModal } from "@/components/modals/DownloadCompleteModal";
import { RemoveDownloadModal } from "@/components/modals/RemoveDownloadModal";
import { SettingsModal } from "@/components/modals/SettingsModal";
import { TooltipProvider } from "@/components/ui/tooltip";
import { tauriApi } from "@/services/tauriApi";
import type {
  AddDownloadRequest,
  AppSettings,
  DownloadTask,
  SidebarFilter,
} from "@/types/download";
import { formatError } from "@/utils/format";

const INITIAL_SETTINGS: AppSettings = {
  defaultSaveDir: "Downloads",
  defaultConnections: 8,
  maxConcurrentDownloads: 3,
  globalSpeedLimitBps: null,
  clipboardWatch: true,
  minimizeToTray: true,
};

function upsertTask(
  prev: DownloadTask[],
  incoming: DownloadTask,
  overwriteExisting: boolean,
): DownloadTask[] {
  const exists = prev.some((t) => t.id === incoming.id);
  if (!exists) return [incoming, ...prev];
  return overwriteExisting
    ? prev.map((t) => (t.id === incoming.id ? incoming : t))
    : prev;
}

export function App() {
  const [tasks, setTasks] = useState<DownloadTask[]>([]);
  const [settings, setSettings] = useState<AppSettings>(INITIAL_SETTINGS);
  const [activeFilter, setActiveFilter] = useState<SidebarFilter>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [showAddModal, setShowAddModal] = useState(false);
  const [showSettingsModal, setShowSettingsModal] = useState(false);
  const [pendingRemoveTask, setPendingRemoveTask] = useState<DownloadTask | null>(null);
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

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setShowAddModal(true);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const counts = useMemo(() => {
    const map: Record<SidebarFilter, number> = {
      all: tasks.length,
      "status:active": 0,
      "status:queued": 0,
      "status:completed": 0,
      video: 0,
      programs: 0,
      documents: 0,
      compressed: 0,
      music: 0,
    };
    for (const task of tasks) {
      if (task.status === "downloading") map["status:active"] += 1;
      if (task.status === "queued") map["status:queued"] += 1;
      if (task.status === "completed") map["status:completed"] += 1;
      map[task.category] += 1;
    }
    return map;
  }, [tasks]);

  const filteredTasks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return tasks.filter((task) => {
      if (activeFilter === "status:active" && task.status !== "downloading") return false;
      if (activeFilter === "status:queued" && task.status !== "queued") return false;
      if (activeFilter === "status:completed" && task.status !== "completed") return false;
      if (
        activeFilter !== "all" &&
        !activeFilter.startsWith("status:") &&
        task.category !== activeFilter
      ) {
        return false;
      }
      if (q && !task.filename.toLowerCase().includes(q) && !task.url.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
  }, [tasks, activeFilter, searchQuery]);

  const selectedTask = useMemo(
    () => tasks.find((t) => t.id === selectedId) ?? null,
    [tasks, selectedId],
  );

  const totalSpeedBps = useMemo(
    () =>
      tasks.reduce(
        (sum, t) => (t.status === "downloading" ? sum + t.speedBps : sum),
        0,
      ),
    [tasks],
  );

  async function runAction(action: () => Promise<void>) {
    setActionError(null);
    try {
      await action();
    } catch (err) {
      setActionError(formatError(err));
    }
  }

  async function handleAddDownload(req: AddDownloadRequest) {
    const created = await tauriApi.addDownload(req);
    setActionError(null);
    setTasks((prev) => upsertTask(prev, created, false));
    setSelectedId(created.id);
  }

  async function handlePauseById(id: string) {
    await runAction(() => tauriApi.pauseDownload(id));
  }

  async function handleResumeById(id: string) {
    await runAction(() => tauriApi.resumeDownload(id));
  }

  async function handleOpenFolder(task: DownloadTask) {
    await runAction(() => tauriApi.openDownloadFolder(task.saveDir, task.filename));
  }

  async function handleRemoveById(id: string, deleteFile = false) {
    await runAction(async () => {
      await tauriApi.removeDownload(id, deleteFile);
      setTasks((prev) => prev.filter((t) => t.id !== id));
      if (selectedId === id) setSelectedId(null);
    });
  }

  async function handleSaveSettings(next: AppSettings) {
    const saved = await tauriApi.updateSettings(next);
    setSettings(saved);
  }

  return (
    <TooltipProvider delayDuration={300}>
      <AppShell
        toolbar={
          <TitleToolbar
            hasSelection={selectedTask !== null}
            canPause={selectedTask?.status === "downloading"}
            canResume={
              selectedTask?.status === "paused" || selectedTask?.status === "error"
            }
            searchQuery={searchQuery}
            onSearchChange={setSearchQuery}
            onAddClick={() => setShowAddModal(true)}
            onResumeSelected={() => selectedTask && void handleResumeById(selectedTask.id)}
            onPauseSelected={() => selectedTask && void handlePauseById(selectedTask.id)}
            onDeleteSelected={() => selectedTask && setPendingRemoveTask(selectedTask)}
            onSettingsClick={() => setShowSettingsModal(true)}
          />
        }
        sidebar={
          <CategorySidebar
            activeFilter={activeFilter}
            counts={counts}
            onSelectFilter={setActiveFilter}
          />
        }
        main={
          <div className="flex h-full flex-col">
            {actionError && (
              <div
                role="alert"
                className="flex items-center justify-between gap-2 border-b border-destructive/40 bg-destructive/10 px-3 py-1.5 text-xs text-destructive"
              >
                <span className="truncate" title={actionError}>
                  {actionError}
                </span>
                <button
                  type="button"
                  aria-label="Dismiss error"
                  onClick={() => setActionError(null)}
                  className="rounded p-0.5 hover:bg-destructive/20"
                >
                  <X className="size-3.5" />
                </button>
              </div>
            )}
            <div className="min-h-0 flex-1 overflow-auto">
              <DownloadTable
                tasks={filteredTasks}
                selectedId={selectedId}
                onSelect={setSelectedId}
                onAddClick={() => setShowAddModal(true)}
                onPause={(id) => void handlePauseById(id)}
                onResume={(id) => void handleResumeById(id)}
                onOpenFolder={(task) => void handleOpenFolder(task)}
                onRemove={(id, deleteFile) => void handleRemoveById(id, deleteFile)}
              />
            </div>
          </div>
        }
        inspector={<SegmentInspector task={selectedTask} />}
        statusBar={
          <StatusBar
            activeCount={counts["status:active"]}
            queuedCount={counts["status:queued"]}
            totalSpeedBps={totalSpeedBps}
            speedLimitBps={settings.globalSpeedLimitBps}
          />
        }
      />

      <AddDownloadModal
        open={showAddModal}
        defaultConnections={settings.defaultConnections}
        defaultSaveDir={settings.defaultSaveDir}
        onClose={() => setShowAddModal(false)}
        onSubmit={handleAddDownload}
      />

      <SettingsModal
        open={showSettingsModal}
        settings={settings}
        onClose={() => setShowSettingsModal(false)}
        onSave={handleSaveSettings}
      />

      <DownloadCompleteModal
        task={completedQueue[0] ?? null}
        onClose={() => setCompletedQueue((prev) => prev.slice(1))}
      />

      <RemoveDownloadModal
        task={pendingRemoveTask}
        onClose={() => setPendingRemoveTask(null)}
        onConfirm={handleRemoveById}
      />
    </TooltipProvider>
  );
}

export default App;
