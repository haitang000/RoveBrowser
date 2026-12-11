<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useBrowser } from "../../stores/browser";
import { displayFilePath, host, isHistoryUrl } from "../../lib/address";
import { isSettingsUrl } from "../../lib/settings";
import type { Tab } from "../../lib/types";
import Icon from "../common/Icon.vue";
import SpaceGlyph from "../common/SpaceGlyph.vue";
import Favorites from "./Favorites.vue";
import NowPlaying from "./NowPlaying.vue";
import TabMenu from "./TabMenu.vue";
import PinFolderMenu from "./PinFolderMenu.vue";
import SpaceDeck from "./SpaceDeck.vue";
import WorkspaceSwitcher from "./WorkspaceSwitcher.vue";
import SpaceCreatePage from "./SpaceCreatePage.vue";
import SpaceEditor from "./SpaceEditor.vue";
import { provideTabDrag } from "../../lib/tab-drag";
import { SPACE_SWIPE, settleFrames, type SwipeSurface } from "../../lib/space-swipe";
const b = useBrowser();
const splitAddress = computed(() => isSettingsUrl(b.active?.url) ? b.t("设置")
  : isHistoryUrl(b.active?.url) ? b.t("历史记录")
  : b.active?.url.startsWith("chrome-extension:") ? b.active.title || b.t("扩展")
  : displayFilePath(b.active?.url) || host(b.active?.url || "") || b.t("搜索或输入地址"));
const sidebar = ref<HTMLElement>();
const tabDrag = provideTabDrag(sidebar);
const spaceDeck = ref<InstanceType<typeof SpaceDeck>>();
const spaceName = ref<HTMLElement>();
const pageTrack = ref<HTMLElement>();
const editorSession = ref<number>();
const editorPull = ref(0);
const systemMotion = matchMedia("(prefers-reduced-motion: reduce)");
const editorBlocked = computed(() => b.browserMenuOpen || b.quitOpen || b.sidebarResizing || Boolean(b.peek || b.contextMenu));
let pageSlide: Animation | undefined;
let slideGeneration = 0, nextSession = 0;
let exitVelocity: number | undefined;
let pageWidth = 0;

function reducedMotion() { return systemMotion.matches || b.settings.reduceMotion; }
function presentedOffset(editing: boolean) {
  if (pageSlide && pageTrack.value) return new DOMMatrixReadOnly(getComputedStyle(pageTrack.value).transform).m41;
  return editing ? -pageWidth + editorPull.value : 0;
}
function stopPageSlide() {
  slideGeneration++;
  pageSlide?.cancel();
  pageSlide = undefined;
}
async function slidePage(from: number, velocity?: number) {
  stopPageSlide();
  const generation = slideGeneration;
  editorPull.value = 0;
  await nextTick();
  if (generation !== slideGeneration) return;
  const to = b.spaceEditor ? -pageWidth : 0;
  if (pageTrack.value && !reducedMotion() && !b.state.sidebarCollapsed && Math.abs(from - to) > 0.1) {
    const spring = velocity === undefined ? undefined : settleFrames(from - to, velocity, to);
    const slide = pageTrack.value.animate(spring?.frames ?? [
      { transform: `translateX(${from}px)` }, { transform: `translateX(${to}px)` },
    ], { duration: spring?.duration ?? SPACE_SWIPE.switchDuration, easing: spring ? "linear" : SPACE_SWIPE.ease, fill: "both" });
    pageSlide = slide;
    const startedAt = document.timeline.currentTime;
    if (startedAt !== null) slide.startTime = startedAt;
    try { await slide.finished; } catch { return; }
    if (generation !== slideGeneration) return;
    stopPageSlide();
  }
  if (!b.spaceEditor) editorSession.value = undefined;
}

