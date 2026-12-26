import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { trackReadingPosition } from "./recents";
import { useA11y } from "./lib/a11y";
import { usePreflight } from "./lib/preflight";
import { useAi } from "./lib/aiStore";
import { useBar } from "./components/assistant/barView";
import { useAnnot } from "./lib/annot";
import { useForms } from "./lib/forms";
import { useFind } from "./lib/findStore";
import { useSearch } from "./lib/searchStore";
import { useHistory } from "./lib/historyStore";
import * as api from "./lib/api";
import { useBatch } from "./lib/batchStore";
import { useCombine } from "./lib/combineStore";
import { useNav } from "./lib/nav";
import { useConvert } from "./lib/convertStore";
import * as edits from "./lib/edit";
import { useMarks } from "./lib/marksStore";
import { useSheets } from "./lib/organizePlus";
import { usePrint } from "./lib/printStore";
import { useProtect } from "./lib/protectStore";
import { useImageEdit } from "./lib/imageEdit";
import { useTextEdit } from "./lib/textEdit";
import { useToolPrefs } from "./lib/toolPrefs";
import { useTools } from "./lib/toolsStore";
import { redactApi, useRedact } from "./lib/redact";
import { useSign } from "./lib/sign";
import { useConnect } from "./lib/connect";
import { useStore } from "./store";
import "./styles.css";

// Handle for automated checks (benchmarks, screenshots); harmless in normal use.
(window as unknown as { __inkwell: unknown }).__inkwell = { useStore, useAi, useBar, useHistory, useTools, useConvert, useRedact, redactApi, useAnnot, useForms, useFind, useSearch, usePrint, useProtect, useMarks, useTextEdit, useA11y, usePreflight, useCombine, useBatch, useSheets, useToolPrefs, edits, api, useNav, useImageEdit, useSign, useConnect };
trackReadingPosition(useStore);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ErrorBoundary name="Inkwell">
      <App />
    </ErrorBoundary>
  </React.StrictMode>,
);
