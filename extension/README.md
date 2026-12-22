# KinetixDM Chromium Extension (Chrome / Edge)

Manifest V3 browser integration that hands off downloads (with cookies, `Referer`, and `User-Agent`) and batch page links directly to **KinetixDM**.

## Setup

1. Open `chrome://extensions` (Chrome) or `edge://extensions` (Edge).
2. Enable **Developer mode**.
3. Click **Load unpacked** and select this `extension/` folder.
4. Copy the generated 32-character **Extension ID** (also shown in the extension popup).
5. Register the Native Messaging host (`KinetixDM-host.exe`) for Chrome & Edge (`HKCU`, no admin rights required):
   - **Recommended:** Open **KinetixDM → Settings → Browser Integration**, paste your Extension ID, and click **Register**.
   - **CLI alternative:**
     ```powershell
     .\src-tauri\target\debug\KinetixDM-host.exe --register --extension-id <YOUR_EXTENSION_ID>
     ```
6. Click the KinetixDM extension icon to verify the badge shows **Connected**.

## Features

- Automatic download interception via `chrome.downloads.onCreated` (gracefully falls back to Chrome/Edge if KinetixDM is offline).
- Context menu **Download with KinetixDM** on links, images, video, and audio.
- Context menu **Download links with KinetixDM** & popup buttons to open KinetixDM's **Batch Link Grabber** with selected or all page links.
- Forwards cookies (`chrome.cookies`), `Referer`, and `User-Agent` to KinetixDM's Rust download engine.
