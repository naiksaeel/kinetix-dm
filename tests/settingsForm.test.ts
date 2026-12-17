import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { AppSettings } from "../src/types/download.ts";
import {
  CONCURRENT_DOWNLOADS_BOUNDS,
  CONNECTIONS_BOUNDS,
  SPEED_LIMIT_UNIT,
  createSettingsFormValues,
  parseBoundedInteger,
  parseSettingsForm,
  parseSpeedLimitBps,
} from "../src/utils/settingsForm.ts";

const BASE_SETTINGS: AppSettings = {
  defaultSaveDir: "C:\\Downloads",
  defaultConnections: 8,
  maxConcurrentDownloads: 3,
  globalSpeedLimitBps: null,
  clipboardWatch: true,
  minimizeToTray: false,
};

describe("settingsForm helpers", () => {
  it("initializes form values cleanly for unlimited and MB/KB speed limits", () => {
    const unlimited = createSettingsFormValues(BASE_SETTINGS);
    assert.equal(unlimited.speedLimitInput, "");
    assert.equal(unlimited.speedLimitUnit, SPEED_LIMIT_UNIT.KB_PER_SEC);
    assert.equal(unlimited.connectionsInput, "8");
    assert.equal(unlimited.maxConcurrentInput, "3");

    const exactMb = createSettingsFormValues({
      ...BASE_SETTINGS,
      globalSpeedLimitBps: 5 * 1024 * 1024,
    });
    assert.equal(exactMb.speedLimitInput, "5");
    assert.equal(exactMb.speedLimitUnit, SPEED_LIMIT_UNIT.MB_PER_SEC);

    const kbLimit = createSettingsFormValues({
      ...BASE_SETTINGS,
      globalSpeedLimitBps: 750 * 1024,
    });
    assert.equal(kbLimit.speedLimitInput, "750");
    assert.equal(kbLimit.speedLimitUnit, SPEED_LIMIT_UNIT.KB_PER_SEC);
  });

  it("clamps valid integers and rejects empty or non-numeric inputs", () => {
    assert.deepEqual(
      parseBoundedInteger(
        "99",
        CONNECTIONS_BOUNDS.MIN,
        CONNECTIONS_BOUNDS.MAX,
        "Default connections",
      ),
      { ok: true, value: CONNECTIONS_BOUNDS.MAX },
    );
    assert.deepEqual(
      parseBoundedInteger(
        "0",
        CONCURRENT_DOWNLOADS_BOUNDS.MIN,
        CONCURRENT_DOWNLOADS_BOUNDS.MAX,
        "Max concurrent downloads",
      ),
      { ok: true, value: CONCURRENT_DOWNLOADS_BOUNDS.MIN },
    );
    assert.equal(
      parseBoundedInteger(
        "",
        CONNECTIONS_BOUNDS.MIN,
        CONNECTIONS_BOUNDS.MAX,
        "Default connections",
      ).ok,
      false,
    );
  });

  it("parses speed limit in KB/s and MB/s and normalizes empty or 0 to null", () => {
    assert.deepEqual(parseSpeedLimitBps("", SPEED_LIMIT_UNIT.KB_PER_SEC), {
      ok: true,
      value: null,
    });
    assert.deepEqual(parseSpeedLimitBps("0", SPEED_LIMIT_UNIT.MB_PER_SEC), {
      ok: true,
      value: null,
    });
    assert.deepEqual(parseSpeedLimitBps("512", SPEED_LIMIT_UNIT.KB_PER_SEC), {
      ok: true,
      value: 512 * 1024,
    });
    assert.deepEqual(parseSpeedLimitBps("2.5", SPEED_LIMIT_UNIT.MB_PER_SEC), {
      ok: true,
      value: Math.round(2.5 * 1024 * 1024),
    });
    assert.equal(parseSpeedLimitBps("-10", SPEED_LIMIT_UNIT.KB_PER_SEC).ok, false);
  });

  it("parses complete form values into sanitized AppSettings", () => {
    const parsed = parseSettingsForm({
      defaultSaveDir: "  C:\\Downloads  ",
      connectionsInput: "24",
      maxConcurrentInput: "0",
      speedLimitInput: "4",
      speedLimitUnit: SPEED_LIMIT_UNIT.MB_PER_SEC,
      clipboardWatch: false,
      minimizeToTray: true,
    });
    assert.deepEqual(parsed, {
      ok: true,
      settings: {
        defaultSaveDir: "C:\\Downloads",
        defaultConnections: CONNECTIONS_BOUNDS.MAX,
        maxConcurrentDownloads: CONCURRENT_DOWNLOADS_BOUNDS.MIN,
        globalSpeedLimitBps: 4 * 1024 * 1024,
        clipboardWatch: false,
        minimizeToTray: true,
      },
    });
  });
});
