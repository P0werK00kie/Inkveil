import { invoke } from "@tauri-apps/api/core";
import "./styles.css";

interface AppInfo {
  name: string;
  version: string;
}

async function showAppInfo(): Promise<void> {
  const versionEl = document.getElementById("version");
  const nameEl = document.getElementById("app-name");
  try {
    const info = await invoke<AppInfo>("app_info");
    document.title = info.name;
    if (nameEl) nameEl.textContent = info.name;
    if (versionEl) versionEl.textContent = `Version ${info.version}`;
  } catch {
    // Running in a plain browser (vite dev without Tauri): leave the defaults.
  }
}

void showAppInfo();
