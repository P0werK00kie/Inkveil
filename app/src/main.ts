import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, errorMessage, isApiError } from "./api";
import type { FileInfo, KeyInfo, SealTo, Settings, Unlock } from "./api";
import { blockCopy, renderDocument } from "./viewer";
import "./styles.css";

// ----- Small DOM helpers -----

function $<T extends HTMLElement = HTMLElement>(id: string): T {
  const e = document.getElementById(id);
  if (!e) throw new Error(`missing #${id}`);
  return e as T;
}

function show(id: string, visible: boolean): void {
  $(id).hidden = !visible;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  text?: string,
  cls?: string,
): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (text !== undefined) e.textContent = text;
  if (cls) e.className = cls;
  return e;
}

function basename(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

let toastTimer: number | undefined;

/** A short status message, optionally with a "Show in folder" button. */
function toast(message: string, kind: "ok" | "error" = "ok", reveal?: string): void {
  const t = $("toast");
  t.replaceChildren(el("span", message));
  t.className = kind;
  if (reveal) {
    const b = el("button", "Show in folder");
    b.addEventListener("click", () => void api.revealInFolder(reveal));
    t.append(b);
  }
  const close = el("button", "×", "close");
  close.setAttribute("aria-label", "Dismiss");
  close.addEventListener("click", () => (t.hidden = true));
  t.append(close);
  t.hidden = false;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (t.hidden = true), kind === "ok" ? 8000 : 15000);
}

function fail(e: unknown): void {
  toast(errorMessage(e), "error");
  // Let the user retype a wrong passphrase from scratch.
  if (isApiError(e) && e.code === "wrong_passphrase") {
    const p = $<HTMLInputElement>("open-pass");
    p.value = "";
    p.focus();
  }
}

/** Disable a button while `work` runs; errors become a toast. */
async function busy(button: HTMLButtonElement, work: () => Promise<void>): Promise<void> {
  button.disabled = true;
  document.body.classList.add("busy");
  try {
    await work();
  } catch (e) {
    fail(e);
  } finally {
    button.disabled = false;
    document.body.classList.remove("busy");
    // Re-apply the locks that depend on an edit being in progress.
    renderFlow(document.getElementById("step-4")?.classList.contains("current") ?? false);
  }
}

function on(id: string, handler: () => Promise<void> | void): void {
  const b = $<HTMLButtonElement>(id);
  b.addEventListener("click", () => void busy(b, async () => handler()));
}

// ----- Theme -----

type Theme = "dark" | "light";
const THEME_KEY = "inkveil-theme";

function applyTheme(theme: Theme): void {
  // Switch instantly: no colour transitions while the theme changes.
  const root = document.documentElement;
  root.classList.add("theme-switching");
  root.dataset.theme = theme;
  window.setTimeout(() => root.classList.remove("theme-switching"), 50);
  for (const b of document.querySelectorAll<HTMLButtonElement>("[data-theme-choice]")) {
    b.setAttribute("aria-pressed", String(b.dataset.themeChoice === theme));
  }
  // Match the title bar and native dialogs. Not available in a plain browser.
  try {
    getCurrentWindow()
      .setTheme(theme)
      .catch(() => undefined);
  } catch {
    // Not running inside the app.
  }
}

function initTheme(): void {
  // Dark by default. Only this preference is kept in the web view's storage.
  const saved = localStorage.getItem(THEME_KEY);
  applyTheme(saved === "light" ? "light" : "dark");
  for (const b of document.querySelectorAll<HTMLButtonElement>("[data-theme-choice]")) {
    b.addEventListener("click", () => {
      const theme: Theme = b.dataset.themeChoice === "light" ? "light" : "dark";
      localStorage.setItem(THEME_KEY, theme);
      applyTheme(theme);
    });
  }
}

// ----- Passphrase dialog -----

interface SecretOptions {
  confirm?: boolean;
  allowEmpty?: boolean;
  okLabel?: string;
}

