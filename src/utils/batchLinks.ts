import type {
  AddDownloadRequest,
  BrowserBatchPayload,
  BrowserLinkItem,
  FileCategory,
} from "../types/download.ts";

export const BATCH_FILTER = {
  ALL: "all",
  VIDEO: "video",
  PROGRAMS: "programs",
  COMPRESSED: "compressed",
  DOCUMENTS: "documents",
  MUSIC: "music",
} as const;

export type BatchLinkFilter = (typeof BATCH_FILTER)[keyof typeof BATCH_FILTER];

const CATEGORY_EXTENSIONS: Record<Exclude<FileCategory, "all">, ReadonlySet<string>> = {
  video: new Set(["mp4", "mkv", "webm", "avi", "mov", "flv"]),
  programs: new Set(["exe", "msi", "msix", "dmg", "appimage", "deb", "rpm", "apk"]),
  compressed: new Set(["zip", "rar", "7z", "tar", "gz", "xz", "bz2", "iso"]),
  music: new Set(["mp3", "flac", "wav", "aac", "ogg", "m4a"]),
  documents: new Set(["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv"]),
};

export interface BatchLinkEntry {
  url: string;
  filename: string;
  text: string;
  category: Exclude<FileCategory, "all">;
}

function extractExtension(filename: string): string {
  const dotIndex = filename.lastIndexOf(".");
  const hasExtension = dotIndex > 0 && dotIndex < filename.length - 1;
  return hasExtension ? filename.slice(dotIndex + 1).toLowerCase() : "";
}

export function deriveFilenameFromLink(item: BrowserLinkItem): string {
  const explicitName = item.filename?.trim();
  if (explicitName) {
    return explicitName;
  }
  try {
    const parsed = new URL(item.url);
    const segments = parsed.pathname.split("/").filter((s) => s.length > 0);
    const last = segments.length > 0 ? segments[segments.length - 1] : "";
    if (last) {
      return decodeURIComponent(last);
    }
  } catch {
    // Fall through to generic label.
  }
  return "download";
}

export function classifyLinkCategory(filename: string): Exclude<FileCategory, "all"> {
  const ext = extractExtension(filename);
  if (!ext) return BATCH_FILTER.DOCUMENTS;
  if (CATEGORY_EXTENSIONS.video.has(ext)) return BATCH_FILTER.VIDEO;
  if (CATEGORY_EXTENSIONS.programs.has(ext)) return BATCH_FILTER.PROGRAMS;
  if (CATEGORY_EXTENSIONS.compressed.has(ext)) return BATCH_FILTER.COMPRESSED;
  if (CATEGORY_EXTENSIONS.music.has(ext)) return BATCH_FILTER.MUSIC;
  return BATCH_FILTER.DOCUMENTS;
}

export function normalizeBatchLinks(items: BrowserLinkItem[]): BatchLinkEntry[] {
  const seen = new Set<string>();
  const normalized: BatchLinkEntry[] = [];
  for (const item of items) {
    const trimmed = item.url.trim();
    let parsed: URL;
    try {
      parsed = new URL(trimmed);
    } catch {
      continue;
    }
    const isHttp = parsed.protocol === "http:" || parsed.protocol === "https:";
    if (!isHttp) continue;

    const canonical = parsed.toString();
    if (seen.has(canonical)) continue;
    seen.add(canonical);

    const filename = deriveFilenameFromLink({ ...item, url: canonical });
    normalized.push({
      url: canonical,
      filename,
      text: item.text?.trim() ?? "",
      category: classifyLinkCategory(filename),
    });
  }
  return normalized;
}

export function filterBatchLinks(
  entries: BatchLinkEntry[],
  filter: BatchLinkFilter,
  query: string,
): BatchLinkEntry[] {
  const needle = query.trim().toLowerCase();
  return entries.filter((entry) => {
    const matchesCategory = filter === BATCH_FILTER.ALL || entry.category === filter;
    if (!matchesCategory) return false;
    if (!needle) return true;
    const matchesText =
      entry.filename.toLowerCase().includes(needle) ||
      entry.url.toLowerCase().includes(needle) ||
      entry.text.toLowerCase().includes(needle);
    return matchesText;
  });
}

export function buildBatchRequestHeaders(
  payload: BrowserBatchPayload,
): Record<string, string> | null {
  const headers: Record<string, string> = {};
  if (payload.headers) {
    for (const [key, value] of Object.entries(payload.headers)) {
      const trimmedVal = value.trim();
      if (trimmedVal) headers[key.toLowerCase()] = trimmedVal;
    }
  }
  const referrer = payload.referrer?.trim();
  if (referrer) headers.referer = referrer;
  const userAgent = payload.userAgent?.trim();
  if (userAgent) headers["user-agent"] = userAgent;
  const cookie = payload.cookie?.trim();
  if (cookie) headers.cookie = cookie;

  return Object.keys(headers).length > 0 ? headers : null;
}

export function buildBatchDownloadRequests(
  entries: BatchLinkEntry[],
  payload: BrowserBatchPayload,
  saveDir: string,
  connections: number,
): AddDownloadRequest[] {
  const requestHeaders = buildBatchRequestHeaders(payload);
  const trimmedDir = saveDir.trim() || undefined;
  return entries.map((entry) => ({
    url: entry.url,
    filename: entry.filename !== "download" ? entry.filename : undefined,
    saveDir: trimmedDir,
    connections,
    requestHeaders,
  }));
}
