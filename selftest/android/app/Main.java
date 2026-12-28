package org.example.address;

import android.app.Activity;
import android.content.SharedPreferences;
import android.os.Bundle;
import android.util.Log;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Keeps an address. */
public final class Main extends Activity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Log.i("address", "started");
        SharedPreferences kept = getSharedPreferences("kept", MODE_PRIVATE);
        LinearLayout all = new LinearLayout(this);
        all.setOrientation(LinearLayout.VERTICAL);
        all.setFitsSystemWindows(true);
        TextView shown = new TextView(this);
        shown.setText("Kept: " + kept.getString("address", "nothing"));
        EditText field = new EditText(this);
        field.setHint("Address");
        Button save = new Button(this);
        save.setText("Save");
        save.setAllCaps(false);
        save.setOnClickListener(view -> {
            kept.edit().putString("address", field.getText().toString()).commit();
            shown.setText("Kept: " + field.getText());
        });
        all.addView(shown);
        all.addView(field);
        all.addView(save);
        setContentView(all);
    }
}
