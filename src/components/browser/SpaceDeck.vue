<script setup lang="ts">
// Ported from Zigzag SidebarView.transitionList/handleSwipe/settleHome.
// Copyright 2026 Zigao Wang, Apache-2.0; modified for Vue and Web Animations.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useBrowser } from "../../stores/browser";
import { SPACE_SWIPE, settleFrames, swipeCoasting, swipeLanding, swipeNewImpulse, swipeOffset, swipeOffsetVelocity, swipeReleaseDelay, swipeTravel, swipeVelocity, type SwipeSample, type SwipeSurface } from "../../lib/space-swipe";
import type { Tab } from "../../lib/types";
import SpaceList from "./SpaceList.vue";

const props = defineProps<{ blocked: boolean }>();
const emit = defineEmits<{ menu: [event: MouseEvent, tab: Tab] }>();
const b = useBrowser(), viewport = ref<HTMLElement>(), track = ref<HTMLElement>();
const center = ref(b.state.activeSpace), width = ref(240), offset = ref(0);
const panes = ref([{ id: center.value, slot: 0 }]);
const tracking = ref(false), settling = ref(false);
const createProgress = ref(0);
const canPullToCreate = computed(() => !props.blocked && b.state.spaces.length < 16
  && index.value >= 0 && index.value === b.state.spaces.length - 1);
const scroll = new Map<string, number>();
const motion = matchMedia("(prefers-reduced-motion: reduce)");
const systemReduced = ref(motion.matches);
const enabled = computed(() => b.animationOn("spaceSwitch"));
const reduced = computed(() => !enabled.value || systemReduced.value || b.settings.reduceMotion);
let phase: "idle" | "deciding" | "scrolling" | "tracking" | "finished" = "idle";
let trackedSurface: SwipeSurface | undefined;
let formReleasedAt = -Infinity;
let switchedThisContact = false;
let lastEvent = -Infinity, lastDeltaX = 0, accumX = 0, accumY = 0, travel = 0;
let samples: SwipeSample[] = [], release: ReturnType<typeof setTimeout> | undefined;
let animations: Animation[] = [], generation = 0, observer: ResizeObserver | undefined;
const index = computed(() => b.state.spaces.findIndex((s) => s.id === center.value));
function geometry() { return { width: width.value, hasLeft: index.value > 0, hasRight: index.value + 1 < b.state.spaces.length }; }
function remember(id: string, top: number) { scroll.set(id, top); }
function clearRelease() { clearTimeout(release); release = undefined; }

/** Read the compositor's presentation value before cancelling an interrupted slide. */
function interrupt() {
  // During tracking Vue may not have painted the latest packet yet. Only an
  // active compositor animation needs a presentation read.
  const shown = animations.length && track.value ? new DOMMatrixReadOnly(getComputedStyle(track.value).transform).m41 : offset.value;
  generation++;
  animations.forEach((a) => a.cancel());
  animations = [];
  settling.value = false;
  offset.value = shown;
  return shown;
}

async function settle(from: number, velocity?: number, switching = false) {
  const ticket = ++generation;
  settling.value = true;
  offset.value = 0;
  if (!enabled.value || (reduced.value && !switching)) {
    panes.value = [{ id: center.value, slot: 0 }];
    settling.value = false;
    return;
  }
  await nextTick();
  if (ticket !== generation || !track.value) return;
  if (reduced.value) {
    // Same-place cross-fade: reduced motion never translates either list.
    animations = Array.from(track.value.children).map((pane) => {
      const incoming = pane.getAttribute("data-pane-space") === center.value;
      return pane.animate({ opacity: incoming ? [0, 1] : [1, 0] }, {
        duration: SPACE_SWIPE.reducedDuration * (incoming ? 1 : 0.6), fill: "both", easing: SPACE_SWIPE.ease,
      });
    });
  } else if (Math.abs(from) > 0.1) {
    const spring = velocity === undefined ? null : settleFrames(from, velocity);
    animations = [track.value.animate(spring?.frames || [
      { transform: `translateX(${from}px)` }, { transform: "translateX(0px)" },
    ], { duration: spring?.duration ?? SPACE_SWIPE.switchDuration, easing: spring ? "linear" : SPACE_SWIPE.ease, fill: "both" })];
    if (velocity === undefined) {
      const outgoing = Array.from(track.value.children).find((pane) => pane.getAttribute("data-pane-space") !== center.value);
      if (outgoing) animations.push(outgoing.animate({ opacity: [1, 0] }, { duration: 180, fill: "both", easing: SPACE_SWIPE.ease }));
    }
  }
  // Start on the current timeline sample. Leaving WAAPI's start pending adds
  // another compositor frame after the release detector has already fired.
  const startedAt = document.timeline.currentTime;
  if (startedAt !== null) animations.forEach((animation) => { animation.startTime = startedAt; });
  void Promise.all(animations.map((a) => a.finished)).then(() => {
    if (ticket !== generation) return;
    panes.value = [{ id: center.value, slot: 0 }];
    animations.forEach((a) => a.cancel());
    animations = [];
    settling.value = false;
  }).catch(() => { /* A newer gesture owns the presentation now. */ });
}

