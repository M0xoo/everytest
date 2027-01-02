package dev.everytest.effects;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.location.LocationManager;
import android.os.Bundle;
import android.os.SystemClock;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.Log;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import java.util.stream.Stream;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Says in the log of the phone what reached it. */
public class Effects extends Activity {
  private final JSONObject state = new JSONObject();
  private long touched;
  private long lifted;
  private long rested = SystemClock.elapsedRealtime();

  private void tell(String name, Object value) {
    try {
      state.put(name, value);
    } catch (JSONException error) {
      throw new IllegalStateException(error);
    }
    Log.i("Effects", state.toString());
  }

  private void count(String name) {
    tell(name, state.optInt(name) + 1);
  }

  /** Listens to all there is, as an app may choose any of them. */
  private void hearPlaces(TextView shown) {
    boolean isAllowed = checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED;
    tell("may be found", isAllowed);
    if (!isAllowed) return;
    LocationManager places = getSystemService(LocationManager.class);
    TreeSet<String> heard = new TreeSet<>();
    Map<List<Double>, Long> been = new LinkedHashMap<>();
    for (String provider : places.getAllProviders()) {
      places.requestLocationUpdates(provider, 0, 0, place -> {
        // Where the phone is before every flow, and again once a tool lets go of it.
        if (Math.round(place.getLatitude()) == 1) return;
        List<Double> sides = Stream.of(place.getLatitude(), place.getLongitude()).map(side -> Math.round(side * 10_000) / 10_000.0).toList();
        heard.add(provider);
        tell("heard from", new JSONArray(heard));
        tell("place", new JSONArray(sides));
        been.putIfAbsent(sides, SystemClock.elapsedRealtime());
        tell("on the way", been.size() > 2);
        tell("took long", SystemClock.elapsedRealtime() - been.values().iterator().next() > 40_000);
        shown.setText("Now at " + sides.get(0) + " and " + sides.get(1));
      });
    }
  }

  private Button button(LinearLayout list, String text) {
    Button button = new Button(this);
    button.setText(text);
    button.setAllCaps(false);
    list.addView(button);
    return button;
  }

