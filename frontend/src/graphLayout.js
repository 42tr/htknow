// Reference positions on the 700 × 680 homepage viewBox.
export const topicAnchors = [[340, 330], [174, 190], [504, 174], [484, 488]]

export const topicRadius = rank => rank === 0 ? 44 : rank < 4 ? 25 : 8

// The center is mint. The three surrounding colors follow the nearest
// homepage anchor. Decide this during layout, so dragging never recolors a node.
export function topicRegion(x, y, width = 700, height = 680) {
  let nearest = 1, best = Infinity
  for (let i = 1; i < topicAnchors.length; i++) {
    const [ax, ay] = topicAnchors[i]
    const distance = Math.hypot(x * 700 / width - ax, y * 680 / height - ay)
    if (distance < best) {
      best = distance
      nearest = i
    }
  }
  return nearest
}

// Compute in plain objects, once per visible topology. No reactive work or continuous
// physics loop while the user reads a label. Coordinates are in CSS pixels.
export function layoutGraph(nodes, edges, width, height, centerId = null, ranked = false) {
  if (!nodes.length || width <= 0 || height <= 0) return []
  const points = nodes.map(node => ({ node, id: node.id, neighbors: new Set() }))
  const byId = new Map(points.map(p => [p.id, p]))
  const links = []
  for (const { source, target } of edges) {
    const a = byId.get(source.id), b = byId.get(target.id)
    // Several documents may describe a pair. They are separate edges, but use one spring.
    if (!a || !b || a === b || a.neighbors.has(b.id)) continue
    a.neighbors.add(b.id)
    b.neighbors.add(a.id)
    links.push([a, b])
  }
  // In the core view, ranks come from the entire graph, not just the 18
  // displayed nodes. Preserve the same four topics as the home preview.
  if (!ranked) points.sort((a, b) => b.neighbors.size - a.neighbors.size || a.id - b.id)
  const n = points.length
  // Focus mode contains one entity and its immediate neighbors. Put every
  // spoke on a separate bearing so a label can sit along each relationship.
  const center = byId.get(centerId)
  if (center) {
    points.splice(points.indexOf(center), 1)
    points.unshift(center)
  }
  if (center && n > 2) {
    const compact = Math.min(width, height) < 430
    const rx = width / 2 - Math.min(92, width * .15)
    const ry = height / 2 - Math.min(58, Math.max(42, height * .17))
    const tiny = width < 345 || height < 260
    points.forEach((p, i) => {
      p.primary = i === 0
      p.r = p.primary ? (tiny ? 26 : compact ? 33 : 44) : compact ? 7 : 11
      const angle = (i - .5) * 2 * Math.PI / (n - 1) - Math.PI / 2
      // Four corners leave room for both text and arrows on short phones.
      const x = Math.cos(angle), y = Math.sin(angle)
      p.x = width / 2 + (i ? (n === 5 && tiny ? Math.sign(x) : x) * rx : 0)
      p.y = height / 2 + (i ? (n === 5 && tiny ? Math.sign(y) : y) * ry : 0)
      p.region = i === 0 ? 0 : topicRegion(p.x, p.y, width, height)
    })
    separateNodes(points, width, height)
    return points
  }
  const hub = points[0]
  const maxDegree = hub.neighbors.size
  const compact = Math.min(width, height) < 430
  const density = Math.min(1, Math.sqrt(width * height / (n * 20000)))
  const primary = !!center || n === 1 || maxDegree >= 3 || (maxDegree === 2 && points[1].neighbors.size < 2)
  const aspect = Math.max(.5, Math.min(2, width / height))
  const star = n > 3 && n <= 16 && maxDegree === n - 1 && links.length === n - 1
  const size = Math.sqrt(n)
  points.forEach((p, i) => {
    p.primary = primary && i === 0
    const major = p.neighbors.size >= 2 || n <= 4
    const rank = p.primary ? 0 : major ? Math.max(1, i) : 4
    const minRadius = p.primary ? (compact ? 31 : 35) : 4
    p.r = Math.round(Math.max(minRadius, topicRadius(rank) * density * (compact ? .8 : 1)))
    const theta = star ? ((i - 1) * 2 * Math.PI / (n - 1) - .31) : i * 2.399963
    const distance = star && i ? size : Math.sqrt(i)
    p.x = Math.cos(theta) * distance
    p.y = Math.sin(theta) * distance
    p.dx = p.dy = 0
  })
  // For small networks keep the main topics in the same composition as the
  // landing page. Their neighbors still settle according to the actual edges.
  const anchored = primary && n > 4 && n <= 42 && !star ? topicAnchors.length : 0
  for (let i = 0; i < anchored; i++) {
    const [x, y] = topicAnchors[i]
    points[i].x = (x - topicAnchors[0][0]) * size / 310
    points[i].y = (y - topicAnchors[0][1]) * size / 310
  }
  if (n === 2) {
    points[1].x = width >= height ? 1 : 0
    points[1].y = width >= height ? 0 : 1
  } else if (n > 2 && !star) {
    // Cool the force layout before the first paint. Prevent disconnected clusters from
    // drifting to the corners, while leaving room for the labels between neighbors.
    const iterations = n > 90 ? 72 : 120
    for (let step = 0; step < iterations; step++) {
      const limit = (.34 + size * .015) * (1 - step / iterations)
      for (const p of points) {
        p.dx = -p.x * .19 / aspect
        p.dy = -p.y * .19 * aspect
      }
      for (let i = 0; i < n; i++) {
        const p = points[i]
        for (let j = i + 1; j < n; j++) {
          const q = points[j]
          const x = p.x - q.x, y = p.y - q.y
          const repulsion = 1 / Math.max(.01, x * x + y * y)
          p.dx += x * repulsion
          p.dy += y * repulsion
          q.dx -= x * repulsion
          q.dy -= y * repulsion
        }
      }
      for (const [p, q] of links) {
        const dx = (q.x - p.x) * .66, dy = (q.y - p.y) * .66
        p.dx += dx
        p.dy += dy
        q.dx -= dx
        q.dy -= dy
      }
      for (let i = anchored; i < n; i++) {
        const p = points[i]
        const amount = Math.min(.18, limit / (Math.sqrt(p.dx * p.dx + p.dy * p.dy) || 1))
        p.x += p.dx * amount
        p.y += p.dy * amount
      }
    }
  }

  const xs = points.map(p => p.x), ys = points.map(p => p.y)
  const left = Math.min(...xs), top = Math.min(...ys)
  const w = Math.max(...xs) - left, h = Math.max(...ys) - top
  const spanX = Math.max(0, width - 2 * Math.min(112, width * .17))
  const spanY = Math.max(0, height - 2 * Math.min(74, height * .19))
  const share = n === 2 ? .58 : n <= 4 ? .79 : 1
  const sx = spanX * share / (w || 1), sy = spanY * share / (h || 1)
  for (const p of points) {
    p.x = width / 2 + (p.x - left - w / 2) * (h ? Math.min(sx, sy * 3) : sx)
    p.y = height / 2 - 7 + (p.y - top - h / 2) * (w ? Math.min(sy, sx * 3) : sy)
  }
  separateNodes(points, width, height)
  for (const p of points) p.region = p.primary ? 0 : topicRegion(p.x, p.y, width, height)
  return points
}

