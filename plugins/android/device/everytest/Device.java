package everytest;

import android.app.ActivityManager;
import android.app.UiAutomation;
import android.accessibilityservice.AccessibilityServiceInfo;
import android.content.AttributionSource;
import android.content.Context;
import android.content.pm.PackageInfo;
import android.graphics.Bitmap;
import android.graphics.Rect;
import android.net.LocalServerSocket;
import android.net.LocalSocket;
import android.os.Binder;
import android.os.Build;
import android.os.Bundle;
import android.os.HandlerThread;
import android.os.IBinder;
import android.os.Looper;
import android.os.Process;
import android.os.SystemClock;
import android.util.Base64;
import android.view.InputDevice;
import android.view.InputEvent;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityWindowInfo;
import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import org.json.JSONArray;
import org.json.JSONObject;

/** Runs on the device as the shell user: tells what is on the screen and touches it. One JSON object per line. */
public final class Device {
    private static final int PREFETCH =
            AccessibilityNodeInfo.FLAG_PREFETCH_DESCENDANTS_HYBRID | AccessibilityNodeInfo.FLAG_PREFETCH_UNINTERRUPTIBLE;

    private final UiAutomation automation;
    private final Object changed = new Object();
    private long changes = 0;

    private Device(UiAutomation automation) {
        this.automation = automation;
        AccessibilityServiceInfo info = automation.getServiceInfo();
        info.flags |= AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
                | AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS
                | AccessibilityServiceInfo.FLAG_INCLUDE_NOT_IMPORTANT_VIEWS;
        info.notificationTimeout = 0;
        automation.setServiceInfo(info);
        automation.setOnAccessibilityEventListener(event -> {
            synchronized (changed) {
                changes++;
                changed.notifyAll();
            }
        });
    }

    public static void main(String[] arguments) throws Exception {
        Looper.prepareMainLooper();
        HandlerThread thread = new HandlerThread("automation");
        thread.start();
        Device device = new Device(connect(thread.getLooper()));
        try (LocalServerSocket server = new LocalServerSocket(arguments[0])) {
            System.out.println("ready");
            LocalSocket socket = server.accept();
            BufferedReader lines = new BufferedReader(new InputStreamReader(socket.getInputStream(), StandardCharsets.UTF_8));
            OutputStream out = socket.getOutputStream();
            for (String line = lines.readLine(); line != null; line = lines.readLine()) {
                JSONObject answer = new JSONObject();
                try {
                    answer.put("ok", device.answer(new JSONObject(line)));
                } catch (Throwable error) {
                    answer = new JSONObject().put("error", String.valueOf(error));
                }
                out.write((answer + "\n").getBytes(StandardCharsets.UTF_8));
                out.flush();
            }
        }
        System.exit(0);
    }

    /** What instrumentation gets from the system, which the shell may ask for itself. */
    private static UiAutomation connect(Looper looper) throws Exception {
        Object connection = Class.forName("android.app.UiAutomationConnection").getDeclaredConstructor().newInstance();
        Class<?> kind = Class.forName("android.app.IUiAutomationConnection");
        UiAutomation automation = UiAutomation.class.getDeclaredConstructor(Looper.class, kind).newInstance(looper, connection);
        UiAutomation.class.getMethod("connect").invoke(automation);
        return automation;
    }

    private Object answer(JSONObject asked) throws Exception {
        switch (asked.getString("do")) {
            case "look":
                return look();
            case "wait":
                return await(asked.getLong("since"), asked.getLong("limit"));
            case "touch":
                return touch(asked.getJSONArray("path"), asked.getLong("held"));
            case "key":
                return key(asked.getInt("code"), asked.optInt("meta"));
            case "type":
                return type(asked.getString("text"));
            case "fill":
                return fill(asked.getString("text"));
            case "about":
                return about(asked.getString("path"));
            case "picture":
                return picture();
            case "scan":
                return scan(asked.getString("path"));
            default:
                throw new IllegalArgumentException("unknown request");
        }
    }

    private long changes() {
        synchronized (changed) {
            return changes;
        }
    }

    private Object await(long since, long limit) throws InterruptedException {
        long end = SystemClock.uptimeMillis() + limit;
        synchronized (changed) {
            for (long left = limit; changes == since && left > 0; left = end - SystemClock.uptimeMillis()) changed.wait(left);
            return changes;
        }
    }

    // --- what is there ---

