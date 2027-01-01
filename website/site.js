"use strict";
const calm = matchMedia("(prefers-reduced-motion: reduce)");

/* Languages. The page is written in English; lang/xx.json has the other side of each text. */
const TONGUES = { en: "English", de: "Deutsch", fr: "Français", it: "Italiano", es: "Español", pt: "Português", nl: "Nederlands", pl: "Polski", zh: "中文", ja: "日本語", ar: "العربية", af: "Afrikaans", ko: "한국어", ru: "Русский", tr: "Türkçe", hi: "हिन्दी", te: "తెలుగు", ta: "தமிழ்", pa: "ਪੰਜਾਬੀ", ur: "اردو" };
/* The build writes a page for each language (de/, fr/ …). data-tongue names it, and the files are one folder up. */
const HERE = document.documentElement.dataset.tongue;
const HOME = HERE ? "../" : "";
const tidy = (text) => text.replace(/\s+/g, " ").trim();
const said = [], marked = [];
{
  const all = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (all.nextNode()) {
    const node = all.currentNode;
    if (tidy(node.data) && !node.parentElement.closest("pre, script, style")) said.push([node, node.data]);
  }
  for (const e of document.querySelectorAll("[data-bro], [aria-label], [alt]")) {
    for (const name of ["data-bro", "aria-label", "alt"]) if (e.getAttribute(name)) marked.push([e, name, e.getAttribute(name)]);
  }
}
let words = {}, region = "en-GB";
const T = (text) => words[text] ?? text;
/* 1,281.5 is 1.281,5 in most of Europe, and stays as it is in Switzerland. Arabic has digits of its own. */
const EASTERN = "٠١٢٣٤٥٦٧٨٩";
const arabic = (text) => text.replace(/,(?=\d{3})/g, "٬").replace(/\.(?=\d)/g, "٫").replace(/\d/g, (c) => EASTERN[c]);
function figures(text) {
  if (region.startsWith("ar") && /^[\d.,]+( ms| s)$/.test(text)) return arabic(text).replace("ms", "م.ث").replace("s", "ث");
  if (!/^[\d.,]+( ms| s)$/.test(text) || /^(en|ja|zh|ar|ko|hi|te|ta|pa|ur)|CH$/.test(region)) return text;
  return text.replace(/[.,]/g, (c) => (c === "." ? "," : /^(pl|fr|ru)/.test(region) ? "\u202f" : "."));
}
const wordsOf = async (tongue) => (await fetch(`${HOME}lang/${tongue}.json`)).json();
const regionOf = (tongue) => (tongue === "en" ? "en-GB" : navigator.languages.find((l) => l.startsWith(tongue)) ?? tongue);
async function speakIn(tongue, chosen) {
  try { words = tongue === "en" ? {} : await wordsOf(tongue); } catch { return; }
  region = regionOf(tongue);
  if (region === "de-CH") for (const k in words) words[k] = words[k].replaceAll("ß", "ss");
  document.documentElement.lang = region;
  document.documentElement.dir = ["ar", "ur"].includes(tongue) ? "rtl" : "ltr";
  /* A language page is translated already. Only Swiss German writes it a little differently. */
  if (HERE && region === "de-CH") {
    for (const [node, text] of said) node.data = text.replaceAll("ß", "ss");
    for (const [e, name, text] of marked) e.setAttribute(name, text.replaceAll("ß", "ss"));
  }
  if (!HERE) for (const [node, text] of said) {
    const plain = tidy(text);
    node.data = text.match(/^\s*/)[0] + (words[plain] ?? figures(plain)) + text.match(/\s*$/)[0];
  }
  if (!HERE) for (const [e, name, text] of marked) e.setAttribute(name, T(text));
  if (!HERE) document.querySelector(".money .other").style.setProperty("--v", words.bill ?? 143.96);
  document.title = `NoteTypeSys. ${T("Best choice you’ve ever made. Full stop.")}`;
  document.getElementById("tongue").value = tongue;
  if (chosen) try { localStorage.setItem("tongue", tongue); } catch { /* not kept then */ }
  dispatchEvent(new CustomEvent("tongue", { detail: chosen }));
}
/* From a language page, another language is another page. The reader keeps their place. */
function goTo(tongue) {
  let to = HOME + (tongue === "en" ? "" : `${tongue}/`);
  try {
    localStorage.setItem("tongue", tongue);
    sessionStorage.setItem("place", scrollY / document.documentElement.scrollHeight);
  } catch { if (tongue === "en") to += "?lang=en"; }
  location.assign(to + location.hash);
}
{
  const select = document.getElementById("tongue");
  for (const [id, name] of Object.entries(TONGUES)) select.add(new Option(name, id));
  select.addEventListener("change", () => (HERE ? goTo(select.value) : speakIn(select.value, true)));
  if (HERE) {
    select.value = HERE;
    region = regionOf(HERE);
    speakIn(HERE);
    /* Coming back with the browser's arrow, the menu names the page again. */
    addEventListener("pageshow", () => { select.value = HERE; });
  } else {
    let start = new URLSearchParams(location.search).get("lang");
    try { start ??= localStorage.getItem("tongue"); } catch { /* blocked */ }
    start = TONGUES[start] ? start : navigator.languages.map((l) => l.slice(0, 2)).find((l) => TONGUES[l]) ?? "en";
    if (start !== "en") speakIn(start);
  }
  addEventListener("load", () => {
    let place = null;
    try { place = sessionStorage.getItem("place"); sessionStorage.removeItem("place"); } catch { /* blocked */ }
    if (place > 0) scrollTo({ top: place * document.documentElement.scrollHeight, behavior: "instant" });
  });
}

