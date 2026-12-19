import { describe, expect, it } from 'vitest';
import type { Folder } from './api';
import { folderTree, isInside } from './folders';

const f = (id: number, parent_id: number | null, name: string): Folder => ({ id, parent_id, name, kind: 'local', conversation_count: 0 });
const all = [f(1, null, 'Clientes'), f(2, null, 'Obras'), f(3, 1, 'Norte'), f(4, 3, '2026')];

describe('árvore de pastas', () => {
  it('põe as subpastas logo depois da pasta, com o caminho', () => {
    expect(folderTree(all).map((n) => [n.depth, n.path])).toEqual([
      [1, 'Clientes'],
      [2, 'Clientes / Norte'],
      [3, 'Clientes / Norte / 2026'],
      [1, 'Obras'],
    ]);
  });

  it('reconhece a subpasta em qualquer nível', () => {
    expect(isInside(all, 4, 1)).toBe(true);
    expect(isInside(all, 1, 1)).toBe(true);
    expect(isInside(all, 1, 4)).toBe(false);
    expect(isInside(all, 2, 1)).toBe(false);
    expect(isInside(all, null, 1)).toBe(false);
  });
});
