package org.sheafpack.convert;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.OpenableColumns;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * Sheaf Converter's activity. The converter itself is Rust (NativeActivity,
 * android/src/lib.rs); this adds what needs Java: the system's file picker
 * (Storage Access Framework, part of AOSP: no Google services), "Open with"
 * and "Share" to the converter, sending a converted file to Barley, saving a
 * copy, and the space the system bars and the keyboard take.
 *
 * Whatever the user chooses is copied into files/inbox/NUMBER/ and reported
 * to the Rust side by a file files/inbox/.picked-TIME (written whole, then
 * renamed), which the Rust side reads and deletes (src/android.rs):
 *
 *   sources\nPATH\nPATH...    files or a folder to add
 *   reference\nROW\nPATH      a Bible to check row ROW's verse numbering against
 *   saved\nNAME               a copy saved where the user chose
 *   error\nMESSAGE
 *
 * Nothing copied here is trusted: the converter refuses what it can't read.
 */
public class MainActivity extends android.app.NativeActivity {
    private static final int PICK_FILES = 7201;
    private static final int PICK_FOLDER = 7202;
    private static final int PICK_REFERENCE = 7203;
    private static final int SAVE_COPY = 7204;
    private static final long MAX_BYTES = 4L << 30; // per file, as the converter's own limit for zips
    private static final int MAX_FILES = 20000;
    private static final int MAX_DEPTH = 8;
    static final String BARLEY = "io.github.barley_bible.barley";

    private TextInput input;

