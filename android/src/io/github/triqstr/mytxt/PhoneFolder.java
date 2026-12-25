package io.github.triqstr.mytxt;

import android.content.ContentResolver;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;

/** The notes folder the user picked on the phone, read through Android's file picker. */
final class PhoneFolder implements NoteStore.Source {
    private final ContentResolver resolver;
    private final Uri tree;

    PhoneFolder(ContentResolver resolver, Uri tree) {
        this.resolver = resolver;
        this.tree = tree;
    }

    @Override
    public String root() {
        return DocumentsContract.getTreeDocumentId(tree);
    }

    @Override
    public List<NoteStore.Entry> list(String folder) throws IOException {
        Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, folder);
        String[] columns = {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME,
                Document.COLUMN_MIME_TYPE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_SIZE};
        List<NoteStore.Entry> out = new ArrayList<>();
        try (Cursor c = resolver.query(children, columns, null, null, null)) {
            if (c == null) {
                throw new IOException("The notes folder could not be read.");
            }
            while (c.moveToNext()) {
                String name = c.getString(1);
                if (name != null) {
                    out.add(new NoteStore.Entry(c.getString(0), name,
                            Document.MIME_TYPE_DIR.equals(c.getString(2)), c.getLong(3), c.getLong(4)));
                }
            }
        } catch (RuntimeException e) {
            // Folder deleted or renamed, SD card taken out, or access taken back.
            throw new IOException("The notes folder could not be read. If it was moved, choose it again.", e);
        }
        return out;
    }

    @Override
    public byte[] read(String file) throws IOException {
        Uri uri = DocumentsContract.buildDocumentUriUsingTree(tree, file);
        try (InputStream in = resolver.openInputStream(uri)) {
            if (in == null) {
                throw new IOException("This page could not be read.");
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[16384];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        } catch (RuntimeException e) {
            throw new IOException("This page could not be read.", e);
        }
    }
}
