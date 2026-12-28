package org.everytest.shop;

import android.os.Bundle;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Another screen, with the same button at the same place: its text says how often it was pressed. */
public final class Details extends Page {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setFitsSystemWindows(true);
        log("page " + getIntent().getIntExtra("number", 1));
        int number = getIntent().getIntExtra("number", 1);
        TextView title = new TextView(this);
        title.setId(R.id.title);
        title.setText("Page " + number);
        page.addView(title);
        Button next = new Button(this);
        next.setId(R.id.next);
        next.setText("Next");
        next.setAllCaps(false);
        next.setOnClickListener(view -> startActivity(new android.content.Intent(this, Details.class).putExtra("number", number + 1)));
        page.addView(next);
        setContentView(page);
    }
}
