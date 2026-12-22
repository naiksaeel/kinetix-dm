const NATIVE_HOST_NAME = "com.kinetixdm.host";
const MENU_DOWNLOAD_LINK = "kinetixdm-download-link";
const MENU_BATCH_LINKS = "kinetixdm-batch-links";
const STORAGE_KEY_INTERCEPT = "interceptEnabled";
const STORAGE_KEY_IGNORED_HOSTS = "ignoredHosts";
const STORAGE_KEY_LAST_ERROR = "lastError";
const MAX_BATCH_LINKS = 500;

function extractHost(rawUrl) {
  if (!isHttpUrl(rawUrl)) return null;
  try {
    return new URL(rawUrl).hostname.toLowerCase();
  } catch {
    return null;
  }
}

async function getIgnoredHosts() {
  const stored = await chrome.storage.sync.get({ [STORAGE_KEY_IGNORED_HOSTS]: [] });
  return Array.isArray(stored[STORAGE_KEY_IGNORED_HOSTS])
    ? stored[STORAGE_KEY_IGNORED_HOSTS].map((h) => String(h).toLowerCase())
    : [];
}

function isHostIgnored(host, ignoredHosts) {
  if (!host || !Array.isArray(ignoredHosts) || ignoredHosts.length === 0) return false;
  const normalized = host.toLowerCase();
  return ignoredHosts.some(
    (entry) => normalized === entry || normalized.endsWith(`.${entry}`),
  );
}

async function recordBridgeStatus(response) {
  if (response && response.ok) {
    await chrome.storage.local.remove(STORAGE_KEY_LAST_ERROR);
    await chrome.action.setBadgeText({ text: "" });
    return;
  }
  const msg = (response && response.error) || "Failed to hand off download to KinetixDM";
  await chrome.storage.local.set({ [STORAGE_KEY_LAST_ERROR]: msg });
  await chrome.action.setBadgeBackgroundColor({ color: "#ef4444" });
  await chrome.action.setBadgeText({ text: "!" });
}

function isHttpUrl(rawUrl) {
  if (!rawUrl || typeof rawUrl !== "string") return false;
  try {
    const parsed = new URL(rawUrl);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

async function getInterceptEnabled() {
  const stored = await chrome.storage.sync.get({ [STORAGE_KEY_INTERCEPT]: true });
  return Boolean(stored[STORAGE_KEY_INTERCEPT]);
}

async function buildCookieHeader(...urls) {
  const cookieMap = new Map();
  for (const url of urls) {
    if (!isHttpUrl(url)) continue;
    try {
      const cookies = await chrome.cookies.getAll({ url });
      for (const c of cookies || []) {
        if (c && c.name) cookieMap.set(c.name, c.value);
      }
    } catch {
      // Ignore cookie permission errors for restricted URLs.
    }
  }
  if (cookieMap.size === 0) return undefined;
  return Array.from(cookieMap.entries())
    .map(([name, value]) => `${name}=${value}`)
    .join("; ");
}

function sendToNativeHost(payload) {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendNativeMessage(NATIVE_HOST_NAME, payload, (response) => {
        const lastError = chrome.runtime.lastError;
        if (lastError) {
          resolve({ ok: false, error: lastError.message || "Native host unavailable" });
          return;
        }
        resolve(response || { ok: false, error: "Empty response from KinetixDM" });
      });
    } catch (err) {
      resolve({ ok: false, error: err instanceof Error ? err.message : String(err) });
    }
  });
}

function filenameFromPath(rawPath) {
  if (!rawPath || typeof rawPath !== "string") return undefined;
  const parts = rawPath.split(/[\\/]/);
  const leaf = parts[parts.length - 1];
  return leaf && leaf.trim() ? leaf.trim() : undefined;
}

