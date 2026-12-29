export function parseFileTags(raw) {
  if (!raw) return []
  if (Array.isArray(raw)) return [...raw]
  try {
    const parsed = JSON.parse(raw)
    return Array.isArray(parsed) ? parsed : []
  } catch {
    return []
  }
}