// Projection can compress a cluster along one axis. Separate the actual disks in
// screen space, keeping the larger, well-connected nodes close to their centers.
function separateNodes(points, width, height) {
  const margin = Math.min(46, Math.sqrt(width * height / points.length) * .39)
  for (let pass = 0; pass < 24; pass++) {
    let touched = false
    for (let i = 0; i < points.length; i++) {
      const a = points[i]
      const roomForName = points.length > 36 && i < 4 && !a.primary && a.neighbors.size >= 3
      const gap = roomForName ? Math.min(54, margin * 2.4) : margin
      for (let j = i + 1; j < points.length; j++) {
        const b = points[j]
        const min = a.r + b.r + gap
        const dx = b.x - a.x, dy = b.y - a.y
        const sq = dx * dx + dy * dy
        if (sq >= min * min) continue
        const dist = Math.sqrt(sq)
        const amount = (min - dist) / (dist || 1)
        const weight = b.r / (a.r + b.r)
        const moveX = dist ? dx * amount : min, moveY = dy * amount
        a.x -= moveX * weight
        a.y -= moveY * weight
        b.x += moveX * (1 - weight)
        b.y += moveY * (1 - weight)
        touched = true
      }
    }
    if (!touched) break
    for (const p of points) {
      const mx = Math.min(width / 2, p.r + 19), my = Math.min(height / 2, p.r + 12)
      p.x = Math.max(mx, Math.min(width - mx, p.x))
      p.y = Math.max(my, Math.min(height - my, p.y))
    }
  }
}

// Test both sides of a long link. Its quadratic offset at the projection of a
// third node is 2t(1-t) times the bend. Favor the gentlest unobstructed arc.
export function linkBend(a, b, points) {
  const dx = b.x - a.x, dy = b.y - a.y
  const length = Math.hypot(dx, dy)
  if (length < 90 || points.length > 70) return 0
  const obstacles = []
  for (const p of points) {
    if (p === a || p === b) continue
    const t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / (length * length)
    if (t <= 0 || t >= 1) continue
    const side = ((p.y - a.y) * dx - (p.x - a.x) * dy) / length
    obstacles.push({ t, side, clearance: p.r + 17 })
  }
  let best = 0, cost = Infinity
  const arc = Math.min(100, length * .28)
  for (const bend of [0, arc, -arc, 1.7 * arc, -1.7 * arc]) {
    let penalty = 0
    for (const { t, side, clearance } of obstacles) {
      penalty += Math.max(0, clearance - Math.abs(side - 2 * t * (1 - t) * bend))
    }
    if (!penalty) return bend
    if (penalty < cost) { best = bend; cost = penalty }
  }
  return best
}

