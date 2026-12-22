export const DOWNLOAD_STATUS = {
  QUEUED: "queued",
  DOWNLOADING: "downloading",
  PAUSED: "paused",
  COMPLETED: "completed",
  ERROR: "error",
} as const;

export type DownloadStatus =
  (typeof DOWNLOAD_STATUS)[keyof typeof DOWNLOAD_STATUS];

export type FileCategory =
  | "all"
  | "video"
  | "programs"
  | "documents"
  | "compressed"
  | "music";

export type SidebarFilter =
  | FileCategory
  | "status:active"
  | "status:queued"
  | "status:completed";

export interface SegmentProgress {
  index: number;
  startByte: number;
  endByte: number;
  downloadedBytes: number;
  status: DownloadStatus;
}

export interface DownloadTask {
  id: string;
  url: string;
  finalUrl?: string | null;
  filename: string;
  saveDir: string;
  category: Exclude<FileCategory, "all">;
  totalBytes: number | null;
  downloadedBytes: number;
  speedBps: number;
  etaSeconds: number | null;
  status: DownloadStatus;
  supportsRanges: boolean;
  connections: number;
  requestedConnections?: number | null;
  speedLimitBps?: number | null;
  sha256Expected?: string | null;
  requestHeaders?: Record<string, string> | null;
  segments: SegmentProgress[];
  etag?: string | null;
  lastModified?: string | null;
  errorMessage?: string;
  createdAt: string;
}

export interface AddDownloadRequest {
  url: string;
  filename?: string;
  saveDir?: string;
  connections: number;
  speedLimitBps?: number | null;
  sha256Expected?: string;
  requestHeaders?: Record<string, string> | null;
}

export interface BrowserDownloadPayload {
  url: string;
  filename?: string | null;
  saveDir?: string | null;
  connections?: number | null;
  requestHeaders?: Record<string, string> | null;
}

export interface BrowserLinkItem {
  url: string;
  filename?: string | null;
  text?: string | null;
}

export interface BrowserBatchPayload {
  pageUrl?: string | null;
  referrer?: string | null;
  userAgent?: string | null;
  cookie?: string | null;
  headers?: Record<string, string> | null;
  links: BrowserLinkItem[];
}

export interface BrowserHostStatus {
  registeredChrome: boolean;
  registeredEdge: boolean;
  manifestPath: string;
  hostPath: string;
  hostExists: boolean;
  allowedOrigin?: string | null;
}

export interface AppSettings {
  defaultSaveDir: string;
  defaultConnections: number;
  maxConcurrentDownloads: number;
  globalSpeedLimitBps: number | null;
  clipboardWatch: boolean;
  minimizeToTray: boolean;
}
