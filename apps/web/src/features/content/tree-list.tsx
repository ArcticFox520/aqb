import type { ReactNode } from 'react'
import type { TreeNode } from '@/lib/tree'

interface TreeListProps<T extends { id: string; name: string }> {
  roots: TreeNode<T>[]
  renderMeta?: (item: T) => ReactNode
  renderActions?: (item: T) => ReactNode
}

export function TreeList<T extends { id: string; name: string }>({
  roots,
  renderMeta,
  renderActions,
}: TreeListProps<T>) {
  return (
    <ul className="flex flex-col gap-1">
      {roots.map((root) => (
        <TreeItem
          key={root.item.id}
          node={root}
          depth={0}
          renderMeta={renderMeta}
          renderActions={renderActions}
        />
      ))}
    </ul>
  )
}

interface TreeItemProps<T extends { id: string; name: string }> {
  node: TreeNode<T>
  depth: number
  renderMeta?: (item: T) => ReactNode
  renderActions?: (item: T) => ReactNode
}

function TreeItem<T extends { id: string; name: string }>({
  node,
  depth,
  renderMeta,
  renderActions,
}: TreeItemProps<T>) {
  return (
    <li data-tree-id={node.item.id} data-depth={depth}>
      <div className="flex flex-wrap items-center gap-2 rounded-lg border bg-card px-3 py-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate text-sm font-medium">
              {node.item.name}
            </span>
            {renderMeta?.(node.item)}
          </div>
        </div>
        {renderActions ? (
          <div className="flex shrink-0 items-center gap-1">
            {renderActions(node.item)}
          </div>
        ) : null}
      </div>
      {node.children.length > 0 ? (
        <ul className="mt-1 ml-4 flex flex-col gap-1 border-l pl-3">
          {node.children.map((child) => (
            <TreeItem
              key={child.item.id}
              node={child}
              depth={depth + 1}
              renderMeta={renderMeta}
              renderActions={renderActions}
            />
          ))}
        </ul>
      ) : null}
    </li>
  )
}
