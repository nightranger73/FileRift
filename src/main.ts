import { invoke } from "@tauri-apps/api/core";
import "./styles.css";

type PaneId = "left" | "right";
type SortField = "name" | "extension" | "size" | "modified";
type SortOrder = "asc" | "desc";

interface FileEntry {
  name: string;
  path: string;
  isDir: boolean;
  isParent: boolean;
  isSymlink: boolean;
  isHidden: boolean;
  size: number;
  modifiedIso: string | null;
  extension: string | null;
  kind: string;
}

interface DirectoryListing {
  path: string;
  parent: string | null;
  entries: FileEntry[];
  totalDirs: number;
  totalFiles: number;
  totalBytes: number;
}

interface PaneState {
  path: string;
  listing: DirectoryListing | null;
  cursor: number;
  sortField: SortField;
  sortOrder: SortOrder;
}

const state: {
  active: PaneId;
  showHidden: boolean;
  quickView: boolean;
  panes: Record<PaneId, PaneState>;
} = {
  active: "left",
  showHidden: false,
  quickView: false,
  panes: {
    left: { path: "", listing: null, cursor: 0, sortField: "name", sortOrder: "asc" },
    right: { path: "", listing: null, cursor: 0, sortField: "name", sortOrder: "asc" },
  },
};

function oppositePane(id: PaneId): PaneId {
  return id === "left" ? "right" : "left";
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx++;
  }
  return `${value.toFixed(1)} ${units[idx]}`;
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

async function loadPane(id: PaneId, path: string): Promise<void> {
  const pane = state.panes[id];
  try {
    const listing = await invoke<DirectoryListing>("list_dir", {
      path,
      showHidden: state.showHidden,
      sortField: pane.sortField,
      sortOrder: pane.sortOrder,
    });
    pane.path = listing.path;
    pane.listing = listing;
    pane.cursor = Math.min(pane.cursor, Math.max(0, listing.entries.length - 1));
    renderAll();
  } catch (err) {
    const statusEl = document.getElementById(`status-${id}`);
    if (statusEl) statusEl.textContent = `Error: ${String(err)}`;
  }
}

function renderPane(id: PaneId): void {
  const paneEl = document.getElementById(`pane-${id}`)!;
  const pathInput = document.getElementById(`path-${id}`) as HTMLInputElement;
  const bodyEl = document.getElementById(`body-${id}`)!;
  const statusEl = document.getElementById(`status-${id}`)!;

  paneEl.classList.toggle("active", state.active === id);

  if (state.quickView && id === oppositePane(state.active)) {
    const activePane = state.panes[state.active];
    const selected = activePane.listing?.entries[activePane.cursor];
    pathInput.value = selected ? `Quick Preview: ${selected.path}` : "Quick Preview";
    bodyEl.innerHTML = selected
      ? `<div class="quickview-box">
           <h3>${escapeHtml(selected.name)}</h3>
           <div class="quickview-meta">Kind: ${escapeHtml(selected.kind)} | Size: ${
             selected.isDir ? "<DIR>" : formatBytes(selected.size)
           }</div>
           <p>Native Quick Preview renderer (TXT, MD, HTML, PDF, Images, Video, Office/OpenDocument) will plug in here in Milestone 4–5.</p>
         </div>`
      : `<div class="quickview-box"><p>No item selected.</p></div>`;
    statusEl.textContent = "Quick Preview Mode (Ctrl+Q to close)";
    return;
  }

  const pane = state.panes[id];
  pathInput.value = pane.path;
  const listing = pane.listing;
  if (!listing) {
    bodyEl.innerHTML = "";
    statusEl.textContent = "Loading...";
    return;
  }

  const arrow = pane.sortOrder === "asc" ? " ▲" : " ▼";
  const th = (field: SortField, label: string, cls: string) =>
    `<th class="${cls}" data-sort="${field}">${label}${pane.sortField === field ? arrow : ""}</th>`;

  const rows = listing.entries
    .map((entry, idx) => {
      const isCursor = idx === pane.cursor;
      const prefix = entry.isDir ? "[DIR] " : "";
      const sizeText = entry.isDir ? "<DIR>" : formatBytes(entry.size);
      return `<tr class="${isCursor ? "cursor" : ""}" data-index="${idx}">
        <td class="col-name kind-${escapeHtml(entry.kind)}">${escapeHtml(prefix + entry.name)}</td>
        <td class="col-ext">${escapeHtml(entry.extension ?? "")}</td>
        <td class="col-size">${escapeHtml(sizeText)}</td>
        <td class="col-date">${escapeHtml(entry.modifiedIso ?? "")}</td>
      </tr>`;
    })
    .join("");

  bodyEl.innerHTML = `<table class="file-table">
    <thead>
      <tr>
        ${th("name", "Name", "col-name")}
        ${th("extension", "Ext", "col-ext")}
        ${th("size", "Size", "col-size")}
        ${th("modified", "Modified", "col-date")}
      </tr>
    </thead>
    <tbody>${rows}</tbody>
  </table>`;

  bodyEl.querySelectorAll("th[data-sort]").forEach((el) => {
    el.addEventListener("click", () => {
      const field = el.getAttribute("data-sort") as SortField;
      if (pane.sortField === field) {
        pane.sortOrder = pane.sortOrder === "asc" ? "desc" : "asc";
      } else {
        pane.sortField = field;
        pane.sortOrder = "asc";
      }
      void loadPane(id, pane.path);
    });
  });

  bodyEl.querySelectorAll("tbody tr").forEach((row) => {
    row.addEventListener("click", () => {
      state.active = id;
      pane.cursor = Number(row.getAttribute("data-index"));
      renderAll();
    });
    row.addEventListener("dblclick", () => {
      state.active = id;
      pane.cursor = Number(row.getAttribute("data-index"));
      void activateCursorEntry(id);
    });
  });

  statusEl.textContent = `${listing.totalDirs} dirs, ${listing.totalFiles} files (${formatBytes(
    listing.totalBytes,
  )})`;
}

