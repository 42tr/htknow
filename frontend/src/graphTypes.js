// Existing imports can use English codes, while the extractor also produces free-form Chinese types.
const types = new Map(Object.entries({
  concept: '概念', technology: '技术', product: '产品', person: '人物', organization: '组织',
  location: '地点', date: '日期', document: '文档', chapter: '章节', api: 'API',
  image: '图片', table: '表格', project: '项目', company: '公司', tool: '工具',
  framework: '框架', database: '数据库', skill: '技能', event: '事件', time: '时间',
}))

const relations = new Map(Object.entries({
  cooccurs: '共现', isa: '是一种', partof: '属于', relatedto: '相关', uses: '使用',
  works_for: '任职于', manages: '管理', depends_on: '依赖', dependson: '依赖',
  creates: '创建', implements: '实现', extends: '扩展', located_in: '位于',
  contains: '包含', mentionedin: '提及于', hasproperty: '具有属性',
}))

export const entityLabel = type => types.get(type?.toLowerCase()) || type || '其他'
export const relationLabel = type => relations.get(type?.toLowerCase()) || type || '关联'

// The four primary hues are also used by the graph on the homepage.
export const topicColors = ['#67f3cd', '#9b99ff', '#63bcff', '#efb776']

// Each pair has a luminous color on dark surfaces and a darker ink on light surfaces.
const palette = [
  [topicColors[0], '#087b6c'], [topicColors[2], '#2373bd'], [topicColors[1], '#7453c9'],
  [topicColors[3], '#b66318'], ['#ff94b6', '#bd4472'], ['#9edb86', '#428536'],
  ['#76daeb', '#087e99'], ['#f1947e', '#b74d37'], ['#ead079', '#96710e'],
  ['#d397ee', '#9646bb'],
]
const tones = new Map([
  ['概念', 0], ['术语', 0], ['技术', 1], ['产品', 2], ['项目', 2], ['人物', 3], ['人名', 3],
  ['公司', 4], ['组织', 4], ['地点', 5], ['文档', 6], ['工具', 7], ['API', 7], ['日期', 8],
  ['时间', 8], ['框架', 9],
])

export function entityColor(type, dark) {
  const label = entityLabel(type)
  let index = tones.get(label)
  if (index === undefined) {
    // Custom types keep the same hue when filters or scope change.
    index = 0
    for (const char of label) index = (index * 31 + char.codePointAt(0)) % palette.length
  }
  return palette[index][dark ? 0 : 1]
}