/* Dot matrix: letters are 5 x 7, one number for each row. */
const LETTERS = {
  0: [14, 17, 19, 21, 25, 17, 14], 1: [4, 12, 4, 4, 4, 4, 14], 2: [14, 17, 1, 2, 4, 8, 31],
  3: [31, 2, 4, 2, 1, 17, 14], 4: [2, 6, 10, 18, 31, 2, 2], 5: [31, 16, 30, 1, 1, 17, 14],
  6: [6, 8, 16, 30, 17, 17, 14], 7: [31, 1, 2, 4, 8, 8, 8], 8: [14, 17, 17, 14, 17, 17, 14],
  9: [14, 17, 17, 15, 1, 2, 12], m: [0, 0, 26, 21, 21, 21, 21], s: [0, 0, 15, 16, 14, 1, 30],
  $: [4, 15, 20, 14, 5, 30, 4], "€": [6, 9, 28, 8, 28, 9, 6], "¥": [17, 10, 31, 4, 31, 4, 4],
  R: [30, 17, 17, 30, 20, 18, 17], z: [0, 0, 31, 2, 4, 8, 31], "ł": [12, 4, 5, 6, 12, 4, 14],
  "₩": [17, 17, 31, 21, 31, 10, 10], "₽": [30, 9, 9, 14, 8, 30, 8], "₺": [8, 11, 14, 11, 14, 9, 14], "₹": [31, 2, 31, 4, 24, 4, 2],
};
const ICONS = {
  left: ["..#..", ".#...", "#####", ".#...", "..#.."],
  right: ["..#..", "...#.", "#####", "...#.", "..#.."],
  mic: ["...###...", "...###...", "...###...", ".#.###.#.", ".#.###.#.", "..#...#..", "...###...", "....#....", "..#####.."],
  card: ["..#######", "..#.....#", "#######.#", "#.....#.#", "#.###.#.#", "#.....#.#", "#.##..###", "#.....#..", "#######.."],
  plane: ["....#....", "....#....", "...###...", ".#######.", "#########", "....#....", "....#....", "...###...", "..#...#.."],
  tape: [".........", "#######..", ".........", "#########", "#########", "#########", ".........", "#####....", "........."],
  sum: ["..#...#..", "..#....#.", "#####.#..", "..#...###", "..#......", ".........", "#########", ".........", "#########"],
  book: [".##...##.", "#..#.#..#", "#...#...#", "#...#...#", "#...#...#", "#...#...#", "#.#.#.#.#", ".#.###.#.", "....#...."],
  two: [".##...##.", "####.####", "####.####", ".##...##.", ".........", "####.####", "####.####", "####.####", "####.####"],
  talk: ["....#....", "....#....", "..#.#.#..", "..#.#.#..", "#.#.#.#.#", "..#.#.#..", "..#.#.#..", "....#....", "....#...."],
  plug: ["..#...#..", "..#...#..", ".#######.", ".#######.", ".#######.", "..#####..", "....#....", "....#....", "....####."],
};

function dotted(rows) {
  let out = "";
  rows.forEach((row, y) => [...row].forEach((c, x) => {
    if (c !== " ") out += `<circle class="${c === "#" ? "on" : "off"}" cx="${x + .5}" cy="${y + .5}" r=".39"/>`;
  }));
  const wide = Math.max(...rows.map((r) => r.length));
  return `<svg class="dots" viewBox="0 0 ${wide} ${rows.length}" aria-hidden="true">${out}</svg>`;
}

