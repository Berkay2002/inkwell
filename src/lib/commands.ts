import { type DocState, useStore } from "../store";
import { MODES, MODE_NAMES, type Task } from "./ai";
import { readViewerSelection, useAi } from "./aiStore";
import { openA11y, useA11y } from "./a11y";
import { openPreflight, usePreflight } from "./preflight";
import { openConvertColors, openOutputPreview, openPageBoxes, openPrinterMarks, usePrepress } from "./prepressStore";
import { useRedact } from "./redact";
import { useSearch } from "./searchStore";
import { useAnnot } from "./annot";
import { useMeasure } from "./measure";
import { useForms } from "./forms";
import { useThreads } from "./threads";
import { useHistory } from "./historyStore";
import { openCompareSetup } from "../components/history/HistoryPanel";
import { pickOpen } from "./api";
import * as edits from "./edit";
import { stepZoom } from "./layout";
import { togglePageDark } from "./pageDark";
import { useBatch } from "./batchStore";
import { useConnect } from "./connect";
import { useConvert } from "./convertStore";
import { useMarks } from "./marksStore";
import { useProtect } from "./protectStore";
import { usePrint } from "./printStore";
import { openEditSection, useTextEdit } from "./textEdit";
import { useTools } from "./toolsStore";
import { useSheets } from "./organizePlus";
import { useDocJs } from "./docJsStore";
import { useStamps } from "./stamps";
import { createPortfolio } from "./portfolioStore";
import { useExchange } from "./dataExchange";

export interface Command {
  id: string;
  title: string;
  /** First entry is shown in the palette; all of them trigger the command. */
  keys?: string[];
  needsDoc?: boolean;
  /** Left to the text field when one has focus (its own undo, select all ...). */
  notInText?: boolean;
  run: () => void;
}

const st = () => useStore.getState();
const activeDoc = (): DocState | undefined => {
  const s = st();
  return s.active != null ? s.docs[s.active] : undefined;
};
const withDoc = (f: (d: DocState) => void) => () => {
  const d = activeDoc();
  if (d) f(d);
};

/** Article threads: the panel, with the Article tool in the hand (Esc puts it down). */
function openArticles() {
  st().setSidebar("articles");
  useThreads.getState().setTool(true);
}

export async function openDialog() {
  for (const f of await pickOpen(true)) await st().openPath(f.path, f.token);
}

export const focusPageInput = () => {
  const i = document.getElementById("page-input") as HTMLInputElement | null;
  i?.focus();
  i?.select();
};

