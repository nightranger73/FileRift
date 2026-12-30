import { invoke } from "@tauri-apps/api/core";
import { getFileIcon, toolbarIcons } from "./icons";
import "./styles.css";

type PaneId = "left" | "right";
type SortField = "name" | "extension" | "size" | "modified";
type SortOrder = "asc" | "desc";
type ThemeMode = "system" | "light" | "dark";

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

interface MountPoint {
  label: string;
  path: string;
}

interface OpSummary {
  processed: number;
  bytes: number;
}

interface PaneState {
  path: string;
  listing: DirectoryListing | null;
  cursor: number;
  selected: Set<string>;
  sortField: SortField;
  sortOrder: SortOrder;
}

const state: {
  active: PaneId;
  showHidden: boolean;
  quickView: boolean;
  theme: ThemeMode;
  mounts: MountPoint[];
  modalOpen: boolean;
  panes: Record<PaneId, PaneState>;
} = {
  active: "left",
  showHidden: false,
  quickView: false,
  theme: "system",
  mounts: [],
  modalOpen: false,
  panes: {
    left: {
      path: "",
      listing: null,
      cursor: 0,
      selected: new Set(),
      sortField: "name",
      sortOrder: "asc",
    },
    right: {
      path: "",
      listing: null,
      cursor: 0,
      selected: new Set(),
      sortField: "name",
      sortOrder: "asc",
    },
  },
};

let toastTimer: number | null = null;
let modalConfirmHandler: (() => void | Promise<void>) | null = null;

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

function showToast(message: string, isError = false): void {
  const el = document.getElementById("toast");
  if (!el) return;
  el.textContent = message;
  el.classList.toggle("error", isError);
  el.classList.remove("hidden");
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    el.classList.add("hidden");
  }, 3200);
}

function openModal(options: {
  title: string;
  bodyHtml: string;
  confirmLabel: string;
  danger?: boolean;
  onConfirm: () => void | Promise<void>;
}): void {
  const backdrop = document.getElementById("modal-backdrop")!;
  const titleEl = document.getElementById("modal-title")!;
  const bodyEl = document.getElementById("modal-body")!;
  const confirmBtn = document.getElementById("modal-confirm") as HTMLButtonElement;

  titleEl.textContent = options.title;
  bodyEl.innerHTML = options.bodyHtml;
  confirmBtn.textContent = options.confirmLabel;
  confirmBtn.className = options.danger ? "danger" : "primary";

  modalConfirmHandler = options.onConfirm;
  state.modalOpen = true;
  backdrop.classList.remove("hidden");

  const input = bodyEl.querySelector<HTMLInputElement>("input.modal-input");
  if (input) {
    input.focus();
    input.select();
  }
}

function closeModal(): void {
  const backdrop = document.getElementById("modal-backdrop")!;
  backdrop.classList.add("hidden");
  state.modalOpen = false;
  modalConfirmHandler = null;
}

function getTargetEntries(id: PaneId): FileEntry[] {
  const pane = state.panes[id];
  const entries = pane.listing?.entries ?? [];
  if (pane.selected.size > 0) {
    return entries.filter((e) => !e.isParent && pane.selected.has(e.path));
  }
  const current = entries[pane.cursor];
  if (current && !current.isParent) {
    return [current];
  }
  return [];
}

async function loadPane(id: PaneId, path: string, keepSelection = false): Promise<void> {
  const pane = state.panes[id];
  try {
    const listing = await invoke<DirectoryListing>("list_dir", {
      path,
      showHidden: state.showHidden,
      sortField: pane.sortField,
      sortOrder: pane.sortOrder,
    });
    const pathChanged = pane.path !== listing.path;
    pane.path = listing.path;
    pane.listing = listing;
    if (pathChanged || !keepSelection) {
      pane.selected.clear();
    } else {
      const existing = new Set(listing.entries.map((e) => e.path));
      for (const p of pane.selected) {
        if (!existing.has(p)) pane.selected.delete(p);
      }
    }
    pane.cursor = Math.min(pane.cursor, Math.max(0, listing.entries.length - 1));
    renderAll();
  } catch (err) {
    showToast(String(err), true);
  }
}

async function refreshBothPanes(): Promise<void> {
  await Promise.all([
    loadPane("left", state.panes.left.path, true),
    loadPane("right", state.panes.right.path, true),
  ]);
}