function dismissEditor(restoreFocus: boolean) {
  b.closeSpaceEditor();
  if (restoreFocus) void nextTick(() => spaceName.value?.focus({ preventScroll: true }));
}
const editorSwipe: SwipeSurface = {
  geometry: () => ({ width: pageWidth, hasLeft: true, hasRight: false }),
  begin() {
    const shown = presentedOffset(true) + pageWidth;
    stopPageSlide();
    return shown;
  },
  move(pulled) { editorPull.value = reducedMotion() ? 0 : pulled; },
  settle(direction, velocity) {
    if (!b.spaceEditor) return;
    if (direction === -1) {
      exitVelocity = velocity;
      dismissEditor(true);
    } else void slidePage(presentedOffset(true), velocity);
  },
};
function wheel(event: WheelEvent) {
  spaceDeck.value?.wheel(event, b.spaceEditor && !editorBlocked.value ? editorSwipe : undefined);
}
watch(() => b.spaceEditor, (id, previous) => {
  const from = presentedOffset(Boolean(previous));
  const velocity = exitVelocity;
  exitVelocity = undefined;
  spaceDeck.value?.cancel();
  if (id) editorSession.value = ++nextSession;
  void slidePage(from, velocity);
}, { immediate: true });
watch(editorBlocked, (blocked) => { if (blocked) spaceDeck.value?.cancel(); });
function resetPageSlide() {
  stopPageSlide();
  editorPull.value = 0;
  if (!b.spaceEditor) editorSession.value = undefined;
}
watch(pageTrack, (track, _, onCleanup) => {
  pageWidth = track?.clientWidth ?? 0;
  if (!track) return;
  const observer = new ResizeObserver(() => {
    const width = track.clientWidth;
    if (width === pageWidth) return;
    pageWidth = width;
    spaceDeck.value?.cancel();
    resetPageSlide();
  });
  observer.observe(track);
  onCleanup(() => observer.disconnect());
}, { flush: "post" });
watch(() => b.settings.reduceMotion, resetPageSlide);
onMounted(() => systemMotion.addEventListener("change", resetPageSlide));
onBeforeUnmount(() => {
  stopPageSlide();
  systemMotion.removeEventListener("change", resetPageSlide);
});
function showMenu(e: MouseEvent, tab: Tab) {
  b.contextMenu = {
    x: e.clientX,
    y: e.clientY,
    tab,
  };
}
</script>
<template>
  <aside ref="sidebar" class="sidebar" :data-sidebar-density="b.settings.sidebarDensity" :aria-label="b.t('浏览器侧栏')" @wheel="wheel"
    @pointerdown="tabDrag.press" @lostpointercapture="tabDrag.captureLost">
    <template v-if="b.splitPartner">
      <div class="split-sidebar-top" data-window-drag data-chrome-motion="sidebar-toolbar">
        <button class="icon-button" :aria-label="b.t('收起侧栏')" :title="b.shortcutTitle(b.t('收起侧栏'), 'sidebar')"
          data-window-control @click="b.send({ type: 'sidebar' })">
          <Icon name="sidebar" :size="14" />
        </button>
      </div>
      <button class="address-field split-sidebar-address" :aria-label="b.t('搜索或输入地址')" data-chrome-motion="sidebar-address"
        :title="b.shortcutTitle(b.t('搜索或输入地址'), 'address')" @click="b.openCommand('edit', b.active?.id)">
        <span :key="b.active?.id" class="address-loading" :class="{ 'is-loading': b.active?.loading }" aria-hidden="true" />
        <span class="address-label">{{ splitAddress }}</span>
        <Icon name="settings" :size="13" />
      </button>
    </template>
    <SpaceCreatePage v-if="b.spaceCreation" />
    <div v-else class="sidebar-pages">
      <div ref="pageTrack" class="sidebar-page-track" :style="{ transform: b.spaceEditor ? `translateX(calc(-100% + ${editorPull}px))` : undefined }">
        <div class="sidebar-tabs-page" :inert="Boolean(b.spaceEditor)" :aria-hidden="Boolean(b.spaceEditor)">
          <div class="sidebar-header">
            <h1 ref="spaceName" class="space-name editable" :class="{compact: !b.settings.largeSpaceNames}" :title="b.t('{name} · 编辑空间', { name: b.space.name })" role="button" tabindex="0" @click="b.toggleSpaceEditor(b.space.id)" @keydown.enter.prevent="b.toggleSpaceEditor(b.space.id)">
              <SpaceGlyph v-if="b.space.icon" :icon="b.space.icon" :size="b.settings.largeSpaceNames ? 22 : 13" />
              <span>{{ b.space.name }}</span>
            </h1>
          </div>
          <Favorites />
          <SpaceDeck ref="spaceDeck" :blocked="b.overlay || Boolean(b.peek) || Boolean(b.contextMenu)" @menu="showMenu" />
          <NowPlaying />
        </div>
        <div v-if="editorSession" class="sidebar-editor-page" :inert="!b.spaceEditor" :aria-hidden="!b.spaceEditor">
          <SpaceEditor :key="editorSession" :inactive="!b.spaceEditor" @dismiss="dismissEditor" />
        </div>
      </div>
    </div>
    <WorkspaceSwitcher /><TabMenu v-if="!b.nativePopup" /><PinFolderMenu v-if="!b.nativePopup" />
  </aside>
</template>

<style scoped>
.sidebar-pages {
  flex: 1;
  min-height: 0;
  overflow: clip;
}
.sidebar-page-track {
  position: relative;
  height: 100%;
}
.sidebar-tabs-page,
.sidebar-editor-page {
  position: absolute;
  inset-block: 0;
  width: 100%;
  display: flex;
  flex-direction: column;
}
.sidebar-tabs-page { left: 0; }
.sidebar-editor-page { left: 100%; }
</style>
