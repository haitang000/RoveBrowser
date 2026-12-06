<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useBrowser } from "../../stores/browser";
import Favicon from "../common/Favicon.vue";
import Icon from "../common/Icon.vue";
import SpaceGlyph from "../common/SpaceGlyph.vue";
import { tabDisplayTitle } from "../../lib/tab-meta";
import { frameOf } from "../../lib/space-look";
const b = useBrowser(),
  query = ref(""),
  input = ref<HTMLInputElement>();
const material = computed(() => {
  const frame = frameOf(b.space, b.state.theme, false);
  const start = frame.custom ? frame.start : "var(--frame)";
  return {
    "--desk-tint-start": start,
    "--desk-tint-end": frame.end ?? start,
    "--desk-tint-angle": `${frame.cssAngle}deg`,
  };
});
// Native pages live in separate WebView2 controllers. Bring their existing
// snapshots into this renderer so backdrop-filter can soften the page beneath.
const backdropTabs = computed(() => [b.active?.id, b.active?.splitWith]);
const backdropBounds = computed(() => ({
  left: `${b.popupArea.x}px`, top: `${b.popupArea.y}px`,
  width: `${b.popupArea.width}px`, height: `${b.popupArea.height}px`,
}));
const spaces = computed(() =>
  b.state.spaces.map((s) => ({
    ...s,
    tabs: b.state.tabs.filter(
      (t) =>
        t.spaceId === s.id &&
        `${tabDisplayTitle(t, b.language)} ${t.title} ${t.url}`.toLowerCase().includes(query.value.toLowerCase()),
    ),
  })),
);
/** A split half may be a live tab or the card's own tab; either way a rename wins. */
function titleFor(id: string, fallback: string) {
  const tab = b.state.tabs.find((x) => x.id === id);
  return tab ? tabDisplayTitle(tab, b.language) : fallback;
}
watch(
  () => b.deskOpen,
  async (open) => {
    if (open) {
      b.send({ type: "thumbnails" });
      query.value = "";
      await nextTick();
      input.value?.focus();
    }
  },
);
</script>
<template>
  <Transition name="desk"
    ><section
      v-if="b.deskOpen"
      class="desk"
      :style="material"
      role="dialog"
      aria-modal="true"
      :aria-label="b.t('全部标签页')"
      @keydown.esc="b.deskOpen = false"
    >
      <div v-if="b.native" class="desk-backdrop" :style="backdropBounds" aria-hidden="true">
        <div v-for="(id, pane) in backdropTabs.filter(Boolean)" :key="pane" class="desk-backdrop-pane">
          <img v-if="id && b.thumbnails[id]" :src="b.thumbnails[id]" alt="" draggable="false" />
        </div>
      </div>
      <div class="desk-tools">
        <div class="desk-search">
          <Icon name="search" /><input
            ref="input"
            v-model="query"
            placeholder="Search all tabs"
            :aria-label="b.t('搜索全部标签页')"
          />
        </div>
        <button
          class="icon-button"
          :aria-label="b.t('关闭全部标签页视图')"
          @click="b.deskOpen = false"
        >
          <Icon name="close" />
        </button>
      </div>
      <div class="desk-spaces">
        <section
          v-for="s in spaces"
          :key="s.id"
          class="desk-space"
          @dragover.prevent
          @drop.prevent="
            b.send({
              type: 'move',
              id: $event.dataTransfer?.getData('text/era-tab'),
              spaceId: s.id,
            });
            b.dragging = false;
          "
        >
          <h2>
            <SpaceGlyph v-if="s.icon" :icon="s.icon" :size="22" />
            <span>{{ s.name }}</span> <small>{{ s.tabs.length }} tabs</small>
          </h2>
          <div class="desk-cards">
            <button
              v-for="t in s.tabs"
              :key="t.id"
              class="desk-card"
              :class="{ chosen: t.id === b.state.activeTab }"
              draggable="true"
              @dragstart="$event.dataTransfer?.setData('text/era-tab', t.id)"
              @mousedown.middle.prevent
              @auxclick.middle.prevent.stop="
                b.send({ type: 'close', id: t.id })
              "
              @click="
                b.send({ type: 'activate', id: t.id });
                b.deskOpen = false;
              "
            >
              <div
                class="desk-thumbnail"
                :class="{
                  'has-snapshot':
                    b.thumbnails[t.id] || b.thumbnails[t.splitWith || ''],
                  'split-snapshot': t.splitWith,
                }"
              >
                <template
                  v-for="id in [t.id, ...(t.splitWith ? [t.splitWith] : [])]"
                  :key="id"
                >
                  <img
                    v-if="b.thumbnails[id]"
                    class="tab-snapshot"
                    :src="b.thumbnails[id]"
                :alt="b.t('{name} 的真实网页缩略图', { name: titleFor(id, t.title) })"
                    draggable="false"
                  />
                  <div v-else class="snapshot-empty">
                    <Favicon
                      :url="b.state.tabs.find((x) => x.id === id)?.url || t.url"
                    /><span>{{
                      titleFor(id, t.title)
                    }}</span
                    ><small>{{
                      t.url === "era://newtab"
                        ? "Rove"
                        : b.native
                          ? b.t('尚无网页快照')
                          : b.t('界面预览')
                    }}</small>
                  </div>
                </template>
              </div>
              <div class="desk-caption">
                <Favicon :url="t.url" /><span>{{ tabDisplayTitle(t, b.language) }}</span>
              </div>
            </button>
          </div>
          <p v-if="!s.tabs.length" class="empty-space">
            {{ query ? b.t('没有匹配的标签页') : b.t('拖动标签页到此工作区') }}
          </p>
        </section>
      </div>
    </section></Transition
  >
</template>