function applyTheme(mode: ThemeMode): void {
  state.theme = mode;
  const root = document.documentElement;
  if (mode === "system") {
    root.removeAttribute("data-theme");
  } else {
    root.setAttribute("data-theme", mode);
  }
  try {
    localStorage.setItem("filerift-theme", mode);
  } catch {
    // ignore storage errors
  }
  renderThemeButton();
}

function renderThemeButton(): void {
  const btn = document.getElementById("btn-theme");
  if (!btn) return;
  if (state.theme === "light") {
    btn.innerHTML = `${toolbarIcons.sun}<span>Light</span>`;
  } else if (state.theme === "dark") {
    btn.innerHTML = `${toolbarIcons.moon}<span>Dark</span>`;
  } else {
    btn.innerHTML = `${toolbarIcons.themeAuto}<span>System</span>`;
  }
}

function renderStaticIcons(): void {
  document.getElementById("btn-refresh")!.innerHTML = `${toolbarIcons.refresh}<span>Refresh</span>`;
  document.getElementById("btn-swap")!.innerHTML = `${toolbarIcons.swap}<span>Swap</span>`;
  document.getElementById("btn-mkdir")!.innerHTML = `${toolbarIcons.folderPlus}<span>MkDir</span>`;
  document.getElementById("btn-quickview")!.innerHTML = `${toolbarIcons.quickview}<span>Quick View</span>`;

  document.getElementById("fn-view")!.innerHTML = `${toolbarIcons.view}<kbd>F3</kbd><span>View</span>`;
  document.getElementById("fn-edit")!.innerHTML = `${toolbarIcons.edit}<kbd>F4</kbd><span>Edit</span>`;
  document.getElementById("fn-copy")!.innerHTML = `${toolbarIcons.copy}<kbd>F5</kbd><span>Copy</span>`;
  document.getElementById("fn-move")!.innerHTML = `${toolbarIcons.move}<kbd>F6</kbd><span>Move</span>`;
  document.getElementById("fn-mkdir")!.innerHTML = `${toolbarIcons.folderPlus}<kbd>F7</kbd><span>MkDir</span>`;
  document.getElementById("fn-delete")!.innerHTML = `${toolbarIcons.trash}<kbd>F8</kbd><span>Delete</span>`;
  document.getElementById("fn-quickview")!.innerHTML = `${toolbarIcons.quickview}<kbd>Ctrl+Q</kbd><span>QuickView</span>`;
}

function renderMountBar(id: PaneId): void {
  const mountBar = document.getElementById(`mounts-${id}`)!;
  const currentPath = state.panes[id].path;
  mountBar.innerHTML = state.mounts
    .map((m) => {
      const icon = m.label === "Home" ? toolbarIcons.home : toolbarIcons.drive;
      const isCurrent =
        currentPath === m.path ||
        (m.path !== "/" && currentPath.startsWith(`${m.path}/`));
      return `<button class="mount-pill ${isCurrent ? "current" : ""}" data-mount="${escapeHtml(
        m.path,
      )}" title="${escapeHtml(m.path)}">${icon}<span>${escapeHtml(m.label)}</span></button>`;
    })
    .join("");

  mountBar.querySelectorAll<HTMLButtonElement>(".mount-pill").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.active = id;
      const target = btn.getAttribute("data-mount");
      if (target) {
        state.panes[id].cursor = 0;
        void loadPane(id, target);
      }
    });
  });
}

