package io.github.triqstr.mytxt;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Reads the notes, from a folder on the phone or from the computer, into one JSON text, the way the Linux app lists its pages:
 * every .txt file is a page, and the folder with the same name holds its sub-pages.
 * It only reads. Nothing here can change a note.
 */
final class NoteStore {
    /** A file or folder inside the notes folder. */
    static final class Entry {
        final String key;
        final String name;
        final boolean folder;
        final long modified;
        final long size;

        Entry(String key, String name, boolean folder, long modified, long size) {
            this.key = key;
            this.name = name;
            this.folder = folder;
            this.modified = modified;
            this.size = size;
        }
    }

    /** Where the notes are. The phone and the tests each have their own. */
    interface Source {
        /** The key of the notes folder itself. */
        String root();

        List<Entry> list(String folderKey) throws IOException;

        byte[] read(String fileKey) throws IOException;
    }

    /** Nothing more can be read, so what was read so far must not take the place of the notes. */
    static class Gone extends IOException {
        Gone(String message) {
            super(message);
        }
    }

    /** The folder holds no .txt files. */
    static final class NoPages extends IOException {
        NoPages() {
            super("There are no .txt pages in that folder. Choose the MyTXT folder you copied to the phone.");
        }
    }

    private static final int MAX_DEPTH = 50;
    private static final long MAX_SIZE = 10L * 1024 * 1024;

    private final Source source;
    private final Map<String, JSONObject> known = new HashMap<>();
    private final Map<String, JSONObject> pages = new TreeMap<>();
    private int files;

    /** @param previous what the last load gave, so unchanged files aren't read again; or null */
    private NoteStore(Source source, JSONObject previous) throws JSONException {
        this.source = source;
        JSONArray old = previous == null ? new JSONArray() : previous.getJSONArray("pages");
        for (int i = 0; i < old.length(); i++) {
            known.put(old.getJSONObject(i).getString("id"), old.getJSONObject(i));
        }
    }

    static JSONObject load(Source source, JSONObject previous) throws IOException, JSONException {
        NoteStore store = new NoteStore(source, previous);
        store.walk(store.notesFolder(), "", 0);
        if (store.files == 0) {
            throw new NoPages();
        }
        return new JSONObject().put("pages", new JSONArray(store.pages.values()));
    }

    /** The chosen folder, or the MyTXT folder in it if the folder above was chosen by mistake. */
    private String notesFolder() throws IOException {
        String inner = null;
        for (Entry e : source.list(source.root())) {
            if (!e.folder && pageName(e) != null) {
                return source.root();
            }
            if (e.folder && e.name.equals("MyTXT")) {
                inner = e.key;
            }
        }
        return inner != null ? inner : source.root();
    }

    /** The page an entry stands for, or null if it isn't one. Names with a dot in front are hidden. */
    private static String pageName(Entry e) {
        if (e.name.startsWith(".")) {
            return null;
        }
        if (e.folder) {
            return e.name;
        }
        return e.name.endsWith(".txt") ? e.name.substring(0, e.name.length() - 4) : null;
    }

    private void walk(String folder, String prefix, int depth) throws IOException, JSONException {
        if (depth > MAX_DEPTH) {
            return;
        }
        for (Entry e : source.list(folder)) {
            String name = pageName(e);
            if (name == null) {
                continue;
            }
            String id = prefix + name;
            if (e.folder) {
                // A folder without its own .txt file is a page too, with no text.
                if (!pages.containsKey(id)) {
                    pages.put(id, new JSONObject().put("id", id).put("text", ""));
                }
                walk(e.key, id + "/", depth + 1);
            } else {
                files++;
                pages.put(id, page(id, e));
            }
        }
    }

    private JSONObject page(String id, Entry e) throws IOException, JSONException {
        JSONObject old = known.get(id);
        if (old != null && e.modified > 0 && old.has("text")
                && old.optLong("modified", -1) == e.modified && old.optLong("size", -1) == e.size) {
            return old;
        }
        JSONObject page = new JSONObject().put("id", id);
        try {
            if (e.size > MAX_SIZE) {
                throw new IOException("This file is too big to show on the phone.");
            }
            page.put("text", decode(source.read(e.key))).put("modified", e.modified).put("size", e.size);
        } catch (Gone ex) {
            throw ex;
        } catch (IOException ex) {
            // One bad file must not hide all the other pages.
            page.put("problem", ex.getMessage() == null ? "This page could not be read." : ex.getMessage());
        }
        return page;
    }

    /** Turns the bytes of a file into text, with the same rules as textfile.rs in the Linux app. */
    static String decode(byte[] bytes) throws IOException {
        for (byte b : bytes) {
            if (b == 0) {
                throw new IOException("This is not a plain text file.");
            }
        }
        try {
            String text = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString();
            return text.startsWith("\uFEFF") ? text.substring(1) : text;
        } catch (CharacterCodingException e) {
            return new String(bytes, StandardCharsets.ISO_8859_1);
        }
    }
}
