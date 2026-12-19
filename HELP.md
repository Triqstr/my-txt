# My TXT Help

My TXT is a plain-text notes editor. Every page is a .txt file in your notes folder (~/MyTXT), so your notes stay readable in any other editor too.

Open this help at any time with the Help button in the toolbar or F1.

## Support My TXT

My TXT is free. If it is useful to you, you can buy me a coffee at https://ko-fi.com/futureflow
The heart Donate button in the toolbar opens that page in your web browser.

## The window

- Toolbar along the top: Back, New page (+), Add link, Page menu, then on the right Search, Save, Donate, Help and Settings.
- Page list on the left: all your pages, with sub-pages indented under their page. Click a page to open it.
- The text of the open page on the right.
- A message line along the bottom.
- The title bar shows the page name, with a star (*) while it has changes that are not saved yet.

## Pages

- The first page is called Home. It is made for you the first time My TXT starts.
- New page: click the + button, type a name, and press Enter or Create. This makes a top-level page.
- Each page is saved as Name.txt in ~/MyTXT. A page's sub-pages are kept in a folder with the same name beside it, for example:
  ~/MyTXT/Recipes.txt
  ~/MyTXT/Recipes/Soups.txt
  ~/MyTXT/Recipes/Soups/Tomato.txt
- Sub-pages can have their own sub-pages, as deep as you like.

## Links and sub-pages

- A link to another page is written in the text as [[Page name]]. Links are shown in blue and underlined.
- Add link (Ctrl+L): type a sub-page name and My TXT puts [[name]] at the cursor and makes the sub-page. You can also just type [[name]] yourself.
- Click a link to open that page. My TXT looks for, in order: a sub-page of this page with that name, a page beside this one, a top-level page. If none exists, it makes a new sub-page.
- Back (Alt+Left) returns to the page you came from. It remembers the last 50 pages.

## Saving

- Pages save by themselves 1.5 seconds after you stop typing.
- They also save when you open another page or close the window.
- Save button (Ctrl+S) saves right away.

## Search

- Type in the search box (Ctrl+F) to search the names and text of all pages. The page list then shows the matching pages, each with the line that matched.
- Click a result to open the page; the matching words are selected.
- Press Escape, or empty the box, to see the whole page list again.

## Rename and delete pages

Use the Page button, or right-click a page in the list.

- Rename page (F2): its sub-pages move with it, and every [[link]] to it in your other pages is changed to the new name.
- Delete page: deletes the page and all its sub-pages, after asking. They are moved to the hidden .trash folder in your notes folder (~/MyTXT/.trash), in a folder named by date and time, so you can get them back by moving the files back by hand. Empty .trash whenever you like.

## Spell check

- Misspelled words get a red wavy underline.
- Right-click an underlined word to pick a suggestion, or choose Add to dictionary.
- Your added words are kept in ~/.config/my-txt/words.txt, one word per line, which you can edit.
- Words inside [[links]], web addresses and words with numbers are not checked.
- Settings has a Spell check switch and a Spelling language list. My TXT uses the same Hunspell dictionaries as LibreOffice and Firefox. To add a language, install its package, for example: sudo apt install hunspell-en-gb hunspell-de-de hunspell-fr

## Settings

Open Settings with the gear button or Ctrl+, (Escape closes it). Changes take effect straight away and are saved in ~/.config/my-txt/settings.conf.

- Text font and size: the font for the text you type.
- Menu and page list font: a separate font and size for buttons, menus and the page list.
- Use system fonts: puts both fonts back to the computer's normal font.
- Ctrl+Plus and Ctrl+Minus make the text bigger or smaller (from 6 to 72 points).
- Dark mode: light text on a dark background.
- Start maximized: open the window filling the screen, with the title bar and panel still showing.
- Start full screen: open in full screen. F11 switches full screen on and off at any time; the toolbar stays visible.
- Spell check and Spelling language (see Spell check above).
- Check for updates and Get test versions (see Updates below).

## Updates

- Settings, then Check for updates, looks for a newer version on GitHub (https://github.com/Triqstr/my-txt/releases).
- If one is found, click Install. It downloads the new .deb and a box asks for your password to install it. Close and reopen My TXT to start using the new version.
- Get test versions: also offers test versions (like 0.4.1-beta.1) before they are finished. Leave it off unless you want to help try new features. Testers move on to the finished version automatically when it comes out.

## Where your files are

- Notes: ~/MyTXT (each page is a .txt file).
- Deleted pages: ~/MyTXT/.trash
- Settings: ~/.config/my-txt/settings.conf
- Your dictionary words: ~/.config/my-txt/words.txt
- Uninstalling My TXT (sudo apt remove my-txt) keeps your notes and settings.

## Keys

- F1: this help
- Ctrl+S: save now
- Ctrl+L: add a link to a sub-page at the cursor
- F2: rename the page
- Ctrl+F: search all pages (Escape clears the search)
- Alt+Left: go back to the previous page
- Ctrl+Plus / Ctrl+Minus: bigger or smaller text
- F11: full screen on or off
- Ctrl+,: Settings (Escape closes it)