function askSecret(label: string, opts: SecretOptions = {}): Promise<string | null> {
  const dialog = $<HTMLDialogElement>("secret-dialog");
  const input = $<HTMLInputElement>("secret-input");
  const confirm = $<HTMLInputElement>("secret-confirm");
  const error = $("secret-error");
  $("secret-label").textContent = label;
  $("secret-ok").textContent = opts.okLabel ?? "OK";
  input.value = "";
  confirm.value = "";
  confirm.hidden = !opts.confirm;
  error.textContent = "";
  return new Promise((resolve) => {
    const finish = (value: string | null) => {
      input.value = "";
      confirm.value = "";
      dialog.removeEventListener("cancel", onCancel);
      $("secret-ok").removeEventListener("click", onOk);
      $("secret-cancel").removeEventListener("click", onCancel);
      dialog.close();
      resolve(value);
    };
    const onCancel = (e: Event) => {
      e.preventDefault();
      finish(null);
    };
    const onOk = (e: Event) => {
      e.preventDefault();
      if (!opts.allowEmpty && input.value === "") {
        error.textContent = "Enter a passphrase.";
        return;
      }
      if (opts.confirm && input.value !== confirm.value) {
        error.textContent = "The passphrases do not match.";
        return;
      }
      finish(input.value);
    };
    dialog.addEventListener("cancel", onCancel);
    $("secret-ok").addEventListener("click", onOk);
    $("secret-cancel").addEventListener("click", onCancel);
    dialog.showModal();
    input.focus();
  });
}

// ----- Settings -----

let settings: Settings = { keyFiles: [], recipientFiles: [] };

async function saveSettings(): Promise<void> {
  await api.settingsSet(settings);
  renderKeys();
  renderStep3();
}

// ----- Pages -----

type Tab = "home" | "keys";

function selectTab(tab: Tab): void {
  for (const b of document.querySelectorAll<HTMLButtonElement>(".nav")) {
    if (b.dataset.tab === tab) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  }
  show("tab-home", tab === "home");
  show("tab-keys", tab === "keys");
  if (tab === "keys") void refreshKeyInfo();
  window.scrollTo({ top: 0 });
}

// ----- The flow -----

type Action = "seal" | "veil" | "read" | "edit" | "decrypt";

const ACTIONS_FOR: Record<FileInfo["kind"], Action[]> = {
  docx: ["seal", "veil", "read"],
  sealed: ["read", "edit", "decrypt"],
  other: ["seal"],
};

interface Limits {
  yes: string[];
  no: string[];
}

const SEAL_LIMITS: Limits = {
  yes: [
    "Anyone who gets the sealed file without the passphrase or a key: people, cloud drives, email scanners and AI tools.",
    "Changes to the sealed file: tampering is detected when it is opened.",
  ],
  no: [
    "Anyone who can open it can read, copy, screenshot or forward the contents.",
    "A short or guessable passphrase can be guessed.",
    "It does not hide that the file exists, its name or roughly its size.",
    "Your original file stays as it was: delete it yourself if you no longer need it.",
  ],
};

const OPEN_LIMITS: Limits = {
  yes: [
    "Reading here keeps the decrypted text in memory instead of writing it to disk.",
    "Editing uses a private temporary copy that is wiped and sealed again when you finish.",
  ],
  no: [
    "The viewer blocks selecting and copying, but cannot stop screenshots or photos of the screen.",
    "A decrypted copy is an ordinary, unprotected file.",
    "Wiping the temporary copy is best effort: backups or Word's recovery files may keep copies.",
  ],
};

const VEIL_LIMITS: Limits = {
  yes: [
    "Tools that read the file's text directly, such as many AI assistants, search indexers and copy-paste, see gibberish.",
  ],
  no: [
    "OCR, screenshots or printing: the page looks normal, so its picture can be read.",
    "Someone who reverses the font embedded in the copy can recover the text.",
    "Equations, charts, images, alt text and some fields stay readable.",
    "It is not encryption: use Seal when the content must stay secret.",
  ],
};

// Plain-file reading needs no unlocking, so it gets its own wording.
function step3Spec(a: Action, f: FileInfo): { title: string; go: string; limits: Limits | null } {
  switch (a) {
    case "seal":
      return { title: "Choose who can open it", go: "Seal and save…", limits: SEAL_LIMITS };
    case "veil":
      return { title: "Veil options", go: "Veil and save a copy…", limits: VEIL_LIMITS };
    case "read":
      return f.kind === "sealed"
        ? { title: "Unlock it", go: "Show the document", limits: OPEN_LIMITS }
        : { title: "Ready", go: "Show the document", limits: null };
    case "edit":
      return { title: "Unlock it", go: "Open in Word", limits: OPEN_LIMITS };
    case "decrypt":
      return { title: "Unlock it", go: "Save decrypted copy…", limits: OPEN_LIMITS };
  }
}

