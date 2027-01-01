package org.everytest.shop;

import android.app.AlertDialog;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.Manifest;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.location.LocationManager;
import android.text.Editable;
import android.text.TextWatcher;
import android.widget.AbsListView;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.List;

/** One screen with everything that tests do to an app. */
public final class Main extends Page {
    private final List<String> items = new ArrayList<>();
    private TextView status;
    private EditText item;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setFitsSystemWindows(true);

        TextView title = add(page, new TextView(this), R.id.title);
        title.setText("Shopping");
        title.setContentDescription("Title of the page");
        item = add(page, new EditText(this), R.id.item);
        item.setHint("What do you need?");
        item.setSingleLine(true);
        item.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence text, int start, int count, int after) { }
            @Override public void onTextChanged(CharSequence text, int start, int before, int count) { }
            @Override public void afterTextChanged(Editable text) {
                log("the field has <" + text + ">");
            }
        });
        item.setImeOptions(EditorInfo.IME_ACTION_DONE);
        item.setOnEditorActionListener((view, action, event) -> {
            if (event != null && event.getAction() != KeyEvent.ACTION_DOWN) return true;
            if (event == null) log("the keyboard says " + action);
            put();
            return true;
        });

        LinearLayout buttons = add(page, new LinearLayout(this), View.NO_ID);
        button(buttons, R.id.add, "Add", view -> put());
        button(buttons, R.id.next, "Details", view -> startActivity(new android.content.Intent(this, Details.class)));
        button(buttons, R.id.slow, "Slow", view -> {
            say("Loading");
            view.postDelayed(() -> say("Loaded"), 300);
        });
        button(buttons, R.id.ask, "Ask", view -> new AlertDialog.Builder(this)
                .setTitle("Empty the list?")
                .setMessage("It cannot be brought back.")
                .setPositiveButton("Empty", (dialog, which) -> say("Emptied"))
                .setNegativeButton("Keep", (dialog, which) -> say("Kept"))
                .show());
        button(buttons, R.id.off, "Off", view -> { }).setEnabled(false);

        CheckBox organic = add(page, new CheckBox(this), R.id.organic);
        organic.setText("Organic only");
        organic.setOnCheckedChangeListener((box, is) -> log("organic only: " + is));
        status = add(page, new TextView(this), R.id.status);
        SharedPreferences kept = getPreferences(MODE_PRIVATE);
        status.setText("Started " + kept.getInt("starts", 0));
        log("started " + kept.getInt("starts", 0));
        kept.edit().putInt("starts", kept.getInt("starts", 0) + 1).commit();

        TextView pad = add(page, new TextView(this), R.id.pad);
        pad.setText("Pad");
        pad.setContentDescription("pad");
        pad.setMinHeight(150);
        pad.setOnTouchListener(this::touched);

        for (int number = 1; number <= 40; number++) items.add("Item " + number);
        ListView list = add(page, new ListView(this), R.id.list);
        list.setAdapter(new ArrayAdapter<String>(this, android.R.layout.simple_list_item_1, items) {
            @Override
            public View getView(int position, View old, ViewGroup parent) {
                View row = super.getView(position, old, parent);
                row.setId(R.id.row);
                row.setContentDescription("Row " + (position + 1));
                return row;
            }
        });
        list.setOnScrollListener(new AbsListView.OnScrollListener() {
            private int first;
            @Override public void onScroll(AbsListView view, int first, int shown, int all) { }
            @Override public void onScrollStateChanged(AbsListView view, int state) {
                if (state != SCROLL_STATE_IDLE || view.getFirstVisiblePosition() == first) return;
                first = view.getFirstVisiblePosition();
                log("the list begins with " + items.get(first));
            }
        });
        list.setOnItemClickListener((parent, view, position, id) -> say("Chose " + items.get(position)));
        list.setOnItemLongClickListener((parent, view, position, id) -> {
            say("Held " + items.get(position));
            return true;
        });
        setContentView(page);
        open(getIntent());
        ClipboardManager clipboard = getSystemService(ClipboardManager.class);
        clipboard.addPrimaryClipChangedListener(() -> {
            ClipData clip = clipboard.getPrimaryClip();
            log("the clipboard has <" + (clip == null ? "" : clip.getItemAt(0).coerceToText(this)) + ">");
        });
        if (checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED) {
            String[] last = {""};
            getSystemService(LocationManager.class).requestLocationUpdates(LocationManager.GPS_PROVIDER, 0, 0, place -> {
                String here = String.format(java.util.Locale.ROOT, "%.3f %.3f", place.getLatitude(), place.getLongitude());
                if (!here.equals(last[0])) log("the place is " + here);
                last[0] = here;
            });
        }
    }

    @Override
    protected void onNewIntent(android.content.Intent intent) {
        super.onNewIntent(intent);
        open(intent);
    }

    private void open(android.content.Intent intent) {
        if (intent.getData() != null) say("Opened " + intent.getData());
        String news = intent.getStringExtra("news");
        if (news != null) tell(news);
    }

    /** Shows a notification, or takes it away when there is no news. */
    private void tell(String news) {
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel("news", "News", NotificationManager.IMPORTANCE_LOW));
        if (news.isEmpty()) {
            manager.cancel("shop", 7);
            return;
        }
        manager.notify("shop", 7, new Notification.Builder(this, "news")
                .setSmallIcon(android.R.drawable.ic_dialog_info)
                .setContentTitle("Shop")
                .setContentText(news)
                .setSubText("News")
                .setTicker("News of the shop")
                .setStyle(new Notification.BigTextStyle().setBigContentTitle("The shop").bigText(news + " and more"))
                .build());
    }

    private int mostFingers;
    private float beganAt;

    private boolean touched(View view, MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN) {
            mostFingers = 1;
            beganAt = event.getY();
        }
        mostFingers = Math.max(mostFingers, event.getPointerCount());
        if (event.getActionMasked() == MotionEvent.ACTION_UP) {
            boolean isLong = event.getEventTime() - event.getDownTime() >= 700;
            boolean hasMoved = Math.abs(event.getY() - beganAt) > 40;
            say(mostFingers + " finger" + (hasMoved ? " moved" : isLong ? " held" : " tapped"));
        }
        return true;
    }

    private void put() {
        String wanted = item.getText().toString();
        say(wanted.isEmpty() ? "Nothing to add" : "Added " + wanted);
        item.setText("");
    }

    private void say(String text) {
        status.setText(text);
        log(text);
    }

    private static <T extends View> T add(ViewGroup page, T view, int id) {
        view.setId(id);
        page.addView(view);
        return view;
    }

    private Button button(ViewGroup page, int id, String text, View.OnClickListener onClick) {
        Button button = add(page, new Button(this), id);
        button.setText(text);
        button.setAllCaps(false);
        button.setMinimumWidth(0);
        button.setMinWidth(0);
        button.setOnClickListener(onClick);
        return button;
    }
}
