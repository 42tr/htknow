<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { currentIdentity } from './api'
import { theme, toggleTheme } from './theme'
import BaseModal from './components/BaseModal.vue'
import FeedbackHost from './components/FeedbackHost.vue'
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

const SIDEBAR_KEY = 'htknow.sidebarCollapsed'
const sidebarCollapsed = ref(false)
try {
  sidebarCollapsed.value = localStorage.getItem(SIDEBAR_KEY) === '1'
} catch {}
const toggleSidebar = () => {
  sidebarCollapsed.value = !sidebarCollapsed.value
  try {
    localStorage.setItem(SIDEBAR_KEY, sidebarCollapsed.value ? '1' : '0')
  } catch {}
}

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
const searchFailed = ref(false)
const lastSearchQuery = ref('')
const openUpload = () => {
  uploadVersion.value++
  uploadOpen.value = true
}
const uploaded = () => {
  kbList.value?.refresh()
}
const viewMode = ref('chat')
const chatPanel = ref(null)
const searchBar = ref(null)
const chatBusy = ref(false)
const handleChat = (request) => {
  viewMode.value = 'chat'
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
  hasSearched.value = true
  searchFailed.value = false
  isSearching.value = true
  if (typeof queryText === 'string') lastSearchQuery.value = queryText
}

const handleSearchEnd = () => {
  isSearching.value = false
}

const starterPrompts = [
  '总结当前知识库的核心主题与关键文档',
  '最近上传的文档有哪些重点结论？',
  '对比分析资料中提到的主要方案与优缺点',
]

const triggerStarter = (prompt) => {
  searchBar.value?.askPrompt?.(prompt)
}
</script>