let file: FileInfo | null = null;
let action: Action | null = null;
let editing = false;
let sealMode: "keys" | "passphrase" = "keys";
let sealRecipients: () => string[] = () => [];
let unlockKeys: () => string[] = () => [];
let resealRecipients: () => string[] = () => [];

function setStep(n: number, state: "done" | "current" | "locked"): void {
  const s = $(`step-${n}`);
  s.classList.toggle("done", state === "done");
  s.classList.toggle("current", state === "current");
  s.classList.toggle("locked", state === "locked");
}

/** Update the step markers and which parts of each step show. */
function renderFlow(finished = false): void {
  if (!action) $("step-3-title").textContent = "Settings";
  if (!finished) $("step-4-title").textContent = "Done";
  setStep(1, file ? "done" : "current");
  setStep(2, !file ? "locked" : action ? "done" : "current");
  setStep(3, !file || !action ? "locked" : finished ? "done" : "current");
  setStep(4, finished ? "current" : "locked");

  show("dropzone", !file);
  show("file-card", !!file);
  show("change-file", !!file && !editing);
  $<HTMLButtonElement>("dropzone").disabled = editing;

  for (const b of document.querySelectorAll<HTMLButtonElement>(".choice")) {
    const a = b.dataset.action as Action;
    b.hidden = !file || !ACTIONS_FOR[file.kind].includes(a);
    b.setAttribute("aria-pressed", String(a === action));
    b.disabled = editing;
  }
  $<HTMLButtonElement>("go").disabled = editing;
}

function renderFileCard(): void {
  if (!file) return;
  $("file-name").textContent = file.name;
  $("file-name").title = file.path;
  const badges = $("file-badges");
  badges.replaceChildren();
  $("file-icon").setAttribute("href", file.kind === "sealed" ? "#i-lock" : "#i-file");
  if (file.kind === "docx") {
    badges.append(el("span", "Word document", "badge"));
    if (file.veiledFont) badges.append(el("span", "Already veiled", "badge accent"));
  } else if (file.kind === "sealed") {
    badges.append(el("span", "Sealed", "badge accent"));
    badges.append(
      el("span", file.sealKind === "passphrase" ? "Opens with a passphrase" : "Opens with a key", "badge"),
    );
  } else {
    badges.append(el("span", "Not a Word document: it can still be sealed", "badge"));
  }
}

/**
 * Checkbox list of paths; returns a getter for the checked ones. Choices the
 * user already made survive a re-render.
 */
function checklist(target: HTMLElement, paths: string[], empty: string, checkedByDefault: boolean): () => string[] {
  const hadBoxes = target.querySelector("input") !== null;
  const before = new Set(
    [...target.querySelectorAll<HTMLInputElement>("input:checked")].map((b) => b.value),
  );
  target.replaceChildren();
  if (paths.length === 0) {
    target.append(el("p", empty, "hint"));
    return () => [];
  }
  const boxes: HTMLInputElement[] = [];
  for (const p of paths) {
    const label = el("label", undefined, "check");
    const box = el("input");
    box.type = "checkbox";
    box.checked = hadBoxes ? before.has(p) : checkedByDefault;
    box.value = p;
    boxes.push(box);
    label.append(box, el("span", basename(p)));
    label.title = p;
    target.append(label);
  }
  return () => boxes.filter((b) => b.checked).map((b) => b.value);
}

function renderLimits(limits: Limits | null): void {
  const box = $("limits");
  box.replaceChildren();
  box.hidden = !limits;
  if (!limits) return;
  for (const [cls, title, items] of [
    ["yes", "Protects against", limits.yes],
    ["no", "Does not protect against", limits.no],
  ] as const) {
    const col = el("div", undefined, cls);
    col.append(el("h4", title));
    const ul = el("ul");
    for (const i of items) ul.append(el("li", i));
    col.append(ul);
    box.append(col);
  }
}

