import { getCurrentWebview } from "@tauri-apps/api/webview";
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

/** A status message, optionally with a "Show in folder" button. */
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
  if (kind === "ok") toastTimer = window.setTimeout(() => (t.hidden = true), 12000);
}

function fail(e: unknown): void {
  toast(errorMessage(e), "error");
  // Let the user retype a wrong passphrase from scratch.
  if (isApiError(e) && e.code === "wrong_passphrase") {
    const p = document.getElementById("open-pass") as HTMLInputElement | null;
    if (p && !p.hidden) {
      p.value = "";
      p.focus();
    }
  }
}

/** Disable a button while `work` runs. */
async function busy(button: HTMLButtonElement, work: () => Promise<void>): Promise<void> {
  const label = button.textContent;
  button.disabled = true;
  button.textContent = "Working…";
  document.body.classList.add("busy");
  try {
    await work();
  } catch (e) {
    fail(e);
  } finally {
    button.disabled = false;
    button.textContent = label;
    document.body.classList.remove("busy");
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
  renderRecipientChoices();
}

// ----- Tabs -----

type Tab = "open" | "seal" | "veil" | "keys";
let currentTab: Tab = "open";

function selectTab(tab: Tab): void {
  currentTab = tab;
  for (const b of document.querySelectorAll<HTMLButtonElement>(".tab")) {
    if (b.dataset.tab === tab) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  }
  for (const t of ["open", "seal", "veil", "keys"]) show(`tab-${t}`, t === tab);
  if (tab === "keys") void refreshKeyInfo();
}

// ----- Choosing secrets -----

/**
 * Run an operation that needs to unlock a sealed file, asking for the
 * passphrase of protected key files as needed and retrying.
 */
async function withUnlock<T>(unlock: Unlock, op: (u: Unlock) => Promise<T>): Promise<T | null> {
  for (let attempt = 0; attempt < 10; attempt++) {
    try {
      return await op(unlock);
    } catch (e) {
      if (isApiError(e) && (e.code === "key_passphrase_needed" || e.code === "wrong_key_passphrase") && e.path) {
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

/** Checkbox list of paths; returns a getter for the checked ones. */
function checklist(target: HTMLElement, paths: string[], empty: string, checkedByDefault = true): () => string[] {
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
    box.checked = checkedByDefault;
    box.value = p;
    boxes.push(box);
    label.append(box, ` ${basename(p)}`);
    label.title = p;
    target.append(label);
  }
  return () => boxes.filter((b) => b.checked).map((b) => b.value);
}

// ----- Open tab -----

let openFile: FileInfo | null = null;
let openKeys: () => string[] = () => [];
let openResealRecipients: () => string[] = () => [];
let editPoll: number | undefined;

async function chooseOpenFile(path: string): Promise<void> {
  const info = await api.fileInfo(path);
  if (info.kind === "other") {
    toast(`${info.name} is not a sealed file or a Word document.`, "error");
    return;
  }
  openFile = info;
  $("open-file").textContent = info.name;
  show("viewer", false);
  show("open-reseal", false);
  renderUnlock();
  show("open-actions", true);
  show("open-edit", info.kind === "sealed");
  show("open-unseal", info.kind === "sealed");
}

function renderUnlock(): void {
  const box = $("open-unlock");
  box.replaceChildren();
  if (!openFile || openFile.kind !== "sealed") {
    box.hidden = true;
    return;
  }
  box.hidden = false;
  if (openFile.sealKind === "passphrase") {
    const label = el("label", "Passphrase ");
    const input = el("input");
    input.type = "password";
    input.id = "open-pass";
    input.autocomplete = "off";
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") $<HTMLButtonElement>("open-view").click();
    });
    label.append(input);
    box.append(label);
  } else {
    box.append(el("p", "Sealed to keys. Open it with:"));
    const list = el("div");
    box.append(list);
    openKeys = checklist(list, settings.keyFiles, "No key files yet: add one.");
    const add = el("button", "Add key file…");
    add.addEventListener("click", () => void addKeyFile().then(renderUnlock));
    box.append(add);
  }
}

function currentUnlock(): Unlock | null {
  if (!openFile || openFile.kind !== "sealed") return { keyFiles: [] };
  if (openFile.sealKind === "passphrase") {
    const p = $<HTMLInputElement>("open-pass").value;
    if (p === "") {
      toast("Enter the passphrase.", "error");
      $("open-pass").focus();
      return null;
    }
    return { passphrase: p, keyFiles: [] };
  }
  const keys = openKeys();
  if (keys.length === 0) {
    toast("Choose your key file.", "error");
    return null;
  }
  return { keyFiles: keys.map((path) => ({ path })) };
}

function clearPassphraseField(): void {
  const p = document.getElementById("open-pass") as HTMLInputElement | null;
  if (p) p.value = "";
}

async function openView(): Promise<void> {
  if (!openFile) return;
  const unlock = currentUnlock();
  if (!unlock) return;
  const file = openFile;
  const doc = await withUnlock(unlock, (u) => api.viewFile(file.path, u));
  if (!doc) return;
  const viewer = $("viewer");
  renderDocument(viewer, doc, file.name);
  viewer.hidden = false;
  viewer.scrollIntoView({ behavior: "smooth", block: "start" });
}

async function openUnseal(): Promise<void> {
  if (!openFile?.defaultUnsealOutput) return;
  const unlock = currentUnlock();
  if (!unlock) return;
  const file = openFile;
  const out = await api.pickSave(file.defaultUnsealOutput ?? "", "Save decrypted copy");
  if (!out) return;
  const done = await withUnlock(unlock, (u) => api.unsealFile(file.path, out, u, true));
  if (done) toast(`Saved a decrypted copy: ${basename(done)}. It is not protected; delete it when you are done.`, "ok", done);
}

function openEdit(): void {
  if (!openFile) return;
  if (openFile.sealKind === "passphrase") {
    void busy($<HTMLButtonElement>("open-edit"), () => startEdit([]));
    return;
  }
  openResealRecipients = checklist(
    $("open-reseal-list"),
    settings.recipientFiles,
    "No recipients files yet: make one on the Keys tab.",
    settings.recipientFiles.length === 1,
  );
  show("open-reseal", true);
  show("open-actions", false);
}

async function startEdit(recipientFiles: string[]): Promise<void> {
  if (!openFile) return;
  const unlock = currentUnlock();
  if (!unlock) return;
  const file = openFile;
  const to: SealTo = { recipientFiles, recipients: [] };
  const started = await withUnlock(unlock, (u) => api.editStart(file.path, u, to));
  clearPassphraseField();
  if (!started) return;
  show("open-reseal", false);
  show("open-actions", false);
  show("viewer", false);
  show("open-editing", true);
  show("open-unlock", false);
  $<HTMLButtonElement>("open-pick").disabled = true;
  pollEdit();
}

function pollEdit(): void {
  const tick = async () => {
    try {
      const s = await api.editStatus();
      if (!s) return;
      $("open-editing-status").textContent = s.openElsewhere
        ? "The document is still open."
        : s.changed
          ? "Changes saved. Ready to reseal."
          : "No changes yet.";
    } catch {
      // Ignore: the next tick tries again.
    }
  };
  void tick();
  window.clearInterval(editPoll);
  editPoll = window.setInterval(() => void tick(), 2000);
}

function endEdit(): void {
  window.clearInterval(editPoll);
  show("open-editing", false);
  show("open-actions", true);
  renderUnlock();
  $<HTMLButtonElement>("open-pick").disabled = false;
}

async function finishEdit(): Promise<void> {
  let result;
  try {
    result = await api.editFinish(false);
  } catch (e) {
    if (isApiError(e) && e.code === "still_open") {
      if (!window.confirm(`${e.message}\n\nReseal anyway? Unsaved changes in Word will be lost.`)) return;
      result = await api.editFinish(true);
    } else {
      throw e;
    }
  }
  endEdit();
  switch (result.outcome) {
    case "unchanged":
      toast("No changes, so the sealed file was left as it was. The temporary copy was wiped.");
      break;
    case "resealed":
      toast(`Resealed ${basename(result.path)}. The temporary copy was wiped.`, "ok", result.path);
      break;
    case "savedCopy":
      toast(
        `${basename(result.original)} changed while you were editing, so your edits were sealed to ${basename(result.path)} instead.`,
        "error",
        result.path,
      );
      break;
  }
}

async function discardEdit(): Promise<void> {
  if (!window.confirm("Discard your changes? The sealed file stays as it was.")) return;
  await api.editDiscard();
  endEdit();
  toast("Changes discarded. The temporary copy was wiped.");
}

// ----- Seal tab -----

let sealFile: FileInfo | null = null;
let sealRecipients: () => string[] = () => [];

async function chooseSealFile(path: string): Promise<void> {
  const info = await api.fileInfo(path);
  if (info.kind === "sealed") {
    toast(`${info.name} is already sealed.`, "error");
    return;
  }
  sealFile = info;
  $("seal-file").textContent = info.name;
  $<HTMLButtonElement>("seal-go").disabled = false;
}

function sealMode(): "keys" | "passphrase" {
  const checked = document.querySelector<HTMLInputElement>('input[name="seal-mode"]:checked');
  return checked?.value === "passphrase" ? "passphrase" : "keys";
}

function renderRecipientChoices(): void {
  sealRecipients = checklist(
    $("seal-recipients"),
    settings.recipientFiles,
    "No recipients files yet.",
    settings.recipientFiles.length === 1,
  );
}

async function doSeal(): Promise<void> {
  if (!sealFile?.defaultSealOutput) return;
  let to: SealTo;
  if (sealMode() === "passphrase") {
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
    if (files.length === 0) return toast("Choose at least one recipients file.", "error");
    to = { recipientFiles: files, recipients: [] };
  }
  const out = await api.pickSave(sealFile.defaultSealOutput, "Save sealed file");
  if (!out) return;
  const armor = $<HTMLInputElement>("seal-armor").checked;
  const done = await api.sealFile(sealFile.path, out, to, armor, true);
  $<HTMLInputElement>("seal-pass1").value = "";
  $<HTMLInputElement>("seal-pass2").value = "";
  toast(`Sealed to ${basename(done)}. The original file was not changed.`, "ok", done);
}

// ----- Veil tab -----

let veilFile: FileInfo | null = null;

async function chooseVeilFile(path: string): Promise<void> {
  const info = await api.fileInfo(path);
  if (info.kind !== "docx") {
    toast(`${info.name} is not a Word document.`, "error");
    return;
  }
  veilFile = info;
  $("veil-file").textContent = info.veiledFont ? `${info.name} (already veiled)` : info.name;
  $<HTMLButtonElement>("veil-go").disabled = false;
  show("veil-report", false);
}

async function doVeil(): Promise<void> {
  if (!veilFile?.defaultVeilOutput) return;
  const out = await api.pickSave(veilFile.defaultVeilOutput, "Save veiled copy");
  if (!out) return;
  const font = $<HTMLSelectElement>("veil-font").value as "auto" | "sans" | "serif";
  const r = await api.veilFile(
    veilFile.path,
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
  const box = $("veil-report");
  box.replaceChildren(
    el("p", `Wrote ${basename(r.output)}${r.reveiled ? " (re-veiled with a new cipher)" : ""}.`),
    el(
      "p",
      `${r.charactersVeiled.toLocaleString()} characters veiled with ${r.fontFamily} (based on ${r.baseFont}; ${r.styles.join(", ")}).` +
        (r.metadataFieldsCleared ? ` ${r.metadataFieldsCleared} document properties cleared.` : ""),
      "hint",
    ),
  );
  for (const w of r.warnings) box.append(el("p", w, "warning"));
  box.append(
    el(
      "p",
      "Check the copy in Word before sharing it. Veil is friction, not encryption: use Seal for real protection.",
      "hint",
    ),
  );
  box.hidden = false;
  toast(`Veiled copy saved: ${basename(r.output)}`, "ok", r.output);
}

// ----- Keys tab -----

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
  if (settings.keyFiles.length === 0) list.append(el("li", "No key files yet.", "hint"));
  for (const path of settings.keyFiles) {
    const li = el("li");
    const head = el("div", undefined, "row");
    const name = el("strong", basename(path));
    name.title = path;
    head.append(name);
    const info = keyInfos.get(path);
    if (info?.protected) head.append(el("span", "passphrase-protected", "tag"));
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
  if (settings.recipientFiles.length === 0) rlist.append(el("li", "No recipients files yet.", "hint"));
  for (const path of settings.recipientFiles) {
    const li = el("li");
    const head = el("div", undefined, "row");
    const name = el("strong", basename(path));
    name.title = path;
    const count = recipientCounts.get(path);
    head.append(
      name,
      el(
        "span",
        count === null ? "could not read" : count === undefined ? "" : `${count} public key${count === 1 ? "" : "s"}`,
        "tag",
      ),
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
  const code = el("code", `${key.slice(0, 24)}…${key.slice(-12)}`);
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
  try {
    const info = await api.keyInfo(path);
    keyInfos.set(path, info);
  } catch (e) {
    return fail(e);
  }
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

function on(id: string, handler: () => Promise<void> | void): void {
  const b = $<HTMLButtonElement>(id);
  b.addEventListener("click", () => void busy(b, async () => handler()));
}

async function pickInto(kind: "docx" | "sealed" | "any", title: string, then: (p: string) => Promise<void>) {
  const p = await api.pickFile(kind, title);
  if (p) await then(p);
}

function wire(): void {
  for (const b of document.querySelectorAll<HTMLButtonElement>(".tab")) {
    b.addEventListener("click", () => selectTab(b.dataset.tab as Tab));
  }
  on("open-pick", () => pickInto("any", "Choose a sealed file or document", chooseOpenFile));
  on("open-view", openView);
  on("open-unseal", openUnseal);
  $("open-edit").addEventListener("click", openEdit);
  on("open-edit-go", () => {
    const files = openResealRecipients();
    if (files.length === 0) {
      toast("Choose who can open the file after editing.", "error");
      return;
    }
    return startEdit(files);
  });
  $("open-edit-cancel").addEventListener("click", () => {
    show("open-reseal", false);
    show("open-actions", true);
  });
  on("open-edit-done", finishEdit);
  on("open-edit-discard", discardEdit);

  on("seal-pick", () => pickInto("any", "Choose a file to seal", chooseSealFile));
  on("seal-go", doSeal);
  for (const r of document.querySelectorAll<HTMLInputElement>('input[name="seal-mode"]')) {
    r.addEventListener("change", () => {
      show("seal-keys", sealMode() === "keys");
      show("seal-pass", sealMode() === "passphrase");
    });
  }

  on("veil-pick", () => pickInto("docx", "Choose a Word document", chooseVeilFile));
  on("veil-go", doVeil);

  on("keys-new", newKey);
  on("keys-add", addKeyFile);
  on("recips-add", addRecipientsFile);
  $("recips-new").addEventListener("click", newRecipientsFile);
  on("recips-save", saveRecipientsFile);
  $("recips-cancel").addEventListener("click", () => show("recips-editor", false));

  blockCopy($("viewer"));

  // Dropped files go to the tab that is showing.
  void getCurrentWebview().onDragDropEvent((event) => {
    if (event.payload.type !== "drop") return;
    const path = event.payload.paths[0];
    if (!path) return;
    const handler =
      currentTab === "seal" ? chooseSealFile : currentTab === "veil" ? chooseVeilFile : chooseOpenFile;
    if (currentTab === "keys") selectTab("open");
    if ($<HTMLButtonElement>("open-pick").disabled && handler === chooseOpenFile) return;
    handler(path).catch(fail);
  });
}

async function start(): Promise<void> {
  wire();
  try {
    const info = await api.appInfo();
    document.title = info.name;
    $("app-name").textContent = info.name;
    $("version").textContent = info.version;
    settings = await api.settingsGet();
  } catch {
    // Running in a plain browser (vite dev without Tauri): leave the defaults.
  }
  renderRecipientChoices();
  await refreshKeyInfo();
}

void start();
