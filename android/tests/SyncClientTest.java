package io.github.triqstr.mytxt;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;

import org.json.JSONArray;
import org.json.JSONObject;

/** The phone's side of phone sync, against the Linux app's own code. Run by android/test.sh. */
public final class SyncClientTest {
    private static final String CODE = "7K3M-Q2XD-9TPA-V4HC";
    private static final String HERE = "127.0.0.1";

    private static void check(String what, Object expected, Object got) {
        if (!expected.equals(got)) {
            throw new AssertionError(what + "\n  expected: " + expected + "\n  got:      " + got);
        }
        System.out.println("ok - " + what);
    }

    private static void write(File root, String name, String text) throws IOException {
        File f = new File(root, name);
        f.getParentFile().mkdirs();
        Files.write(f.toPath(), text.getBytes(StandardCharsets.UTF_8));
    }

    private static String pages(JSONObject notes) throws Exception {
        List<String> out = new ArrayList<>();
        JSONArray list = notes.getJSONArray("pages");
        for (int i = 0; i < list.length(); i++) {
            JSONObject p = list.getJSONObject(i);
            out.add(p.getString("id") + "=" + p.optString("text", "?"));
        }
        return out.toString();
    }

    /** Syncs once. `read` gets the names of the pages that were sent. */
    private static JSONObject sync(JSONObject before, final List<String> read) throws Exception {
        try (final SyncClient computer = SyncClient.connect(CODE, "", HERE)) {
            NoteStore.Source watched = new NoteStore.Source() {
                @Override
                public String root() {
                    return computer.root();
                }

                @Override
                public List<NoteStore.Entry> list(String folder) {
                    return computer.list(folder);
                }

                @Override
                public byte[] read(String path) throws IOException {
                    read.add(path);
                    return computer.read(path);
                }
            };
            JSONObject notes = NoteStore.load(watched, before);
            computer.done();
            return new JSONObject(notes.toString());
        }
    }

    private static String refused(String code, String typed) throws Exception {
        try (SyncClient computer = SyncClient.connect(code, typed, typed.isEmpty() ? HERE : "")) {
            throw new AssertionError("should have been refused");
        } catch (NoteStore.Gone e) {
            return e.getClass().getSimpleName();
        }
    }

    public static void main(String[] args) throws Exception {
        final File root = new File(args[0]);
        SyncClient.port = 27816;

        check("typing slips in the code don't matter", "01123456789ABCDE", SyncClient.cleanCode(" oIl2 3456-789a bcde "));
        check("half a code is not a code", true, SyncClient.cleanCode("7K3M-Q2XD") == null);
        StringBuilder key = new StringBuilder();
        for (byte b : SyncClient.hash("7K3MQ2XD9TPAV4HC".getBytes("US-ASCII"), "My TXT phone sync 1".getBytes("US-ASCII"))) {
            key.append(String.format("%02x", b));
        }
        check("the key is the one the computer makes",
                "7122c41b2ddc4d1553bbb35de2e824eedccec54ac8e86760183128ef56285c52", key.toString());
        for (String bad : new String[] {"8.8.8.8", "example.com", "192.168.1", "192.168.1.256", "172.32.0.1"}) {
            check("not an address at home: " + bad, "Lost", refused(CODE, bad));
        }

        for (int i = 0; !new File(root, ".ready").exists(); i++) {
            if (i > 3000) {
                throw new AssertionError("the computer's side did not start");
            }
            Thread.sleep(100);
        }
        try {
            write(root, "Home.txt", "Hello [[Soups]] é😀");
            write(root, "Recipes/Soups/Tomato.txt", "soup");
            write(root, "Recipes/Bread.txt", "bread");
            write(root, "Empty.txt", "");
            write(root, ".trash/Old.txt", "old");
            List<String> read = new ArrayList<>();
            JSONObject notes = sync(null, read);
            check("the phone gets all pages",
                    "[Empty=, Home=Hello [[Soups]] é😀, Recipes=, Recipes/Bread=bread, Recipes/Soups=, Recipes/Soups/Tomato=soup]", pages(notes));

            read.clear();
            sync(notes, read);
            check("nothing is sent again when nothing changed", "[]", read.toString());

            // On the computer: one page renamed, a folder of pages deleted, one page changed.
            Thread.sleep(20);
            new File(root, "Recipes/Bread.txt").renameTo(new File(root, "Recipes/Rolls.txt"));
            new File(root, "Recipes/Soups/Tomato.txt").delete();
            new File(root, "Recipes/Soups").delete();
            write(root, "Home.txt", "Changed");
            read.clear();
            notes = sync(notes, read);
            read.sort(null);
            check("renamed and deleted pages are gone, changed ones are new",
                    "[Empty=, Home=Changed, Recipes=, Recipes/Rolls=bread]", pages(notes));
            check("only those are sent", "[Home.txt, Recipes/Rolls.txt]", read.toString());

            check("with a wrong code the search says so", "WrongCode", refused("7K3M-Q2XD-9TPA-V4HD", ""));
            check("with a wrong code and an address too", "WrongCode", refused("7K3M-Q2XD-9TPA-V4HD", HERE));

            // The connection breaks after the list was read: no half set of notes may come out.
            final SyncClient broken = SyncClient.connect(CODE, HERE, "");
            broken.close();
            try {
                NoteStore.load(broken, null);
                throw new AssertionError("a broken connection should stop the sync");
            } catch (NoteStore.Gone e) {
                System.out.println("ok - a broken connection gives no half set of notes");
            }
        } finally {
            write(root, ".stop", "");
        }
        Thread.sleep(1000); // the computer's side looks for .stop ten times a second
        check("a computer that is off is not found", "Lost", refused(CODE, HERE));
        System.out.println("SyncClient: all checks passed");
    }
}