function renderStep3(): void {
  if (!file || !action) return;
  const spec = step3Spec(action, file);
  $("step-3-title").textContent = spec.title;
  $("go").textContent = spec.go;
  renderLimits(spec.limits);

  const needsUnlock = file.kind === "sealed" && action !== "seal" && action !== "veil";
  show("opt-seal", action === "seal");
  show("opt-veil", action === "veil");
  show("opt-unlock", needsUnlock);
  show("opt-reseal", action === "edit" && file.sealKind === "keys");

  for (const b of document.querySelectorAll<HTMLButtonElement>("[data-seal-mode]")) {
    b.setAttribute("aria-pressed", String(b.dataset.sealMode === sealMode));
  }
  show("seal-keys", sealMode === "keys");
  show("seal-pass", sealMode === "passphrase");
  sealRecipients = checklist(
    $("seal-recipients"),
    settings.recipientFiles,
    "No recipients files yet. Add one on the Keys page, or use a passphrase.",
    settings.recipientFiles.length === 1,
  );

  show("unlock-pass", needsUnlock && file.sealKind === "passphrase");
  show("unlock-keys", needsUnlock && file.sealKind === "keys");
  unlockKeys = checklist($("unlock-key-list"), settings.keyFiles, "No key files yet.", true);
  resealRecipients = checklist(
    $("reseal-list"),
    settings.recipientFiles,
    "No recipients files yet. Make one on the Keys page.",
    settings.recipientFiles.length === 1,
  );
}

function resetResults(): void {
  show("result", false);
  show("editing", false);
  show("viewer", false);
  show("viewer-actions", false);
}

async function chooseFile(path: string): Promise<void> {
  if (editing) return;
  const info = await api.fileInfo(path);
  file = info;
  // Only one thing to do with it: choose it for the user.
  action = ACTIONS_FOR[info.kind].length === 1 ? (ACTIONS_FOR[info.kind][0] ?? null) : null;
  clearSecrets();
  resetResults();
  renderFileCard();
  renderFlow();
  renderStep3();
  selectTab("home");
}

function chooseAction(a: Action): void {
  if (editing || !file) return;
  action = a;
  resetResults();
  renderFlow();
  renderStep3();
  $("step-3").scrollIntoView({ behavior: "smooth", block: "nearest" });
  if (file.kind === "sealed" && file.sealKind === "passphrase" && a !== "seal" && a !== "veil") {
    $("open-pass").focus();
  }
}

function startOver(): void {
  if (editing) return;
  file = null;
  action = null;
  clearSecrets();
  resetResults();
  renderFlow();
  window.scrollTo({ top: 0, behavior: "smooth" });
}

function clearSecrets(): void {
  for (const id of ["open-pass", "seal-pass1", "seal-pass2"]) $<HTMLInputElement>(id).value = "";
}

/** Show the final step with what happened. */
function finish(title: string, details: string[], reveal: string | null): void {
  renderFlow(true);
  $("step-4-title").textContent = "Done";
  $("result-title").textContent = title;
  $("result-details").replaceChildren(...details.map((d) => el("p", d, "hint")));
  const r = $<HTMLButtonElement>("result-reveal");
  r.hidden = !reveal;
  r.onclick = reveal ? () => void api.revealInFolder(reveal) : null;
  show("result", true);
  $("step-4").scrollIntoView({ behavior: "smooth", block: "nearest" });
}

/**
 * Run an operation that needs to unlock a sealed file, asking for the
 * passphrase of protected key files as needed and retrying.
 */
async function withUnlock<T>(unlock: Unlock, op: (u: Unlock) => Promise<T>): Promise<T | null> {
  for (let attempt = 0; attempt < 10; attempt++) {
    try {
      return await op(unlock);
    } catch (e) {
      if (
        isApiError(e) &&
        (e.code === "key_passphrase_needed" || e.code === "wrong_key_passphrase") &&
        e.path
      ) {
        const label =
          e.code === "wrong_key_passphrase"
            ? `Wrong passphrase. Try again for ${basename(e.path)}:`
            : `Passphrase for the key file ${basename(e.path)}:`;
        const p = await askSecret(label);
        if (p === null) return null;
        const k = unlock.keyFiles.find((k) => k.path === e.path);
        if (k) k.passphrase = p;
        continue;
      }
      throw e;
    }
  }
  return null;
}

