package io.github.triqstr.mytxt;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.content.res.TypedArray;
import android.net.Uri;
import android.os.Bundle;
import android.view.View;
import android.webkit.JavascriptInterface;
import android.webkit.ValueCallback;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * The window. The screens themselves are the web page in assets/ (index.html, app.js);
 * this class gives that page the notes, the folder picker and the Back button.
 */
public class MainActivity extends Activity {
    private static final String DONATE_URL = "https://ko-fi.com/futureflow";
    private static final int PICK_FOLDER = 1;

    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private WebView web;
    private boolean pageReady;
    /** The notes as last read, as JSON text; empty when no folder has been chosen. */
    private volatile String notes = "";

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        web = new WebView(this);
        web.getSettings().setJavaScriptEnabled(true);
        web.getSettings().setDomStorageEnabled(true);
        web.getSettings().setAllowFileAccess(false);
        web.getSettings().setAllowContentAccess(false);
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, String url) {
                return true; // the page never leads anywhere else
            }
        });
        web.addJavascriptInterface(new Bridge(), "Phone");
        setContentView(web);
        web.clearCache(true);
        // build.sh puts the pages in a folder named after the version.
        web.loadUrl("file:///android_asset/" + version() + "/index.html");
    }

    @Override
    protected void onStart() {
        super.onStart();
        // Notes may have been copied or synced to the phone since the last look.
        if (pageReady) {
            refresh(false);
        }
    }

    @Override
    protected void onDestroy() {
        worker.shutdown();
        web.destroy();
        super.onDestroy();
    }

    @Override
    public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        // The bar at the top gets its colors from the new light or dark theme.
        TypedArray a = obtainStyledAttributes(
                new int[] {android.R.attr.statusBarColor, android.R.attr.windowLightStatusBar});
        getWindow().setStatusBarColor(a.getColor(0, 0));
        getWindow().getDecorView().setSystemUiVisibility(
                a.getBoolean(1, false) ? View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR : 0);
        a.recycle();
        call("app.setDark(" + isDark() + ")");
    }

    @Override
    public void onBackPressed() {
        web.evaluateJavascript("app.back()", new ValueCallback<String>() {
            @Override
            public void onReceiveValue(String handled) {
                if (!"true".equals(handled)) {
                    moveTaskToBack(true);
                }
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request != PICK_FOLDER || result != RESULT_OK || data == null || data.getData() == null) {
            return;
        }
        final Uri folder = data.getData();
        try {
            getContentResolver().takePersistableUriPermission(folder, Intent.FLAG_GRANT_READ_URI_PERMISSION);
        } catch (SecurityException e) {
            call("app.loaded(false, true, " + JSONObject.quote("Android did not allow that folder.") + ")");
            return;
        }
        load(folder, true, true);
    }

    private String version() {
        try {
            return getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (PackageManager.NameNotFoundException e) {
            throw new IllegalStateException(e); // an app always finds itself
        }
    }

    private SharedPreferences settings() {
        return getSharedPreferences("viewer", MODE_PRIVATE);
    }

    private boolean isDark() {
        int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return night == Configuration.UI_MODE_NIGHT_YES;
    }

    private void refresh(boolean everything) {
        String folder = settings().getString("folder", null);
        if (folder != null) {
            load(Uri.parse(folder), everything, everything);
        }
    }

    /**
     * Reads the notes in the background, then tells the page.
     *
     * @param everything read every file again, even ones that look unchanged
     * @param asked      the user asked for this, so say how it went
     */
    private void load(final Uri folder, final boolean everything, final boolean asked) {
        if (asked) {
            call("app.reading()");
        }
        worker.execute(new Runnable() {
            @Override
            public void run() {
                String problem = "";
                boolean changed = false;
                try {
                    JSONObject previous = everything || notes.isEmpty() ? null : new JSONObject(notes);
                    PhoneFolder source = new PhoneFolder(getContentResolver(), folder);
                    String fresh = NoteStore.load(source, previous).toString();
                    changed = !fresh.equals(notes);
                    notes = fresh;
                    // The choice counts only once the folder has been read, so a wrong pick
                    // leaves the old notes in place.
                    settings().edit().putString("folder", folder.toString()).apply();
                    if (changed) {
                        writeCopy(fresh);
                    }
                } catch (IOException | JSONException e) {
                    problem = e.getMessage() == null ? "The notes could not be read." : e.getMessage();
                }
                call("app.loaded(" + changed + ", " + asked + ", " + JSONObject.quote(problem) + ")");
            }
        });
    }

    /** Runs a line of JavaScript in the page. Can be called from any thread. */
    private void call(final String script) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (!isDestroyed()) {
                    web.evaluateJavascript(script, null);
                }
            }
        });
    }

    /** The app's own copy of the notes, so they show at once when it starts. */
    private File copyFile() {
        return new File(getFilesDir(), "notes.json");
    }

    private void writeCopy(String json) throws IOException {
        File tmp = new File(getFilesDir(), "notes.tmp");
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(json.getBytes(StandardCharsets.UTF_8));
        }
        if (!tmp.renameTo(copyFile())) {
            throw new IOException("The phone's copy of the notes could not be saved.");
        }
    }

    private String readCopy() {
        File file = copyFile();
        byte[] bytes = new byte[(int) file.length()];
        try (DataInputStream in = new DataInputStream(new FileInputStream(file))) {
            in.readFully(bytes);
            String json = new String(bytes, StandardCharsets.UTF_8);
            new JSONObject(json); // throws if the copy is damaged
            return json;
        } catch (IOException | JSONException e) {
            return "";
        }
    }

    /** What the page can ask for, as window.Phone. These run on a background thread. */
    private final class Bridge {
        /** The page has started: show the saved copy, then look for changes. */
        @JavascriptInterface
        public void ready() {
            worker.execute(new Runnable() {
                @Override
                public void run() {
                    if (settings().contains("folder")) {
                        notes = readCopy();
                    }
                    call("app.start(" + isDark() + ")");
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            pageReady = true;
                            refresh(false);
                        }
                    });
                }
            });
        }

        @JavascriptInterface
        public String notes() {
            return notes;
        }

        @JavascriptInterface
        public void reload() {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    refresh(true);
                }
            });
        }

        @JavascriptInterface
        public void chooseFolder() {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
                    pick.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION
                            | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
                    open(pick, "This phone has no folder picker.");
                }
            });
        }

        @JavascriptInterface
        public void donate() {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    open(new Intent(Intent.ACTION_VIEW, Uri.parse(DONATE_URL)), "No web browser found. " + DONATE_URL);
                }
            });
        }

        private void open(Intent intent, String ifMissing) {
            try {
                if (Intent.ACTION_OPEN_DOCUMENT_TREE.equals(intent.getAction())) {
                    startActivityForResult(intent, PICK_FOLDER);
                } else {
                    startActivity(intent);
                }
            } catch (ActivityNotFoundException e) {
                call("app.say(" + JSONObject.quote(ifMissing) + ")");
            }
        }
    }
}
