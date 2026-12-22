import { useEffect, useMemo, useState } from "react";
import { FolderOpen, Search } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import { tauriApi } from "@/services/tauriApi";
import type { AddDownloadRequest, BrowserBatchPayload } from "@/types/download";
import {
  BATCH_FILTER,
  buildBatchDownloadRequests,
  filterBatchLinks,
  normalizeBatchLinks,
  type BatchLinkFilter,
} from "@/utils/batchLinks";
import { formatError } from "@/utils/format";
import { CONNECTIONS_BOUNDS, parseBoundedInteger } from "@/utils/settingsForm";

interface BatchGrabberModalProps {
  payload: BrowserBatchPayload | null;
  defaultSaveDir: string;
  defaultConnections: number;
  onClose: () => void;
  onSubmitBatch: (requests: AddDownloadRequest[]) => Promise<void>;
}

const FILTER_OPTIONS: { id: BatchLinkFilter; label: string }[] = [
  { id: BATCH_FILTER.ALL, label: "All" },
  { id: BATCH_FILTER.VIDEO, label: "Video" },
  { id: BATCH_FILTER.PROGRAMS, label: "Programs" },
  { id: BATCH_FILTER.COMPRESSED, label: "Compressed" },
  { id: BATCH_FILTER.DOCUMENTS, label: "Documents" },
  { id: BATCH_FILTER.MUSIC, label: "Music" },
];