    /** Apps that go deeper than this have lost themselves. */
    private static final int DEEPEST = 200;

    /** How many elements of a window did not answer. */
    private int lost;

    private JSONObject look() throws Exception {
        long since = changes();
        if (Build.VERSION.SDK_INT >= 34) automation.clearCache();
        JSONArray windows = new JSONArray();
        for (AccessibilityWindowInfo window : automation.getWindows()) {
            AccessibilityNodeInfo root = Build.VERSION.SDK_INT >= 33 ? window.getRoot(PREFETCH) : window.getRoot();
            // The keys of a keyboard are not what an app shows.
            boolean isKeyboard = window.getType() == AccessibilityWindowInfo.TYPE_INPUT_METHOD;
            JSONObject told = new JSONObject()
                    .put("title", window.getTitle())
                    .put("keyboard", isKeyboard)
                    .put("active", window.isActive());
            // The window of a keyboard goes up to the top of the screen, but the keys do not.
            Rect box = new Rect();
            window.getBoundsInScreen(box);
            told.put("box", sides(box));
            lost = 0;
            // An app that is stuck does not answer, and neither do elements that are gone by now.
            if (root != null) told.put("root", describe(root, isKeyboard ? DEEPEST : 0));
            windows.put(told.put("lost", lost));
        }
        return new JSONObject().put("changes", since).put("windows", windows);
    }

    private JSONObject describe(AccessibilityNodeInfo node, int depth) throws Exception {
        JSONObject told = new JSONObject();
        put(told, "class", node.getClassName());
        put(told, "package", node.getPackageName());
        put(told, "id", node.getViewIdResourceName());
        put(told, "text", node.getText());
        put(told, "label", node.getContentDescription());
        put(told, "hint", node.getHintText());
        put(told, "error", node.getError());
        if (Build.VERSION.SDK_INT >= 28) put(told, "pane", node.getPaneTitle());
        if (Build.VERSION.SDK_INT >= 30) put(told, "state", node.getStateDescription());
        put(told, "web", node.getExtras().getCharSequence("AccessibilityNodeInfo.chromeRole"));
        put(told, "role", node.getExtras().getCharSequence("AccessibilityNodeInfo.roleDescription"));
        Rect box = new Rect();
        node.getBoundsInScreen(box);
        told.put("box", sides(box));
        StringBuilder is = new StringBuilder();
        if (node.isVisibleToUser()) is.append('v');
        if (node.isEnabled()) is.append('e');
        if (node.isClickable()) is.append('c');
        if (node.isCheckable()) is.append('k');
        if (node.isChecked()) is.append('K');
        if (node.isSelected()) is.append('s');
        if (node.isFocused()) is.append('f');
        if (node.isEditable()) is.append('t');
        if (node.isPassword()) is.append('p');
        if (node.isScrollable()) is.append('r');
        if (node.isShowingHintText()) is.append('h');
        if (Build.VERSION.SDK_INT >= 28 && node.isHeading()) is.append('H');
        told.put("is", is.toString());
        JSONArray children = new JSONArray();
        for (int index = 0; depth < DEEPEST && index < node.getChildCount(); index++) {
            AccessibilityNodeInfo child = Build.VERSION.SDK_INT >= 33 ? node.getChild(index, PREFETCH) : node.getChild(index);
            if (child == null) lost++;
            else children.put(describe(child, depth + 1));
        }
        if (children.length() > 0) told.put("children", children);
        return told;
    }

    private static JSONArray sides(Rect box) {
        return new JSONArray().put(box.left).put(box.top).put(box.right).put(box.bottom);
    }

    private static void put(JSONObject told, String name, CharSequence value) throws Exception {
        if (value != null && value.length() > 0) told.put(name, value.toString());
    }

