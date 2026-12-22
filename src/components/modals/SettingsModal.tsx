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
import { BrowserIntegrationSection } from "./BrowserIntegrationSection";
import { formatError, formatSpeed } from "@/utils/format";
import {
  CONCURRENT_DOWNLOADS_BOUNDS,
  CONNECTIONS_BOUNDS,
  SPEED_LIMIT_UNIT,
  createSettingsFormValues,
  parseBoundedInteger,
  parseSettingsForm,
  parseSpeedLimitBps,
  type SettingsFormValues,
  type SpeedLimitUnit,
} from "@/utils/settingsForm";

interface SettingsModalProps {
  open: boolean;
  settings: AppSettings;
  onClose: () => void;
  onSave: (next: AppSettings) => Promise<void>;
}

const SPEED_UNIT_OPTIONS: { unit: SpeedLimitUnit; label: string }[] = [
  { unit: SPEED_LIMIT_UNIT.KB_PER_SEC, label: "KB/s" },
  { unit: SPEED_LIMIT_UNIT.MB_PER_SEC, label: "MB/s" },
];

function getSpeedLimitPreviewLabel(
  rawInput: string,
  unit: SpeedLimitUnit,
): string {
  const result = parseSpeedLimitBps(rawInput, unit);
  if (!result.ok) return "Invalid";
  const limitBps = result.value;
  if (limitBps === null) return "Unlimited";
  return formatSpeed(limitBps);
}

export function SettingsModal({ open, settings, onClose, onSave }: SettingsModalProps) {
  const [form, setForm] = useState<SettingsFormValues>(() =>
    createSettingsFormValues(settings),
  );
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) {
      setForm(createSettingsFormValues(settings));
      setError(null);
    }
  }, [open, settings]);

  const previewLimitLabel = getSpeedLimitPreviewLabel(
    form.speedLimitInput,
    form.speedLimitUnit,
  );

  async function handleBrowseFolder() {
    setError(null);
    try {
      const selected = await tauriApi.pickFolder(
        form.defaultSaveDir,
        "Select Default Download Folder",
      );
      if (selected) {
        setForm((prev) => ({ ...prev, defaultSaveDir: selected }));
      }
    } catch (err) {
      setError(formatError(err));
    }
  }

  function clampNumericFieldOnBlur(
    field: "connectionsInput" | "maxConcurrentInput",
    min: number,
    max: number,
    label: string,
  ) {
    const parsed = parseBoundedInteger(form[field], min, max, label);
    if (parsed.ok) {
      setForm((prev) => ({ ...prev, [field]: String(parsed.value) }));
    }
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    setError(null);

    const parsedForm = parseSettingsForm(form);
    if (!parsedForm.ok) {
      setError(parsedForm.error);
      return;
    }

    setSaving(true);
    try {
      await onSave(parsedForm.settings);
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

        <form onSubmit={handleSubmit} noValidate className="space-y-3">
          <div className="space-y-1.5">
            <Label htmlFor="set-dir" className="text-xs text-muted-foreground">
              Default Download Folder
            </Label>
            <div className="flex items-center gap-1.5">
              <Input
                id="set-dir"
                type="text"
                value={form.defaultSaveDir}
                onChange={(e) =>
                  setForm((prev) => ({ ...prev, defaultSaveDir: e.target.value }))
                }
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
                Default Connections ({CONNECTIONS_BOUNDS.MIN}–{CONNECTIONS_BOUNDS.MAX})
              </Label>
              <Input
                id="set-conn"
                type="number"
                min={CONNECTIONS_BOUNDS.MIN}
                max={CONNECTIONS_BOUNDS.MAX}
                value={form.connectionsInput}
                onChange={(e) =>
                  setForm((prev) => ({ ...prev, connectionsInput: e.target.value }))
                }
                onBlur={() =>
                  clampNumericFieldOnBlur(
                    "connectionsInput",
                    CONNECTIONS_BOUNDS.MIN,
                    CONNECTIONS_BOUNDS.MAX,
                    "Default connections",
                  )
                }
                className="tabular h-8 text-xs"
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="set-concurrent" className="text-xs text-muted-foreground">
                Max Concurrent ({CONCURRENT_DOWNLOADS_BOUNDS.MIN}–
                {CONCURRENT_DOWNLOADS_BOUNDS.MAX})
              </Label>
              <Input
                id="set-concurrent"
                type="number"
                min={CONCURRENT_DOWNLOADS_BOUNDS.MIN}
                max={CONCURRENT_DOWNLOADS_BOUNDS.MAX}
                value={form.maxConcurrentInput}
                onChange={(e) =>
                  setForm((prev) => ({ ...prev, maxConcurrentInput: e.target.value }))
                }
                onBlur={() =>
                  clampNumericFieldOnBlur(
                    "maxConcurrentInput",
                    CONCURRENT_DOWNLOADS_BOUNDS.MIN,
                    CONCURRENT_DOWNLOADS_BOUNDS.MAX,
                    "Max concurrent downloads",
                  )
                }
                className="tabular h-8 text-xs"
              />
            </div>
          </div>

          <div className="space-y-1.5">
            <div className="flex items-center justify-between gap-2">
              <Label htmlFor="set-speed-limit" className="text-xs text-muted-foreground">
                Global Speed Limit
              </Label>
              <span className="tabular text-[11px] text-muted-foreground">
                {previewLimitLabel}
              </span>
            </div>
            <div className="flex items-center gap-1.5">
              <Input
                id="set-speed-limit"
                type="number"
                min={0}
                step="any"
                placeholder="Unlimited (0 or blank)"
                value={form.speedLimitInput}
                onChange={(e) =>
                  setForm((prev) => ({ ...prev, speedLimitInput: e.target.value }))
                }
                className="tabular h-8 text-xs"
              />
              <div
                role="group"
                aria-label="Speed limit unit"
                className="flex shrink-0 items-center gap-1"
              >
                {SPEED_UNIT_OPTIONS.map((option) => {
                  const isActiveUnit = form.speedLimitUnit === option.unit;
                  return (
                    <Button
                      key={option.unit}
                      type="button"
                      size="sm"
                      variant={isActiveUnit ? "secondary" : "outline"}
                      aria-pressed={isActiveUnit}
                      onClick={() =>
                        setForm((prev) => ({ ...prev, speedLimitUnit: option.unit }))
                      }
                      className="h-8 px-2 text-xs"
                    >
                      {option.label}
                    </Button>
                  );
                })}
              </div>
            </div>
          </div>

          <div className="flex items-center justify-between rounded-md border px-3 py-2">
            <Label htmlFor="set-clipboard" className="text-xs text-foreground">
              Monitor clipboard for download links
            </Label>
            <Switch
              id="set-clipboard"
              size="sm"
              checked={form.clipboardWatch}
              onCheckedChange={(checked) =>
                setForm((prev) => ({ ...prev, clipboardWatch: checked }))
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
              checked={form.minimizeToTray}
              onCheckedChange={(checked) =>
                setForm((prev) => ({ ...prev, minimizeToTray: checked }))
              }
            />
          </div>

          <BrowserIntegrationSection />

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
