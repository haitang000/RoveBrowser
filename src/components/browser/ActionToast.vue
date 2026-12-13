<script setup lang="ts">
import { useBrowser } from "../../stores/browser";
import Icon from "../common/Icon.vue";

const b = useBrowser();
function reviewUpdate() {
  b.dismissToast();
  b.openSettings("about");
}
function undo() {
  b.undoBatch();
  b.dismissToast();
}
</script>
<template>
  <Transition name="toast" :css="b.animationOn('toast')">
    <div
      v-if="b.actionToast"
      class="toast action-toast"
      :data-theme="b.state.theme"
      role="status"
    >
      <div class="toast-surface">
        <Icon :name="b.actionToast.action === 'undoBatch' ? 'check' : 'bell'" :size="16" />
        <span class="toast-message">{{ b.message(b.actionToast.message) }}</span>
        <button
          v-if="b.actionToast.action === 'undoBatch'"
          class="toast-button action-toast-undo"
          type="button"
          @click="undo"
        >
          {{ b.t('撤销') }}
        </button>
        <button v-else-if="b.actionToast.action === 'updateReady'" class="toast-button" type="button" @click="reviewUpdate">
          {{ b.t('查看更新') }}
        </button>
      </div>
    </div>
  </Transition>
</template>