    private String picture() {
        Bitmap bitmap = automation.takeScreenshot();
        if (bitmap == null) throw new IllegalStateException("the screen cannot be captured");
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        bitmap.compress(Bitmap.CompressFormat.PNG, 100, bytes);
        return Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP);
    }

    /** Tells the gallery of a file, and returns once it knows it. This is what the shell's `content call` does. */
    private static boolean scan(String path) throws Exception {
        String shell = Process.myUid() == 0 ? "root" : "com.android.shell";
        String gallery = "media";
        String scans = "scan_file";
        Object system = ActivityManager.class.getMethod("getService").invoke(null);
        Class<?> manager = Class.forName("android.app.IActivityManager");
        Binder token = new Binder();
        Object holder =
                manager.getMethod("getContentProviderExternal", String.class, int.class, IBinder.class, String.class)
                        .invoke(system, gallery, 0, token, "everytest");
        try {
            Object provider = holder.getClass().getField("provider").get(holder);
            Class<?> kind = Class.forName("android.content.IContentProvider");
            Class<?> text = String.class;
            if (Build.VERSION.SDK_INT >= 31) {
                AttributionSource source = new AttributionSource.Builder(Process.myUid()).setPackageName(shell).build();
                kind.getMethod("call", AttributionSource.class, text, text, text, Bundle.class)
                        .invoke(provider, source, gallery, scans, path, null);
            } else if (Build.VERSION.SDK_INT == 30) {
                kind.getMethod("call", text, text, text, text, text, Bundle.class)
                        .invoke(provider, shell, null, gallery, scans, path, null);
            } else {
                kind.getMethod("call", text, text, text, text, Bundle.class).invoke(provider, shell, gallery, scans, path, null);
            }
        } finally {
            manager.getMethod("removeContentProviderExternal", String.class, IBinder.class).invoke(system, gallery, token);
        }
        return true;
    }

    // --- touching it ---

    /**
     * Moves a finger along `path`, a list of [x, y, milliseconds since the start], after resting on its beginning. Answers false
     * when the system does not let it begin. Each move has the time it was meant for, also when it comes later: an app reads
     * from these times how fast the finger was, and scrolls on as far as that.
     */
    private Object touch(JSONArray path, long held) throws Exception {
        long down = SystemClock.uptimeMillis();
        JSONArray first = path.getJSONArray(0);
        if (!automation.injectInputEvent(finger(MotionEvent.ACTION_DOWN, down, down, first), true)) {
            // An app that was only slow to answer has it all the same.
            automation.injectInputEvent(finger(MotionEvent.ACTION_CANCEL, down, SystemClock.uptimeMillis(), first), false);
            return false;
        }
        if (held > 0) SystemClock.sleep(held);
        long start = SystemClock.uptimeMillis();
        for (int index = 1; index < path.length(); index++) {
            JSONArray point = path.getJSONArray(index);
            long at = start + point.getLong(2);
            long wait = at - SystemClock.uptimeMillis();
            if (wait > 0) SystemClock.sleep(wait);
            inject(finger(MotionEvent.ACTION_MOVE, down, at, point));
        }
        JSONArray last = path.getJSONArray(path.length() - 1);
        inject(finger(MotionEvent.ACTION_UP, down, start + last.getLong(2), last));
        return changes();
    }

    private static MotionEvent finger(int action, long down, long at, JSONArray point) throws Exception {
        float x = (float) point.getDouble(0);
        float y = (float) point.getDouble(1);
        MotionEvent event = MotionEvent.obtain(down, at, action, x, y, 0);
        event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
        return event;
    }

    private Object key(int code, int meta) {
        long now = SystemClock.uptimeMillis();
        inject(new KeyEvent(now, now, KeyEvent.ACTION_DOWN, code, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0));
        inject(new KeyEvent(now, SystemClock.uptimeMillis(), KeyEvent.ACTION_UP, code, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0));
        return changes();
    }

    /** Presses the keys of `text`, or answers false when there are none for it. */
    private Object type(String text) {
        KeyEvent[] events = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD).getEvents(text.toCharArray());
        if (events == null) return false;
        for (KeyEvent event : events) inject(KeyEvent.changeTimeRepeat(event, SystemClock.uptimeMillis(), 0));
        return true;
    }

    /** Replaces the text of the focused field, or answers false when it does not let anyone. */
    private Object fill(String text) {
        AccessibilityNodeInfo field = automation.findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if (field == null) return false;
        Bundle arguments = new Bundle();
        arguments.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text);
        return field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, arguments);
    }

    /** The package in an APK. */
    private static Object about(String path) throws Exception {
        Class<?> activities = Class.forName("android.app.ActivityThread");
        Object thread = activities.getMethod("systemMain").invoke(null);
        Context context = (Context) activities.getMethod("getSystemContext").invoke(thread);
        PackageInfo info = context.getPackageManager().getPackageArchiveInfo(path, 0);
        if (info == null) throw new IllegalArgumentException("it is not an APK");
        return info.packageName;
    }

    private void inject(InputEvent event) {
        if (!automation.injectInputEvent(event, true)) throw new IllegalStateException("the system refused the input");
    }
}