    /** Typed text for the Rust side (registered by src/android.rs). */
    private native void nativeTyped(String event);

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        input = new TextInput(this, ev -> {
            try {
                nativeTyped(ev);
            } catch (UnsatisfiedLinkError e) {
                // the Rust side isn't ready yet: nothing to type into
            }
        });
        addContentView(input, new android.view.ViewGroup.LayoutParams(1, 1));
        if (savedInstanceState == null) {
            // a new start: what earlier runs copied in or converted is no
            // longer listed anywhere, so it goes
            deleteTree(new File(getFilesDir(), "inbox"));
            deleteTree(new File(getFilesDir(), "converted"));
            receive(getIntent());
        }
    }

    /**
     * After a configuration change Android can't leave to the app, it
     * recreates the activity, and winit's Android backend never lets the
     * old one finish: the app would freeze. Start again instead (as Barley
     * does).
     */
    @Override
    protected void onDestroy() {
        if (isChangingConfigurations()) {
            startActivity(new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK));
            android.os.Process.killProcess(android.os.Process.myPid());
        }
        super.onDestroy();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        receive(intent);
    }

    // ---- called from Rust (src/android.rs) ----

    public void pickFiles() {
        runOnUiThread(() -> {
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            i.addCategory(Intent.CATEGORY_OPENABLE);
            i.setType("*/*");
            i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
            startActivityForResult(i, PICK_FILES);
        });
    }

    public void pickFolder() {
        runOnUiThread(() -> startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), PICK_FOLDER));
    }

    private int referenceRow = -1;

    public void pickReference(String row) {
        runOnUiThread(() -> {
            referenceRow = Integer.parseInt(row);
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            i.addCategory(Intent.CATEGORY_OPENABLE);
            i.setType("*/*");
            startActivityForResult(i, PICK_REFERENCE);
        });
    }

    /** Give a converted file to Barley. Returns "" or what went wrong. */
    public String sendToBarley(String path) {
        try {
            Uri uri = FilesProvider.uriFor(this, converted(path));
            Intent send = new Intent(Intent.ACTION_SEND);
            send.setType("application/octet-stream");
            send.putExtra(Intent.EXTRA_STREAM, uri);
            send.setClipData(ClipData.newRawUri("", uri));
            send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            send.setPackage(BARLEY);
            if (send.resolveActivity(getPackageManager()) == null) {
                return "Barley isn't installed on this device. Save a copy instead, and add it in Barley later.";
            }
            startActivity(send);
            return "";
        } catch (Exception e) {
            return String.valueOf(e.getMessage());
        }
    }

    private File saving;

    /** Let the user choose where to save a copy of a converted file. */
    public void saveCopy(String path) {
        File f;
        try {
            f = converted(path);
        } catch (IOException e) {
            report("error\n" + e.getMessage());
            return;
        }
        runOnUiThread(() -> {
            saving = f;
            Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT);
            i.addCategory(Intent.CATEGORY_OPENABLE);
            i.setType(f.getName().endsWith(".txt") ? "text/plain" : "application/octet-stream");
            i.putExtra(Intent.EXTRA_TITLE, f.getName());
            startActivityForResult(i, SAVE_COPY);
        });
    }

    private volatile String insetsDp = "";

    /**
     * The space the status bar, the navigation bar, display cutouts and the
     * keyboard take on each side, as "top right bottom left" in dp (egui's
     * points), or "" until the window knows. Measured on the UI thread; the
     * caller gets the last measurement.
     */
    public String insets() {
        runOnUiThread(() -> insetsDp = measureInsets());
        return insetsDp;
    }

    @SuppressWarnings("deprecation")
    private String measureInsets() {
        Window w = getWindow();
        if (w == null) return "";
        WindowInsets wi = w.getDecorView().getRootWindowInsets();
        if (wi == null) return "";
        int t, r, b, l;
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets i = wi.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            t = i.top; r = i.right; b = i.bottom; l = i.left;
        } else {
            t = wi.getSystemWindowInsetTop(); r = wi.getSystemWindowInsetRight(); b = wi.getSystemWindowInsetBottom(); l = wi.getSystemWindowInsetLeft();
            if (Build.VERSION.SDK_INT >= 28 && wi.getDisplayCutout() != null) {
                android.view.DisplayCutout c = wi.getDisplayCutout();
                t = Math.max(t, c.getSafeInsetTop()); r = Math.max(r, c.getSafeInsetRight());
                b = Math.max(b, c.getSafeInsetBottom()); l = Math.max(l, c.getSafeInsetLeft());
            }
        }
        float d = getResources().getDisplayMetrics().density;
        return Math.round(t / d) + " " + Math.round(r / d) + " " + Math.round(b / d) + " " + Math.round(l / d);
    }

    /** "dark" when the system is in dark mode. */
    public String nightMode() {
        int n = getResources().getConfiguration().uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK;
        return n == android.content.res.Configuration.UI_MODE_NIGHT_YES ? "dark" : "light";
    }

    /** Colour the system bars like the window, with icons that show on them. */
    @SuppressWarnings("deprecation")
    public void setBarsTheme(String theme) {
        boolean dark = theme.equals("dark");
        runOnUiThread(() -> {
            Window w = getWindow();
            if (w == null) return;
            w.addFlags(android.view.WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
            // egui's panel colours
            w.setStatusBarColor(dark ? 0xFF1B1B1B : 0xFFF8F8F8);
            w.setNavigationBarColor(dark ? 0xFF1B1B1B : 0xFFF8F8F8);
            if (Build.VERSION.SDK_INT >= 30) {
                WindowInsetsController c = w.getInsetsController();
                int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                if (c != null) c.setSystemBarsAppearance(dark ? 0 : mask, mask);
            } else {
                int f = w.getDecorView().getSystemUiVisibility();
                int light = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                w.getDecorView().setSystemUiVisibility(dark ? f & ~light : f | light);
            }
        });
    }

    /**
     * "on" when egui has a text field focused: the keyboard is shown (again,
     * if it was put away) and its text comes through [TextInput]; "off"
     * puts it away.
     */
    public void setTyping(String on) {
        runOnUiThread(() -> {
            android.view.inputmethod.InputMethodManager imm = (android.view.inputmethod.InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            if (on.equals("on")) {
                if (!input.hasFocus()) {
                    input.requestFocus();
                    input.reset();
                    imm.restartInput(input);
                }
                imm.showSoftInput(input, 0);
            } else if (input.hasFocus()) {
                imm.hideSoftInputFromWindow(input.getWindowToken(), 0);
                input.clearFocus();
            }
        });
    }

    /** Back with nothing left to close: leave, as apps do. */
    public void leave() {
        runOnUiThread(() -> moveTaskToBack(true));
    }

    // ---- results ----

    @Override
    @SuppressWarnings("deprecation")
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == SAVE_COPY) {
            File src = saving;
            saving = null;
            if (src == null || resultCode != Activity.RESULT_OK || data == null || data.getData() == null) return;
            Uri dest = data.getData();
            new Thread(() -> {
                try (InputStream in = new java.io.FileInputStream(src); OutputStream out = getContentResolver().openOutputStream(dest, "wt")) {
                    if (out == null) throw new IOException("can't write there");
                    pipe(in, out, Long.MAX_VALUE);
                    report("saved\n" + displayName(dest));
                } catch (Exception e) {
                    report("error\nThe copy wasn't saved: " + e.getMessage());
                }
            }).start();
            return;
        }
        if (resultCode != Activity.RESULT_OK || data == null) return;
        if (requestCode == PICK_FILES) {
            List<Uri> uris = chosen(data);
            inBackground(() -> "sources\n" + String.join("\n", copyFiles(uris)));
        } else if (requestCode == PICK_FOLDER && data.getData() != null) {
            Uri tree = data.getData();
            inBackground(() -> "sources\n" + copyTree(tree));
        } else if (requestCode == PICK_REFERENCE && data.getData() != null) {
            Uri u = data.getData();
            int row = referenceRow;
            inBackground(() -> {
                File dir = new File(getFilesDir(), "references");
                dir.mkdirs();
                File f = new File(dir, safe(displayName(u)));
                copy(u, f);
                return "reference\n" + row + "\n" + f.getAbsolutePath();
            });
        }
    }

    /** "Open with" and "Share" to the converter. */
    @SuppressWarnings("deprecation")
    private void receive(Intent intent) {
        if (intent == null || intent.getAction() == null) return;
        List<Uri> uris = new ArrayList<>();
        switch (intent.getAction()) {
            case Intent.ACTION_VIEW:
                if (intent.getData() != null) uris.add(intent.getData());
                break;
            case Intent.ACTION_SEND: {
                Uri u = intent.getParcelableExtra(Intent.EXTRA_STREAM);
                if (u != null) uris.add(u);
                break;
            }
            case Intent.ACTION_SEND_MULTIPLE: {
                ArrayList<Uri> us = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
                if (us != null) uris.addAll(us);
                break;
            }
            default:
        }
        if (!uris.isEmpty()) inBackground(() -> "sources\n" + String.join("\n", copyFiles(uris)));
    }

    private interface Work {
        String run() throws Exception;
    }

    private void inBackground(Work w) {
        new Thread(() -> {
            try {
                report(w.run());
            } catch (Exception e) {
                report("error\n" + e.getMessage());
            }
        }).start();
    }

    private File inbox() {
        File d = new File(getFilesDir(), "inbox");
        d.mkdirs();
        return d;
    }

    private void report(String msg) {
        try {
            File tmp = File.createTempFile(".report", ".tmp", inbox());
            try (FileOutputStream o = new FileOutputStream(tmp)) {
                o.write(msg.getBytes(java.nio.charset.StandardCharsets.UTF_8));
            }
            if (!tmp.renameTo(new File(inbox(), ".picked-" + System.nanoTime()))) tmp.delete();
        } catch (IOException ignored) {
        }
    }

    /** A converted file of ours, by its path. */
    private File converted(String path) throws IOException {
        File f = new File(path).getCanonicalFile();
        File dir = new File(getFilesDir(), "converted").getCanonicalFile();
        if (!f.getPath().startsWith(dir.getPath() + File.separator) || !f.isFile()) throw new IOException("not one of the converter's files");
        return f;
    }

    private List<Uri> chosen(Intent data) {
        List<Uri> uris = new ArrayList<>();
        ClipData c = data.getClipData();
        if (c != null) for (int k = 0; k < c.getItemCount(); k++) uris.add(c.getItemAt(k).getUri());
        if (uris.isEmpty() && data.getData() != null) uris.add(data.getData());
        return uris;
    }

    /** A file name with no path separators or leading dots. */
    private static String safe(String name) {
        String n = name.replaceAll("[^\\p{L}\\p{N}._ ()\\-]", "_").replaceAll("^\\.+", "");
        if (n.length() > 120) n = n.substring(0, 120);
        return n.isEmpty() ? "file" : n;
    }

    private File newDir() throws IOException {
        File d = new File(inbox(), String.valueOf(System.nanoTime()));
        if (!d.mkdirs()) throw new IOException("can't create " + d);
        return d;
    }

    private String displayName(Uri uri) {
        try (Cursor c = getContentResolver().query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) return c.getString(0);
        } catch (Exception ignored) {
        }
        String s = uri.getLastPathSegment();
        return s == null ? "file" : s;
    }

    private static void pipe(InputStream in, OutputStream out, long max) throws IOException {
        byte[] buf = new byte[1 << 16];
        long total = 0;
        int n;
        while ((n = in.read(buf)) >= 0) {
            total += n;
            if (total > max) throw new IOException("a file is larger than 4 GB");
            out.write(buf, 0, n);
        }
    }

    private void copy(Uri uri, File dest) throws IOException {
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) throw new IOException("can't open " + uri);
            try (OutputStream out = new FileOutputStream(dest)) {
                pipe(in, out, MAX_BYTES);
            } catch (IOException e) {
                dest.delete();
                throw e;
            }
        }
    }

    private List<String> copyFiles(List<Uri> uris) throws IOException {
        File dir = newDir();
        List<String> paths = new ArrayList<>();
        for (Uri u : uris) {
            String name = safe(displayName(u));
            File f = new File(dir, name);
            for (int k = 2; f.exists(); k++) f = new File(dir, k + "-" + name);
            copy(u, f);
            paths.add(f.getAbsolutePath());
        }
        return paths;
    }

    private String copyTree(Uri tree) throws IOException {
        String rootId = DocumentsContract.getTreeDocumentId(tree);
        String name;
        try {
            name = displayName(DocumentsContract.buildDocumentUriUsingTree(tree, rootId));
        } catch (Exception e) {
            name = "folder";
        }
        File dest = new File(newDir(), safe(name));
        dest.mkdirs();
        int[] count = {0};
        copyChildren(tree, rootId, dest, 0, count);
        if (count[0] == 0) throw new IOException(name + " is empty");
        return dest.getAbsolutePath();
    }

    private void copyChildren(Uri tree, String docId, File dest, int depth, int[] count) throws IOException {
        Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, docId);
        String[] cols = {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE};
        try (Cursor c = getContentResolver().query(children, cols, null, null, null)) {
            if (c == null) return;
            while (c.moveToNext()) {
                String id = c.getString(0), name = c.getString(1);
                if (id == null || name == null) continue;
                if (++count[0] > MAX_FILES) throw new IOException("the folder holds more than " + MAX_FILES + " files");
                File f = new File(dest, safe(name));
                if (Document.MIME_TYPE_DIR.equals(c.getString(2))) {
                    if (depth < MAX_DEPTH) {
                        f.mkdirs();
                        copyChildren(tree, id, f, depth + 1, count);
                    }
                } else {
                    copy(DocumentsContract.buildDocumentUriUsingTree(tree, id), f);
                }
            }
        }
    }

    private static void deleteTree(File f) {
        File[] kids = f.listFiles();
        if (kids != null) for (File k : kids) deleteTree(k);
        f.delete();
    }
}
