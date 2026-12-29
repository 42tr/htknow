<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { currentIdentity } from './api'
import { theme, toggleTheme } from './theme'
import BaseModal from './components/BaseModal.vue'
import FeedbackHost from './components/FeedbackHost.vue'
import HomeGraph from './components/HomeGraph.vue'
import { ArrowLeft, BookA, Clock3, Columns2, Folders, MessageCircle, MessageCirclePlus, Moon, Search, Sparkles, Sun, Upload } from '@lucide/vue'
import IconButton from './components/IconButton.vue'
import SearchBar from './components/SearchBar.vue'
import SearchResults from './components/SearchResults.vue'
import ChatPanel from './components/ChatPanel.vue'
import KnowledgeBaseList from './components/KnowledgeBaseList.vue'
import FileUpload from './components/FileUpload.vue'
import SearchDictionaryManager from './components/SearchDictionaryManager.vue'

function parseHash(rawHash = location.hash) {
  const clean = (rawHash || '').replace(/^#/, '')
  const [section, rest] = clean.split('/')
  if (section === 'knowledge') {
    const parsedId = rest ? Number(rest) : null
    return {
      tab: 'knowledge',
      kbId: Number.isInteger(parsedId) && parsedId > 0 ? parsedId : null,
    }
  }
  if (section === 'dictionary') return { tab: 'dictionary', kbId: null }
  return { tab: 'search', kbId: null }
}

function buildHash(tab, kbId) {
  if (tab === 'knowledge' && kbId != null) return `#knowledge/${kbId}`
  return `#${tab}`
}

const initialRoute = parseHash()
const activeTab = ref(initialRoute.tab)
const routeKbId = ref(initialRoute.kbId)

const roleLabel = computed(() => {
  if (currentIdentity.role === 'admin') return '管理员'
  if (currentIdentity.role === 'editor') return '编辑者'
  return currentIdentity.role || '成员'
})
const userInitial = computed(() =>
  (currentIdentity.userName || currentIdentity.userId || 'U').slice(0, 1).toUpperCase(),
)

const syncHash = (replace = false) => {
  const next = buildHash(activeTab.value, routeKbId.value)
  if (location.hash === next) return
  if (replace) history.replaceState(null, '', next)
  else history.pushState(null, '', next)
}

const handleHashChange = () => {
  const parsed = parseHash()
  activeTab.value = parsed.tab
  if (parsed.tab === 'knowledge') {
    routeKbId.value = parsed.kbId
  }
}

const scrollPositions = {}
watch(activeTab, async (value, previous) => {
  scrollPositions[previous] = window.scrollY
  syncHash(false)
  await nextTick()
  window.scrollTo(0, scrollPositions[value] || 0)
})

const handleKbRouteChange = (kbId) => {
  const normalized = kbId == null ? null : Number(kbId)
  if (routeKbId.value === normalized) return
  routeKbId.value = normalized
  if (activeTab.value === 'knowledge') syncHash(false)
}

const visited = reactive({ [activeTab.value]: true })
watch(activeTab, (value) => {
  visited[value] = true
})

onMounted(() => {
  syncHash(true)
  window.addEventListener('hashchange', handleHashChange)
  window.addEventListener('popstate', handleHashChange)
})

onBeforeUnmount(() => {
  window.removeEventListener('hashchange', handleHashChange)
  window.removeEventListener('popstate', handleHashChange)
})

const uploadOpen = ref(false)
const uploadBusy = ref(false)
const closeUpload = () => {
  if (!uploadBusy.value) uploadOpen.value = false
}
const kbList = ref(null)
const uploadVersion = ref(0)
const hasSearched = ref(false)
const exploring = ref(true)
const showHome = computed(() => !hasSearched.value || exploring.value)
const graphVersion = ref(0)
const searchFailed = ref(false)
const lastSearchQuery = ref('')
const openUpload = () => {
  uploadVersion.value++
  uploadOpen.value = true
}
const uploaded = () => {
  kbList.value?.refresh()
  graphVersion.value++
}
const viewMode = ref('chat')
const chatPanel = ref(null)
const searchBar = ref(null)
const chatBusy = ref(false)
const handleChat = (request) => {
  viewMode.value = 'chat'
  exploring.value = false
  hasSearched.value = true
  chatPanel.value?.ask(request)
}
const searchResults = ref([])
const isSearching = ref(false)
const handleSearchResults = (results) => {
  searchResults.value = results
}

const handleSearchStart = (queryText = '') => {
  viewMode.value = 'search'
  exploring.value = false
  hasSearched.value = true
  searchFailed.value = false
  isSearching.value = true
  if (typeof queryText === 'string') lastSearchQuery.value = queryText
}

const handleSearchEnd = () => {
  isSearching.value = false
}

const tabs = [
  { id: 'search', label: '对话与搜索', icon: Search },
  { id: 'knowledge', label: '知识库', icon: Folders },
  { id: 'dictionary', label: '词表与同义词', icon: BookA },
]

const starterPrompts = [
  { label: '主题总结', icon: Sparkles, question: '总结当前知识库的核心主题与关键文档' },
  { label: '近期要点', icon: Clock3, question: '最近上传的文档有哪些重点结论？' },
  { label: '方案对比', icon: Columns2, question: '对比分析资料中提到的主要方案与优缺点' },
]

const triggerStarter = (prompt) => {
  searchBar.value?.askPrompt?.(prompt)
}
</script>

<template>
  <div class="app-shell">
    <header class="topbar">
      <a href="#search" class="brand" aria-label="HTKnow 首页" @click.prevent="activeTab = 'search'; exploring = true">
        <svg aria-hidden="true" viewBox="0 0 34 34" fill="currentColor">
          <path d="M2 3l13 5v23L2 26zM19 8l13-5v11l-13 5zM19 22l13-5v9l-13 5z"/>
        </svg>
        <span>HTKnow</span>
      </a>
      <nav aria-label="主导航">
        <IconButton
          v-for="tab in tabs"
          :key="tab.id"
          :icon="tab.icon"
          :label="tab.label"
          :aria-current="activeTab === tab.id ? 'page' : undefined"
          @click="activeTab = tab.id"
        />
      </nav>
      <div class="top-actions">
        <IconButton :icon="Upload" class="upload-btn" label="上传资料" @click="openUpload" />
        <IconButton
          :icon="theme === 'dark' ? Sun : Moon"
          :label="theme === 'dark' ? '切换为浅色模式' : '切换为深色模式'"
          @click="toggleTheme"
        />
        <span class="user-avatar" :title="`${currentIdentity.userName} (${roleLabel})`">{{ userInitial }}</span>
      </div>
    </header>

    <main class="app-main" :class="{ 'home-main': activeTab === 'search' && showHome }">
      <section
        v-if="visited.search"
        v-show="activeTab === 'search'"
        class="search-page"
        :class="{ 'has-searched': !showHome, 'home-page': showHome }"
      >
        <div class="search-column">
          <h1 class="sr-only">对话与搜索</h1>
          <div v-if="!showHome" class="mode-switch-bar">
            <IconButton :icon="ArrowLeft" label="返回首页" @click="exploring = true" />
            <IconButton
              v-if="viewMode === 'chat' && chatPanel?.hasTurns"
              :icon="MessageCirclePlus"
              label="新对话"
              @click="chatPanel.clear()"
            />
            <IconButton
              v-if="searchResults.length || viewMode === 'search'"
              :icon="MessageCircle"
              label="对话"
              :aria-pressed="viewMode === 'chat'"
              @click="viewMode = 'chat'"
            />
            <IconButton
              v-if="searchResults.length || viewMode === 'search'"
              :icon="Search"
              label="搜索结果"
              :aria-pressed="viewMode === 'search'"
              @click="viewMode = 'search'"
            />
          </div>

          <div class="chat-workspace">
            <div
              :class="{
                'order-2 chat-composer-dock': !showHome && viewMode === 'chat',
              }"
            >
              <SearchBar
                ref="searchBar"
                :chat-busy="chatBusy"
                @chat="handleChat"
                @search="handleSearchResults"
                @search-start="handleSearchStart"
                @search-end="handleSearchEnd"
                @search-error="searchFailed = true"
              />
            </div>

            <div :class="{ 'order-1': !showHome && viewMode === 'chat' }">
              <div v-if="showHome" class="starter-suggestions">
                <button
                  v-for="prompt in starterPrompts"
                  :key="prompt.label"
                  type="button"
                  class="starter-card"
                  :title="prompt.question"
                  :disabled="chatBusy || isSearching"
                  @click="triggerStarter(prompt.question)"
                >
                  <component :is="prompt.icon" :size="16" aria-hidden="true" />
                  {{ prompt.label }}
                </button>
                <IconButton
                  v-if="hasSearched"
                  :icon="viewMode === 'chat' ? MessageCircle : Search"
                  :label="viewMode === 'chat' ? '返回对话' : '返回搜索结果'"
                  class="ml-auto"
                  @click="exploring = false"
                />
              </div>

              <ChatPanel ref="chatPanel" v-show="!showHome && viewMode === 'chat'" @busy="chatBusy = $event" />
              <SearchResults
                v-show="!showHome && viewMode === 'search'"
                :results="searchResults"
                :query="lastSearchQuery"
                :loading="isSearching"
                :searched="hasSearched"
                :failed="searchFailed"
              />
            </div>
          </div>
        </div>
        <HomeGraph
          v-if="showHome && activeTab === 'search' && searchBar"
          :key="graphVersion"
          :kb-id="searchBar?.scopeId"
          @select="searchBar?.fillPrompt(`有哪些与「${$event}」相关的资料？`)"
        />
      </section>

      <section v-if="visited.knowledge" v-show="activeTab === 'knowledge'">
        <KnowledgeBaseList
          ref="kbList"
          :initial-kb-id="routeKbId"
          @kb-change="handleKbRouteChange"
          @upload="openUpload"
        />
      </section>

      <section v-if="visited.dictionary" v-show="activeTab === 'dictionary'">
        <SearchDictionaryManager :active="activeTab === 'dictionary'" />
      </section>
    </main>

    <BaseModal
      :show="uploadOpen"
      title="上传文件"
      size="md"
      :close-disabled="uploadBusy"
      @close="closeUpload"
    >
      <FileUpload
        :key="uploadVersion"
        @busy="uploadBusy = $event"
        @uploaded="uploaded"
        @done="uploadOpen = false"
      />
    </BaseModal>

    <FeedbackHost />
  </div>
</template>
