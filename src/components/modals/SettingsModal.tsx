import { useEffect, useState, type FormEvent } from "react";
import { FolderOpen } from "lucide-react";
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
import { Switch } from "@/components/ui/switch";
import { tauriApi } from "@/services/tauriApi";
import type { AppSettings } from "@/types/download";
import { formatError } from "@/utils/format";

interface SettingsModalProps {
  open: boolean;
  settings: AppSettings;
  onClose: () => void;
  onSave: (next: AppSettings) => Promise<void>;
}

export function SettingsModal({ open, settings, onClose, onSave }: SettingsModalProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) {
      setDraft(settings);
      setError(null);
    }
  }, [open, settings]);

  async function handleBrowseFolder() {
    setError(null);
    try {
      const selected = await tauriApi.pickFolder(
        draft.defaultSaveDir,
        "Select Default Download Folder",
      );
      if (selected) {
        setDraft((prev) => ({ ...prev, defaultSaveDir: selected }));
      }
    } catch (err) {
      setError(formatError(err));
    }
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    setSaving(true);
    try {
      await onSave(draft);
      onClose();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => !nextOpen && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="text-sm font-semibold">KinetixDM Settings</DialogTitle>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="space-y-3">
          <div className="space-y-1.5">
            <Label htmlFor="set-dir" className="text-xs text-muted-foreground">
              Default Download Folder
            </Label>
            <div className="flex items-center gap-1.5">
              <Input
                id="set-dir"
                type="text"
                value={draft.defaultSaveDir}
                onChange={(e) => setDraft({ ...draft, defaultSaveDir: e.target.value })}
                className="h-8 text-xs"
              />
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => void handleBrowseFolder()}
                aria-label="Browse default download folder"
                title="Choose default download folder"
                className="px-2.5 text-xs"
              >
                <FolderOpen className="size-3.5" />
                <span>Browse</span>
              </Button>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <div className="space-y-1.5">
              <Label htmlFor="set-conn" className="text-xs text-muted-foreground">
                Default Connections
              </Label>
              <Input
                id="set-conn"
                type="number"
                min={1}
                max={16}
                value={draft.defaultConnections}
                onChange={(e) =>
                  setDraft({ ...draft, defaultConnections: Number(e.target.value) || 8 })
                }
                className="tabular h-8 text-xs"
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="set-concurrent" className="text-xs text-muted-foreground">
                Max Concurrent Downloads
              </Label>
              <Input
                id="set-concurrent"
                type="number"
                min={1}
                max={10}
                value={draft.maxConcurrentDownloads}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    maxConcurrentDownloads: Number(e.target.value) || 3,
                  })
                }
                className="tabular h-8 text-xs"
              />
            </div>
          </div>

          <div className="flex items-center justify-between rounded-md border px-3 py-2">
            <Label htmlFor="set-clipboard" className="text-xs text-foreground">
              Monitor clipboard for download links
            </Label>
            <Switch
              id="set-clipboard"
              size="sm"
              checked={draft.clipboardWatch}
              onCheckedChange={(checked) =>
                setDraft({ ...draft, clipboardWatch: checked })
              }
            />
          </div>

          <div className="flex items-center justify-between rounded-md border px-3 py-2">
            <Label htmlFor="set-tray" className="text-xs text-foreground">
              Minimize to system tray to save memory
            </Label>
            <Switch
              id="set-tray"
              size="sm"
              checked={draft.minimizeToTray}
              onCheckedChange={(checked) =>
                setDraft({ ...draft, minimizeToTray: checked })
              }
            />
          </div>

          {error && <p className="text-xs text-destructive">{error}</p>}

          <DialogFooter className="pt-1">
            <Button type="button" size="sm" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" size="sm" disabled={saving}>
              {saving ? "Saving..." : "Save Settings"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
