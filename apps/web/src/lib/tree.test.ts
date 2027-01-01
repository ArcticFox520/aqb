import { describe, expect, it } from 'vitest'
import { buildTree, collectTreeIds } from './tree'

interface TestNode {
  id: string
  parent_id: string | null
  name: string
  sort_order: number
}

function node(
  id: string,
  parent_id: string | null,
  name: string,
  sort_order = 0,
): TestNode {
  return { id, parent_id, name, sort_order }
}

describe('buildTree', () => {
  it('builds roots and children in stable order', () => {
    const items = [
      node('a', null, 'Alpha', 1),
      node('b', null, 'Beta', 0),
      node('a2', 'a', 'Alpha Two', 2),
      node('a1', 'a', 'Alpha One', 1),
      node('a1-child', 'a1', 'Alpha One Child', 0),
    ]

    const { roots, orphans } = buildTree(items)

    expect(orphans).toEqual([])
    expect(roots.map((root) => root.item.id)).toEqual(['b', 'a'])
    expect(roots[1].children.map((child) => child.item.id)).toEqual([
      'a1',
      'a2',
    ])
    expect(roots[1].children[0].children[0].item.id).toBe('a1-child')
  })

  it('reports orphaned and cyclic nodes without hanging', () => {
    const items = [
      node('root', null, 'Root'),
      node('orphan', 'missing', 'Orphan'),
      node('cycle-a', 'cycle-b', 'Cycle A'),
      node('cycle-b', 'cycle-a', 'Cycle B'),
      node('self', 'self', 'Self'),
    ]

    const { roots, orphans } = buildTree(items)

    expect(roots.map((root) => root.item.id)).toEqual(['root'])
    expect(orphans.map((item) => item.id).sort()).toEqual([
      'cycle-a',
      'cycle-b',
      'orphan',
      'self',
    ])
  })

  it('sorts siblings by sort_order, then name, then id', () => {
    const items = [
      node('c', null, 'Same', 1),
      node('b', null, 'Same', 1),
      node('a', null, 'Same', 1),
      node('first', null, 'First', 0),
    ]

    const { roots } = buildTree(items)

    expect(roots.map((root) => root.item.id)).toEqual([
      'first',
      'a',
      'b',
      'c',
    ])
  })

  it('collects a node and all of its descendants', () => {
    const items = [
      node('a', null, 'Alpha'),
      node('a1', 'a', 'Alpha One'),
      node('a1-child', 'a1', 'Alpha One Child'),
      node('b', null, 'Beta'),
    ]

    expect(Array.from(collectTreeIds(items, 'a')).sort()).toEqual([
      'a',
      'a1',
      'a1-child',
    ])
  })
})
