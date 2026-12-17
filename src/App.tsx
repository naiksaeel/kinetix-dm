import { useEffect, useMemo, useRef, useState } from "react";
import { DownloadTable } from "@/components/downloads/DownloadTable";
import { SegmentInspector } from "@/components/downloads/SegmentInspector";
import { AppShell } from "@/components/layout/AppShell";
import { CategorySidebar } from "@/components/layout/CategorySidebar";
import { ErrorBanner } from "@/components/layout/ErrorBanner";
import { StatusBar } from "@/components/layout/StatusBar";
import { TitleToolbar } from "@/components/layout/TitleToolbar";
import { AddDownloadModal } from "@/components/modals/AddDownloadModal";
import { DownloadCompleteModal } from "@/components/modals/DownloadCompleteModal";
import { RemoveDownloadModal } from "@/components/modals/RemoveDownloadModal";
import { SettingsModal } from "@/components/modals/SettingsModal";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useDownloadsWorkbench } from "@/hooks/useDownloadsWorkbench";
import type { AddDownloadRequest, DownloadTask, SidebarFilter } from "@/types/download";
import {
  computeFilterCounts,
  computeTotalSpeedBps,
  filterTasks,
} from "@/utils/downloadFilters";
import {
  isAddUrlShortcut,
  resolveWorkbenchShortcut,
} from "@/utils/keyboardShortcuts";

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  return (
    target.closest(
      'input, textarea, select, [contenteditable="true"], [contenteditable=""]',
    ) !== null
  );
}

function isInteractiveTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return (
    target.closest(
      'button, a[href], summary, [role="button"], [role="menuitem"], [role="switch"], [role="checkbox"], [role="radio"], [role="slider"], [role="tab"]',
    ) !== null
  );
}

export function App() {
  const {
    tasks,
    settings,
    completedQueue,
    actionError,
    dismissError,
    shiftCompleted,
    addDownload,
    pauseById,
    resumeById,
    openFolder,
    removeById,
    saveSettings,
  } = useDownloadsWorkbench();

  const [activeFilter, setActiveFilter] = useState<SidebarFilter>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [showAddModal, setShowAddModal] = useState(false);
  const [showSettingsModal, setShowSettingsModal] = useState(false);
  const [pendingRemoveTask, setPendingRemoveTask] = useState<DownloadTask | null>(null);

  const counts = useMemo(() => computeFilterCounts(tasks), [tasks]);
  const filteredTasks = useMemo(
    () => filterTasks(tasks, activeFilter, searchQuery),
    [tasks, activeFilter, searchQuery],
  );
  const selectedTask = useMemo(
    () => tasks.find((t) => t.id === selectedId) ?? null,
    [tasks, selectedId],
  );
  const totalSpeedBps = useMemo(() => computeTotalSpeedBps(tasks), [tasks]);

  const hasOpenModal =
    showAddModal ||
    showSettingsModal ||
    pendingRemoveTask !== null ||
    completedQueue.length > 0;

  const shortcutStateRef = useRef({
    hasOpenModal: false,
    showAddModal: false,
    showSettingsModal: false,
    pendingRemoveTask: null as DownloadTask | null,
    hasCompletedModal: false,
    selectedTask: null as DownloadTask | null,
    pauseById,
    resumeById,
    shiftCompleted,
  });

  useEffect(() => {
    shortcutStateRef.current = {
      hasOpenModal,
      showAddModal,
      showSettingsModal,
      pendingRemoveTask,
      hasCompletedModal: completedQueue.length > 0,
      selectedTask,
      pauseById,
      resumeById,
      shiftCompleted,
    };
  });

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isAddUrlShortcut(e)) {
        e.preventDefault();
      }

      const state = shortcutStateRef.current;
      const action = resolveWorkbenchShortcut(e, {
        hasOpenModal: state.hasOpenModal,
        selectedStatus: state.selectedTask?.status ?? null,
        isEditableTarget: isEditableTarget(e.target),
        isInteractiveTarget: isInteractiveTarget(e.target),
        isMenuOpen: document.querySelector('[role="menu"]') !== null,
      });

      if (!action) return;

      e.preventDefault();
      switch (action.type) {
        case "open-add-modal":
          setShowAddModal(true);
          break;
        case "close-modal":
          if (state.pendingRemoveTask) {
            setPendingRemoveTask(null);
          } else if (state.hasCompletedModal) {
            state.shiftCompleted();
          } else if (state.showSettingsModal) {
            setShowSettingsModal(false);
          } else if (state.showAddModal) {
            setShowAddModal(false);
          }
          break;
        case "request-remove-selected":
          if (state.selectedTask) {
            setPendingRemoveTask(state.selectedTask);
          }
          break;
        case "pause-selected":
          if (state.selectedTask) {
            void state.pauseById(state.selectedTask.id);
          }
          break;
        case "resume-selected":
          if (state.selectedTask) {
            void state.resumeById(state.selectedTask.id);
          }
          break;
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  async function handleAddDownload(req: AddDownloadRequest) {
    const created = await addDownload(req);
    setSelectedId(created.id);
  }

  async function handleRemoveDownload(id: string, deleteFile = false) {
    const removed = await removeById(id, deleteFile);
    if (removed && selectedId === id) {
      setSelectedId(null);
    }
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
            onResumeSelected={() => selectedTask && void resumeById(selectedTask.id)}
            onPauseSelected={() => selectedTask && void pauseById(selectedTask.id)}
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
            <ErrorBanner message={actionError} onDismiss={dismissError} />
            <div className="min-h-0 flex-1 overflow-auto">
              <DownloadTable
                tasks={filteredTasks}
                selectedId={selectedId}
                onSelect={setSelectedId}
                onAddClick={() => setShowAddModal(true)}
                onPause={(id) => void pauseById(id)}
                onResume={(id) => void resumeById(id)}
                onOpenFolder={(task) => void openFolder(task)}
                onRemove={(id, deleteFile) => void handleRemoveDownload(id, deleteFile)}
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
        onSave={saveSettings}
      />

      <DownloadCompleteModal
        task={completedQueue[0] ?? null}
        onClose={shiftCompleted}
      />

      <RemoveDownloadModal
        task={pendingRemoveTask}
        onClose={() => setPendingRemoveTask(null)}
        onConfirm={handleRemoveDownload}
      />
    </TooltipProvider>
  );
}

export default App;
