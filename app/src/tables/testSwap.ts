// Test helper: the table counted with its axes swapped (what the service answers after "Swap across and
// down"): rows become columns, the cells are transposed.
import type { Table } from './model'

export function swap(t: Table): Table {
  const cells = t.across.values.map((_, j) => t.down.values.map((_, i) => t.cells[i]?.[j] ?? 0))
  return { ...t, across: t.down, down: t.across, cells }
}