function renderPane(id: PaneId): void {
  const paneEl = document.getElementById(`pane-${id}`)!;
  const pathInput = document.getElementById(`path-${id}`) as HTMLInputElement;
  const bodyEl = document.getElementById(`body-${id}`)!;
  const statusEl = document.getElementById(`status-${id}`)!;

  paneEl.classList.toggle("active", state.active === id);
  renderMountBar(id);

  if (state.quickView && id === oppositePane(state.active)) {
    const activePane = state.panes[state.active];
    const selected = activePane.listing?.entries[activePane.cursor];
    pathInput.value = selected ? `Quick Preview: ${selected.path}` : "Quick Preview";
    bodyEl.innerHTML = selected
      ? `<div class="quickview-box">
           <h3>${getFileIcon(selected.kind, selected.isParent, selected.isSymlink)}<span>${escapeHtml(
             selected.name,
           )}</span></h3>
           <div class="quickview-meta">Kind: ${escapeHtml(selected.kind)} | Size: ${
             selected.isDir ? "<DIR>" : formatBytes(selected.size)
           }</div>
           <p>Native Quick Preview renderer (TXT, MD, HTML, PDF, Images, Video, Office/OpenDocument) will plug in here in Milestone 4–5.</p>
         </div>`
      : `<div class="quickview-box"><p>No item selected.</p></div>`;
    statusEl.innerHTML = "<span>Quick Preview Mode (Ctrl+Q to close)</span>";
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
      const isSelected = pane.selected.has(entry.path);
      const classes = [isCursor ? "cursor" : "", isSelected ? "selected" : ""]
        .filter(Boolean)
        .join(" ");
      const icon = getFileIcon(entry.kind, entry.isParent, entry.isSymlink);
      const sizeText = entry.isDir ? "<DIR>" : formatBytes(entry.size);
      return `<tr class="${classes}" data-index="${idx}">
        <td class="col-name kind-${escapeHtml(entry.kind)}">
          <div class="name-cell">${icon}<span class="name-text">${escapeHtml(entry.name)}</span></div>
        </td>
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
      void loadPane(id, pane.path, true);
    });
  });

  bodyEl.querySelectorAll("tbody tr").forEach((row) => {
    row.addEventListener("click", (ev) => {
      state.active = id;
      const idx = Number(row.getAttribute("data-index"));
      pane.cursor = idx;
      if ((ev as MouseEvent).ctrlKey) {
        const entry = listing.entries[idx];
        if (entry && !entry.isParent) {
          if (pane.selected.has(entry.path)) pane.selected.delete(entry.path);
          else pane.selected.add(entry.path);
        }
      }
      renderAll();
    });
    row.addEventListener("dblclick", () => {
      state.active = id;
      pane.cursor = Number(row.getAttribute("data-index"));
      void activateCursorEntry(id);
    });
  });

  const cursorRow = bodyEl.querySelector<HTMLTableRowElement>("tbody tr.cursor");
  cursorRow?.scrollIntoView({ block: "nearest" });

  let selectedBytes = 0;
  for (const e of listing.entries) {
    if (pane.selected.has(e.path)) selectedBytes += e.size;
  }
  const selectedHtml =
    pane.selected.size > 0
      ? `<span class="selected-info">${pane.selected.size} selected (${formatBytes(
          selectedBytes,
        )})</span>`
      : "";

  statusEl.innerHTML = `<span>${listing.totalDirs} dirs, ${listing.totalFiles} files (${formatBytes(
    listing.totalBytes,
  )})</span>${selectedHtml}`;
}

function renderAll(): void {
  renderPane("left");
  renderPane("right");
  const hiddenBtn = document.getElementById("btn-hidden");
  if (hiddenBtn) {
    const icon = state.showHidden ? toolbarIcons.eye : toolbarIcons.eyeOff;
    hiddenBtn.innerHTML = `${icon}<span>Hidden: ${state.showHidden ? "On" : "Off"}</span>`;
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

function promptCopy(): void {
  const targets = getTargetEntries(state.active);
  if (targets.length === 0) {
    showToast("No items selected to copy.", true);
    return;
  }
  const destDir = state.panes[oppositePane(state.active)].path;
  openModal({
    title: `Copy ${targets.length} item(s)`,
    bodyHtml: `
      <p>Copy to opposite pane:</p>
      <input id="modal-dest" class="modal-input" type="text" value="${escapeHtml(destDir)}" />
      <label class="modal-checkbox">
        <input id="modal-overwrite" type="checkbox" />
        <span>Overwrite existing files</span>
      </label>
    `,
    confirmLabel: "Copy",
    onConfirm: async () => {
      const dest = (document.getElementById("modal-dest") as HTMLInputElement).value.trim();
      const overwrite = (document.getElementById("modal-overwrite") as HTMLInputElement).checked;
      closeModal();
      try {
        const res = await invoke<OpSummary>("copy_items", {
          sources: targets.map((t) => t.path),
          destDir: dest,
          overwrite,
        });
        state.panes[state.active].selected.clear();
        await refreshBothPanes();
        showToast(`Copied ${res.processed} item(s) (${formatBytes(res.bytes)})`);
      } catch (err) {
        showToast(String(err), true);
      }
    },
  });
}

function promptMove(): void {
  const targets = getTargetEntries(state.active);
  if (targets.length === 0) {
    showToast("No items selected to move.", true);
    return;
  }
  const destDir = state.panes[oppositePane(state.active)].path;
  openModal({
    title: `Move ${targets.length} item(s)`,
    bodyHtml: `
      <p>Move to opposite pane:</p>
      <input id="modal-dest" class="modal-input" type="text" value="${escapeHtml(destDir)}" />
      <label class="modal-checkbox">
        <input id="modal-overwrite" type="checkbox" />
        <span>Overwrite existing files</span>
      </label>
    `,
    confirmLabel: "Move",
    onConfirm: async () => {
      const dest = (document.getElementById("modal-dest") as HTMLInputElement).value.trim();
      const overwrite = (document.getElementById("modal-overwrite") as HTMLInputElement).checked;
      closeModal();
      try {
        const res = await invoke<OpSummary>("move_items", {
          sources: targets.map((t) => t.path),
          destDir: dest,
          overwrite,
        });
        state.panes[state.active].selected.clear();
        await refreshBothPanes();
        showToast(`Moved ${res.processed} item(s)`);
      } catch (err) {
        showToast(String(err), true);
      }
    },
  });
}

function promptRename(): void {
  const pane = state.panes[state.active];
  const entry = pane.listing?.entries[pane.cursor];
  if (!entry || entry.isParent) {
    showToast("Select a file or folder to rename.", true);
    return;
  }
  openModal({
    title: "Rename",
    bodyHtml: `
      <p>New name for <strong>${escapeHtml(entry.name)}</strong>:</p>
      <input id="modal-rename" class="modal-input" type="text" value="${escapeHtml(entry.name)}" />
    `,
    confirmLabel: "Rename",
    onConfirm: async () => {
      const newName = (document.getElementById("modal-rename") as HTMLInputElement).value.trim();
      closeModal();
      if (!newName || newName === entry.name) return;
      try {
        await invoke<string>("rename_item", { source: entry.path, newName });
        await refreshBothPanes();
        showToast(`Renamed to ${newName}`);
      } catch (err) {
        showToast(String(err), true);
      }
    },
  });
}

function promptMkDir(): void {
  const parent = state.panes[state.active].path;
  openModal({
    title: "Create Directory (F7)",
    bodyHtml: `
      <p>Create folder inside <code>${escapeHtml(parent)}</code>:</p>
      <input id="modal-mkdir" class="modal-input" type="text" placeholder="new-folder" />
    `,
    confirmLabel: "Create",
    onConfirm: async () => {
      const name = (document.getElementById("modal-mkdir") as HTMLInputElement).value.trim();
      closeModal();
      if (!name) return;
      try {
        await invoke<string>("create_dir", { parent, name });
        await refreshBothPanes();
        showToast(`Created directory "${name}"`);
      } catch (err) {
        showToast(String(err), true);
      }
    },
  });
}

function promptDelete(): void {
  const targets = getTargetEntries(state.active);
  if (targets.length === 0) {
    showToast("No items selected to delete.", true);
    return;
  }
  const listHtml = targets
    .slice(0, 12)
    .map((t) => `<div>${escapeHtml(t.name)}</div>`)
    .join("");
  const extra = targets.length > 12 ? `<div>...and ${targets.length - 12} more</div>` : "";
  openModal({
    title: `Delete ${targets.length} item(s)?`,
    bodyHtml: `
      <p>Permanently delete the following item(s):</p>
      <div class="modal-list">${listHtml}${extra}</div>
    `,
    confirmLabel: "Delete",
    danger: true,
    onConfirm: async () => {
      closeModal();
      try {
        const res = await invoke<OpSummary>("delete_items", {
          paths: targets.map((t) => t.path),
        });
        state.panes[state.active].selected.clear();
        await refreshBothPanes();
        showToast(`Deleted ${res.processed} item(s)`);
      } catch (err) {
        showToast(String(err), true);
      }
    },
  });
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
    void loadPane(state.active, state.panes[state.active].path, true);
  });
  document.getElementById("btn-hidden")?.addEventListener("click", () => {
    state.showHidden = !state.showHidden;
    void refreshBothPanes();
  });
  document.getElementById("btn-swap")?.addEventListener("click", () => {
    const leftPath = state.panes.left.path;
    const rightPath = state.panes.right.path;
    void loadPane("left", rightPath);
    void loadPane("right", leftPath);
  });
  document.getElementById("btn-mkdir")?.addEventListener("click", promptMkDir);
  document.getElementById("btn-quickview")?.addEventListener("click", () => {
    state.quickView = !state.quickView;
    renderAll();
  });
  document.getElementById("btn-theme")?.addEventListener("click", () => {
    const next: ThemeMode =
      state.theme === "system" ? "light" : state.theme === "light" ? "dark" : "system";
    applyTheme(next);
  });

  document.getElementById("fn-copy")?.addEventListener("click", promptCopy);
  document.getElementById("fn-move")?.addEventListener("click", promptMove);
  document.getElementById("fn-mkdir")?.addEventListener("click", promptMkDir);
  document.getElementById("fn-delete")?.addEventListener("click", promptDelete);
  document.getElementById("fn-quickview")?.addEventListener("click", () => {
    state.quickView = !state.quickView;
    renderAll();
  });
  document.getElementById("fn-view")?.addEventListener("click", () => {
    showToast("F3 Native Viewer arrives in Milestone 4.");
  });
  document.getElementById("fn-edit")?.addEventListener("click", () => {
    showToast("F4 Editor arrives in Milestone 6.");
  });

  document.getElementById("modal-cancel")?.addEventListener("click", closeModal);
  document.getElementById("modal-confirm")?.addEventListener("click", () => {
    void modalConfirmHandler?.();
  });
  document.getElementById("modal-backdrop")?.addEventListener("click", (ev) => {
    if (ev.target === ev.currentTarget) closeModal();
  });

  window.addEventListener("keydown", (ev) => {
    if (state.modalOpen) {
      if (ev.key === "Escape") {
        ev.preventDefault();
        closeModal();
      } else if (ev.key === "Enter") {
        ev.preventDefault();
        void modalConfirmHandler?.();
      }
      return;
    }

    if (document.activeElement?.tagName === "INPUT") return;

    const pane = state.panes[state.active];
    const entries = pane.listing?.entries ?? [];
    const count = entries.length;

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
    } else if ((ev.key === " " || ev.key === "Insert") && count > 0) {
      ev.preventDefault();
      const entry = entries[pane.cursor];
      if (entry && !entry.isParent) {
        if (pane.selected.has(entry.path)) pane.selected.delete(entry.path);
        else pane.selected.add(entry.path);
      }
      pane.cursor = Math.min(count - 1, pane.cursor + 1);
      renderAll();
    } else if (ev.ctrlKey && ev.key.toLowerCase() === "a") {
      ev.preventDefault();
      for (const e of entries) {
        if (!e.isParent) pane.selected.add(e.path);
      }
      renderAll();
    } else if (ev.key === "Escape") {
      pane.selected.clear();
      renderAll();
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      void activateCursorEntry(state.active);
    } else if (ev.key === "Backspace" && pane.listing?.parent) {
      ev.preventDefault();
      pane.cursor = 0;
      void loadPane(state.active, pane.listing.parent);
    } else if (ev.key === "F5") {
      ev.preventDefault();
      promptCopy();
    } else if (ev.key === "F6" && ev.shiftKey) {
      ev.preventDefault();
      promptRename();
    } else if (ev.key === "F6") {
      ev.preventDefault();
      promptMove();
    } else if (ev.key === "F7") {
      ev.preventDefault();
      promptMkDir();
    } else if (ev.key === "F8" || ev.key === "Delete") {
      ev.preventDefault();
      promptDelete();
    } else if (ev.key === "F3") {
      ev.preventDefault();
      showToast("F3 Native Viewer arrives in Milestone 4.");
    } else if (ev.key === "F4") {
      ev.preventDefault();
      showToast("F4 Editor arrives in Milestone 6.");
    } else if (ev.ctrlKey && ev.key.toLowerCase() === "q") {
      ev.preventDefault();
      state.quickView = !state.quickView;
      renderAll();
    } else if (ev.ctrlKey && ev.key.toLowerCase() === "h") {
      ev.preventDefault();
      state.showHidden = !state.showHidden;
      void refreshBothPanes();
    } else if (ev.ctrlKey && ev.key.toLowerCase() === "r") {
      ev.preventDefault();
      void loadPane(state.active, pane.path, true);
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
  const savedTheme = localStorage.getItem("filerift-theme") as ThemeMode | null;
  applyTheme(savedTheme === "light" || savedTheme === "dark" ? savedTheme : "system");
  renderStaticIcons();
  bindEvents();
  const [startDir, mounts] = await Promise.all([
    invoke<string>("get_start_dir"),
    invoke<MountPoint[]>("get_mounts"),
  ]);
  state.mounts = mounts;
  await Promise.all([loadPane("left", startDir), loadPane("right", startDir)]);
}

void init();