function renderAll(): void {
  renderPane("left");
  renderPane("right");
  const hiddenBtn = document.getElementById("btn-hidden");
  if (hiddenBtn) {
    hiddenBtn.textContent = `Hidden: ${state.showHidden ? "On" : "Off"}`;
    hiddenBtn.classList.toggle("active-toggle", state.showHidden);
  }
  const qvBtn = document.getElementById("btn-quickview");
  if (qvBtn) {
    qvBtn.classList.toggle("active-toggle", state.quickView);
  }
}

async function activateCursorEntry(id: PaneId): Promise<void> {
  const pane = state.panes[id];
  const entry = pane.listing?.entries[pane.cursor];
  if (!entry) return;
  if (entry.isDir) {
    pane.cursor = 0;
    await loadPane(id, entry.path);
  }
}

function bindEvents(): void {
  (["left", "right"] as PaneId[]).forEach((id) => {
    const input = document.getElementById(`path-${id}`) as HTMLInputElement;
    input.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        state.active = id;
        void loadPane(id, input.value.trim());
        input.blur();
      }
    });
    input.addEventListener("focus", () => {
      state.active = id;
      renderAll();
    });
  });

  document.getElementById("btn-refresh")?.addEventListener("click", () => {
    void loadPane(state.active, state.panes[state.active].path);
  });

  document.getElementById("btn-hidden")?.addEventListener("click", () => {
    state.showHidden = !state.showHidden;
    void loadPane("left", state.panes.left.path);
    void loadPane("right", state.panes.right.path);
  });

  document.getElementById("btn-swap")?.addEventListener("click", () => {
    const leftPath = state.panes.left.path;
    const rightPath = state.panes.right.path;
    void loadPane("left", rightPath);
    void loadPane("right", leftPath);
  });

  document.getElementById("btn-quickview")?.addEventListener("click", () => {
    state.quickView = !state.quickView;
    renderAll();
  });

  window.addEventListener("keydown", (ev) => {
    if (document.activeElement?.tagName === "INPUT") return;

    const pane = state.panes[state.active];
    const count = pane.listing?.entries.length ?? 0;

    if (ev.key === "Tab") {
      ev.preventDefault();
      state.active = oppositePane(state.active);
      renderAll();
    } else if (ev.key === "ArrowDown" && count > 0) {
      ev.preventDefault();
      pane.cursor = Math.min(count - 1, pane.cursor + 1);
      renderAll();
    } else if (ev.key === "ArrowUp" && count > 0) {
      ev.preventDefault();
      pane.cursor = Math.max(0, pane.cursor - 1);
      renderAll();
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      void activateCursorEntry(state.active);
    } else if (ev.key === "Backspace" && pane.listing?.parent) {
      ev.preventDefault();
      pane.cursor = 0;
      void loadPane(state.active, pane.listing.parent);
    } else if (ev.ctrlKey && ev.key.toLowerCase() === "q") {
      ev.preventDefault();
      state.quickView = !state.quickView;
      renderAll();
    } else if (ev.ctrlKey && ev.key.toLowerCase() === "h") {
      ev.preventDefault();
      state.showHidden = !state.showHidden;
      void loadPane("left", state.panes.left.path);
      void loadPane("right", state.panes.right.path);
    } else if (ev.ctrlKey && ev.key.toLowerCase() === "r") {
      ev.preventDefault();
      void loadPane(state.active, pane.path);
    } else if (ev.ctrlKey && ev.key.toLowerCase() === "u") {
      ev.preventDefault();
      const leftPath = state.panes.left.path;
      const rightPath = state.panes.right.path;
      void loadPane("left", rightPath);
      void loadPane("right", leftPath);
    }
  });
}

async function init(): Promise<void> {
  bindEvents();
  const startDir = await invoke<string>("get_start_dir");
  await Promise.all([loadPane("left", startDir), loadPane("right", startDir)]);
}

void init();
