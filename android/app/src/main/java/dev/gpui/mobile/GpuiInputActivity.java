package dev.gpui.mobile;

import android.Manifest;
import android.app.NativeActivity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Matrix;
import android.net.Uri;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.DocumentsContract;
import android.provider.Settings;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.TextWatcher;
import android.view.KeyEvent;
import android.view.ViewGroup;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.CursorAnchorInfo;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputConnectionWrapper;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;

import java.io.File;
import java.util.concurrent.CountDownLatch;

/** NativeActivity with a UI-thread InputConnection for multistage IMEs. */
public class GpuiInputActivity extends NativeActivity {
    private static final int DIRECTORY_REQUEST_CODE = 9102;
    public static final String STORAGE_PERMISSION_REQUIRED = "__BIBLEOWN_STORAGE_PERMISSION_REQUIRED__";

    private InputProxy input;
    private final Object directoryLock = new Object();
    private CountDownLatch directoryResultLatch;
    private String directoryResult;
    private Exception directoryError;
    private ConnectivityManager.NetworkCallback networkCallback;

    @Override protected void onCreate(Bundle state) {
        // NativeActivity's dlopen alone does not register JNI native methods.
        try {
            String library = getPackageManager().getActivityInfo(getComponentName(),
                    PackageManager.GET_META_DATA).metaData.getString("android.app.lib_name");
            if (library != null) System.loadLibrary(library);
        } catch (PackageManager.NameNotFoundException error) {
            throw new IllegalStateException(error);
        }
        super.onCreate(state);
        watchInternet();
        watchKeyboard();
        // Default priority lets the IME handle Back before the application.
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                    GpuiInputActivity::nativeBack);
        }
    }

    private static native void nativeKeyboard(int height, int windowHeight);
    private int lastIme = -1, lastHeight = -1;
    private int imeAnimations;

    private void reportKeyboard(int ime, int height) {
        if (height <= 0 || (ime == lastIme && height == lastHeight)) return;
        lastIme = ime;
        lastHeight = height;
        nativeKeyboard(ime, height);
    }

    private void watchKeyboard() {
        android.view.View decor = getWindow().getDecorView();
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING);
            decor.setOnApplyWindowInsetsListener((view, insets) -> {
                // Android dispatches the end state before the first animation frame.
                if (imeAnimations == 0) {
                    reportKeyboard(insets.getInsets(android.view.WindowInsets.Type.ime()).bottom,
                            view.getHeight());
                }
                return view.onApplyWindowInsets(insets);
            });
            decor.setWindowInsetsAnimationCallback(new android.view.WindowInsetsAnimation.Callback(
                    android.view.WindowInsetsAnimation.Callback.DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
                @Override public void onPrepare(android.view.WindowInsetsAnimation animation) {
                    if ((animation.getTypeMask() & android.view.WindowInsets.Type.ime()) != 0) {
                        imeAnimations++;
                    }
                }

                @Override public void onEnd(android.view.WindowInsetsAnimation animation) {
                    if ((animation.getTypeMask() & android.view.WindowInsets.Type.ime()) != 0) {
                        imeAnimations = Math.max(0, imeAnimations - 1);
                        if (imeAnimations == 0) decor.requestApplyInsets();
                    }
                }

                @Override public android.view.WindowInsets onProgress(android.view.WindowInsets insets,
                        java.util.List<android.view.WindowInsetsAnimation> running) {
                    reportKeyboard(insets.getInsets(android.view.WindowInsets.Type.ime()).bottom,
                            decor.getHeight());
                    return insets;
                }
            });
            decor.addOnLayoutChangeListener((v, l, t, r, b, oldL, oldT, oldR, oldB) -> {
                if (b - t != oldB - oldT) v.requestApplyInsets();
            });
            decor.requestApplyInsets();
        } else {
            // Before API 30 adjustResize reports the unobscured display frame.
            android.graphics.Rect visible = new android.graphics.Rect();
            int[] location = new int[2];
            decor.getViewTreeObserver().addOnGlobalLayoutListener(() -> {
                decor.getWindowVisibleDisplayFrame(visible);
                decor.getLocationOnScreen(location);
                int height = decor.getRootView().getHeight();
                int covered = location[1] + height - visible.bottom;
                reportKeyboard(covered > 80 * getResources().getDisplayMetrics().density
                        ? covered : 0, height);
            });
        }
    }

    private void watchInternet() {
        ConnectivityManager manager = getSystemService(ConnectivityManager.class);
        if (manager == null) return;
        networkCallback = new ConnectivityManager.NetworkCallback() {
            private Network current;

            @Override public void onAvailable(Network network) {
                current = network;
            }

            @Override public void onCapabilitiesChanged(Network network, NetworkCapabilities caps) {
                if (network.equals(current)) {
                    nativeInternetChanged(caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                            && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED));
                }
            }

            @Override public void onLost(Network network) {
                if (network.equals(current)) {
                    current = null;
                    nativeInternetChanged(false);
                }
            }
        };
        try {
            // No initial callback is delivered if the device starts offline.
            if (manager.getActiveNetwork() == null) nativeInternetChanged(false);
            manager.registerDefaultNetworkCallback(networkCallback);
        } catch (RuntimeException error) {
            networkCallback = null;
            android.util.Log.w("BibleOWN", "Network notifications unavailable", error);
        }
    }

    @Override protected void onDestroy() {
        if (networkCallback != null) {
            getSystemService(ConnectivityManager.class).unregisterNetworkCallback(networkCallback);
            networkCallback = null;
        }
        nativeKeyboard(0, 0);
        super.onDestroy();
    }

    /** Whether BibleOWN can open SQLite modules and Markdown files by real path. */
    public boolean gpuiHasStorageAccess() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return Environment.isExternalStorageManager();
        }
        return checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE)
                    == PackageManager.PERMISSION_GRANTED
                && checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE)
                    == PackageManager.PERMISSION_GRANTED;
    }

    /** Ask Android for filesystem access. The user returns to BibleOWN afterwards. */
    public void gpuiRequestStorageAccess() {
        runOnUiThread(() -> {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Intent intent = new Intent(
                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.parse("package:" + getPackageName()));
                try {
                    startActivity(intent);
                } catch (Exception unavailable) {
                    startActivity(new Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION));
                }
            } else {
                requestPermissions(
                        new String[] {
                            Manifest.permission.READ_EXTERNAL_STORAGE,
                            Manifest.permission.WRITE_EXTERNAL_STORAGE
                        },
                        DIRECTORY_REQUEST_CODE + 1);
            }
        });
    }

    /**
     * Open Android's folder picker and return a real /storage path.
     * Called by Rust on a worker thread; Android UI work remains on the main thread.
     */
    public String gpuiPickDirectory() throws Exception {
        if (!gpuiHasStorageAccess()) {
            gpuiRequestStorageAccess();
            return STORAGE_PERMISSION_REQUIRED;
        }

        final CountDownLatch latch = new CountDownLatch(1);
        synchronized (directoryLock) {
            if (directoryResultLatch != null) {
                throw new IllegalStateException("A directory picker is already open");
            }
            directoryResultLatch = latch;
            directoryResult = null;
            directoryError = null;
        }

        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION
                        | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                        | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
                startActivityForResult(intent, DIRECTORY_REQUEST_CODE);
            } catch (Exception error) {
                completeDirectoryPicker(null, error);
            }
        });

        latch.await();
        synchronized (directoryLock) {
            Exception error = directoryError;
            String result = directoryResult;
            directoryResultLatch = null;
            directoryError = null;
            directoryResult = null;
            if (error != null) throw error;
            return result;
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != DIRECTORY_REQUEST_CODE) return;
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            completeDirectoryPicker(null, null);
            return;
        }

        Uri uri = data.getData();
        try {
            int flags = data.getFlags()
                    & (Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
            getContentResolver().takePersistableUriPermission(uri, flags);
            String path = externalStorageTreePath(uri);
            if (path == null) {
                throw new IllegalArgumentException(
                        "Выберите папку во внутренней памяти устройства или на SD-карте");
            }
            completeDirectoryPicker(path, null);
        } catch (Exception error) {
            completeDirectoryPicker(null, error);
        }
    }

    private void completeDirectoryPicker(String path, Exception error) {
        synchronized (directoryLock) {
            directoryResult = path;
            directoryError = error;
            if (directoryResultLatch != null) directoryResultLatch.countDown();
        }
    }

    /** Convert an ExternalStorageProvider tree URI to a path usable by Rust. */
    private static String externalStorageTreePath(Uri uri) {
        if (!DocumentsContract.isTreeUri(uri)
                || !"com.android.externalstorage.documents".equals(uri.getAuthority())) {
            return null;
        }
        String documentId = DocumentsContract.getTreeDocumentId(uri);
        if (documentId == null || documentId.isEmpty()) return null;
        if (documentId.startsWith("raw:")) return documentId.substring(4);

        String[] parts = documentId.split(":", 2);
        String volume = parts[0];
        String relative = parts.length > 1 ? parts[1] : "";
        File root = "primary".equalsIgnoreCase(volume)
                ? Environment.getExternalStorageDirectory()
                : new File("/storage", volume);
        return relative.isEmpty() ? root.getAbsolutePath() : new File(root, relative).getAbsolutePath();
    }

    public void gpuiShowKeyboard(int keyboardType, long session) {
        int type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE;
        switch (keyboardType) {
            case 1: type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS; break;
            case 2: type = InputType.TYPE_CLASS_PHONE; break;
            case 3: type = InputType.TYPE_CLASS_NUMBER; break;
            case 4: type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI; break;
            case 5: type = InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL; break;
        }
        showKeyboard(type, EditorInfo.IME_FLAG_NO_EXTRACT_UI, session, false);
    }

    /** The focused field's EditorInfo, from GPUI's TextInputConfiguration. */
    public void gpuiShowKeyboardWithInputType(int inputType, int imeOptions, long session) {
        showKeyboard(inputType, imeOptions, session, true);
    }

    private void showKeyboard(int inputType, int imeOptions, long session, boolean reportsActions) {
        runOnUiThread(() -> {
            if (input == null) {
                input = new InputProxy();
                input.setAlpha(0f);
                input.setPadding(0, 0, 0, 0);
                addContentView(input, new ViewGroup.LayoutParams(1, 1));
            }
            input.reset(session);
            input.reportsActions = reportsActions;
            input.setInputType(inputType);
            input.setImeOptions(imeOptions);
            input.requestFocus();
            InputMethodManager imm = (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            imm.restartInput(input);
            imm.showSoftInput(input, InputMethodManager.SHOW_IMPLICIT);
        });
    }

    public void gpuiHideKeyboard(long session) {
        runOnUiThread(() -> {
            if (input == null) return;
            input.reset(session);
            InputMethodManager imm = (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            imm.hideSoftInputFromWindow(input.getWindowToken(), 0);
            input.clearFocus();
        });
    }

    public void gpuiResetComposition(long session) {
        runOnUiThread(() -> {
            if (input == null) return;
            input.reset(session);
            ((InputMethodManager) getSystemService(INPUT_METHOD_SERVICE)).restartInput(input);
        });
    }

    /**
     * The caret moved, in pixels of the surface GPUI draws to. gpui-mobile calls this
     * from update_ime_position; the keyboard only hears about it if it asked.
     */
    public void gpuiUpdateCursorAnchor(float x, float top, float baseline, float bottom) {
        runOnUiThread(() -> {
            if (input != null) input.caretMoved(x, top, baseline, bottom);
        });
    }

    private final class InputProxy extends EditText {
        private long session;
        private int depth;
        private boolean marked;
        private float[] caret;
        private int cursorUpdates;
        /** Report the keyboard's action key as IME event 6 instead of a Done / newline. */
        boolean reportsActions;

        InputProxy() {
            super(GpuiInputActivity.this);
            addTextChangedListener(new TextWatcher() {
                public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
                public void onTextChanged(CharSequence s, int start, int before, int count) {}
                public void afterTextChanged(Editable text) {
                    // Hardware keyboards edit the widget directly, outside its
                    // InputConnection. IME mutations are batched by depth below.
                    if (depth == 0) { depth++; endEdit(); }
                }
            });
        }

        @Override public boolean onKeyDown(int code, KeyEvent event) {
            if (code == KeyEvent.KEYCODE_DEL && getText().length() == 0 && !marked) {
                nativeIme(session, 3, "", 1, 0);
                return true;
            }
            // A single-line TextView turns a hardware Enter into a focus move, not
            // its editor action.
            if (code == KeyEvent.KEYCODE_ENTER && editorAction() != EditorInfo.IME_ACTION_UNSPECIFIED) {
                onEditorAction(editorAction());
                return true;
            }
            return super.onKeyDown(code, event);
        }

        @Override public boolean onKeyUp(int code, KeyEvent event) {
            if (code == KeyEvent.KEYCODE_ENTER && editorAction() != EditorInfo.IME_ACTION_UNSPECIFIED) {
                return true;
            }
            return super.onKeyUp(code, event);
        }

        /** The action of a single-line field reported as IME event 6, or UNSPECIFIED. */
        int editorAction() {
            return reportsActions
                    ? getImeOptions() & EditorInfo.IME_MASK_ACTION
                    : EditorInfo.IME_ACTION_UNSPECIFIED;
        }

        void reset(long nextSession) {
            depth++;
            getText().clear();
            marked = false;
            session = nextSession;
            depth = 0;
        }

        private void endEdit() {
            if (--depth != 0) return;
            Editable text = getText();
            boolean composing = BaseInputConnection.getComposingSpanStart(text) >= 0;
            if (composing || marked || text.length() > 0) {
                nativeIme(session, composing ? 0 : 1, text.toString(),
                        Math.max(0, Selection.getSelectionStart(text)),
                        Math.max(0, Selection.getSelectionEnd(text)));
                marked = composing;
                if (!composing) {
                    depth++;
                    text.clear();
                    depth--;
                }
            }
        }

        @Override public boolean onKeyPreIme(int code, KeyEvent event) {
            if (code == KeyEvent.KEYCODE_BACK && event.getAction() == KeyEvent.ACTION_UP) {
                nativeIme(session, 5, "", 0, 0);
            }
            return super.onKeyPreIme(code, event);
        }

        // Both the IME's action key and a hardware Enter on a single-line field end up here.
        @Override public void onEditorAction(int action) {
            if (reportsActions) {
                nativeIme(session, 6, "", action, 0);
            } else {
                super.onEditorAction(action);
            }
        }

        void caretMoved(float x, float top, float baseline, float bottom) {
            caret = new float[] {x, top, baseline, bottom};
            if (cursorUpdates != 0) reportCaret();
        }

        /** Answers InputConnection.requestCursorUpdates for the current connection. */
        private boolean requestCaretUpdates(int mode) {
            cursorUpdates = mode & (InputConnection.CURSOR_UPDATE_IMMEDIATE
                    | InputConnection.CURSOR_UPDATE_MONITOR);
            if (caret != null && (cursorUpdates & InputConnection.CURSOR_UPDATE_IMMEDIATE) != 0) {
                reportCaret();
            }
            return true;
        }

        private void reportCaret() {
            cursorUpdates &= ~InputConnection.CURSOR_UPDATE_IMMEDIATE;
            int[] origin = new int[2];
            getWindow().getDecorView().getLocationOnScreen(origin);
            Matrix surfaceToScreen = new Matrix();
            surfaceToScreen.setTranslate(origin[0], origin[1]);
            Editable text = getText();
            CursorAnchorInfo.Builder info = new CursorAnchorInfo.Builder()
                    .setMatrix(surfaceToScreen)
                    .setSelectionRange(Selection.getSelectionStart(text), Selection.getSelectionEnd(text))
                    .setInsertionMarkerLocation(caret[0], caret[1], caret[2], caret[3],
                            CursorAnchorInfo.FLAG_HAS_VISIBLE_REGION);
            int composingStart = BaseInputConnection.getComposingSpanStart(text);
            if (composingStart >= 0) {
                info.setComposingText(composingStart,
                        text.subSequence(composingStart, BaseInputConnection.getComposingSpanEnd(text)));
            }
            ((InputMethodManager) getSystemService(INPUT_METHOD_SERVICE))
                    .updateCursorAnchorInfo(this, info.build());
        }

        @Override public InputConnection onCreateInputConnection(EditorInfo info) {
            InputConnection connection = super.onCreateInputConnection(info);
            if (connection == null) return null;
            cursorUpdates = 0;
            final long connectionSession = session;
            return new InputConnectionWrapper(connection, false) {
                // Not super: TextView would report this hidden 1x1 widget as the caret.
                @Override public boolean requestCursorUpdates(int mode) {
                    if (connectionSession != session) return false;
                    return requestCaretUpdates(mode);
                }
                @Override public boolean requestCursorUpdates(int mode, int filter) {
                    return requestCursorUpdates(mode);
                }
                @Override public boolean beginBatchEdit() {
                    if (connectionSession != session) return false;
                    depth++;
                    return super.beginBatchEdit();
                }
                @Override public boolean endBatchEdit() {
                    if (connectionSession != session) return false;
                    boolean result = super.endBatchEdit();
                    if (depth > 0) endEdit();
                    return result;
                }
                @Override public boolean setComposingText(CharSequence text, int cursor) {
                    if (connectionSession != session) return false;
                    depth++;
                    try { return super.setComposingText(text, cursor); }
                    finally { endEdit(); }
                }
                @Override public boolean setComposingRegion(int start, int end) {
                    if (connectionSession != session) return false;
                    depth++;
                    try { return super.setComposingRegion(start, end); }
                    finally { endEdit(); }
                }
                @Override public boolean finishComposingText() {
                    if (connectionSession != session) return false;
                    depth++;
                    try { return super.finishComposingText(); }
                    finally { endEdit(); }
                }
                @Override public boolean commitText(CharSequence text, int cursor) {
                    if (connectionSession != session) return false;
                    depth++;
                    try { return super.commitText(text, cursor); }
                    finally { endEdit(); }
                }
                @Override public boolean setSelection(int start, int end) {
                    if (connectionSession != session) return false;
                    depth++;
                    try { return super.setSelection(start, end); }
                    finally { endEdit(); }
                }
                @Override public boolean deleteSurroundingText(int before, int after) {
                    if (connectionSession != session) return false;
                    if (getText().length() == 0 && !marked) {
                        nativeIme(session, 2, "", before, after);
                        return true;
                    }
                    depth++;
                    try { return super.deleteSurroundingText(before, after); }
                    finally { endEdit(); }
                }
                @Override public boolean deleteSurroundingTextInCodePoints(int before, int after) {
                    if (connectionSession != session) return false;
                    if (getText().length() == 0 && !marked) {
                        nativeIme(session, 3, "", before, after);
                        return true;
                    }
                    depth++;
                    try { return super.deleteSurroundingTextInCodePoints(before, after); }
                    finally { endEdit(); }
                }
                @Override public boolean sendKeyEvent(KeyEvent event) {
                    if (connectionSession != session) return false;
                    if (event.getKeyCode() == KeyEvent.KEYCODE_DEL) {
                        if (event.getAction() == KeyEvent.ACTION_DOWN) deleteSurroundingText(1, 0);
                        return true;
                    }
                    if (event.getKeyCode() == KeyEvent.KEYCODE_ENTER) {
                        if (event.getAction() == KeyEvent.ACTION_DOWN) {
                            int action = editorAction();
                            if (action != EditorInfo.IME_ACTION_UNSPECIFIED) {
                                performEditorAction(action);
                            } else {
                                commitText("\n", 1);
                            }
                        }
                        return true;
                    }
                    return super.sendKeyEvent(event);
                }
                @Override public boolean performEditorAction(int action) {
                    if (connectionSession != session) return false;
                    if (reportsActions) {
                        finishComposingText();
                        onEditorAction(action);
                        return true;
                    }
                    if (action == EditorInfo.IME_ACTION_DONE) {
                        finishComposingText();
                        nativeIme(session, 4, "", 0, 0);
                        return true;
                    }
                    return commitText("\n", 1);
                }
            };
        }
    }

    private static native void nativeBack();
    private static native void nativeInternetChanged(boolean online);
    private static native void nativeIme(long session, int kind, String text, int start, int end);
}