  @Override
  protected void onCreate(Bundle saved) {
    super.onCreate(saved);
    SharedPreferences kept = getSharedPreferences("kept", MODE_PRIVATE);
    kept.edit().putInt("starts", kept.getInt("starts", 0) + 1).commit();
    for (String name : new String[] {"taps", "touches", "apart", "between", "doubles", "holds", "backs", "scrolled"}) tell(name, 0);
    tell("text", "");
    tell("side", "");
    tell("starts", kept.getInt("starts", 0));
    opened(getIntent());

    LinearLayout list = new LinearLayout(this);
    list.setOrientation(LinearLayout.VERTICAL);
    float dp = getResources().getDisplayMetrics().density;
    list.setPadding(0, (int) (60 * dp), 0, 0);
    button(list, "Tap me").setOnClickListener(view -> count("taps"));
    GestureDetector.SimpleOnGestureListener doubles =
        new GestureDetector.SimpleOnGestureListener() {
          @Override
          public boolean onDoubleTap(MotionEvent event) {
            count("doubles");
            return true;
          }
        };
    GestureDetector gestures = new GestureDetector(this, doubles);
    button(list, "Double me").setOnTouchListener(
        (view, event) -> {
          if (event.getAction() == MotionEvent.ACTION_DOWN) {
            tell("apart", touched == 0 ? 0 : event.getEventTime() - touched);
            tell("between", lifted == 0 ? 0 : event.getEventTime() - lifted);
            touched = event.getEventTime();
            count("touches");
          }
          if (event.getAction() == MotionEvent.ACTION_UP) lifted = event.getEventTime();
          return gestures.onTouchEvent(event);
        });
    button(list, "Hold me").setOnLongClickListener(
        view -> {
          count("holds");
          return true;
        });
    Button later = button(list, "Later");
    TextView late = new TextView(this);
    list.addView(late);
    hearPlaces(late);
    later.setOnClickListener(view -> view.postDelayed(() -> late.setText("Came late"), 6000));
    button(list, "Not now").setEnabled(false);
    CheckBox urgent = new CheckBox(this);
    urgent.setText("Urgent");
    urgent.setChecked(true);
    list.addView(urgent);
    LinearLayout pair = new LinearLayout(this);
    pair.setAccessibilityDelegate(
        new View.AccessibilityDelegate() {
          @Override
          public void onInitializeAccessibilityNodeInfo(View view, AccessibilityNodeInfo info) {
            super.onInitializeAccessibilityNodeInfo(view, info);
            info.setViewIdResourceName(getPackageName() + ":id/pair");
          }
        });
    pair.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
    list.addView(pair);
    Button near = button(pair, "Near");
    near.setSelected(true);
    near.setLayoutParams(new LinearLayout.LayoutParams((int) (200 * dp), LinearLayout.LayoutParams.WRAP_CONTENT));
    near.setOnClickListener(view -> tell("side", "near"));
    Button far = button(pair, "Far");
    // In pixels, which is how flows name a size.
    far.setLayoutParams(new LinearLayout.LayoutParams(140, 100));
    far.setOnClickListener(view -> tell("side", "far"));
    EditText field = new EditText(this);
    field.setHint("Write here");
    field.setSingleLine(true);
    field.addTextChangedListener(
        new TextWatcher() {
          @Override
          public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

          @Override
          public void onTextChanged(CharSequence text, int start, int before, int count) {}

          @Override
          public void afterTextChanged(Editable text) {
            tell("text", text.toString());
          }
        });
    list.addView(field, 3);
    for (int row = 1; row <= 60; row++) {
      TextView text = new TextView(this);
      text.setText("Row " + row);
      text.setHeight((int) (60 * dp));
      if (row % 2 == 1) text.setBackgroundColor(0xff999999);
      list.addView(text);
    }
    ScrollView page = new ScrollView(this);
    page.addView(list);
    page.setOnScrollChangeListener(
        (view, x, y, oldX, oldY) -> {
          rested = SystemClock.elapsedRealtime();
          tell("scrolled", Math.round(y / dp));
        });
    boolean ticks = getIntent().hasExtra("ticks");
    if (!ticks && !getIntent().hasExtra("flashes")) {
      setContentView(page);
      return;
    }
    // A bar that grows with every frame, as colours soon come back to what they were.
    Paint paint = new Paint();
    paint.setColor(0xff3366cc);
    FrameLayout all =
        new FrameLayout(this) {
          private int grown;

          @Override
          protected void dispatchDraw(Canvas canvas) {
            grown = (grown + 1) % getWidth();
            canvas.drawRect(0, 0, grown, getHeight(), paint);
            super.dispatchDraw(canvas);
            postInvalidateOnAnimation();
          }
        };
    all.addView(page);
    TextView clock = new TextView(this);
    clock.setPadding((int) (200 * dp), (int) (36 * dp), 0, 0);
    all.addView(clock, new FrameLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT));
    setContentView(all);
    if (!ticks) return;
    clock.post(
        new Runnable() {
          @Override
          public void run() {
            clock.setText("Tick " + SystemClock.uptimeMillis() / 100);
            clock.postDelayed(this, 100);
          }
        });
  }

  @Override
  public boolean dispatchTouchEvent(MotionEvent event) {
    if (event.getAction() == MotionEvent.ACTION_DOWN) tell("waited", SystemClock.elapsedRealtime() - rested > 24_000);
    if (event.getAction() == MotionEvent.ACTION_UP) rested = SystemClock.elapsedRealtime();
    return super.dispatchTouchEvent(event);
  }

  @Override
  protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    opened(intent);
  }

  @Override
  public void onBackPressed() {
    count("backs");
  }

  private void opened(Intent intent) {
    tell("link", String.valueOf(intent.getDataString()));
    JSONObject given = new JSONObject();
    Bundle extras = intent.getExtras();
    if (extras != null) {
      for (String name : new TreeSet<>(extras.keySet())) {
        Object value = extras.get(name);
        try {
          given.put(name, value.getClass().getSimpleName() + " " + value);
        } catch (JSONException error) {
          throw new IllegalStateException(error);
        }
      }
    }
    tell("arguments", given);
  }
}