async function handoffSingleDownload({ url, fallbackUrl, filename, referrer }) {
  if (!isHttpUrl(url)) {
    return { ok: false, error: "Only http(s) URLs can be sent to KinetixDM." };
  }
  const cookie = await buildCookieHeader(url, fallbackUrl, referrer);
  const response = await sendToNativeHost({
    type: "add_download",
    url,
    filename: filename || undefined,
    referrer: isHttpUrl(referrer) ? referrer : undefined,
    userAgent: navigator.userAgent,
    cookie,
  });
  await recordBridgeStatus(response);
  return response;
}

async function collectTabLinks(tabId, selectionOnly) {
  const results = await chrome.scripting.executeScript({
    target: { tabId },
    args: [selectionOnly, MAX_BATCH_LINKS],
    func: (onlySelection, maxLinks) => {
      const seen = new Set();
      const collected = [];

      const pushLink = (rawHref, text, downloadAttr) => {
        if (!rawHref || collected.length >= maxLinks) return;
        let normalized;
        try {
          const resolved = new URL(rawHref, document.baseURI);
          if (resolved.protocol !== "http:" && resolved.protocol !== "https:") return;
          normalized = resolved.href;
        } catch {
          return;
        }
        if (seen.has(normalized)) return;
        seen.add(normalized);
        collected.push({
          url: normalized,
          filename: downloadAttr && downloadAttr.trim() ? downloadAttr.trim() : undefined,
          text: text && text.trim() ? text.trim().slice(0, 120) : undefined,
        });
      };

      const roots = [];
      if (onlySelection) {
        const sel = window.getSelection();
        if (sel && sel.rangeCount > 0 && !sel.isCollapsed) {
          for (let i = 0; i < sel.rangeCount; i += 1) {
            const container = document.createElement("div");
            container.appendChild(sel.getRangeAt(i).cloneContents());
            roots.push(container);
          }
        }
      }
      if (roots.length === 0) {
        roots.push(document);
      }

      for (const root of roots) {
        for (const el of root.querySelectorAll("a[href]")) {
          pushLink(el.getAttribute("href"), el.textContent, el.getAttribute("download"));
        }
        for (const el of root.querySelectorAll("video[src], audio[src], source[src]")) {
          pushLink(el.getAttribute("src"), el.getAttribute("title") || el.tagName.toLowerCase());
        }
      }

      return { pageUrl: location.href, links: collected };
    },
  });

  const payload = results && results[0] ? results[0].result : null;
  return payload || { pageUrl: undefined, links: [] };
}

async function sendTabLinks(tabId, pageUrl, selectionOnly) {
  let extracted;
  try {
    extracted = await collectTabLinks(tabId, selectionOnly);
  } catch (err) {
    return {
      ok: false,
      error: err instanceof Error ? err.message : "Cannot inspect this page.",
    };
  }
  if (!extracted.links || extracted.links.length === 0) {
    return { ok: false, error: "No http(s) links found on this page." };
  }
  const resolvedPageUrl = extracted.pageUrl || pageUrl;
  const cookie = await buildCookieHeader(resolvedPageUrl);
  const response = await sendToNativeHost({
    type: "batch_links",
    pageUrl: resolvedPageUrl,
    referrer: isHttpUrl(resolvedPageUrl) ? resolvedPageUrl : undefined,
    userAgent: navigator.userAgent,
    cookie,
    links: extracted.links,
  });
  await recordBridgeStatus(response);
  return response;
}

function registerContextMenus() {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: MENU_DOWNLOAD_LINK,
      title: "Download with KinetixDM",
      contexts: ["link", "image", "video", "audio"],
    });
    chrome.contextMenus.create({
      id: MENU_BATCH_LINKS,
      title: "Download links with KinetixDM",
      contexts: ["page", "selection"],
    });
  });
}