<template>
  <div class="app-shell" :class="{ 'sidebar-collapsed': sidebarCollapsed }">
    <aside class="app-sidebar">
      <div class="sidebar-brand-row">
        <a href="#search" class="brand" @click.prevent="activeTab = 'search'">
          <span class="brand-mark">H</span>
          <span class="brand-label">HTKnow</span>
        </a>
        <button
          type="button"
          class="sidebar-collapse-btn"
          :title="sidebarCollapsed ? '展开侧边栏' : '收起侧边栏'"
          :aria-label="sidebarCollapsed ? '展开侧边栏' : '收起侧边栏'"
          :aria-expanded="!sidebarCollapsed"
          @click="toggleSidebar"
        >
          <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <path d="M9 4v16" />
          </svg>
        </button>
      </div>

      <div class="sidebar-section">
        <p class="nav-caption">工作空间</p>
        <nav aria-label="主导航" class="side-nav">
          <button
            type="button"
            :class="{ active: activeTab === 'search' }"
            :aria-current="activeTab === 'search' ? 'page' : undefined"
            title="对话与搜索"
            @click="activeTab = 'search'"
          >
            <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <circle cx="11" cy="11" r="7" />
              <path d="m20 20-3.5-3.5" />
            </svg>
            <span class="nav-text">对话与搜索</span>
          </button>
          <button
            type="button"
            :class="{ active: activeTab === 'knowledge' }"
            :aria-current="activeTab === 'knowledge' ? 'page' : undefined"
            title="知识库"
            @click="activeTab = 'knowledge'"
          >
            <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <path d="M4 5.5A2.5 2.5 0 0 1 6.5 3H11a3 3 0 0 1 3 3v14a3 3 0 0 0-3-3H6.5A2.5 2.5 0 0 0 4 19.5v-14Z" />
              <path d="M20 5.5A2.5 2.5 0 0 0 17.5 3H14v17a3 3 0 0 1 3-3h.5a2.5 2.5 0 0 1 2.5 2.5v-14Z" />
            </svg>
            <span class="nav-text">知识库</span>
          </button>
        </nav>
      </div>

      <div class="sidebar-section">
        <p class="nav-caption">管理</p>
        <nav aria-label="管理导航" class="side-nav">
          <button
            type="button"
            :class="{ active: activeTab === 'dictionary' }"
            :aria-current="activeTab === 'dictionary' ? 'page' : undefined"
            title="词表与同义词"
            @click="activeTab = 'dictionary'"
          >
            <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" />
              <path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2Z" />
              <path d="M9 7h7M9 11h5" />
            </svg>
            <span class="nav-text">词表与同义词</span>
          </button>
        </nav>
      </div>

      <div class="sidebar-bottom">
        <button
          type="button"
          class="sidebar-upload-btn"
          title="快捷上传文件"
          @click="openUpload"
        >
          <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <path d="M12 16V4m0 0-4 4m4-4 4 4" />
            <path d="M4 16v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />
          </svg>
          <span class="nav-text">上传资料</span>
        </button>

        <div class="sidebar-footer-row">
          <div class="sidebar-user" :title="`${currentIdentity.userName} (${roleLabel})`">
            <span class="sidebar-avatar">{{ userInitial }}</span>
            <div class="sidebar-user-meta">
              <strong>{{ currentIdentity.userName }}</strong>
              <small>{{ roleLabel }}</small>
            </div>
          </div>
          <button
            type="button"
            class="theme-toggle-btn"
            :title="theme === 'dark' ? '切换为浅色模式' : '切换为深色模式'"
            :aria-label="theme === 'dark' ? '切换为浅色模式' : '切换为深色模式'"
            @click="toggleTheme"
          >
            <svg v-if="theme === 'dark'" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <circle cx="12" cy="12" r="4" />
              <path d="M12 2v2M12 20v2m-7.07-17.07 1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M4.93 19.07l1.41-1.41m11.32-11.32 1.41-1.41" />
            </svg>
            <svg v-else aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8Z" />
            </svg>
          </button>
        </div>
      </div>
    </aside>

    <div class="app-body">
      <main class="app-main">
        <section
          v-if="visited.search"
          v-show="activeTab === 'search'"
          class="search-page"
          :class="{ 'has-searched': hasSearched }"
        >
          <div class="search-intro">
            <span class="eyebrow">YOUR KNOWLEDGE, CONNECTED</span>
            <h1>向资料提问，让答案有出处</h1>
            <p>结合知识库回答问题，点击引用查看原文；也可以仅搜索资料。</p>
          </div>

          <div v-if="hasSearched" class="mode-switch-bar">
            <button
              type="button"
              class="plain-button"
              :class="{ active: viewMode === 'chat' }"
              :aria-pressed="viewMode === 'chat'"
              @click="viewMode = 'chat'"
            >
              对话
            </button>
            <button
              v-if="searchResults.length || viewMode === 'search'"
              type="button"
              class="plain-button"
              :class="{ active: viewMode === 'search' }"
              :aria-pressed="viewMode === 'search'"
              @click="viewMode = 'search'"
            >
              搜索结果
              <span v-if="searchResults.length" class="ml-1 text-xs opacity-75 tabular-nums">({{ searchResults.length }})</span>
            </button>
          </div>

          <div class="chat-workspace">
            <div
              :class="{
                'order-2 chat-composer-dock': hasSearched && viewMode === 'chat',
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

            <div :class="{ 'order-1': hasSearched && viewMode === 'chat' }">
              <div v-if="!hasSearched" class="starter-suggestions mx-auto max-w-3xl">
                <p class="starter-caption">试试这样提问</p>
                <div class="starter-grid">
                  <button
                    v-for="prompt in starterPrompts"
                    :key="prompt"
                    type="button"
                    class="starter-card"
                    @click="triggerStarter(prompt)"
                  >
                    <span>{{ prompt }}</span>
                    <span class="starter-arrow" aria-hidden="true">→</span>
                  </button>
                </div>
                <div class="starter-links">
                  <button type="button" class="plain-button text-xs" @click="activeTab = 'knowledge'">
                    浏览全部知识库 →
                  </button>
                  <button type="button" class="plain-button text-xs" @click="openUpload">
                    ＋ 上传新资料
                  </button>
                </div>
              </div>

              <ChatPanel ref="chatPanel" v-show="hasSearched && viewMode === 'chat'" @busy="chatBusy = $event" />
              <SearchResults
                v-show="hasSearched && viewMode === 'search'"
                :results="searchResults"
                :query="lastSearchQuery"
                :loading="isSearching"
                :searched="hasSearched"
                :failed="searchFailed"
              />
            </div>
          </div>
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
    </div>

    <BaseModal
      :show="uploadOpen"
      title="上传文件"
      subtitle="添加到知识库，开始整理和检索。"
      size="lg"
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
