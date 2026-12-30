package org.everytest.companion;

import android.app.Notification;
import android.os.Bundle;
import android.os.SystemClock;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;
import java.util.Arrays;
import java.util.Comparator;
import java.util.LinkedList;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Remembers the last notifications, those that are gone as well. */
public class Notifications extends NotificationListenerService {
    private static final int AT_MOST = 100;
    private static final long COMES_WITHIN = 5000;

    private static class Seen {
        final StatusBarNotification told;
        boolean isRemoved;

        Seen(StatusBarNotification told) {
            this.told = told;
        }
    }

    /** The newest first. */
    private static final LinkedList<Seen> seen = new LinkedList<>();
    private static boolean isConnected;

    @Override
    public void onListenerConnected() {
        synchronized (seen) {
            StatusBarNotification[] there = getActiveNotifications();
            Arrays.sort(there, Comparator.comparingLong(StatusBarNotification::getPostTime));
            for (StatusBarNotification each : there) add(each);
            isConnected = true;
            seen.notifyAll();
        }
    }

    @Override
    public void onListenerDisconnected() {
        synchronized (seen) {
            isConnected = false;
        }
    }

    @Override
    public void onNotificationPosted(StatusBarNotification told) {
        synchronized (seen) {
            add(told);
        }
    }

    @Override
    public void onNotificationRemoved(StatusBarNotification told) {
        synchronized (seen) {
            for (Seen each : seen) {
                if (!each.told.getKey().equals(told.getKey())) continue;
                each.isRemoved = true;
                return;
            }
        }
    }

    /** One that is posted again is another one, as with Appium. */
    private static void add(StatusBarNotification told) {
        seen.addFirst(new Seen(told));
        if (seen.size() > AT_MOST) seen.removeLast();
    }

    static JSONObject all() throws Exception {
        synchronized (seen) {
            long end = SystemClock.uptimeMillis() + COMES_WITHIN;
            for (long left = COMES_WITHIN; !isConnected; left = end - SystemClock.uptimeMillis()) {
                if (left <= 0) throw new IllegalStateException("the system does not let it read the notifications");
                seen.wait(left);
            }
            JSONArray all = new JSONArray();
            for (Seen each : seen) all.put(describe(each));
            return new JSONObject().put("statusBarNotifications", all);
        }
    }

    private static JSONObject describe(Seen seen) throws JSONException {
        StatusBarNotification told = seen.told;
        Bundle more = told.getNotification().extras;
        return new JSONObject()
                .put("isGroup", told.isGroup())
                .put("packageName", told.getPackageName())
                .put("isClearable", told.isClearable())
                .put("isOngoing", told.isOngoing())
                .put("id", told.getId())
                .put("tag", or(told.getTag()))
                // Appium has the ticker in it, but always without its text.
                .put("notification", new JSONObject()
                        .put("title", or(more.getCharSequence(Notification.EXTRA_TITLE)))
                        .put("bigTitle", or(more.getCharSequence(Notification.EXTRA_TITLE_BIG)))
                        .put("text", or(more.getCharSequence(Notification.EXTRA_TEXT)))
                        .put("bigText", or(more.getCharSequence(Notification.EXTRA_BIG_TEXT)))
                        .put("tickerText", JSONObject.NULL)
                        .put("subText", or(more.getCharSequence(Notification.EXTRA_SUB_TEXT)))
                        .put("infoText", or(more.getCharSequence(Notification.EXTRA_INFO_TEXT)))
                        .put("template", or(more.getCharSequence(Notification.EXTRA_TEMPLATE))))
                .put("userHandle", told.getUser().hashCode())
                .put("groupKey", told.getGroupKey())
                .put("overrideGroupKey", or(told.getOverrideGroupKey()))
                .put("postTime", told.getPostTime())
                .put("key", told.getKey())
                .put("isRemoved", seen.isRemoved);
    }

    private static Object or(CharSequence text) {
        return text == null ? JSONObject.NULL : text.toString();
    }
}