chrome.runtime.onInstalled.addListener(registerContextMenus);
chrome.runtime.onStartup.addListener(registerContextMenus);

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === MENU_DOWNLOAD_LINK) {
    const targetUrl = info.linkUrl || info.srcUrl;
    await handoffSingleDownload({
      url: targetUrl,
      referrer: info.pageUrl || (tab ? tab.url : undefined),
    });
    return;
  }

  if (info.menuItemId === MENU_BATCH_LINKS && tab && tab.id !== undefined) {
    const hasSelection = Boolean(info.selectionText && info.selectionText.trim().length > 0);
    await sendTabLinks(tab.id, info.pageUrl || tab.url, hasSelection);
  }
});

chrome.downloads.onCreated.addListener(async (item) => {
  const interceptEnabled = await getInterceptEnabled();
  if (!interceptEnabled) return;
  if (item.state && item.state !== "in_progress") return;

  const targetUrl = item.finalUrl || item.url;
  if (!isHttpUrl(targetUrl)) return;

  const ignoredHosts = await getIgnoredHosts();
  const candidates = [
    extractHost(targetUrl),
    extractHost(item.url),
    extractHost(item.referrer),
  ];
  if (candidates.some((host) => isHostIgnored(host, ignoredHosts))) {
    return;
  }

  const response = await handoffSingleDownload({
    url: targetUrl,
    fallbackUrl: item.url,
    filename: filenameFromPath(item.filename),
    referrer: item.referrer,
  });

  if (response && response.ok) {
    try {
      await chrome.downloads.cancel(item.id);
      await chrome.downloads.erase({ id: item.id });
    } catch {
      // Download may have already finished before cancel arrived.
    }
  }
});

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (!message || typeof message.action !== "string") {
    return false;
  }

  (async () => {
    switch (message.action) {
      case "get_state": {
        const [interceptEnabled, ignoredHosts, ping, storedErr, tabs] = await Promise.all([
          getInterceptEnabled(),
          getIgnoredHosts(),
          sendToNativeHost({ type: "ping" }),
          chrome.storage.local.get(STORAGE_KEY_LAST_ERROR),
          chrome.tabs.query({ active: true, currentWindow: true }),
        ]);
        const activeHost = tabs && tabs[0] ? extractHost(tabs[0].url) : null;
        const connected = Boolean(ping && ping.ok);
        sendResponse({
          extensionId: chrome.runtime.id,
          interceptEnabled,
          activeHost,
          activeHostIgnored: isHostIgnored(activeHost, ignoredHosts),
          connected,
          error: !connected
            ? (ping && ping.error) || "Native host unavailable"
            : storedErr[STORAGE_KEY_LAST_ERROR] || undefined,
        });
        break;
      }
      case "set_intercept": {
        const nextValue = Boolean(message.enabled);
        await chrome.storage.sync.set({ [STORAGE_KEY_INTERCEPT]: nextValue });
        sendResponse({ ok: true, interceptEnabled: nextValue });
        break;
      }
      case "set_host_ignored": {
        const host = typeof message.host === "string" ? message.host.trim().toLowerCase() : "";
        if (!host) {
          sendResponse({ ok: false, error: "Invalid site hostname." });
          break;
        }
        const current = await getIgnoredHosts();
        const nextSet = new Set(current);
        if (message.ignored) {
          nextSet.add(host);
        } else {
          nextSet.delete(host);
          for (const existing of Array.from(nextSet)) {
            if (host.endsWith(`.${existing}`)) {
              nextSet.delete(existing);
            }
          }
        }
        const updated = Array.from(nextSet);
        await chrome.storage.sync.set({ [STORAGE_KEY_IGNORED_HOSTS]: updated });
        sendResponse({
          ok: true,
          ignoredHosts: updated,
          activeHostIgnored: isHostIgnored(host, updated),
        });
        break;
      }
      case "send_page_links": {
        const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
        if (!tab || tab.id === undefined) {
          sendResponse({ ok: false, error: "No active browser tab." });
          break;
        }
        const res = await sendTabLinks(tab.id, tab.url, Boolean(message.selectionOnly));
        sendResponse(res);
        break;
      }
      default:
        sendResponse({ ok: false, error: "Unknown extension action." });
    }
  })();

  return true;
});