function currentUnlock(): Unlock | null {
  if (!file || file.kind !== "sealed") return { keyFiles: [] };
  if (file.sealKind === "passphrase") {
    const p = $<HTMLInputElement>("open-pass").value;
    if (p === "") {
      toast("Enter the passphrase.", "error");
      $("open-pass").focus();
      return null;
    }
    return { passphrase: p, keyFiles: [] };
  }
  const keys = unlockKeys();
  if (keys.length === 0) {
    toast("Choose your key file, or add one.", "error");
    return null;
  }
  return { keyFiles: keys.map((path) => ({ path })) };
}

async function go(): Promise<void> {
  if (!file || !action) return;
  switch (action) {
    case "seal":
      return doSeal(file);
    case "veil":
      return doVeil(file);
    case "read":
      return doRead(file);
    case "edit":
      return doEdit(file);
    case "decrypt":
      return doDecrypt(file);
  }
}

async function doSeal(f: FileInfo): Promise<void> {
  if (!f.defaultSealOutput) return;
  let to: SealTo;
  if (sealMode === "passphrase") {
    const p1 = $<HTMLInputElement>("seal-pass1");
    const p2 = $<HTMLInputElement>("seal-pass2");
    if (p1.value === "") return toast("Enter a passphrase.", "error");
    if (p1.value !== p2.value) return toast("The passphrases do not match.", "error");
    if (
      [...p1.value].length < 12 &&
      !window.confirm("That passphrase is short and could be guessed. Use it anyway?")
    )
      return;
    to = { passphrase: p1.value, recipientFiles: [], recipients: [] };
  } else {
    const files = sealRecipients();
    if (files.length === 0) return toast("Choose who can open it: at least one recipients file.", "error");
    to = { recipientFiles: files, recipients: [] };
  }
  const out = await api.pickSave(f.defaultSealOutput, "Save sealed file");
  if (!out) return;
  const done = await api.sealFile(f.path, out, to, $<HTMLInputElement>("seal-armor").checked, true);
  clearSecrets();
  finish(`Sealed: ${basename(done)}`, ["Your original file was not changed."], done);
}

async function doVeil(f: FileInfo): Promise<void> {
  if (!f.defaultVeilOutput) return;
  const out = await api.pickSave(f.defaultVeilOutput, "Save veiled copy");
  if (!out) return;
  const font = $<HTMLSelectElement>("veil-font").value as "auto" | "sans" | "serif";
  const r = await api.veilFile(
    f.path,
    out,
    {
      font,
      shuffle: $<HTMLInputElement>("veil-shuffle").checked,
      noise: $<HTMLInputElement>("veil-noise").checked,
      notice: $<HTMLInputElement>("veil-notice").checked,
      keepMetadata: $<HTMLInputElement>("veil-meta").checked,
    },
    true,
  );
  finish(
    `Veiled copy saved: ${basename(r.output)}`,
    [
      `${r.charactersVeiled.toLocaleString()} characters veiled with ${r.fontFamily}.` +
        (r.metadataFieldsCleared ? ` ${r.metadataFieldsCleared} document properties cleared.` : ""),
      ...r.warnings,
      "Open the copy in Word to check it before sharing.",
    ],
    r.output,
  );
}

async function doRead(f: FileInfo): Promise<void> {
  const unlock = currentUnlock();
  if (!unlock) return;
  const doc = await withUnlock(unlock, (u) => api.viewFile(f.path, u));
  if (!doc) return;
  renderFlow(true);
  $("step-4-title").textContent = "Reading";
  const viewer = $("viewer");
  renderDocument(viewer, doc, f.name);
  viewer.hidden = false;
  show("viewer-actions", true);
  $("step-4").scrollIntoView({ behavior: "smooth", block: "start" });
}