async function switchTo(id: string, velocity?: number, send = false) {
  if (id === center.value) return;
  const targetIndex = b.state.spaces.findIndex((s) => s.id === id);
  if (targetIndex < 0) return;
  clearRelease();
  const side = targetIndex < index.value ? -1 : 1;
  const shown = interrupt();
  const neighbor = panes.value.find((p) => p.id === id);
  const from = neighbor ? neighbor.slot * width.value + shown : side * width.value + shown;
  panes.value = [{ id: center.value, slot: -side }, { id, slot: 0 }];
  center.value = id;
  // Only continuous pixel swipes participate in the contact lock.
  switchedThisContact = send && velocity !== undefined;
  createProgress.value = 0;
  phase = "finished";
  trackedSurface = undefined;
  tracking.value = false;
  // Submit the compositor slide before native page activation/color updates can do work.
  await settle(from, velocity, true);
  if (send && center.value === id) b.send({ type: "space", id });
}

function neighbors() {
  panes.value = b.state.spaces.slice(Math.max(0, index.value - 1), index.value + 2)
    .map((s) => ({ id: s.id, slot: b.state.spaces.indexOf(s) - index.value }));
}
const tabs: SwipeSurface = {
  geometry,
  begin() {
    const shown = interrupt();
    neighbors();
    tracking.value = true;
    return shown;
  },
  move(pulled) { offset.value = reduced.value ? 0 : pulled; },
  settle(direction, velocity) {
    tracking.value = false;
    const target = b.state.spaces[index.value + direction];
    if (direction && target) void switchTo(target.id, velocity, true);
    else void settle(interrupt(), velocity);
  },
  step(direction) {
    const target = b.state.spaces[index.value + direction];
    if (target) void switchTo(target.id, undefined, true);
  },
};
function finish(cancelled = false, releaseTime = lastEvent) {
  clearRelease();
  if (phase !== "tracking" || !trackedSurface) return;
  const surface = trackedSurface;
  const create = !cancelled && createProgress.value === 1 && canPullToCreate.value;
  createProgress.value = 0;
  trackedSurface = undefined;
  phase = "finished";
  if (create) {
    tracking.value = false;
    b.openSpaceCreation();
    return;
  }
  // With a physical release, a pause before lifting must discard stale flick velocity.
  const velocity = cancelled ? 0 : swipeVelocity(samples, releaseTime);
  const bounds = surface.geometry();
  const direction = cancelled ? 0 : swipeLanding(swipeOffset(travel, bounds), velocity, bounds.width);
  surface.settle(direction, swipeOffsetVelocity(travel, velocity, bounds));
}
function cancel() {
  clearRelease();
  if (phase === "tracking") finish(true);
  phase = "finished";
}
function begin() { phase = "deciding"; accumX = 0; accumY = 0; samples = []; clearRelease(); }
function followsContact() {
  return createProgress.value > 0 || (trackedSurface !== undefined && trackedSurface !== tabs);
}

watch(() => b.touchpadDown, (down) => {
  if (down) {
    switchedThisContact = false;
    formReleasedAt = -Infinity;
    if (followsContact()) clearRelease();
    else if (phase !== "tracking") phase = "idle";
  } else if (followsContact()) {
    formReleasedAt = performance.now() / 1000;
    finish(false, formReleasedAt);
  } else if (b.settings.oneSpacePerSwipe && trackedSurface === tabs) {
    finish();
  }
}, { flush: "sync" });

