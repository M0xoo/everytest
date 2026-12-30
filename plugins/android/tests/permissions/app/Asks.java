package org.everytest.asks;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.view.Gravity;
import android.widget.TextView;

/** Shows what it may do. */
public class Asks extends Activity {
  private String may(String permission) {
    return checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED ? "yes" : "no";
  }

  @Override
  protected void onCreate(Bundle saved) {
    super.onCreate(saved);
    TextView text = new TextView(this);
    text.setGravity(Gravity.CENTER);
    text.setText("Camera " + may(Manifest.permission.CAMERA) + ", place " + may(Manifest.permission.ACCESS_FINE_LOCATION));
    setContentView(text);
  }
}
