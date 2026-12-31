package io.github.triqstr.mytxt;

import java.io.Closeable;
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.OutputStream;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.InterfaceAddress;
import java.net.NetworkInterface;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

import javax.crypto.Cipher;
import javax.crypto.Mac;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Reads the notes straight from Ward's TXT on the computer, over your own network.
 * sync.rs in the Linux app is the other side and describes what goes over the network;
 * change both together.
 *
 * It only talks to addresses in a home network, never to one on the internet.
 */
final class SyncClient implements NoteStore.Source, Closeable {
    /** The same number as in sync.rs. Only the tests use another one. */
    static int port = 27815;

    private static final byte[] FIND = ascii("MYTXT-FIND-1\n");
    private static final byte[] HERE = ascii("MYTXT-HERE-1\n");
    private static final byte[] HELLO = ascii("MYTXT-SYNC-1\n");
    private static final String LETTERS = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    private static final int CODE_LENGTH = 16;
    private static final int LONGEST = 64 * 1024 * 1024;
    private static final int CONNECT_MS = 4000;
    private static final int ANSWER_MS = 15000;

    private static final String NOT_FOUND = "Your computer was not found. Check that Ward's TXT is open on it with "
            + "Phone sync switched on, and that this phone is on the same Wi-Fi.";
    private static final String WRONG_CODE = "The code is not the one your computer shows now. In Ward's TXT on the "
            + "computer, look in Page, then Phone sync, and connect again with that code.";
    private static final String CUT_OFF = "The connection with your computer was lost. Your notes on this phone are as they were.";

    /** The connection is gone, so the rest of the notes can't be read either. */
    static final class Lost extends NoteStore.Gone {
        Lost(String message) {
            super(message);
        }
    }

    /** The computer has another code now, so the user has to type that one. */
    static final class WrongCode extends NoteStore.Gone {
        WrongCode() {
            super(WRONG_CODE);
        }
    }

    private final InetAddress address;
    private final Socket socket;
    private final DataInputStream in;
    private final OutputStream out;
    private final byte[] sendKey;
    private final byte[] receiveKey;
    private long sent;
    private long received;
    private int pagesRead;
    private String computer = "";
    private final Map<String, List<NoteStore.Entry>> folders = new HashMap<>();

    // ---- Connecting ----

    /** The code without dashes, spaces and typing slips, or null if it can't be one. */
    static String cleanCode(String typed) {
        StringBuilder clean = new StringBuilder();
        for (char c : typed.toUpperCase(java.util.Locale.ROOT).toCharArray()) {
            c = c == 'O' ? '0' : c == 'I' || c == 'L' ? '1' : c;
            if (LETTERS.indexOf(c) >= 0) {
                clean.append(c);
            } else if (c >= 'A' && c <= 'Z') {
                return null;
            }
        }
        return clean.length() == CODE_LENGTH ? clean.toString() : null;
    }

    /**
     * Finds the computer that has this code and connects to it.
     *
     * @param typed the address the user typed, or "" to look for the computer
     * @param last  where the computer was the last time, or ""
     */
    static SyncClient connect(String code, String typed, String last) throws IOException {
        String clean = cleanCode(code);
        if (clean == null) {
            throw new Lost("The code has " + CODE_LENGTH + " letters and digits. Look in Ward's TXT on the computer: Page, then Phone sync.");
        }
        // The old name stays here: it has to be the same as in sync.rs on the computer.
        byte[] key = hash(ascii(clean), ascii("My TXT phone sync 1"));
        if (!typed.trim().isEmpty()) {
            return new SyncClient(nearby(typed), key);
        }
        InetAddress before = last.isEmpty() ? null : nearby(last);
        InetAddress found = find(key, before);
        if (found == null && before == null) {
            throw new Lost(NOT_FOUND);
        }
        // A firewall can stop the search but not the connection, so the last place is tried anyway.
        return new SyncClient(found != null ? found : before, key);
    }

