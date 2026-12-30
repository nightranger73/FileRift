// Flat, monochromatic 16x16 SVG icon set (uses currentColor)

const SVG_OPEN =
  '<svg class="icon" viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">';
const SVG_CLOSE = "</svg>";

function wrap(inner: string): string {
  return `${SVG_OPEN}${inner}${SVG_CLOSE}`;
}

export const toolbarIcons = {
  refresh: wrap(
    '<path d="M13.5 8a5.5 5.5 0 1 1-1.4-3.7"/><path d="M13.5 2.5v2.8h-2.8"/>',
  ),
  eye: wrap(
    '<path d="M1.5 8s2.4-4 6.5-4 6.5 4 6.5 4-2.4 4-6.5 4-6.5-4-6.5-4Z"/><circle cx="8" cy="8" r="1.8"/>',
  ),
  eyeOff: wrap(
    '<path d="M2 2l12 12"/><path d="M6.4 4.2A6.6 6.6 0 0 1 8 4c4.1 0 6.5 4 6.5 4a11 11 0 0 1-2.2 2.6"/><path d="M9.7 11.7A6.4 6.4 0 0 1 8 12c-4.1 0-6.5-4-6.5-4a11.3 11.3 0 0 1 2.7-2.9"/>',
  ),
  swap: wrap(
    '<path d="M2.5 5.5h11"/><path d="M10.5 3l3 2.5-3 2.5"/><path d="M13.5 10.5h-11"/><path d="M5.5 8l-3 2.5 3 2.5"/>',
  ),
  quickview: wrap(
    '<rect x="1.8" y="2.5" width="12.4" height="11" rx="1.4"/><path d="M8 2.5v11"/><path d="M10 6h2.2"/><path d="M10 8.5h2.2"/>',
  ),
  drive: wrap(
    '<rect x="2" y="4.5" width="12" height="7" rx="1.4"/><circle cx="11.2" cy="8" r="0.7" fill="currentColor" stroke="none"/><path d="M4.5 8h3.5"/>',
  ),
  home: wrap(
    '<path d="M2.2 7.6 8 2.6l5.8 5"/><path d="M3.8 6.5v6.8h8.4V6.5"/>',
  ),
  folderPlus: wrap(
    '<path d="M1.8 4.2a1.2 1.2 0 0 1 1.2-1.2h3.2l1.4 1.5h5.4a1.2 1.2 0 0 1 1.2 1.2v6.1a1.2 1.2 0 0 1-1.2 1.2H3a1.2 1.2 0 0 1-1.2-1.2V4.2Z"/><path d="M8 6.8v3.6"/><path d="M6.2 8.6h3.6"/>',
  ),
  copy: wrap(
    '<rect x="5.2" y="5.2" width="8.2" height="8.6" rx="1.1"/><path d="M3.6 10.8H3a1.1 1.1 0 0 1-1.1-1.1V3.1A1.1 1.1 0 0 1 3 2h6.6a1.1 1.1 0 0 1 1.1 1.1v.6"/>',
  ),
  move: wrap(
    '<path d="M2.5 8h10.5"/><path d="M9.5 4.5 13 8l-3.5 3.5"/><path d="M2.5 3.5v9"/>',
  ),
  trash: wrap(
    '<path d="M2.8 4.4h10.4"/><path d="M6 4.4V3a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v1.4"/><path d="M4.2 4.4l.6 8.5a1.1 1.1 0 0 0 1.1 1.1h4.2a1.1 1.1 0 0 0 1.1-1.1l.6-8.5"/>',
  ),
  view: wrap(
    '<circle cx="7.2" cy="7.2" r="4.4"/><path d="M10.5 10.5 14 14"/>',
  ),
  edit: wrap(
    '<path d="M10.9 2.5 13.5 5.1 5.6 13H3v-2.6l7.9-7.9Z"/>',
  ),
  sun: wrap(
    '<circle cx="8" cy="8" r="2.8"/><path d="M8 1.8v1.4"/><path d="M8 12.8v1.4"/><path d="M1.8 8h1.4"/><path d="M12.8 8h1.4"/><path d="M3.6 3.6l1 1"/><path d="M11.4 11.4l1 1"/><path d="M12.4 3.6l-1 1"/><path d="M4.6 11.4l-1 1"/>',
  ),
  moon: wrap(
    '<path d="M12.8 9.8A5.2 5.2 0 1 1 6.2 3.2a4.3 4.3 0 0 0 6.6 6.6Z"/>',
  ),
  themeAuto: wrap(
    '<circle cx="8" cy="8" r="5.5"/><path d="M8 2.5v11a5.5 5.5 0 0 0 0-11Z" fill="currentColor" stroke="none"/>',
  ),
};