function wheel(event: WheelEvent, alternate?: SwipeSurface) {
  if ((!alternate && props.blocked) || b.state.sidebarCollapsed || event.ctrlKey || event.metaKey || event.altKey) { cancel(); return; }
  const surface = alternate ?? tabs;
  if (trackedSurface && trackedSurface !== surface) cancel();
  const bounds = surface.geometry();
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? bounds.width : 1;
  // DOM deltas describe scrolling; NSEvent deltas describe the list's movement.
  const dx = -(event.shiftKey && !event.deltaX ? event.deltaY : event.deltaX) * unit;
  const dy = (event.shiftKey && !event.deltaX ? 0 : event.deltaY) * unit;
  if (!dx && !dy) return;
  const now = performance.now() / 1000, gap = now - lastEvent;
  // Without contact reports, require a break in the wheel stream. A renewed
  // impulse alone may just be the second half of a long swipe.
  if (b.touchpadDown === undefined && gap > SPACE_SWIPE.wheelTurnGap) switchedThisContact = false;
  // Even in continuous mode, reaching the end cannot also start creation.
  if (switchedThisContact && !alternate && event.deltaMode === 0
    && (b.settings.oneSpacePerSwipe || (!bounds.hasRight && dx < 0))) {
    lastEvent = now;
    if (Math.abs(dx) > Math.abs(dy)) event.preventDefault();
    return;
  }
  // Measure inertia from lift, even if the fingers paused before releasing.
  if (now - formReleasedAt <= SPACE_SWIPE.wheelTurnGap && event.deltaMode === 0 && !event.shiftKey && Math.abs(dx) > Math.abs(dy)) {
    formReleasedAt = now;
    event.preventDefault();
    return;
  }
  const reversed = phase === "finished" && dx * accumX < 0 && Math.abs(dx) >= SPACE_SWIPE.axisLock;
  const precise = event.deltaMode === 0;
  const renewed = precise && phase === "finished" && Math.abs(dx) > Math.abs(dy)
    && (swipeNewImpulse(dx, lastDeltaX)
      || (gap * 1000 > swipeReleaseDelay(samples) && Math.abs(dx) >= SPACE_SWIPE.axisLock && Math.abs(dx) >= Math.abs(lastDeltaX)));
  const holding = b.touchpadDown && followsContact();
  if ((!holding && gap > SPACE_SWIPE.wheelTurnGap) || phase === "idle" || reversed || renewed) {
    if (phase === "tracking") finish();
    begin();
  }
  lastEvent = now;
  lastDeltaX = dx;
  if (phase === "scrolling") return;
  if (phase === "finished") { if (Math.abs(dx) > Math.abs(dy)) event.preventDefault(); return; }
  accumX += dx; accumY += dy;
  if (phase === "deciding") {
    if (Math.abs(accumY) >= SPACE_SWIPE.axisLock && Math.abs(accumY) > Math.abs(accumX)) { phase = "scrolling"; return; }
    if (Math.abs(accumX) < SPACE_SWIPE.axisLock || Math.abs(accumX) <= Math.abs(accumY)) {
      if (Math.abs(dx) > Math.abs(dy)) event.preventDefault();
      return;
    }
    if (event.deltaMode !== 0) {
      phase = "finished";
      if (surface.step) {
        event.preventDefault();
        surface.step(accumX > 0 ? -1 : 1);
      }
      return;
    }
    const shown = surface.begin();
    travel = swipeTravel(shown, bounds) + accumX;
    samples = [{ time: now, dx: accumX }];
    phase = "tracking";
    trackedSurface = surface;
  } else {
    travel += dx;
    samples.push({ time: now, dx });
    // Keep enough packets to distinguish deceleration from a single noisy delta;
    // swipeVelocity still limits release speed to its own 80ms time window.
    samples = samples.filter((s, i) => samples.length - i <= 5 || now - s.time <= SPACE_SWIPE.velocityWindow);
  }
  event.preventDefault();
  const pulled = swipeOffset(travel, bounds);
  surface.move(pulled);
  // Count only this gesture, excluding any interrupted rubber-band animation.
  const share = surface === tabs && !switchedThisContact && canPullToCreate.value && !event.shiftKey && b.touchpadDown !== false
    && event.deltaMode === 0 && accumX < 0 && bounds.width > 0
    ? -accumX / (bounds.width * SPACE_SWIPE.createShare) : 0;
  // A small reversal at the threshold shouldn't repeatedly replay the pop.
  createProgress.value = share >= 1 || (createProgress.value === 1 && share >= 0.92) ? 1 : share;
  if (alternate && b.touchpadDown) return;
  if (createProgress.value > 0) {
    clearRelease();
    // Only hosts without touchpad contact reports infer release from silence.
    if (b.touchpadDown === undefined) release = setTimeout(() => finish(), SPACE_SWIPE.createReleaseDelay);
    return;
  }
  // Coasting releases both a successful swipe and a spring home. At the edges
  // there is no target space; its inertia must not keep stretching the list.
  if (swipeCoasting(samples)
    || (bounds.width > 0 && Math.abs(pulled) >= bounds.width && swipeLanding(pulled, swipeVelocity(samples, now), bounds.width))) {
    finish();
    return;
  }
  clearRelease();
  release = setTimeout(() => finish(), swipeReleaseDelay(samples));
}

