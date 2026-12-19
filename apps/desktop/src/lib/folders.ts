import type { Folder } from './api';

/** Níveis aceitos pelo backend (`MAX_FOLDER_DEPTH`). */
export const MAX_DEPTH = 5;

export interface FolderNode {
  folder: Folder;
  /** 1 = raiz. */
  depth: number;
  /** "Clientes / Norte", para quem aparece fora da árvore. */
  path: string;
}

/** Pastas em ordem de árvore: cada uma seguida das subpastas. */
export function folderTree(folders: Folder[]): FolderNode[] {
  const out: FolderNode[] = [];
  const walk = (parent: number | null, depth: number, prefix: string) => {
    for (const folder of folders.filter((f) => f.parent_id === parent)) {
      const path = prefix + folder.name;
      out.push({ folder, depth, path });
      walk(folder.id, depth + 1, `${path} / `);
    }
  };
  walk(null, 1, '');
  return out;
}

/** A pasta é `root` ou está dentro dela, em qualquer nível. */
export function isInside(folders: Folder[], id: number | null, root: number): boolean {
  for (let at = id, n = 0; at !== null && n <= folders.length; n++) {
    if (at === root) return true;
    at = folders.find((f) => f.id === at)?.parent_id ?? null;
  }
  return false;
}
