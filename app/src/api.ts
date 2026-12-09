// Typed wrappers around the Rust commands (app/src-tauri/src/commands.rs).
import { invoke } from "@tauri-apps/api/core";

export interface ApiError {
  code: string;
  message: string;
  path?: string;
}

export function isApiError(e: unknown): e is ApiError {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

/** The error as a sentence: core messages are lowercase, CLI-style. */
export function errorMessage(e: unknown): string {
  const m = isApiError(e) ? e.message : String(e);
  const sentence = m.charAt(0).toUpperCase() + m.slice(1);
  return /[.!?]$/.test(sentence) ? sentence : `${sentence}.`;
}

export interface AppInfo {
  name: string;
  version: string;
}

export interface FileInfo {
  path: string;
  name: string;
  kind: "docx" | "sealed" | "other";
  sealKind: "passphrase" | "keys" | null;
  veiledFont: string | null;
  defaultVeilOutput: string | null;
  defaultSealOutput: string | null;
  defaultUnsealOutput: string | null;
}

export interface VeilOptions {
  font: "auto" | "sans" | "serif";
  shuffle: boolean;
  noise: boolean;
  notice: boolean;
  keepMetadata: boolean;
}

export interface VeilReport {
  output: string;
  reveiled: boolean;
  fontFamily: string;
  baseFont: string;
  originalFont: string | null;
  styles: string[];
  charactersVeiled: number;
  distinctCharacters: number;
  metadataFieldsCleared: number;
  thumbnailRemoved: boolean;
  warnings: string[];
}

export interface KeyFile {
  path: string;
  passphrase?: string;
}

export interface Unlock {
  passphrase?: string;
  keyFiles: KeyFile[];
}

export interface SealTo {
  passphrase?: string;
  recipientFiles: string[];
  recipients: string[];
}

export interface KeyInfo {
  path: string;
  protected: boolean;
  publicKeys: string[];
}

export interface RecipientsInfo {
  path: string;
  count: number;
}

export interface Settings {
  keyFiles: string[];
  recipientFiles: string[];
}

export interface Span {
  text: string;
  bold: boolean;
  italic: boolean;
  underline: boolean;
}

export type Block =
  | { type: "paragraph"; kind: "normal" | "title" | "heading" | "list"; level: number; spans: Span[] }
  | { type: "table"; rows: Block[][][] };

export interface Document {
  blocks: Block[];
  veiledFont: string | null;
}

export type EditFinished =
  | { outcome: "unchanged" }
  | { outcome: "resealed"; path: string }
  | { outcome: "savedCopy"; path: string; original: string };

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  pickFile: (kind: "docx" | "sealed" | "text" | "any", title: string) =>
    invoke<string | null>("pick_file", { kind, title }),
  pickSave: (suggested: string, title: string) =>
    invoke<string | null>("pick_save", { suggested, title }),
  revealInFolder: (path: string) => invoke<void>("reveal_in_folder", { path }),
  fileInfo: (path: string) => invoke<FileInfo>("file_info", { path }),
  veilFile: (input: string, output: string, options: VeilOptions, overwrite: boolean) =>
    invoke<VeilReport>("veil_file", { input, output, options, overwrite }),
  generateKeyFile: (path: string, passphrase: string | null) =>
    invoke<string>("generate_key_file", { path, passphrase }),
  keyInfo: (path: string, passphrase?: string) =>
    invoke<KeyInfo>("key_info", { path, passphrase: passphrase ?? null }),
  recipientsInfo: (path: string) => invoke<RecipientsInfo>("recipients_info", { path }),
  saveRecipientsFile: (path: string, keys: string[]) =>
    invoke<number>("save_recipients_file", { path, keys }),
  sealFile: (input: string, output: string, to: SealTo, armor: boolean, overwrite: boolean) =>
    invoke<string>("seal_file", { input, output, to, armor, overwrite }),
  unsealFile: (input: string, output: string, unlock: Unlock, overwrite: boolean) =>
    invoke<string>("unseal_file", { input, output, unlock, overwrite }),
  viewFile: (path: string, unlock: Unlock) => invoke<Document>("view_file", { path, unlock }),
  editStart: (path: string, unlock: Unlock, resealTo: SealTo) =>
    invoke<{ tempPath: string; sealedPath: string }>("edit_start", { path, unlock, resealTo }),
  editStatus: () => invoke<{ openElsewhere: boolean; changed: boolean } | null>("edit_status"),
  editFinish: (force: boolean) => invoke<EditFinished>("edit_finish", { force }),
  editDiscard: () => invoke<void>("edit_discard"),
  settingsGet: () => invoke<Settings>("settings_get"),
  settingsSet: (settings: Settings) => invoke<void>("settings_set", { settings }),
};
