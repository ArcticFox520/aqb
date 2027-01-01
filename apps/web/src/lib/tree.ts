export interface TreeSource {
  id: string
  parent_id: string | null
  name: string
  sort_order: number
}

export interface TreeNode<T> {
  item: T
  children: TreeNode<T>[]
}

export interface TreeResult<T> {
  roots: TreeNode<T>[]
  orphans: T[]
}

function compareTreeItems<T extends TreeSource>(left: T, right: T): number {
  if (left.sort_order !== right.sort_order) {
    return left.sort_order - right.sort_order
  }
  if (left.name !== right.name) {
    return left.name < right.name ? -1 : 1
  }
  if (left.id !== right.id) {
    return left.id < right.id ? -1 : 1
  }
  return 0
}

export function buildTree<T extends TreeSource>(
  items: readonly T[],
): TreeResult<T> {
  const sorted = [...items].sort(compareTreeItems)
  const nodes = new Map<string, TreeNode<T>>()
  for (const item of sorted) {
    nodes.set(item.id, { item, children: [] })
  }

  const roots: TreeNode<T>[] = []
  for (const item of sorted) {
    const node = nodes.get(item.id)
    if (node === undefined) {
      continue
    }
    if (item.parent_id === null) {
      roots.push(node)
      continue
    }
    const parent = nodes.get(item.parent_id)
    if (parent !== undefined) {
      parent.children.push(node)
    }
  }

  const visited = new Set<string>()
  const visit = (node: TreeNode<T>): void => {
    if (visited.has(node.item.id)) {
      return
    }
    visited.add(node.item.id)
    for (const child of node.children) {
      visit(child)
    }
  }
  for (const root of roots) {
    visit(root)
  }

  return {
    roots,
    orphans: sorted.filter((item) => !visited.has(item.id)),
  }
}

export function collectTreeIds<
  T extends { id: string; parent_id: string | null },
>(items: readonly T[], rootId: string): Set<string> {
  const ids = new Set<string>([rootId])
  let changed = true
  while (changed) {
    changed = false
    for (const item of items) {
      if (
        item.parent_id !== null &&
        ids.has(item.parent_id) &&
        !ids.has(item.id)
      ) {
        ids.add(item.id)
        changed = true
      }
    }
  }
  return ids
}
