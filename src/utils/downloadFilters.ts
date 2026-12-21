import {
  DOWNLOAD_STATUS,
  type DownloadTask,
  type SidebarFilter,
} from "../types/download.ts";

export function upsertTask(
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

export function applyProgressUpdate(
  prev: DownloadTask[],
  incoming: DownloadTask,
  removedIds: ReadonlySet<string>,
): DownloadTask[] {
  const isRemovedTask = removedIds.has(incoming.id);
  if (isRemovedTask) {
    return prev;
  }
  return upsertTask(prev, incoming, true);
}

export function shouldNotifyCompleted(
  task: DownloadTask,
  seenCompletedIds: ReadonlySet<string>,
  removedIds: ReadonlySet<string>,
): boolean {
  const isCompleted = task.status === DOWNLOAD_STATUS.COMPLETED;
  const isAlreadySeen = seenCompletedIds.has(task.id);
  const isRemovedTask = removedIds.has(task.id);
  return isCompleted && !isAlreadySeen && !isRemovedTask;
}

export function computeFilterCounts(
  tasks: DownloadTask[],
): Record<SidebarFilter, number> {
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
}

export function filterTasks(
  tasks: DownloadTask[],
  activeFilter: SidebarFilter,
  searchQuery: string,
): DownloadTask[] {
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
}

export function computeTotalSpeedBps(tasks: DownloadTask[]): number {
  return tasks.reduce(
    (sum, t) => (t.status === "downloading" ? sum + t.speedBps : sum),
    0,
  );
}