export function BatchGrabberModal({
  payload,
  defaultSaveDir,
  defaultConnections,
  onClose,
  onSubmitBatch,
}: BatchGrabberModalProps) {
  const [filter, setFilter] = useState<BatchLinkFilter>(BATCH_FILTER.ALL);
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedUrls, setSelectedUrls] = useState<Set<string>>(new Set());
  const [saveDir, setSaveDir] = useState(defaultSaveDir);
  const [connectionsInput, setConnectionsInput] = useState(String(defaultConnections));
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const normalizedEntries = useMemo(
    () => (payload ? normalizeBatchLinks(payload.links) : []),
    [payload],
  );
  const visibleEntries = useMemo(
    () => filterBatchLinks(normalizedEntries, filter, searchQuery),
    [normalizedEntries, filter, searchQuery],
  );

  useEffect(() => {
    if (!payload) return;
    setFilter(BATCH_FILTER.ALL);
    setSearchQuery("");
    setSaveDir(defaultSaveDir);
    setConnectionsInput(String(defaultConnections));
    setSelectedUrls(new Set(normalizeBatchLinks(payload.links).map((e) => e.url)));
    setError(null);
    setSubmitting(false);
  }, [payload, defaultSaveDir, defaultConnections]);

  function toggleUrl(url: string) {
    setSelectedUrls((prev) => {
      const next = new Set(prev);
      if (next.has(url)) {
        next.delete(url);
      } else {
        next.add(url);
      }
      return next;
    });
  }

  function selectVisible() {
    setSelectedUrls((prev) => {
      const next = new Set(prev);
      for (const entry of visibleEntries) next.add(entry.url);
      return next;
    });
  }

  function clearVisible() {
    setSelectedUrls((prev) => {
      const next = new Set(prev);
      for (const entry of visibleEntries) next.delete(entry.url);
      return next;
    });
  }

  async function handleBrowseFolder() {
    try {
      const selected = await tauriApi.pickFolder(saveDir, "Select Batch Save Folder");
      if (selected) setSaveDir(selected);
    } catch (err) {
      setError(formatError(err));
    }
  }

  async function handleSubmit() {
    if (!payload) return;
    const chosenEntries = normalizedEntries.filter((entry) => selectedUrls.has(entry.url));
    if (chosenEntries.length === 0) {
      setError("Select at least one link to download.");
      return;
    }
    const parsedConnections = parseBoundedInteger(
      connectionsInput,
      CONNECTIONS_BOUNDS.MIN,
      CONNECTIONS_BOUNDS.MAX,
      "Connections",
    );
    if (!parsedConnections.ok) {
      setError(parsedConnections.error);
      return;
    }

    setError(null);
    setSubmitting(true);
    try {
      const requests = buildBatchDownloadRequests(
        chosenEntries,
        payload,
        saveDir,
        parsedConnections.value,
      );
      await onSubmitBatch(requests);
      onClose();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <Dialog open={payload !== null} onOpenChange={(nextOpen) => !nextOpen && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle className="text-sm font-semibold">
            Batch Link Grabber ({normalizedEntries.length} links)
          </DialogTitle>
        </DialogHeader>

        <div className="space-y-2.5 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1">
              {FILTER_OPTIONS.map((option) => {
                const isActive = filter === option.id;
                return (
                  <Button
                    key={option.id}
                    type="button"
                    size="sm"
                    variant={isActive ? "secondary" : "outline"}
                    onClick={() => setFilter(option.id)}
                    className="h-7 px-2 text-[11px]"
                  >
                    {option.label}
                  </Button>
                );
              })}
            </div>
            <div className="relative flex items-center">
              <Search className="pointer-events-none absolute left-2 size-3 text-muted-foreground" />
              <Input
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Filter links..."
                className="h-7 w-44 pl-7 text-xs"
              />
            </div>
          </div>

          <div className="flex items-center justify-between text-[11px] text-muted-foreground">
            <span className="tabular">
              Showing {visibleEntries.length} · Selected {selectedUrls.size}
            </span>
            <div className="flex items-center gap-2">
              <button type="button" className="hover:text-foreground" onClick={selectVisible}>
                Select shown
              </button>
              <button type="button" className="hover:text-foreground" onClick={clearVisible}>
                Clear shown
              </button>
            </div>
          </div>

          <div className="max-h-60 overflow-y-auto rounded-md border bg-background/60">
            {visibleEntries.length === 0 ? (
              <div className="py-8 text-center text-muted-foreground">
                No links match the current filter.
              </div>
            ) : (
              visibleEntries.map((entry) => {
                const isChecked = selectedUrls.has(entry.url);
                return (
                  <label
                    key={entry.url}
                    className={cn(
                      "flex cursor-pointer items-center gap-2 border-b border-border/60 px-2.5 py-1.5 last:border-b-0 hover:bg-accent/50",
                      isChecked && "bg-primary/10",
                    )}
                  >
                    <input
                      type="checkbox"
                      checked={isChecked}
                      onChange={() => toggleUrl(entry.url)}
                      className="accent-primary"
                    />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate font-medium text-foreground">
                        {entry.filename}
                      </span>
                      <span className="block truncate font-mono text-[10px] text-muted-foreground">
                        {entry.url}
                      </span>
                    </span>
                    <span className="shrink-0 rounded border border-border/70 px-1.5 py-0.5 text-[10px] capitalize text-muted-foreground">
                      {entry.category}
                    </span>
                  </label>
                );
              })
            )}
          </div>

          <div className="grid grid-cols-3 gap-2">
            <div className="col-span-2 space-y-1">
              <Label htmlFor="batch-dir" className="text-[11px] text-muted-foreground">
                Save Folder
              </Label>
              <div className="flex items-center gap-1.5">
                <Input
                  id="batch-dir"
                  type="text"
                  value={saveDir}
                  onChange={(e) => setSaveDir(e.target.value)}
                  className="h-8 text-xs"
                />
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={() => void handleBrowseFolder()}
                  className="px-2.5 text-xs"
                >
                  <FolderOpen className="size-3.5" />
                  <span>Browse</span>
                </Button>
              </div>
            </div>
            <div className="space-y-1">
              <Label htmlFor="batch-conn" className="text-[11px] text-muted-foreground">
                Connections
              </Label>
              <Input
                id="batch-conn"
                type="number"
                min={CONNECTIONS_BOUNDS.MIN}
                max={CONNECTIONS_BOUNDS.MAX}
                value={connectionsInput}
                onChange={(e) => setConnectionsInput(e.target.value)}
                className="tabular h-8 text-xs"
              />
            </div>
          </div>

          {error && <p className="text-xs text-destructive">{error}</p>}
        </div>

        <DialogFooter className="pt-1">
          <Button type="button" size="sm" variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="button"
            size="sm"
            disabled={submitting || selectedUrls.size === 0}
            onClick={() => void handleSubmit()}
          >
            {submitting ? "Adding..." : `Download Selected (${selectedUrls.size})`}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
