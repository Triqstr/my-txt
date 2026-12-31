# Ward's TXT Help

Ward's TXT is a plain-text notes editor. Every page is a .txt file in your notes folder (~/MyTXT), so your notes stay readable in any other editor too.

Ward's TXT was called My TXT before version 0.5.23. Your notes folder is still MyTXT and the command is still my-txt, so nothing you already have needs to move.

Open this help at any time with the Help button in the toolbar or F1.

## Support Ward's TXT

Ward's TXT is free. If it is useful to you, you can buy me a coffee at https://ko-fi.com/futureflow
The heart Donate button in the toolbar opens that page in your web browser.

## The window

- Toolbar along the top: Back, New page (+), Open file, Title menu, Size menu, Add link, Bookmark menu, Page menu, then on the right Search, Save, Donate, Help and Settings.
- Page list on the left: all your pages, with sub-pages indented under their page. Click a page to open it.
- The text of the open page on the right.
- A message line along the bottom.
- The title bar shows the page name, with a star (*) while it has changes that are not saved yet.

## Pages

- The first page is called Home. It is made for you the first time Ward's TXT starts.
- New page: click the + button, type a name, and press Enter or Create. This makes a top-level page.
- Each page is saved as Name.txt in ~/MyTXT. A page's sub-pages are kept in a folder with the same name beside it, for example:
  ~/MyTXT/Recipes.txt
  ~/MyTXT/Recipes/Soups.txt
  ~/MyTXT/Recipes/Soups/Tomato.txt
- Sub-pages can have their own sub-pages, as deep as you like.
- Fold sub-pages away: in the page list, a page with sub-pages has an arrow (▾). Click the page to open it and hide its sub-pages (the arrow becomes ▸). Click it again to show them. Every top-level page is always listed.
- Links always work, even when the page they open is folded away. Clicking a link shows just that page's set of pages in the list: the pages above it and its own sub-pages are unfolded, and the other pages' sub-pages are folded. Every top-level page is still listed.

## Open other .txt files

You can open and edit any text file on your computer, not just the pages in ~/MyTXT.

- Open file button (the folder icon) or Ctrl+O: pick a file. The list shows Text files; choose All files in the list to see every file.
- From your file manager: right-click a .txt file and choose Open With, then Ward's TXT. If Ward's TXT is already open, the file opens in the same window.
- From a terminal: my-txt path/to/file.txt
- The file is edited where it is, and it saves by itself like a page. The title bar shows its name and folder.
- Tabs: every file you open gets a tab above the text, with its name. It stays there while you click pages in the list, so you can go back to it with one click. Point at a tab to see where the file is.
- Close a file with the × on its tab, or Ctrl+W while you are editing it. It is saved first. Closing only takes it out of Ward's TXT; the file stays on your computer.
- The tabs are remembered: files still open when you close Ward's TXT have their tabs back next time (a file that was moved or deleted is left out).
- A .txt file inside your notes folder opens as that page.
- Files written by older programs (Latin-1 text, or with a byte order mark) open correctly and are saved back the same way, so letters like é are kept. This works for pages in your notes folder too. If you type something Latin-1 has no letter for, such as an emoji, the file is saved as UTF-8 instead.
- A file you don't have permission to change opens read-only. Pictures and other files that are not plain text are not opened.
- In an opened file, a [[Name]] link opens Name.txt from the same folder, or else your page called Name. Add link, Rename page and Delete page work on pages in your notes folder only.
- Back (Alt+Left) returns to the page or file you had open before.

## Import .txt files and Word documents as pages

Import copies .txt files and Word documents (.docx) into your notes, each as a page under the heading (page) you choose. The name of the file becomes the name of the page: Tomato soup.txt or Tomato soup.docx becomes the page Tomato soup.

