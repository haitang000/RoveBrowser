<template>
  <svg class="pin-folder-icon" width="22" height="22" viewBox="0 0 24 24" aria-hidden="true">
    <path class="back" d="M3.5 18.25V5.75A2.25 2.25 0 0 1 5.75 3.5H10Q11 3.5 12 4.5L13 5.4Q13.7 6 15 6H18.25A2.25 2.25 0 0 1 20.5 8.25V18.25A2.25 2.25 0 0 1 18.25 20.5H5.75A2.25 2.25 0 0 1 3.5 18.25Z" />
    <rect class="front" x="3.5" y="7.6" width="17" height="12.9" rx="2.25" />
  </svg>
</template>

<style scoped>
.pin-folder-icon {
  flex: none;
  overflow: visible;
  --tint: var(--folder-color, #526fd0);
  stroke: color-mix(in srgb, var(--tint) 44%, #071333);
  stroke-width: 1.55;
  stroke-linejoin: round;
}
.back { fill: var(--tint); }
.front { fill: color-mix(in srgb, var(--tint) 22%, white); }
/* Both layers pivot around the same bottom seam. */
.back, .front {
  transform-origin: 12px 20.5px;
  transform: skewX(0deg) scale(1);
  vector-effect: non-scaling-stroke;
  transition: transform 200ms cubic-bezier(.22,.72,.3,1);
}
.pin-folder-toggle[aria-expanded="true"] > .pin-folder-icon .back,
details[open] > summary > .pin-folder-icon .back {
  transform: skewX(11deg) scale(.94,.97);
  transition-duration: 230ms;
}
.pin-folder-toggle[aria-expanded="true"] > .pin-folder-icon .front,
details[open] > summary > .pin-folder-icon .front {
  transform: skewX(-20deg) scale(.94,.8);
  transition: transform 280ms cubic-bezier(.2,.8,.25,1.06);
}
@media (prefers-reduced-motion: reduce) {
  .front, .back { transition: none !important; }
}
</style>
