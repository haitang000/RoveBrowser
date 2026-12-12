<script setup lang="ts">
import { useBrowser } from "../../stores/browser";
import ExtensionIcon from "./ExtensionIcon.vue";

const b = useBrowser();
</script>

<template>
  <div v-if="!b.onboardingOpen && b.pinnedExtensions.length" class="pinned-extensions"
    role="group" :aria-label="b.t('已固定的扩展')" data-window-control>
    <button v-for="item in b.pinnedExtensions" :key="item.id" type="button" class="icon-button pinned-extension"
      :aria-label="item.name"
      :title="item.name + (!item.enabled ? ' · ' + b.t('已停用') : !item.hasPage ? ' · ' + b.t('此扩展没有可打开的页面') : '')"
      :disabled="!item.enabled || !item.hasPage" aria-haspopup="dialog"
      :aria-expanded="b.extensionMenuAnchor?.extensionId === item.id"
      @click="b.toggleExtensionMenu($event.currentTarget as HTMLElement, b.active?.id, item.id)">
      <ExtensionIcon :src="item.icon" :size="16" />
    </button>
  </div>
</template>
