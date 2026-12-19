<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useBrowser } from "../../stores/browser";
import Icon from "../common/Icon.vue";
import SpaceGlyph from "../common/SpaceGlyph.vue";
import BrowserMenu from "./BrowserMenu.vue";
import { useTabDrag } from "../../lib/tab-drag";

const b = useBrowser();
const trigger = ref<HTMLButtonElement>();
// Keep the drag source and drop targets in the shell WebView on Windows.
const dragMenuOpen = useTabDrag()?.menuOpen;

function syncAnchor() {
  const rect = trigger.value?.getBoundingClientRect();
  if (!rect) return;
  const { x, y, width, height } = rect;
  const anchor = b.browserMenuAnchor;
  if (anchor && x === anchor.x && y === anchor.y && width === anchor.width && height === anchor.height) return;
  b.browserMenuAnchor = { x, y, width, height };
}
function toggleMenu() {
  if (b.browserMenuOpen) { b.browserMenuOpen = false; return; }
  syncAnchor();
  b.commandOpen = false;
  b.settingsOpen = false;
  b.deskOpen = false;
  b.contextMenu = undefined;
  b.closeSpaceEditor();
  b.closeDownloads();
  b.browserMenuOpen = true;
}
let observer: ResizeObserver;
watch(() => dragMenuOpen?.value, (open) => { if (open) syncAnchor(); });
watch(() => [b.downloadsOpen, b.state.sidebarCollapsed, b.state.sidebarWidth], syncAnchor, { flush: "post" });
onMounted(() => {
  observer = new ResizeObserver(syncAnchor);
  if (trigger.value?.parentElement) observer.observe(trigger.value.parentElement);
  window.addEventListener("resize", syncAnchor);
  syncAnchor();
});
onBeforeUnmount(() => {
  observer?.disconnect();
  window.removeEventListener("resize", syncAnchor);
});
</script>

<template>
  <footer class="workspace-switcher">
    <div v-if="!b.inPrivate && b.settings.workspaceNumberHints && b.workspaceHints && !b.overlay && !b.tabSwitcher && !b.quitOpen"
      class="workspace-hints" aria-hidden="true">
      <span v-for="(space, index) in b.state.spaces.slice(0, 9)" :key="space.id"
        class="workspace-hint" :class="{ 'is-current': space.id === b.state.activeSpace }" :data-space-id="space.id">
        <SpaceGlyph v-if="space.icon" :icon="space.icon" :size="15" />
        <Icon v-else name="spaces" :size="15" />
        <kbd>{{ index + 1 }}</kbd>
      </span>
    </div>
    <button
      ref="trigger"
      class="icon-button browser-menu-trigger"
      :class="{ active: b.browserMenuOpen || dragMenuOpen || b.downloadsOpen || b.activeDownloads }"
      :title="b.activeDownloads ? b.t('浏览器菜单 · {count} 个下载进行中', { count: b.activeDownloads }) : b.t('浏览器菜单')"
      :aria-label="b.t('浏览器菜单')"
      :aria-description="b.activeDownloads ? b.t('{count} 个下载进行中', { count: b.activeDownloads }) : undefined"
      aria-haspopup="menu"
      :aria-expanded="b.browserMenuOpen || dragMenuOpen"
      :aria-controls="dragMenuOpen ? 'browser-menu-drop-targets' : 'browser-menu'"
      @click="toggleMenu"
      @keydown.down.prevent="!b.browserMenuOpen && toggleMenu()"
    >
      <Icon name="more" :size="15" />
      <span v-if="b.activeDownloads" class="downloads-badge" aria-hidden="true">{{ b.activeDownloads }}</span>
    </button>
    <button
      class="icon-button"
      :title="b.shortcutTitle(b.t('全部标签页'), 'desk')"
      :aria-label="b.t('全部标签页')"
      @click="b.deskOpen = true"
    ><Icon name="grid" :size="14" /></button>
    <BrowserMenu v-if="!b.inPrivate" drop-targets-only :drop-menu-open="dragMenuOpen" />
  </footer>
</template>

<style scoped>
.workspace-switcher { position: relative; }
.workspace-hints {
  position: absolute;
  z-index: 2;
  bottom: 100%;
  inset-inline: 4px;
  display: flex;
  flex-wrap: wrap;
  gap: 2px;
  padding: 4px;
  border: 1px solid var(--separator);
  border-radius: 8px;
  background: var(--surface);
  box-shadow: 0 2px 6px var(--shadow);
  pointer-events: none;
}
.workspace-hint {
  position: relative;
  width: 22px;
  height: 24px;
  border-radius: 4px;
  display: grid;
  place-items: center;
}
.workspace-hint.is-current { background: var(--selected); }
.workspace-hint kbd {
  position: absolute;
  right: 0;
  bottom: -1px;
  min-width: 12px;
  text-align: center;
  border: 1px solid var(--separator);
  border-radius: 4px;
  background: var(--surface);
  font: inherit;
  font-size: 10px;
  font-weight: 600;
  line-height: 12px;
}
</style>