    /** Reads an address such as 192.168.1.20. Anything that isn't in a home network is refused. */
    static InetAddress nearby(String text) throws IOException {
        String[] parts = text.trim().split("\\.", -1);
        byte[] ip = new byte[4];
        boolean good = parts.length == 4;
        for (int i = 0; good && i < 4; i++) {
            good = parts[i].matches("[0-9]{1,3}") && Integer.parseInt(parts[i]) < 256;
            ip[i] = good ? (byte) Integer.parseInt(parts[i]) : 0;
        }
        if (!good) {
            throw new Lost("That is not an address. It looks like 192.168.1.20, and the Phone sync window on the computer shows it.");
        }
        InetAddress address = InetAddress.getByAddress(ip);
        if (!isNearby(address)) {
            throw new Lost("That address is not in your own network.");
        }
        return address;
    }

    private static boolean isNearby(InetAddress address) {
        byte[] ip = address.getAddress();
        return ip.length == 4 && (address.isSiteLocalAddress() || address.isLoopbackAddress()
                || address.isLinkLocalAddress() || (ip[0] == 100 && (ip[1] & 0xC0) == 64));
    }

    /** Calls out on the network. Gives the computer that proves it has the code, or null. */
    private static InetAddress find(byte[] key, InetAddress before) throws IOException {
        byte[] number = random();
        byte[] question = join(FIND, number);
        byte[] proof = join(HERE, hash(key, ascii("find"), number));
        boolean otherCode = false;
        try (DatagramSocket socket = new DatagramSocket()) {
            socket.setBroadcast(true);
            for (int round = 0; round < 3; round++) {
                for (InetAddress to : everyone(before)) {
                    try {
                        socket.send(new DatagramPacket(question, question.length, to, port));
                    } catch (IOException e) {
                        // This network can't be reached just now; another one may.
                    }
                }
                long until = System.nanoTime() + 700_000_000L;
                long left;
                while ((left = (until - System.nanoTime()) / 1_000_000L) > 0) {
                    DatagramPacket answer = new DatagramPacket(new byte[100], 100);
                    socket.setSoTimeout((int) left);
                    try {
                        socket.receive(answer);
                    } catch (SocketTimeoutException e) {
                        break;
                    }
                    byte[] got = Arrays.copyOf(answer.getData(), answer.getLength());
                    if (MessageDigest.isEqual(got, proof) && isNearby(answer.getAddress())) {
                        return answer.getAddress();
                    }
                    otherCode |= got.length == proof.length && Arrays.equals(Arrays.copyOf(got, HERE.length), HERE);
                }
            }
        }
        if (otherCode) {
            throw new WrongCode();
        }
        return null;
    }

    private static Set<InetAddress> everyone(InetAddress before) throws IOException {
        Set<InetAddress> all = new LinkedHashSet<>();
        if (before != null) {
            all.add(before);
        }
        all.add(InetAddress.getByAddress(new byte[] {-1, -1, -1, -1}));
        for (NetworkInterface network : Collections.list(NetworkInterface.getNetworkInterfaces())) {
            for (InterfaceAddress a : network.getInterfaceAddresses()) {
                if (a.getBroadcast() != null && isNearby(a.getAddress())) {
                    all.add(a.getBroadcast());
                }
            }
        }
        return all;
    }

    private SyncClient(InetAddress address, byte[] key) throws IOException {
        this.address = address;
        socket = new Socket();
        boolean ready = false;
        try {
            try {
                socket.connect(new InetSocketAddress(address, port), CONNECT_MS);
            } catch (IOException e) {
                throw new Lost(NOT_FOUND);
            }
            socket.setSoTimeout(ANSWER_MS);
            socket.setTcpNoDelay(true);
            in = new DataInputStream(socket.getInputStream());
            out = socket.getOutputStream();
            byte[] own = random();
            byte[] hello = new byte[HELLO.length + own.length];
            try {
                out.write(join(HELLO, own));
                in.readFully(hello);
            } catch (IOException e) {
                throw new Lost(CUT_OFF);
            }
            if (!Arrays.equals(Arrays.copyOf(hello, HELLO.length), HELLO)) {
                throw new Lost("Something other than Ward's TXT answered at that address.");
            }
            byte[] theirs = Arrays.copyOfRange(hello, HELLO.length, hello.length);
            sendKey = hash(key, ascii("to computer"), own, theirs);
            receiveKey = hash(key, ascii("to phone"), own, theirs);
            list();
            ready = true;
        } finally {
            if (!ready) {
                close();
            }
        }
    }

    // ---- The notes ----

