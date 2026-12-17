import type { AppSettings } from "../types/download.ts";

export const CONNECTIONS_BOUNDS = {
  MIN: 1,
  MAX: 16,
} as const;

export const CONCURRENT_DOWNLOADS_BOUNDS = {
  MIN: 1,
  MAX: 10,
} as const;

export const SPEED_LIMIT_UNIT = {
  KB_PER_SEC: "kb",
  MB_PER_SEC: "mb",
} as const;

export type SpeedLimitUnit =
  (typeof SPEED_LIMIT_UNIT)[keyof typeof SPEED_LIMIT_UNIT];

const BYTES_PER_KB = 1024;
const BYTES_PER_MB = 1024 * 1024;

export const SPEED_LIMIT_MULTIPLIER: Record<SpeedLimitUnit, number> = {
  [SPEED_LIMIT_UNIT.KB_PER_SEC]: BYTES_PER_KB,
  [SPEED_LIMIT_UNIT.MB_PER_SEC]: BYTES_PER_MB,
};

export interface SettingsFormValues {
  defaultSaveDir: string;
  connectionsInput: string;
  maxConcurrentInput: string;
  speedLimitInput: string;
  speedLimitUnit: SpeedLimitUnit;
  clipboardWatch: boolean;
  minimizeToTray: boolean;
}

type ParseResult<T> = { ok: true; value: T } | { ok: false; error: string };

export type ParseSettingsFormResult =
  | { ok: true; settings: AppSettings }
  | { ok: false; error: string };

export function clampNumber(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function createSettingsFormValues(
  settings: AppSettings,
): SettingsFormValues {
  const limitBps = settings.globalSpeedLimitBps;
  const hasSpeedLimit = limitBps !== null && limitBps > 0;

  let speedLimitInput = "";
  let speedLimitUnit: SpeedLimitUnit = SPEED_LIMIT_UNIT.KB_PER_SEC;

  if (hasSpeedLimit) {
    const isExactMegabytes =
      limitBps >= BYTES_PER_MB && limitBps % BYTES_PER_MB === 0;
    speedLimitUnit = isExactMegabytes
      ? SPEED_LIMIT_UNIT.MB_PER_SEC
      : SPEED_LIMIT_UNIT.KB_PER_SEC;
    const divisor = SPEED_LIMIT_MULTIPLIER[speedLimitUnit];
    speedLimitInput = String(Number((limitBps / divisor).toFixed(2)));
  }

  return {
    defaultSaveDir: settings.defaultSaveDir,
    connectionsInput: String(settings.defaultConnections),
    maxConcurrentInput: String(settings.maxConcurrentDownloads),
    speedLimitInput,
    speedLimitUnit,
    clipboardWatch: settings.clipboardWatch,
    minimizeToTray: settings.minimizeToTray,
  };
}

export function parseBoundedInteger(
  rawInput: string,
  min: number,
  max: number,
  fieldLabel: string,
): ParseResult<number> {
  const trimmed = rawInput.trim();
  const isEmptyInput = trimmed.length === 0;
  if (isEmptyInput) {
    return { ok: false, error: `${fieldLabel} is required.` };
  }

  const parsed = Number(trimmed);
  const isInvalidNumber = !Number.isFinite(parsed);
  if (isInvalidNumber) {
    return { ok: false, error: `${fieldLabel} must be a valid number.` };
  }

  return { ok: true, value: clampNumber(Math.round(parsed), min, max) };
}

export function parseSpeedLimitBps(
  rawInput: string,
  unit: SpeedLimitUnit,
): ParseResult<number | null> {
  const trimmed = rawInput.trim();
  const isEmptyInput = trimmed.length === 0;
  if (isEmptyInput) {
    return { ok: true, value: null };
  }

  const parsed = Number(trimmed);
  const isInvalidNumber = !Number.isFinite(parsed) || parsed < 0;
  if (isInvalidNumber) {
    return { ok: false, error: "Global speed limit must be 0 or greater." };
  }

  const isZeroLimit = parsed === 0;
  if (isZeroLimit) {
    return { ok: true, value: null };
  }

  const bytesPerSecond = Math.round(parsed * SPEED_LIMIT_MULTIPLIER[unit]);
  const isOutOfSafeRange = !Number.isSafeInteger(bytesPerSecond);
  if (isOutOfSafeRange) {
    return { ok: false, error: "Global speed limit is too large." };
  }

  const normalizedBps = bytesPerSecond > 0 ? bytesPerSecond : null;
  return { ok: true, value: normalizedBps };
}

export function parseSettingsForm(
  values: SettingsFormValues,
): ParseSettingsFormResult {
  const trimmedDir = values.defaultSaveDir.trim();
  const isEmptyDir = trimmedDir.length === 0;
  if (isEmptyDir) {
    return { ok: false, error: "Default download folder cannot be empty." };
  }

  const connectionsResult = parseBoundedInteger(
    values.connectionsInput,
    CONNECTIONS_BOUNDS.MIN,
    CONNECTIONS_BOUNDS.MAX,
    "Default connections",
  );
  if (!connectionsResult.ok) {
    return connectionsResult;
  }

  const concurrentResult = parseBoundedInteger(
    values.maxConcurrentInput,
    CONCURRENT_DOWNLOADS_BOUNDS.MIN,
    CONCURRENT_DOWNLOADS_BOUNDS.MAX,
    "Max concurrent downloads",
  );
  if (!concurrentResult.ok) {
    return concurrentResult;
  }

  const speedLimitResult = parseSpeedLimitBps(
    values.speedLimitInput,
    values.speedLimitUnit,
  );
  if (!speedLimitResult.ok) {
    return speedLimitResult;
  }

  return {
    ok: true,
    settings: {
      defaultSaveDir: trimmedDir,
      defaultConnections: connectionsResult.value,
      maxConcurrentDownloads: concurrentResult.value,
      globalSpeedLimitBps: speedLimitResult.value,
      clipboardWatch: values.clipboardWatch,
      minimizeToTray: values.minimizeToTray,
    },
  };
}
