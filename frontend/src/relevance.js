// 搜索页和对话参考资料共用同一口径。缺失分数和真实的 0 分需要区分。
export function resultScore(item) {
  const raw = item?.score ?? item?.judge_score ?? item?.relevance
  if (typeof raw !== 'number' && (typeof raw !== 'string' || !raw.trim())) return null
  const score = Number(raw)
  return Number.isFinite(score) ? score : null
}

export function formatScore(item) {
  const score = resultScore(item)
  if (score === null) return ''
  // 部分重排服务返回未归一化的分数，保留原始量纲。
  if (score < 0 || score > 1) return `${score.toFixed(2)} 分`
  if (score > 0 && score < 0.01) return '<1%'
  return `${Math.round(score * 100)}%`
}