- Click the Page button, then Import files (or press Ctrl+I). You can also right-click the heading in the page list and choose it there; that heading is then already picked.
- Pick the file. To import several at once, hold Ctrl and click each one, or press Ctrl+A for all of them. Then click Next. If there are folders in the list too, Ctrl+A selects them as well and Next may do nothing. Then click the first file, and hold Shift and click the last one.
- Pick the page they go under. Type in the Find a page box to shorten the list. Top of the list puts them beside your top-level pages instead. If you import again straight away, the same heading is already picked. The line above the buttons shows where they will go.
- Click Import. The first new page opens. If something needs your attention, a message says so. Files that were not imported come first in it, each with the reason.
- Your original files are not changed or moved. The pages are copies, so later changes to one don't change the other. To edit a file where it is instead, use Open file.
- Import never replaces a page. If the name is already used there, the new page gets a number, such as List (2), and Ward's TXT tells you.
- A page name can't contain [ ] or \, or start with a dot, so those are changed: list [old].txt becomes list (old).
- Pictures and other files that are not plain text are not imported, and Ward's TXT tells you which. Folders are not imported either: go into the folder and select the files there.
- Pages you deleted can be brought back this way too: in the file picker press Ctrl+H to see hidden folders, and look in MyTXT, then .trash.

## Word and Google Docs documents

Word documents (.docx) are imported the same way as .txt files (see above). This also brings in your Google Docs, with their bookmarks.

