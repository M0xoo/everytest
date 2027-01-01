package org.everytest.shop;

import android.animation.ObjectAnimator;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;

/** What is still on its way when a test wants to touch it. A finger that comes too early hits something else, which says so. */
public final class Moving extends Page {
    private LinearLayout page;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        page = column();
        setContentView(page);
        String what = getIntent().getStringExtra("what");
        Button pear = what.equals("found before") || what.equals("anew") ? button(page, R.id.row, "Pear") : null;
        button(page, R.id.next, "Go").setOnClickListener(view -> {
            if (what.equals("anew")) {
                page.removeView(pear);
                button(page, R.id.row, "Pear", 0);
            } else {
                begin(what);
            }
        });
    }

    private void begin(String what) {
        switch (what) {
            case "sheet":
                sheet();
                break;
            case "list":
                button(page, R.id.row, "Pear");
                page.postDelayed(() -> button(page, R.id.row, "Apple", 1), 250);
                page.postDelayed(() -> button(page, R.id.row, "Fig", 1), 500);
                break;
            case "found before":
                page.postDelayed(() -> button(page, R.id.item, "Apple", 0), 100);
                page.postDelayed(() -> button(page, R.id.item, "Fig", 0), 350);
                break;
            case "screens":
                step(1);
                page.postDelayed(() -> step(2), 300);
                break;
            case "places":
                button(page, R.id.add, "Keep");
                View remove = button(page, R.id.off, "Remove");
                page.postDelayed(() -> {
                    page.removeView(remove);
                    page.addView(remove, 1);
                }, 300);
                break;
            case "off":
                Button pay = button(page, R.id.add, "Pay");
                pay.setEnabled(false);
                page.postDelayed(() -> pay.setEnabled(true), 300);
                break;
            default:
                throw new IllegalArgumentException(what);
        }
    }

    /** Comes up from below, over buttons that are where its own button was a moment ago. */
    private void sheet() {
        FrameLayout both = new FrameLayout(this);
        LinearLayout below = column();
        for (int number = 1; number <= 9; number++) button(below, View.NO_ID, "Below " + number);
        both.addView(below);
        LinearLayout sheet = column();
        sheet.setBackgroundColor(Color.WHITE);
        button(sheet, R.id.add, "Pay");
        both.addView(sheet, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 700, Gravity.BOTTOM));
        setContentView(both);
        ObjectAnimator.ofFloat(sheet, "translationY", 700, 0).setDuration(700).start();
    }

    /** Two screens with the same button. */
    private void step(int number) {
        LinearLayout screen = column();
        Button confirm = button(screen, R.id.add, "Confirm");
        confirm.setOnClickListener(view -> log("confirmed on step " + number));
        setContentView(screen);
    }

    private LinearLayout column() {
        LinearLayout column = new LinearLayout(this);
        column.setOrientation(LinearLayout.VERTICAL);
        column.setFitsSystemWindows(true);
        return column;
    }

    private Button button(LinearLayout column, int id, String text) {
        return button(column, id, text, column.getChildCount());
    }

    private Button button(LinearLayout column, int id, String text, int position) {
        Button button = new Button(this);
        button.setId(id);
        button.setText(text);
        button.setAllCaps(false);
        button.setOnClickListener(view -> log("hit " + text));
        column.addView(button, position);
        return button;
    }
}
