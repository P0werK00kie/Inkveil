// Read-only rendering of a document. Text is only ever set with
// `textContent`, never parsed as HTML, so document content cannot inject
// markup or script.
import type { Block, Document, Span } from "./api";

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  return e;
}

function renderSpans(target: HTMLElement, spans: Span[]): void {
  for (const s of spans) {
    const span = el("span");
    span.textContent = s.text;
    if (s.bold) span.classList.add("b");
    if (s.italic) span.classList.add("i");
    if (s.underline) span.classList.add("u");
    target.append(span);
  }
}

function renderBlock(b: Block): HTMLElement {
  if (b.type === "table") {
    const table = el("table");
    for (const row of b.rows) {
      const tr = el("tr");
      for (const cell of row) {
        const td = el("td");
        for (const inner of cell) td.append(renderBlock(inner));
        tr.append(td);
      }
      table.append(tr);
    }
    return table;
  }
  let node: HTMLElement;
  switch (b.kind) {
    case "title":
      node = el("h1", "doc-title");
      break;
    case "heading": {
      const level = Math.min(Math.max(b.level, 1), 6);
      node = el(`h${level}` as "h1");
      break;
    }
    case "list":
      node = el("p", "li");
      node.style.marginInlineStart = `${1.25 * (b.level + 1)}rem`;
      break;
    default:
      node = el("p");
  }
  renderSpans(node, b.spans);
  if (node.textContent === "") node.append(" ");
  return node;
}

export function renderDocument(target: HTMLElement, doc: Document, name: string): void {
  target.replaceChildren();
  const bar = el("div", "viewer-bar");
  const title = el("strong");
  title.textContent = name;
  const note = el("span", "hint");
  note.textContent = "Read-only. Copying is turned off, but screenshots are still possible.";
  bar.append(title, note);
  target.append(bar);
  if (doc.veiledFont) {
    const warn = el("p", "warning");
    warn.textContent =
      "This document is veiled, so its text shows here as gibberish. Open it in Word to read it.";
    target.append(warn);
  }
  const page = el("article", "page");
  for (const b of doc.blocks) page.append(renderBlock(b));
  if (doc.blocks.length === 0) {
    const empty = el("p", "hint");
    empty.textContent = "This document has no body text.";
    page.append(empty);
  }
  target.append(page);
}

/** Friction against copying text out of the viewer. Not a security boundary. */
export function blockCopy(target: HTMLElement): void {
  for (const ev of ["copy", "cut", "dragstart", "contextmenu", "selectstart"]) {
    target.addEventListener(ev, (e) => e.preventDefault());
  }
}
