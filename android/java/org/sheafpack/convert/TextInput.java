package org.sheafpack.convert;

import android.content.Context;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;

/**
 * The keyboard's way into the window. A NativeActivity's own view has no
 * text connection, so a keyboard can only send it key events: letters
 * without a key of their own (é, Hebrew, Greek) were lost. This invisible
 * view takes the keyboard's text instead and hands it to the Rust side
 * (src/android.rs) as small events:
 *
 *   t TEXT   text typed
 *   b N      N characters deleted before the cursor
 *   d N      N characters deleted after it
 *   e        Enter (or the keyboard's Done)
 *
 * The text being edited lives in egui, not here, so a word the keyboard is
 * still composing is typed as it goes and taken back (b) when it changes.
 */
public class TextInput extends View {
    interface Sink {
        void typed(String event);
    }

    private final Sink sink;
    /** What the keyboard is composing, already sent as typed. */
    private String composing = "";

    public TextInput(Context ctx, Sink sink) {
        super(ctx);
        this.sink = sink;
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    void reset() {
        composing = "";
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return true;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo out) {
        out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        out.imeOptions = EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN;
        composing = "";
        return new BaseInputConnection(this, false) {
            private void replaceComposing(CharSequence text) {
                int n = composing.codePointCount(0, composing.length());
                if (n > 0) sink.typed("b" + n);
                String t = text == null ? "" : text.toString();
                if (!t.isEmpty()) sink.typed("t" + t);
                composing = t;
            }

            @Override
            public boolean commitText(CharSequence text, int newCursorPosition) {
                replaceComposing(text);
                composing = "";
                return true;
            }

            @Override
            public boolean setComposingText(CharSequence text, int newCursorPosition) {
                replaceComposing(text);
                return true;
            }

            @Override
            public boolean finishComposingText() {
                composing = "";
                return true;
            }

            @Override
            public boolean deleteSurroundingText(int before, int after) {
                composing = "";
                if (before > 0) sink.typed("b" + before);
                if (after > 0) sink.typed("d" + after);
                return true;
            }

            @Override
            public boolean deleteSurroundingTextInCodePoints(int before, int after) {
                return deleteSurroundingText(before, after);
            }

            @Override
            public boolean performEditorAction(int action) {
                composing = "";
                sink.typed("e");
                return true;
            }

            @Override
            public boolean sendKeyEvent(KeyEvent e) {
                if (e.getAction() != KeyEvent.ACTION_DOWN) return true;
                composing = "";
                switch (e.getKeyCode()) {
                    case KeyEvent.KEYCODE_DEL:
                        sink.typed("b1");
                        break;
                    case KeyEvent.KEYCODE_FORWARD_DEL:
                        sink.typed("d1");
                        break;
                    case KeyEvent.KEYCODE_ENTER:
                    case KeyEvent.KEYCODE_NUMPAD_ENTER:
                        sink.typed("e");
                        break;
                    default:
                        int c = e.getUnicodeChar();
                        if (c != 0) sink.typed("t" + new String(Character.toChars(c)));
                }
                return true;
            }
        };
    }
}