- Get your files from Google Docs: in Google Drive (drive.google.com), hold Ctrl and click the documents, then right-click and choose Download. Google makes .docx files of them, packed in a .zip file. Extract the .zip file first, then import the .docx files in it.
- Bookmarks become Ward's TXT bookmarks. Google Docs gives bookmarks no names, so each is named after the words it stands in front of: a bookmark at the heading Oven times becomes {#Oven times}. If that name is already used, it gets a number, such as {#Oven times (2)}. Bookmarks that were given a name in Word keep it.
- Links and cross-references to a bookmark or a heading in the same document become links here too. They show the words they had in the document.
- Links from one document to another: links to a bookmark or heading in another document, such as in a table of contents, work once both documents are imported. You can import them together or one by one, in any order. A link whose document is not there yet keeps its words and web address, and Ward's TXT tells you how many there are. When you import that document later, the web address becomes a link by itself.
- Pages that you imported with an older version and that still show web addresses are put right the next time you import something.
- If you import a document and a copy of it ("Copy of …"), links go to the original.
- A link to a whole document works if its words are the name of that document and the two are imported together.
- Ward's TXT keeps a list of the bookmarks it imported in the hidden file .imported-bookmarks in your notes folder. It is only used to make these links.
- Links to web pages keep their address behind the words, in ( ).
- Headings become titles. In Word, Google Docs, LibreOffice and ONLYOFFICE these are the lines with a heading style, such as Heading 1. Title and Heading 1 become a title, Heading 2 a heading, and Subtitle, Heading 3 and deeper ones a small heading (see Titles and headings below). A line that was only made big or bold by hand stays normal text; click in it and press Ctrl+1 to make it a title. In a table, a heading becomes normal text, because each row is one line.
- What is kept: the text, headings, lists with their bullets and numbers, tables (one line for each row, with tabs between the cells), and footnotes (at the end of the page).
- What is left out: pictures, comments, page headers and footers, and the looks of the text, such as sizes, bold and colors. Ward's TXT tells you how many pictures it left out.
- From LibreOffice or ONLYOFFICE: save the document as Word (.docx), then import that file. Bookmarks keep the names you gave them there, with spaces instead of underscores: Oven_times becomes {#Oven times}.
- Old Word files (.doc), LibreOffice files (.odt) and documents with a password can't be imported. Open them in LibreOffice or Word and save them as .docx without a password first.
- To edit a Word document as a document, use LibreOffice or Word. Open file (Ctrl+O) in Ward's TXT is for text files only.

## Titles and headings

Make a line stand out as the title of a page or the heading of a part.

- Click in the line, choose Title in the toolbar, then Title (Ctrl+1), Heading (Ctrl+2) or Small heading (Ctrl+3). The whole line becomes bold and bigger.
- Press Enter at the end of the line to go on with normal text.
- Turn it back: click in the line and choose Title, then Normal text (Ctrl+0).
- Several lines at once: highlight them first.
- Headings in Word and Google Docs documents become titles by themselves when you import the document (see Word and Google Docs documents above).
- In the text, a title starts with # and a space, a heading with ## and a small heading with ###. These marks are out of sight (see Marks in the text below). You can type them yourself too. This is how the page stays a plain .txt file, and many other programs know these marks as well.
- Backspace at the start of a title makes it normal text again, like Ctrl+0.
- A line that starts with # and a space for another reason is shown as a title too. Put a space in front of the # to stop that.
- A title follows the Text font and size in Settings: it is always a bit bigger than your normal text. Making a line a title takes off the sizes you gave its words before; you can give them a size again afterwards.

## Size of some of the text

Make some words bigger or smaller than the rest.

- Highlight the words, choose Size in the toolbar, then a number. Other size lets you type any size from 6 to 72 points.
- Bigger (Ctrl+>) and Smaller (Ctrl+<) go one step at a time. On most keyboards, that is Ctrl+Shift+. and Ctrl+Shift+, (the full stop and comma keys). The words stay highlighted, so you can press it again.
- With nothing highlighted, the size is for the word the cursor is in. If the cursor is not inside a word, it is for what you type next; choose Size, then Normal size, to go on with normal text.
- Turn it back: highlight the words and choose Size, then Normal size.
- In the text, sized words are written {size 24}like this{/size}. The two marks are out of sight (see Marks in the text below).
- To change the size of all the text instead, use Ctrl+Plus and Ctrl+Minus or Settings. Words with a size of their own keep it.
- Titles and sizes work in your pages and in .txt and .md files you open. Other files, such as scripts, are shown as they are.
- Undo (Ctrl+Z) takes back a title or size like any other change.

## Marks in the text

Titles, sizes and bookmarks are kept in the page as marks: # in front of a title, {size 24} and {/size} around sized words, {#Name} for a bookmark, and [[ ]] around a link. Ward's TXT keeps these marks out of sight, so you see only your words.

- Show marks: press Ctrl+M, or choose Title, then Show or hide marks, or use the Show marks switch in Settings. The # and size marks then show small and gray and bookmarks show in orange, so you can change or delete them. Links show their [[ ]]. Press Ctrl+M again to hide them.
- While they are out of sight, Backspace and Delete skip the marks, so you can't break one by accident. Deleting a whole line deletes its marks too, and deleting all the words of a link deletes the link. What you type beside a link does not become part of it.
- Copying whole lines inside Ward's TXT keeps their titles, sizes and bookmarks. After pasting a copy of a line that has a bookmark, that bookmark is in two places; show the marks and delete one of them.
- Pasting into another program gives only the words you see. With the marks shown, they are copied as well.
- In other programs, and in the .txt files themselves, the marks can always be seen.
- The # shows while a title has no words yet.

## Selecting text with Ctrl and Alt

Besides dragging with the mouse and Shift+click, you can select text with two clicks:

- Mark the start, then Ctrl: click where the text starts, then hold Ctrl and click (or double-click) where it ends. Everything in between is selected.
- Mark the end, then Alt: click where the text ends, then hold Alt and click (or double-click) where it starts.
- Text at the left margin: you don't need to click first. Hold Ctrl and double-click where the text ends; it is selected from the left margin of that line.
- Text at the right margin: hold Alt and double-click where the text starts; it is selected to the right margin of that line.
- The start or end click counts until you type or move the cursor with the keys.
- If Alt+click moves the window instead of selecting, your desktop uses Alt for moving windows. Use Shift+click instead, or turn that off in your desktop's window settings.

## Copy text by highlighting it

Ward's TXT can copy text as soon as you highlight it, so you don't need Ctrl+C. This is off until you turn it on: open Settings and switch on Copy highlighted text.

- Highlight text in a page or an opened file by dragging, double-clicking a word, triple-clicking a line, with Shift and the arrow keys, with Ctrl+A, or with the Ctrl and Alt clicks above. It is copied when you let go, and the message line says how many characters were copied.
- Paste it anywhere with Ctrl+V.
- Each time you highlight something, it replaces what you copied before. To paste over some text, don't highlight that text first, because that copies it. Instead, delete the old text, then copy the new text and paste it. Or turn the setting off while you do it.
- Blank text (only spaces or empty lines) is not copied, so a slip of the mouse doesn't lose what you copied before.
- Words that Ward's TXT highlights itself, such as a search result, are not copied. Select All in the right-click menu isn't either; use Ctrl+A.
- Ctrl+C and Ctrl+X work as usual, whether the setting is on or off.

## Links and sub-pages

- A link to another page is written in the text as [[Page name]]. Links are shown in blue and underlined, and the [[ ]] is out of sight (see Marks in the text above).
- Add link (Ctrl+L): type a sub-page name and Ward's TXT puts [[name]] at the cursor and makes the sub-page. You can also just type [[name]] yourself.
- Click a link to open that page. Ward's TXT looks for, in order: a sub-page of this page with that name, a page beside this one, a top-level page. If none exists, it makes a new sub-page.
- Back (Alt+Left) returns to the page you came from. It remembers the last 50 pages.

## Bookmarks

A bookmark marks one place in a page, so a link can take you straight to that place instead of to the top of the page. You can link to it from any page.

- Place a bookmark: click the place in the text, choose Bookmark, then Place a bookmark here (Ctrl+B), type a name, and press Enter. If you highlight some text first, such as a heading, it is suggested as the name and the bookmark goes in front of it.
- Link to it: click where the link should go, on the same page or any other page, choose Bookmark, then Link to a bookmark (Ctrl+K). Pick the bookmark from the list, which shows all your pages' bookmarks. You can type part of its name, or of its page's name, to find it.
- Click the link to go there. The page opens at the bookmark, with the cursor just after it. Back (Alt+Left) returns to the page you came from. If the bookmark is on the page you are already on, the page only scrolls, so Back does not undo that jump.
- In the text, a bookmark is written {#Name} and a link to it [[#Name]]. To show other words for the link, write [[#Name|other words]]. You see only the words, in blue; Ctrl+M shows the marks, with the bookmark in orange. You can type them yourself too.
- Every bookmark needs its own name. Upper and lower case count as the same. A name can't contain { } [ ] / | or \. If you type the same name in two places by hand, a link goes to the one on its own page, or else to the first one in the page list.
- Links keep working when you rename the page, or cut the bookmark and paste it into another page.
- Rename a bookmark: press Ctrl+M to show the marks, change its name in the text, then change it in the links to it as well. Search (Ctrl+F) for #Name to find them.
- Remove a bookmark: press Ctrl+M to show the marks and delete {#Name} from the text. Clicking a link to it then says there is no such bookmark.
- Bookmarks in Word and Google Docs documents come along when you import the document (see Word and Google Docs documents above).
- Bookmarks work in the pages in your notes folder. A file you opened from another folder can link to them, but to be linked to from your pages it has to be imported first (Ctrl+I).

## Saving

- Pages save by themselves about 1.5 seconds after you start typing, and again about every 1.5 seconds while you keep typing.
- They also save when you open another page or close the window.
- Save button (Ctrl+S) saves right away.

## If another program changes the same page

You can have a page (or an opened file) in Ward's TXT and change it in another program too. Ward's TXT checks the file before every save and never replaces the other program's text without asking.

- Nothing unsaved in Ward's TXT: when you come back to the Ward's TXT window, it shows the new text by itself and says so in the message line.
- Unsaved typing in Ward's TXT: a question appears, and your newest typing is not saved until you choose.
  - Keep my text: saves what you typed in Ward's TXT.
  - Use the other text: shows the file as the other program left it. Ward's TXT saves while you type, so if some of your typing was saved before the other program made its change, that part is in the other text too.
  - Not now (or Escape): goes back to the page without saving. You are asked again the next time it tries to save.
- The text you don't keep is put in ~/MyTXT/.trash, in a folder named by date and time, so you can still get it back. This is also where it goes for files outside your notes folder.
- If the question appears when you close the window or open another page, choose first, then close or open again.
- If the file was deleted by another program, typing in the page makes it again.

## Search

- Type in the search box (Ctrl+F) to search the names and text of all pages. The page list then shows the matching pages, each with the line that matched.
- Click a result to open the page; the matching words are selected.
- Press Escape, or empty the box, to see the whole page list again.

- To look for words in the open page only, or to change them, use Find and replace below.

## Find and replace

Find words in the page (or opened file) you have open, and change them to other words.

- Open it with Ctrl+H, or click the Page button, then Find and replace. A bar opens above the text. If you highlight some words first, they are already filled in.
- Type in the Find box. Every place where the words are turns yellow, the one you are at turns orange, and beside the box you see, for example, 3 of 12.
- Go to the next place with Enter, F3 or the down arrow, and to the one before with Shift+Enter, Shift+F3 or the up arrow. After the last one it goes on from the top.
- Replace: type the new words in the Replace with box and press Enter, or click Replace. This changes the orange one and goes to the next. To skip one, go to the next place instead.
- Replace all changes every one in this page at once. The message line says how many. Your other pages are not changed.
- Leave the Replace with box empty to take the words out.
- Take it back: press Ctrl+Z. It takes back a whole Replace all in one go.
- Match case finds only words with the same upper and lower case letters: soup doesn't find Soup.
- Whole words doesn't find words inside longer ones: cake doesn't find cakes or pancake. The new words are always put in just as you typed them.
- Close the bar with Escape or its × button. F3 opens it again with the same words.
- Titles, sizes and bookmarks stay as they are when you change their words. The words of a link such as [[#Name|other words]] can be changed too.
- The name in a [[Page name]] or [[#Name]] link is found but never replaced, because the link would stop working. The message line says how many were left alone. To change a page's name together with the links to it, use Rename page (F2). With the marks shown (Ctrl+M), the marks are found too, but not replaced either.
- In a file that is open read-only you can find words, but not replace them.

## Rename and delete pages, and empty the trash

Use the Page button, or right-click a page in the list. Find and replace, Import files, Backups, Phone sync and Empty trash are in the same menu.

- Rename page (F2): its sub-pages move with it, and every [[link]] to it in your other pages is changed to the new name.
- Delete page: deletes the page and all its sub-pages, after asking. They are moved to the hidden .trash folder in your notes folder (~/MyTXT/.trash), in a folder named by date and time, so you can get them back by moving the files back by hand.
- Empty trash: deletes everything in the .trash folder for good, after asking. The question says how many files there are, and you can't get them back from the trash afterwards. The trash holds pages you deleted and texts you chose not to keep; your other pages are not touched. If a file from the trash is open in a tab, its tab is closed first. Ward's TXT never empties the trash by itself.

## Backups

Ward's TXT makes a backup of all your notes by itself, on every day they have changed. You don't have to do anything for it. To see your backups, click the Page button, then Backups, or open Settings and click Backups.

- When: a few seconds after you start Ward's TXT, and while it stays open it looks again every 10 minutes. There is at most one automatic backup a day, and none if nothing changed since the last one. So it holds your notes as they were when you started that day; what you type later is in the next one.
- Back up now makes one straight away, for example before a big change. If your notes are the same as in the newest backup, it makes no second copy and says that they are already backed up.
- Kept in: the folder MyTXT-backups in your home folder, beside MyTXT. It is not inside MyTXT, so your backups don't go to your phone with your notes. Open folder shows it.
- Each backup is one .zip file named by its date and time, such as MyTXT 2026-12-28 16.30.05.zip. It holds all your pages as ordinary .txt files, so you can open it without Ward's TXT too. Each one is checked right after it is made.
- Extra copy: click Choose folder and pick a folder on another drive. Ward's TXT makes a folder MyTXT-backups there and copies each new backup to it. This way your notes are safe if the drive in your computer breaks. If the other drive is not connected, nothing goes wrong: the newest backup is copied within 10 minutes after the drive is there again, or the next time you start Ward's TXT. Stop extra copies ends this; the copies already made stay.
- Delete old backups: you choose how many are kept. Keep the newest is the number of newest backups that stay, from 1 to 999. One a month for keeps the last backup of each month as well, for that many months, so you can go back further; set it to 0 if you don't want that. To begin with these are 14 and 12, which is 25 backups at most.
- Older ones than that are deleted when the next backup is made, not while you are changing the numbers. The same numbers count for the extra copy. Other files in the folders are never touched.
- Switch Delete old backups off to keep every backup until you delete it yourself. To keep just one of them for good, copy it to another folder.
- Not in the backups: the trash, your settings, your dictionary words, and files you opened from other folders (the ones with a tab above the text). To have such a file in the backups, make it a page with Import files (Ctrl+I).
- Automatic backups can be switched off in the Backups window. Back up now still works then.

Get everything back:

- In the Backups window, click Restore beside the backup you want, then Restore. All your notes are then as they were at that time.
- This replaces every page. Ward's TXT first makes a backup of your notes as they are now, and moves those pages to the trash, so you can change your mind.

Get one page back:

- In the Backups window, click Open folder and open the .zip file. Take the page's .txt file out of it, for example by dragging it to your desktop.
- In Ward's TXT choose Page, then Import files (Ctrl+I), and pick that file. If you still have a page with that name, the old one is put beside it as Name (2).

On a new computer: install Ward's TXT, connect the drive with the extra copies, and choose that folder with Choose folder. The backups on it show in the list, and you can click Restore.

## Spell check

- Misspelled words get a red wavy underline.
- Right-click an underlined word to pick a suggestion, or choose Add to dictionary.
- Your added words are kept in ~/.config/my-txt/words.txt, one word per line, which you can edit.
- Words inside [[links]], {#bookmarks} and {size 24} marks, web addresses and words with numbers are not checked.
- Settings has a Spell check switch and a Spelling language list. Ward's TXT uses the same Hunspell dictionaries as LibreOffice and Firefox. To add a language, install its package, for example: sudo apt install hunspell-en-gb hunspell-de-de hunspell-fr

## Settings

Open Settings with the gear button or Ctrl+, (Escape closes it). Changes take effect straight away and are saved in ~/.config/my-txt/settings.conf.

- Text font and size: the font for all the text you type. To change only some words, see Size of some of the text above.
- Menu and page list font: a separate font and size for buttons, menus and the page list.
- Use system fonts: puts both fonts back to the computer's normal font.
- Ctrl+Plus and Ctrl+Minus make the text bigger or smaller (from 6 to 72 points).
- Dark mode: light text on a dark background.
- Start maximized: open the window filling the screen, with the title bar and panel still showing.
- Start full screen: open in full screen. F11 switches full screen on and off at any time; the toolbar stays visible.
- Spell check and Spelling language (see Spell check above).
- Copy highlighted text: copies text as soon as you highlight it (see Copy text by highlighting it above). Off unless you turn it on.
- Show marks: shows the marks of titles, sizes, bookmarks and links in the text (see Marks in the text above). Off unless you turn it on.
- Backups: opens the Backups window, with the Automatic backups switch and the folder for the extra copy (see Backups above).
- Phone sync: opens the Phone sync window (see Phone sync below).
- Check for updates and Get test versions (see Updates below).

## Read your notes on an Android phone

There is a separate Ward's TXT app for Android phones (Android 7 or newer). It shows your notes with working links and bookmarks. It only reads: nothing on the phone can change a note.

- Install it: open the my-txt-viewer .apk file on the phone. Android asks you to allow installing apps from the place you opened it in.
- Get your notes onto the phone with Phone sync (see below).
- ☰ lists all your pages. Tap an arrow to show or fold a page's sub-pages, and tap a name to open it.
- Titles and sizes show as they do on the computer.
- Tap a blue link to open its page or go to its bookmark. The words at a bookmark light up for a moment when you go there; the bookmark itself, such as {#Name}, doesn't show in the text (from version 0.2.2 of the phone app). A gray link leads to something that isn't in the notes on the phone. The phone's Back button returns to where you were.
- The magnifying glass is Search, for words in all your pages.
- ⋮ is the menu. Bookmarks lists every bookmark; tap one to go there. Bigger text and Smaller text change the size of your notes. Sync now gets your newest notes straight away. Connect to my computer is for connecting the first time, or with a new code. Help explains the app, and Donate opens https://ko-fi.com/futureflow in your web browser. The bottom of the menu says when the last sync was and which version of the app you have.
- Dark or light follows the phone's own setting.

## Phone sync

Phone sync brings your notes to the Ward's TXT app on your phone by itself, over your own Wi-Fi. It needs version 0.2.0 or newer of the phone app. It is off until you switch it on.

Set it up once:

- On the computer, click the Page button, then Phone sync, or open Settings and click Phone sync. Switch on Sync with my phone. The window shows a connection code.
- On the phone, open Ward's TXT, tap Connect to my computer, type the code and tap Connect. Small letters are fine and the dashes come by themselves.

From then on:

- The phone gets your newest notes each time you open Ward's TXT on it. Only pages that changed are sent, so it is quick. While the app stays open it doesn't look again by itself; to update your notes then, tap ⋮, then Sync now. The ⋮ menu on the phone says this too, under the time of the last sync.
- The phone has to be on the same network (Wi-Fi) as the computer, and Ward's TXT has to be open on the computer. When it isn't, the phone shows your notes as they were at the last sync.
- Pages you rename or delete on the computer are renamed or deleted on the phone too. If the connection breaks off halfway, the phone keeps the notes it had.
- It goes one way, from the computer to the phone. The phone can't change your notes.
- Last sync in the Phone sync window says when a phone last got your notes, and the message line says so when it happens.

If the phone can't find the computer:

- If the computer has the ufw firewall, it keeps the phone out until you let it in once. Type this in a terminal on the computer: sudo ufw allow 27815. The Phone sync window shows this command too, behind Phone can't connect?, with a Copy button. Then tap Connect again.
- Check that both are on the same Wi-Fi. A guest network often keeps devices apart.
- On the phone, tap The computer is not found? on the Connect screen, and type the number behind This computer's address in the Phone sync window, such as 192.168.1.20.
- A VPN on the phone or the computer can be in the way. Switch it off to try.

Is it safe?

- Your notes go straight from the computer to the phone, encrypted, and never pass through the internet. Only a phone that has the connection code can get them. Trash, settings, backups and files you opened from other folders are not sent.
- New code: if you lose your phone, or someone else has seen the code, click New code. The old code then stops working, and you type the new one on your own phone. Notes that are already on the lost phone stay on it.
- Switch Sync with my phone off to stop it. The phone keeps the notes it has.

Without Wi-Fi: you can also copy the whole MyTXT folder from your home folder to the phone, for example into Documents. In the phone app, tap Choose the MyTXT folder, or ⋮, then Choose notes folder, and pick it. For newer notes, delete the old folder on the phone and copy it again; the app looks for changes each time you open it, and Read notes again in the ⋮ menu reads every page afresh. After you have connected to the computer, the copied folder is not used any more and you can delete it from the phone.

## Updates

- Settings, then Check for updates, looks for a newer version on GitHub (https://github.com/Triqstr/my-txt/releases).
- If one is found, click Install. It downloads the new .deb and a box asks for your password to install it. Close and reopen Ward's TXT to start using the new version.
- Get test versions: also offers test versions (like 0.4.1-beta.1) before they are finished. Leave it off unless you want to help try new features. Testers move on to the finished version automatically when it comes out.

## Where your files are

- Notes: ~/MyTXT (each page is a .txt file).
- Deleted pages, and texts you chose not to keep: ~/MyTXT/.trash (until you choose Page, then Empty trash)
- Backups: ~/MyTXT-backups, and the folder you chose for the extra copy
- Settings: ~/.config/my-txt/settings.conf
- Your dictionary words: ~/.config/my-txt/words.txt
- The connection code for your phone: ~/.config/my-txt/phone-code
- Uninstalling Ward's TXT (sudo apt remove my-txt) keeps your notes, backups and settings.

## Keys

- F1: this help
- Ctrl+O: open any .txt file
- Ctrl+I: import .txt files and Word documents as pages
- Ctrl+W: close the opened file you are editing (its tab goes away; the file stays on your computer)
- Ctrl+S: save now
- Ctrl+L: add a link to a sub-page at the cursor
- Ctrl+B: place a bookmark at the cursor
- Ctrl+K: link to a bookmark
- Ctrl+1 / Ctrl+2 / Ctrl+3: make the line a title, heading or small heading
- Ctrl+0: make the line normal text again
- Ctrl+> / Ctrl+<: make the highlighted text bigger or smaller
- Ctrl+M: show or hide the marks of titles, sizes and bookmarks
- F2: rename the page
- Ctrl+F: search all pages (Escape clears the search)
- Alt+Left: go back to the previous page
- Ctrl+Plus / Ctrl+Minus: all text bigger or smaller
- F11: full screen on or off
- Ctrl+,: Settings (Escape closes it)
- Ctrl+click / Ctrl+double-click: select from where you clicked (or from the left margin) to here
- Alt+click / Alt+double-click: select from here to where you clicked (or to the right margin)