async function doDecrypt(f: FileInfo): Promise<void> {
  if (!f.defaultUnsealOutput) return;
  const unlock = currentUnlock();
  if (!unlock) return;
  const out = await api.pickSave(f.defaultUnsealOutput, "Save decrypted copy");
  if (!out) return;
  const done = await withUnlock(unlock, (u) => api.unsealFile(f.path, out, u, true));
  if (!done) return;
  clearSecrets();
  finish(
    `Decrypted copy saved: ${basename(done)}`,
    ["This copy is not protected. Delete it when you no longer need it."],
    done,
  );
}

let editPoll: number | undefined;

async function doEdit(f: FileInfo): Promise<void> {
  const unlock = currentUnlock();
  if (!unlock) return;
  let to: SealTo = { recipientFiles: [], recipients: [] };
  if (f.sealKind === "keys") {
    const files = resealRecipients();
    if (files.length === 0) return toast("Choose who can open it after editing.", "error");
    to = { recipientFiles: files, recipients: [] };
  }
  const started = await withUnlock(unlock, (u) => api.editStart(f.path, u, to));
  clearSecrets();
  if (!started) return;
  editing = true;
  renderFlow(true);
  $("step-4-title").textContent = "Editing";
  show("editing", true);
  $("step-4").scrollIntoView({ behavior: "smooth", block: "nearest" });
  pollEdit();
}

function pollEdit(): void {
  const tick = async () => {
    try {
      const s = await api.editStatus();
      if (!s) return;
      $("editing-dot").className = s.openElsewhere ? "dot live" : s.changed ? "dot ready" : "dot";
      $("editing-status").textContent = s.openElsewhere
        ? "The document is still open in Word."
        : s.changed
          ? "Changes saved. Ready to seal again."
          : "Closed with no changes yet.";
    } catch {
      // The next tick tries again.
    }
  };
  void tick();
  window.clearInterval(editPoll);
  editPoll = window.setInterval(() => void tick(), 2000);
}

function endEdit(): void {
  window.clearInterval(editPoll);
  editing = false;
  show("editing", false);
}

async function finishEdit(): Promise<void> {
  let result;
  try {
    result = await api.editFinish(false);
  } catch (e) {
    if (isApiError(e) && e.code === "still_open") {
      if (!window.confirm(`${e.message}\n\nSeal it anyway? Unsaved changes in Word will be lost.`)) return;
      result = await api.editFinish(true);
    } else {
      throw e;
    }
  }
  endEdit();
  switch (result.outcome) {
    case "unchanged":
      finish("No changes", ["The sealed file was left as it was. The temporary copy was wiped."], null);
      break;
    case "resealed":
      finish(`Sealed again: ${basename(result.path)}`, ["The temporary copy was wiped."], result.path);
      break;
    case "savedCopy":
      finish(
        `Saved your edits as ${basename(result.path)}`,
        [
          `${basename(result.original)} changed while you were editing, so it was not overwritten.`,
          "The temporary copy was wiped.",
        ],
        result.path,
      );
      break;
  }
}

async function discardEdit(): Promise<void> {
  if (!window.confirm("Discard your changes? The sealed file stays as it was.")) return;
  await api.editDiscard();
  endEdit();
  finish("Changes discarded", ["The sealed file stays as it was. The temporary copy was wiped."], null);
}

async function pickFile(): Promise<void> {
  const p = await api.pickFile("any", "Choose a document or sealed file");
  if (p) await chooseFile(p);
}

// ----- Keys page -----

const keyInfos = new Map<string, KeyInfo>();
const recipientCounts = new Map<string, number | null>();

async function refreshKeyInfo(): Promise<void> {
  for (const path of settings.recipientFiles) {
    if (recipientCounts.has(path)) continue;
    recipientCounts.set(path, await api.recipientsInfo(path).then((r) => r.count).catch(() => null));
  }
  for (const path of settings.keyFiles) {
    if (keyInfos.has(path)) continue;
    try {
      keyInfos.set(path, await api.keyInfo(path));
    } catch {
      // Shown as unreadable in the list.
    }
  }
  renderKeys();
}

function ownPublicKeys(): string[] {
  return [...keyInfos.values()].flatMap((k) => k.publicKeys);
}

function removeButton(onRemove: () => void): HTMLButtonElement {
  const b = el("button", "Remove from list", "link");
  b.title = "Forget this file. The file itself is not deleted.";
  b.addEventListener("click", onRemove);
  return b;
}

