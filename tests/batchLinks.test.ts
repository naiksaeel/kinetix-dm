import assert from "node:assert/strict";
import test from "node:test";
import {
  BATCH_FILTER,
  buildBatchDownloadRequests,
  filterBatchLinks,
  normalizeBatchLinks,
} from "../src/utils/batchLinks.ts";

test("normalizeBatchLinks deduplicates, keeps http(s), and classifies categories", () => {
  const entries = normalizeBatchLinks([
    { url: "https://example.com/files/archive%20v1.zip", text: "Archive" },
    { url: "https://example.com/files/archive%20v1.zip", text: "Duplicate" },
    { url: "javascript:alert(1)", text: "Unsafe" },
    { url: "https://example.com/media/demo.mp4", filename: "demo.mp4" },
    { url: "https://example.com/app/setup.exe" },
  ]);

  assert.equal(entries.length, 3);
  assert.equal(entries[0].filename, "archive v1.zip");
  assert.equal(entries[0].category, BATCH_FILTER.COMPRESSED);
  assert.equal(entries[1].category, BATCH_FILTER.VIDEO);
  assert.equal(entries[2].category, BATCH_FILTER.PROGRAMS);
});

test("filterBatchLinks filters by category and search text", () => {
  const entries = normalizeBatchLinks([
    { url: "https://example.com/alpha.zip", text: "Release Alpha" },
    { url: "https://example.com/beta.mp4", text: "Walkthrough" },
    { url: "https://example.com/song.mp3", text: "Track 1" },
  ]);

  assert.equal(filterBatchLinks(entries, BATCH_FILTER.VIDEO, "").length, 1);
  assert.equal(filterBatchLinks(entries, BATCH_FILTER.ALL, "alpha").length, 1);
  assert.equal(filterBatchLinks(entries, BATCH_FILTER.MUSIC, "alpha").length, 0);
});

test("buildBatchDownloadRequests attaches browser referrer, user-agent, and cookie headers", () => {
  const payload = {
    pageUrl: "https://example.com/downloads",
    referrer: "https://example.com/downloads",
    userAgent: "TestBrowser/1.0",
    cookie: "sid=secret",
    links: [{ url: "https://example.com/file.iso" }],
  };
  const entries = normalizeBatchLinks(payload.links);
  const requests = buildBatchDownloadRequests(entries, payload, "C:\\Downloads", 8);

  assert.equal(requests.length, 1);
  assert.equal(requests[0].saveDir, "C:\\Downloads");
  assert.equal(requests[0].connections, 8);
  assert.deepEqual(requests[0].requestHeaders, {
    referer: "https://example.com/downloads",
    "user-agent": "TestBrowser/1.0",
    cookie: "sid=secret",
  });
});
