package io.github.triqstr.mytxt;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.TreeMap;

import org.json.JSONArray;
import org.json.JSONObject;

/** Reads a real notes folder on this computer with the phone's code. Run by android/test.sh. */
public final class NoteStoreTest {
    private static final class Disk implements NoteStore.Source {
        final File root;
        final List<String> read = new ArrayList<>();

        Disk(File root) {
            this.root = root;
        }

        @Override
        public String root() {
            return root.getPath();
        }

        @Override
        public List<NoteStore.Entry> list(String folder) throws IOException {
            File[] files = new File(folder).listFiles();
            if (files == null) {
                throw new IOException("gone");
            }
            List<NoteStore.Entry> out = new ArrayList<>();
            for (File f : files) {
                out.add(new NoteStore.Entry(f.getPath(), f.getName(), f.isDirectory(), f.lastModified(), f.length()));
            }
            return out;
        }

        @Override
        public byte[] read(String file) throws IOException {
            read.add(new File(file).getName());
            return Files.readAllBytes(new File(file).toPath());
        }
    }

    private static void write(File root, String name, byte[] bytes) throws IOException {
        File f = new File(root, name);
        f.getParentFile().mkdirs();
        Files.write(f.toPath(), bytes);
    }

    private static TreeMap<String, JSONObject> pages(JSONObject notes) throws Exception {
        TreeMap<String, JSONObject> out = new TreeMap<>();
        JSONArray list = notes.getJSONArray("pages");
        for (int i = 0; i < list.length(); i++) {
            out.put(list.getJSONObject(i).getString("id"), list.getJSONObject(i));
        }
        return out;
    }

    private static void check(String what, Object expected, Object got) {
        if (!expected.equals(got)) {
            throw new AssertionError(what + "\n  expected: " + expected + "\n  got:      " + got);
        }
        System.out.println("ok - " + what);
    }

    public static void main(String[] args) throws Exception {
        File top = Files.createTempDirectory("mytxt").toFile();
        File root = new File(top, "MyTXT");
        write(root, "Home.txt", "Hello [[Recipes]] é😀".getBytes(StandardCharsets.UTF_8));
        write(root, "Recipes.txt", "Café".getBytes(StandardCharsets.ISO_8859_1));
        write(root, "Recipes/Soups/Tomato.txt", "\uFEFFsoup".getBytes(StandardCharsets.UTF_8));
        write(root, "Broken.txt", new byte[] {'a', 0, 'b'});
        write(root, ".trash/Old.txt", new byte[] {'x'});
        write(root, "photo.jpg", new byte[] {1});

        Disk disk = new Disk(root);
        JSONObject first = NoteStore.load(disk, null);
        TreeMap<String, JSONObject> p = pages(first);
        check("pages, sub-pages and folders are listed; hidden and other files are not",
                Arrays.asList("Broken", "Home", "Recipes", "Recipes/Soups", "Recipes/Soups/Tomato"), new ArrayList<>(p.keySet()));
        check("UTF-8 text", "Hello [[Recipes]] é😀", p.get("Home").getString("text"));
        check("Latin-1 text keeps its accents", "Café", p.get("Recipes").getString("text"));
        check("a byte order mark is taken off", "soup", p.get("Recipes/Soups/Tomato").getString("text"));
        check("a file that is not text says so", "This is not a plain text file.", p.get("Broken").getString("problem"));

        write(root, "Home.txt", "Changed".getBytes(StandardCharsets.UTF_8));
        new File(root, "Home.txt").setLastModified(1000000);
        disk.read.clear();
        JSONObject second = NoteStore.load(disk, new JSONObject(first.toString()));
        disk.read.sort(null);
        check("only changed pages are read again", Arrays.asList("Broken.txt", "Home.txt"), disk.read);
        check("the changed text is there", "Changed", pages(second).get("Home").getString("text"));
        new File(root, "Home.txt").delete();
        check("a deleted page goes away", false, pages(NoteStore.load(disk, second)).containsKey("Home"));

        check("choosing the folder above MyTXT works too",
                true, pages(NoteStore.load(new Disk(top), null)).containsKey("Recipes/Soups/Tomato"));
        File empty = Files.createTempDirectory("empty").toFile();
        try {
            NoteStore.load(new Disk(empty), null);
            throw new AssertionError("an empty folder should be refused");
        } catch (NoteStore.NoPages e) {
            System.out.println("ok - a folder without pages is refused");
        }
        System.out.println("NoteStore: all checks passed");
    }
}
