({ scope, activity, reduce, language }) => {
  // Kept in WebView2's isolated world. Never insert agent text into the
  // document's light DOM, page snapshots or an HTML string.
  const previous = globalThis.__roveActivity;
  if (previous?.update(scope, activity)) return;
  previous?.close();

  const host = document.createElement("div");
  host.inert = true;
  host.setAttribute("aria-hidden", "true");
  host.style.cssText = "all:initial!important;position:fixed!important;inset:0!important;z-index:2147483647!important;pointer-events:none!important;overflow:hidden!important";
  const root = host.attachShadow({ mode: "closed" });
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    * { pointer-events:none; user-select:none; box-sizing:border-box; font:500 13px/20px "Segoe UI", "Microsoft YaHei", sans-serif }
    aside { position:absolute; top:24px; left:50%; transform:translateX(-50%); max-width:95%;
      border-radius:16px; padding:12px 23px; color:white; background:#007aff; font-size:15px;
      text-align:center; box-shadow:0 6px 26px #007aff99,0 2px 6px #0055af38 }
    main { position:absolute; left:0; top:0; will-change:transform }
    svg { position:absolute; left:0; top:0; filter:drop-shadow(0 1px 9px #007aff); transform-origin:0 0 }
    section { position:absolute; width:max-content; max-width:min(260px,70vw); filter:drop-shadow(0 3px 12px #14253d35) }
    span { display:block; width:fit-content; max-width:100%; border-radius:6px; padding:0 6px;
      background:#007aff; color:white; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; unicode-bidi:plaintext }
    span + span { margin-top:3px; background:#fffffff5; color:#586171; white-space:normal; overflow-wrap:anywhere;
      display:-webkit-box; -webkit-line-clamp:3; -webkit-box-orient:vertical }
    span.activity { padding:0 6px; border-radius:5px; color:transparent; background-color:white; box-shadow:0 0 0 3px white;
      background-image:linear-gradient(100deg,#586171 28%,#a3afbf 46%,#586171 64%);
      background-size:220% 100%; background-clip:text; animation:activity-shimmer 2.8s ease-in-out infinite }
    main[data-pressed="true"] svg { transform:scale(.84) }
    svg { transition:transform 105ms cubic-bezier(.23,1,.32,1) }
    @keyframes activity-shimmer { to { background-position-x:-220% } }
    @media (prefers-reduced-motion:reduce) { span.activity { color:#586171; background:none; animation:none } svg { transition:none } }
  `);
  root.adoptedStyleSheets = [sheet];
  const make = (tag, parent) => parent.appendChild(document.createElement(tag));
  const banner = make("aside", root);
  banner.textContent = language === "en" ? "Agent is using this tab · Esc to cancel"
    : language === "zh-TW" ? "Agent 正在使用此分頁 · 按 Esc 取消" : "Agent 正在使用此标签页 · 按 Esc 取消";
  const cursor = make("main", root);
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("width", "32");
  svg.setAttribute("height", "32");
  const arrow = document.createElementNS(svg.namespaceURI, "path");
  arrow.setAttribute("d", [
    "M1.3 4.3 C.5 2.1 2.1 .5 4.3 1.3",
    "L24.8 9 C27 9.8 27 11.6 24.8 12.2",
    "L17 14.4 Q15 15 14.4 17",
    "L12.2 24.8 C11.6 27 9.8 27 9 24.8 Z",
  ].join(" "));
  arrow.setAttribute("fill", "#23272d");
  arrow.setAttribute("stroke", "white");
  arrow.setAttribute("stroke-width", "2");
  svg.append(arrow);
  cursor.append(svg);
  const labels = make("section", cursor);
  const name = make("span", labels);
  const action = make("span", labels);
  action.className = "activity";
  if (reduce) {
    action.style.color = "#586171";
    action.style.backgroundImage = "none";
    action.style.animation = "none";
  }
  document.documentElement.append(host);

  let x = innerWidth * .45, y = innerHeight * .48, timer;
  const transform = (x, y) => `translate3d(${x}px,${y}px,0)`;
  function place() {
    x = Math.max(0, Math.min(x, innerWidth - 1));
    y = Math.max(0, Math.min(y, innerHeight - 1));
    cursor.style.transform = transform(x, y);
    const w = labels.offsetWidth, h = labels.offsetHeight;
    labels.style.left = (x + 28 + w < innerWidth ? 22 : Math.max(6 - x, -w - 8)) + "px";
    labels.style.top = (y + 26 + h < innerHeight ? 20 : Math.max(6 - y, -h - 8)) + "px";
  }
  function press(down) {
    if (!host.isConnected) return;
    cursor.dataset.pressed = down ? "true" : "false";
  }
  const onPointerDown = event => { if (event.isPrimary && event.button === 0) press(true); };
  const onPointerUp = () => press(false);
  function close(id = scope) {
    if (id !== scope) return;
    clearTimeout(timer);
    window.removeEventListener("resize", place);
    window.removeEventListener("pagehide", onHide);
    document.removeEventListener("pointerdown", onPointerDown, true);
    document.removeEventListener("pointerup", onPointerUp, true);
    document.removeEventListener("pointercancel", onPointerUp, true);
    host.remove();
    delete globalThis.__roveActivity;
  }
  const onHide = () => close();
  async function pauseForCapture(id) {
    if (id !== scope || !host.isConnected) return false;
    host.style.setProperty("visibility", "hidden", "important");
    // Wait for a paint, but don't stall when minimized WebViews suspend frames.
    await Promise.race([
      new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))),
      new Promise(resolve => setTimeout(resolve, 120)),
    ]);
    return true;
  }
  function update(id, info) {
    if (id !== scope || !host.isConnected) return false;
    host.style.removeProperty("visibility");
    name.textContent = info.agent;
    action.textContent = info.action;
    clearTimeout(timer);
    timer = setTimeout(close, 15000);
    place();
    return true;
  }
  async function move(element) {
    const rect = element.getBoundingClientRect();
    const startX = x, startY = y;
    x = (Math.max(0, rect.left) + Math.min(innerWidth, rect.right)) / 2;
    y = (Math.max(0, rect.top) + Math.min(innerHeight, rect.bottom)) / 2;
    place();
    const dx = x - startX, dy = y - startY;
    const distance = Math.hypot(dx, dy);
    if (reduce || matchMedia("(prefers-reduced-motion: reduce)").matches || distance < 3) return;
    const bend = Math.min(.18, 68 / distance);
    const frames = Array.from({ length: 25 }, (_, i) => {
      const t = i / 24, arc = 4 * t * (1 - t) * bend;
      return { transform: transform(startX + dx * t + dy * arc, startY + dy * t - dx * arc) };
    });
    const duration = Math.min(480, 180 + distance * .32);
    const flight = cursor.animate(frames, { duration, easing: "cubic-bezier(.36,0,.18,1)" });
    // A hidden or minimized WebView may suspend animation frames.
    await Promise.race([flight.finished.catch(() => {}), new Promise(resolve => setTimeout(resolve, duration + 80))]);
    flight.cancel();
  }
  window.addEventListener("resize", place);
  window.addEventListener("pagehide", onHide);
  document.addEventListener("pointerdown", onPointerDown, true);
  document.addEventListener("pointerup", onPointerUp, true);
  document.addEventListener("pointercancel", onPointerUp, true);
  globalThis.__roveActivity = { update, close, move, press, pauseForCapture };
  update(scope, activity);
}
