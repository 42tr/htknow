// Both the landing preview and the interactive graph use real edges. Repeated
// sources count once for ranking, but remain separate in the returned graph.
export function coreGraph(nodes, edges, limit = 18) {
  const byId = new Map(nodes.map(node => [node.id, node]))
  const neighbors = new Map(nodes.map(n => [n.id, new Set()]))
  for (const edge of edges) {
    const a = edge.source_id ?? edge.source.id, b = edge.target_id ?? edge.target.id
    if (a === b || !neighbors.has(a) || !neighbors.has(b)) continue
    neighbors.get(a).add(b)
    neighbors.get(b).add(a)
  }
  const degree = id => neighbors.get(id).size
  const rank = (a, b) => degree(b) - degree(a) || a - b
  const ranked = [...neighbors.keys()].sort(rank)
  const chosen = new Set()
  const names = new Set()
  function add(id) {
    chosen.add(id)
    names.add(byId.get(id).name)
  }

  // Give each of the strongest branches a share of the available space. A
  // single hub with many leaves should not exhaust the whole name budget.
  for (const root of ranked) {
    if (chosen.size >= limit || !degree(root)) break
    if (chosen.has(root)) continue
    const direct = [...neighbors.get(root)].sort(rank)
    if (!direct.some(id => chosen.has(id)) && chosen.size === limit - 1) break
    add(root)
    const branches = direct.slice(0, 3)
    for (const id of branches) if (chosen.size < limit) add(id)
    const queues = branches.map(id => [...neighbors.get(id)].filter(i => i !== root).sort(rank))
    queues.push(direct.slice(3))
    while (chosen.size < limit && queues.some(q => q.length)) {
      for (const queue of queues) {
        while (queue.length && chosen.has(queue[0])) queue.shift()
        if (!queue.length || chosen.size >= limit) continue
        // Prefer another name if this branch has one. Same-name entities
        // remain separate and still appear in full, search and focus views.
        const next = queue.findIndex(id => !names.has(byId.get(id).name))
        add(queue.splice(Math.max(0, next), 1)[0])
      }
    }
  }
  // A collection without links is still useful for browsing and asking questions.
  if (!chosen.size) for (const id of ranked.slice(0, limit)) chosen.add(id)
  return {
    nodes: [...chosen].map(id => byId.get(id)),
    edges: edges.filter(edge => chosen.has(edge.source_id ?? edge.source.id) && chosen.has(edge.target_id ?? edge.target.id)),
  }
}

// Page by neighboring entity, keeping all directions and evidence for a
// pair together. A self-relation belongs to the first page only.
export function neighborPage(graph, page, limit) {
  if (graph.nodes.length <= limit + 1) return graph
  const [center, ...neighbors] = graph.nodes
  const nodes = [center, ...neighbors.slice(page * limit, (page + 1) * limit)]
  const ids = new Set(nodes.map(node => node.id))
  const edges = graph.edges.filter(e => ids.has(e.source.id) && ids.has(e.target.id) &&
    (!page || e.source.id !== e.target.id))
  return { nodes, edges }
}

export function neighborsOf(node, edges) {
  const adjacent = new Map([[node.id, node]])
  const direct = []
  for (const edge of edges) {
    if (edge.source.id !== node.id && edge.target.id !== node.id) continue
    direct.push(edge)
    adjacent.set(edge.source.id, edge.source)
    adjacent.set(edge.target.id, edge.target)
  }
  return { nodes: [...adjacent.values()], edges: direct }
}

// Each line is measured in ems. CJK glyphs usually occupy one em, whereas
// labels like "AI Agent" fit without cutting a word in half.
export function graphText(name, width) {
  const text = name.trim()
  const glyphs = Array.from(text)
  const units = c => /[A-Z]/.test(c) ? .72 : /[a-z0-9]/.test(c) ? .56 : c === ' ' ? .3 : 1
  const total = glyphs.reduce((n, c) => n + units(c), 0)
  if (total <= width) return [text]
  let best = 0, cost = Infinity, used = 0
  for (let i = 1; i < glyphs.length; i++) {
    used += units(glyphs[i - 1])
    if (used > width) break
    const word = /[a-z0-9]/i.test(glyphs[i - 1]) && /[a-z0-9]/i.test(glyphs[i])
    const penalty = (word ? width : 0) + Math.abs(total / 2 - used) + Math.max(0, total - used - width) * 3
    if (penalty < cost) { best = i; cost = penalty }
  }
  const first = glyphs.slice(0, best).join('').trim()
  const rest = glyphs.slice(best).join('').trim()
  if (!first) return [text]
  if (Array.from(rest).reduce((n, c) => n + units(c), 0) <= width) return [first, rest]
  let second = '', remaining = width - 1
  for (const c of rest) {
    if (units(c) > remaining) break
    remaining -= units(c)
    second += c
  }
  return [first, second.trim() + '…']
}
