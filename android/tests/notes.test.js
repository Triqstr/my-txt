// Links, bookmarks and search. Run with: node --test android/tests/
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const Notes = require("../assets/notes.js");

const book = (pages) => new Notes.Notebook(Object.entries(pages).map(([id, text]) => ({ id, text })));

test("links are found, and broken ones are ignored", () => {
  assert.deepEqual(Notes.findLinks("Café [[Soups]] end"), [{ start: 5, end: 14, name: "Soups", words: "Soups" }]);
  assert.deepEqual(Notes.findLinks("[[]] [[a\nb]] [[.hidden]] [[a/b]] [[open"), []);
  assert.deepEqual(Notes.findLinks("[[ Spaces ]][[Next]]").map((l) => l.name), ["Spaces", "Next"]);
});

test("bookmarks are found, and look-alikes are ignored", () => {
  assert.deepEqual(Notes.findBookmarks("Café {#Oven times} bread"), [{ start: 5, end: 18, name: "Oven times" }]);
  assert.deepEqual(Notes.findBookmarks("{#never closed {#Good}").map((b) => b.name), ["Good"]);
  assert.deepEqual(Notes.findBookmarks("{#} {# } {#open\nclose} {name} {#a/b} [[{#in a link}]]"), []);
});

test("pages are listed like in the Linux app: by name, each followed by its sub-pages", () => {
  const b = book({ "zebra": "", "Recipes/Soups/Tomato": "", "Recipes/Soups": "", "apple": "", "Recipes": "", "Recipes/bread": "" });
  assert.deepEqual(b.ids, ["apple", "Recipes", "Recipes/bread", "Recipes/Soups", "Recipes/Soups/Tomato", "zebra"]);
});

test("a link opens a sub-page first, then a page beside it, then a top-level page", () => {
  const b = book({ "Soups": "", "Recipes": "", "Recipes/Soups": "", "Recipes/Bread": "", "Recipes/Soups/Tomato": "", "Home": "" });
  assert.equal(b.follow("Recipes", "soups").page, "Recipes/Soups");
  assert.equal(b.follow("Recipes/Bread", "Soups").page, "Recipes/Soups");
  assert.equal(b.follow("Home", "Soups").page, "Soups");
  assert.equal(b.follow("Recipes/Soups/Tomato", "Home").page, "Home");
  assert.equal(b.follow("Home", "Tomato"), null);
});

test("a bookmark link works from any page and prefers its own page", () => {
  const b = book({ "A": "{#Top}", "B": "x {#Top}", "C": "", "Recipes": "", "Recipes/Soups": "Intro\n{#Blend it}" });
  assert.deepEqual(b.follow("C", "#blend IT"), { page: "Recipes/Soups", name: "Blend it", start: 6 });
  assert.equal(b.follow("B", "#Top").page, "B");
  assert.equal(b.follow("C", "#Top").page, "A");
  assert.equal(b.follow("C", "#Missing"), null);
});

test("a link to a bookmark can show other words", () => {
  const { findLinks } = Notes;
  const shown = (text) => findLinks(text).map((l) => [l.name, l.words]);
  assert.deepEqual(shown("a [[#Cake (2)|Chocolate Cake]] b"), [["#Cake (2)", "Chocolate Cake"]]);
  assert.deepEqual(shown("[[#Oven times]] [[Bread]] [[A|B]]"), [["#Oven times", "Oven times"], ["Bread", "Bread"], ["A|B", "A|B"]]);
  const b = book({ "Home": "[[#Cake (2)|Cake]]", "Cake": "x\n{#Cake (2)}" });
  assert.equal(b.follow("Home", findLinks(b.text("Home"))[0].name).page, "Cake");
});

test("search finds words in text and names, whatever their case", () => {
  const b = book({ "Home": "one\nCafé AU lait here\nthree", "Lait": "", "Other": "a+b" });
  assert.deepEqual(b.search("au LAIT").map((h) => [h.page, h.line]), [["Home", "Café AU lait here"]]);
  assert.deepEqual(b.search("lait").map((h) => h.page), ["Home", "Lait"]);
  assert.deepEqual(b.search("a+b").map((h) => h.page), ["Other"]);
  assert.deepEqual(b.search("  "), []);
  const spaces = book({ "Chocolate\u00a0Cake": "Mix" });
  assert.deepEqual(spaces.search("chocolate cake").map((h) => h.page), ["Chocolate\u00a0Cake"]);
});

test("a page that can't be read doesn't stop the others", () => {
  const b = new Notes.Notebook([{ id: "Broken", problem: "This is not a plain text file." }, { id: "Good", text: "{#Here}" }]);
  assert.equal(b.problem("Broken"), "This is not a plain text file.");
  assert.deepEqual(b.bookmarks.map((x) => x.page), ["Good"]);
});