function renderKeys(): void {
  const list = $("keys-list");
  list.replaceChildren();
  if (settings.keyFiles.length === 0) {
    list.append(el("li", "No keys yet. Make one to receive sealed files from others.", "empty"));
  }
  for (const path of settings.keyFiles) {
    const li = el("li");
    const head = el("div", undefined, "row");
    const name = el("strong", basename(path));
    name.title = path;
    head.append(name);
    const info = keyInfos.get(path);
    if (info?.protected) head.append(el("span", "Passphrase-protected", "badge accent"));
    head.append(
      removeButton(() => {
        settings.keyFiles = settings.keyFiles.filter((p) => p !== path);
        keyInfos.delete(path);
        void saveSettings();
      }),
    );
    li.append(head);
    if (!info) {
      li.append(el("p", "Could not read this file.", "warning"));
    } else if (info.publicKeys.length === 0) {
      const unlock = el("button", "Show public key…");
      unlock.addEventListener("click", async () => {
        const p = await askSecret(`Passphrase for ${basename(path)}:`);
        if (p === null) return;
        try {
          keyInfos.set(path, await api.keyInfo(path, p));
          renderKeys();
        } catch (e) {
          fail(e);
        }
      });
      li.append(unlock);
    } else {
      for (const k of info.publicKeys) li.append(publicKeyRow(k));
    }
    list.append(li);
  }

  const rlist = $("recips-list");
  rlist.replaceChildren();
  if (settings.recipientFiles.length === 0) {
    rlist.append(
      el("li", "No recipients files yet. Make a list of the people who should open your files.", "empty"),
    );
  }
  for (const path of settings.recipientFiles) {
    const li = el("li");
    const head = el("div", undefined, "row");
    const name = el("strong", basename(path));
    name.title = path;
    head.append(name);
    const count = recipientCounts.get(path);
    if (count !== undefined) {
      head.append(
        el("span", count === null ? "Could not read" : `${count} public key${count === 1 ? "" : "s"}`, "badge"),
      );
    }
    head.append(
      removeButton(() => {
        settings.recipientFiles = settings.recipientFiles.filter((p) => p !== path);
        void saveSettings();
      }),
    );
    li.append(head);
    rlist.append(li);
  }
}

function publicKeyRow(key: string): HTMLElement {
  const row = el("div", undefined, "pubkey");
  const code = el("code", `${key.slice(0, 28)}…${key.slice(-12)}`);
  code.title = "Your public key. Share it so others can seal files to you.";
  const copy = el("button", "Copy");
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(key);
      toast("Public key copied. It is safe to share.");
    } catch {
      toast("Could not copy. Use “Save as file…” instead.", "error");
    }
  });
  const save = el("button", "Save as file…");
  save.addEventListener("click", async () => {
    const out = await api.pickSave("my-public-key.txt", "Save public key");
    if (!out) return;
    try {
      await api.saveRecipientsFile(out, [key]);
      toast(`Saved ${basename(out)}. Send it to people who will seal files to you.`, "ok", out);
    } catch (e) {
      fail(e);
    }
  });
  row.append(code, copy, save);
  return row;
}

async function addKeyFile(): Promise<void> {
  const path = await api.pickFile("any", "Choose a private key file");
  if (!path) return;
  keyInfos.set(path, await api.keyInfo(path));
  if (!settings.keyFiles.includes(path)) settings.keyFiles.push(path);
  await saveSettings();
}

async function newKey(): Promise<void> {
  const out = await api.pickSave("inkveil-key.txt", "Save new private key");
  if (!out) return;
  const p = await askSecret(
    "Protect the key file with a passphrase? Leave empty for no passphrase (then anyone who gets the file can use the key).",
    { confirm: true, allowEmpty: true, okLabel: "Create key" },
  );
  if (p === null) return;
  const pub = await api.generateKeyFile(out, p === "" ? null : p);
  if (!settings.keyFiles.includes(out)) settings.keyFiles.push(out);
  keyInfos.set(out, { path: out, protected: p !== "", publicKeys: [pub] });
  await saveSettings();
  toast(`Created ${basename(out)}. Back it up: if you lose it, files sealed to it cannot be opened.`, "ok", out);
}

