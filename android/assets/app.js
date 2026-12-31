// The screens. Phone (MainActivity.java) supplies the notes and calls the functions of `app`.
"use strict";

const app = (() => {
  const $ = (id) => document.getElementById(id);
  const SIZES = [13, 15, 17, 19, 22, 26, 30, 36];
  const SCREENS = { pages: "All pages", search: "Search", bookmarks: "Bookmarks", help: "Help", connect: "Connect", welcome: "Ward's TXT" };

  let book = null;
  let here = null;         // the page being read
  let screen = null;       // the screen shown over it, or null
  let trail = [];          // places to go back to: {page, scroll}
  let hiddenScroll = 0;    // how far the page was scrolled when a screen covered it
  let unfolded = new Set();
  let size = Number(localStorage.getItem("size")) || 17;
  let toastTimer = 0;

  /** Makes an element. Text always goes in as text, never as HTML. */
  function make(tag, className, text) {
    const el = document.createElement(tag);
    if (className) el.className = className;
    if (text !== undefined) el.textContent = text;
    return el;
  }

  function button(className, text, onTap) {
    const el = make("button", className, text);
    el.addEventListener("click", onTap);
    return el;
  }

  function say(message) {
    $("toast").textContent = message;
    $("toast").hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { $("toast").hidden = true; }, Math.max(4000, message.length * 60));
  }

  // ---- The page being read ----

  // A hidden element forgets its scrolling, so that is remembered here.
  const pageScroll = () => ($("page").hidden ? hiddenScroll : $("page").scrollTop);

  /**
   * Fills in the text, with its links. `hit` is a {start, end} to show, if any. For a bookmark
   * it also has `place`, where the bookmark is: that is marked with an empty .place to scroll to.
   */
  function drawText(hit) {
    const box = $("text");
    box.textContent = "";
    const problem = book.problem(here);
    if (problem) {
      box.append(make("p", "problem", problem));
      return;
    }
    const text = book.text(here);
    const sizes = Notes.findSizes(text);
    const headings = Notes.findHeadings(text);
    // What is not shown as it is written: links, and the markers of bookmarks, titles and sizes.
    const parts = [
      ...Notes.findLinks(text).map((l) => ({ ...l, link: true })),
      ...Notes.findBookmarks(text).map((b) => ({ ...b, hide: true })),
      ...sizes.flatMap((s) => [{ start: s.start, end: s.text, hide: true }, { start: s.textEnd, end: s.end, hide: true }]),
      ...headings.map((h) => ({ start: h.marker, end: h.text, hide: true })),
    ].sort((a, b) => a.start - b.start);

    /** Adds what is at `start` in the text, in the look it has there. */
    const add = (el, start) => {
      const heading = headings.find((h) => h.start <= start && start < h.end);
      const sized = sizes.find((s) => s.text <= start && start < s.textEnd);
      if (heading || sized) {
        const look = make("span", heading ? "title" + heading.level : "");
        // Compared with 12 points, a usual size on the computer, so Bigger text works here too.
        if (sized) look.style.fontSize = sized.size / 12 + "em";
        look.append(el);
        el = look;
      }
      box.append(el);
    };
    // Where the look of the text can change.
    const edges = [
      ...headings.flatMap((h) => [h.start, h.end]),
      ...sizes.flatMap((s) => [s.text, s.textEnd]),
      ...(hit ? [hit.start, hit.end] : []),
    ].sort((a, b) => a - b);
    let at = 0;
    const plain = (to) => {
      for (const edge of [...edges.filter((e) => e > at && e < to), to]) {
        if (edge === at) continue;
        const words = text.slice(at, edge);
        const found = hit && at < hit.end && edge > hit.start;
        add(found ? make("span", "found", words) : document.createTextNode(words), at);
        at = edge;
      }
    };
    for (const part of parts) {
      plain(part.start);
      if (hit && hit.place === part.start) add(make("span", "place"), part.start);
      if (!part.hide) {
        const el = drawLink(part.name, part.words);
        if (hit && hit.start < part.end && hit.end > part.start) el.classList.add("found");
        add(el, part.start);
      }
      at = part.end;
    }
    plain(text.length);
  }

  function drawLink(name, words) {
    const mark = Notes.linkedBookmark(name);
    const target = book.follow(here, name);
    const el = make("a", target ? "link" : "link missing", words);
    el.setAttribute("role", "link");
    el.addEventListener("click", () => {
      if (target) {
        go(target.page, target.start);
      } else if (mark !== null) {
        say(`There is no bookmark called “${mark}” in these notes.`);
      } else {
        say(`There is no page called “${name}” in these notes.`);
      }
    });
    return el;
  }

  function drawPage(hit) {
    localStorage.setItem("page", here);
    const above = $("trail");
    above.textContent = "";
    for (let id = Notes.parent(here); id !== null; id = Notes.parent(id)) {
      above.prepend(button("", Notes.title(id), () => go(id)), " › ");
    }
    drawText(hit);
    const subs = book.childrenOf(here);
    $("subs").hidden = subs.length === 0;
    $("subs-list").textContent = "";
    for (const id of subs) {
      const row = make("div", "row");
      row.append(button("open link", Notes.title(id), () => go(id)));
      $("subs-list").append(row);
    }
    showBar();
  }

  /**
   * Opens a page, at the words from `start` to `end` in its text if given, or with only `start`,
   * at the bookmark there. Back returns to where we were.
   */
  function go(page, start = null, end = null) {
    if (here !== null) trail.push({ page: here, scroll: pageScroll() });
    here = page;
    show(null);
    if (start === null) drawPage(null);
    else drawPage(end === null ? { ...Notes.wordsAtBookmark(book.text(page), start), place: start } : { start, end });
    // Unfold the pages above it, so it is in sight in the list.
    for (let id = Notes.parent(page); id !== null; id = Notes.parent(id)) unfolded.add(id);
    $("page").scrollTop = 0;
    const found = $("text").querySelectorAll(".found");
    const target = $("text").querySelector(".place") ?? found[0];
    if (target) {
      const top = target.getBoundingClientRect().top - $("page").getBoundingClientRect().top;
      $("page").scrollTop = Math.max(0, top - 24);
      for (const el of found) el.classList.add("flash");
      setTimeout(() => { for (const el of found) el.classList.remove("flash"); }, 2500);
    }
  }

  /** What the phone's Back button does. False means: nothing left, leave the app. */
  function back() {
    if (!$("menu").hidden) {
      openMenu(false);
    } else if (screen !== null && screen !== "welcome") {
      show(book ? null : "welcome");
    } else {
      let last;
      do {
        last = trail.pop();
      } while (last && !book.has(last.page));
      if (!last) return false;
      here = last.page;
      drawPage(null);
      $("page").scrollTop = last.scroll;
    }
    return true;
  }

  // ---- The other screens ----

  function show(name) {
    openMenu(false);
    screen = name;
    hiddenScroll = pageScroll();
    for (const id of Object.keys(SCREENS)) $(id).hidden = id !== name;
    $("page").hidden = name !== null;
    if (name === null) $("page").scrollTop = hiddenScroll;
    else $(name).scrollTop = 0;
    if (name === "pages") drawPages(true);
    if (name === "bookmarks") drawBookmarks();
    if (name === "search") {
      drawHits();
      $("words").focus();
      $("words").select();
    } else {
      $("words").blur();
    }
    showBar();
  }

  function showBar() {
    $("heading").textContent = screen === null ? Notes.title(here) : SCREENS[screen];
    $("to-pages").hidden = $("to-search").hidden = book === null;
    for (const el of $("menu").children) {
      el.hidden = book === null && ["bookmarks", "reload", "bigger", "smaller"].includes(el.dataset.go ?? el.dataset.do);
    }
  }

  function openMenu(open) {
    if (open) {
      const computer = JSON.parse(Phone.computer() || "null");
      $("reload").textContent = computer ? "Sync now" : "Read notes again";
      $("synced").hidden = !computer;
      if (computer) $("last-sync").textContent = "Last sync: " + when(computer.synced);
    }
    $("menu").hidden = $("shade").hidden = !open;
  }

  /** A time for people: today 14:05, or Mon 28 Dec 14:05. */
  function when(time) {
    const t = new Date(time);
    const clock = t.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    if (t.toDateString() === new Date().toDateString()) return "today " + clock;
    return t.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" }) + " " + clock;
  }

  /** Puts the code in groups of four while it is typed, as the computer shows it. */
  function groupCode() {
    const box = $("code");
    if (box.selectionStart !== box.value.length) return; // changing something in the middle
    box.value = (box.value.toUpperCase().replace(/[^A-Z0-9]/g, "").match(/.{1,4}/g) ?? []).join("-");
  }

  function connect() {
    $("connect-problem").hidden = true;
    $("connect-go").disabled = true;
    Phone.connect($("code").value, $("address").value);
  }

  function drawPages(findHere) {
    const list = $("pages-list");
    const scroll = list.scrollTop;
    list.textContent = "";
    const add = (up, depth) => {
      for (const id of book.childrenOf(up)) {
        const row = make("div", id === here ? "row here" : "row");
        row.style.paddingLeft = Math.min(depth, 8) * 18 + "px";
        const open = unfolded.has(id);
        if (book.childrenOf(id).length > 0) {
          const fold = button("fold", open ? "▾" : "▸", () => {
            if (open) unfolded.delete(id); else unfolded.add(id);
            drawPages(false);
          });
          fold.setAttribute("aria-label", (open ? "Fold " : "Show sub-pages of ") + Notes.title(id));
          row.append(fold);
        } else {
          row.append(make("span", "nofold"));
        }
        row.append(button("open", Notes.title(id), () => go(id)));
        list.append(row);
        if (open) add(id, depth + 1);
      }
    };
    add(null, 0);
    list.scrollTop = scroll;
    if (findHere) list.querySelector(".here")?.scrollIntoView({ block: "center" });
  }

  function drawRow(list, name, detail, onTap) {
    const row = make("div", "row");
    const open = button("open", name, onTap);
    if (detail) open.append(make("small", "", detail));
    row.append(open);
    list.append(row);
  }

  const pathOf = (id) => id.split("/").join(" › ");

  function drawBookmarks() {
    const list = $("bookmarks-list");
    list.textContent = "";
    for (const b of book.bookmarks) drawRow(list, b.name, pathOf(b.page), () => go(b.page, b.start));
    if (book.bookmarks.length === 0) list.append(make("div", "empty", "There are no bookmarks in these notes."));
  }

  function drawHits() {
    const list = $("hits");
    list.textContent = "";
    const words = $("words").value;
    const hits = book.search(words);
    for (const h of hits) drawRow(list, pathOf(h.page), h.line, () => go(h.page, h.start, h.end));
    if (words.trim() && hits.length === 0) list.append(make("div", "empty", "Nothing found."));
  }

  function resize(step) {
    const now = SIZES.findIndex((s) => s >= size);
    size = SIZES[Math.min(SIZES.length - 1, Math.max(0, now + step))];
    localStorage.setItem("size", size);
    document.documentElement.style.setProperty("--size", size + "px");
  }

  // ---- Called by the phone ----

  function setDark(dark) {
    document.documentElement.classList.toggle("dark", dark);
  }

  /** Takes in the notes the phone has read, keeping the reader's place. */
  function takeNotes() {
    const json = Phone.notes();
    if (!json) {
      show("welcome");
      return;
    }
    const first = book === null;
    book = new Notes.Notebook(JSON.parse(json).pages);
    const wanted = here ?? localStorage.getItem("page");
    if (wanted !== null && book.has(wanted)) {
      here = wanted;
    } else {
      if (here !== null) say(`“${Notes.title(here)}” is no longer in these notes.`);
      here = book.findChild(null, "Home") ?? book.ids[0];
      hiddenScroll = $("page").scrollTop = 0;
    }
    const scroll = pageScroll();
    drawPage(null);
    if (first || screen === "welcome" || screen === "connect") {
      show(null);
    } else if (screen === null) {
      $("page").scrollTop = scroll;
    } else if (screen === "pages") {
      drawPages(false);
    } else if (screen === "bookmarks") {
      drawBookmarks();
    } else if (screen === "search") {
      drawHits();
    }
  }

  function start(dark) {
    setDark(dark);
    takeNotes();
  }

  function reading() {
    say("Reading your notes…");
  }

  function loaded(changed, asked, problem) {
    if (asked) $("connect-go").disabled = false;
    if (asked && screen === "connect") {
      $("connect-problem").textContent = problem;
      $("connect-problem").hidden = !problem;
      $("toast").hidden = true;
      // The usual cause is the computer's firewall, so show what to do about it.
      if (problem.startsWith("Your computer was not found")) {
        $("connect-help").open = true;
        $("connect-help").scrollIntoView({ block: "nearest" });
      }
      if (problem) return;
      $("code").value = "";
      if (!changed) show(null);
    }
    if (problem) {
      // With notes on screen, a folder that can't be reached just now is no reason to interrupt.
      if (asked || book === null) say(problem);
      return;
    }
    if (changed) takeNotes();
    if (asked) {
      const n = book.ids.length;
      say(n === 1 ? "1 page is up to date." : `${n} pages are up to date.`);
    }
  }

  // ---- Taps ----

  const actions = {
    bigger: () => resize(1),
    smaller: () => resize(-1),
    reload: () => Phone.reload(),
    choose: () => Phone.chooseFolder(),
    donate: () => Phone.donate(),
  };
  for (const el of document.querySelectorAll("[data-go]")) el.addEventListener("click", () => show(el.dataset.go));
  for (const el of document.querySelectorAll("[data-do]")) {
    el.addEventListener("click", () => {
      // The menu stays open for the text size, so it can be tapped more than once.
      if (!["bigger", "smaller"].includes(el.dataset.do)) openMenu(false);
      actions[el.dataset.do]();
    });
  }
  $("welcome-choose").addEventListener("click", actions.choose);
  $("code").addEventListener("input", groupCode);
  $("connect-go").addEventListener("click", connect);
  for (const id of ["code", "address"]) {
    $(id).addEventListener("keydown", (e) => { if (e.key === "Enter") connect(); });
  }
  $("to-pages").addEventListener("click", () => show(screen === "pages" ? null : "pages"));
  $("to-search").addEventListener("click", () => show("search"));
  $("to-menu").addEventListener("click", () => openMenu(true));
  $("shade").addEventListener("click", () => openMenu(false));
  $("words").addEventListener("input", drawHits);

  resize(0);
  Phone.ready();
  return { start, setDark, back, reading, loaded, say };
})();
