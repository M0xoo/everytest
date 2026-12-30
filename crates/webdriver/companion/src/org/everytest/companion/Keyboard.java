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
import java.nio.charset.StandardCharsets;
import java.util.Base64;

/** A keyboard without keys, which writes into the field that has the focus. */
public class Keyboard extends InputMethodService {
    private static final long COMES_WITHIN = 5000;
    private static final long IS_WANTED_WITHIN = 1000;
    private static final Object changed = new Object();
    private static Keyboard current;

    /** Whether the system wants to see it. */
    private boolean isWanted;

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
    public boolean onShowInputRequested(int flags, boolean isAgain) {
        synchronized (changed) {
            isWanted = true;
            changed.notifyAll();
        }
        return true;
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

    /**
     * What leads to the field, or null when none has the focus. After a keyboard that `isShown` the system wants to see this one, and
     * forgets that when this one leaves before.
     */
    private static InputConnection field(boolean isShown) throws InterruptedException {
        long begin = SystemClock.uptimeMillis();
        synchronized (changed) {
            while (true) {
                long passed = SystemClock.uptimeMillis() - begin;
                boolean isSettled = !isShown || passed >= IS_WANTED_WITHIN;
                if (current != null && current.getCurrentInputStarted() && (current.isWanted || isSettled)) {
                    InputConnection field = current.getCurrentInputConnection();
                    EditorInfo about = current.getCurrentInputEditorInfo();
                    if (field != null && about != null && about.inputType != InputType.TYPE_NULL) return field;
                }
                if (passed >= COMES_WITHIN) return null;
                changed.wait((isSettled ? COMES_WITHIN : IS_WANTED_WITHIN) - passed);
            }
        }
    }

    /** Whether there was a field to type into. */
    static boolean type(String text, boolean isShown) throws InterruptedException {
        InputConnection field = field(isShown);
        if (field == null) return false;
        KeyCharacterMap keys = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD);
        for (int at = 0, end; at < text.length(); at = end) {
            end = at + 1;
            if (!isPlain(text.charAt(at))) while (end < text.length() && !isPlain(text.charAt(end))) end++;
            String part = text.substring(at, end);
            for (KeyEvent event : keys.getEvents(spelled(part).toCharArray())) {
                boolean isShift = event.getKeyCode() == KeyEvent.KEYCODE_SHIFT_LEFT;
                if (isShift && event.getAction() == KeyEvent.ACTION_DOWN) shift(field);
            }
            field.commitText(part, 1);
            arrive(field);
        }
        return true;
    }

    private static boolean isPlain(char character) {
        return character >= ' ' && character <= '~';
    }

    /**
     * The keys for a text with Appium, which spells what has none in the UTF-7 of mail folders. The app gets the text, and hears of the
     * Shift for each capital in it.
     */
    private static String spelled(String part) {
        if (part.equals("&")) return "&-";
        if (isPlain(part.charAt(0))) return part;
        String base = Base64.getEncoder().withoutPadding().encodeToString(part.getBytes(StandardCharsets.UTF_16BE));
        return "&" + base.replace('/', ',') + "-";
    }

    /** Whether there was a field to do it in. */
    static boolean act(int action, boolean isShown) throws InterruptedException {
        InputConnection field = field(isShown);
        if (field == null) return false;
        field.performEditorAction(action);
        arrive(field);
        return true;
    }

    private static void shift(InputConnection field) {
        long now = SystemClock.uptimeMillis();
        int held = KeyEvent.META_SHIFT_ON | KeyEvent.META_SHIFT_LEFT_ON;
        field.sendKeyEvent(new KeyEvent(now, now, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_SHIFT_LEFT, 0, held));
        field.sendKeyEvent(new KeyEvent(now, now, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_SHIFT_LEFT, 0, 0));
        arrive(field);
    }

    /** Returns once the app has done everything before. A key only gets into its queue in the first turn. */
    private static void arrive(InputConnection field) {
        field.getTextBeforeCursor(1, 0);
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
