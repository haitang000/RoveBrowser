<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { displayFilePath, host, isHistoryUrl } from "../../lib/address";
import { isSettingsUrl } from "../../lib/settings";
import type { Tab } from "../../lib/types";
import { useBrowser } from "../../stores/browser";
import Icon from "../common/Icon.vue";

const props = defineProps<{ pane?: Tab }>();
const b = useBrowser();
const tab = computed(() => props.pane ?? b.active);
const id = computed(() => tab.value?.id);
const reading = computed(() => Boolean(id.value && b.reader.id === id.value));
const waiting = computed(() => Boolean(id.value && b.reader.waiting === id.value));
const canRead = computed(() => id.value && (reading.value || waiting.value || b.reader.available.includes(id.value)));
const address = computed(() => isSettingsUrl(tab.value?.url) ? b.t("设置")
  : isHistoryUrl(tab.value?.url) ? b.t("历史记录")
  : tab.value?.url.startsWith("chrome-extension:") ? tab.value.title || b.t("扩展")
  : displayFilePath(tab.value?.url) || host(tab.value?.url || "") || (props.pane ? b.t("新标签页") : "Search or enter address"));
const extensionsOpen = computed(() => Boolean(
  b.extensionMenuAnchor && !b.extensionMenuAnchor.extensionId && b.extensionMenuAnchor.tabId === id.value,
));
const extensionTrigger = ref<HTMLButtonElement>();
watch(() => b.pinnedExtensions.length, () => {
  if (extensionsOpen.value && extensionTrigger.value) b.placeExtensionMenu(extensionTrigger.value, id.value);
}, { flush: "post" });

const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

function act(type: "back" | "forward" | "reload" | "reader", event?: MouseEvent) {
  b.send({ type, id: props.pane?.id });
  if (!event || reducedMotion.matches || b.settings.reduceMotion) return;

  const button = event.currentTarget as HTMLButtonElement;
  const icon = button.firstElementChild!;
  for (const animation of [...button.getAnimations(), ...icon.getAnimations()]) animation.cancel();
  button.animate([{ backgroundColor: "var(--navigation-press)" }, {}], {
    duration: 260, easing: "ease-out",
  });
  const direction = type === "back" ? -1 : 1;
  const pressed = type === "reload"
    ? "scale(.72)"
    : `translateX(${direction * 2.5}px) scale(.8)`;
  icon.animate([
    { transform: "none", easing: "ease-out" },
    { transform: pressed, offset: .22, easing: "cubic-bezier(.2, .8, .25, 1)" },
    { transform: "none" },
  ], { duration: 240 });
}
</script>

<template>
  <div :class="pane ? 'pane-header' : 'browser-toolbar'" :data-window-drag="pane ? '' : undefined">
    <nav class="browser-navigation" :aria-label="b.t('网页导航')" data-window-control>
      <button class="icon-button" :title="b.shortcutTitle(b.t('后退'), 'back')" :aria-label="b.t('后退')" @click="act('back', $event)">
        <Icon name="back" class="navigation-arrow navigation-back" :size="14" />
      </button>
      <button class="icon-button" :title="b.shortcutTitle(b.t('前进'), 'forward')" :aria-label="b.t('前进')" @click="act('forward', $event)">
        <Icon name="forward" class="navigation-arrow navigation-forward" :size="14" />
      </button>
      <button class="icon-button" :title="b.shortcutTitle(b.t('刷新'), 'reload')" :aria-label="b.t('刷新')"
        :aria-busy="tab?.loading || undefined" @click="act('reload', $event)">
        <span class="navigation-reload-icons" aria-hidden="true">
          <Icon name="reload" class="navigation-reload" :size="14" />
          <Icon name="spinner" class="reload-spinner" :size="14" />
        </span>
      </button>
    </nav>
    <button class="address-field" :aria-label="b.t('搜索或输入地址')" data-window-control
      :title="pane ? address : b.shortcutTitle(b.t('搜索或输入地址'), 'address')" @click="b.openCommand('edit', pane?.id)">
      <span :key="id" class="address-loading" :class="{ 'is-loading': tab?.loading }" aria-hidden="true" />
      <span class="address-label">{{ address }}</span>
      <Icon v-if="!pane" name="settings" :size="13" />
    </button>
    <div class="toolbar-actions" data-window-control>
      <button v-if="b.nativePopup && !b.onboardingOpen" ref="extensionTrigger" type="button" class="icon-button extension-menu-trigger"
        :class="{ chosen: extensionsOpen }" :aria-label="b.t('扩展')" :title="b.t('扩展')"
        aria-haspopup="dialog" :aria-expanded="extensionsOpen"
        @click="b.toggleExtensionMenu($event.currentTarget as HTMLElement, id)">
        <Icon name="extension" :size="15" />
      </button>
      <button v-if="canRead" class="icon-button reader-toggle" :class="{ chosen: reading }"
        :aria-label="reading ? b.t('退出阅读模式') : waiting ? b.t('取消阅读模式') : b.t('进入阅读模式')"
        :title="b.shortcutTitle(reading ? b.t('退出阅读模式') : b.t('阅读模式'), 'reader')"
        :aria-pressed="reading" :aria-busy="waiting || undefined" @click="act('reader')">
        <Icon :name="waiting ? 'spinner' : 'reader'" :size="14" />
      </button>
      <slot />
      <button v-if="pane" class="icon-button"
        :aria-label="b.t('关闭分屏')" :title="b.t('关闭分屏')"
        @click="b.send({ type: 'unsplit', keepRight: pane.id === b.active?.id })">
        <Icon name="close" :size="13" />
      </button>
    </div>
  </div>
</template>
