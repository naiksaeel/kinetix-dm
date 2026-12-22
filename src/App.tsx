import { useMemo, useState } from "react";
import { DownloadTable } from "@/components/downloads/DownloadTable";
import { SegmentInspector } from "@/components/downloads/SegmentInspector";
import { AppShell } from "@/components/layout/AppShell";
import { CategorySidebar } from "@/components/layout/CategorySidebar";
import { ErrorBanner } from "@/components/layout/ErrorBanner";
import { StatusBar } from "@/components/layout/StatusBar";
import { TitleToolbar } from "@/components/layout/TitleToolbar";
import { AddDownloadModal } from "@/components/modals/AddDownloadModal";
import { BatchGrabberModal } from "@/components/modals/BatchGrabberModal";
import { DownloadCompleteModal } from "@/components/modals/DownloadCompleteModal";
import { RemoveDownloadModal } from "@/components/modals/RemoveDownloadModal";
import { SettingsModal } from "@/components/modals/SettingsModal";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useDownloadsWorkbench } from "@/hooks/useDownloadsWorkbench";
import { useWorkbenchShortcuts } from "@/hooks/useWorkbenchShortcuts";
import {
  type AddDownloadRequest,
  type SidebarFilter,
} from "@/types/download";
import {
  computeFilterCounts,
  computeTotalSpeedBps,
  filterTasks,
} from "@/utils/downloadFilters";
import {
  PAUSABLE_STATUSES,
  RESUMABLE_STATUSES,
} from "@/utils/keyboardShortcuts";

export function App() {
  const {
    tasks,
    settings,
    completedQueue,
    clipboardUrl,
    clearClipboardUrl,
    browserDownloadQueue,
    shiftBrowserDownload,
    batchPayload,
    clearBatchPayload,
    actionError,
    dismissError,
    shiftCompleted,
    addDownload,
    addBatchDownloads,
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
  const [pendingRemoveId, setPendingRemoveId] = useState<string | null>(null);

  const counts = useMemo(() => computeFilterCounts(tasks), [tasks]);
  const filteredTasks = useMemo(
    () => filterTasks(tasks, activeFilter, searchQuery),
    [tasks, activeFilter, searchQuery],
  );
  const selectedTask = useMemo(
    () => tasks.find((t) => t.id === selectedId) ?? null,
    [tasks, selectedId],
  );
  const pendingRemoveTask = useMemo(
    () =>
      pendingRemoveId !== null
        ? (tasks.find((t) => t.id === pendingRemoveId) ?? null)
        : null,
    [tasks, pendingRemoveId],
  );
  const totalSpeedBps = useMemo(() => computeTotalSpeedBps(tasks), [tasks]);
  const hasSelection = selectedTask !== null;
  const canPauseSelected =
    selectedTask !== null && PAUSABLE_STATUSES.has(selectedTask.status);
  const canResumeSelected =
    selectedTask !== null && RESUMABLE_STATUSES.has(selectedTask.status);
  const activeBrowserPrompt = browserDownloadQueue[0] ?? null;
  const hasOtherModalOpen =
    showSettingsModal ||
    pendingRemoveTask !== null ||
    completedQueue.length > 0 ||
    batchPayload !== null;
  const isAddModalOpen =
    showAddModal ||
    activeBrowserPrompt !== null ||
    (clipboardUrl !== null && !hasOtherModalOpen);

  function closeAddModal() {
    if (activeBrowserPrompt !== null) {
      shiftBrowserDownload();
      return;
    }
    setShowAddModal(false);
    clearClipboardUrl();
  }

  useWorkbenchShortcuts({
    selectedTask,
    showAddModal: isAddModalOpen,
    showSettingsModal,
    pendingRemoveTask,
    hasCompletedModal: completedQueue.length > 0,
    hasBatchModal: batchPayload !== null,
    onOpenAddModal: () => setShowAddModal(true),
    onCloseAddModal: closeAddModal,
    onCloseSettingsModal: () => setShowSettingsModal(false),
    onCloseRemoveModal: () => setPendingRemoveId(null),
    onCloseCompletedModal: shiftCompleted,
    onCloseBatchModal: clearBatchPayload,
    onRequestRemove: (task) => setPendingRemoveId(task.id),
    onPause: (id) => void pauseById(id),
    onResume: (id) => void resumeById(id),
  });

  async function handleAddDownload(req: AddDownloadRequest) {
    const created = await addDownload(req);
    setSelectedId(created.id);
  }

  async function handleRemoveDownload(id: string, deleteFile = false) {
    const removed = await removeById(id, deleteFile);
    const shouldClearSelected = removed && selectedId === id;
    if (shouldClearSelected) {
      setSelectedId(null);
    }
    const shouldClearPendingRemove = removed && pendingRemoveId === id;
    if (shouldClearPendingRemove) {
      setPendingRemoveId(null);
    }
  }

  return (
    <TooltipProvider delayDuration={300}>
      <AppShell
        toolbar={
          <TitleToolbar
            hasSelection={hasSelection}
            canPause={canPauseSelected}
            canResume={canResumeSelected}
            searchQuery={searchQuery}
            onSearchChange={setSearchQuery}
            onAddClick={() => setShowAddModal(true)}
            onResumeSelected={() => selectedTask && void resumeById(selectedTask.id)}
            onPauseSelected={() => selectedTask && void pauseById(selectedTask.id)}
            onDeleteSelected={() => selectedTask && setPendingRemoveId(selectedTask.id)}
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
        open={isAddModalOpen}
        initialUrl={
          activeBrowserPrompt?.url ?? (showAddModal ? null : clipboardUrl)
        }
        initialFilename={activeBrowserPrompt?.filename ?? null}
        initialSaveDir={activeBrowserPrompt?.saveDir ?? null}
        initialConnections={activeBrowserPrompt?.connections ?? null}
        initialHeaders={activeBrowserPrompt?.requestHeaders ?? null}
        isBrowserPrompt={activeBrowserPrompt !== null}
        defaultConnections={settings.defaultConnections}
        defaultSaveDir={settings.defaultSaveDir}
        onClose={closeAddModal}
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
        onClose={() => setPendingRemoveId(null)}
        onConfirm={handleRemoveDownload}
      />

      <BatchGrabberModal
        payload={batchPayload}
        defaultSaveDir={settings.defaultSaveDir}
        defaultConnections={settings.defaultConnections}
        onClose={clearBatchPayload}
        onSubmitBatch={addBatchDownloads}
      />
    </TooltipProvider>
  );
}

export default App;