// Start and finish at the node rings. Parallel and reverse edges have signed
// offsets assigned by mergeSubgraph, so their labels and directions stay distinct.
export function edgePath(from, to, bend = 0) {
  const dx = to.x - from.x, dy = to.y - from.y
  const length = Math.hypot(dx, dy)
  if (length < 1) {
    const r = from.r + 5
    return { x1: from.x - r, y1: from.y, x2: from.x + r, y2: from.y,
      cx: from.x, cy: from.y - r * 2 - 52 - bend }
  }
  const cx = (from.x + to.x) / 2 - dy / length * bend
  const cy = (from.y + to.y) / 2 + dx / length * bend
  const start = Math.min(.8, (from.r + 6) / Math.hypot(cx - from.x, cy - from.y))
  const end = Math.min(.8, (to.r + 7) / Math.hypot(cx - to.x, cy - to.y))
  return {
    x1: from.x + (cx - from.x) * start, y1: from.y + (cy - from.y) * start,
    x2: to.x + (cx - to.x) * end, y2: to.y + (cy - to.y) * end, cx, cy,
  }
}

export function pointOnEdge({ x1, y1, x2, y2, cx, cy }, t) {
  const u = 1 - t
  return {
    x: u * u * x1 + 2 * u * t * cx + t * t * x2,
    y: u * u * y1 + 2 * u * t * cy + t * t * y2,
  }
}

// Keep names ahead of relationship captions. A zoom or hover can reveal hidden labels.
export function placeLabels(points, paths, width, height, focusId, showRelations, zoom = 1) {
  const occupied = []
  const reserve = (x, y, w, h) => {
    if (x - w < 0 || x + w > width || y - h < 0 || y + h > height) return false
    // A caption can fit diagonally beside a circular node even when their
    // axis-aligned bounding boxes touch, especially on narrow screens.
    if (points.some(p => {
      const dx = Math.max(0, Math.abs(p.x - x) - w), dy = Math.max(0, Math.abs(p.y - y) - h)
      return dx * dx + dy * dy < (p.r + 4) ** 2
    })) return false
    if (occupied.some(b => Math.abs(x - b.x) < w + b.w && Math.abs(y - b.y) < h + b.h)) return false
    occupied.push({ x, y, w, h })
    return true
  }
  const current = points.find(p => p.id === focusId)
  const priority = p => p === current ? 2 : current?.neighbors.has(p.id) ? 1 : 0
  // Keep the dense overview readable. A hovered entity and its neighbors
  // always get priority, and zooming in progressively reveals more names.
  const dense = points.length > 36
  let remaining = dense ? Math.max(6, Math.floor(width * height * zoom / 30000)) : Infinity
  for (const p of current ? [...points].sort((a, b) => priority(b) - priority(a)) : points) {
    if (p.inside || p.x < 0 || p.x > width || p.y < 0 || p.y > height) continue
    if (dense && !priority(p) && (remaining <= 0 || (!p.neighbors.size && zoom < 1.5))) continue
    const w = p.textWidth / 2 + 4
    const x = Math.max(w, Math.min(width - w, p.x))
    const gap = Math.max(20, (p.px || 14) + 4)
    const below = p.y + p.r + gap
    const above = p.y - p.r - gap
    const side = p.r + 8 + w
    const shift = w * .64
    const aboveFirst = current && p.y < current.y - 20
    const candidates = [
      { x, y: aboveFirst ? above : below }, { x, y: aboveFirst ? below : above },
      { x: p.x + side, y: p.y }, { x: p.x - side, y: p.y },
      { x: x + shift, y: below }, { x: x - shift, y: below },
      { x: x + shift, y: above }, { x: x - shift, y: above },
    ]
    p.label = candidates.find(pos => reserve(pos.x, pos.y, w, Math.max(10, p.px * .7 || 0)))
    if (!p.label && p === current) p.label = { x, y: below < height - 12 ? below : above }
    if (p.label) remaining--
  }
  if (!showRelations) return
  for (const path of paths) {
    if (current && path.edge?.source.id !== current.id && path.edge?.target.id !== current.id) continue
    const w = path.textWidth / 2 + (width < 560 ? 10 : 13)
    for (const t of [.5, .37, .63, .26, .74]) {
      const { x, y } = pointOnEdge(path, t)
      if (reserve(x, y, w, 13)) {
        path.label = { x, y }
        break
      }
    }
  }
}
