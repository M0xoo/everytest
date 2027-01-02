package everytest;

import android.app.ActivityManager;
import android.app.UiAutomation;
import android.accessibilityservice.AccessibilityServiceInfo;
import android.content.AttributionSource;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.pm.PackageInfo;
import android.graphics.Bitmap;
import android.graphics.Point;
import android.graphics.Rect;
import android.net.LocalServerSocket;
import android.net.LocalSocket;
import android.os.Binder;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.os.Looper;
import android.os.Process;
import android.os.SystemClock;
import android.text.Spanned;
import android.text.style.ClickableSpan;
import android.util.Base64;
import android.view.Display;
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
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONObject;

/** Runs on the device as the shell user: tells what is on the screen and touches it. One JSON object per line. */
public final class Device {
    private static final int PREFETCH =
            AccessibilityNodeInfo.FLAG_PREFETCH_DESCENDANTS_HYBRID | AccessibilityNodeInfo.FLAG_PREFETCH_UNINTERRUPTIBLE;

    /** What the system knows an element by, for as long as it is there. */
    private static final Method SOURCE = source();

    private final UiAutomation automation;
    private final Object changed = new Object();
    private long changes = 0;
    private long changedAt = SystemClock.uptimeMillis();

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
                changedAt = SystemClock.uptimeMillis();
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

    private static Method source() {
        try {
            return AccessibilityNodeInfo.class.getMethod("getSourceNodeId");
        } catch (NoSuchMethodException error) {
            throw new IllegalStateException(error);
        }
    }

