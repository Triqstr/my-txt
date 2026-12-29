// Pages, links, bookmarks, titles and sizes: the same rules as storage.rs, bookmarks.rs and
// format.rs in the Linux app.
// A page id is its path without .txt, such as "Recipes/Soups".
"use strict";

const Notes = (() => {
  const lower = (s) => s.toLowerCase();
  const title = (id) => id.slice(id.lastIndexOf("/") + 1);
  const parent = (id) => (id.includes("/") ? id.slice(0, id.lastIndexOf("/")) : null);
  const childId = (parentId, name) => (parentId === null ? name : parentId + "/" + name);
  const compare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

  /** The name trimmed, or null if it can't be the name of a page. */
  function validPageName(name) {
    name = name.trim();
    if (!name || name.startsWith(".") || /[/\\\0\n[\]]/.test(name)) return null;
    return new TextEncoder().encode(name).length > 200 ? null : name;
  }

  /** The bookmark name trimmed and without # in front, or null if it isn't one. */
  function validBookmarkName(name) {
    name = name.trim().replace(/^[# ]+/, "").trimEnd();
    if (!name || /[{}[\]/\\|\u0000-\u001f\u007f-\u009f]/.test(name)) return null;
    return validPageName("#" + name) === null ? null : name;
  }

  /**
   * Every [[Page name]], [[#Bookmark]] and [[#Bookmark|words to show]] in a text, as
   * {start, end, name, words}. A link fits on one line.
   */
  function findLinks(text) {
    const links = [];
    let i = 0;
    while ((i = text.indexOf("[[", i)) >= 0) {
      const close = text.indexOf("]]", i + 2);
      if (close < 0) break;
      const inner = text.slice(i + 2, close);
      // Only for bookmarks: the name of a page may have a | in it.
      const shown = /^( *#[^|]*)\|(.*[^ ].*)$/.exec(inner);
      const name = inner.includes("\n") ? null : validPageName(shown ? shown[1] : inner);
      if (name === null) {
        i += 1;
      } else {
        links.push({ start: i, end: close + 2, name, words: shown ? shown[2].trim() : linkedBookmark(name) ?? name });
        i = close + 2;
      }
    }
    return links;
  }

  /** Every {#Name} in a text, as {start, end, name}. One inside a link doesn't count. */
  function findBookmarks(text) {
    const marks = [];
    if (!text.includes("{#")) return marks;
    const links = findLinks(text);
    const pattern = /\{#([^{}\n]*)\}/g;
    let match;
    while ((match = pattern.exec(text))) {
      const start = match.index;
      const name = validBookmarkName(match[1]);
      if (name !== null && !links.some((l) => l.start <= start && start < l.end)) {
        marks.push({ start, end: pattern.lastIndex, name });
      }
    }
    return marks;
  }

  /** The bookmark a link stands for ("#Oven" -> "Oven"), or null for a link to a page. */
  const linkedBookmark = (link) => (link.startsWith("#") ? link.replace(/^[# ]+/, "") : null);

  /** Every {size 24}words{/size}, as {start, text, textEnd, end, size}: the words are from text to textEnd. */
  function findSizes(text) {
    const sizes = [];
    if (!text.includes("{size ")) return sizes;
    const links = findLinks(text);
    const pattern = /\{size (\d{1,3})\}|\{\/size\}/g;
    let open = null;
    let match;
    while ((match = pattern.exec(text))) {
      const start = match.index;
      const end = pattern.lastIndex;
      if (links.some((l) => l.start <= start && start < l.end)) continue;
      if (match[1] === undefined) {
        if (open) sizes.push({ start: open.start, text: open.end, textEnd: start, end, size: open.size });
        open = null;
      } else if (Number(match[1]) >= 6 && Number(match[1]) <= 72) {
        open = { start, end, size: Number(match[1]) };
      }
    }
    return sizes;
  }

  /** The places of the {size 24} and {/size} markers, as [start, end]. */
  const sizeMarkers = (sizes) => sizes.flatMap((s) => [[s.start, s.text], [s.textEnd, s.end]]);

  /** Every title (level 1), heading (2) and small heading (3), as {start, marker, text, end, level}. */
  function findHeadings(text) {
    const headings = [];
    const markers = sizeMarkers(findSizes(text));
    let start = 0;
    for (const line of text.split("\n")) {
      const end = start + line.length;
      let marker = start;
      while (markers.length > 0 && markers[0][0] <= marker) marker = Math.max(marker, markers.shift()[1]);
      const match = marker <= end ? /^(#{1,3}) +/.exec(text.slice(marker, end)) : null;
      if (match) headings.push({ start, marker, text: marker + match[0].length, end, level: match[1].length });
      start = end + 1;
    }
    return headings;
  }

  /** The text with other characters in place of the markers, so they aren't found or shown. */
  function blankMarkers(text) {
    let out = "";
    let at = 0;
    const marks = findBookmarks(text).map((b) => [b.start, b.end]);
    for (const [start, end] of [...sizeMarkers(findSizes(text)), ...marks].sort((a, b) => a[0] - b[0])) {
      out += text.slice(at, start) + "\0".repeat(end - start);
      at = end;
    }
    return out + text.slice(at);
  }

  /**
   * The words to light up for the bookmark at `start`, as {start, end}, since the bookmark itself
   * doesn't show: those behind it on its line, else those before it, else the next line with words.
   */
  function wordsAtBookmark(text, start) {
    const seen = blankMarkers(text);
    const words = (from, to) => /[^\s\0]/.test(seen.slice(from, to).replace(/^\0*#{1,3} +/, ""));
    const lineEnd = (at) => (text.indexOf("\n", at) < 0 ? text.length : text.indexOf("\n", at));
    let end = lineEnd(start);
    if (words(start, end)) return { start, end };
    const from = start === 0 ? 0 : text.lastIndexOf("\n", start - 1) + 1;
    if (words(from, start)) return { start: from, end: start };
    while (end < text.length) {
      const next = end + 1;
      end = lineEnd(next);
      if (words(next, end)) return { start: next, end };
    }
    return { start, end: start };
  }

  /** All the pages of a notes folder. `list` holds {id, text} or {id, problem}. */
  class Notebook {
    constructor(list) {
      this.byId = new Map(list.map((p) => [p.id, p]));
      this.children = new Map();
      for (const id of this.byId.keys()) {
        const up = parent(id);
        if (!this.children.has(up)) this.children.set(up, []);
        this.children.get(up).push(id);
      }
      for (const ids of this.children.values()) {
        ids.sort((a, b) => compare(lower(title(a)), lower(title(b))) || compare(a, b));
      }
      /** Every page id, each page followed by its sub-pages. */
      this.ids = [];
      const walk = (up) => {
        for (const id of this.childrenOf(up)) {
          this.ids.push(id);
          walk(id);
        }
      };
      walk(null);
      /** Every bookmark, as {page, name, start}, in the order of the page list. */
      this.bookmarks = this.ids.flatMap((page) =>
        findBookmarks(this.text(page)).map((b) => ({ page, name: b.name, start: b.start })));
    }

    has(id) { return this.byId.has(id); }
    text(id) { return this.byId.get(id)?.text ?? ""; }
    problem(id) { return this.byId.get(id)?.problem ?? null; }
    childrenOf(id) { return this.children.get(id) ?? []; }

    findChild(up, name) {
      return this.childrenOf(up).find((id) => lower(title(id)) === lower(name)) ?? null;
    }

    /** The page a link on page `from` opens: a sub-page, then a page beside it, then a top-level one. */
    findPage(from, name) {
      return this.findChild(from, name) ?? this.findChild(parent(from), name) ?? this.findChild(null, name);
    }

    /** The bookmark a link on page `from` goes to: on that page if it is there, else the first one. */
    findBookmark(from, name) {
      const same = this.bookmarks.filter((b) => lower(b.name) === lower(name));
      return same.find((b) => b.page === from) ?? same[0] ?? null;
    }

    /**
     * Where a link goes: {page, start}, or null if there is nothing there.
     * `start` is the place of the bookmark in the page's text, null for a link to a page.
     */
    follow(from, link) {
      const mark = linkedBookmark(link);
      if (mark !== null) return this.findBookmark(from, mark);
      const page = this.findPage(from, link);
      return page === null ? null : { page, start: null };
    }

    /** Pages whose name or text holds the words, as {page, line, start} (start null: only the name). */
    search(words) {
      words = words.trim();
      if (!words) return [];
      const pattern = new RegExp(words.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/\s+/g, "[^\\S\\n]+"), "iu"); // any kind of space between words
      const hits = [];
      for (const page of this.ids) {
        const text = blankMarkers(this.text(page));
        const match = pattern.exec(text);
        if (match) {
          const from = text.lastIndexOf("\n", match.index - 1) + 1;
          const to = text.indexOf("\n", match.index);
          // Start a little before the words, so they show even in a very long line.
          const cut = Math.max(from, match.index - 40);
          const line = (cut > from ? "…" : "") + text.slice(cut, to < 0 ? text.length : to).replace(/\0/g, "").replace(/^#{1,3} +/, "").trim();
          hits.push({ page, line: line.slice(0, 160), start: match.index, end: match.index + match[0].length });
        } else if (pattern.test(title(page))) {
          hits.push({ page, line: "", start: null, end: null });
        }
      }
      return hits;
    }
  }

  return { Notebook, findLinks, findBookmarks, findSizes, findHeadings, wordsAtBookmark, linkedBookmark, title, parent };
})();

if (typeof module !== "undefined") module.exports = Notes;
