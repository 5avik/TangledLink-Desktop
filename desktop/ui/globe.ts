// Stylized longitude / latitude outlines shared with the Android and web clients.
const continents = [[-168, 66, -145, 71, -110, 67, -89, 73, -62, 61, -56, 48, -76, 39, -82, 25, -96, 20, -79, 9, -91, 13, -111, 25, -127, 50, -143, 59, -166, 54],
  [-81, 9, -65, 12, -50, 3, -35, -6, -45, -23, -58, -36, -68, -55, -75, -43, -71, -20, -81, -6],
  [-55, 60, -73, 79, -25, 83, -18, 72, -42, 60],
  [-17, 15, -9, 30, 9, 37, 24, 32, 33, 31, 44, 12, 51, 11, 42, -2, 40, -16, 30, -34, 18, -35, 11, -18, 9, 4, -9, 5],
  [-10, 36, -8, 44, 6, 49, 10, 56, 4, 60, 21, 71, 35, 65, 58, 70, 100, 77, 145, 70, 178, 65, 164, 50, 140, 54, 123, 36, 108, 18, 103, 5, 90, 23, 77, 7, 67, 24, 56, 26, 48, 14, 35, 32, 26, 40, 17, 38, 12, 45, 2, 43],
  [113, -22, 133, -11, 140, -17, 145, -11, 154, -28, 147, -39, 131, -32, 115, -35],
  [-8, 50, -5, 59, 2, 52],
  [44, -24, 49, -13, 49, -22],
  [95, 5, 119, -4, 144, -5, 148, -10, 106, -8]];

type Point = [number, number, number];
function landPoints(): Point[] {
  const result: Point[] = [];
  for (let lat = -56; lat < 83; lat += 2) {
    for (let lon = -180; lon < 180; lon += 2) {
      const land = continents.some(poly => {
        let inside = false;
        for (let i = 0, j = poly.length - 2; i < poly.length; j = i, i += 2) {
          const y = poly[i + 1], end = poly[j + 1];
          if ((y > lat) !== (end > lat) &&
              lon < poly[i] + (poly[j] - poly[i]) * (lat - y) / (end - y)) inside = !inside;
        }
        return inside;
      });
      if (land) {
        const a = lat * Math.PI / 180, b = lon * Math.PI / 180;
        result.push([Math.cos(a) * Math.sin(b), Math.sin(a), Math.cos(a) * Math.cos(b)]);
      }
    }
  }
  return result;
}

function mountGlobe(canvas: HTMLCanvasElement, ctx: CanvasRenderingContext2D) {
  const host = canvas.closest<HTMLElement>(".connection")!;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let visible = false, frame = 0, previous = 0, elapsed = 0;
  let points: Point[] | undefined;
  let state = host.dataset.state;
  let ink = "";

  function paint() {
    points ??= landPoints();
    ctx.clearRect(0, 0, 520, 520);
    ctx.fillStyle = ink;
    const angle = elapsed * 2 * Math.PI / 72000 - .35;
    const c = Math.cos(angle), s = Math.sin(angle);
    const connected = state === "connected";
    ctx.globalAlpha = connected ? .95 : .58;
    for (const [x, y, z] of points) {
      const depth = x * s + z * c;
      const front = depth * .96 + y * .28;
      if (front < 0) continue;
      const size = 2.4 + 3.5 * front;
      ctx.fillRect(260 + 231 * (x * c - z * s), 260 + 231 * (depth * .28 - y * .96), size, size);
    }
    for (let i = 0; i < 150; i++) {
      const a = Math.PI * 2 * i / 150;
      ctx.fillRect(258 + 232 * Math.cos(a), 258 + 232 * Math.sin(a), 4, 4);
    }
    // A decorative path, independent of server location or network traffic.
    if (!connected && state !== "connecting") return;
    ctx.globalAlpha = 1;
    const mark = (p: number, size: number) => {
      const x = 60 + 360 * p, y = 365 - 250 * p - 54 * Math.sin(Math.PI * p);
      ctx.fillRect(x - size / 2, y - size / 2, size, size);
    };
    for (let i = 1; i < 32; i++) mark(i / 32, 6);
    mark(0, 19);
    mark(1, 19);
    mark(elapsed % 3000 / 3000, 15);
  }

  function tick(now: number) {
    if (now - previous >= 40) {
      elapsed += Math.min(60, now - previous);
      previous = now;
      paint();
    }
    frame = requestAnimationFrame(tick);
  }
  function refresh() {
    cancelAnimationFrame(frame);
    if (!visible || document.hidden) return;
    ink = getComputedStyle(host).getPropertyValue("--positive").trim();
    paint();
    previous = performance.now();
    if (!reduced.matches) frame = requestAnimationFrame(tick);
  }
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    refresh();
  }).observe(canvas);
  new MutationObserver(() => {
    if (state === host.dataset.state) return;
    state = host.dataset.state;
    refresh();
  }).observe(host, { attributeFilter: ["data-state"] });
  new MutationObserver(refresh).observe(document.documentElement, { attributeFilter: ["data-theme"] });
  document.addEventListener("visibilitychange", refresh);
  reduced.addEventListener("change", refresh);
}

const earth = document.querySelector<HTMLCanvasElement>("#earth");
const context = earth?.getContext("2d");
if (earth && context) mountGlobe(earth, context);
export {};