    private Object answer(JSONObject asked) throws Exception {
        switch (asked.getString("do")) {
            case "look":
                return look(asked);
            case "wait":
                return await(asked.getLong("since"), asked.getLong("limit"));
            case "touch":
                return touch(asked.getJSONArray("path"), asked.getLong("held"));
            case "pointers":
                return isMoved(asked.optJSONObject("on")) ? "moved" : pointers(asked.getJSONArray("events"));
            case "key":
                return key(asked.getInt("code"), asked.optInt("meta"));
            case "type":
                return type(asked.getString("text"));
            case "fill":
                return fill(asked.getString("text"));
            case "set":
                return set(known.get(asked.getString("key")), asked.getString("text"));
            case "about":
                return about(asked.getString("path"));
            case "copy":
                clipboard().setPrimaryClip(ClipData.newPlainText(asked.getString("label"), asked.getString("text")));
                return true;
            case "copied":
                return copied();
            case "picture":
                return picture(asked.optJSONArray("box"));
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

    /**
     * Whether nothing has changed for `quiet`, once that is so or `limit` is over. What was done `ago` counts as a change: a slow app
     * says nothing for a while.
     */
    private boolean idle(long quiet, long limit, long ago) throws InterruptedException {
        long begin = SystemClock.uptimeMillis();
        long end = begin + limit;
        synchronized (changed) {
            while (true) {
                long now = SystemClock.uptimeMillis();
                long left = Math.max(changedAt, begin - ago) + quiet - now;
                if (left <= 0) return true;
                if (now >= end) return false;
                changed.wait(Math.min(left, end - now));
            }
        }
    }

    // --- what is there ---

    /** Apps that go deeper than this have lost themselves. */
    private static final int DEEPEST = 200;

    /** How many elements of a window did not answer. */
    private int lost;

    /** Whether to tell everything, for clients that ask for what tests here do not. */
    private boolean tellsAll;

    /** What was told last, by its key. */
    private final Map<String, AccessibilityNodeInfo> known = new HashMap<>();
    private long lookedAt;

    private JSONObject look(JSONObject asked) throws Exception {
        boolean all = asked.optBoolean("all");
        boolean isQuiet = asked.has("quiet") && idle(asked.getLong("quiet"), asked.getLong("limit"), asked.optLong("ago", Long.MAX_VALUE));
        long since = changes();
        tellsAll = all;
        known.clear();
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
        JSONObject told = new JSONObject().put("changes", since).put("windows", windows);
        if (all) {
            told.put("quiet", isQuiet);
            Class<?> displays = Class.forName("android.hardware.display.DisplayManagerGlobal");
            Object manager = displays.getMethod("getInstance").invoke(null);
            Display display = (Display) displays.getMethod("getRealDisplay", int.class).invoke(manager, Display.DEFAULT_DISPLAY);
            Point size = new Point();
            display.getRealSize(size);
            Point free = new Point();
            display.getSize(free);
            told.put("display", new JSONArray().put(size.x).put(size.y).put(display.getRotation()).put(free.x).put(free.y));
        }
        lookedAt = SystemClock.uptimeMillis();
        return told;
    }

    /** Whether an element is not where it was when it was told. What moves is somewhere else after two frames. */
    private boolean isMoved(JSONObject on) throws Exception {
        if (on == null) return false;
        if (!on.isNull("since") && changes() != on.getLong("since")) return true;
        long wait = lookedAt + 34 - SystemClock.uptimeMillis();
        if (wait > 0) SystemClock.sleep(wait);
        AccessibilityNodeInfo node = known.get(on.getString("key"));
        if (node == null || !node.refresh()) return true;
        Rect box = new Rect();
        node.getBoundsInScreen(box);
        JSONArray was = on.getJSONArray("box");
        return !box.equals(new Rect(was.getInt(0), was.getInt(1), was.getInt(2), was.getInt(3)));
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
        if (tellsAll) {
            if (node.isFocusable()) is.append('F');
            if (node.isLongClickable()) is.append('l');
            if (node.isImportantForAccessibility()) is.append('i');
            if (node.getActionList().contains(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)) is.append('>');
            if (node.getActionList().contains(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)) is.append('<');
            String key = node.getWindowId() + ":" + Long.toHexString((Long) SOURCE.invoke(node));
            known.put(key, node);
            told.put("key", key);
            told.put("more", more(node));
        }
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

    /** What only tests written for Appium ask for, under the names that they use. */
    private static JSONObject more(AccessibilityNodeInfo node) throws Exception {
        JSONObject told = new JSONObject();
        told.put("a11y-focused", String.valueOf(node.isAccessibilityFocused()));
        told.put("content-invalid", String.valueOf(node.isContentInvalid()));
        told.put("context-clickable", String.valueOf(node.isContextClickable()));
        told.put("dismissable", String.valueOf(node.isDismissable()));
        told.put("drawing-order", String.valueOf(node.getDrawingOrder()));
        told.put("live-region", String.valueOf(node.getLiveRegion()));
        if (node.getInputType() != 0) told.put("input-type", String.valueOf(node.getInputType()));
        if (node.getCollectionInfo() != null) told.put("is-collection", "true");
        if (node.getCollectionItemInfo() != null) told.put("is-collection-item", "true");
        if (node.getMaxTextLength() != -1) {
            told.put("max-text-length", String.valueOf(node.getMaxTextLength()));
            told.put("multiline", String.valueOf(node.isMultiLine()));
        }
        int start = node.getTextSelectionStart();
        int end = node.getTextSelectionEnd();
        if (start >= 0 && end >= 0 && start != end) {
            told.put("selection-start", String.valueOf(start));
            told.put("selection-end", String.valueOf(end));
        }
        if (node.getText() instanceof Spanned) {
            Spanned text = (Spanned) node.getText();
            told.put("text-has-clickable-span", String.valueOf(text.getSpans(0, text.length(), ClickableSpan.class).length > 0));
        }
        if (Build.VERSION.SDK_INT >= 28) {
            told.put("screen-reader-focusable", String.valueOf(node.isScreenReaderFocusable()));
            put(told, "tooltip-text", node.getTooltipText());
        }
        if (Build.VERSION.SDK_INT >= 29) told.put("text-entry-key", String.valueOf(node.isTextEntryKey()));
        if (Build.VERSION.SDK_INT >= 34) put(told, "container-title", node.getContainerTitle());
        if (node.getRangeInfo() != null) told.put("range", String.valueOf(node.getRangeInfo().getCurrent()));
        return told;
    }

    private static JSONArray sides(Rect box) {
        return new JSONArray().put(box.left).put(box.top).put(box.right).put(box.bottom);
    }

    private static void put(JSONObject told, String name, CharSequence value) throws Exception {
        if (value != null && value.length() > 0) told.put(name, value.toString());
    }

    private String picture(JSONArray box) throws Exception {
        Bitmap bitmap = automation.takeScreenshot();
        if (bitmap == null) throw new IllegalStateException("the screen cannot be captured");
        if (box != null) {
            Rect part = new Rect(box.getInt(0), box.getInt(1), box.getInt(2), box.getInt(3));
            if (!part.intersect(0, 0, bitmap.getWidth(), bitmap.getHeight())) throw new IllegalArgumentException("it is not on the screen");
            bitmap = Bitmap.createBitmap(bitmap, part.left, part.top, part.width(), part.height());
        }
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

    /** Plays [finger, 0 down | 1 move | 2 up, x, y, milliseconds since the start]. Answers false if it may not begin. */
    private Object pointers(JSONArray events) throws Exception {
        long down = SystemClock.uptimeMillis();
        long start = down;
        // The fingers that are down, in the order in which they came.
        List<Integer> fingers = new ArrayList<>();
        Map<Integer, float[]> places = new HashMap<>();
        for (int index = 0; index < events.length(); index++) {
            JSONArray event = events.getJSONArray(index);
            int finger = event.getInt(0);
            int kind = event.getInt(1);
            long wait = start + event.getLong(4) - SystemClock.uptimeMillis();
            if (wait > 0) SystemClock.sleep(wait);
            places.put(finger, new float[] {(float) event.getDouble(2), (float) event.getDouble(3)});
            // One that comes too late is left out if the next one is due as well, or a gesture would take longer than it should.
            if (kind == 1 && index + 1 < events.length()) {
                JSONArray next = events.getJSONArray(index + 1);
                if (next.getInt(1) == 1 && start + next.getLong(4) <= SystemClock.uptimeMillis()) continue;
            }
            if (kind == 0) fingers.add(finger);
            if (fingers.size() == 1 && kind == 0) down = SystemClock.uptimeMillis();
            int position = fingers.indexOf(finger) << MotionEvent.ACTION_POINTER_INDEX_SHIFT;
            int action = MotionEvent.ACTION_MOVE;
            if (kind == 0) action = fingers.size() == 1 ? MotionEvent.ACTION_DOWN : MotionEvent.ACTION_POINTER_DOWN | position;
            if (kind == 2) action = fingers.size() == 1 ? MotionEvent.ACTION_UP : MotionEvent.ACTION_POINTER_UP | position;
            boolean isTaken = automation.injectInputEvent(fingers(action, down, fingers, places), true);
            if (!isTaken && index == 0) {
                automation.injectInputEvent(fingers(MotionEvent.ACTION_CANCEL, down, fingers, places), false);
                return false;
            }
            if (!isTaken) throw new IllegalStateException("the system refused the input");
            // An app that is slow to take the first touch must not make the finger faster.
            if (index == 0) start = SystemClock.uptimeMillis();
            if (kind == 2) fingers.remove((Integer) finger);
        }
        return true;
    }

    private static MotionEvent fingers(int action, long down, List<Integer> fingers, Map<Integer, float[]> places) {
        MotionEvent.PointerProperties[] who = new MotionEvent.PointerProperties[fingers.size()];
        MotionEvent.PointerCoords[] where = new MotionEvent.PointerCoords[fingers.size()];
        for (int index = 0; index < who.length; index++) {
            who[index] = new MotionEvent.PointerProperties();
            who[index].id = fingers.get(index);
            who[index].toolType = MotionEvent.TOOL_TYPE_FINGER;
            where[index] = new MotionEvent.PointerCoords();
            where[index].x = places.get(fingers.get(index))[0];
            where[index].y = places.get(fingers.get(index))[1];
            where[index].pressure = 1;
            where[index].size = 1;
        }
        long now = SystemClock.uptimeMillis();
        return MotionEvent.obtain(down, now, action, who.length, who, where, 0, 0, 1, 1, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, 0);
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
        return set(automation.findFocus(AccessibilityNodeInfo.FOCUS_INPUT), text);
    }

    private static Object set(AccessibilityNodeInfo field, String text) {
        if (field == null) return false;
        Bundle arguments = new Bundle();
        arguments.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text);
        return field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, arguments);
    }

    /** The package in an APK. */
    private static Object about(String path) throws Exception {
        PackageInfo info = context().getPackageManager().getPackageArchiveInfo(path, 0);
        if (info == null) throw new IllegalArgumentException("it is not an APK");
        return info.packageName;
    }

    private static Context context;

    private static Context context() throws Exception {
        if (context == null) {
            Class<?> activities = Class.forName("android.app.ActivityThread");
            Object thread = activities.getMethod("systemMain").invoke(null);
            context = (Context) activities.getMethod("getSystemContext").invoke(thread);
        }
        return context;
    }

    /** The system only lets a package at it that belongs to who asks. */
    private static ClipboardManager clipboard() throws Exception {
        Context shell = new ContextWrapper(context()) {
            @Override
            public String getOpPackageName() {
                return "com.android.shell";
            }
        };
        return ClipboardManager.class.getDeclaredConstructor(Context.class, Handler.class).newInstance(shell, new Handler(Looper.getMainLooper()));
    }

    private static String copied() throws Exception {
        ClipData clip = clipboard().getPrimaryClip();
        return clip == null || clip.getItemCount() == 0 ? "" : clip.getItemAt(0).coerceToText(context()).toString();
    }

    private void inject(InputEvent event) {
        if (!automation.injectInputEvent(event, true)) throw new IllegalStateException("the system refused the input");
    }
}
