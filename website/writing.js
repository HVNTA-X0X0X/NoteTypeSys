"use strict";
/* A page that writes itself while you scroll. The strokes are lists of points in writing order, so
   each moment of the scroll position is one picture, forwards and backwards. */
(() => {
  const part = document.getElementById("writing"), canvas = document.getElementById("ink");
  const pen = canvas.getContext("2d"), says = [...part.querySelectorAll(".lines li")];
  const count = part.querySelector("[data-stroke]"), bar = part.querySelector(".meter i"), meter = part.querySelector(".meter");
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const PAGE = [1100, 1200], INKS = { t: "#14161c", u: "#1f4fd8", w: "#14161c", f: "#14161c", x: "#d8362f", c: "#1f4fd8", e: "#14161c" };
  /* When each group of strokes is written, in parts of the way. */
  const WHEN = { t: [.03, .235], u: [.245, .285], w: [.3, .41], f: [.415, .53], c: [.64, .7], e: [.755, .79], x: [.79, .825] };
  const SNAP = [.718, .74], MARK = [.55, .605], CIRCLE = [560, 700, 94];
  /* Way, middle of the view, how much of the page it is wide, and how far it leans. */
  const VIEW = [
    [0, 215, 170, 300, 1], [.1, 340, 165, 330, 1], [.235, 690, 165, 380, .9], [.285, 470, 205, 560, .8],
    [.31, 330, 290, 560, .7], [.41, 740, 330, 640, .6], [.45, 420, 440, 760, .5], [.53, 640, 450, 820, .4],
    [.61, 600, 450, 840, .35], [.645, 560, 690, 470, .3], [.742, 560, 700, 520, .25], [.79, 600, 600, 900, .15], [.83, 700, 440, 1200, 0], [.95, 550, 540, 0, 0], [1, 550, 540, 0, 0],
  ];
  const SAID = [[.03, .22], [.3, .52], [.54, .625], [.645, .76], [.92, 1.1]];
  const app = new Image();
  let strokes = [], width = 0, height = 0, ratio = 1, at = 0, running = 0, last = 0;

  const mix = (a, b, t) => a + (b - a) * t;
  const part01 = (x, a, b) => Math.max(0, Math.min(1, (x - a) / (b - a)));
  const soft = (t) => t * t * (3 - 2 * t);

  function prepare(list) {
    const out = list.map(([kind, flat]) => {
      const raw = [];
      for (let i = 0; i < flat.length; i += 2) raw.push([flat[i] / 2, flat[i + 1] / 2]);
      /* A smooth curve through the points, in even steps. */
      const p = [raw[0]];
      for (let i = 0; i + 1 < raw.length; i++) {
        const [a, b, c, d] = [raw[i - 1] ?? raw[i], raw[i], raw[i + 1], raw[i + 2] ?? raw[i + 1]];
        const n = Math.max(1, Math.round(Math.hypot(c[0] - b[0], c[1] - b[1]) / 1.6));
        for (let k = 1; k <= n; k++) {
          const t = k / n, u = t * t, v = u * t;
          p.push([0, 1].map((j) => .5 * (2 * b[j] + (c[j] - a[j]) * t + (2 * a[j] - 5 * b[j] + 4 * c[j] - d[j]) * u + (3 * b[j] - a[j] - 3 * c[j] + d[j]) * v)));
        }
      }
      const s = { kind, p, base: kind === "t" ? 5.6 : kind === "u" || kind === "c" ? 4.4 : 3.7 };
      s.w = p.map((q, i) => {
        const a = p[Math.max(0, i - 4)], b = p[Math.min(p.length - 1, i + 4)];
        /* Slow in a bend and heavier, quick on the way out and thinner. */
        const bend = 1 - Math.hypot(b[0] - a[0], b[1] - a[1]) / (1.6 * Math.max(1, Math.min(p.length - 1, i + 4) - Math.max(0, i - 4)));
        const ends = Math.min(1, .42 + i / 6, .3 + (p.length - 1 - i) / 9);
        return s.base * ends * (.86 + Math.min(.5, Math.max(0, bend)) * .9 + .1 * Math.sin(i / 19 + p[0][0]));
      });
      return s;
    });
    for (const kind in WHEN) {
      const own = out.filter((s) => s.kind === kind);
      const [from, to] = WHEN[kind], lift = 26, all = own.reduce((n, s) => n + s.p.length + lift, 0);
      let n = 0;
      for (const s of own) {
        s.from = mix(from, to, n / all);
        n += s.p.length;
        s.to = mix(from, to, n / all);
        n += lift;
      }
    }
    out.sort((a, b) => a.from - b.from);
    for (const s of out) s.shape = outline(s, s.p.length);
    return out;
  }

  function outline(s, n) {
    const path = new Path2D(), left = [], right = [];
    for (let i = 0; i < n; i++) {
      const a = s.p[Math.max(0, i - 1)], b = s.p[Math.min(n - 1, i + 1)], w = s.w[i] / 2;
      const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1, x = (b[1] - a[1]) / l * w, y = (a[0] - b[0]) / l * w;
      left.push([s.p[i][0] + x, s.p[i][1] + y]);
      right.push([s.p[i][0] - x, s.p[i][1] - y]);
    }
    [...left, ...right.reverse()].forEach((q, i) => (i ? path.lineTo(...q) : path.moveTo(...q)));
    path.closePath();
    for (const i of [0, n - 1]) {
      path.moveTo(s.p[i][0] + s.w[i] / 2, s.p[i][1]);
      path.arc(...s.p[i], s.w[i] / 2, 0, 7);
    }
    return path;
  }

  function view(p) {
    let i = 0;
    while (i + 2 < VIEW.length && p > VIEW[i + 1][0]) i++;
    const a = VIEW[i], b = VIEW[i + 1], t = soft(part01(p, a[0], b[0]));
    const whole = home();
    const wide = (v) => v[3] || width / whole.k;
    const scale = (v) => (v[3] ? Math.min(width / v[3] * (width < height ? 1.9 : 1), 6) : whole.k);
    const k = Math.exp(mix(Math.log(scale(a)), Math.log(scale(b)), t));
    const mid = (v) => (v[3] ? [v[1] + (width < height ? 0 : -wide(v) * .02), v[2] + (height / scale(v)) * .1] : whole.mid);
    const [m, n] = [mid(a), mid(b)];
    return { k, x: mix(m[0], n[0], t), y: mix(m[1], n[1], t), lean: mix(a[4], b[4], t) };
  }

  /* Where the page lies in the window of the app, at the end. */
  function home() {
    const w = Math.min(width * .94, 1360, (height - 210) * 1.6), k = w / 1440, h = w / 1.6;
    const left = (width - w) / 2, top = Math.max(76, (height - h) / 2 - 24);
    const own = 672 / PAGE[0] * k;
    return { k: own, w, h, left, top, r: k, mid: [(width / 2 - left - 384 * k) / own, (height / 2 - top - 167 * k) / own] };
  }

  function draw(p) {
    pen.setTransform(ratio, 0, 0, ratio, 0, 0);
    const end = home(), back = soft(part01(p, .835, .95));
    pen.fillStyle = "#000";
    pen.fillRect(0, 0, width, height);
    const v = view(p);
    /* The window grows with the page, so it seems to have been there all along. */
    const r = v.k * PAGE[0] / 672, left = width / 2 - v.x * v.k - 384 * r, top = height / 2 - v.y * v.k - 167 * r;
    const frame = [left, top, 1440 * r, 900 * r];
    pen.save();
    if (back > 0 && app.naturalWidth) {
      pen.beginPath();
      pen.roundRect(...frame, 14 * r);
      pen.clip();
      pen.globalAlpha = back;
      pen.drawImage(app, ...frame);
      pen.globalAlpha = 1;
    }
    /* The page. Close up it leans back a little, as paper on a desk does. */
    pen.translate(width / 2, height / 2);
    pen.transform(1, -.07 * v.lean, -.1 * v.lean, 1 - .06 * v.lean, 0, 0);
    pen.scale(v.k, v.k);
    pen.translate(-v.x, -v.y);
    if (back > 0) { pen.beginPath(); pen.rect(0, 0, ...PAGE); pen.clip(); }
    pen.fillStyle = "#fdfdfc";
    pen.fillRect(0, 0, ...(back > 0 ? PAGE : [0, 0]));
    if (back <= 0) pen.fillRect(-3000, -3000, 8000, 8000);
    pen.fillStyle = "#d6d8de";
    const reach = Math.hypot(width, height) / v.k / 1.7, size = Math.max(1.1, 1.5 - v.k * .1);
    for (let y = Math.ceil((v.y - reach) / 31) * 31; y < v.y + reach; y += 31)
      for (let x = Math.ceil((v.x - reach) / 31) * 31; x < v.x + reach; x += 31) pen.fillRect(x - size / 2, y - size / 2, size, size);

    let tip = null, down = false, done = 0;
    const mark = soft(part01(p, ...MARK));
    if (mark > 0) {
      pen.strokeStyle = "#ffe14d";
      pen.lineWidth = 74;
      pen.lineCap = "butt";
      pen.beginPath();
      pen.moveTo(150, 470);
      const x = mix(150, 850, mark);
      pen.quadraticCurveTo(mix(150, x, .5), 462, x, 468);
      pen.stroke();
      if (mark < 1) { tip = [x, 468]; down = true; }
    }
    const round = soft(part01(p, ...SNAP));
    let next = null;
    for (const s of strokes) {
      if (p < s.from) { next ??= s; continue; }
      pen.fillStyle = INKS[s.kind];
      if (p >= s.to) {
        done++;
        if (s.kind === "c" && round > 0) {
          const [cx, cy, r] = CIRCLE;
          pen.strokeStyle = INKS.c;
          pen.lineWidth = s.base * .95;
          pen.beginPath();
          s.p.forEach(([x, y], i) => {
            const a = Math.atan2(y - cy, x - cx), l = mix(Math.hypot(x - cx, y - cy), r, round);
            pen[i ? "lineTo" : "moveTo"](cx + Math.cos(a) * l, cy + Math.sin(a) * l);
          });
          pen.stroke();
          const glow = Math.sin(part01(p, SNAP[0], SNAP[1] + .02) * Math.PI);
          if (glow > 0) {
            pen.globalAlpha = glow * .3;
            pen.lineWidth = 16;
            pen.stroke();
            pen.globalAlpha = 1;
          }
        } else pen.fill(s.shape);
        tip ??= null;
        s === strokes[strokes.length - 1] || (last = s);
        continue;
      }
      const n = Math.max(2, Math.round(part01(p, s.from, s.to) * s.p.length));
      pen.fill(outline(s, n));
      tip = s.p[n - 1];
      down = true;
    }
    if (!tip && done && done < strokes.length && next) {
      /* In the air, on the way to the next stroke. */
      const before = strokes[done - 1], a = before.p[before.p.length - 1], b = next.p[0];
      const t = soft(part01(p, Math.max(before.to, next.from - .03), next.from));
      tip = [mix(a[0], b[0], t), mix(a[1], b[1], t)];
      if (before.kind === "c" && p < SNAP[1]) down = true;
    } else if (!tip && !done && next) tip = next.p[0];
    if (tip && p < .84) stylus(tip, down, v.k, part01(p, .84, .825));
    pen.restore();
    if (back > 0) {
      pen.strokeStyle = `rgb(70 70 76 / ${back})`;
      pen.lineWidth = 1;
      pen.beginPath();
      pen.roundRect(...frame, 14 * r);
      pen.stroke();
    }
    says.forEach((e, i) => {
      const [a, b] = SAID[i], show = Math.min(part01(p, a, a + .02), part01(p, b, b - .02));
      e.style.opacity = show;
      e.style.transform = `translateY(${(1 - Math.min(1, part01(p, a, a + .03))) * 24}px)`;
      e.style.visibility = show ? "visible" : "hidden";
    });
    const now = [Math.min(strokes.length, done + (down ? 1 : 0)), strokes.length];
    count.textContent = T("Stroke {} of {}").replace(/\{\}/g, () => now.shift());
    bar.style.setProperty("--done", done / strokes.length);
    meter.style.opacity = 1 - back;
    return end;
  }

  function stylus([x, y], down, k, shown) {
    pen.save();
    pen.globalAlpha = shown;
    const up = down ? 0 : 9;
    const s = Math.min(1.1, 2.1 / Math.sqrt(k));
    /* Its shadow falls to the other side and leaves the tip when it is lifted. */
    pen.save();
    pen.translate(x + up * .9, y + up * .8);
    pen.scale(s, s);
    pen.rotate(1.02);
    const shade = pen.createLinearGradient(0, 0, 0, -430);
    shade.addColorStop(0, "rgb(20 22 30 / .3)");
    shade.addColorStop(1, "rgb(20 22 30 / 0)");
    pen.fillStyle = shade;
    pen.beginPath();
    pen.moveTo(0, 0);
    pen.lineTo(11, -52);
    pen.lineTo(20, -430);
    pen.lineTo(-20, -430);
    pen.lineTo(-11, -52);
    pen.fill();
    pen.restore();
    pen.translate(x, y - up);
    pen.scale(s, s);
    pen.rotate(.62);
    const body = pen.createLinearGradient(-13, 0, 13, 0);
    for (const [at, c] of [[0, "#8d8f96"], [.18, "#e9eaee"], [.5, "#ffffff"], [.8, "#c3c5cc"], [1, "#74767d"]]) body.addColorStop(at, c);
    pen.fillStyle = body;
    pen.beginPath();
    pen.moveTo(-3.4, -16);
    pen.lineTo(-13, -58);
    pen.lineTo(-13, -900);
    pen.lineTo(13, -900);
    pen.lineTo(13, -58);
    pen.lineTo(3.4, -16);
    pen.fill();
    pen.fillStyle = "#17181c";
    pen.beginPath();
    pen.moveTo(0, 0);
    pen.lineTo(-3.6, -17);
    pen.lineTo(3.6, -17);
    pen.fill();
    pen.fillStyle = "rgb(0 0 0 / .13)";
    pen.fillRect(-13, -60, 26, 1.4);
    pen.fillStyle = "#0a7aff";
    pen.fillRect(-13, -150, 26, 4);
    pen.restore();
  }

  function wanted() {
    const box = part.getBoundingClientRect();
    return still ? 1 : part01(-box.top, 0, box.height - innerHeight);
  }
  function step() {
    running = 0;
    const to = wanted(), far = to - at;
    /* A little behind the wheel: single steps become one movement. */
    at = Math.abs(far) < .0004 ? to : at + far * .16;
    draw(at);
    if (at !== to) wake();
  }
  function wake() {
    if (!running && strokes.length) running = requestAnimationFrame(step);
  }
  function measure() {
    ratio = Math.min(devicePixelRatio || 1, 2);
    width = canvas.clientWidth;
    height = canvas.clientHeight;
    canvas.width = width * ratio;
    canvas.height = height * ratio;
    wake();
  }
  if (still) part.classList.add("still");
  new IntersectionObserver(async ([e], watch) => {
    if (!e.isIntersecting) return;
    watch.disconnect();
    app.onload = wake;
    app.src = `${HOME}images/notebook-dark.png`;
    strokes = prepare(await (await fetch(`${HOME}writing.json`)).json());
    at = wanted();
    measure();
    if (still) { at = 1; draw(1); }
    addEventListener("scroll", wake, { passive: true });
    addEventListener("tongue", wake);
    new ResizeObserver(measure).observe(canvas);
  }, { rootMargin: "100% 0px" }).observe(part);
})();
