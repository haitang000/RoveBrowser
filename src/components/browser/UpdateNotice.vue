<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef, watch } from "vue";
import { useBrowser } from "../../stores/browser";
import Icon from "../common/Icon.vue";

const b = useBrowser();
const content = useTemplateRef<HTMLDivElement>("content");
// Measure the natural content height independently of the animated wrapper.
watch(content, (el, _, onCleanup) => {
  if (!el) return;
  const wrapper = el.parentElement!;
  const observer = new ResizeObserver(([entry]) => {
    wrapper.style.height = `${entry.borderBoxSize[0].blockSize}px`;
  });
  observer.observe(el, { box: "border-box" });
  onCleanup(() => observer.disconnect());
});
const showCurrent = ref(false);
const ring = useTemplateRef<SVGSVGElement>("ring");
const check = "M17 5 C14 8 11 11 8 14 C6.5 12.5 5 11 3 9";

// Two cubic segments meet at the bottom of the arc, then form the elbow of the tick.
function arcPath(halfAngle: number) {
  const x = 9 * Math.sin(halfAngle);
  const y = 9 * Math.cos(halfAngle);
  const handle = 12 * Math.tan(halfAngle / 4);
  const cx = x - handle * Math.cos(halfAngle);
  const cy = y + handle * Math.sin(halfAngle);
  return `M${10 + x} ${10 + y} C${10 + cx} ${10 + cy} ${10 + handle} 19 10 19 C${10 - handle} 19 ${10 - cx} ${10 + cy} ${10 - x} ${10 + y}`;
}

const animateCheckmark = computed(() => b.animationOn("updateCheckmark") && !b.settings.reduceMotion);
watch([showCurrent, animateCheckmark], async ([current, enabled], _, onCleanup) => {
  const svg = ring.value;
  const arc = svg?.querySelector(".indeterminate");
  if (!current || !enabled || !svg || !arc || matchMedia("(prefers-reduced-motion: reduce)").matches ||
      !CSS.supports("d", 'path("M0 0")')) return;

  // The ring may be static even when the checkmark animation is enabled.
  const style = getComputedStyle(arc);
  const span = parseFloat(style.strokeDasharray) - parseFloat(style.strokeDashoffset);
  const matrix = new DOMMatrix(getComputedStyle(svg).transform);
  const angle = Math.atan2(matrix.b, matrix.a) * 180 / Math.PI + span * 1.8 - 90;
  const remaining = (360 - angle) % 360;
  const duration = 360 + remaining * 0.8;
  await nextTick();
  const path = svg.querySelector("path");
  if (!path || !showCurrent.value || !animateCheckmark.value) return;
  const turn = svg.animate([{ transform: `rotate(${-remaining}deg)` }, { transform: "rotate(0deg)" }],
    { duration, easing: "cubic-bezier(.25,.6,.3,1)" });
  const morph = path.animate([{ d: `path("${arcPath(span * Math.PI / 100)}")` }, { d: `path("${check}")` }],
    { duration, easing: "cubic-bezier(.4,0,.2,1)" });
  onCleanup(() => { turn.cancel(); morph.cancel(); });
});
watch(() => b.updateStatus, ({ phase }, _, onCleanup) => {
  showCurrent.value = phase === "current" || phase === "ahead";
  if (!showCurrent.value) return;
  const timer = window.setTimeout(() => { showCurrent.value = false; }, 3000);
  onCleanup(() => window.clearTimeout(timer));
});
const offer = computed(() => b.updateStatus.phase === "ready" ? b.updateStatus.offerId : undefined);
// Native reports bytes instead of a percentage when the total is unknown.
const progress = computed(() => b.updateStatus.phase === "downloading"
  ? b.updateStatus.message.match(/[（(]([\d.]+\s*(?:%|[KMGT]?B))[）)]/i)?.[1]
  : undefined);
const percent = computed(() => progress.value?.endsWith("%") ? parseFloat(progress.value) : undefined);
const label = computed(() => {
  const { phase, message } = b.updateStatus;
  if (showCurrent.value) return b.t("已是最新版本");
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
  <Transition name="sidebar-card" :css="b.animationOn('updateNotice')">
    <div v-if="label" class="sidebar-card-slot">
      <div class="update-notice">
        <div ref="content" class="update-content" aria-live="polite" :title="b.message(b.updateStatus.message)">
          <Icon v-if="offer" name="reload" :size="20" />
          <svg v-else ref="ring" class="update-ring" :class="{ complete: showCurrent }" viewBox="0 0 20 20"
            :role="percent == null ? undefined : 'progressbar'" :aria-hidden="percent == null"
            :aria-label="b.t('正在下载更新')" :aria-valuenow="percent">
            <path v-if="showCurrent" :d="check" stroke-linecap="round" stroke-linejoin="round" />
            <template v-else>
              <circle cx="10" cy="10" r="9" :opacity="percent == null ? 0 : 0.2" />
              <circle cx="10" cy="10" r="9" pathLength="100" stroke-dasharray="100" :class="{ indeterminate: percent == null }"
                stroke-linecap="round" :stroke-dashoffset="100 - (percent ?? 75)" />
            </template>
          </svg>
          <div class="copy">
            <div>{{ label }}</div>
            <small v-if="offer">{{ b.t("重启以应用更新") }}</small>
          </div>
          <button v-if="offer" type="button" @click="b.installUpdate(offer)">{{ b.t("重启") }}</button>
        </div>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.update-notice {
  overflow: clip;
  border-radius: var(--radius-field);
  background: color-mix(in srgb, var(--panel) 96%, var(--frame));
}
.update-content {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 11px 14px;
  color: var(--ink);
  font-size: 14px;
  line-height: 18px;
}
.update-content > svg { color: var(--accent); }
.copy { flex: 1; min-width: 0; }
.copy > div { overflow-wrap: anywhere; }
small { display: block; opacity: .68; font-size: 11px; line-height: 14px; }
button {
  flex: none;
  padding: 5px 10px;
  border-radius: 6px;
  color: var(--surface);
  background: var(--accent);
}
button:hover { background: color-mix(in srgb, var(--accent) 90%, var(--ink)); }
.update-ring {
  flex: none;
  width: 18px;
  height: 18px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.6;
}
@media (prefers-reduced-motion: no-preference) {
  :global(:root:not([data-reduce-motion="true"]) .update-notice) {
    transition: height var(--motion-standard) var(--ease-out);
  }
  .update-ring:not(.complete) { animation: spin .65s linear infinite; }
  .update-ring .indeterminate { animation: stretch 1.2s ease-in-out infinite; }
  .update-ring circle { transition: stroke-dashoffset 280ms var(--ease-out), opacity 200ms ease-out; }
}
@keyframes spin { to { transform: rotate(360deg); } }
@keyframes stretch {
  0%, 100% { stroke-dasharray: 40 100; }
  50% { stroke-dasharray: 100 100; }
}
</style>