function reset() {
  cancel(); interrupt(); phase = "idle"; tracking.value = false;
  offset.value = 0; panes.value = [{ id: center.value, slot: 0 }];
}
function motionChanged() { systemReduced.value = motion.matches; reset(); }
watch([enabled, () => b.settings.reduceMotion], reset);
// Preserve the pull as the tabs slide out, then restore them offscreen.
watch(() => b.spaceCreation, (draft) => { if (!draft) reset(); });
function visibilityChanged() { if (document.hidden) cancel(); }
watch(() => b.state.activeSpace, (id) => { if (id !== center.value) void switchTo(id); });
watch(() => props.blocked || b.state.sidebarCollapsed, (blocked) => { if (blocked) cancel(); });
onMounted(() => {
  observer = new ResizeObserver(() => {
    const measured = viewport.value?.closest(".sidebar")?.getBoundingClientRect().width;
    if (measured && measured !== width.value) { reset(); width.value = measured; }
  });
  if (viewport.value) observer.observe(viewport.value);
  motion.addEventListener("change", motionChanged);
  window.addEventListener("blur", cancel);
  document.addEventListener("visibilitychange", visibilityChanged);
});
onBeforeUnmount(() => {
  clearRelease(); generation++; observer?.disconnect(); animations.forEach((a) => a.cancel());
  motion.removeEventListener("change", motionChanged); window.removeEventListener("blur", cancel);
  document.removeEventListener("visibilitychange", visibilityChanged);
});
defineExpose({ wheel, cancel });
</script>

<template>
  <div ref="viewport" class="space-viewport" :class="{ 'space-tracking': tracking, 'space-settling': settling, 'space-reduced': reduced }">
    <div class="space-feather" :style="{ maskPosition: `${Math.min(100, createProgress * 300)}% 0` }">
      <div ref="track" class="space-track" :style="{ transform: `translateX(${offset}px)` }">
        <SpaceList v-for="pane in panes" :key="pane.id" :space-id="pane.id" :saved-scroll="scroll.get(pane.id) || 0"
          :data-pane-space="pane.id" :inert="pane.id !== b.state.activeSpace" :aria-hidden="pane.id !== b.state.activeSpace"
          :style="{ transform: reduced ? 'none' : `translateX(${pane.slot * width}px)` }"
          @scroll="remember" @menu="(e, t) => emit('menu', e, t)" />
      </div>
    </div>
    <Transition name="pull" :css="!reduced">
      <div v-if="createProgress" class="space-create-pull" :class="{ ready: createProgress === 1 }"
        :style="{ opacity: Math.min(1, createProgress * 5) }" aria-hidden="true">
        <svg viewBox="0 0 40 40" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round">
          <g v-if="createProgress < 1" stroke-width="2.6">
            <circle cx="20" cy="20" r="14" opacity=".22" />
            <circle cx="20" cy="20" r="14" pathLength="1" stroke-dasharray="1"
              :stroke-dashoffset="1 - createProgress" transform="rotate(-90 20 20)" />
          </g>
          <g v-else>
            <circle cx="20" cy="20" r="19" fill="currentColor" stroke="none" />
              <path stroke="var(--surface)" stroke-width="1.7" d="M19 14h-3a3 3 0 0 0-3 3v7a3 3 0 0 0 3 3h7a3 3 0 0 0 3-3v-2M18 22l1-3 6-6a1.5 1.5 0 0 1 2 2l-6 6z" />
          </g>
        </svg>
        {{ b.t('新建 Space') }}
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.space-feather {
  height: 100%;
  mask-image: linear-gradient(to left, transparent 72px, black 112px);
  mask-size: calc(100% + 112px) 100%;
  mask-repeat: no-repeat;
}
.space-viewport:not(.space-reduced) .space-feather {
  transition: mask-position 180ms cubic-bezier(.23, 1, .32, 1);
}
.space-tracking:not(.space-reduced) .space-feather { transition-duration: 90ms; }
.pull-enter-active, .pull-leave-active { transition: opacity 120ms ease-out; }
.pull-enter-from, .pull-leave-to { opacity: 0 !important; }
.pull-leave-active:not(.ready) { transition: opacity 100ms ease-in 100ms; }
.pull-leave-active circle[stroke-dashoffset] {
  animation: create-retract 180ms cubic-bezier(.25, .8, .35, 1) forwards;
}
@keyframes create-retract {
  to { stroke-dashoffset: 1; }
}
.space-create-pull {
  position: absolute;
  inset: 0 0 0 auto;
  width: 78px;
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 5px;
  pointer-events: none;
  font-size: 12px;
  color: color-mix(in srgb, var(--ink) 78%, transparent);
}
.space-create-pull svg { width: 40px; color: var(--accent); }
.space-viewport:not(.space-reduced) .ready svg { animation: create-pop 150ms ease-out; }
@keyframes create-pop {
  from { transform: scale(.78); }
  65% { transform: scale(1.06); }
}
</style>
