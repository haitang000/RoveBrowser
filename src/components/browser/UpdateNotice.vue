<script setup lang="ts">
import { computed } from "vue";
import { useBrowser } from "../../stores/browser";
import Icon from "../common/Icon.vue";

const b = useBrowser();
const offer = computed(() => b.updateStatus.phase === "ready" ? b.updateStatus.offerId : undefined);
// Native reports bytes instead of a percentage when the total is unknown.
const progress = computed(() => b.updateStatus.phase === "downloading"
  ? b.updateStatus.message.match(/[（(]([\d.]+\s*(?:%|[KMGT]?B))[）)]/i)?.[1]
  : undefined);
const percent = computed(() => progress.value?.endsWith("%") ? parseFloat(progress.value) : undefined);
const label = computed(() => {
  const { phase, message } = b.updateStatus;
  if (phase === "checking") return b.t("正在检查更新…");
  if (phase === "downloading") {
    return b.t("正在下载更新") + (progress.value ? ` (${progress.value})` : "…");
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
      <svg v-else class="update-ring" viewBox="0 0 20 20"
        :role="percent == null ? undefined : 'progressbar'" :aria-hidden="percent == null"
        :aria-label="b.t('正在下载更新')" :aria-valuenow="percent">
        <circle cx="10" cy="10" r="9" :opacity="percent == null ? 0 : 0.2" />
        <circle cx="10" cy="10" r="9" pathLength="100" stroke-dasharray="100"
          stroke-linecap="round" :stroke-dashoffset="100 - (percent ?? 75)" />
      </svg>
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
.update-ring {
  flex: none;
  width: 18px;
  height: 18px;
  fill: none;
  stroke: var(--accent);
  stroke-width: 1.6;
}
@media (prefers-reduced-motion: no-preference) {
  .update-ring { animation: spin .85s linear infinite; }
  .update-ring circle { transition: stroke-dashoffset 280ms var(--ease-out), opacity 200ms ease-out; }
  .update-enter-active, .update-leave-active { transition: opacity 150ms, transform 150ms var(--ease-out); }
  .update-enter-from, .update-leave-to { opacity: 0; transform: translateY(5px); }
}
@keyframes spin { to { transform: rotate(360deg); } }
</style>
