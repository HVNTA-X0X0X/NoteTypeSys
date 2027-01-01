"use strict";
/* NoteBro: drawn once here, in several moods. He follows the pointer, comments and races. */
(() => {
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const BLUE = "#0A7AFF";
  const eye = (x, y, w, h) => `<ellipse cx="${x}" cy="${y}" rx="${w}" ry="${h}" fill="#fff"/>`;
  const line = (d, w = 9, c = "#fff") => `<path fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" d="${d}"/>`;
  const hand = (x, y) => `<circle cx="${x}" cy="${y}" r="17" fill="${BLUE}"/>`;
  const open = `<g class="pupils"><g class="lids">${eye(92, 136, 15, 22)}${eye(164, 136, 15, 22)}</g></g>`;
  const smile = `<path fill="#fff" d="M88 178A10 10 0 0 0 79 192C104 219 152 219 177 192A10 10 0 0 0 168 178C148 197 108 197 88 178Z"/>`;
  const smirk = line("M98 190Q134 206 166 178", 11);
  const FACES = {
    wave: open + smile + `<g class="hand">${hand(262, 74)}${line("M274 40Q290 48 292 66", 7, BLUE)}</g>`,
    smug: `<g class="pupils"><path fill="#fff" d="M75 134H109A17 21 0 0 1 75 134Z"/><path fill="#fff" d="M147 134H181A17 21 0 0 1 147 134Z"/></g>${line("M74 118L108 124", 8)}${line("M148 124L182 118", 8)}` + smirk + hand(-4, 176) + hand(262, 176),
    shades: `<path fill="#0a0a0a" d="M52 112H204V122Q204 164 172 164T132 126H124Q116 164 84 164T52 122Z"/>${line("M70 126L84 126M152 126L166 126", 6, "#ffffffa0")}` + smirk + hand(-6, 168) + hand(264, 168),
    guard: open + line("M104 194H152", 11) + `<g transform="translate(182 168)">${line("M18 34V20a22 22 0 0 1 44 0V34", 11, "#c9c9cd")}<rect y="32" width="80" height="62" rx="16" fill="#f5b400"/><circle cx="40" cy="58" r="8" fill="#0a0a0a"/>${line("M40 60V72", 6, "#0a0a0a")}</g>` + hand(172, 214),
    peek: open + smile + hand(22, 244) + hand(234, 244),
    run: open + smile + hand(2, 196) + hand(262, 150) + line("M-62 96H-26M-84 140H-30M-58 184H-34", 8, "#6e6e76"),
    nap: line("M76 140Q92 152 108 140M148 140Q164 152 180 140", 9) + line("M112 188Q128 196 144 188", 9) + `<g class="zzz" fill="none" stroke="#a1a1a8" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"><path d="M250 28H278L250 60H278"/><path d="M296 -20H316L296 4H316"/></g>`,
    wow: `<g class="pupils">${eye(90, 128, 21, 28)}${eye(166, 128, 21, 28)}<circle cx="90" cy="130" r="8" fill="#0a0a0a"/><circle cx="166" cy="130" r="8" fill="#0a0a0a"/></g><ellipse cx="128" cy="196" rx="15" ry="19" fill="#fff"/>` + hand(-8, 120) + hand(268, 120),
    love: `<g class="beat"><path fill="#ff4d6d" d="M92 162C60 138 66 108 80 108Q90 108 92 120Q94 108 104 108C118 108 124 138 92 162Z"/><path fill="#ff4d6d" d="M164 162C132 138 138 108 152 108Q162 108 164 120Q166 108 176 108C190 108 196 138 164 162Z"/></g>` + smile + hand(60, 214) + hand(196, 214),
    dizzy: `<g class="spin">${line("M92 136m0 0a5 5 0 0 1 9 3a11 11 0 0 1 -19 5a16 16 0 0 1 9 -26a20 20 0 0 1 24 18", 7)}</g><g class="spin">${line("M164 136m0 0a5 5 0 0 1 9 3a11 11 0 0 1 -19 5a16 16 0 0 1 9 -26a20 20 0 0 1 24 18", 7)}</g>${line("M96 196q8 -12 16 0t16 0t16 0t16 0", 9)}` + hand(-2, 200) + hand(262, 140),
    rich: `<g class="beat">${line("M106 122Q92 112 82 122Q76 134 92 138Q110 142 102 156Q92 164 78 154M92 106V168", 8)}${line("M178 122Q164 112 154 122Q148 134 164 138Q182 142 174 156Q164 164 150 154M164 106V168", 8)}</g>` + smile + hand(-4, 150) + hand(262, 150),
    wink: `<g class="pupils"><g class="lids">${eye(92, 136, 15, 22)}</g></g>${line("M148 140Q164 124 180 140", 10)}` + smirk + `${line("M262 150V118", 13, BLUE)}` + hand(262, 160) + hand(-4, 176),
    huh: `<g class="pupils"><g class="lids">${eye(92, 140, 13, 17)}${eye(164, 132, 17, 24)}</g></g>${line("M76 112L106 118M146 98Q164 88 182 98", 8)}<ellipse cx="136" cy="194" rx="11" ry="10" fill="#fff"/>` + hand(60, 214) + hand(262, 176),
    joy: line("M76 142Q92 116 108 142M148 142Q164 116 180 142", 10) + smile + hand(-2, 84) + hand(262, 84),
  };
  const draw = (mood) => `<svg viewBox="-30 -20 330 280" aria-hidden="true"><path fill="${BLUE}" d="M76 16H147C151 16 154 17 157 18V60L196 99H237C239 102 240 106 240 109V180C240 213 213 240 180 240H76C43 240 16 213 16 180V76C16 43 43 16 76 16Z"/><path fill="#A9D2FF" d="M155 18C160 19 165 21 169 25L231 87C235 91 237 96 238 101H179C166 101 155 90 155 77Z"/>${FACES[mood]}</svg>`;

  const all = [];
  function put(e, mood) {
    if (e.dataset.mood === mood && e.firstChild) return;
    const live = e.firstChild;
    e.dataset.mood = mood;
    e.innerHTML = draw(mood);
    for (const h of still ? [] : e.querySelectorAll(".hand")) h.animate([{ transform: "rotate(-9deg)" }, { transform: "rotate(13deg)" }], { duration: 480, iterations: Infinity, direction: "alternate", easing: "ease-in-out" });
    /* A new face comes with a little squash. */
    if (live && !still) e.firstChild.animate([{ transform: "scale(1.09, .88)" }, { transform: "scale(.96, 1.06)", offset: .45 }, { transform: "none" }], { duration: 340, easing: "ease-out" });
  }
  function jump(e) {
    const s = e.querySelector("svg");
    s.classList.remove("jump");
    void s.getBoundingClientRect();
    s.classList.add("jump");
  }
  for (const e of document.querySelectorAll("[data-mood]")) { put(e, e.dataset.mood); all.push(e); }
  for (const e of document.querySelectorAll(".bro")) e.addEventListener("click", () => jump(e));

  /* The one who comes along */
  const buddy = document.createElement("button");
  buddy.type = "button";
  buddy.className = "buddy away";
  buddy.setAttribute("aria-label", "NoteBro. Press him, he has opinions.");
  buddy.innerHTML = `<span class="says quiet" role="status"></span><span class="body"></span>`;
  document.body.append(buddy);
  const body = buddy.querySelector(".body"), says = buddy.querySelector(".says");
  put(body, "wave");
  all.push(body);
  const OPINIONS = [
    "Three notebooks for free? I have three in my left pocket.",
    "Five free notes. That is a shopping list.",
    "I am 60 MB. Your browser has tabs bigger than me.",
    "No account needed. I will remember your face.",
    "I came free. I act expensive.",
    "Somebody has to be the best. I got the paperwork.",
    "Obsidian is planning to mark PDFs. I planned lunch, I already did PDFs.",
    "You can keep clicking. I am still faster.",
  ];
  let at = 0, quiet;
  function speak(text, mood) {
    clearTimeout(quiet);
    if (mood) put(body, mood);
    says.classList.add("quiet");
    setTimeout(() => { says.textContent = T(text); says.classList.remove("quiet"); }, 140);
    quiet = setTimeout(() => says.classList.add("quiet"), 4200);
  }
  let dragged = false;
  buddy.addEventListener("click", () => {
    if (dragged) { dragged = false; return; }
    speak(OPINIONS[at++ % OPINIONS.length], ["joy", "shades", "wink", "smug", "rich"][at % 5]);
    jump(body);
  });

  /* What he notices. A face for a moment, then the one he had. */
  let usual = "wave", moment, rest;
  function face(mood, ms = 1400) {
    if (dragged && mood !== "wow") return;
    clearTimeout(moment);
    put(body, mood);
    moment = setTimeout(() => put(body, usual), ms);
  }
  const notice = (what, mood) => { for (const e of document.querySelectorAll(what)) {
    e.addEventListener("pointerenter", () => { face(mood, 6e4); });
    e.addEventListener("pointerleave", () => face(mood, 300));
  } };
  notice("[data-setup]", "love");
  notice("#bill, .jabs li:nth-child(1)", "rich");
  notice(".jabs li:nth-child(2)", "huh");
  notice(".jabs li:nth-child(3)", "dizzy");
  notice(".jabs li:nth-child(4)", "wink");
  notice(".jabs .self", "joy");
  notice("[role=tab], summary", "wow");
  for (const e of document.querySelectorAll("[data-setup]")) e.addEventListener("click", () => jump(body));
  function awake() {
    clearTimeout(rest);
    if (body.dataset.mood === "nap") face("wow", 700);
    rest = setTimeout(() => { clearTimeout(moment); put(body, "nap"); }, 14000);
  }
  for (const what of ["pointermove", "keydown", "scroll"]) addEventListener(what, awake, { passive: true });
  let before = scrollY, when = 0, rush = 0;
  addEventListener("scroll", () => {
    const now = performance.now(), v = Math.abs(scrollY - before) / Math.max(8, now - when);
    before = scrollY;
    when = now;
    rush = rush * .8 + Math.min(v, 12) * .2;
    if (!still) body.style.rotate = `${Math.max(-14, Math.min(14, rush * 2.4))}deg`;
    if (rush > 5.5) face("dizzy", 1300);
    clearTimeout(body.calm);
    body.calm = setTimeout(() => { body.style.rotate = ""; rush = 0; }, 160);
  }, { passive: true });
  addEventListener("tongue", (e) => { if (e.detail) { buddy.classList.remove("away"); speak("Hello!", "wave"); jump(body); } });

  /* He can be picked up, and springs back. */
  buddy.addEventListener("pointerdown", (e) => {
    const from = [e.clientX, e.clientY];
    let x = 0, y = 0;
    const move = (m) => {
      x = m.clientX - from[0];
      y = m.clientY - from[1];
      if (Math.hypot(x, y) < 6 && !dragged) return;
      if (!dragged) { dragged = true; buddy.setPointerCapture(e.pointerId); face("wow", 6e4); says.classList.add("quiet"); }
      buddy.style.transform = `translate(${x}px, ${y}px) rotate(${Math.max(-24, Math.min(24, m.movementX * 1.6))}deg)`;
    };
    const drop = () => {
      removeEventListener("pointermove", move);
      buddy.style.transform = "";
      if (!dragged) return;
      dragged = false;
      face("dizzy", 1500);
      dragged = true;
      const steps = still ? [] : Array.from({ length: 34 }, (_, i) => { const k = Math.exp(-i / 7) * Math.cos(i / 2.6); return { transform: `translate(${x * k}px, ${y * k}px) rotate(${k * 20}deg)` }; });
      if (steps.length) buddy.animate([...steps, { transform: "none" }], 900);
      setTimeout(() => { dragged = false; }, 30);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", drop, { once: true });
    addEventListener("pointercancel", drop, { once: true });
  });

  const parts = [...document.querySelectorAll("[data-bro]")];
  let here = null;
  function look() {
    const y = innerHeight * .55;
    const now = parts.find((p) => { const b = p.getBoundingClientRect(); return b.top <= y && b.bottom > y; });
    if (!now || now === here) return;
    here = now;
    const text = now.dataset.bro;
    buddy.classList.toggle("away", !text);
    usual = { speed: "joy", compare: "shades", privacy: "guard", knowledge: "smug", questions: "huh", highlights: "wink" }[now.id] ?? "wave";
    if (text) { speak(text, usual); jump(body); }
    else says.classList.add("quiet");
  }
  addEventListener("scroll", look, { passive: true });
  look();

  /* His eyes */
  if (!still) {
    addEventListener("pointermove", (e) => {
      for (const b of all) {
        const p = b.querySelector(".pupils");
        if (!p) continue;
        const r = b.getBoundingClientRect();
        if (r.bottom < -100 || r.top > innerHeight + 100) continue;
        const dx = e.clientX - (r.left + r.width / 2), dy = e.clientY - (r.top + r.height / 2), far = Math.hypot(dx, dy) || 1;
        const by = Math.min(1, far / 260);
        p.style.transform = `translate(${dx / far * 15 * by}px, ${dy / far * 13 * by}px)`;
      }
    }, { passive: true });
    (function blink() {
      for (const b of all) b.querySelector(".lids")?.animate([{ transform: "scaleY(1)" }, { transform: "scaleY(.08)" }, { transform: "scaleY(1)" }], 190);
      setTimeout(blink, 2200 + Math.random() * 3600);
    })();
  }

  /* The race, in real time */
  const race = document.getElementById("race"), runner = race.querySelector(".runner"), verdict = race.querySelector("[data-verdict]");
  const lanes = [...race.querySelectorAll("[data-lane]")].map((e) => ({ dots: [...e.querySelectorAll("circle")], time: +e.dataset.lane, e }));
  const clocks = [...race.querySelectorAll("[data-clock]")];
  let begun = 0;
  function place(n) {
    const c = lanes[0].dots[Math.min(n, lanes[0].dots.length) - 1], box = lanes[0].e.getBoundingClientRect();
    runner.style.transform = c ? `translateX(${c.getBoundingClientRect().right - box.left}px)` : "";
  }
  function finish() {
    put(runner, "nap");
    runner.classList.remove("fast");
    place(99);
  }
  function step(now) {
    const t = (now - begun) / 1000;
    lanes.forEach((l, i) => {
      const n = Math.min(l.dots.length, Math.floor(t / l.time * l.dots.length));
      l.dots.forEach((d, k) => d.classList.toggle("wait", k >= n));
      clocks[i].textContent = figures(`${Math.min(t, l.time).toFixed(1)} s`);
      if (!i) place(n);
    });
    if (t >= lanes[0].time && runner.dataset.mood === "run") finish();
    if (t < lanes[1].time) requestAnimationFrame(step);
    else { verdict.classList.remove("wait"); begun = 0; }
  }
  function start() {
    if (begun) return;
    put(runner, "run");
    runner.classList.add("fast");
    verdict.classList.add("wait");
    begun = performance.now();
    requestAnimationFrame(step);
  }
  race.querySelector("[data-again]").addEventListener("click", start);
  addEventListener("resize", () => { if (!begun) place(99); });

  /* Bars that grow and numbers that count when they come into view */
  function count(e) {
    const to = +e.dataset.number, unit = e.dataset.unit, final = e.textContent;
    if (unit === "$") return pay(e, final);
    const digits = (e.dataset.number.split(".")[1] ?? "").length, t0 = performance.now();
    (function tick(now) {
      const p = Math.min(1, Math.max(0, (now - t0) / 1300)), v = (to * (1 - (1 - p) ** 3)).toFixed(digits);
      e.textContent = p === 1 ? final : figures(v + unit);
      if (p < 1) requestAnimationFrame(tick);
    })(t0);
  }
  /* A price counts up the way it is written, whatever the money. */
  function pay(e, final) {
    const plain = final.replace(/[٠-٩]/g, (c) => EASTERN.indexOf(c)), own = plain !== final;
    const run = plain.match(/\d([\d.,٬٫\u202f\u00a0 ]*\d)?/)[0];
    const cents = run.match(/[.,٫]\d\d$/)?.[0][0], apart = run.match(/\d([.,٬\u202f\u00a0 ])\d{3}/)?.[1] ?? "";
    const to = +run.replace(/\D/g, ""), t0 = performance.now();
    (function tick(now) {
      const p = Math.min(1, Math.max(0, (now - t0) / 1300));
      const v = String(Math.round(to * (1 - (1 - p) ** 3))).padStart(cents ? 3 : 1, "0");
      let text = (cents ? v.slice(0, -2) : v).replace(/\B(?=(\d{3})+$)/g, apart) + (cents ? cents + v.slice(-2) : "");
      if (own) text = text.replace(/\d/g, (c) => EASTERN[c]);
      e.textContent = p === 1 ? final : plain.replace(run, () => text);
      if (p < 1) requestAnimationFrame(tick);
    })(t0);
  }
  if (still) { finish(); return; }
  const seen = new IntersectionObserver((list) => {
    for (const { target: e, isIntersecting } of list) {
      if (!isIntersecting) continue;
      seen.unobserve(e);
      if (e === race) start();
      else if (e.dataset.number) count(e);
      else e.classList.remove("wait");
    }
  }, { threshold: .35 });
  seen.observe(race);
  for (const l of lanes) for (const d of l.dots) d.classList.add("wait");
  verdict.classList.add("wait");
  for (const e of document.querySelectorAll(".bench")) { e.classList.add("wait"); seen.observe(e); }
  for (const e of document.querySelectorAll("[data-number]")) seen.observe(e);
})();
