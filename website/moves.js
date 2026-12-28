"use strict";
/* Movement for the whole page. Everything here is decoration: without it the page is complete. */
(() => {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const every = (what) => [...document.querySelectorAll(what)];
  document.documentElement.classList.add("moves");

  /* Things rise when they come into view, neighbours one after the other. */
  const RISE = ".giant, .over, .copy, h2, .screen, .jabs li, .strip li, .two > div, .specs div, .panel, .tabs, details, .shell > *, .console.big, .sheet, .bro, .huge, .race > div, .bench h3, footer .wide > *";
  // Pictures that move: the clip takes the place of its picture when it comes into view.
  const clips = new IntersectionObserver((list) => {
    for (const { target, isIntersecting } of list) {
      if (target.tagName === "VIDEO") {
        target.setAttribute("aria-label", target.still.alt);
        if (isIntersecting && !target.dataset.held) target.play().catch(() => {});
        else target.pause();
        continue;
      }
      if (!isIntersecting) continue;
      const film = document.createElement("video");
      Object.assign(film, { muted: true, loop: true, playsInline: true, src: target.dataset.clip, poster: target.currentSrc || target.src });
      film.width = target.width;
      film.height = target.height;
      film.setAttribute("role", "img");
      film.still = target;
      film.addEventListener("click", () => {
        if (film.paused) { delete film.dataset.held; film.play(); } else { film.dataset.held = "1"; film.pause(); }
      });
      film.addEventListener("error", () => film.replaceWith(target), { once: true });
      clips.unobserve(target);
      target.replaceWith(film);
      clips.observe(film);
    }
  }, { threshold: 0.35 });
  for (const picture of document.querySelectorAll("img[data-clip]")) clips.observe(picture);

  const seen = new IntersectionObserver((list) => {
    let n = 0;
    for (const { target: e, isIntersecting } of list) {
      if (!isIntersecting) continue;
      seen.unobserve(e);
      e.style.setProperty("--late", `${Math.min(n++, 7) * 70}ms`);
      e.classList.add("here");
      if (e.dots) gather(e.dots);
    }
  }, { threshold: .12 });
  for (const e of every(RISE)) if (!e.closest(".hero, .writing")) { e.classList.add("rise"); seen.observe(e); }

  /* Dot drawings come together from all sides, and scatter for a moment when touched. */
  function gather(dots) {
    for (const d of dots) {
      const a = Math.random() * 6.283, far = 3 + Math.random() * 9;
      d.animate([{ transform: `translate(${Math.cos(a) * far}px, ${Math.sin(a) * far}px) scale(0)` }, { transform: "none" }],
        { duration: 700 + Math.random() * 600, delay: Math.random() * 260, easing: "cubic-bezier(.2, .9, .25, 1.05)", fill: "backwards" });
    }
  }
  for (const e of every(".huge, .tally, .strip [data-icon], .number")) {
    Object.defineProperty(e, "dots", { get: () => e.querySelectorAll(".on") });
    seen.observe(e);
    (e.closest("li") ?? e).addEventListener("pointerenter", () => {
      e.dots.forEach((d) => {
        const x = d.cx.baseVal.value, y = d.cy.baseVal.value;
        d.animate([{ transform: "none" }, { transform: `translate(0, ${-1.4 - Math.random()}px) scale(1.15)` }, { transform: "none" }], { duration: 420, delay: (x + y) * 26, easing: "ease-in-out" });
      });
    });
  }

  /* Cards lean towards the pointer and carry a light. */
  for (const e of every(".jabs li, .strip li, .two > div, .slides li")) {
    e.classList.add("lean");
    const by = e.closest(".slides") ? 1.6 : 6;
    e.addEventListener("pointermove", (p) => {
      if (p.pointerType === "touch") return;
      const b = e.getBoundingClientRect(), x = (p.clientX - b.left) / b.width, y = (p.clientY - b.top) / b.height;
      e.style.setProperty("--x-light", `${x * 100}%`);
      e.style.setProperty("--y-light", `${y * 100}%`);
      e.style.transform = `perspective(900px) rotateX(${(.5 - y) * by}deg) rotateY(${(x - .5) * by}deg)`;
    });
    e.addEventListener("pointerleave", () => { e.style.transform = ""; });
  }

  /* Two lines of words that move with the page. */
  const band = document.querySelector(".band"), rows = [...band.children];
  function fill() {
    const names = every(".strip h3").map((e) => e.textContent);
    rows.forEach((r, i) => {
      const own = names.filter((_, n) => n % 2 === i);
      r.replaceChildren(...[...own, ...own, ...own].map((t) => Object.assign(document.createElement("span"), { textContent: t })));
    });
  }
  fill();
  addEventListener("tongue", fill);

  const far = document.querySelector(".far"), slides = every(".slides li"), list = document.querySelector(".slides");
  let asked = 0;
  function scroll() {
    asked = 0;
    const all = document.documentElement;
    far.style.setProperty("--far", scrollY / (all.scrollHeight - innerHeight));
    const b = band.getBoundingClientRect();
    if (b.bottom > 0 && b.top < innerHeight) {
      const p = (innerHeight - b.top) / (innerHeight + b.height), one = rows[0].scrollWidth / 3, two = rows[1].scrollWidth / 3;
      rows[0].style.transform = `translateX(${-p * one * .55}px)`;
      rows[1].style.transform = `translateX(${(p - 1) * two * .55}px)`;
    }
  }
  function slide() {
    const middle = innerWidth / 2;
    for (const s of slides) {
      const b = s.getBoundingClientRect(), d = (b.left + b.width / 2 - middle) / innerWidth;
      if (Math.abs(d) < 1.5) s.querySelector("img").style.translate = `${d * -9}%`;
    }
  }
  addEventListener("scroll", () => { asked ||= requestAnimationFrame(scroll); }, { passive: true });
  list.addEventListener("scroll", () => requestAnimationFrame(slide), { passive: true });
  scroll();
  slide();

  /* A press on the download button throws dots. */
  for (const e of every(".button")) e.addEventListener("click", (p) => {
    const b = e.getBoundingClientRect();
    const x = p.clientX || b.left + b.width / 2, y = p.clientY || b.top + b.height / 2;
    for (let i = 0; i < 46; i++) {
      const dot = document.createElement("i"), a = Math.random() * 6.283, v = 60 + Math.random() * 190;
      dot.className = "spark";
      dot.style.cssText = `left:${x}px;top:${y}px;background:${["#0a7aff", "#a9d2ff", "#fff", "#d71921"][i % 4]}`;
      document.body.append(dot);
      dot.animate([{ transform: "none" }, { transform: `translate(${Math.cos(a) * v}px, ${Math.sin(a) * v - 60}px)`, offset: .5 }, { transform: `translate(${Math.cos(a) * v * 1.25}px, ${Math.sin(a) * v + 190}px) scale(0)` }],
        { duration: 1100 + Math.random() * 500, easing: "cubic-bezier(.1, .7, .4, 1)" }).onfinish = () => dot.remove();
    }
  });
})();
