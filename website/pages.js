"use strict";
/* help.html and changes.html: the filter box. Without scripts the pages are complete. */
(() => {
  if (matchMedia("(max-width: 900px)").matches) document.querySelector(".toc details").open = false;
  const box = document.getElementById("filter"), none = document.querySelector(".none");
  const sections = [...document.querySelectorAll(".doc section")];
  const plain = (e) => (e ? e.textContent.toLowerCase() : "");
  /* Each section with its heading, the headings above it, and the pieces that can be hidden. */
  const trail = [];
  const parts = sections.map((section) => {
    const level = +section.dataset.level, head = section.querySelector(":scope > :is(h1, h2, h3, h4)");
    while (trail.length && trail[trail.length - 1].level >= level) trail.pop();
    const part = {
      section, level, head, above: [...trail],
      pieces: [...section.querySelectorAll(":scope > p, :scope > pre, :scope > blockquote, :scope li, :scope tbody tr")],
      link: head && document.querySelector(`.toc a[href="#${CSS.escape(head.id)}"]`),
    };
    trail.push(part);
    return part;
  });
  function filter() {
    const words = box.value.toLowerCase().split(/\s+/).filter(Boolean);
    const shown = new Set();
    for (const part of parts) {
      const titles = [...part.above, part].map((p) => plain(p.head)).join(" ");
      const has = (text) => words.every((w) => text.includes(w));
      let any = has(titles);
      for (const piece of part.pieces) {
        const hit = has(`${titles} ${plain(piece)}`);
        piece.hidden = !hit;
        any ||= hit;
      }
      for (const list of part.section.querySelectorAll(":scope > ul, :scope > ol, :scope > .table"))
        list.hidden = !list.querySelector("li:not([hidden]), tbody tr:not([hidden])");
      if (any) for (const p of [...part.above, part]) shown.add(p);
    }
    for (const part of parts) {
      part.section.hidden = !shown.has(part);
      if (part.link) part.link.parentElement.hidden = !shown.has(part);
    }
    none.textContent = shown.size ? "" : "Nothing found. Try another word.";
  }
  box.parentElement.hidden = false;
  box.addEventListener("input", filter);
  if (box.value) filter();
})();