    /** Asks for the list of all pages, and sorts it by folder. */
    private void list() throws IOException {
        try {
            JSONObject all = new JSONObject(new String(ask(new JSONObject().put("want", "list")), StandardCharsets.UTF_8));
            computer = all.optString("computer");
            JSONArray entries = all.getJSONArray("entries");
            for (int i = 0; i < entries.length(); i++) {
                JSONObject e = entries.getJSONObject(i);
                String path = e.getString("path");
                int slash = path.lastIndexOf('/');
                String folder = slash < 0 ? "" : path.substring(0, slash);
                if (!folders.containsKey(folder)) {
                    folders.put(folder, new ArrayList<NoteStore.Entry>());
                }
                folders.get(folder).add(new NoteStore.Entry(path, path.substring(slash + 1),
                        e.optBoolean("folder"), e.optLong("modified"), e.optLong("size")));
            }
        } catch (JSONException e) {
            throw new Lost("Ward's TXT on the computer gave an answer this app doesn't understand. Update both.");
        }
    }

    @Override
    public String root() {
        return "";
    }

    @Override
    public List<NoteStore.Entry> list(String folder) {
        List<NoteStore.Entry> entries = folders.get(folder);
        return entries == null ? Collections.<NoteStore.Entry>emptyList() : entries;
    }

    @Override
    public byte[] read(String path) throws IOException {
        byte[] page;
        try {
            page = ask(new JSONObject().put("want", "page").put("path", path));
        } catch (JSONException e) {
            throw new IOException(e);
        }
        pagesRead++;
        return page;
    }

    /** Tells the computer that the notes are safely on the phone. */
    void done() {
        try {
            ask(new JSONObject().put("want", "done").put("read", pagesRead));
        } catch (IOException | JSONException e) {
            // The notes are here; it only means that the computer doesn't say so.
        }
    }

    String address() {
        return address.getHostAddress();
    }

    String computer() {
        return computer;
    }

    @Override
    public void close() {
        try {
            socket.close();
        } catch (IOException e) {
            // Closed is closed.
        }
    }

    // ---- Encrypted messages ----

    private byte[] ask(JSONObject question) throws IOException {
        byte[] answer;
        try {
            byte[] locked = crypt(Cipher.ENCRYPT_MODE, sendKey, sent++, question.toString().getBytes(StandardCharsets.UTF_8));
            out.write(join(ByteBuffer.allocate(4).putInt(locked.length).array(), locked));
            int length = in.readInt();
            if (length == -1) {
                throw new WrongCode();
            }
            if (length < 0 || length > LONGEST) {
                throw new Lost(CUT_OFF);
            }
            byte[] got = new byte[length];
            in.readFully(got);
            answer = crypt(Cipher.DECRYPT_MODE, receiveKey, received++, got);
            if (answer.length == 0) {
                throw new EOFException();
            }
        } catch (NoteStore.Gone e) {
            throw e;
        } catch (IOException | GeneralSecurityException e) {
            throw new Lost(CUT_OFF);
        }
        byte[] rest = Arrays.copyOfRange(answer, 1, answer.length);
        if (answer[0] != 0) {
            throw new IOException(new String(rest, StandardCharsets.UTF_8));
        }
        return rest;
    }

    private static byte[] crypt(int mode, byte[] key, long count, byte[] message) throws GeneralSecurityException {
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        byte[] nonce = ByteBuffer.allocate(12).putInt(0).putLong(count).array();
        cipher.init(mode, new SecretKeySpec(key, "AES"), new GCMParameterSpec(128, nonce));
        return cipher.doFinal(message);
    }

    static byte[] hash(byte[] key, byte[]... parts) {
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(key, "HmacSHA256"));
            for (byte[] part : parts) {
                mac.update(part);
            }
            return mac.doFinal();
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException(e); // every Android has it
        }
    }

    private static byte[] random() {
        byte[] bytes = new byte[16];
        new SecureRandom().nextBytes(bytes);
        return bytes;
    }

    private static byte[] join(byte[] a, byte[] b) {
        byte[] both = Arrays.copyOf(a, a.length + b.length);
        System.arraycopy(b, 0, both, a.length, b.length);
        return both;
    }

    private static byte[] ascii(String text) {
        return text.getBytes(StandardCharsets.US_ASCII);
    }
}