const fileIcons: Record<string, string> = {
  parent: wrap(
    '<path d="M8 12.5V4"/><path d="M4.5 7.2 8 3.7l3.5 3.5"/><path d="M3 13.2h10"/>',
  ),
  directory: wrap(
    '<path d="M1.8 4.2a1.2 1.2 0 0 1 1.2-1.2h3.2l1.4 1.5h5.4a1.2 1.2 0 0 1 1.2 1.2v6.1a1.2 1.2 0 0 1-1.2 1.2H3a1.2 1.2 0 0 1-1.2-1.2V4.2Z"/>',
  ),
  symlink: wrap(
    '<path d="M6.5 9.5 9.5 6.5"/><path d="M5.2 10.8a2.3 2.3 0 0 1 0-3.3l1.4-1.4"/><path d="M10.8 5.2a2.3 2.3 0 0 1 0 3.3l-1.4 1.4"/>',
  ),
  text: wrap(
    '<path d="M3.2 2h6.4l3.2 3.2V14H3.2V2Z"/><path d="M9.4 2v3.4h3.4"/><path d="M5.4 8h5.2"/><path d="M5.4 10.6h3.8"/>',
  ),
  markdown: wrap(
    '<rect x="1.8" y="3.2" width="12.4" height="9.6" rx="1.2"/><path d="M4.2 10.4V5.8l1.8 2.2 1.8-2.2v4.6"/><path d="M11.3 5.8v4.4"/><path d="M9.8 8.8l1.5 1.5 1.5-1.5"/>',
  ),
  html: wrap(
    '<path d="M5.4 4.5 2.2 8l3.2 3.5"/><path d="M10.6 4.5 13.8 8l-3.2 3.5"/><path d="M9 3.6 7 12.4"/>',
  ),
  pdf: wrap(
    '<path d="M3.2 2h6.4l3.2 3.2V14H3.2V2Z"/><path d="M9.4 2v3.4h3.4"/><path d="M5.3 11.2V7.8h1.5a1.1 1.1 0 1 1 0 2.2H5.3"/><path d="M9.2 11.2V7.8h1.3"/>',
  ),
  image: wrap(
    '<rect x="2" y="2.6" width="12" height="10.8" rx="1.2"/><circle cx="5.6" cy="6" r="1.1"/><path d="M2.4 11.6 6 8.2l2.6 2.4 2-1.8 3 2.8"/>',
  ),
  video: wrap(
    '<rect x="2" y="3" width="12" height="10" rx="1.2"/><path d="M6.6 5.8 10.6 8l-4 2.2V5.8Z" fill="currentColor" stroke="none"/>',
  ),
  archive: wrap(
    '<rect x="2.4" y="2.4" width="11.2" height="11.2" rx="1.2"/><path d="M8 2.4v11.2"/><path d="M6.5 4.8h1.5"/><path d="M8 7h1.5"/><path d="M6.5 9.2h1.5"/><path d="M8 11.4h1.5"/>',
  ),
  document: wrap(
    '<path d="M3.2 2h6.4l3.2 3.2V14H3.2V2Z"/><path d="M9.4 2v3.4h3.4"/><path d="M5.4 7.4h5.2"/><path d="M5.4 9.6h5.2"/><path d="M5.4 11.8h3.4"/>',
  ),
  spreadsheet: wrap(
    '<rect x="2.2" y="2.4" width="11.6" height="11.2" rx="1.2"/><path d="M2.2 6h11.6"/><path d="M2.2 9.8h11.6"/><path d="M6.5 6v7.6"/>',
  ),
  binary: wrap(
    '<rect x="2.6" y="2.6" width="10.8" height="10.8" rx="1.4"/><path d="M5.6 5.6h1.6v1.6H5.6z"/><path d="M8.8 8.8h1.6v1.6H8.8z"/><path d="M9.2 5.4v2"/><path d="M6.2 8.6v2"/>',
  ),
};

export function getFileIcon(kind: string, isParent: boolean, isSymlink: boolean): string {
  if (isParent) return fileIcons.parent;
  if (isSymlink && kind !== "directory") return fileIcons.symlink;
  return fileIcons[kind] ?? fileIcons.binary;
}