export const commands: Command[] = [
  {
    id: "edit",
    title: "Edit text & images",
    keys: ["Ctrl+E"],
    needsDoc: true,
    run: withDoc((d) => {
      const te = useTextEdit.getState();
      if (d.organize) st().patch(d.id, { organize: false });
      te.setOpen(!te.open || d.organize);
    }),
  },
  {
    id: "edit-links",
    title: "Edit links",
    needsDoc: true,
    run: withDoc((d) => openEditSection(d.id, "links")),
  },
  {
    id: "edit-bookmarks",
    title: "Edit bookmarks",
    needsDoc: true,
    run: withDoc((d) => openEditSection(d.id, "bookmarks")),
  },
  {
    id: "add-text",
    title: "Add text box",
    needsDoc: true,
    run: withDoc((d) => {
      const te = useTextEdit.getState();
      if (d.organize) st().patch(d.id, { organize: false });
      te.setOpen(true);
      te.setTool("text");
    }),
  },
  { id: "open", title: "Open file…", keys: ["Ctrl+O"], run: () => void openDialog() },
  { id: "close", title: "Close tab", keys: ["Ctrl+W"], needsDoc: true, run: withDoc((d) => void edits.requestClose(d.id)) },
  { id: "save", title: "Save", keys: ["Ctrl+S"], needsDoc: true, run: withDoc((d) => void useTextEdit.getState().commit(d.id).then(() => edits.save(d.id))) },
  { id: "save-as", title: "Save as…", keys: ["Ctrl+Shift+S"], needsDoc: true, run: withDoc((d) => void useTextEdit.getState().commit(d.id).then(() => edits.saveAs(d.id))) },
  { id: "undo", title: "Undo", keys: ["Ctrl+Z"], needsDoc: true, notInText: true, run: withDoc((d) => void edits.undo(d.id)) },
  { id: "redo", title: "Redo", keys: ["Ctrl+Y", "Ctrl+Shift+Z"], needsDoc: true, notInText: true, run: withDoc((d) => void edits.redo(d.id)) },
  {
    id: "organize",
    title: "Organize pages",
    keys: ["Ctrl+Shift+O"],
    needsDoc: true,
    run: withDoc((d) => st().patch(d.id, { organize: !d.organize })),
  },
  {
    id: "insert-blank",
    title: "Insert blank page after this one",
    needsDoc: true,
    run: withDoc((d) => void edits.edit(d.id, { op: "insertBlank", at: d.currentPage + 1, like: d.currentPage })),
  },
  {
    id: "insert-file",
    title: "Insert pages from file after this page…",
    needsDoc: true,
    run: withDoc((d) => void edits.insertFile(d.id, d.currentPage + 1)),
  },
  {
    id: "rotate-page-cw",
    title: "Rotate this page clockwise (saved in the file)",
    needsDoc: true,
    run: withDoc((d) => void edits.edit(d.id, { op: "rotate", pages: [d.currentPage], quarterTurns: 1 })),
  },
  {
    id: "delete-page",
    title: "Delete this page",
    needsDoc: true,
    run: withDoc((d) => d.pageCount > 1 && void edits.edit(d.id, { op: "delete", pages: [d.currentPage] })),
  },
  { id: "extract-page", title: "Extract this page…", needsDoc: true, run: withDoc((d) => void edits.extract(d.id, [d.currentPage])) },
  { id: "split", title: "Split into single pages", needsDoc: true, run: withDoc((d) => void edits.split(d.id, 1)) },
  { id: "merge", title: "Combine files…", run: () => edits.combineFiles() },
  { id: "create-portfolio", title: "Create PDF Portfolio…", run: () => void createPortfolio() },
  { id: "custom-stamps", title: "Custom stamps…", run: () => useStamps.getState().openManager() },
  { id: "claude-settings", title: "Claude settings…", run: () => useAi.getState().openClaudeSettings(true) },
  { id: "other-apps", title: "Use Inkwell from other apps…", run: () => useConnect.getState().openSettings(true) },
  { id: "doc-javascript", title: "Document JavaScript…", needsDoc: true, run: withDoc((d) => useDocJs.getState().open(d.id)) },
  {
    id: "page-labels",
    title: "Page labels…",
    needsDoc: true,
    run: withDoc((d) => useSheets.getState().openLabels(d.id, d.currentPage, d.currentPage)),
  },
  {
    id: "page-transitions",
    title: "Page transitions…",
    needsDoc: true,
    run: withDoc((d) => useSheets.getState().openTrans(d.id, [d.currentPage])),
  },
  {
    id: "present",
    title: "Full screen",
    keys: ["Ctrl+L"],
    needsDoc: true,
    run: withDoc((d) => {
      const s = useSheets.getState();
      if (s.present) s.closePresent();
      else s.openPresent(d.id, d.currentPage);
    }),
  },
  {
    id: "attachments",
    title: "Attachments",
    needsDoc: true,
    run: () => st().setSidebar("attachments"),
  },
  {
    id: "articles",
    title: "Article threads",
    needsDoc: true,
    run: openArticles,
  },
  {
    id: "media",
    title: "Media in this document",
    needsDoc: true,
    run: () => st().setSidebar("media"),
  },
  { id: "compress", title: "Compress file…", needsDoc: true, run: () => useTools.getState().open("compress") },
  { id: "ocr", title: "Recognize text (OCR)…", needsDoc: true, run: () => useTools.getState().open("ocr") },
  {
    id: "ocr-page",
    title: "Recognize text on this page",
    needsDoc: true,
    run: () => useTools.getState().open("ocr", undefined, { scope: "page" }),
  },
  { id: "header-footer", title: "Add header and footer…", needsDoc: true, run: () => useMarks.getState().open("headerFooter") },
  { id: "page-numbers", title: "Add page numbers…", needsDoc: true, run: () => useMarks.getState().open("headerFooter") },
  { id: "watermark", title: "Add watermark…", needsDoc: true, run: () => useMarks.getState().open("watermark") },
  { id: "background", title: "Add background…", needsDoc: true, run: () => useMarks.getState().open("background") },
  { id: "bates", title: "Add Bates numbering…", needsDoc: true, run: () => useMarks.getState().open("bates") },
  { id: "protect", title: "Protect with a password…", needsDoc: true, run: () => useProtect.getState().open("protect") },
  { id: "security", title: "Document properties and security…", needsDoc: true, run: () => useProtect.getState().open("security") },
  { id: "export", title: "Export pages, text or images…", needsDoc: true, run: () => useConvert.getState().openExport() },
  { id: "export-word", title: "Export to Word…", needsDoc: true, run: () => useConvert.getState().openExport(undefined, "word") },
  { id: "export-rtf", title: "Export to Rich Text…", needsDoc: true, run: () => useConvert.getState().openExport(undefined, "rtf") },
  { id: "print", title: "Print…", keys: ["Ctrl+P"], needsDoc: true, run: () => usePrint.getState().open() },
  { id: "create-pdf", title: "Create PDF…", run: () => useConvert.getState().openCreate() },
  { id: "create-clipboard", title: "Create PDF from the clipboard image", run: () => useConvert.getState().openCreate("clipboard") },
  { id: "create-blank", title: "Create a blank PDF…", run: () => useConvert.getState().openCreate("blank") },
  { id: "next-tab", title: "Next tab", keys: ["Ctrl+Tab", "Ctrl+PageDown"], run: () => st().cycleTab(1) },
  { id: "prev-tab", title: "Previous tab", keys: ["Ctrl+Shift+Tab", "Ctrl+PageUp"], run: () => st().cycleTab(-1) },
  { id: "find", title: "Find in document", keys: ["Ctrl+F"], needsDoc: true, run: () => st().setUi({ searchOpen: true }) },
  {
    id: "find-next",
    title: "Find next",
    keys: ["F3"],
    needsDoc: true,
    run: withDoc((d) => st().stepHit(d.id, 1)),
  },
  {
    id: "find-prev",
    title: "Find previous",
    keys: ["Shift+F3"],
    needsDoc: true,
    run: withDoc((d) => st().stepHit(d.id, -1)),
  },
  {
    id: "search-advanced",
    title: "Advanced search",
    keys: ["Ctrl+Shift+F"],
    needsDoc: true,
    run: () => {
      const s = useSearch.getState();
      s.setOpen(true);
      document.querySelector<HTMLInputElement>('.sr-field input')?.focus();
    },
  },
  {
    id: "search-folder",
    title: "Search in a folder…",
    needsDoc: true,
    run: () => {
      const s = useSearch.getState();
      s.setScope("folder");
      s.setOpen(true);
    },
  },
  { id: "goto", title: "Go to page…", keys: ["Ctrl+G"], needsDoc: true, run: focusPageInput },
  {
    id: "next-page",
    title: "Next page",
    keys: ["Ctrl+ArrowDown"],
    needsDoc: true,
    run: withDoc((d) => st().goTo(d.id, d.currentPage + 1)),
  },
  {
    id: "prev-page",
    title: "Previous page",
    keys: ["Ctrl+ArrowUp"],
    needsDoc: true,
    run: withDoc((d) => st().goTo(d.id, d.currentPage - 1)),
  },
  { id: "first-page", title: "First page", needsDoc: true, run: withDoc((d) => st().goTo(d.id, 0)) },
  { id: "last-page", title: "Last page", needsDoc: true, run: withDoc((d) => st().goTo(d.id, d.pageCount - 1)) },
  {
    id: "zoom-in",
    title: "Zoom in",
    keys: ["Ctrl+=", "Ctrl++"],
    needsDoc: true,
    run: withDoc((d) => st().setZoom(d.id, stepZoom(d.zoom, 1))),
  },
  {
    id: "zoom-out",
    title: "Zoom out",
    keys: ["Ctrl+-"],
    needsDoc: true,
    run: withDoc((d) => st().setZoom(d.id, stepZoom(d.zoom, -1))),
  },
  { id: "actual", title: "Actual size (100%)", keys: ["Ctrl+1"], needsDoc: true, run: withDoc((d) => st().setZoom(d.id, 1)) },
  { id: "fit-width", title: "Fit width", keys: ["Ctrl+2"], needsDoc: true, run: withDoc((d) => st().setZoomMode(d.id, "fitWidth")) },
  { id: "fit-page", title: "Fit page", keys: ["Ctrl+0"], needsDoc: true, run: withDoc((d) => st().setZoomMode(d.id, "fitPage")) },
  { id: "rotate-cw", title: "Rotate clockwise", keys: ["Ctrl+R"], needsDoc: true, run: withDoc((d) => st().rotate(d.id, 1)) },
  {
    id: "rotate-ccw",
    title: "Rotate counter-clockwise",
    keys: ["Ctrl+Shift+R"],
    needsDoc: true,
    run: withDoc((d) => st().rotate(d.id, -1)),
  },
  { id: "sidebar", title: "Toggle sidebar", keys: ["Ctrl+B"], run: () => st().setSidebar(st().sidebar === "none" ? "thumbs" : "none") },
  { id: "thumbs", title: "Show thumbnails", run: () => st().setSidebar("thumbs") },
  { id: "outline", title: "Show outline", run: () => st().setSidebar("outline") },
  { id: "theme-system", title: "Theme: match system", run: () => st().setTheme("system") },
  { id: "theme-light", title: "Theme: light", run: () => st().setTheme("light") },
  { id: "theme-dark", title: "Theme: dark", run: () => st().setTheme("dark") },
  {
    id: "toggle-dark-pages",
    title: "Toggle dark pages",
    keys: ["Ctrl+Alt+D"],
    // AltGr layouts send Ctrl+Alt: leave it to a text or form field
    notInText: true,
    run: () => {
      const s = st();
      s.setPageDark(togglePageDark(s.pageDark, s.theme, window.matchMedia("(prefers-color-scheme: dark)").matches));
    },
  },
  { id: "pages-follow", title: "Pages: follow app theme", run: () => st().setPageDark("follow") },
  { id: "pages-dark", title: "Pages: always dark", run: () => st().setPageDark("on") },
  { id: "pages-normal", title: "Pages: always normal", run: () => st().setPageDark("off") },
  {
    id: "history",
    title: "Version history",
    keys: ["Ctrl+Alt+H"],
    needsDoc: true,
    run: () => {
      useHistory.getState().closeCompare();
      useHistory.getState().toggle();
    },
  },
  {
    id: "a11y",
    title: "Check accessibility…",
    needsDoc: true,
    run: () => {
      const a = useA11y.getState();
      if (a.open && a.view === "check") a.setOpen(false);
      else openA11y("check");
    },
  },
  { id: "a11y-order", title: "Reading order tool…", needsDoc: true, run: () => openA11y("order") },
  { id: "a11y-tags", title: "Tags (tag tree)…", needsDoc: true, run: () => openA11y("tags") },
  { id: "a11y-matterhorn", title: "Matterhorn results…", needsDoc: true, run: () => openA11y("matterhorn") },
  {
    id: "preflight",
    title: "Preflight (PDF/A, PDF/UA, PDF/X)…",
    needsDoc: true,
    run: () => (usePreflight.getState().open ? usePreflight.getState().setOpen(false) : openPreflight()),
  },
  { id: "action-wizard", title: "Action Wizard: run steps on many files…", run: () => void useBatch.getState().show() },
  {
    id: "output-preview",
    title: "Output Preview (plates, ink coverage)",
    needsDoc: true,
    run: () => (usePrepress.getState().open ? usePrepress.getState().setOpen(false) : openOutputPreview()),
  },
  { id: "convert-colors", title: "Convert Colors to CMYK…", needsDoc: true, run: openConvertColors },
  { id: "printer-marks", title: "Add printer's marks…", needsDoc: true, run: openPrinterMarks },
  { id: "page-boxes", title: "Set page boxes (trim, bleed)…", needsDoc: true, run: openPageBoxes },
  { id: "redact", title: "Redact", needsDoc: true, run: () => useRedact.getState().setOpen(!useRedact.getState().open) },
  { id: "comments", title: "Comments", keys: ["Ctrl+Alt+M"], needsDoc: true, run: () => useAnnot.getState().setOpen(!useAnnot.getState().open) },
  { id: "comments-export", title: "Export comments (XFDF, FDF)…", needsDoc: true, run: withDoc((d) => void useExchange.getState().exportComments(d.id)) },
  { id: "comments-import", title: "Import comments (XFDF, FDF)…", needsDoc: true, run: withDoc((d) => void useExchange.getState().importComments(d.id)) },
  { id: "forms-export", title: "Forms: export form data (FDF, XFDF, JSON, XML, CSV, tab text)…", needsDoc: true, run: withDoc((d) => void useExchange.getState().exportForm(d.id)) },
  { id: "forms-import", title: "Forms: import form data (FDF, XFDF, JSON, XML, CSV, tab text)…", needsDoc: true, run: withDoc((d) => void useExchange.getState().importForm(d.id)) },
  { id: "measure", title: "Measure", needsDoc: true, run: () => useMeasure.getState().setOpen(!useMeasure.getState().open) },
  { id: "forms", title: "Forms", keys: ["Ctrl+Alt+F"], needsDoc: true, run: () => useForms.getState().setOpen(!useForms.getState().open) },
  {
    id: "forms-prepare",
    title: "Forms: prepare a form",
    needsDoc: true,
    run: () => useForms.getState().setAuthoring(!useForms.getState().authoring),
  },
  {
    id: "forms-clear",
    title: "Forms: clear the form",
    needsDoc: true,
    run: withDoc((d) => void useForms.getState().clear(d.id)),
  },
  ...(
    [
      ["v", "select", "Select"], ["h", "highlight", "Highlight"], ["u", "underline", "Underline"], ["s", "strikeOut", "Strikethrough"],
      ["n", "note", "Note"], ["t", "freeText", "Text box"], ["p", "pen", "Pen"], ["r", "rectangle", "Rectangle"],
      ["o", "ellipse", "Ellipse"], ["l", "line", "Line"], ["a", "arrow", "Arrow"], ["m", "stamp", "Stamp"],
    ] as const
  ).map(([key, tool, name]) => ({
    id: `comment-tool-${tool}`,
    title: `Comments: ${name} tool`,
    keys: [key.toUpperCase()],
    needsDoc: true,
    notInText: true,
    run: () => {
      const a = useAnnot.getState();
      if (a.open) a.setTool(tool);
    },
  })),
  {
    id: "comment-delete",
    title: "Comments: delete selected (or the selected measurement)",
    keys: ["Delete"],
    needsDoc: true,
    notInText: true,
    run: withDoc((d) => {
      // the Article tool: Delete removes the selected bead, nothing else
      const th = useThreads.getState();
      if (th.tool && th.selected?.doc === d.id) return void th.removeBead(d.id, th.selected.thread, th.selected.bead);
      const f = useForms.getState();
      const fields = f.open && f.authoring ? f.get(d.id).picked : [];
      if (fields.length > 0) return void f.remove(d.id, fields);
      const m = useMeasure.getState();
      const measured = m.open ? m.get(d.id).selected : null;
      if (measured) return void m.remove(d.id, measured);
      const a = useAnnot.getState();
      const sel = a.open ? a.get(d.id).selected : null;
      if (sel) void a.remove(d.id, [sel]);
    }),
  },
  {
    id: "history-compare",
    title: "Compare with\u2026",
    needsDoc: true,
    run: withDoc((d) => {
      const h = useHistory.getState();
      const vs = h.docs[d.id]?.versions ?? [];
      // the selected version, else the one before the newest; against the file as it is now
      const a = h.selected[d.id] ?? (vs[1] ?? vs[0])?.id;
      if (!a) return st().setUi({ error: "This document has no earlier version to compare with yet." });
      h.openCompare({ doc: d.id, a: { kind: "version", id: a }, b: { kind: "current" } });
    }),
  },
  {
    id: "compare-files",
    title: "Compare files\u2026",
    run: () => {
      const s = st();
      const d = s.active != null ? s.docs[s.active] : null;
      void openCompareSetup(d ? { id: d.id, name: d.name } : undefined);
    },
  },
  { id: "palette", title: "Command palette", keys: ["Ctrl+K"], run: () => st().setUi({ paletteOpen: true }) },
  { id: "ai-toggle", title: "AI Assistant: show or hide", keys: ["Ctrl+Shift+A"], needsDoc: true, run: () => useAi.getState().toggle() },
  { id: "ai-layout-cycle", title: "Assistant: next layout", keys: ["Ctrl+Shift+L"], needsDoc: true, run: () => useAi.getState().cycleMode() },
  ...MODES.map((m) => ({
    id: `ai-layout-${m}`,
    title: `Assistant: ${MODE_NAMES[m].toLowerCase()} layout`,
    needsDoc: true,
    run: () => useAi.getState().setMode(m),
  })),
  {
    id: "ai-summarize",
    title: "AI Assistant: summarize this document",
    needsDoc: true,
    run: withDoc((d) => askAi(d.id, { kind: "summarizeDocument" })),
  },
  {
    id: "ai-summarize-page",
    title: "AI Assistant: summarize this page",
    needsDoc: true,
    run: withDoc((d) => askAi(d.id, { kind: "summarizePage", page: d.currentPage })),
  },
  ...(["explain", "rewrite", "summarize"] as const).map((action) => ({
    id: `ai-${action}-selection`,
    title: `AI Assistant: ${action} selected text`,
    needsDoc: true,
    run: withDoc((d) => {
      const sel = readViewerSelection() ?? useAi.getState().selection;
      if (sel) askAi(d.id, { kind: "selection", action, text: sel.text, page: sel.page });
    }),
  })),
  { id: "ai-clear", title: "AI Assistant: clear chat", needsDoc: true, run: withDoc((d) => useAi.getState().clear(d.id)) },
];

function askAi(doc: number, task: Task) {
  const ai = useAi.getState();
  ai.setOpen(true);
  ai.ask(doc, task);
}

/** "Ctrl+Shift+Tab" style name of a key event; shift is only part of it for letters and named keys. */
export function comboOf(e: KeyboardEvent): string {
  const named = e.key.length > 1 || /^[a-z]$/i.test(e.key);
  const key = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  return [e.ctrlKey || e.metaKey ? "Ctrl" : "", e.altKey ? "Alt" : "", e.shiftKey && named ? "Shift" : "", key]
    .filter(Boolean)
    .join("+");
}

const byCombo = new Map<string, Command>();
for (const c of commands) for (const k of c.keys ?? []) byCombo.set(k.toUpperCase(), c);

export const commandFor = (e: KeyboardEvent): Command | undefined => byCombo.get(comboOf(e).toUpperCase());

export const prettyKeys = (k: string) => k.replace("ArrowDown", "↓").replace("ArrowUp", "↑");
