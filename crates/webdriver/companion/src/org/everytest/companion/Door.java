package org.everytest.companion;

import android.app.Application;
import android.net.LocalServerSocket;
import android.net.LocalSocket;
import android.os.Process;
import android.util.Log;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import org.json.JSONObject;

/** Answers `everytest appium`, a line of JSON for a line of JSON, and nobody else. */
public class Door extends Application {
    private static final int ROOT = 0;
    private static final int SHELL = 2000;

    @Override
    public void onCreate() {
        super.onCreate();
        new Thread(() -> {
            try (LocalServerSocket server = new LocalServerSocket("everytest-companion")) {
                while (true) {
                    LocalSocket socket = server.accept();
                    new Thread(() -> serve(socket)).start();
                }
            } catch (IOException error) {
                Log.e("everytest", "nobody can ask the companion", error);
            }
        }).start();
    }

    private static void serve(LocalSocket socket) {
        try (socket) {
            int who = socket.getPeerCredentials().getUid();
            // Other apps can reach the socket as well.
            if (who != SHELL && who != ROOT && who != Process.myUid()) return;
            BufferedReader lines = new BufferedReader(new InputStreamReader(socket.getInputStream(), StandardCharsets.UTF_8));
            OutputStream out = socket.getOutputStream();
            for (String line = lines.readLine(); line != null; line = lines.readLine()) {
                JSONObject answer = new JSONObject();
                try {
                    answer.put("ok", answer(new JSONObject(line)));
                } catch (Exception error) {
                    answer = new JSONObject().put("error", String.valueOf(error));
                }
                out.write((answer + "\n").getBytes(StandardCharsets.UTF_8));
                out.flush();
            }
        } catch (Exception error) {
            Log.w("everytest", "the connection broke off", error);
        } finally {
            // Whoever asked may have been killed before it could give the usual keyboard back.
            Keyboard.leave();
        }
    }

    private static Object answer(JSONObject asked) throws Exception {
        switch (asked.getString("do")) {
            case "greet":
                return true;
            case "type":
                return Keyboard.type(asked.getString("text"));
            case "show":
                return Keyboard.show();
            case "act":
                return Keyboard.act(asked.getInt("action"));
            case "notifications":
                return Notifications.all();
            default:
                throw new IllegalArgumentException("unknown request");
        }
    }
}
