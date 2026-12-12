<script setup lang="ts">
import { computed } from "vue";
import { useBrowser } from "../../stores/browser";
import Icon from "../common/Icon.vue";

const b = useBrowser();
const offer = computed(() => b.updateStatus.phase === "ready" ? b.updateStatus.offerId : undefined);
const label = computed(() => {
  const { phase, message } = b.updateStatus;
  if (phase === "checking") return b.t("正在检查更新…");
  if (phase === "downloading") {
    // Native reports either a percentage or bytes when the total is unknown.
    const progress = message.match(/[（(]([\d.]+\s*(?:%|[KMGT]?B))[）)]/i)?.[1];
    return b.t("正在下载更新") + (progress ? ` (${progress})` : "…");
  }
  if (offer.value) return b.t("更新已下载");
  if (b.updating) return b.message(message);
  return "";
});
</script>

<template>
  <Transition name="update">
    <div v-if="label" class="update-notice" aria-live="polite" :title="b.message(b.updateStatus.message)">
      <Icon v-if="offer" name="reload" :size="20" />
      <span v-else class="spinner" aria-hidden="true" />
      <div class="copy">
        <div>{{ label }}</div>
        <small v-if="offer">{{ b.t("重启以应用更新") }}</small>
      </div>
      <button v-if="offer" type="button" @click="b.installUpdate(offer)">{{ b.t("重启") }}</button>
    </div>
  </Transition>
</template>

<style scoped>
.update-notice {
  display: flex;
  flex: none;
  align-items: center;
  gap: 10px;
  margin: 4px 0;
  padding: 11px 14px;
  border-radius: var(--radius-field);
  background: color-mix(in srgb, var(--panel) 96%, var(--frame));
  color: var(--ink);
  font-size: 14px;
  line-height: 18px;
}
.copy { flex: 1; min-width: 0; }
.copy > div { overflow-wrap: anywhere; }
small { display: block; opacity: .68; font-size: 11px; line-height: 14px; }
button {
  flex: none;
  padding: 5px 10px;
  border-radius: 6px;
  color: white;
  background: #666fb0;
}
button:hover { background: #555e9e; }
.spinner {
  flex: none;
  width: 18px;
  height: 18px;
  border: 1.5px solid var(--accent);
  border-bottom-color: transparent;
  border-radius: 50%;
}
@media (prefers-reduced-motion: no-preference) {
  .spinner { animation: spin .85s linear infinite; }
  .update-enter-active, .update-leave-active { transition: opacity 150ms, transform 150ms var(--ease-out); }
  .update-enter-from, .update-leave-to { opacity: 0; transform: translateY(5px); }
}
@keyframes spin { to { transform: rotate(360deg); } }
</style>