test("the help describes everything in the menu, here and in HELP.md", () => {
  const html = fs.readFileSync(path.join(__dirname, "../assets/index.html"), "utf8");
  const phoneHelp = html.slice(html.indexOf('<section id="help"'), html.indexOf('<div id="shade"'));
  const helpFile = fs.readFileSync(path.join(__dirname, "../../HELP.md"), "utf8");
  const menu = html.slice(html.indexOf('<div id="menu"'), html.indexOf('<div id="toast"'));
  const names = [...menu.matchAll(/<button[^>]*>(?:<span.*?<\/span> )?([^<]+)</g)].map((m) => m[1]).filter((n) => n !== "Help");
  assert.equal(names.length, 7);
  const phonePart = helpFile.slice(helpFile.indexOf("## Read your notes on an Android phone"));
  for (const name of [...names, "ko-fi.com/futureflow"]) {
    assert.ok(phoneHelp.includes(name), `the phone's help does not mention ${name}`);
    assert.ok(helpFile.includes("## Read your notes on an Android phone") && phonePart.includes(name) || name.startsWith("ko-fi"), `HELP.md does not mention ${name}`);
  }
});

test("sizes and headings are found like in the Linux app", () => {
  assert.deepEqual(Notes.findSizes("Café {size 24}big{/size} end"), [{ start: 5, text: 14, textEnd: 17, end: 24, size: 24 }]);
  for (const no of ["{size 24}open", "{size 5}a{/size}", "{size 73}a{/size}", "a{/size}", "[[{size 24}a]] b{/size}"]) {
    assert.deepEqual(Notes.findSizes(no), [], no);
  }
  const short = (t) => Notes.findHeadings(t).map((h) => [h.start, h.text, h.end, h.level]);
  assert.deepEqual(short("# Café\ntext\n## Oven times\n### x"), [[0, 2, 6, 1], [12, 15, 25, 2], [26, 30, 31, 3]]);
  assert.deepEqual(short("{size 20}# T{/size}"), [[0, 11, 19, 1]]);
  assert.deepEqual(short("#tag\n # a\n#### b\n#"), []);
});

test("search does not find or show the markers", () => {
  const b = book({ "Home": "## Oven {size 24}times{/size}" });
  assert.deepEqual(b.search("size"), []);
  assert.deepEqual(b.search("times"), [{ page: "Home", line: "Oven times", start: 17, end: 22 }]);
});

test("search does not find or show bookmarks, whose names are out of sight on the page", () => {
  const b = book({ "Home": "x\n# {#3rgka5wkwlx8}Chocolate Cake" });
  assert.deepEqual(b.search("3rgka5"), []);
  assert.deepEqual(b.search("cake").map((h) => h.line), ["Chocolate Cake"]);
});

test("going to a bookmark lights up the words beside it", () => {
  const lit = (text) => {
    const { start, end } = Notes.wordsAtBookmark(text, Notes.findBookmarks(text)[0].start);
    return text.slice(start, end).replace(/\{#[^}]*\}/g, "");
  };
  assert.equal(lit("a\n{#x}Chocolate Cake\nb"), "Chocolate Cake");
  assert.equal(lit("Mix it. {#x}Then bake.\nb"), "Then bake.");
  assert.equal(lit("a\nOven times {#x}\nb"), "Oven times ");
  assert.equal(lit("a\n{#x}\n\nBlend it\nb"), "Blend it");
  assert.equal(lit("# {#x}\nBlend it"), "Blend it");
  assert.equal(lit("a\n{#x}{#y}\nb"), "b");
  assert.equal(lit("a\n{#x}"), "");
  assert.equal(lit("{#x}"), "");
});

test("the app names the same port and message everywhere", () => {
  const read = (file) => fs.readFileSync(path.join(__dirname, "..", file), "utf8");
  const client = read("src/io/github/triqstr/mytxt/SyncClient.java");
  const port = /static int port = (\d+)/.exec(client)[1];
  assert.ok(read("../src/sync.rs").includes(`const PORT: u16 = ${port};`));
  assert.deepEqual([...read("assets/index.html").matchAll(/ufw allow (\d+)/g)].map((m) => m[1]), [port, port]);
  // app.js shows the firewall command when this message comes.
  const start = /problem.startsWith\("([^"]+)"\)/.exec(read("assets/app.js"))[1];
  assert.ok(client.includes(`NOT_FOUND = "${start}`));
});

test("the version shown in the app is the version of the app", () => {
  const read = (file) => fs.readFileSync(path.join(__dirname, "..", file), "utf8");
  const version = /android:versionName="([^"]+)"/.exec(read("AndroidManifest.xml"))[1];
  assert.ok(read("assets/index.html").includes(`<div class="version">Version ${version}</div>`));
  assert.ok(read("assets/index.html").includes(`Ward's TXT for Android ${version}`));
});
