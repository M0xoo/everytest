package org.everytest.companion;

import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.text.InputType;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;

/** A keyboard without keys, which writes into the field that has the focus. */
public class Keyboard extends InputMethodService {
    private static final long COMES_WITHIN = 5000;
    private static final Object changed = new Object();
    private static Keyboard current;

    @Override
    public void onCreate() {
        super.onCreate();
        synchronized (changed) {
            current = this;
        }
    }

    @Override
    public void onDestroy() {
        synchronized (changed) {
            if (current == this) current = null;
        }
        super.onDestroy();
    }

    @Override
    public void onStartInput(EditorInfo field, boolean isAgain) {
        super.onStartInput(field, isAgain);
        synchronized (changed) {
            changed.notifyAll();
        }
    }

    @Override
    public boolean onEvaluateInputViewShown() {
        super.onEvaluateInputViewShown();
        return false;
    }

    @Override
    public boolean onEvaluateFullscreenMode() {
        return false;
    }

    /** What leads to the field, or null when none has the focus. */
    private static InputConnection field() throws InterruptedException {
        long end = SystemClock.uptimeMillis() + COMES_WITHIN;
        synchronized (changed) {
            while (true) {
                if (current != null && current.getCurrentInputStarted()) {
                    InputConnection field = current.getCurrentInputConnection();
                    EditorInfo about = current.getCurrentInputEditorInfo();
                    if (field != null && about != null && about.inputType != InputType.TYPE_NULL) return field;
                }
                long left = end - SystemClock.uptimeMillis();
                if (left <= 0) return null;
                changed.wait(left);
            }
        }
    }

    /** Whether there was a field to type into. */
    static boolean type(String text) throws InterruptedException {
        InputConnection field = field();
        if (field == null) return false;
        KeyCharacterMap keys = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD);
        for (int at = 0; at < text.length(); at = text.offsetByCodePoints(at, 1)) {
            String next = new String(Character.toChars(text.codePointAt(at)));
            if (next.equals("\n")) {
                press(field, KeyEvent.KEYCODE_ENTER, 0);
                continue;
            }
            KeyEvent[] events = keys.getEvents(next.toCharArray());
            boolean hasShift = events != null && events[0].getKeyCode() == KeyEvent.KEYCODE_SHIFT_LEFT;
            if (hasShift) press(field, KeyEvent.KEYCODE_SHIFT_LEFT, KeyEvent.META_SHIFT_ON | KeyEvent.META_SHIFT_LEFT_ON);
            field.commitText(next, 1);
        }
        arrive(field);
        return true;
    }

    /** Whether there was a field to do it in. */
    static boolean act(int action) throws InterruptedException {
        InputConnection field = field();
        if (field == null) return false;
        field.performEditorAction(action);
        arrive(field);
        return true;
    }

    private static void press(InputConnection field, int code, int meta) {
        long now = SystemClock.uptimeMillis();
        int soft = KeyEvent.FLAG_SOFT_KEYBOARD | KeyEvent.FLAG_KEEP_TOUCH_MODE;
        field.sendKeyEvent(new KeyEvent(now, now, KeyEvent.ACTION_DOWN, code, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0, soft));
        field.sendKeyEvent(new KeyEvent(now, now, KeyEvent.ACTION_UP, code, 0, 0, KeyCharacterMap.VIRTUAL_KEYBOARD, 0, soft));
    }

    /** The field answers in turn, and so only after it has done everything before. */
    private static void arrive(InputConnection field) {
        field.getTextBeforeCursor(1, 0);
    }

    /** Gives way to the keyboard that was there before. */
    static void leave() {
        new Handler(Looper.getMainLooper()).post(() -> {
            synchronized (changed) {
                if (current != null && Build.VERSION.SDK_INT >= 28) current.switchToPreviousInputMethod();
            }
        });
    }
}
