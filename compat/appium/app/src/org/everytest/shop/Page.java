package org.everytest.shop;

import android.app.Activity;
import android.content.res.Configuration;
import android.util.Log;
import android.view.KeyEvent;
import android.view.MotionEvent;

/** Says in the log what is done to the app, so that it can be read without the tool that did it. */
abstract class Page extends Activity {
    private int fingers;
    private String from;

    static void log(String what) {
        Log.i("shop", what);
    }

    /** To ten pixels: tools round the middle of an element in their own way. */
    private static String place(MotionEvent event) {
        return Math.round(event.getRawX() / 10) * 10 + "," + Math.round(event.getRawY() / 10) * 10;
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN) {
            fingers = 1;
            from = place(event);
        }
        fingers = Math.max(fingers, event.getPointerCount());
        if (event.getActionMasked() == MotionEvent.ACTION_UP) {
            String length = event.getEventTime() - event.getDownTime() < 500 ? "short" : "long";
            // Which of several fingers is lifted last is not up to anyone.
            log(fingers == 1 ? "touched from " + from + " to " + place(event) + ", " + length : "touched with " + fingers + " fingers");
        }
        return super.dispatchTouchEvent(event);
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.getAction() == KeyEvent.ACTION_DOWN) log("key " + event.getKeyCode() + " with " + event.getMetaState());
        return super.dispatchKeyEvent(event);
    }

    @Override
    public void onConfigurationChanged(Configuration now) {
        super.onConfigurationChanged(now);
        log("turned " + now.orientation);
    }

    @Override
    protected void onPause() {
        super.onPause();
        log("paused");
    }

    @Override
    protected void onResume() {
        super.onResume();
        log("resumed");
    }
}