async function addRecipientsFile(): Promise<void> {
  const path = await api.pickFile("text", "Choose a recipients file");
  if (!path) return;
  const info = await api.recipientsInfo(path);
  recipientCounts.set(path, info.count);
  if (!settings.recipientFiles.includes(path)) settings.recipientFiles.push(path);
  await saveSettings();
  toast(`Added ${basename(path)} with ${info.count} public key${info.count === 1 ? "" : "s"}.`);
}

function newRecipientsFile(): void {
  $<HTMLTextAreaElement>("recips-text").value = ownPublicKeys().map((k) => `${k}\n`).join("");
  show("recips-editor", true);
  $("recips-text").focus();
}

async function saveRecipientsFile(): Promise<void> {
  const keys = $<HTMLTextAreaElement>("recips-text")
    .value.split(/\s+/)
    .filter((k) => k !== "");
  if (keys.length === 0) return toast("Paste at least one public key.", "error");
  const out = await api.pickSave("recipients.txt", "Save recipients file");
  if (!out) return;
  const n = await api.saveRecipientsFile(out, keys);
  recipientCounts.set(out, n);
  if (!settings.recipientFiles.includes(out)) settings.recipientFiles.push(out);
  await saveSettings();
  show("recips-editor", false);
  toast(`Saved ${basename(out)} with ${n} public key${n === 1 ? "" : "s"}.`, "ok", out);
}

// ----- Wiring -----

function wire(): void {
  for (const b of document.querySelectorAll<HTMLButtonElement>(".nav")) {
    b.addEventListener("click", () => selectTab(b.dataset.tab === "keys" ? "keys" : "home"));
  }
  for (const b of document.querySelectorAll<HTMLButtonElement>("[data-goto-keys]")) {
    b.addEventListener("click", () => selectTab("keys"));
  }

  on("dropzone", pickFile);
  on("change-file", pickFile);
  for (const b of document.querySelectorAll<HTMLButtonElement>(".choice")) {
    b.addEventListener("click", () => chooseAction(b.dataset.action as Action));
  }
  for (const b of document.querySelectorAll<HTMLButtonElement>("[data-seal-mode]")) {
    b.addEventListener("click", () => {
      sealMode = b.dataset.sealMode === "passphrase" ? "passphrase" : "keys";
      renderStep3();
      if (sealMode === "passphrase") $("seal-pass1").focus();
    });
  }
  for (const b of document.querySelectorAll<HTMLButtonElement>("[data-start-over]")) {
    b.addEventListener("click", startOver);
  }
  on("unlock-add-key", addKeyFile);
  on("go", go);
  $("open-pass").addEventListener("keydown", (e) => {
    if (e.key === "Enter") $<HTMLButtonElement>("go").click();
  });
  on("edit-done", finishEdit);
  on("edit-discard", discardEdit);

  on("keys-new", newKey);
  on("keys-add", addKeyFile);
  on("recips-add", addRecipientsFile);
  $("recips-new").addEventListener("click", newRecipientsFile);
  on("recips-save", saveRecipientsFile);
  $("recips-cancel").addEventListener("click", () => show("recips-editor", false));

  blockCopy($("viewer"));

  // Drop a file anywhere on the window to start the flow with it.
  let webview;
  try {
    webview = getCurrentWebview();
  } catch {
    return; // Not running inside the app.
  }
  webview
    .onDragDropEvent((event) => {
      const type = event.payload.type;
      document.body.classList.toggle("dragging", (type === "enter" || type === "over") && !editing);
      if (type !== "drop") return;
      const path = event.payload.paths[0];
      if (!path) return;
      if (editing) {
        toast("Finish or discard the document you are editing first.", "error");
        return;
      }
      chooseFile(path).catch(fail);
    })
    .catch(() => undefined);
}

async function start(): Promise<void> {
  initTheme();
  wire();
  renderFlow();
  try {
    const info = await api.appInfo();
    document.title = info.name;
    $("app-name").textContent = info.name;
    $("version").textContent = `Version ${info.version}`;
    settings = await api.settingsGet();
  } catch {
    // Running in a plain browser (vite dev without Tauri): leave the defaults.
  }
  await refreshKeyInfo();
}

void start();