function word(text) {
  const rows = Array(7).fill("");
  [...text].forEach((c, i) => {
    for (let y = 0; y < 7; y++) {
      if (i) rows[y] += " ";
      if (c === ".") rows[y] += y === 6 ? "#" : ".";
      else if (c === " ") rows[y] += " ";
      else rows[y] += (LETTERS[c]?.[y] ?? 0).toString(2).padStart(5, "0").replace(/0/g, ".").replace(/1/g, "#");
    }
  });
  return dotted(rows);
}

for (const e of document.querySelectorAll("[data-dots]")) {
  e.innerHTML = `<span class="unseen">${e.dataset.dots}</span>${word(e.dataset.dots)}`;
}
for (const e of document.querySelectorAll("[data-count]")) {
  const n = +e.dataset.count, wide = matchMedia("(max-width: 700px)").matches ? 24 : 47;
  const rows = Array.from({ length: Math.ceil(n / wide) }, (_, y) => "#".repeat(Math.min(wide, n - y * wide)));
  e.innerHTML = dotted(rows).replace(/viewBox="0 0 \d+/, `viewBox="0 0 ${wide}`);
}
const TALLY = { zz: ["#####....", "...#.....", "..#..####", ".#.....#.", "#####.#..", ".....####"], plug: ICONS.plug };
for (const e of document.querySelectorAll("[data-tally]")) {
  const text = e.dataset.tally;
  if (TALLY[text]) e.innerHTML = dotted(TALLY[text]);
  else if (text !== "0") e.innerHTML = word(text);
}
/* Nothing, in the reader's own money. An Arabic zero is one dot, and one dot is no picture. */
function nothing() {
  const money = T("$0").replace(/^0 ?[元円]$/, "¥0").replace(/^0 ?원$/, "₩0").replace(/^0 روپے$/, "Rs 0");
  const drawn = [...money].every((c) => c === " " || LETTERS[c]) ? money : "$0";
  document.querySelector('[data-tally="0"]').innerHTML = word(drawn);
}
nothing();
addEventListener("tongue", nothing);
for (const e of document.querySelectorAll("[data-icon]")) e.innerHTML = dotted(ICONS[e.dataset.icon]);

/* The newest release, from GitHub. Without an answer the buttons lead to its page there. */
const ROOT = "https://github.com/HVNTA-X0X0X/NoteTypeSys/releases/";
async function newest() {
  const kept = JSON.parse(sessionStorage.getItem("release") ?? "null");
  if (kept && Date.now() - kept.at < 9e5) return kept;
  const answer = await fetch("https://api.github.com/repos/HVNTA-X0X0X/NoteTypeSys/releases/latest", {
    headers: { Accept: "application/vnd.github+json" },
  });
  if (!answer.ok) throw new Error(answer.status);
  const r = await answer.json();
  const file = (test) => {
    const a = r.assets.find((a) => test.test(a.name) && a.browser_download_url.startsWith(ROOT));
    return a && { url: a.browser_download_url, size: a.size };
  };
  const found = {
    at: Date.now(), version: r.tag_name.replace(/^v/i, ""), date: r.published_at,
    page: r.html_url.startsWith(ROOT) ? r.html_url : ROOT + "latest",
    setup: file(/setup.*\.exe$/i), portable: file(/standalone.*\.zip$/i) ?? file(/^(?!.*setup).*\.exe$/i),
  };
  sessionStorage.setItem("release", JSON.stringify(found));
  return found;
}

function show(r) {
  const put = (name, text) => { for (const e of document.querySelectorAll(`[data-${name}]`)) e.textContent = text; };
  put("version", r.version);
  put("date", new Date(r.date).toLocaleDateString(region.startsWith("ar") ? `${region}-u-nu-arab` : region, { day: "numeric", month: "long", year: "numeric" }));
  if (r.setup) put("size", `${Math.round(r.setup.size / 1e6)} MB`);
  for (const e of document.querySelectorAll("[data-setup]")) e.href = r.setup?.url ?? r.page;
  document.querySelector("[data-notes]").href = r.page;
  if (r.portable) {
    const e = document.querySelector("[data-portable]");
    e.href = r.portable.url;
    e.hidden = false;
  }
  if (/^[\d.]+$/.test(r.version)) {
    document.querySelector("[data-version-dots]").innerHTML = `<span class="unseen">Version ${r.version}</span>${word(r.version)}`;
  }
}
newest().then((r) => {
  show(r);
  addEventListener("tongue", () => show(r));
}).catch(() => {});

/* Tabs */
const tabs = [...document.querySelectorAll("[role=tab]")];
function choose(i, focus) {
  tabs.forEach((t, n) => {
    t.setAttribute("aria-selected", n === i);
    t.tabIndex = n === i ? 0 : -1;
    document.getElementById(t.getAttribute("aria-controls")).hidden = n !== i;
  });
  if (focus) tabs[i].focus();
  tabs[i].scrollIntoView({ block: "nearest", inline: "nearest" });
}
tabs.forEach((t, i) => {
  t.addEventListener("click", () => choose(i));
  t.addEventListener("keydown", (e) => {
    const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    choose((to + tabs.length) % tabs.length, true);
  });
});

for (const b of document.querySelectorAll("[data-by]")) {
  const list = document.getElementById(b.parentElement.dataset.for);
  b.addEventListener("click", () => {
    const step = Math.abs(list.children[1].offsetLeft - list.children[0].offsetLeft);
    const many = Math.max(1, Math.floor(list.clientWidth * .7 / step));
    list.scrollBy({ left: (document.dir === "rtl" ? -1 : 1) * b.dataset.by * step * many, behavior: calm.matches ? "auto" : "smooth" });
  });
}

/* The dots behind the headline: the app's icon, and paper you can write on. */
(() => {
  const canvas = document.getElementById("field"), pen = canvas.getContext("2d");
  const hero = canvas.parentElement, ICON = 26;
  const EYES = [8, 9, 16, 17];
  const FACE = { 12: EYES, 13: EYES, 14: EYES, 15: EYES, 18: [8, 17], 19: EYES, 20: [9, 10, 11, 12, 13, 14, 15, 16], 21: [11, 12, 13, 14] };
  const icon = new Image();
  let step = 13, columns = 0, rows = 0, ink, mark, ratio = 1, running = 0, shift = 0, visible = true, born = 0;
  let rings = [], away = 0;
  let from = null, shut = 0, nextBlink = 3200;

  function measure() {
    const w = canvas.clientWidth, h = canvas.clientHeight;
    ratio = Math.min(devicePixelRatio || 1, 2);
    canvas.width = w * ratio;
    canvas.height = h * ratio;
    step = Math.max(8, Math.min(15, Math.floor(Math.min(w * .72, h * .52) / ICON)));
    columns = Math.ceil(w / step / 2) * 2;
    shift = (w - columns * step) / 2;
    rows = Math.ceil(h / step);
    ink = new Float32Array(columns * rows);
    mark = new Uint8Array(columns * rows);
    if (!icon.naturalWidth) return;
    const c = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
    c.canvas.width = c.canvas.height = ICON;
    c.drawImage(icon, 0, 0, ICON, ICON);
    const px = c.getImageData(0, 0, ICON, ICON).data;
    const left = Math.round((columns - ICON) / 2), top = Math.max(Math.ceil(84 / step), Math.round(h * .33 / step - ICON / 2));
    for (let y = 0; y < ICON; y++) for (let x = 0; x < ICON; x++) {
      const i = (y * ICON + x) * 4, at = (top + y) * columns + left + x;
      if (px[i + 3] < 130 || left + x < 0) continue;
      const face = FACE[y]?.includes(x);
      mark[at] = face ? (y < 17 ? 4 : 3) : px[i] > 90 && y < 11 && x > 13 ? 2 : 1;
    }
  }

  function draw(now) {
    running = 0;
    const [paper, blue, pale, white] = ["#232327", "#0a7aff", "#a9d2ff", "#ffffff"];
    pen.setTransform(ratio, 0, 0, ratio, 0, 0);
    pen.clearRect(0, 0, canvas.clientWidth, canvas.clientHeight);
    const time = calm.matches ? 1e6 : now - born;
    if (!calm.matches && time > nextBlink) { shut = time + 130; nextBlink = time + 2600 + Math.random() * 3800; }
    let busy = false;
    const paths = { [paper]: new Path2D(), [blue]: new Path2D(), [pale]: new Path2D(), [white]: new Path2D() };
    const middle = columns / 2, centre = rows * .36;
    rings = rings.filter((g) => now - g.at < 1500);
    if (rings.length) busy = true;
    for (let y = 0; y < rows; y++) for (let x = 0; x < columns; x++) {
      const i = y * columns + x;
      let cx = (x + .5) * step + shift, cy = (y + .5) * step;
      let colour = paper, r = 1.1;
      if (mark[i]) {
        const late = (Math.abs(x - middle) * 14 + y * 26);
        const grown = Math.max(0, Math.min(1, (time - late) / 420));
        if (grown < 1) busy = true;
        const m = mark[i] === 4 && time < shut ? 1 : mark[i];
        colour = m === 1 ? blue : m === 2 ? pale : white;
        r = 1.1 + (step * .4 - 1.1) * (1 - (1 - grown) ** 3);
        if (!grown) colour = paper;
        /* Scrolling away, the icon falls apart into its dots. */
        if (away) {
          const odd = Math.sin(i * 12.9898) * 43758.5453 % 1, far = away ** 1.6 * 520;
          cx += ((x - middle) / 13 + odd * .8) * far;
          cy += ((y - centre) / 13 - Math.abs(odd)) * far * .8;
          r *= 1 - away * .55;
        }
      }
      for (const g of rings) {
        const age = (now - g.at) / 1500, d = Math.abs(Math.hypot(cx - g.x, cy - g.y) - age * 900);
        if (d < 46) {
          r = Math.max(r, 1.1 + (1 - d / 46) * (1 - age) * step * .42);
          if (!mark[i]) colour = blue;
        }
      }
      if (ink[i] > .02) {
        busy = true;
        if (!mark[i]) colour = blue;
        r = Math.max(r, 1.1 + (step * .42 - 1.1) * Math.min(1, ink[i]));
        ink[i] *= ink[i] > .9 ? .995 : .965;
      }
      paths[colour].moveTo(cx + r, cy);
      paths[colour].arc(cx, cy, r, 0, 6.2832);
    }
    for (const c in paths) { pen.fillStyle = c; pen.fill(paths[c]); }
    if (!visible || calm.matches) return;
    if (busy || time < shut) wake();
    else setTimeout(wake, Math.max(0, nextBlink - time));
  }
  function wake() { if (!running && visible) running = requestAnimationFrame(draw); }

  function touch(e) {
    if (calm.matches || e.pointerType === "touch") return;
    const box = canvas.getBoundingClientRect();
    const to = [(e.clientX - box.left - shift) / step - .5, (e.clientY - box.top) / step - .5];
    const start = from ?? to, n = Math.ceil(Math.hypot(to[0] - start[0], to[1] - start[1]) * 2) || 1;
    for (let k = 1; k <= n; k++) {
      const x = start[0] + (to[0] - start[0]) * k / n, y = start[1] + (to[1] - start[1]) * k / n;
      for (let v = Math.floor(y); v <= y + 1; v++) for (let u = Math.floor(x); u <= x + 1; u++) {
        if (u < 0 || v < 0 || u >= columns || v >= rows) continue;
        const near = 1.25 - Math.hypot(u - x, v - y);
        const i = v * columns + u;
        ink[i] = Math.max(ink[i], near);
      }
    }
    from = to;
    wake();
  }
  hero.addEventListener("pointermove", touch);
  hero.addEventListener("pointerdown", (e) => {
    const box = canvas.getBoundingClientRect();
    if (!calm.matches && !e.target.closest("a")) rings.push({ x: e.clientX - box.left, y: e.clientY - box.top, at: performance.now() });
    wake();
  });
  addEventListener("scroll", () => {
    if (calm.matches || !visible) return;
    away = Math.max(0, Math.min(1, scrollY / hero.clientHeight));
    wake();
  }, { passive: true });
  hero.addEventListener("pointerleave", () => { from = null; });

  new ResizeObserver(() => { measure(); wake(); }).observe(canvas);
  new IntersectionObserver(([e]) => { visible = e.isIntersecting; wake(); }).observe(canvas);
  icon.onload = () => { measure(); born = performance.now(); wake(); };
  icon.src = `${HOME}icon.svg`;
})();

/* The film speaks the language of the page. Someone who switches while it plays keeps their place. */
{
  const box = document.getElementById("film"), film = box.querySelector("video");
  let shown = HERE ?? "en";
  const inTongue = () => {
    const tongue = document.getElementById("tongue").value;
    if (tongue === shown) return;
    shown = tongue;
    const at = film.currentTime, playing = !film.paused && !film.ended;
    film.poster = `${HOME}film/${tongue}.jpg`;
    film.src = `${HOME}film/${tongue}.mp4`;
    if (box.classList.contains("on") && !film.ended) {
      film.addEventListener("loadedmetadata", () => { film.currentTime = at; }, { once: true });
      film.load();
      if (playing) film.play().catch(() => {});
    }
  };
  addEventListener("tongue", inTongue);
  inTongue();
  box.querySelector("button").addEventListener("click", () => {
    box.classList.add("on");
    film.controls = true;
    film.play().catch(() => {});
    film.focus();
  });
  film.addEventListener("ended", () => { box.classList.remove("on"); film.controls = false; film.load(); });
}
