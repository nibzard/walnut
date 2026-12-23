(() => {
  "use strict";

  const sidebar = document.querySelector(".sidebar");
  const toc = document.querySelector(".toc");
  const filter = document.querySelector(".toc-filter");
  const scrim = document.querySelector(".scrim");
  const menuButton = document.querySelector(".menu-button");
  const narrow = window.matchMedia("(max-width: 64rem)");
  const headings = [...document.querySelectorAll("main .part h2[id], main .part h3[id]")];
  const opened = new Set();
  let active = null;
  let queued = false;

  const link = (id, text) => {
    const a = document.createElement("a");
    a.href = `#${id}`;
    a.textContent = text;
    return a;
  };

  const setOpen = (group, open, remember) => {
    group.classList.toggle("is-open", open);
    group.querySelector(".toc-toggle").setAttribute("aria-expanded", String(open));
    if (remember) {
      if (open) opened.add(group.dataset.part);
      else opened.delete(group.dataset.part);
    }
  };

  const buildToc = () => {
    const fragment = document.createDocumentFragment();
    let list = null;
    let part = 0;
    headings.forEach((heading) => {
      if (heading.tagName === "H2") {
        part += 1;
        const group = document.createElement("div");
        group.className = "toc-group";
        group.dataset.part = heading.id;
        const row = document.createElement("div");
        row.className = "toc-part";
        const number = document.createElement("span");
        number.className = "toc-number";
        number.textContent = String(part).padStart(2, "0");
        const toggle = document.createElement("button");
        toggle.type = "button";
        toggle.className = "toc-toggle";
        toggle.setAttribute("aria-expanded", "false");
        toggle.setAttribute("aria-label", `Show the sections of ${heading.textContent}`);
        toggle.innerHTML =
          '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 3l6 5-6 5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>';
        toggle.addEventListener("click", () =>
          setOpen(group, !group.classList.contains("is-open"), true)
        );
        row.append(number, link(heading.id, heading.textContent), toggle);
        list = document.createElement("ol");
        list.className = "toc-sections";
        group.append(row, list);
        fragment.append(group);
        return;
      }
      const item = document.createElement("li");
      item.append(link(heading.id, heading.textContent));
      list.append(item);
    });
    const empty = document.createElement("p");
    empty.className = "toc-empty";
    empty.textContent = "No section matches your filter.";
    toc.append(fragment, empty);
  };

  const setActive = (heading) => {
    active = heading;
    toc.querySelectorAll("[aria-current]").forEach((a) => a.removeAttribute("aria-current"));
    const current = toc.querySelector(`a[href="#${heading.id}"]`);
    if (!current) return;
    current.setAttribute("aria-current", "location");
    const group = current.closest(".toc-group");
    setOpen(group, true);
    toc.querySelectorAll(".toc-group").forEach((other) => {
      if (other !== group && !opened.has(other.dataset.part)) setOpen(other, false);
    });
    if (filter.value.trim() !== "") return;
    const top = current.offsetTop - toc.offsetTop;
    if (top < toc.scrollTop || top + current.offsetHeight > toc.scrollTop + toc.clientHeight) {
      toc.scrollTop = top - toc.clientHeight / 3;
    }
  };

  const clearActive = () => {
    active = null;
    toc.querySelectorAll("[aria-current]").forEach((a) => a.removeAttribute("aria-current"));
    toc.querySelectorAll(".toc-group").forEach((other) => {
      if (!opened.has(other.dataset.part)) setOpen(other, false);
    });
  };

  const onScroll = () => {
    let current = null;
    for (const heading of headings) {
      if (heading.getBoundingClientRect().top > 96) break;
      current = heading;
    }
    if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) {
      current = headings[headings.length - 1];
    }
    if (current === active) return;
    if (current) setActive(current);
    else clearActive();
  };

  const queueScroll = () => {
    if (queued) return;
    queued = true;
    window.requestAnimationFrame(() => {
      queued = false;
      onScroll();
    });
  };

  filter.addEventListener("input", () => {
    const terms = filter.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    let total = 0;
    toc.querySelectorAll(".toc-group").forEach((group) => {
      const items = [...group.querySelectorAll(".toc-sections li")];
      if (terms.length === 0) {
        group.hidden = false;
        group.classList.remove("is-filtered");
        items.forEach((item) => (item.hidden = false));
        return;
      }
      const title = group.querySelector(".toc-part a").textContent.toLowerCase();
      const titleHit = terms.every((term) => title.includes(term));
      let shown = 0;
      items.forEach((item) => {
        const text = item.textContent.toLowerCase();
        item.hidden = !(titleHit || terms.every((term) => text.includes(term)));
        if (!item.hidden) shown += 1;
      });
      group.hidden = shown === 0;
      group.classList.toggle("is-filtered", shown > 0);
      total += shown;
    });
    toc.querySelector(".toc-empty").classList.toggle("show", terms.length > 0 && total === 0);
    toc.scrollTop = 0;
  });

  const setMenu = (open) => {
    sidebar.classList.toggle("open", open);
    scrim.hidden = !open;
    menuButton.setAttribute("aria-expanded", String(open));
    document.body.classList.toggle("menu-open", open);
    if (open) filter.focus();
  };

  menuButton.addEventListener("click", () => setMenu(!sidebar.classList.contains("open")));
  scrim.addEventListener("click", () => setMenu(false));
  toc.addEventListener("click", (event) => {
    if (narrow.matches && event.target.closest("a")) setMenu(false);
  });
  window.addEventListener("keydown", (event) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName);
    if (event.key === "/" && !typing && !event.metaKey && !event.ctrlKey) {
      event.preventDefault();
      if (narrow.matches) setMenu(true);
      else filter.focus();
      return;
    }
    if (event.key === "Escape" && document.activeElement === filter && !narrow.matches) {
      filter.blur();
      return;
    }
    if (event.key === "Escape" && sidebar.classList.contains("open")) {
      setMenu(false);
      menuButton.focus();
    }
  });
  narrow.addEventListener("change", () => setMenu(false));

  const addCopyButtons = () => {
    document.querySelectorAll("pre:not(.ascii)").forEach((pre) => {
      const wrap = document.createElement("div");
      wrap.className = "code";
      const bar = document.createElement("div");
      bar.className = "code-bar";
      const label = document.createElement("span");
      label.textContent = pre.dataset.lang || "text";
      const button = document.createElement("button");
      button.type = "button";
      button.className = "copy";
      button.textContent = "Copy";
      button.setAttribute("aria-label", "Copy this code to the clipboard");
      button.addEventListener("click", async () => {
        const text = pre.textContent.replace(/\n$/, "");
        try {
          await navigator.clipboard.writeText(text);
          button.textContent = "Copied";
          button.classList.add("done");
        } catch {
          button.textContent = "Select the text";
        }
        setTimeout(() => {
          button.textContent = "Copy";
          button.classList.remove("done");
        }, 1600);
      });
      bar.append(label);
      if (pre.classList.contains("plain")) wrap.classList.add("terminal");
      else bar.append(button);
      pre.replaceWith(wrap);
      wrap.append(bar, pre);
    });
  };

  const addSteppers = () => {
    document.querySelectorAll("ol.steps").forEach((steps) => {
      const pre = steps.parentElement.querySelector("pre.ascii");
      if (!pre) return;
      const lines = pre.textContent.replace(/\n$/, "").split("\n");
      pre.textContent = "";
      const spans = lines.map((line) => {
        const span = document.createElement("span");
        span.textContent = line;
        pre.append(span);
        return span;
      });
      const marks = spans.map((span) =>
        [...span.textContent.matchAll(/\[(\d+)\]/g)].map((match) => match[1])
      );
      steps.querySelectorAll("li").forEach((item, index) => {
        const start = marks.findIndex((found) => found.includes(String(index + 1)));
        if (start < 0) return;
        const next = marks.findIndex((found, i) => i > start && found.length > 0);
        const targets = spans.slice(start, next > start ? next : start + 1);
        const show = (on) => {
          targets.forEach((span) => span.classList.toggle("lit", on));
          item.classList.toggle("lit", on);
        };
        item.tabIndex = 0;
        item.addEventListener("mouseenter", () => show(true));
        item.addEventListener("mouseleave", () => show(item.classList.contains("pin")));
        item.addEventListener("focus", () => show(true));
        item.addEventListener("blur", () => show(item.classList.contains("pin")));
        item.addEventListener("click", () => {
          item.classList.toggle("pin");
          show(item.classList.contains("pin"));
        });
      });
    });
  };

  const addPartNavigation = () => {
    const parts = [...document.querySelectorAll("main .part")];
    parts.forEach((part, index) => {
      const next = parts[index + 1];
      if (!next) return;
      const a = document.createElement("a");
      a.className = "part-next";
      a.href = `#${next.querySelector("h2").id}`;
      const small = document.createElement("span");
      small.textContent = "Next";
      a.append(small, `${next.querySelector("h2").textContent} →`);
      part.append(a);
    });
  };

  const addAnchors = () => {
    document.querySelectorAll("main h2[id], main h3[id], main h4[id]").forEach((heading) => {
      const a = document.createElement("a");
      a.className = "anchor";
      a.href = `#${heading.id}`;
      a.setAttribute("aria-label", "Link to this section");
      a.textContent = "#";
      heading.append(a);
    });
  };

  const keepFlagsWhole = () => {
    document.querySelectorAll(":not(pre) > code").forEach((code) => {
      code.innerHTML = code.innerHTML.replace(/(^|\s)(--[\w-]+)/g, '$1<span class="nb">$2</span>');
    });
  };

  const markTable = (wrap) => {
    const max = wrap.scrollWidth - wrap.clientWidth;
    wrap.classList.toggle("can-left", wrap.scrollLeft > 1);
    wrap.classList.toggle("can-right", wrap.scrollLeft < max - 1);
  };

  const markTables = () => document.querySelectorAll(".table-wrap").forEach(markTable);
  document.addEventListener(
    "scroll",
    (event) => {
      if (event.target.classList && event.target.classList.contains("table-wrap")) markTable(event.target);
    },
    true
  );
  document.addEventListener("toggle", markTables, true);
  window.addEventListener("resize", markTables);
  markTables();

  let closedBeforePrint = [];
  window.addEventListener("beforeprint", () => {
    closedBeforePrint = [...document.querySelectorAll("details:not([open])")];
    closedBeforePrint.forEach((details) => (details.open = true));
  });
  window.addEventListener("afterprint", () => {
    closedBeforePrint.forEach((details) => (details.open = false));
    closedBeforePrint = [];
  });

  const picker = document.querySelector(".story-picker");
  const stories = [...document.querySelectorAll(".story")];
  const selectStory = (index) => {
    stories.forEach((story, i) => {
      story.hidden = i !== index;
      picker.children[i].setAttribute("aria-pressed", String(i === index));
    });
  };
  stories.forEach((story, index) => {
    const button = document.createElement("button");
    button.className = "button";
    button.type = "button";
    button.textContent = story.dataset.label;
    button.setAttribute("aria-controls", story.id);
    button.addEventListener("click", () => selectStory(index));
    picker.append(button);
  });
  selectStory(0);

  buildToc();
  addPartNavigation();
  addAnchors();
  keepFlagsWhole();
  addCopyButtons();
  addSteppers();
  window.addEventListener("scroll", queueScroll, { passive: true });
  window.addEventListener("resize", queueScroll);
  onScroll();
})();
