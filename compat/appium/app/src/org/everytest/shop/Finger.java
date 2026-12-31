package org.everytest.shop;

import android.hardware.biometrics.BiometricPrompt;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.widget.TextView;

/** Asks for a finger, again and again, and says which it got. */
public final class Finger extends Page {
    private TextView says;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        says = new TextView(this);
        says.setId(R.id.title);
        says.setText("Closed");
        says.setFitsSystemWindows(true);
        setContentView(says);
        ask();
    }

    private void say(String what) {
        says.setText(what);
        log("the finger: " + what);
    }

    private void ask() {
        BiometricPrompt prompt = new BiometricPrompt.Builder(this).setTitle("Your finger")
                .setNegativeButton("Cancel", getMainExecutor(), (dialog, which) -> say("cancelled")).build();
        prompt.authenticate(new CancellationSignal(), getMainExecutor(), new BiometricPrompt.AuthenticationCallback() {
            @Override
            public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult result) {
                say("Open");
            }

            @Override
            public void onAuthenticationFailed() {
                say("wrong");
            }

            @Override
            public void onAuthenticationError(int code, CharSequence why) {
                say("error " + code);
            }
        });
    }
}
