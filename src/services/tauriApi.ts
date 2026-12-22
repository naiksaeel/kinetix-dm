import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type {
  AddDownloadRequest,
  AppSettings,
  BrowserBatchPayload,
  BrowserHostStatus,
  DownloadTask,
} from "../types/download";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export const DEFAULT_SETTINGS: AppSettings = {
  defaultSaveDir: "Downloads",
  defaultConnections: 8,
  maxConcurrentDownloads: 3,
  globalSpeedLimitBps: null,
  clipboardWatch: true,
  minimizeToTray: true,
};

export const tauriApi = {
  async listDownloads(): Promise<DownloadTask[]> {
    if (!isTauriRuntime()) return [];
    return invoke<DownloadTask[]>("list_downloads");
  },

  async addDownload(request: AddDownloadRequest): Promise<DownloadTask> {
    if (!isTauriRuntime()) {
      throw new Error("Tauri backend is not running in browser preview mode.");
    }
    return invoke<DownloadTask>("add_download", { request });
  },

  async pauseDownload(id: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("pause_download", { id });
  },

  async resumeDownload(id: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("resume_download", { id });
  },

  async removeDownload(id: string, deleteFile: boolean): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("remove_download", { id, deleteFile });
  },

  async openDownloadFolder(saveDir: string, filename?: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("open_download_folder", { saveDir, filename });
  },

  async openDownloadedFile(saveDir: string, filename: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("open_downloaded_file", { saveDir, filename });
  },

  async getSettings(): Promise<AppSettings> {
    if (!isTauriRuntime()) return DEFAULT_SETTINGS;
    return invoke<AppSettings>("get_settings");
  },

  async updateSettings(settings: AppSettings): Promise<AppSettings> {
    if (!isTauriRuntime()) return settings;
    return invoke<AppSettings>("update_settings", { settings });
  },

  async pickFolder(defaultPath?: string, title = "Select Download Folder"): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    const selected = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: defaultPath?.trim() || undefined,
      title,
    });
    return typeof selected === "string" ? selected : null;
  },

  async onDownloadProgress(
    handler: (task: DownloadTask) => void,
  ): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<DownloadTask>("download://progress", (event) => {
      handler(event.payload);
    });
  },

  async onClipboardUrl(handler: (url: string) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<string>("clipboard://url-detected", (event) => {
      handler(event.payload);
    });
  },

  async onBrowserBatchLinks(
    handler: (payload: BrowserBatchPayload) => void,
  ): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<BrowserBatchPayload>("browser://batch-links", (event) => {
      handler(event.payload);
    });
  },

  async getBrowserHostStatus(): Promise<BrowserHostStatus | null> {
    if (!isTauriRuntime()) return null;
    return invoke<BrowserHostStatus>("get_browser_host_status");
  },

  async registerBrowserHost(
    extensionId: string,
    hostPath?: string,
  ): Promise<BrowserHostStatus> {
    if (!isTauriRuntime()) {
      throw new Error("Tauri backend is not running in browser preview mode.");
    }
    return invoke<BrowserHostStatus>("register_browser_host", {
      extensionId,
      hostPath,
    });
  },

  async unregisterBrowserHost(): Promise<BrowserHostStatus> {
    if (!isTauriRuntime()) {
      throw new Error("Tauri backend is not running in browser preview mode.");
    }
    return invoke<BrowserHostStatus>("unregister_browser_host");
  },
};
