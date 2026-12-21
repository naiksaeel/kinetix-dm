import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { DOWNLOAD_STATUS, type DownloadTask } from "../src/types/download.ts";
import {
  applyProgressUpdate,
  shouldNotifyCompleted,
  upsertTask,
} from "../src/utils/downloadFilters.ts";

function makeTask(overrides: Partial<DownloadTask> = {}): DownloadTask {
  return {
    id: "dl-1",
    url: "https://example.com/archive.zip",
    filename: "archive.zip",
    saveDir: "C:\\Downloads",
    category: "compressed",
    totalBytes: 1024,
    downloadedBytes: 512,
    speedBps: 128,
    etaSeconds: 4,
    status: DOWNLOAD_STATUS.DOWNLOADING,
    supportsRanges: true,
    connections: 4,
    requestedConnections: 4,
    segments: [],
    createdAt: "0",
    ...overrides,
  };
}

describe("downloadFilters progress guards", () => {
  it("ignores delayed progress events for removed task IDs", () => {
    const existing = makeTask({ id: "dl-keep" });
    const removedUpdate = makeTask({ id: "dl-removed", downloadedBytes: 900 });
    const removedIds = new Set(["dl-removed"]);

    const next = applyProgressUpdate([existing], removedUpdate, removedIds);

    assert.equal(next.length, 1);
    assert.equal(next[0].id, "dl-keep");
  });

  it("still accepts progress for new non-removed task IDs before add resolves", () => {
    const existing = makeTask({ id: "dl-existing" });
    const incomingNew = makeTask({
      id: "dl-new",
      status: DOWNLOAD_STATUS.DOWNLOADING,
      downloadedBytes: 256,
    });
    const removedIds = new Set<string>();

    const afterProgress = applyProgressUpdate([existing], incomingNew, removedIds);
    assert.deepEqual(
      afterProgress.map((t) => t.id),
      ["dl-new", "dl-existing"],
    );

    const staleQueued = makeTask({
      id: "dl-new",
      status: DOWNLOAD_STATUS.QUEUED,
      downloadedBytes: 0,
    });
    const afterAddResolve = upsertTask(afterProgress, staleQueued, false);
    assert.equal(afterAddResolve[0].status, DOWNLOAD_STATUS.DOWNLOADING);
    assert.equal(afterAddResolve[0].downloadedBytes, 256);
  });

  it("updates existing non-removed tasks in place", () => {
    const initial = makeTask({ id: "dl-1", downloadedBytes: 100 });
    const updated = makeTask({ id: "dl-1", downloadedBytes: 700 });

    const next = applyProgressUpdate([initial], updated, new Set());
    assert.equal(next.length, 1);
    assert.equal(next[0].downloadedBytes, 700);
  });

  it("suppresses completion notifications for removed or already-seen tasks", () => {
    const completed = makeTask({
      id: "dl-done",
      status: DOWNLOAD_STATUS.COMPLETED,
    });
    const downloading = makeTask({
      id: "dl-live",
      status: DOWNLOAD_STATUS.DOWNLOADING,
    });

    assert.equal(shouldNotifyCompleted(completed, new Set(), new Set()), true);
    assert.equal(
      shouldNotifyCompleted(completed, new Set(), new Set(["dl-done"])),
      false,
    );
    assert.equal(
      shouldNotifyCompleted(completed, new Set(["dl-done"]), new Set()),
      false,
    );
    assert.equal(shouldNotifyCompleted(downloading, new Set(), new Set()), false);
  });
});
